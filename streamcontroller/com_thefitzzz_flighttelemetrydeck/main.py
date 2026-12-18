import atexit
import json
import weakref
from pathlib import Path

import globals as gl
from gi.repository import Adw, GLib, Gtk
from PIL import Image, ImageDraw
from src.Signals.Signals import AppQuit, ChangePage
from src.backend.DeckManagement.InputIdentifier import Input
from src.backend.PluginManager.ActionCore import ActionCore
from src.backend.PluginManager.ActionHolder import ActionHolder
from src.backend.PluginManager.ActionInputSupport import ActionInputSupport
from src.backend.PluginManager.EventAssigner import EventAssigner
from src.backend.PluginManager.PluginBase import PluginBase

from .bridge import EngineHost, PLUG_IN, action_message
from .media import asset_path, image_media


ROOT = Path(__file__).resolve().parent
ASSETS = ROOT / "stardeck-assets"
KEY_EVENTS = {Input.Key.Events.DOWN: "keyDown", Input.Key.Events.UP: "keyUp"}
DIAL_EVENTS = {
    Input.Dial.Events.DOWN: "dialDown",
    Input.Dial.Events.UP: "dialUp",
    Input.Dial.Events.TURN_CW: "dialRotate",
    Input.Dial.Events.TURN_CCW: "dialRotate",
    Input.Dial.Events.SHORT_TOUCH_PRESS: "touchTap",
    Input.Dial.Events.LONG_TOUCH_PRESS: "touchTap",
}


def schedule(callback, *args):
    def run():
        callback(*args)
        return GLib.SOURCE_REMOVE

    return GLib.idle_add(run)


def read_json(path):
    if path is not None:
        with path.open(encoding="utf-8") as file:
            return json.load(file)
    return {}


class DeckAction(ActionCore):
    def __init__(self, **kwargs):
        super().__init__(**kwargs)
        self.definition, self.schema = self.plugin_base.catalog[self.action_id]
        self.uuid = self.definition["UUID"]
        self.context = None
        serial = self.deck_controller.safe_serial_number()
        self.device = f"streamcontroller-{serial if serial != 'unknown' else id(self.deck_controller)}"
        self.encoder = isinstance(self.input_ident, Input.Dial)
        self.has_configuration = bool(self.schema)
        self.allow_event_configuration = False
        self.removed = False
        self.pressed = False
        self.visual_state = 0
        self.images = {}
        self.titles = {}
        self.feedback = None
        for event in DIAL_EVENTS if self.encoder else KEY_EVENTS:
            self.add_event_assigner(EventAssigner(
                id=str(event), ui_label=str(event), default_events=[event],
                callback=lambda data, event=event: schedule(self.forward_input, event, data),
            ))

    @property
    def host(self):
        return self.plugin_base.host

    def on_ready(self):
        schedule(self.plugin_base.track, self)

    def on_update(self):
        schedule(self.sync_visibility)

    def on_remove(self):
        self.on_removed_from_cache()

    def on_removed_from_cache(self):
        self.removed = True
        schedule(self.sync_visibility)

    def is_active(self):
        if self.removed or not self.on_ready_called or self.page is None:
            return False
        controller = self.deck_controller
        if not controller.get_alive() or controller.screen_saver.showing:
            return False
        if controller.get_page_for_input(self.input_ident) is not self.page:
            return False
        slot = self.get_input()
        return (
            slot is not None
            and slot.state == self.state
            and self in self.page.get_all_actions_for_input(self.input_ident, self.state)
        )

    def sync_visibility(self, restore=True):
        active = not self.host.closed and self.is_active()
        if active and self.context is None:
            self.host.appear(self)
            self.render()
        elif not active and self.context is not None:
            self.host.disappear(self)
            self.pressed = False
        elif active and restore:
            self.render()
        return active

    def message(self, event, extra):
        coords = (self.input_ident.index, 0) if self.encoder else self.input_ident.coords
        return action_message(
            event, self.uuid, self.context, self.device, "Encoder" if self.encoder else "Keypad",
            coords, self.visual_state, self.get_settings(), extra,
        )

    def device_info(self):
        deck = self.deck_controller.deck
        rows, columns = deck.key_layout()
        name = deck.deck_type()
        return {
            "name": name,
            "size": {"columns": columns, "rows": rows},
            "type": 7 if name == "Stream Deck +" else 0,
        }

    def engine_stopped(self):
        self.pressed = False
        self.images.clear()
        self.titles.clear()
        self.feedback = None
        self.visual_state = 0
        if self.is_active():
            self.render()

    def release(self):
        if self.pressed:
            self.pressed = False
            self.host.event(self, "dialUp" if self.encoder else "keyUp")

    def reconcile_press(self):
        if self.pressed:
            slot = self.get_input()
            physically_pressed = slot.down_start_time is not None if self.encoder else slot.press_state
            if not physically_pressed:
                self.release()

    def forward_input(self, event, data):
        if not self.sync_visibility(restore=False) or not self.host.ready:
            self.pressed = False
            return
        kind = (DIAL_EVENTS if self.encoder else KEY_EVENTS)[event]
        if kind in ("keyDown", "dialDown"):
            if not self.pressed:
                self.pressed = True
                self.host.event(self, kind)
                # Down and up travel on independent StreamController event threads.
                self.reconcile_press()
            return
        elif kind in ("keyUp", "dialUp"):
            self.release()
            return
        extra = {}
        if kind == "dialRotate":
            # The host supplies direction only, not the hardware's tick magnitude.
            self.reconcile_press()
            extra = {"ticks": 1 if event == Input.Dial.Events.TURN_CW else -1, "pressed": self.pressed}
        elif kind == "touchTap":
            position = [100, 50]
            touchscreen = self.get_input().get_touch_screen()
            if touchscreen is not None and data and "x" in data and "y" in data:
                x1, y1, x2, y2 = touchscreen.get_dial_image_area(self.input_ident)
                position = [
                    max(0, min(pixels - 1, int((data[axis] - low) * pixels / max(1, high - low))))
                    for axis, low, high, pixels in (("x", x1, x2, 200), ("y", y1, y2, 100))
                ]
            extra = {"tapPos": position, "hold": event == Input.Dial.Events.LONG_TOUCH_PRESS}
        self.host.event(self, kind, **extra)

    def receive(self, event, payload):
        try:
            self.apply_message(event, payload)
        except (OSError, ValueError, Image.DecompressionBombError):
            self.host.status = "Engine running; an invalid display message was ignored."

    def apply_message(self, event, payload):
        if event in ("setImage", "setTitle"):
            is_image = event == "setImage"
            items = self.images if is_image else self.titles
            value = payload.get("image" if is_image else "title")
            state = payload.get("state")
            value = image_media(ASSETS, value) if is_image else value if isinstance(value, str) else None
            if state is None:
                items.clear()
            if state is None or type(state) is int and state >= 0:
                items[state] = value
        elif event == "setState":
            state = payload.get("state")
            if type(state) is int and state >= 0:
                self.visual_state = state
        elif event == "setFeedbackLayout":
            # The engine's instrument layout is a single segment-wide pixmap.
            self.feedback = None
        elif event == "setFeedback":
            if self.encoder and "instrument" in payload:
                self.feedback = image_media(ASSETS, payload["instrument"])
        elif event == "showAlert":
            self.show_error(duration=1)
            return
        elif event == "showOk":
            icon = Image.new("RGBA", (72, 72))
            ImageDraw.Draw(icon).line([(17, 38), (31, 51), (56, 23)], fill="#66e080", width=6)
            self.show_overlay(icon, duration=1)
            return
        elif event == "setSettings":
            if self.get_settings() != payload:
                self.set_settings(payload)
            return
        self.render()

    def render(self):
        states = self.definition.get("States", [])
        state = self.visual_state
        default = states[state] if state < len(states) else {}
        source = self.feedback or self.images.get(state, self.images.get(None))
        if self.has_image_control():
            if isinstance(source, Image.Image):
                self.set_media(image=source, update=False)
            else:
                path = source or asset_path(ASSETS, default.get("Image"))
                self.set_media(media_path=str(path) if path else None, update=False)
        title = self.titles.get(state, self.titles.get(None))
        self.set_bottom_label(title or "", update=False)
        self.get_input().update()

    def get_custom_config_area(self):
        if not self.schema:
            return None
        group = Adw.PreferencesGroup(description="Leave a field blank to use the engine default.")
        values = self.get_settings()
        readers = {}
        for key, spec in self.schema.items():
            label = spec.get("title", key)
            kind = spec.get("type")
            if kind == "boolean":
                row = Adw.ComboRow(title=label, model=Gtk.StringList.new(["Default", "Yes", "No"]))
                row.set_selected(1 if values.get(key) is True else 2 if values.get(key) is False else 0)
                readers[key] = lambda row=row: (None, True, False)[row.get_selected()]
            else:
                row = Adw.EntryRow(title=label)
                if key in values:
                    row.set_text(str(values[key]))
                choices = [choice for choice in spec.get("oneOf", []) if "const" in choice]
                if choices:
                    names = ["Choose a value…"] + [str(choice["title"]) for choice in choices]
                    selector = Adw.ComboRow(title=f"{label} choices", model=Gtk.StringList.new(names))
                    selector.set_enable_search(True)

                    def choose(selector, _prop, row=row, choices=choices):
                        index = selector.get_selected()
                        if 1 <= index <= len(choices):
                            row.set_text(str(choices[index - 1]["const"]))
                            selector.set_selected(0)

                    selector.connect("notify::selected", choose)
                    group.add(selector)
                readers[key] = lambda row=row, spec=spec: read_entry(row, spec)
            row.set_tooltip_text(spec.get("description", ""))
            group.add(row)

        def apply():
            if self.removed or self.page is None:
                return
            settings = dict(self.get_settings())
            for key, reader in readers.items():
                new_value = reader()
                if new_value is None:
                    settings.pop(key, None)
                else:
                    settings[key] = new_value
            if settings != self.get_settings():
                self.set_settings(settings)
                if self.sync_visibility(restore=False):
                    self.host.event(self, "didReceiveSettings")

        add_apply(group, apply)
        return group


def read_entry(row, spec):
    text = row.get_text().strip()
    if not text:
        return None
    if spec.get("type") == "integer":
        try:
            value = int(text)
        except ValueError:
            raise ValueError(f"{row.get_title()} requires a whole number.") from None
        if not spec.get("minimum", value) <= value <= spec.get("maximum", value):
            raise ValueError(f"{row.get_title()} is outside its allowed range.")
        return value
    if len(text) > spec.get("maxLength", len(text)):
        raise ValueError(f"{row.get_title()} is too long.")
    return text


def add_apply(group, callback):
    row = Adw.ActionRow(title="Apply settings")
    button = Gtk.Button(label="Apply", valign=Gtk.Align.CENTER)
    row.add_suffix(button)
    group.add(row)

    def pressed(_button):
        try:
            callback()
        except ValueError as error:
            row.set_subtitle(str(error))
        else:
            row.set_subtitle("Applied")

    button.connect("clicked", pressed)


class FlightTelemetryDeck(PluginBase):
    def __init__(self):
        super().__init__(use_legacy_locale=False)
        self.register()
        self.host = EngineHost(ROOT, schedule)
        self.actions = weakref.WeakSet()
        self.status_rows = set()
        self.catalog = {}
        self.timer = None
        if not self.registered:
            return
        for definition in read_json(asset_path(ASSETS, "manifest.json")).get("Actions", []):
            uuid = definition["UUID"]
            suffix = uuid.removeprefix(PLUG_IN + ".")
            if suffix == uuid or suffix == "page-nav":
                continue
            controller = definition.get("Controllers", ["Keypad"])[0]
            encoder = controller == "Encoder"
            supported = {kind: ActionInputSupport.UNSUPPORTED for kind in Input.All}
            supported[Input.Dial if encoder else Input.Key] = ActionInputSupport.SUPPORTED
            holder = ActionHolder(
                plugin_base=self, action_id_suffix=suffix, action_core=DeckAction,
                action_name=definition["Name"] + (" (Dial)" if encoder else ""),
                icon=Gtk.Image(icon_name="input-dialpad-symbolic" if encoder else "utilities-system-monitor-symbolic"),
                action_support=supported, description=definition.get("Tooltip"),
            )
            schema = read_json(asset_path(ASSETS, definition.get("SettingsSchema"))).get("properties", {})
            self.catalog[holder.action_id] = (definition, schema)
            self.add_action_holder(holder)
        self.has_plugin_settings = True
        self.timer = GLib.timeout_add(150, self.tick)
        gl.signal_manager.connect_signal(ChangePage, self.page_changed)
        gl.signal_manager.connect_signal(AppQuit, self.close)
        atexit.register(self.host.close)

    def get_selector_icon(self):
        return Gtk.Image(icon_name="utilities-system-monitor-symbolic")

    def track(self, action):
        if not self.host.closed and not action.removed:
            self.actions.add(action)
            action.sync_visibility(restore=False)

    def page_changed(self, _controller, _old, _new):
        self.tick()
        return GLib.SOURCE_REMOVE

    def tick(self):
        for action in list(self.actions):
            if action.sync_visibility(restore=False):
                action.reconcile_press()
        self.host.tick()
        for row in self.status_rows:
            if row.get_subtitle() != self.host.status:
                row.set_subtitle(self.host.status)
        return GLib.SOURCE_CONTINUE

    def close(self):
        if self.timer is not None:
            GLib.source_remove(self.timer)
            self.timer = None
        self.host.close()

    def on_uninstall(self):
        self.close()
        super().on_uninstall()

    def get_settings_area(self):
        group = Adw.PreferencesGroup(
            title="Connection for Star Citizen",
            description="Unofficial plugin. Settings are kept only until StreamController exits. "
                        "Enter the in-game telemetry passphrase again after restarting.",
        )
        if not self.catalog:
            group.add(Adw.ActionRow(title="Action catalog missing; install the complete package."))
        status = Adw.ActionRow(title="Backend status", subtitle=self.host.status)
        status.connect("realize", self.status_rows.add)
        status.connect("unrealize", self.status_rows.discard)
        group.add(status)
        port = Adw.EntryRow(title="Local telemetry port")
        port.set_text(str(self.host.globals["port"]))
        group.add(port)
        passphrase = Adw.PasswordEntryRow(title="Telemetry passphrase")
        passphrase.set_text(self.host.globals["passphrase"])
        group.add(passphrase)
        demo = Adw.SwitchRow(title="Demo mode (does not need the game)")
        demo.set_active(self.host.globals["demo_mode"] == "data")
        group.add(demo)

        def apply():
            self.host.set_globals({
                "port": read_entry(port, {"type": "integer", "minimum": 1, "maximum": 65535}) or 2942,
                "passphrase": passphrase.get_text(),
                "demo_mode": "data" if demo.get_active() else "off",
            })

        add_apply(group, apply)
        return group
