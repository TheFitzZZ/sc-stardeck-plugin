"""Run with the installed Flatpak's Python; never start the StreamController GUI."""

import base64
from contextlib import contextmanager
import json
import os
from pathlib import Path
from queue import Empty, Queue
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
from threading import Thread
import time

from flatpak_host_action_smoke import exercise_host


PLUGIN = "com_thefitzzz_flighttelemetrydeck"


@contextmanager
def private_display(scratch):
    os.environ.update(GDK_BACKEND="broadway", BROADWAY_DISPLAY=":33", XDG_RUNTIME_DIR=str(scratch))
    with subprocess.Popen(["gtk4-broadwayd", "--unixsocket", str(scratch / "http"), ":33"]) as display:
        try:
            socket = scratch / "broadway34.socket"
            deadline = time.monotonic() + 5
            while not socket.exists():
                if display.poll() is not None or time.monotonic() >= deadline:
                    raise RuntimeError("Private GTK test display did not start")
                time.sleep(0.02)
            yield
        finally:
            if display.poll() is None:
                display.terminate()


def smoke_engine(plugin):
    assets = plugin / "stardeck-assets"
    env = dict(os.environ, SC_STREAMDECK_PLUGIN_DIR=str(assets))
    with subprocess.Popen(
        [plugin / "bin/sc-streamdeck", "--streamcontroller-stdio"],
        cwd=assets,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
    ) as engine:
        messages = Queue()

        def read_output():
            for line in engine.stdout:
                messages.put(line)
            messages.put(None)

        Thread(target=read_output, daemon=True).start()

        def receive_event(name, context=None):
            deadline = time.monotonic() + 10
            try:
                while True:
                    line = messages.get(timeout=max(0, deadline - time.monotonic()))
                    if line is None:
                        raise RuntimeError(f"Engine exited before {name}")
                    message = json.loads(line)
                    if message["event"] == name and (
                        context is None or message.get("context") == context
                    ):
                        return message
            except Empty as error:
                raise RuntimeError(f"Engine did not send {name}") from error

        def send(**event):
            engine.stdin.write(json.dumps(event).encode() + b"\n")
            engine.stdin.flush()

        try:
            receive_event("getGlobalSettings")
            send(event="didReceiveGlobalSettings", payload={"settings": {
                "auto_profile_switch": False,
                "profile_on_launch": False,
                "passphrase_from_game": False,
                "demo_mode": "data",
            }})
            send(event="willAppear", action="com.cloudimperiumgames.stardeck.status",
                 context="flatpak-smoke", device="smoke", payload={
                     "controller": "Keypad", "coordinates": {"column": 0, "row": 0},
                     "state": 0, "settings": {},
                 })
            image = receive_event("setImage", "flatpak-smoke")["payload"]["image"]
            prefix = "data:image/png;base64,"
            assert image.startswith(prefix), "Expected an engine-rendered PNG"
            assert base64.b64decode(image[len(prefix):]).startswith(b"\x89PNG\r\n\x1a\n")
            engine.stdin.close()
            assert engine.wait(timeout=5) == 0, "Engine did not shut down cleanly on EOF"
        finally:
            if engine.poll() is None:
                engine.kill()


def main():
    if len(sys.argv) != 2 or not Path("/.flatpak-info").is_file():
        raise SystemExit("Run inside the StreamController Flatpak with the package archive path")
    archive_path = Path(sys.argv[1]).resolve()
    with TemporaryDirectory(prefix="stardeck-flatpak-") as directory:
        scratch = Path(directory)
        for key, path in {
            "HOME": scratch,
            "XDG_CONFIG_HOME": scratch / "config",
            "XDG_CACHE_HOME": scratch / "cache",
            "XDG_DATA_HOME": scratch / "data",
        }.items():
            os.environ[key] = str(path)
        os.environ.pop("PLUGIN_DIR", None)
        plugins = scratch / "data/plugins"
        plugins.mkdir(parents=True)
        with tarfile.open(archive_path) as archive:
            archive.extractall(plugins, filter="data")
        app = "/app/bin/StreamController"
        os.chdir(app)
        sys.path.insert(0, app)
        sys.argv = ["flatpak-smoke", "--data", str(plugins.parent)]

        with private_display(scratch):
            import gi

            gi.require_version("Gtk", "4.0")
            gi.require_version("Adw", "1")
            import globals as gl
            from gi.repository import Adw, Gtk
            from src.backend.PluginManager.PluginManager import PluginManager
            from src.Signals.SignalManager import SignalManager

            assert Gtk.init_check(), "Could not initialize the private GTK display"
            Adw.init()
            gl.signal_manager = SignalManager()
            gl.plugin_manager = PluginManager()
            gl.plugin_manager.load_plugins()
            plugin = gl.plugin_manager.get_plugins()[PLUGIN]["object"]
            try:
                assert len(plugin.action_holders) == 21, "Host did not register all 21 actions"
                exercise_host(plugin)
                smoke_engine(plugins / PLUGIN)
                print(f"StreamController {gl.app_version}: loaded {len(plugin.action_holders)} actions; "
                      "native engine rendered a PNG and exited on EOF")
            finally:
                plugin.close()


if __name__ == "__main__":
    main()
