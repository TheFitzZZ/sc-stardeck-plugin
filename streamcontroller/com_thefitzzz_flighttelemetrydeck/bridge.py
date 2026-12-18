"""Private stdio transport and Elgato event framing for the Linux plugin."""

import json
import os
import queue
import select
import subprocess
import threading
import time


MAX_LINE = 4 * 1024 * 1024
QUEUE_SIZE = 256
PLUG_IN = "com.cloudimperiumgames.stardeck"


class EnginePipe:
    def __init__(self, directory, dispatch, stopped):
        self.directory = directory
        self.dispatch = dispatch
        self.stopped = stopped
        self.stop = threading.Event()
        self.outbox = queue.Queue(QUEUE_SIZE)
        self.failure = None
        self.thread = threading.Thread(target=self._run, name="flight-telemetry-engine", daemon=True)

    def start(self):
        self.thread.start()

    def send(self, message):
        try:
            self.outbox.put_nowait((json.dumps(message, ensure_ascii=False) + "\n").encode("utf-8"))
        except queue.Full:
            self.failure = "The engine stopped accepting input."
            self.close()

    def close(self):
        self.stop.set()

    def _run(self):
        assets = self.directory / "stardeck-assets"
        process = None
        try:
            process = subprocess.Popen(
                [str(self.directory / "bin" / "sc-streamdeck"), "--streamcontroller-stdio"],
                cwd=assets,
                env={**os.environ, "SC_STREAMDECK_PLUGIN_DIR": str(assets)},
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            )
            self.failure = self._exchange(process) or self.failure
        except (OSError, ValueError):
            self.failure = (
                "Could not launch the bundled engine." if process is None
                else "Communication with the engine failed."
            )
        finally:
            if process is not None:
                # EOF is the engine's normal shutdown; escalation only covers a stuck child.
                process.stdin.close()
                try:
                    process.wait(timeout=0.6)
                except subprocess.TimeoutExpired:
                    process.terminate()
                    try:
                        process.wait(timeout=0.4)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()
                process.stdout.close()
            self.stopped(self, self.failure)

    def _exchange(self, process):
        incoming, outgoing = bytearray(), b""
        reader, writer = process.stdout.fileno(), process.stdin.fileno()
        os.set_blocking(writer, False)
        poll = select.poll()
        poll.register(reader, select.POLLIN)
        while not self.stop.is_set():
            if not outgoing:
                try:
                    outgoing = self.outbox.get_nowait()
                except queue.Empty:
                    pass
            if outgoing:
                poll.register(writer, select.POLLOUT)
            events = dict(poll.poll(20))
            if outgoing:
                poll.unregister(writer)
            if writer in events:
                try:
                    outgoing = outgoing[os.write(writer, outgoing):]
                except BlockingIOError:
                    pass
            if reader in events:
                chunk = os.read(reader, 65536)
                if not chunk:
                    return "The engine exited."
                incoming.extend(chunk)
                while (end := incoming.find(b"\n")) != -1:
                    if end > MAX_LINE:
                        return "The engine sent an oversized message."
                    line = incoming[:end]
                    del incoming[:end + 1]
                    try:
                        message = json.loads(line.decode("utf-8"))
                    except (ValueError, RecursionError):
                        return "The engine sent invalid UTF-8 or JSON."
                    if not isinstance(message, dict):
                        return "The engine sent a message that was not a JSON object."
                    if not self.dispatch(self, message):
                        return "The engine sent more updates than the host could display."
                if len(incoming) > MAX_LINE:
                    return "The engine sent an oversized message."


class EngineHost:
    """All state transitions run on the host's UI loop; only I/O uses a worker."""

    def __init__(self, directory, schedule, pipe_factory=EnginePipe, clock=time.monotonic):
        self.directory = directory.resolve()
        self.schedule = schedule
        self.pipe_factory = pipe_factory
        self.clock = clock
        self.actions = {}
        self.devices = set()
        self.pipe = None
        self.ready = False
        self.closed = False
        self.next_context = 0
        self.started_at = self.retry_at = 0
        self.globals = {"port": 2942, "passphrase": "", "demo_mode": "off"}
        self.status = "Waiting for a placed action."
        self.startup_timeout = False

    def tick(self):
        if self.closed:
            return
        now = self.clock()
        if self.pipe is not None:
            if not self.ready and now - self.started_at >= 10:
                self.status = "The engine did not request settings. Restarting…"
                self.startup_timeout = True
                self.pipe.close()
        elif self.actions and now >= self.retry_at:
            self.started_at = now
            self.startup_timeout = False
            self.status = "Starting the engine…"
            pending = threading.BoundedSemaphore(QUEUE_SIZE)

            def dispatch(pipe, message):
                if not pending.acquire(blocking=False):
                    return False

                def deliver():
                    try:
                        self.receive(pipe, message)
                    finally:
                        pending.release()

                self.schedule(deliver)
                return True

            self.pipe = self.pipe_factory(
                self.directory, dispatch, lambda *args: self.schedule(self.stopped, *args),
            )
            self.pipe.start()

    def appear(self, action):
        if self.closed:
            return
        self.next_context += 1
        action.context = f"streamcontroller-{self.next_context}"
        self.actions[action.context] = action
        self.event(action, "willAppear")
        self.tick()

    def disappear(self, action):
        self.event(action, "willDisappear")
        self.actions.pop(action.context, None)
        action.context = None
        if self.ready and action.device in self.devices and not any(
            visible.device == action.device for visible in self.actions.values()
        ):
            self.devices.remove(action.device)
            self.pipe.send({"event": "deviceDidDisconnect", "device": action.device})

    def event(self, action, kind, **extra):
        if self.ready and self.actions.get(action.context) is action:
            if kind == "willAppear" and action.device not in self.devices:
                self.devices.add(action.device)
                self.pipe.send({
                    "event": "deviceDidConnect", "device": action.device,
                    "deviceInfo": action.device_info(),
                })
            self.pipe.send(action.message(kind, extra))

    def settings_message(self):
        return {
            "event": "didReceiveGlobalSettings",
            "payload": {"settings": {
                **self.globals,
                "passphrase_from_game": False,
                "auto_profile_switch": False,
                "profile_on_launch": False,
            }},
        }

    def set_globals(self, settings):
        self.globals.update(settings)
        if self.ready:
            self.pipe.send(self.settings_message())

    def receive(self, pipe, message):
        if self.closed or self.startup_timeout or pipe is not self.pipe:
            return
        event = message.get("event")
        if event == "getGlobalSettings":
            response = self.settings_message()
            if isinstance(message.get("id"), str):
                response["id"] = message["id"]
            pipe.send(response)
            if not self.ready:
                visible = [
                    action for action in list(self.actions.values())
                    if action.sync_visibility(restore=False)
                ]
                self.ready = True
                self.status = "Engine running."
                for action in visible:
                    self.event(action, "willAppear")
            return
        if not self.ready or event not in (
            "setImage", "setTitle", "setState", "setFeedback", "setFeedbackLayout",
            "showAlert", "showOk", "setSettings", "getSettings",
        ):
            return
        context = message.get("context")
        action = self.actions.get(context) if isinstance(context, str) else None
        if action is None or not action.sync_visibility(restore=False):
            return
        if event == "getSettings":
            self.event(action, "didReceiveSettings")
        else:
            payload = message.get("payload")
            action.receive(event, payload if isinstance(payload, dict) else {})

    def stopped(self, pipe, failure):
        if pipe is self.pipe:
            self.ready = False
            self.pipe = None
            self.devices.clear()
            if failure and not self.startup_timeout:
                self.status = failure + " Restarting when an action is active…"
            for action in list(self.actions.values()):
                action.engine_stopped()
            self.retry_at = self.clock() + 1

    def close(self):
        self.closed = True
        pipe = self.pipe
        self.ready = False
        self.pipe = None
        self.actions.clear()
        self.devices.clear()
        self.globals["passphrase"] = ""
        if pipe is not None:
            pipe.close()
            pipe.thread.join(timeout=1.5)


def action_message(event, uuid, context, device, controller, coords, state, settings, extra):
    column, row = coords
    return {
        "event": event, "action": uuid, "context": context, "device": device,
        "payload": {
            "controller": controller,
            "coordinates": {"column": column, "row": row},
            "state": state,
            "settings": settings,
            "isInMultiAction": False,
            **extra,
        },
    }
