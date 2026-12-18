//! The Game key: the emblem coloured by the link and the session, or the client's or server's frame rate.

use serde_json::Value as Json;

use super::{is_low, low_of, sparkline, Link, Phase, Watch, WINDOW_SECONDS};
use crate::keys::quantum_drive::{self, draw_loop, line, Loop, BREATH_TICKS, LOOP};
use crate::keys::KeyInstance;
use crate::outbound::{DrainClass, KeyUpdate};
use crate::render::fit::Slot;
use crate::render::font::Face as FontFace;
use crate::render::gauge::{keys as gauge_keys, TextSize};
use crate::render::label::{self, Room};
use crate::render::stale::band;
use crate::render::svg::{n, Anchor, Svg};
use crate::style::{self, Face, FaceKind, Rgb, Role, Shade, Theme};
use crate::tick::RenderContext;

pub mod keys {
    pub const VIEW: &str = "gk_view";
    pub const DEMO_COLOR: &str = "gk_demo_color";
}

pub mod effect_keys {
    pub const CONNECTED: &str = "status_fx_connected";
    pub const STALE: &str = "status_fx_stale";
    pub const OFFLINE: &str = "status_fx_offline";
}

#[cfg(not(feature = "streamcontroller-package"))]
const EMBLEM: &str = include_str!("../../../../../tools/brand/stardeck_emblem.svg");
#[cfg(feature = "streamcontroller-package")]
const EMBLEM: &str = r#"<svg viewBox="0 0 96 96">
<path d="M8 49h17l10-17 13 32 12-24 8 9h20" fill="none" stroke="currentColor"
 stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

/// Ticks for one lap of the running border: 2.4 s.
pub const LAP_STEPS: u64 = 32;
// The running lap's length, as a fraction of the border.
const LAP_LENGTH: f32 = 0.14;

const BREATH: u64 = 32;
const BLINK_HALF: u64 = 6;

const MID: f32 = 72.0;
const HEAD_BASELINE: f32 = 34.0;
const HEAD_RIGHT: f32 = 124.0;
const TAG_LEFT: f32 = 86.0;

/// What the key shows while the game is in game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum View {
    #[default]
    Emblem,
    Fps,
    ServerFps,
}

impl View {
    #[must_use]
    pub fn parse(text: Option<&str>) -> Self {
        match text {
            Some("fps") => View::Fps,
            Some("sfps") => View::ServerFps,
            _ => View::Emblem,
        }
    }

    /// The view a press steps to.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            View::Emblem => View::Fps,
            View::Fps => View::ServerFps,
            View::ServerFps => View::Emblem,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            View::Emblem => "emblem",
            View::Fps => "FPS",
            View::ServerFps => "server FPS",
        }
    }
}

/// The link and the session as the key shows them; a refused passphrase draws the shared lock instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shown {
    InGame,
    Loading,
    Menu,
    Paused,
    Stale,
    Offline,
    Starting,
}

impl Shown {
    #[must_use]
    pub fn of(watch: &Watch, ctx: &RenderContext<'_>, starting: bool) -> Self {
        match watch.link(ctx) {
            Link::None(_) if starting => Shown::Starting,
            Link::None(_) => Shown::Offline,
            Link::Stale(_) => Shown::Stale,
            Link::Live => match watch.phase() {
                Phase::FrontEnd => Shown::Menu,
                Phase::Loading => Shown::Loading,
                Phase::Paused => Shown::Paused,
                Phase::InGame | Phase::Unknown => Shown::InGame,
            },
        }
    }

    /// The word in the band; STALE comes with the shared stale overlay.
    #[must_use]
    pub fn word(self) -> Option<&'static str> {
        match self {
            Shown::Loading => Some("LOADING"),
            Shown::Menu => Some("MENU"),
            Shown::Paused => Some("PAUSED"),
            Shown::Starting => Some("STARTING"),
            Shown::InGame | Shown::Stale | Shown::Offline => None,
        }
    }

    fn laps(self) -> bool {
        matches!(self, Shown::Loading | Shown::Starting)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    Steady,
    Breathe,
    Blink,
}

impl Effect {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "steady" => Effect::Steady,
            "breathe" => Effect::Breathe,
            "blink" => Effect::Blink,
            _ => return None,
        })
    }

    fn step(self, tick: u64) -> u64 {
        match self {
            Effect::Steady => 0,
            Effect::Breathe => tick % BREATH,
            Effect::Blink => u64::from((tick / BLINK_HALF).is_multiple_of(2)),
        }
    }

    /// The picture's brightness at `step`, 0–1.
    #[must_use]
    pub fn level(self, step: u64) -> f32 {
        match self {
            Effect::Steady => 1.0,
            Effect::Breathe => {
                #[allow(clippy::cast_precision_loss)] // below BREATH
                let phase = std::f32::consts::TAU * step as f32 / BREATH as f32;
                0.3 + 0.7 * (0.5 + 0.5 * phase.cos())
            }
            Effect::Blink if step == 1 => 1.0,
            Effect::Blink => 0.25,
        }
    }
}

/// The effect for a live link, a stale one and none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Effects(pub [Effect; 3]);

impl Effects {
    #[must_use]
    pub fn from_settings(settings: &Json) -> Self {
        let read = |key: &str, default: Effect| {
            style::text(settings, key)
                .and_then(Effect::parse)
                .unwrap_or(default)
        };
        Self([
            read(effect_keys::CONNECTED, Effect::Steady),
            read(effect_keys::STALE, Effect::Breathe),
            read(effect_keys::OFFLINE, Effect::Steady),
        ])
    }

    #[must_use]
    pub fn of(self, shown: Shown) -> Effect {
        match shown {
            Shown::InGame | Shown::Loading | Shown::Menu | Shown::Paused => self.0[0],
            Shown::Stale => self.0[1],
            Shown::Offline | Shown::Starting => self.0[2],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct GameKeyStyle {
    pub view: View,
    pub window: u32,
    low_fps: u32,
    low_seconds: u32,
    pub frame: bool,
    pub color: Rgb,
    pub demo_color: Rgb,
    pub label: String,
    pub label_size: TextSize,
    pub label_color: Rgb,
    pub font: FontFace,
    pub effects: Effects,
}

impl GameKeyStyle {
    #[must_use]
    pub fn from_settings(settings: &Json) -> Self {
        use super::keys as game_keys;
        let (low_fps, low_seconds) = low_of(settings);
        Self {
            view: View::parse(style::text(settings, keys::VIEW)),
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped first
            window: style::number(settings, game_keys::WINDOW)
                .map_or(WINDOW_SECONDS, |seconds| seconds.clamp(5.0, 300.0) as u32),
            low_fps: low_fps.to_bits(),
            low_seconds: low_seconds.to_bits(),
            frame: style::flag(settings, game_keys::FRAME, true),
            color: style::color(settings, game_keys::COLOR, Shade::Role(Role::Accent)),
            demo_color: style::color(settings, keys::DEMO_COLOR, Shade::Role(Role::Caution)),
            label: style::text(settings, gauge_keys::LABEL_TEXT)
                .unwrap_or("FPS")
                .to_owned(),
            label_size: label::setting(settings),
            label_color: style::color(settings, gauge_keys::LABEL_COLOR, Shade::Role(Role::Label)),
            font: style::text(settings, gauge_keys::VALUE_FONT)
                .and_then(FontFace::parse)
                .unwrap_or(FontFace::Condensed),
            effects: Effects::from_settings(settings),
        }
    }

    fn low(&self) -> (f32, f32) {
        (
            f32::from_bits(self.low_fps),
            f32::from_bits(self.low_seconds),
        )
    }
}

/// What a press does when On press sets no game action or shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Step the views from this starting view while connected; reconnect otherwise.
    Cycle(View),
    Reconnect,
}

impl Press {
    #[must_use]
    pub fn of(settings: &Json) -> Self {
        if style::text(settings, crate::press::keys::PRESS_KIND) == Some("reconnect") {
            Press::Reconnect
        } else {
            Press::Cycle(View::parse(style::text(settings, keys::VIEW)))
        }
    }
}

/// What the deck knows that the frame does not: a game launch under way, demo mode, the pressed view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inputs {
    pub starting: bool,
    pub demo: bool,
    pub chosen: Option<View>,
}

/// Everything that moves the picture on one pass, besides the frame rates themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Scene {
    pub shown: Shown,
    pub view: View,
    pub demo: bool,
    pub lap: u64,
    pub effect: Effect,
    pub effect_step: u64,
    pub low: bool,
    pub breath: u64,
}

impl Scene {
    #[must_use]
    pub fn at(
        style: &GameKeyStyle,
        watch: &Watch,
        ctx: &RenderContext<'_>,
        inputs: Inputs,
    ) -> Self {
        let shown = Shown::of(watch, ctx, inputs.starting);
        let view = if shown == Shown::InGame {
            inputs.chosen.unwrap_or(style.view)
        } else {
            View::Emblem
        };
        let (threshold, seconds) = style.low();
        let low = view == View::Fps && is_low(watch, threshold, seconds).is_some();
        let effect = style.effects.of(shown);
        Self {
            shown,
            view,
            demo: inputs.demo,
            lap: if shown.laps() {
                ctx.tick % LAP_STEPS
            } else {
                0
            },
            effect,
            effect_step: effect.step(ctx.tick),
            low,
            breath: if low {
                ctx.tick % (2 * BREATH_TICKS)
            } else {
                0
            },
        }
    }
}

#[must_use]
pub fn render(
    context: &str,
    key: &KeyInstance,
    ctx: &RenderContext<'_>,
    watch: &Watch,
    inputs: Inputs,
    already_showing: impl FnOnce(&str) -> bool,
) -> Option<KeyUpdate> {
    let style = GameKeyStyle::from_settings(&key.settings);
    let face = Face::from_settings(&key.settings, false, FaceKind::Drawn);
    let scene = Scene::at(&style, watch, ctx, inputs);
    // An emblem face follows from the scene alone; a frame-rate view hashes its drawing.
    let (digest, drawn) = if scene.view == View::Emblem {
        let digest = format!(
            "gamekey{:x}\u{1f}{}",
            style::hash_of(&(&scene, &style)),
            face.digest()
        );
        (digest, None)
    } else {
        let svg = picture(&style, &face, &scene, watch);
        (
            format!("gamekey~{:x}\u{1f}{}", svg.digest(), face.digest()),
            Some(svg),
        )
    };
    if already_showing(&digest) {
        return None;
    }
    let svg = drawn.unwrap_or_else(|| picture(&style, &face, &scene, watch));
    let image = svg
        .finish()
        .png_image_finished(&[], scene.shown == Shown::Stale)
        .ok()?;
    Some(KeyUpdate::new(
        DrainClass::Gauge,
        digest,
        vec![sd_protocol::Outbound::set_image(context, image)],
    ))
}

/// The key drawn as SVG, before rasterising; STALE's grey and bar are added after.
#[must_use]
pub fn picture(style: &GameKeyStyle, face: &Face, scene: &Scene, watch: &Watch) -> Svg {
    let theme = Theme::current();
    let mut svg = Svg::new();
    svg.face(face, face.color);
    let hue = if scene.demo {
        style.demo_color
    } else {
        style.color
    };
    let level = scene.effect.level(scene.effect_step);
    if level < 1.0 {
        svg.raw(&format!(r#"<g opacity="{level:.3}">"#));
    }
    match scene.view {
        View::Emblem => emblem_face(&mut svg, style, scene, hue, &theme),
        View::Fps | View::ServerFps => rate_face(&mut svg, style, scene, watch, hue, &theme),
    }
    if level < 1.0 {
        svg.raw("</g>");
    }
    if scene.demo && scene.view != View::Emblem {
        demo_tag(&mut svg, hue, &theme);
    }
    svg
}

fn emblem_face(svg: &mut Svg, style: &GameKeyStyle, scene: &Scene, hue: Rgb, theme: &Theme) {
    let grey = theme.get(Role::Absent);
    let (ink, word) = match scene.shown {
        Shown::Offline => (grey, None),
        Shown::Starting => (
            grey,
            Some(if scene.demo {
                hue
            } else {
                theme.get(Role::Accent)
            }),
        ),
        shown => (hue, shown.word().map(|_| hue)),
    };
    let demo_band = scene.demo && scene.shown.word().is_none() && scene.shown != Shown::Stale;
    let banded = word.is_some() || demo_band || scene.shown == Shown::Stale;
    let (size, top) = if banded { (80.0, 18.0) } else { (96.0, 24.0) };
    emblem(svg, ink, size, top);
    if let (Some(text), Some(color)) = (scene.shown.word(), word) {
        band(svg, text, color);
    } else if demo_band {
        band(svg, "DEMO", hue);
    }
    if scene.shown.laps() {
        #[allow(clippy::cast_precision_loss)] // below LAP_STEPS
        let start = scene.lap as f32 / LAP_STEPS as f32;
        let track = if scene.shown == Shown::Starting {
            0.5
        } else {
            0.35
        };
        draw_loop(svg, &Loop::Closed(ink, track), 0.0);
        svg.ring_from_top(LOOP, ink, 1.0, start, LAP_LENGTH, None);
    } else if style.frame {
        draw_loop(svg, &Loop::Closed(ink, 1.0), 0.0);
    }
}

fn emblem(svg: &mut Svg, color: Rgb, size: f32, top: f32) {
    let Some(rest) = EMBLEM.trim_start().strip_prefix("<svg") else {
        return;
    };
    svg.raw(&format!(
        r#"<svg x="{}" y="{}" width="{}" height="{}" color="{color}"{rest}"#,
        n(MID - size / 2.0),
        n(top),
        n(size),
        n(size),
    ));
}

fn demo_tag(svg: &mut Svg, color: Rgb, theme: &Theme) {
    svg.rect(TAG_LEFT, 14.0, 44.0, 18.0, 4.0, &color.to_string(), 1.0);
    svg.text_in(
        TAG_LEFT + 22.0,
        28.0,
        14.0,
        theme.get(Role::Face),
        Anchor::Middle,
        "DEMO",
        None,
        FontFace::Condensed,
        false,
    );
}

fn rate_face(
    svg: &mut Svg,
    style: &GameKeyStyle,
    scene: &Scene,
    watch: &Watch,
    hue: Rgb,
    theme: &Theme,
) {
    let server = scene.view == View::ServerFps;
    let title = if server {
        "SERVER"
    } else {
        style.label.as_str()
    };
    let right = if scene.demo {
        TAG_LEFT - 4.0
    } else {
        HEAD_RIGHT
    };
    let room = Room::below_spot(title, style.label_size, HEAD_BASELINE);
    room.header(svg, |svg| {
        label::Beside::fit(title, style.label_size, right, room.baseline).draw(
            svg,
            style.label_color,
            None,
        );
    });
    let danger = theme.get(Role::Danger);
    let ink = if scene.low { danger } else { hue };
    if watch.debug_off() {
        line(
            svg,
            style.font,
            MID,
            92.0,
            Slot::new(112.0, 26.0, 12.0),
            theme.get(Role::Absent),
            Anchor::Middle,
            "DEBUG OFF",
        );
    } else if server {
        #[allow(clippy::cast_possible_truncation)] // a server frame rate
        let fps = watch.debug().and_then(|debug| debug.server).map_or_else(
            || "--".to_owned(),
            |server| (server.fps.round() as i64).to_string(),
        );
        figure(svg, style.font, &fps, ink);
    } else {
        let fps = watch
            .fps()
            .map_or_else(|| "--".to_owned(), |fps| fps.to_string());
        line(
            svg,
            style.font,
            MID,
            90.0,
            Slot::new(100.0, 48.0, 16.0),
            ink,
            Anchor::Middle,
            &fps,
        );
        let values: Vec<f32> = watch
            .window(style.window, 0)
            .map(|sample| sample.fps)
            .collect();
        sparkline(svg, &values, (16.0, 96.0, 128.0, 118.0), ink);
        if scene.low {
            svg.rect(92.0, 96.0, 36.0, 16.0, 3.0, &danger.to_string(), 1.0);
            svg.text_in(
                110.0,
                109.0,
                13.0,
                theme.get(Role::Face),
                Anchor::Middle,
                "LOW",
                None,
                FontFace::Condensed,
                false,
            );
        }
    }
    room.end(svg);
    if scene.low {
        #[allow(clippy::cast_precision_loss)] // a slow breath, in steps
        let motion = scene.breath as f32 / (2 * BREATH_TICKS) as f32;
        draw_loop(
            svg,
            &Loop::Closed(danger, quantum_drive::breath(motion)),
            0.0,
        );
    } else if style.frame {
        draw_loop(svg, &Loop::Closed(hue, 1.0), 0.0);
    }
}

fn figure(svg: &mut Svg, font: FontFace, number: &str, color: Rgb) {
    let size = 56.0;
    let unit = 18.0;
    let width = font.width(number, size).min(84.0);
    let unit_width = FontFace::Condensed.width("FPS", unit);
    let left = MID - (width + 3.0 + unit_width) / 2.0;
    line(
        svg,
        font,
        left,
        98.0,
        Slot::new(84.0, size, 16.0),
        color,
        Anchor::Start,
        number,
    );
    svg.text_in(
        left + width + 3.0,
        98.0,
        unit,
        color,
        Anchor::Start,
        "FPS",
        None,
        FontFace::Condensed,
        false,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tick::FlashPhase;
    use sc_telemetry_proto::v1::{
        GameDebugInfo, GameFrame, GameState, ServerPerformance, TelemetryStreamResponse,
    };
    use serde_json::json;
    use std::time::Instant;

    fn frame(state: GameState, menu: bool, fps: f32, debug: bool) -> TelemetryStreamResponse {
        TelemetryStreamResponse {
            game: Some(GameFrame {
                state: state as i32,
                menu_open: menu,
                debug: debug.then(|| GameDebugInfo {
                    fps,
                    frame_time_ms: 1000.0 / fps,
                    server: Some(ServerPerformance {
                        fps: 30.0,
                        ..ServerPerformance::default()
                    }),
                    ..GameDebugInfo::default()
                }),
                ..GameFrame::default()
            }),
            ..TelemetryStreamResponse::default()
        }
    }

    fn watch_of(state: GameState, menu: bool, fps: &[f32], debug: bool) -> Watch {
        let start = Instant::now();
        let mut watch = Watch::default();
        for (index, value) in fps.iter().enumerate() {
            let at = start + super::super::SAMPLE_EVERY * u32::try_from(index).expect("few");
            watch.observe(
                Some(&frame(state, menu, *value, debug)),
                true,
                false,
                at,
                0,
                index as u64 + 1,
            );
        }
        watch
    }

    fn in_game(fps: &[f32]) -> Watch {
        watch_of(GameState::InGame, false, fps, true)
    }

    fn ctx(live: bool, stale: bool, tick: u64) -> RenderContext<'static> {
        RenderContext {
            frame: None,
            phase: FlashPhase::at(tick),
            stale,
            live,
            dead: false,
            tick,
            must_draw: false,
        }
    }

    fn drawn(settings: &Json, scene: &Scene, watch: &Watch) -> String {
        let style = GameKeyStyle::from_settings(settings);
        let face = Face::from_settings(settings, false, FaceKind::Drawn);
        picture(&style, &face, scene, watch)
            .finish()
            .as_str()
            .to_owned()
    }

    fn states() -> Vec<(Shown, Watch, RenderContext<'static>, bool)> {
        vec![
            (
                Shown::InGame,
                in_game(&[72.0; 4]),
                ctx(true, false, 0),
                false,
            ),
            (
                Shown::Loading,
                watch_of(GameState::Loading, false, &[60.0], true),
                ctx(true, false, 0),
                false,
            ),
            (
                Shown::Menu,
                watch_of(GameState::FrontEnd, false, &[60.0], true),
                ctx(true, false, 0),
                false,
            ),
            (
                Shown::Paused,
                watch_of(GameState::InGame, true, &[60.0], true),
                ctx(true, false, 0),
                false,
            ),
            (Shown::Stale, in_game(&[72.0]), ctx(true, true, 0), false),
            (
                Shown::Offline,
                Watch::default(),
                ctx(false, false, 0),
                false,
            ),
            (
                Shown::Starting,
                Watch::default(),
                ctx(false, false, 0),
                true,
            ),
        ]
    }

    #[test]
    fn every_state_draws_its_own_face_and_demo_recolours_each() {
        let settings = json!({});
        let style = GameKeyStyle::from_settings(&settings);
        let demo = Theme::current().get(Role::Caution).to_string();
        let mut digests = std::collections::HashSet::new();
        for (expected, watch, ctx, starting) in states() {
            for demo_mode in [false, true] {
                let inputs = Inputs {
                    starting,
                    demo: demo_mode,
                    chosen: None,
                };
                let scene = Scene::at(&style, &watch, &ctx, inputs);
                assert_eq!(scene.shown, expected);
                let document = drawn(&settings, &scene, &watch);
                assert!(digests.insert(document.clone()), "{expected:?} {demo_mode}");
                assert_eq!(
                    document.contains(&demo),
                    demo_mode,
                    "{expected:?}: the demo colour only in demo mode"
                );
                let tagged = demo_mode && expected.word().is_none() && expected != Shown::Stale;
                assert_eq!(
                    document.contains(">DEMO<"),
                    tagged,
                    "{expected:?}: a state word wins"
                );
                let key = KeyInstance::new(crate::keys::STATUS, "DEVICE0", settings.clone());
                let update =
                    render("k", &key, &ctx, &watch, inputs, |_| false).expect("draws every state");
                assert!(update.digest.starts_with("gamekey"), "{}", update.digest);
            }
        }
    }

    #[test]
    fn the_band_carries_the_state_word_and_stale_takes_the_shared_overlay() {
        let settings = json!({});
        let style = GameKeyStyle::from_settings(&settings);
        for (shown, watch, ctx, starting) in states() {
            let inputs = Inputs {
                starting,
                ..Inputs::default()
            };
            let document = drawn(&settings, &Scene::at(&style, &watch, &ctx, inputs), &watch);
            for word in ["LOADING", "MENU", "PAUSED", "STARTING", "STALE"] {
                assert_eq!(
                    document.contains(&format!(">{word}<")),
                    shown.word() == Some(word),
                    "{shown:?} {word}"
                );
            }
        }
        let watch = in_game(&[72.0]);
        let key = KeyInstance::new(crate::keys::STATUS, "DEVICE0", settings);
        let stale = render(
            "k",
            &key,
            &ctx(true, true, 0),
            &watch,
            Inputs::default(),
            |_| false,
        )
        .expect("draws");
        let fresh = render(
            "k",
            &key,
            &ctx(true, false, 0),
            &watch,
            Inputs::default(),
            |_| false,
        )
        .expect("draws");
        assert_ne!(stale.commands, fresh.commands);
    }

    #[test]
    fn starting_has_a_grey_emblem_and_an_accent_word() {
        let theme = Theme::current();
        let style = GameKeyStyle::from_settings(&json!({}));
        let inputs = Inputs {
            starting: true,
            ..Inputs::default()
        };
        let watch = Watch::default();
        let document = drawn(
            &json!({}),
            &Scene::at(&style, &watch, &ctx(false, false, 0), inputs),
            &watch,
        );
        assert!(document.contains(&format!(r#"color="{}""#, theme.get(Role::Absent))));
        assert!(document.contains(&format!(
            r#"fill="{}" text-anchor="middle" letter-spacing="2">STARTING"#,
            theme.get(Role::Accent)
        )));
    }

    #[test]
    fn the_loading_and_starting_laps_run_and_other_states_hold_still() {
        let still = json!({ "status_fx_stale": "steady" });
        let style = GameKeyStyle::from_settings(&still);
        for (shown, watch, _, starting) in states() {
            let inputs = Inputs {
                starting,
                ..Inputs::default()
            };
            let live = shown != Shown::Offline && shown != Shown::Starting;
            let stale = shown == Shown::Stale;
            let early = Scene::at(&style, &watch, &ctx(live, stale, 3), inputs);
            let later = Scene::at(&style, &watch, &ctx(live, stale, 11), inputs);
            let a = drawn(&still, &early, &watch);
            let b = drawn(&still, &later, &watch);
            assert_eq!(a != b, shown.laps(), "{shown:?}");
        }
    }

    #[test]
    fn the_frame_rate_views_show_only_in_game() {
        let style = GameKeyStyle::from_settings(&json!({ "gk_view": "fps" }));
        for (shown, watch, ctx, starting) in states() {
            let inputs = Inputs {
                starting,
                ..Inputs::default()
            };
            let scene = Scene::at(&style, &watch, &ctx, inputs);
            let expected = if shown == Shown::InGame {
                View::Fps
            } else {
                View::Emblem
            };
            assert_eq!(scene.view, expected, "{shown:?}");
        }
    }

    #[test]
    fn the_fps_view_shows_the_rate_its_trace_and_the_low_alarm() {
        let settings = json!({ "gk_view": "fps" });
        let style = GameKeyStyle::from_settings(&settings);
        let watch = in_game(&[72.0; 8]);
        let scene = Scene::at(&style, &watch, &ctx(true, false, 0), Inputs::default());
        let document = drawn(&settings, &scene, &watch);
        assert!(document.contains(">72<"), "{document}");
        assert!(document.contains("<path d=\"M"), "a trace");
        assert!(!document.contains(">LOW<"));
        label::assert_centred(&document, "FPS", label::STANDARD.0);

        let low = in_game(&[20.0; 20]);
        let scene = Scene::at(&style, &low, &ctx(true, false, 0), Inputs::default());
        assert!(scene.low);
        let document = drawn(&settings, &scene, &low);
        assert!(document.contains(">LOW<"));
        assert!(document.contains(&Theme::current().get(Role::Danger).to_string()));
        let breathing = Scene::at(&style, &low, &ctx(true, false, 9), Inputs::default());
        assert_ne!(
            drawn(&settings, &breathing, &low),
            document,
            "the frame breathes"
        );
    }

    #[test]
    fn a_label_that_would_shrink_centres_in_the_free_span() {
        let watch = in_game(&[72.0; 8]);
        let demo = Inputs {
            demo: true,
            ..Inputs::default()
        };
        for (view, title) in [("fps", "FPS"), ("sfps", "SERVER")] {
            let settings = json!({ "gk_view": view });
            let style = GameKeyStyle::from_settings(&settings);
            let scene = Scene::at(&style, &watch, &ctx(true, false, 0), demo);
            let document = drawn(&settings, &scene, &watch);
            label::assert_in_free_span(&document, title, TAG_LEFT - 4.0);
        }
    }

    #[test]
    fn the_server_view_shows_the_server_rate() {
        let settings = json!({ "gk_view": "sfps" });
        let style = GameKeyStyle::from_settings(&settings);
        let watch = in_game(&[72.0; 4]);
        let scene = Scene::at(&style, &watch, &ctx(true, false, 0), Inputs::default());
        let document = drawn(&settings, &scene, &watch);
        assert!(document.contains(">SERVER<"));
        assert!(document.contains(">FPS<"));
        assert!(!document.contains(">LOW<"));
    }

    #[test]
    fn without_debug_statistics_both_views_read_debug_off() {
        let watch = watch_of(GameState::InGame, false, &[60.0], false);
        for view in ["fps", "sfps"] {
            let settings = json!({ "gk_view": view });
            let style = GameKeyStyle::from_settings(&settings);
            let scene = Scene::at(&style, &watch, &ctx(true, false, 0), Inputs::default());
            assert!(
                drawn(&settings, &scene, &watch).contains("DEBUG OFF"),
                "{view}"
            );
        }
    }

    #[test]
    fn a_press_steps_through_the_views_and_back() {
        assert_eq!(View::Emblem.next(), View::Fps);
        assert_eq!(View::Fps.next(), View::ServerFps);
        assert_eq!(View::ServerFps.next(), View::Emblem);
        let style = GameKeyStyle::from_settings(&json!({}));
        let watch = in_game(&[72.0; 4]);
        let chosen = Inputs {
            chosen: Some(View::ServerFps),
            ..Inputs::default()
        };
        assert_eq!(
            Scene::at(&style, &watch, &ctx(true, false, 0), chosen).view,
            View::ServerFps
        );
    }

    #[test]
    fn old_status_settings_keep_their_effects_and_see_through() {
        let settings = json!({
            "status_fx_connected": "blink",
            "status_fx_stale": "steady",
            "status_fx_offline": "breathe",
            "see_through": true,
        });
        let style = GameKeyStyle::from_settings(&settings);
        assert_eq!(
            style.effects,
            Effects([Effect::Blink, Effect::Steady, Effect::Breathe])
        );
        let watch = in_game(&[72.0]);
        let on = Scene::at(&style, &watch, &ctx(true, false, 0), Inputs::default());
        let off = Scene::at(&style, &watch, &ctx(true, false, 6), Inputs::default());
        assert!(on.effect.level(on.effect_step) > off.effect.level(off.effect_step));
        let offline = Watch::default();
        let a = Scene::at(&style, &offline, &ctx(false, false, 0), Inputs::default());
        let b = Scene::at(&style, &offline, &ctx(false, false, 8), Inputs::default());
        assert!(
            a.effect.level(a.effect_step) > b.effect.level(b.effect_step),
            "breathes"
        );
        let document = drawn(&settings, &on, &watch);
        assert!(
            !document.contains(r#"<rect width="144" height="144""#),
            "see-through paints no face"
        );

        let defaults = Effects::from_settings(&json!({}));
        assert_eq!(defaults.of(Shown::InGame), Effect::Steady);
        assert_eq!(defaults.of(Shown::Stale), Effect::Breathe);
        assert_eq!(defaults.of(Shown::Starting), Effect::Steady);
    }

    #[test]
    fn a_steady_emblem_is_drawn_once() {
        let key = KeyInstance::new(crate::keys::STATUS, "DEVICE0", json!({}));
        let watch = in_game(&[72.0]);
        let first = render(
            "k",
            &key,
            &ctx(true, false, 0),
            &watch,
            Inputs::default(),
            |_| false,
        )
        .expect("draws");
        assert!(render(
            "k",
            &key,
            &ctx(true, false, 5),
            &watch,
            Inputs::default(),
            |digest| digest == first.digest
        )
        .is_none());
    }

    fn fps_document(size: &str, watch: &Watch) -> String {
        let settings = json!({ "gk_view": "fps", "label_size": size });
        let style = GameKeyStyle::from_settings(&settings);
        let scene = Scene::at(&style, watch, &ctx(true, false, 0), Inputs::default());
        drawn(&settings, &scene, watch)
    }

    #[test]
    fn the_fps_label_obeys_an_explicit_size_and_clears_the_body() {
        let watch = in_game(&[72.0; 8]);
        for (size, nominal) in [("s", 16.0), ("m", 20.0), ("l", 26.0), ("xl", 32.0)] {
            assert_eq!(
                label::size_of(&fps_document(size, &watch), "FPS"),
                nominal,
                "{size}"
            );
        }
        label::assert_clear(&fps_document("xl", &watch), "FPS");
        label::assert_clear(&fps_document("xl", &in_game(&[12.0; 40])), "FPS");
    }
}
