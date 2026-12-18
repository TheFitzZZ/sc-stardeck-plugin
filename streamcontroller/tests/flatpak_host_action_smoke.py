"""Fake deck and cached page for the real Flatpak ActionCore smoke test."""

import base64
import io
from types import SimpleNamespace as Stub


PLUGIN = "com_thefitzzz_flighttelemetrydeck"


class FixturePipe:
    def __init__(self, _root, dispatch, _stopped):
        self.dispatch = dispatch
        self.messages = []
        self.thread = Stub(join=lambda **kwargs: None)

    def start(self):
        pass

    def send(self, message):
        self.messages.append(message)

    def close(self):
        pass


def exercise_host(plugin):
    import globals as gl
    from gi.repository import Adw, GLib
    from PIL import Image
    from src.Signals.Signals import ChangePage
    from src.backend.DeckManagement.InputIdentifier import Input

    plugin.host.pipe_factory = FixturePipe

    def pump():
        loop = GLib.MainContext.default()
        while loop.pending():
            loop.iteration(False)

    key, dial = Input.Key("0x0"), Input.Dial("1")
    faces = []
    permission = Stub(get_image_control_index=lambda: 0, get_label_control_index=lambda i: 0)
    state = Stub(
        state=0, action_permission_manager=permission,
        label_manager=Stub(set_action_label=lambda **kwargs: None),
        layout_manager=Stub(set_action_layout=lambda *args, **kwargs: None),
        set_image=lambda image, **kwargs: faces.append(image),
    )
    slot = Stub(
        state=0, states={0: state}, update=lambda: None,
        press_state=False, down_start_time=None,
        get_touch_screen=lambda: Stub(get_dial_image_area=lambda ident: (200, 0, 400, 100)),
        identifier=key,
    )
    state.controller_input = slot
    actions = {}
    page = Stub(
        dict={}, action_objects={}, get_all_actions=lambda: list(actions.values()),
        get_all_actions_for_input=lambda ident, state: [actions[ident]], get_action_settings=lambda **kwargs: {},
    )
    deck = Stub(
        active=page, safe_serial_number=lambda: "test", get_input=lambda ident: slot,
        get_alive=lambda: True, screen_saver=Stub(showing=False),
        deck=Stub(key_layout=lambda: (2, 4), deck_type=lambda: "Stream Deck +"),
    )
    deck.get_page_for_input = lambda ident: deck.active
    page.deck_controller = deck
    slot.deck_controller = deck
    try:
        assert isinstance(plugin.get_settings_area(), Adw.PreferencesGroup)
        for ident, suffix in [(key, "trigger"), (dial, "encoder-instruments")]:
            holder = plugin.action_holders[f"{PLUGIN}::{suffix}"]
            action = holder.init_and_get_action(deck, page, 0, ident)
            actions[ident] = action
            action.on_ready_called = True
            action.on_ready()
        key_action, dial_action = actions[key], actions[dial]
        assert isinstance(key_action.get_custom_config_area(), Adw.PreferencesGroup)
        pump()
        pipe = plugin.host.pipe
        pipe.dispatch(pipe, {"event": "getGlobalSettings", "id": "startup"})
        pump()
        assert [msg["event"] for msg in pipe.messages[:4]] == [
            "didReceiveGlobalSettings", "deviceDidConnect", "willAppear", "willAppear",
        ]
        assert pipe.messages[1]["deviceInfo"]["type"] == 7

        # The host dispatches edges on separate threads; test each missing or reordered release.
        key_action._raw_event_callback(Input.Key.Events.UP)
        key_action._raw_event_callback(Input.Key.Events.DOWN)
        pump()
        assert [msg["event"] for msg in pipe.messages[4:]] == ["keyDown", "keyUp"]
        slot.down_start_time = 1
        dial_action._raw_event_callback(Input.Dial.Events.DOWN)
        dial_action._raw_event_callback(Input.Dial.Events.TURN_CCW)
        pump()
        slot.down_start_time = None
        plugin.tick()
        dial_action._raw_event_callback(Input.Dial.Events.UP)
        dial_action._raw_event_callback(Input.Dial.Events.LONG_TOUCH_PRESS, {"x": 300, "y": 20})
        pump()
        assert [msg["event"] for msg in pipe.messages[6:]] == ["dialDown", "dialRotate", "dialUp", "touchTap"]
        assert pipe.messages[7]["payload"]["ticks"] == -1 and pipe.messages[7]["payload"]["pressed"]
        assert pipe.messages[-1]["payload"]["tapPos"] == [100, 20] and pipe.messages[-1]["payload"]["hold"]

        with io.BytesIO() as data:
            Image.new("RGBA", (200, 100), "green").save(data, format="PNG")
            uri = "data:image/png;base64," + base64.b64encode(data.getvalue()).decode()
        before = len(faces)
        for action, event, field in [(key_action, "setImage", "image"), (dial_action, "setFeedback", "instrument")]:
            pipe.dispatch(pipe, {"event": event, "context": action.context, "payload": {field: uri}})
        pump()
        assert len(faces[before:]) == 2 and all(face is not None for face in faces[before:])

        old_context = key_action.context
        deck.active = Stub()
        gl.signal_manager.trigger_signal(ChangePage, deck, "first", "other")
        pump()
        assert key_action.context is None and dial_action.context is None
        assert [msg["event"] for msg in pipe.messages[-3:]] == [
            "willDisappear", "willDisappear", "deviceDidDisconnect",
        ]
        count = len(faces)
        pipe.dispatch(pipe, {"event": "setImage", "context": old_context, "payload": {"image": uri}})
        pump()
        assert len(faces) == count
        deck.active = page
        gl.signal_manager.trigger_signal(ChangePage, deck, "other", "first")
        pump()
        assert key_action.context is not None and key_action.context != old_context
        print(f"StreamController {gl.app_version}: real ActionCore, simulated keys/dials/touch and cached pages passed")
    finally:
        plugin.close()
