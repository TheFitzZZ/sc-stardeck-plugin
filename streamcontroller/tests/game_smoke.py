"""Exercise the packaged Python bridge and Rust engine against a loopback mock game."""

from contextlib import contextmanager
import importlib.util
import json
from pathlib import Path
from queue import Empty, Queue
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
from threading import Thread
import time


PLUGIN = "com_thefitzzz_flighttelemetrydeck"
PASSPHRASE = "streamcontroller-test"
WRONG = "streamcontroller-wrong"


@contextmanager
def mock_game(executable):
    with subprocess.Popen([executable], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as process:
        messages = Queue()

        def read_output():
            for line in process.stdout:
                messages.put(line)
            messages.put(b"null")

        Thread(target=read_output, daemon=True).start()
        try:
            bound = json.loads(messages.get(timeout=5))
            assert bound and bound["event"] == "bound" and bound["host"] == "127.0.0.1"
            yield bound["port"], messages
        finally:
            process.stdin.close()
            try:
                assert process.wait(timeout=5) == 0
            except subprocess.TimeoutExpired:
                process.kill()
                raise


def smoke(plugin, mock):
    spec = importlib.util.spec_from_file_location("bridge", plugin / "bridge.py")
    bridge = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(bridge)
    callbacks = Queue()

    class ObservedHost(bridge.EngineHost):
        def __init__(self):
            super().__init__(plugin, lambda callback, *args: callbacks.put((callback, args)))
            self.logs = []

        def receive(self, pipe, message):
            if message.get("event") == "logMessage":
                text = message["payload"]["message"]
                assert PASSPHRASE not in text and WRONG not in text, "Credential appeared in a log"
                self.logs.append(text)
            super().receive(pipe, message)

    class Action:
        device = "mock-host-deck"

        def __init__(self, kind, settings, column=0, controller="Keypad"):
            self.action = f"{bridge.PLUG_IN}.{kind}"
            self.settings = settings
            self.column = column
            self.controller = controller
            self.context = None
            self.images = set()
            self.feedback = set()
            self.stopped = 0

        def sync_visibility(self, restore):
            return self.context is not None

        def device_info(self):
            return {"name": "Smoke deck", "size": {"columns": 4, "rows": 2}, "type": 7}

        def message(self, event, extra):
            return bridge.action_message(event, self.action, self.context, self.device,
                                         self.controller, (self.column, 0), 0, self.settings, extra)

        def receive(self, event, payload):
            image = payload.get("image")
            if event == "setImage" and image and image.startswith("data:image/png;base64,"):
                self.images.add(image)
            if event == "setFeedback" and isinstance(payload.get("instrument"), str):
                self.feedback.add(payload["instrument"])

        def engine_stopped(self):
            self.stopped += 1

    host = ObservedHost()
    gauge = Action("gauge", {"field_id": "heart_rate"})
    trigger = Action("trigger", {"action_name": "v_lights", "hold_to_confirm": True}, column=1)
    dial = Action("encoder-instruments", {}, controller="Encoder")

    def wait_for(predicate, description, seconds=10):
        deadline = time.monotonic() + seconds
        while not predicate():
            if time.monotonic() >= deadline:
                raise AssertionError(
                    f"Timed out: {description}; engine status: {host.status}; {host.logs[-4:]}"
                )
            host.tick()
            try:
                function, args = callbacks.get(timeout=0.025)
            except Empty:
                continue
            function(*args)

    try:
        with mock_game(mock) as (port, reports):
            host.set_globals({"port": port, "passphrase": WRONG, "log_level": "debug",
                              "key_intro": "off"})
            for action in (gauge, trigger, dial):
                host.appear(action)
            wait_for(lambda: any("Wrong or missing passphrase" in line for line in host.logs),
                     "game rejects wrong passphrase")
            gauge.images.clear()
            host.set_globals({"passphrase": PASSPHRASE})
            wait_for(lambda: len(gauge.images) >= 3 and dial.feedback, "live gauge and dial frames")
            host.event(dial, "dialRotate", ticks=1, pressed=False)
            host.event(dial, "touchTap", tapPos=[100, 50], hold=False)

            host.event(trigger, "keyDown")
            host.event(trigger, "keyUp")
            until = time.monotonic() + 1.8
            wait_for(lambda: time.monotonic() >= until, "short hold elapsed", seconds=3)
            assert reports.empty(), "Releasing early must cancel a hold-to-confirm press"

            trigger.settings["hold_to_confirm"] = False
            host.event(trigger, "didReceiveSettings")
            host.event(trigger, "keyDown")
            host.event(trigger, "keyUp")
            wait_for(lambda: not reports.empty(), "game receives action")
            assert json.loads(reports.get_nowait()) == {
                "event": "trigger", "action": "v_lights", "status": "ok",
            }

        wait_for(lambda: any("disconnected:" in line or "closed the telemetry stream" in line
                             for line in host.logs), "game went offline")
        with mock_game(mock) as (port, _):
            host.set_globals({"port": port})
            gauge.images.clear()
            wait_for(lambda: len(gauge.images) >= 3, "live data after game reconnect")
            original_pipe = host.pipe
            original_pipe.close()
            wait_for(lambda: gauge.stopped > 0 and host.ready and host.pipe is not original_pipe,
                     "bridge restarts engine and replays active actions")
            gauge.images.clear()
            wait_for(lambda: len(gauge.images) >= 3, "live data after engine restart")
    finally:
        host.close()
    print("Mock game: authentication, live key/dial frames, release cancellation, trigger RPC, "
          "offline detection and game/engine reconnection verified")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: game_smoke.py PACKAGE.tar.gz MOCK_GAME_EXECUTABLE")
    with TemporaryDirectory(prefix="stardeck-game-smoke-") as directory:
        stage = Path(directory)
        with tarfile.open(sys.argv[1]) as archive:
            archive.extractall(stage, filter="data")
        smoke(stage / PLUGIN, Path(sys.argv[2]).resolve())
