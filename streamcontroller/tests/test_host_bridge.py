import base64
import io
import os
from pathlib import Path
from queue import Queue
import shutil
import textwrap
import unittest

from PIL import Image

from streamcontroller.com_thefitzzz_flighttelemetrydeck.bridge import EngineHost, EnginePipe, action_message
from streamcontroller.com_thefitzzz_flighttelemetrydeck.media import image_media


class FakePipe:
    def __init__(self, _root, dispatch, stop_callback):
        self.dispatch = dispatch
        self.stop_callback = stop_callback
        self.messages = []
        self.closed = False

    def start(self):
        pass

    def close(self):
        self.closed = True

    def send(self, message):
        self.messages.append(message)


class FakeAction:
    def __init__(self, host):
        self.host = host
        self.context = None
        self.device = "test-deck"
        self.visible = True
        self.settings = {"action_name": "v_lights"}
        self.messages = []
        self.offline = False

    def device_info(self):
        return {"size": {"columns": 5, "rows": 3}, "type": 0, "name": "Test deck"}

    def message(self, event, extra):
        return action_message(
            event, "com.cloudimperiumgames.stardeck.trigger", self.context,
            self.device, "Keypad", (1, 2), 0, self.settings.copy(), extra,
        )

    def sync_visibility(self, restore):
        if not self.visible:
            self.host.disappear(self)
        return self.visible

    def receive(self, event, payload):
        self.messages.append((event, payload))

    def engine_stopped(self):
        self.offline = True


class HostTests(unittest.TestCase):
    def setUp(self):
        self.now = 10
        self.host = EngineHost(Path("."), lambda callback, *args: callback(*args), FakePipe, lambda: self.now)

    def test_initial_settings_precede_appear_and_restart_replays_latest_settings_only(self):
        host = self.host
        active = FakeAction(host)
        hidden = FakeAction(host)
        host.appear(active)
        host.appear(hidden)
        first = host.pipe
        original_context = active.context
        self.assertEqual(first.messages, [])
        first.dispatch(first, {"event": "getGlobalSettings", "id": "startup"})
        self.assertEqual([frame["event"] for frame in first.messages], [
            "didReceiveGlobalSettings", "deviceDidConnect", "willAppear", "willAppear",
        ])
        self.assertEqual(first.messages[0]["id"], "startup")
        global_settings = first.messages[0]["payload"]["settings"]
        for flag in ("passphrase_from_game", "auto_profile_switch", "profile_on_launch"):
            self.assertIs(global_settings[flag], False)
        self.assertEqual(global_settings["demo_mode"], "off")
        self.assertEqual(first.messages[2]["payload"]["coordinates"], {"column": 1, "row": 2})

        first.stop_callback(first, "Communication with the engine failed.")
        self.assertIn("Restarting", host.status)
        self.assertTrue(active.offline)
        active.settings["action_name"] = "v_starmap"
        hidden.visible = False
        host.set_globals({"passphrase": "test café", "demo_mode": "data"})
        self.now += 2
        host.tick()
        second = host.pipe
        second.dispatch(second, {"event": "getGlobalSettings"})
        self.assertEqual(len(second.messages), 3)
        self.assertEqual(second.messages[0]["payload"]["settings"]["passphrase"], "test café")
        self.assertEqual(second.messages[0]["payload"]["settings"]["demo_mode"], "data")
        self.assertEqual(second.messages[-1]["context"], original_context)
        self.assertEqual(second.messages[-1]["payload"]["settings"]["action_name"], "v_starmap")

    def test_reappearing_action_rejects_stale_frames_and_profile_switches(self):
        host = self.host
        action = FakeAction(host)
        host.appear(action)
        pipe = host.pipe
        pipe.dispatch(pipe, {"event": "getGlobalSettings"})
        old_context = action.context
        host.disappear(action)
        host.appear(action)
        self.assertNotEqual(action.context, old_context)
        self.assertEqual([msg["event"] for msg in pipe.messages[3:]], [
            "willDisappear", "deviceDidDisconnect", "deviceDidConnect", "willAppear",
        ])
        for event, context in [
            ("setImage", old_context), ("switchToProfile", action.context), ("setImage", action.context),
        ]:
            pipe.dispatch(pipe, {"event": event, "context": context, "payload": {"image": "imgs/demo"}})
        self.assertEqual(action.messages, [("setImage", {"image": "imgs/demo"})])


class WireTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(__file__).resolve().parent / f".host-test-{os.getpid()}"
        self.root.mkdir()
        self.addCleanup(shutil.rmtree, self.root)
        (self.root / "stardeck-assets").mkdir()
        (self.root / "bin").mkdir()
        self.received = Queue()
        self.stopped = Queue()

    def run_engine(self, program):
        executable = self.root / "bin/sc-streamdeck"
        executable.write_text("#!/usr/bin/env python3\n" + textwrap.dedent(program), encoding="utf-8")
        executable.chmod(0o700)

        def dispatch(_pipe, message):
            self.received.put(message)
            return True

        engine = EnginePipe(self.root, dispatch, lambda _pipe, reason: self.stopped.put(reason))
        engine.start()

        def stop():
            engine.close()
            engine.thread.join(timeout=3)
            self.assertFalse(engine.thread.is_alive())

        self.addCleanup(stop)
        return engine

    def test_private_ndjson_cwd_environment_and_eof(self):
        engine = self.run_engine("""
            import json, os, sys
            assert sys.argv[1:] == ["--streamcontroller-stdio"]
            assert os.getenv("SC_STREAMDECK_PLUGIN_DIR") == os.getcwd()
            print(json.dumps({"event": "getGlobalSettings", "id": "startup"}), flush=True)
            message = json.loads(sys.stdin.readline())
            assert message["payload"]["settings"]["passphrase"] == "test café"
            print(json.dumps({"event": "setTitle", "payload": {"title": "café"}}, ensure_ascii=False), flush=True)
            assert not sys.stdin.read()
            open("eof-seen", "w").close()
        """)
        self.assertEqual(self.received.get(timeout=3)["event"], "getGlobalSettings")
        engine.send({"event": "didReceiveGlobalSettings", "payload": {"settings": {"passphrase": "test café"}}})
        self.assertEqual(self.received.get(timeout=3)["payload"]["title"], "café")
        engine.close()
        self.assertIsNone(self.stopped.get(timeout=3))
        self.assertTrue((self.root / "stardeck-assets/eof-seen").is_file())

    def test_bad_utf8_reports_constant_failure_without_exposing_wire_bytes(self):
        self.run_engine(r"""
            import sys
            sys.stdout.buffer.write(b"dummy-secret:\xff\n")
            sys.stdout.flush()
        """)
        self.assertEqual(self.stopped.get(timeout=3), "The engine sent invalid UTF-8 or JSON.")
        self.assertTrue(self.received.empty())

    def test_missing_executable_reports_launch_failure(self):
        engine = EnginePipe(self.root, lambda *args: False, lambda _pipe, reason: self.stopped.put(reason))
        engine.start()
        self.assertEqual(self.stopped.get(timeout=3), "Could not launch the bundled engine.")
        engine.thread.join(timeout=3)

    def test_image_assets_are_local_and_invalid_images_do_not_resolve(self):
        directory = self.root / "stardeck-assets"
        pixels = Image.new("RGB", (4, 2), "red")
        pixels.save(directory / "face.png")
        (directory / "external.png").symlink_to(self.root / "other.png")
        pixels.save(self.root / "other.png")
        self.assertEqual(image_media(directory, "face"), directory / "face.png")
        self.assertIsNone(image_media(directory, ""))
        with io.BytesIO() as data:
            pixels.save(data, format="PNG")
            encoded = base64.b64encode(data.getvalue()).decode()
        source = image_media(directory, "data:image/png;base64," + encoded)
        self.assertEqual(source.size, (4, 2))
        self.assertEqual(source.getpixel((1, 0)), (255, 0, 0, 255))
        for invalid in ("external.png", "../other.png", "data:image/png;base64,%%", "https://example.test/face.png"):
            with self.subTest(invalid=invalid), self.assertRaises((ValueError, OSError)):
                image_media(directory, invalid)


if __name__ == "__main__":
    unittest.main()
