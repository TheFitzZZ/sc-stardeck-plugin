//! Global and per-key settings, parsed defensively: a bad value is a complaint plus a default.

use std::net::IpAddr;

use serde_json::Value;

use crate::keys::annunciator::keys as ann_keys;
use crate::keys::boost::{keys as boost_keys, BoostStyle};
use crate::keys::flight::keys as flight_keys;
use crate::keys::game::key::{effect_keys as status_keys, keys as game_key_keys};
use crate::keys::game::keys as game_keys;
use crate::keys::instruments::flight_dial::keys as flight_dial_keys;
use crate::keys::instruments::mission::keys as mission_dial_keys;
use crate::keys::instruments::navigation::keys as nav_dial_keys;
use crate::keys::instruments::pilot::keys as pilot_dial_keys;
use crate::keys::instruments::ship_dial::keys as ship_dial_keys;
use crate::keys::instruments::{keys as instruments_keys, Look as InstrumentsLook};
use crate::keys::master_mode::keys as master_keys;
use crate::keys::mission::keys as mission_keys;
use crate::keys::navigation::keys as nav_key_keys;
use crate::keys::operator_mode::keys as operator_keys;
use crate::keys::page_nav::keys as nav_keys;
use crate::keys::pilot::keys as pilot_keys;
use crate::keys::quantum_drive::keys as quantum_keys;
use crate::keys::ship::keys as ship_keys;
use crate::log::LogLevel;
use crate::number::keys as number_keys;
use crate::press::{keys as press_keys, PressAction, PressSettings};
use crate::render::gauge::{keys as gauge_keys, GaugeStyle, Layout};
use crate::render::toggle::{keys as toggle_keys, ToggleStyle};
use crate::render::trigger_face::{keys as trigger_keys, TriggerStyle};
use crate::render::zones::{keys as zone_keys, Thresholds};
use crate::style::{
    Face, FaceKind, Role, Shade, ART_BLEND, BACKGROUND, BG_COLOR, BG_OPACITY, DEAD_TINT,
    SEE_THROUGH,
};

pub const DEFAULT_HOST: &str = "127.0.0.1";

pub const DEFAULT_PORT: u16 = 2942;

pub const AUTO_PROFILE_SWITCH: &str = "auto_profile_switch";

pub const AUTO_PROFILE_SWITCH_PROMPTED: &str = "auto_profile_switch_prompted";

/// Seconds the death tint holds without a respawn; `0` waits indefinitely.
pub const DEAD_TIMEOUT: &str = "dead_timeout";

pub const KEY_INTRO: &str = "key_intro";
pub const KEY_INTRO_SPEED: &str = "key_intro_speed";
pub const KEY_INTRO_DIRECTION: &str = "key_intro_direction";
pub const KEY_INTRO_SIZE: &str = "key_intro_size";
pub const KEY_INTRO_COLOR: &str = "key_intro_color";
pub const KEY_INTRO_WAVE: &str = "key_intro_wave";

/// Read only to migrate `seat` to a crew row that follows the pilot seat.
pub const PROFILE_FLIGHT_WHEN: &str = "profile_flight_when";
pub const PROFILE_FLIGHT_PAGE: &str = "profile_flight_page";
pub const PROFILE_SPACE_PAGE: &str = "profile_space_page";
pub const PROFILE_CREW_PAGE: &str = "profile_crew_page";
pub const PROFILE_GUNNER_PAGE: &str = "profile_gunner_page";
pub const PROFILE_ON_FOOT_PAGE: &str = "profile_on_foot_page";
pub const PROFILE_EVA_PAGE: &str = "profile_eva_page";
pub const PROFILE_MINING_PAGE: &str = "profile_mining_page";
pub const PROFILE_SALVAGE_PAGE: &str = "profile_salvage_page";
pub const PROFILE_SCANNING_PAGE: &str = "profile_scanning_page";
pub const PROFILE_SUBMODES_FROM_CREW: &str = "profile_submodes_from_crew";
pub const PROFILE_SWITCH_DELAY: &str = "profile_switch_delay";
pub const PROFILE_ALTITUDE_DELAY: &str = "profile_altitude_delay";
pub const PROFILE_MANUAL: &str = "profile_manual";
pub const PROFILE_MANUAL_RETURN: &str = "profile_manual_return";
pub const PROFILE_DECKS_OFF: &str = "profile_decks_off";
pub const PROFILE_ON_LAUNCH: &str = "profile_on_launch";
/// Device ids whose StarDeck profile the app is known to hold.
pub const INSTALLED_DECKS: &str = "installed_decks";
pub const PASSPHRASE_FROM_GAME: &str = "passphrase_from_game";

pub const TERRAIN_CAUTION: &str = "terrain_caution";
pub const TERRAIN_WARNING: &str = "terrain_warning";
pub const TERRAIN_CRITICAL: &str = "terrain_critical";
pub const TERRAIN_WHEN: &str = "terrain_when";

/// The telemetry passphrase. Never log its value.
pub const PASSPHRASE: &str = "passphrase";
pub const DEMO_MODE: &str = "demo_mode";

/// When the flight dial's TERRAIN chip shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum TerrainWhen {
    #[default]
    Descending,
    NotLanded,
    Always,
    Off,
}

impl TerrainWhen {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "descending" => Some(Self::Descending),
            "not_landed" => Some(Self::NotLanded),
            "always" => Some(Self::Always),
            "off" => Some(Self::Off),
            _ => None,
        }
    }
}

/// Plugin-wide terrain warning: whole-metre height levels, `critical <= warning <= caution`, and when it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TerrainConfig {
    pub caution: u16,
    pub warning: u16,
    pub critical: u16,
    pub when: TerrainWhen,
}

impl Default for TerrainConfig {
    fn default() -> Self {
        Self {
            caution: 800,
            warning: 500,
            critical: 100,
            when: TerrainWhen::Descending,
        }
    }
}

impl TerrainConfig {
    const MAX_METRES: f64 = 1000.0;

    /// Heights clamp to 0-1000 m and sort; an unknown `terrain_when` reads as descending.
    #[must_use]
    pub fn parse(settings: &Value) -> Self {
        let defaults = Self::default();
        let height = |key: &str, default: u16| -> u16 {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped first
            crate::style::number(settings, key).map_or(default, |metres| {
                metres.clamp(0.0, Self::MAX_METRES).round() as u16
            })
        };
        let mut heights = [
            height(TERRAIN_CRITICAL, defaults.critical),
            height(TERRAIN_WARNING, defaults.warning),
            height(TERRAIN_CAUTION, defaults.caution),
        ];
        heights.sort_unstable();
        let when = crate::style::text(settings, TERRAIN_WHEN)
            .and_then(TerrainWhen::parse)
            .unwrap_or_default();
        Self {
            caution: heights[2],
            warning: heights[1],
            critical: heights[0],
            when,
        }
    }
}

fn parse_intro(
    object: &serde_json::Map<String, Value>,
    intro: &mut crate::render::intro::IntroConfig,
    complaints: &mut Vec<String>,
) {
    use crate::render::intro::{Direction, IntroStyle, Size, Speed, Wave};

    fn read<T>(
        object: &serde_json::Map<String, Value>,
        key: &str,
        parse: fn(&str) -> Option<T>,
        into: &mut T,
        complaints: &mut Vec<String>,
    ) {
        if let Some(value) = object.get(key) {
            match value.as_str().and_then(parse) {
                Some(parsed) => *into = parsed,
                None => complaints.push(format!("{key} {value} is not one of its choices")),
            }
        }
    }
    read(
        object,
        KEY_INTRO,
        IntroStyle::parse,
        &mut intro.style,
        complaints,
    );
    read(
        object,
        KEY_INTRO_SPEED,
        Speed::parse,
        &mut intro.speed,
        complaints,
    );
    read(
        object,
        KEY_INTRO_DIRECTION,
        Direction::parse,
        &mut intro.direction,
        complaints,
    );
    read(
        object,
        KEY_INTRO_SIZE,
        Size::parse,
        &mut intro.size,
        complaints,
    );
    read(
        object,
        KEY_INTRO_WAVE,
        Wave::parse,
        &mut intro.wave,
        complaints,
    );
    if let Some(color) = object
        .get(KEY_INTRO_COLOR)
        .and_then(Value::as_str)
        .and_then(crate::style::Shade::parse)
    {
        intro.color = color;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalSettings {
    pub log_level: LogLevel,
    pub host: String,
    pub port: u16,
    pub auto_profile_switch: bool,
    pub auto_profile_switch_prompted: bool,
    /// Off by default; a non-loopback `host` is ignored unless on: the passphrase crosses the network unencrypted.
    pub remote_enabled: bool,
    /// Sent on every call; one the game cannot accept is dropped with a complaint and never sent.
    pub passphrase: Option<sc_telemetry_client::Passphrase>,
    /// Emit cap in messages per second; the excess is coalesced, costing only gauge latency.
    pub max_emit_rate: u32,
    /// How long the death tint holds without a respawn; `None` holds until one.
    pub dead_timeout: Option<std::time::Duration>,
    pub demo_mode: crate::demo::DemoMode,
    pub auto_switch: AutoSwitchSettings,
    pub key_intro: crate::render::intro::IntroConfig,
    pub theme: crate::style::Theme,
    pub terrain: TerrainConfig,
    pub profile_on_launch: bool,
    pub passphrase_from_game: bool,
    pub installed_decks: std::collections::BTreeSet<String>,
}

impl Default for GlobalSettings {
    fn default() -> Self {
        Self {
            log_level: LogLevel::default(),
            host: DEFAULT_HOST.to_owned(),
            port: DEFAULT_PORT,
            auto_profile_switch: true,
            auto_profile_switch_prompted: false,
            remote_enabled: false,
            passphrase: None,
            max_emit_rate: crate::outbound::DEFAULT_MAX_EMIT_RATE,
            dead_timeout: Some(crate::life::DEFAULT_TIMEOUT),
            demo_mode: crate::demo::DemoMode::Off,
            auto_switch: AutoSwitchSettings::default(),
            key_intro: crate::render::intro::IntroConfig::default(),
            theme: crate::style::Theme::default(),
            terrain: TerrainConfig::default(),
            profile_on_launch: true,
            passphrase_from_game: true,
            installed_decks: std::collections::BTreeSet::new(),
        }
    }
}

impl GlobalSettings {
    pub(crate) fn restrict_to_streamcontroller(&mut self) {
        self.auto_profile_switch = false;
        self.profile_on_launch = false;
        self.passphrase_from_game = false;
        self.remote_enabled = false;
        if !is_loopback(&self.host) {
            self.host = DEFAULT_HOST.to_owned();
        }
    }

    pub fn parse(settings: &Value) -> (Self, Vec<String>) {
        let mut parsed = GlobalSettings::default();
        let mut complaints = Vec::new();

        let Some(object) = settings.as_object() else {
            if !settings.is_null() {
                complaints.push(format!(
                    "global settings are {}, not an object; using defaults",
                    kind_of(settings)
                ));
            }
            return (parsed, complaints);
        };

        if let Some(value) = object.get("log_level") {
            match value.as_str().and_then(LogLevel::parse) {
                Some(level) => parsed.log_level = level,
                None => complaints.push(format!(
                    "log_level {value} is not one of error/warn/info/debug; staying at {}",
                    parsed.log_level.as_str()
                )),
            }
        }

        if let Some(value) = object.get("remote_enabled") {
            match value.as_bool() {
                Some(enabled) => parsed.remote_enabled = enabled,
                None => complaints.push(format!("remote_enabled {value} is not a boolean")),
            }
        }

        if let Some(value) = object.get(AUTO_PROFILE_SWITCH) {
            match value.as_bool() {
                Some(enabled) => parsed.auto_profile_switch = enabled,
                None => {
                    parsed.auto_profile_switch = false;
                    complaints.push(format!(
                        "{AUTO_PROFILE_SWITCH} {value} is not a boolean; switching off"
                    ));
                }
            }
        }

        for (key, flag) in [
            (PROFILE_ON_LAUNCH, &mut parsed.profile_on_launch),
            (PASSPHRASE_FROM_GAME, &mut parsed.passphrase_from_game),
        ] {
            if let Some(value) = object.get(key) {
                match value.as_bool() {
                    Some(on) => *flag = on,
                    None => complaints.push(format!("{key} {value} is not a boolean")),
                }
            }
        }

        read_device_ids(
            settings,
            INSTALLED_DECKS,
            &mut parsed.installed_decks,
            &mut complaints,
        );

        if let Some(value) = object.get(AUTO_PROFILE_SWITCH_PROMPTED) {
            match value.as_bool() {
                Some(prompted) => parsed.auto_profile_switch_prompted = prompted,
                None => complaints.push(format!(
                    "{AUTO_PROFILE_SWITCH_PROMPTED} {value} is not a boolean"
                )),
            }
        }

        if let Some(value) = object.get("port") {
            match value.as_u64().and_then(|port| u16::try_from(port).ok()) {
                Some(0) | None => {
                    complaints.push(format!("port {value} is not a usable port number"));
                }
                Some(port) => parsed.port = port,
            }
        }

        if let Some(value) = object.get(PASSPHRASE) {
            match value.as_str().map(sc_telemetry_client::Passphrase::parse) {
                Some(Ok(passphrase)) => parsed.passphrase = passphrase,
                Some(Err(error)) => complaints.push(format!("{error}; it is not sent")),
                None => complaints.push(format!("{PASSPHRASE} is not a string")),
            }
        }

        if let Some(value) = object.get("max_emit_rate") {
            match value.as_u64().and_then(|rate| u32::try_from(rate).ok()) {
                // Zero would disable the valve, letting the deck be flooded.
                Some(0) | None => complaints.push(format!(
                    "max_emit_rate {value} is not a positive message rate; staying at {}",
                    parsed.max_emit_rate
                )),
                Some(rate) => parsed.max_emit_rate = rate,
            }
        }

        if let Some(value) = object.get(DEAD_TIMEOUT) {
            match crate::style::number(settings, DEAD_TIMEOUT) {
                Some(seconds) if seconds <= 0.0 => parsed.dead_timeout = None,
                Some(seconds) if seconds <= 3600.0 => {
                    parsed.dead_timeout = Some(std::time::Duration::from_secs_f64(seconds));
                }
                _ => complaints.push(format!(
                    "{DEAD_TIMEOUT} {value} is not a number of seconds between 0 and 3600"
                )),
            }
        }

        parse_intro(object, &mut parsed.key_intro, &mut complaints);

        for role in crate::style::Role::ALL {
            let Some(value) = object.get(role.setting()) else {
                continue;
            };
            match value.as_str().and_then(crate::style::Rgb::parse) {
                Some(color) => parsed.theme = parsed.theme.with(role, color),
                None => complaints.push(format!(
                    "{} {value} is not a #rrggbb colour; using the default",
                    role.setting()
                )),
            }
        }

        parsed.auto_switch = AutoSwitchSettings::parse(settings, &mut complaints);
        parsed.terrain = TerrainConfig::parse(settings);

        if let Some(value) = object.get(DEMO_MODE) {
            match value.as_str().and_then(crate::demo::DemoMode::parse) {
                Some(mode) => parsed.demo_mode = mode,
                None => complaints.push(format!(
                    "{DEMO_MODE} {value} is not one of off/data/deaths; staying off"
                )),
            }
        }

        if let Some(value) = object.get("host") {
            match value
                .as_str()
                .map(str::trim)
                .filter(|host| !host.is_empty())
            {
                Some(host) if is_loopback(host) || parsed.remote_enabled => {
                    parsed.host = host.to_owned();
                }
                Some(host) => complaints.push(format!(
                    "host {host} is not loopback and remote_enabled is off; staying on \
                     {DEFAULT_HOST}"
                )),
                None => complaints.push(format!("host {value} is not a non-empty string")),
            }
        }

        (parsed, complaints)
    }

    pub fn addr(&self) -> String {
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

fn read_device_ids(
    settings: &Value,
    key: &str,
    ids: &mut std::collections::BTreeSet<String>,
    complaints: &mut Vec<String>,
) {
    let Some(value) = settings.get(key).filter(|value| !is_blank(value)) else {
        return;
    };
    let Some(list) = value.as_array() else {
        complaints.push(format!("{key} {value} is not a list of device ids"));
        return;
    };
    for id in list {
        match id.as_str().map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) => {
                ids.insert(id.to_owned());
            }
            None => complaints.push(format!("{key} holds {id}, which is not a device id")),
        }
    }
}

/// The auto-switch page rows, delays, manual-page handling and opted-out decks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoSwitchSettings {
    pub rules: crate::switching::SwitchRules,
    pub delays: crate::context::Delays,
    pub manual: crate::switching::ManualMode,
    pub manual_return: std::time::Duration,
    /// Device ids that never auto-switch.
    pub decks_off: std::collections::BTreeSet<String>,
}

impl Default for AutoSwitchSettings {
    fn default() -> Self {
        Self {
            rules: crate::switching::SwitchRules::default(),
            delays: crate::context::Delays::default(),
            manual: crate::switching::ManualMode::default(),
            manual_return: crate::switching::DEFAULT_MANUAL_RETURN,
            decks_off: std::collections::BTreeSet::new(),
        }
    }
}

impl AutoSwitchSettings {
    /// Reads every auto-switch key: an empty value is the default, a bad one a complaint and the default.
    pub fn parse(settings: &Value, complaints: &mut Vec<String>) -> Self {
        let mut parsed = AutoSwitchSettings::default();
        parsed.read_pages(settings, complaints);

        if let Some(value) = settings.get(PROFILE_SUBMODES_FROM_CREW) {
            match value.as_bool() {
                Some(on) => parsed.rules.submodes_from_crew = on,
                None => complaints.push(format!(
                    "{PROFILE_SUBMODES_FROM_CREW} {value} is not a boolean"
                )),
            }
        }

        read_seconds(
            settings,
            PROFILE_SWITCH_DELAY,
            0.0..=5.0,
            &mut parsed.delays.switch,
            complaints,
        );
        read_seconds(
            settings,
            PROFILE_ALTITUDE_DELAY,
            0.0..=10.0,
            &mut parsed.delays.altitude,
            complaints,
        );
        read_seconds(
            settings,
            PROFILE_MANUAL_RETURN,
            5.0..=600.0,
            &mut parsed.manual_return,
            complaints,
        );

        if let Some(value) = settings.get(PROFILE_MANUAL) {
            match value.as_str().map(str::trim) {
                Some("") => {}
                text => match text.and_then(crate::switching::ManualMode::parse) {
                    Some(mode) => parsed.manual = mode,
                    None => complaints.push(format!(
                        "{PROFILE_MANUAL} {value} is not one of stay/return/hold; using stay"
                    )),
                },
            }
        }

        read_device_ids(
            settings,
            PROFILE_DECKS_OFF,
            &mut parsed.decks_off,
            complaints,
        );

        parsed
    }

    fn read_pages(&mut self, settings: &Value, complaints: &mut Vec<String>) {
        use crate::switching::PageChoice;

        let rules = &mut self.rules;
        for (key, row, has_fallback) in [
            (PROFILE_FLIGHT_PAGE, &mut rules.pilot, false),
            (PROFILE_SPACE_PAGE, &mut rules.space, true),
            (PROFILE_CREW_PAGE, &mut rules.crew, true),
            (PROFILE_GUNNER_PAGE, &mut rules.gunner, true),
            (PROFILE_ON_FOOT_PAGE, &mut rules.on_foot, false),
            (PROFILE_EVA_PAGE, &mut rules.eva, true),
            (PROFILE_MINING_PAGE, &mut rules.mining, false),
            (PROFILE_SALVAGE_PAGE, &mut rules.salvage, false),
            (PROFILE_SCANNING_PAGE, &mut rules.scanning, false),
        ] {
            let Some(value) = settings.get(key) else {
                continue;
            };
            let text = value.as_str().map(str::trim);
            if text == Some("") {
                continue;
            }
            match text.and_then(|text| PageChoice::parse(text, has_fallback)) {
                Some(choice) => *row = choice,
                None => complaints.push(format!(
                    "{key} {value} is not a page name or {}; using the default",
                    if has_fallback { "none/same" } else { "none" }
                )),
            }
        }

        let named = |key: &str| {
            settings
                .get(key)
                .and_then(Value::as_str)
                .is_some_and(|text| !text.trim().is_empty())
        };
        if named(PROFILE_CREW_PAGE) && !named(PROFILE_GUNNER_PAGE) {
            rules.gunner = PageChoice::Same;
        }
        if let Some(value) = settings.get(PROFILE_FLIGHT_WHEN) {
            match value.as_str() {
                Some("seat") => {
                    if !named(PROFILE_CREW_PAGE) {
                        rules.crew = PageChoice::Same;
                    }
                    if !named(PROFILE_GUNNER_PAGE) {
                        rules.gunner = PageChoice::Same;
                    }
                }
                Some("pilot") => {}
                _ => complaints.push(format!(
                    "{PROFILE_FLIGHT_WHEN} {value} is not one of pilot/seat; ignoring it"
                )),
            }
        }
    }
}

fn is_blank(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some_and(|text| text.trim().is_empty())
}

fn read_seconds(
    settings: &Value,
    key: &str,
    range: std::ops::RangeInclusive<f64>,
    into: &mut std::time::Duration,
    complaints: &mut Vec<String>,
) {
    let Some(value) = settings.get(key) else {
        return;
    };
    if value.as_str().is_some_and(|text| text.trim().is_empty()) {
        return;
    }
    match crate::style::number(settings, key) {
        Some(seconds) if range.contains(&seconds) => {
            *into = std::time::Duration::from_millis((seconds * 10.0).round() as u64 * 100);
        }
        _ => complaints.push(format!(
            "{key} {value} is not a number of seconds from {} to {}; keeping {into:?}",
            range.start(),
            range.end()
        )),
    }
}

fn is_loopback(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    bare.parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

pub const ACTION_NAME: &str = "action_name";

pub const HOLD_TO_CONFIRM: &str = "hold_to_confirm";

pub const FIELD_ID: &str = "field_id";

pub fn action_name(settings: &Value) -> Option<&str> {
    string_setting(settings, ACTION_NAME)
}

/// The per-key hold-gate choice; `None` defers to the action's default and must never mean `false`.
pub fn hold_to_confirm(settings: &Value) -> Option<bool> {
    settings.get(HOLD_TO_CONFIRM)?.as_bool()
}

pub fn field_id(settings: &Value) -> Option<&str> {
    string_setting(settings, FIELD_ID)
}

pub fn annunciator_system(settings: &Value) -> Option<&str> {
    let system = string_setting(settings, FIELD_ID)?;
    Some(
        system
            .strip_prefix(crate::keys::annunciator::FIELD_PREFIX)
            .unwrap_or(system),
    )
}

fn string_setting<'a>(settings: &'a Value, key: &str) -> Option<&'a str> {
    settings
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub struct ActionSettings {
    pub action: &'static str,
    pub keys: &'static [SettingKey],
}

pub struct SettingKey {
    pub name: &'static str,
    pub sample: &'static str,
    /// Whether the reader finds that value; `None` for a setting nothing reads yet.
    pub read: Option<fn(&Value) -> bool>,
}

macro_rules! look_setting {
    ($parse:ident, $name:expr, $sample:expr) => {
        SettingKey {
            name: $name,
            sample: $sample,
            read: Some(|settings: &Value| changes(settings, $name, $parse)),
        }
    };
}
macro_rules! art_face {
    ($name:expr, $sample:expr) => {
        look_setting!(art_face_of, $name, $sample)
    };
}
macro_rules! drawn_face {
    ($name:expr, $sample:expr) => {
        look_setting!(drawn_face_of, $name, $sample)
    };
}
macro_rules! instruments {
    ($name:expr, $sample:expr) => {
        look_setting!(instruments_look_of, $name, $sample)
    };
}
macro_rules! pilot {
    ($name:expr, $sample:expr) => {
        look_setting!(pilot_look_of, $name, $sample)
    };
}
macro_rules! pilot_dial {
    ($name:expr, $sample:expr) => {
        look_setting!(pilot_dial_of, $name, $sample)
    };
}
macro_rules! nav_key {
    ($name:expr, $sample:expr) => {
        look_setting!(nav_key_of, $name, $sample)
    };
}
macro_rules! ship {
    ($name:expr, $sample:expr) => {
        look_setting!(ship_look_of, $name, $sample)
    };
}
macro_rules! ship_dial {
    ($name:expr, $sample:expr) => {
        look_setting!(ship_dial_of, $name, $sample)
    };
}
macro_rules! flight_dial {
    ($name:expr, $sample:expr) => {
        look_setting!(flight_dial_of, $name, $sample)
    };
}
macro_rules! gauge {
    ($name:expr, $sample:expr) => {
        look_setting!(gauge_look_of, $name, $sample)
    };
}
macro_rules! trigger {
    ($name:expr, $sample:expr) => {
        look_setting!(trigger_look_of, $name, $sample)
    };
}
macro_rules! master {
    ($name:expr, $sample:expr) => {
        look_setting!(master_look_of, $name, $sample)
    };
}
macro_rules! operator {
    ($name:expr, $sample:expr) => {
        look_setting!(operator_look_of, $name, $sample)
    };
}
macro_rules! quantum {
    ($name:expr, $sample:expr) => {
        look_setting!(quantum_look_of, $name, $sample)
    };
}
macro_rules! mission {
    ($name:expr, $sample:expr) => {
        look_setting!(mission_look_of, $name, $sample)
    };
}
macro_rules! flight {
    ($name:expr, $sample:expr) => {
        look_setting!(flight_look_of, $name, $sample)
    };
}
macro_rules! game {
    ($name:expr, $sample:expr) => {
        look_setting!(game_look_of, $name, $sample)
    };
}
macro_rules! game_dial {
    ($name:expr, $sample:expr) => {
        look_setting!(game_dial_of, $name, $sample)
    };
}
macro_rules! mission_dial {
    ($name:expr, $sample:expr) => {
        look_setting!(mission_dial_of, $name, $sample)
    };
}
macro_rules! nav_dial {
    ($name:expr, $sample:expr) => {
        look_setting!(nav_dial_of, $name, $sample)
    };
}
macro_rules! boost {
    ($name:expr, $sample:expr) => {
        look_setting!(boost_look_of, $name, $sample)
    };
}
macro_rules! turn {
    ($name:expr, $sample:expr) => {
        look_setting!(turn_of, $name, $sample)
    };
}
macro_rules! nav {
    ($name:expr, $sample:expr) => {
        look_setting!(nav_of, $name, $sample)
    };
}
macro_rules! press {
    ($name:expr, $sample:expr) => {
        look_setting!(press_of, $name, $sample)
    };
}
macro_rules! toggle {
    ($name:expr, $sample:expr) => {
        look_setting!(toggle_look_of, $name, $sample)
    };
}

pub const ACTION_SETTINGS: &[ActionSettings] = &[
    ActionSettings {
        action: crate::keys::TRIGGER,
        keys: &[
            SettingKey {
                name: ACTION_NAME,
                sample: r#""v_lights""#,
                read: Some(reads_action_name),
            },
            SettingKey {
                name: HOLD_TO_CONFIRM,
                sample: "true",
                read: Some(reads_hold_to_confirm),
            },
            art_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            art_face!(BG_OPACITY, "40"),
            art_face!(ART_BLEND, r#""screen""#),
            art_face!(DEAD_TINT, "false"),
            art_face!(SEE_THROUGH, "true"),
            trigger!(trigger_keys::ICON_STYLE, r#""glyph""#),
            trigger!(trigger_keys::ICON_IMAGE, r#""imgs/custom/lights.png""#),
            trigger!(trigger_keys::ICON_COLOR, r##""#00ff00""##),
            trigger!(trigger_keys::PRESS_EFFECT, r#""ripple""#),
            look_setting!(charge_of, crate::keys::trigger::PRESS_HOLD, r#""held""#),
            trigger!(toggle_keys::BORDER, r#""glow""#),
            trigger!(gauge_keys::LABEL_TEXT, r#""LANDING""#),
            trigger!(gauge_keys::LABEL_SIZE, r#""l""#),
        ],
    },
    ActionSettings {
        action: crate::keys::STATE_TOGGLE,
        keys: &[
            SettingKey {
                name: FIELD_ID,
                sample: r#""gear""#,
                read: Some(reads_field_id),
            },
            art_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            art_face!(BG_OPACITY, "40"),
            art_face!(BG_COLOR, r##""#123456""##),
            art_face!(ART_BLEND, r#""screen""#),
            art_face!(DEAD_TINT, "false"),
            art_face!(SEE_THROUGH, "true"),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""ripple""#),
            toggle!(toggle_keys::TOGGLE_STYLE, r#""solid""#),
            toggle!(toggle_keys::BORDER, r#""glow""#),
            toggle!(toggle_keys::BORDER_WHEN, r#""active""#),
            toggle!(toggle_keys::SWITCH_LOOK, r#""rocker""#),
            toggle!(toggle_keys::LEVER_STYLE, r#""gear""#),
            toggle!(toggle_keys::HEADER_SHOW, "true"),
            toggle!(toggle_keys::HEADER_TEXT, r#""ENG""#),
            look_setting!(positions_of, toggle_keys::POS_SHOW, "true"),
            look_setting!(positions_of, toggle_keys::POS_TOP, r#""DEPLOY""#),
            look_setting!(positions_of, toggle_keys::POS_BOTTOM, r#""STOW""#),
            toggle!(toggle_keys::ON_COLOR, r##""#00ff00""##),
            toggle!(toggle_keys::OFF_COLOR, r##""#222222""##),
            toggle!(toggle_keys::TRANSIENT_COLOR, r##""#ffff00""##),
            toggle!(toggle_keys::UNKNOWN_COLOR, r##""#333333""##),
            toggle!(toggle_keys::STATE_TEXT, "true"),
            toggle!(toggle_keys::MOTION, r#""blink""#),
            toggle!(toggle_keys::TRACE, "false"),
            toggle!(toggle_keys::TRACE_COLOR, r##""#00ff00""##),
            toggle!(toggle_keys::IMAGE_ON, r#""imgs/custom/gear_down.png""#),
            toggle!(toggle_keys::IMAGE_OFF, r#""imgs/custom/gear_up.png""#),
            toggle!(
                toggle_keys::IMAGE_MOVING,
                r#""imgs/custom/gear_moving.png""#
            ),
            toggle!(
                toggle_keys::IMAGE_UNKNOWN,
                r#""imgs/custom/gear_unknown.png""#
            ),
            toggle!(gauge_keys::LABEL_SHOW, "true"),
            toggle!(gauge_keys::LABEL_TEXT, r#""LANDING""#),
            toggle!(gauge_keys::LABEL_POS, r#""bottom""#),
            toggle!(gauge_keys::LABEL_SIZE, r#""l""#),
            toggle!(gauge_keys::LABEL_COLOR, r##""#123456""##),
        ],
    },
    ActionSettings {
        action: crate::keys::GAUGE,
        keys: &[
            SettingKey {
                name: FIELD_ID,
                sample: r#""alt""#,
                read: Some(reads_field_id),
            },
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
            gauge!(gauge_keys::VISUAL, r#""line""#),
            gauge!(gauge_keys::FRAME, r#""panel""#),
            look_setting!(caption_of, gauge_keys::CAPTION, r#""M/S""#),
            gauge!(gauge_keys::CAPTION_AT, r#""corner""#),
            gauge!(gauge_keys::LABEL_SHOW, "false"),
            gauge!(gauge_keys::LABEL_TEXT, r#""LANDING""#),
            gauge!(gauge_keys::LABEL_POS, r#""bottom""#),
            gauge!(gauge_keys::LABEL_ALIGN, r#""right""#),
            gauge!(gauge_keys::LABEL_SIZE, r#""l""#),
            gauge!(gauge_keys::LABEL_COLOR, r##""#123456""##),
            gauge!(gauge_keys::VALUE_SHOW, "false"),
            gauge!(gauge_keys::VALUE_SIZE, r#""xl""#),
            gauge!(gauge_keys::VALUE_COLOR, r##""#123456""##),
            gauge!(gauge_keys::VALUE_FONT, r#""geocon""#),
            look_setting!(number_format_of, number_keys::VALUE_FORMAT, r#""percent""#),
            look_setting!(number_format_of, number_keys::VALUE_DECIMALS, r#""2""#),
            look_setting!(number_format_of, number_keys::VALUE_UNIT, r#""show""#),
            gauge!(gauge_keys::ACCENT_COLOR, r##""#ff8800""##),
            gauge!(gauge_keys::TRACK_COLOR, r##""#111111""##),
            gauge!(gauge_keys::PROGRESS_DIR, r#""btt""#),
            gauge!(gauge_keys::PROGRESS_STYLE, r#""segments""#),
            gauge!(gauge_keys::PROGRESS_LAYOUT, r#""frame""#),
            gauge!(gauge_keys::BAR_SIZE, r#""thick""#),
            gauge!(gauge_keys::BAR_CORNERS, r#""square""#),
            gauge!(gauge_keys::LINE_STYLE, r#""pixels""#),
            gauge!(gauge_keys::LINE_WIDTH, r#""thick""#),
            gauge!(gauge_keys::AREA, r#""solid""#),
            gauge!(gauge_keys::BARS_STYLE, r#""segments""#),
            gauge!(gauge_keys::GRAPH_POINTS, "12"),
            gauge!(gauge_keys::GRAPH_INTERVAL, r#""500""#),
            gauge!(gauge_keys::RANGE_MIN, r#""0""#),
            gauge!(gauge_keys::RANGE_MAX, r#""1000""#),
            gauge!(gauge_keys::SPATTER_COLOR, r##""#00ff00""##),
            gauge!(gauge_keys::SPATTER_HAZE, "false"),
            gauge!(gauge_keys::SPATTER_GROWS, r#""rises""#),
            gauge!(gauge_keys::SPATTER_SEED, r#""7""#),
            gauge!(gauge_keys::SQUARE_SIZE, r#""xl""#),
            gauge!(gauge_keys::EKG_MODE, r#""scroll""#),
            gauge!(gauge_keys::EKG_SPEED, r#""fast""#),
            gauge!(gauge_keys::EKG_GRID, "false"),
            gauge!(gauge_keys::EKG_POSITION, r#""below""#),
            gauge!(gauge_keys::BAR_MOTION, r#""droop""#),
            gauge!(gauge_keys::DROOP_COLOR, r##""#00ff00""##),
            gauge!(gauge_keys::REGEN_COLOR, r##""#00ff00""##),
            gauge!(gauge_keys::DROOP_EDGE, r#""drip""#),
            gauge!(gauge_keys::METER_ICON, r#""skull""#),
            gauge!(gauge_keys::METER_SCALE, r#""linear""#),
            gauge!(zone_keys::ZONES, r#""off""#),
            gauge!(zone_keys::WARN_LOW, r#""35.5""#),
            gauge!(zone_keys::DANGER_LOW, r#""35""#),
            gauge!(zone_keys::CRIT_LOW, r#""34""#),
            gauge!(zone_keys::WARN_HIGH, r#""38""#),
            gauge!(zone_keys::DANGER_HIGH, r#""39""#),
            gauge!(zone_keys::CRIT_HIGH, r#""40""#),
            gauge!(gauge_keys::WARN_COLOR, r##""#123456""##),
            gauge!(gauge_keys::DANGER_COLOR, r##""#123456""##),
            gauge!(gauge_keys::CRIT_COLOR, r##""#123456""##),
            gauge!(gauge_keys::CRIT_EFFECT, r#""pulse""#),
            press!(press_keys::PRESS_KIND, r#""keys""#),
            look_setting!(charge_of, crate::keys::trigger::PRESS_HOLD, r#""held""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            press!(press_keys::PRESS_ACTION, r#""v_lights""#),
            press!(press_keys::PRESS_KEYS, r#""Ctrl+F5""#),
        ],
    },
    ActionSettings {
        action: crate::keys::MASTER_MODE,
        keys: &[
            master!(master_keys::PRESS, r#""nav""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            master!(master_keys::WORDS, r#""full""#),
            master!(master_keys::STRIP, "false"),
            master!(master_keys::FRAME, "false"),
            master!(crate::render::toggle::keys::TRACE, "false"),
            master!(crate::render::toggle::keys::TRACE_COLOR, r##""#00ff00""##),
            master!(master_keys::NAV_COLOR, r##""#00ff00""##),
            master!(master_keys::SCM_COLOR, r##""#00ff00""##),
            master!(master_keys::STEALTH_COLOR, r##""#00ff00""##),
            master!(gauge_keys::VALUE_FONT, r#""orbitron""#),
            master!(gauge_keys::LABEL_SHOW, "false"),
            master!(gauge_keys::LABEL_SIZE, r#""l""#),
            master!(gauge_keys::LABEL_TEXT, r#""MODE""#),
            master!(gauge_keys::LABEL_COLOR, r##""#00ff00""##),
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::OPERATOR_MODE,
        keys: &[
            operator!(operator_keys::PRESS, r#""back""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            operator!(operator_keys::WORDS, r#""full""#),
            operator!(operator_keys::VIEW, r#""icon""#),
            look_setting!(
                operator_images_of,
                operator_keys::IMAGES[0],
                r#""C:/art/mode0.png""#
            ),
            look_setting!(
                operator_images_of,
                operator_keys::IMAGES[1],
                r#""C:/art/mode1.png""#
            ),
            look_setting!(
                operator_images_of,
                operator_keys::IMAGES[2],
                r#""C:/art/mode2.png""#
            ),
            look_setting!(
                operator_images_of,
                operator_keys::IMAGES[3],
                r#""C:/art/mode3.png""#
            ),
            look_setting!(
                operator_images_of,
                operator_keys::IMAGES[4],
                r#""C:/art/mode4.png""#
            ),
            look_setting!(
                operator_images_of,
                operator_keys::IMAGES[5],
                r#""C:/art/mode5.png""#
            ),
            look_setting!(
                operator_images_of,
                operator_keys::IMAGES[6],
                r#""C:/art/mode6.png""#
            ),
            look_setting!(
                operator_images_of,
                operator_keys::IMAGES[7],
                r#""C:/art/mode7.png""#
            ),
            look_setting!(
                operator_images_of,
                operator_keys::IMAGES[8],
                r#""C:/art/mode8.png""#
            ),
            operator!(operator_keys::FRAME, "false"),
            operator!(operator_keys::TINT, "false"),
            operator!(operator_keys::COLOR, r##""#00ff00""##),
            operator!(gauge_keys::VALUE_FONT, r#""orbitron""#),
            operator!(gauge_keys::LABEL_SHOW, "false"),
            operator!(gauge_keys::LABEL_SIZE, r#""l""#),
            operator!(gauge_keys::LABEL_TEXT, r#""MODE""#),
            operator!(gauge_keys::LABEL_COLOR, r##""#00ff00""##),
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::QUANTUM_DRIVE,
        keys: &[
            look_setting!(quantum_press_of, quantum_keys::PRESS, r#""v_lights""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            quantum!(quantum_keys::DESTINATION, "false"),
            quantum!(quantum_keys::FLIGHT, r#""distance""#),
            quantum!(quantum_keys::BARS, "false"),
            quantum!(quantum_keys::FRAME, "false"),
            quantum!(quantum_keys::READY_COLOR, r##""#00ff00""##),
            quantum!(quantum_keys::ALIGN_COLOR, r##""#00ff00""##),
            quantum!(quantum_keys::TRAVEL_COLOR, r##""#00ff00""##),
            quantum!(quantum_keys::ACTIVE_COLOR, r##""#00ff00""##),
            quantum!(gauge_keys::VALUE_FONT, r#""orbitron""#),
            quantum!(gauge_keys::LABEL_SHOW, "false"),
            quantum!(gauge_keys::LABEL_SIZE, r#""l""#),
            quantum!(gauge_keys::LABEL_TEXT, r#""QD""#),
            quantum!(gauge_keys::LABEL_COLOR, r##""#00ff00""##),
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::MISSION,
        keys: &[
            look_setting!(mission_press_of, mission_keys::PRESS, r#""v_lights""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            mission!(mission_keys::PROGRESS, r#""border""#),
            mission!(mission_keys::CRITICAL, r#""300""#),
            mission!(mission_keys::FRAME, "false"),
            mission!(mission_keys::COLOR, r##""#00ff00""##),
            mission!(mission_keys::OBJECTIVE_COLOR, r##""#00ff00""##),
            mission!(gauge_keys::VALUE_FONT, r#""orbitron""#),
            mission!(gauge_keys::LABEL_SHOW, "false"),
            mission!(gauge_keys::LABEL_SIZE, r#""l""#),
            mission!(gauge_keys::LABEL_TEXT, r#""JOB""#),
            mission!(gauge_keys::LABEL_COLOR, r##""#00ff00""##),
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::FLIGHT_INSTRUMENT,
        keys: &[
            look_setting!(flight_press_of, flight_keys::PRESS, r#""v_lights""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            flight!(flight_keys::METRIC, r#""speed""#),
            flight!(flight_keys::DISPLAY, r#""tape""#),
            flight!(flight_keys::COLOR, r##""#00ff00""##),
            flight!(flight_keys::FRAME, "false"),
            flight!(flight_keys::SPEED_UNIT, r#""kmh""#),
            flight!(flight_keys::SPEED_TOP, r#""300""#),
            flight!(flight_keys::DENSITY_REF, r#""0.5""#),
            flight!(gauge_keys::VALUE_FONT, r#""orbitron""#),
            flight!(gauge_keys::LABEL_SHOW, "false"),
            flight!(gauge_keys::LABEL_SIZE, r#""l""#),
            flight!(gauge_keys::LABEL_TEXT, r#""AIR""#),
            flight!(gauge_keys::LABEL_COLOR, r##""#00ff00""##),
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::PAGE_NAV,
        keys: &[
            nav!(nav_keys::KIND, r#""cycle""#),
            nav!(nav_keys::PAGE, "3"),
            nav!(nav_keys::ALSO, r#""5,6,7""#),
            nav!(nav_keys::LABEL, r#""MINING""#),
            nav!(nav_keys::ICON, r#""mining""#),
            nav!(nav_keys::IMAGE, r#""imgs/custom/mine.png""#),
            nav!(nav_keys::COLOR, r##""#00ff00""##),
            nav!(nav_keys::ARROW, "true"),
            nav!(gauge_keys::LABEL_SIZE, r#""l""#),
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::BOOST,
        keys: &[
            boost!(boost_keys::SWITCH_AT, r#""50""#),
            boost!(boost_keys::IDLE_SHOW, r#""ready""#),
            boost!(boost_keys::CRITICAL_EFFECT, r#""pulse""#),
            boost!(boost_keys::IDLE_LABEL, r#""READY""#),
            boost!(boost_keys::IDLE_COLOR, r##""#111111""##),
            boost!(boost_keys::SPOOL_LABEL, r#""ARM""#),
            boost!(boost_keys::SPOOL_COLOR, r##""#222222""##),
            boost!(boost_keys::ACTIVE_LABEL, r#""BURN""#),
            boost!(boost_keys::ACTIVE_COLOR, r##""#333333""##),
            boost!(boost_keys::CRITICAL_LABEL, r#""LOW""#),
            boost!(boost_keys::CRITICAL_COLOR, r##""#444444""##),
            boost!(boost_keys::PERCENT, "false"),
            boost!(boost_keys::RECHARGE_LABEL, r#""CHARGE""#),
            boost!(boost_keys::RECHARGE_COLOR, r##""#555555""##),
            boost!(boost_keys::RECHARGE_EFFECT, r#""blink""#),
            boost!(boost_keys::CRITICAL_AT_REST, "true"),
            boost!(gauge_keys::LABEL_SHOW, "false"),
            boost!(gauge_keys::LABEL_POS, r#""bottom""#),
            boost!(gauge_keys::LABEL_ALIGN, r#""right""#),
            boost!(gauge_keys::LABEL_SIZE, r#""l""#),
            boost!(gauge_keys::LABEL_COLOR, r##""#123456""##),
            boost!(gauge_keys::VALUE_SHOW, "false"),
            boost!(gauge_keys::VALUE_SIZE, r#""xl""#),
            boost!(gauge_keys::VALUE_FONT, r#""geocon""#),
            boost!(gauge_keys::VALUE_COLOR, r##""#123456""##),
            boost!(gauge_keys::VISUAL, r#""ring""#),
            boost!(gauge_keys::PROGRESS_DIR, r#""btt""#),
            boost!(gauge_keys::PROGRESS_STYLE, r#""segments""#),
            boost!(gauge_keys::SQUARE_SIZE, r#""xl""#),
            boost!(gauge_keys::PROGRESS_LAYOUT, r#""frame""#),
            boost!(gauge_keys::BAR_SIZE, r#""thick""#),
            boost!(gauge_keys::BAR_CORNERS, r#""square""#),
            boost!(gauge_keys::TRACK_COLOR, r##""#111111""##),
            press!(press_keys::PRESS_KIND, r#""keys""#),
            look_setting!(charge_of, crate::keys::trigger::PRESS_HOLD, r#""held""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            press!(press_keys::PRESS_ACTION, r#""v_lights""#),
            press!(press_keys::PRESS_KEYS, r#""Ctrl+F5""#),
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::ANNUNCIATOR,
        keys: &[
            SettingKey {
                name: FIELD_ID,
                sample: r#""ann_shld""#,
                read: Some(reads_annunciator_system),
            },
            art_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            art_face!(BG_OPACITY, "40"),
            art_face!(ART_BLEND, r#""screen""#),
            art_face!(DEAD_TINT, "false"),
            art_face!(SEE_THROUGH, "true"),
            look_setting!(lamp_label_of, gauge_keys::LABEL_TEXT, r#""O2""#),
            look_setting!(lamp_label_of, gauge_keys::LABEL_SIZE, r#""xl""#),
            look_setting!(lamp_label_of, gauge_keys::VALUE_FONT, r#""orbitron""#),
            look_setting!(
                lamp_images_of,
                ann_keys::IMAGE_OFF,
                r#""imgs/custom/off.png""#
            ),
            look_setting!(
                lamp_images_of,
                ann_keys::IMAGE_NOMINAL,
                r#""imgs/custom/ok.png""#
            ),
            look_setting!(
                lamp_images_of,
                ann_keys::IMAGE_CAUTION,
                r#""imgs/custom/amber.png""#
            ),
            look_setting!(
                lamp_images_of,
                ann_keys::IMAGE_WARNING,
                r#""imgs/custom/red.png""#
            ),
            press!(press_keys::PRESS_KIND, r#""keys""#),
            look_setting!(charge_of, crate::keys::trigger::PRESS_HOLD, r#""held""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            press!(press_keys::PRESS_ACTION, r#""v_lights""#),
            press!(press_keys::PRESS_KEYS, r#""Ctrl+F5""#),
        ],
    },
    ActionSettings {
        action: crate::keys::STATUS,
        keys: &[
            game!(game_key_keys::VIEW, r#""sfps""#),
            game!(game_keys::WINDOW, r#""60""#),
            game!(game_keys::LOW_FPS, r#""45""#),
            game!(game_keys::LOW_SECONDS, r#""10""#),
            game!(game_keys::FRAME, "false"),
            game!(game_keys::COLOR, r##""#00ff00""##),
            game!(game_key_keys::DEMO_COLOR, r##""#00ff00""##),
            game!(gauge_keys::VALUE_FONT, r#""orbitron""#),
            game!(gauge_keys::LABEL_SIZE, r#""l""#),
            game!(gauge_keys::LABEL_TEXT, r#""SC""#),
            game!(gauge_keys::LABEL_COLOR, r##""#00ff00""##),
            drawn_face!(SEE_THROUGH, "true"),
            look_setting!(status_effects_of, status_keys::CONNECTED, r#""blink""#),
            look_setting!(status_effects_of, status_keys::STALE, r#""steady""#),
            look_setting!(status_effects_of, status_keys::OFFLINE, r#""breathe""#),
            press!(press_keys::PRESS_KIND, r#""keys""#),
            look_setting!(charge_of, crate::keys::trigger::PRESS_HOLD, r#""held""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            press!(press_keys::PRESS_ACTION, r#""v_lights""#),
            press!(press_keys::PRESS_KEYS, r#""Ctrl+F5""#),
        ],
    },
    ActionSettings {
        action: crate::keys::ENCODER_MASTER_MODE,
        keys: &[
            instruments!(instruments_keys::STYLE, r#""hud""#),
            instruments!(instruments_keys::EDGES, r#""frame""#),
            instruments!(instruments_keys::FONT, r#""geocon""#),
            instruments!(instruments_keys::COLOR, r##""#00ff00""##),
            instruments!(crate::style::SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::ENCODER_NAVIGATION,
        keys: &[
            nav_dial!(nav_dial_keys::START, r#""quantum""#),
            nav_dial!(nav_dial_keys::AUTO, "false"),
            nav_dial!(nav_dial_keys::PUSH, r#""none""#),
            nav_dial!(nav_dial_keys::READY, r##""#00ff00""##),
            nav_dial!(nav_dial_keys::SPOOL, r##""#00ff00""##),
            instruments!(instruments_keys::STYLE, r#""hud""#),
            instruments!(instruments_keys::EDGES, r#""frame""#),
            instruments!(instruments_keys::FONT, r#""geocon""#),
            instruments!(instruments_keys::COLOR, r##""#00ff00""##),
            instruments!(crate::style::SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::ENCODER_GAME,
        keys: &[
            game_dial!(
                crate::keys::instruments::game_dial::keys::START,
                r#""perf""#
            ),
            game_dial!(game_keys::LOW_FPS, r#""45""#),
            game_dial!(game_keys::LOW_SECONDS, r#""10""#),
            instruments!(instruments_keys::STYLE, r#""hud""#),
            instruments!(instruments_keys::EDGES, r#""frame""#),
            instruments!(instruments_keys::FONT, r#""geocon""#),
            instruments!(instruments_keys::COLOR, r##""#00ff00""##),
            instruments!(crate::style::SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::ENCODER_MISSION,
        keys: &[
            mission_dial!(mission_dial_keys::START, r#""objective""#),
            mission_dial!(mission_dial_keys::AUTO, "false"),
            mission_dial!(mission_dial_keys::CRITICAL, r#""300""#),
            mission_dial!(mission_dial_keys::ANNOUNCE, "false"),
            mission_dial!(
                crate::keys::mission::keys::OBJECTIVE_COLOR,
                r##""#00ff00""##
            ),
            instruments!(instruments_keys::STYLE, r#""hud""#),
            instruments!(instruments_keys::EDGES, r#""frame""#),
            instruments!(instruments_keys::FONT, r#""geocon""#),
            instruments!(instruments_keys::COLOR, r##""#00ff00""##),
            instruments!(crate::style::SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::ENCODER_PILOT,
        keys: &[
            pilot_dial!(pilot_dial_keys::START, r#""law""#),
            pilot_dial!(pilot_dial_keys::STYLE, r#""ladder""#),
            pilot_dial!(pilot_dial_keys::AUTO, "false"),
            pilot_dial!(pilot_dial_keys::SEAT, "false"),
            instruments!(instruments_keys::STYLE, r#""hud""#),
            instruments!(instruments_keys::EDGES, r#""frame""#),
            instruments!(instruments_keys::FONT, r#""geocon""#),
            instruments!(instruments_keys::COLOR, r##""#00ff00""##),
            instruments!(crate::style::SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::PILOT,
        keys: &[
            look_setting!(pilot_press_of, pilot_keys::PRESS, r#""v_lights""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            pilot!(pilot_keys::VIEW, r#""name""#),
            pilot!(pilot_keys::FRAME, "false"),
            pilot!(pilot_keys::SEAT, "true"),
            pilot!(pilot_keys::COLOR, r##""#00ff00""##),
            pilot!(gauge_keys::VALUE_FONT, r#""orbitron""#),
            pilot!(gauge_keys::LABEL_SHOW, "false"),
            pilot!(gauge_keys::LABEL_SIZE, r#""l""#),
            pilot!(gauge_keys::LABEL_TEXT, r#""LAW""#),
            pilot!(gauge_keys::LABEL_COLOR, r##""#00ff00""##),
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::NAVIGATION,
        keys: &[
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            nav_key!(nav_key_keys::ANIMATE, "false"),
            nav_key!(nav_key_keys::FRAME, "false"),
            nav_key!(nav_key_keys::COLOR, r##""#00ff00""##),
            nav_key!(gauge_keys::VALUE_FONT, r#""orbitron""#),
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::SHIP_STATUS,
        keys: &[
            look_setting!(ship_press_of, ship_keys::PRESS, r#""v_lights""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            ship!(ship_keys::VITAL, r#""hull""#),
            ship!(ship_keys::DISPLAY, r#""name""#),
            ship!(ship_keys::FRAME, "false"),
            ship!(ship_keys::COLOR, r##""#00ff00""##),
            ship!(gauge_keys::VALUE_FONT, r#""orbitron""#),
            ship!(gauge_keys::LABEL_SHOW, "false"),
            ship!(gauge_keys::LABEL_SIZE, r#""l""#),
            ship!(gauge_keys::LABEL_TEXT, r#""MINE""#),
            ship!(gauge_keys::LABEL_COLOR, r##""#00ff00""##),
            drawn_face!(BACKGROUND, r#""imgs/bg/hangar.png""#),
            drawn_face!(BG_OPACITY, "40"),
            drawn_face!(BG_COLOR, r##""#123456""##),
            drawn_face!(DEAD_TINT, "false"),
            drawn_face!(SEE_THROUGH, "true"),
        ],
    },
    ActionSettings {
        action: crate::keys::ENCODER_SHIP,
        keys: &[
            ship_dial!(ship_dial_keys::START, r#""fuel""#),
            ship_dial!(ship_dial_keys::STYLES[0], r#""e""#),
            ship_dial!(ship_dial_keys::STYLES[1], r#""c""#),
            ship_dial!(ship_dial_keys::STYLES[2], r#""b""#),
            ship_dial!(ship_dial_keys::STYLES[3], r#""b""#),
            ship_dial!(ship_dial_keys::AUTO, "false"),
            ship_dial!(ship_dial_keys::LOGO, r#""brand""#),
            instruments!(instruments_keys::STYLE, r#""hud""#),
            instruments!(instruments_keys::EDGES, r#""frame""#),
            instruments!(instruments_keys::FONT, r#""geocon""#),
            turn!(instruments_keys::TURN_KIND, r#""keys""#),
            turn!(instruments_keys::TURN_RIGHT_ACTION, r#""v_vtol_on""#),
            turn!(instruments_keys::TURN_LEFT_ACTION, r#""v_vtol_off""#),
            turn!(instruments_keys::TURN_RIGHT_KEYS, r#""Ctrl+Up""#),
            turn!(instruments_keys::TURN_LEFT_KEYS, r#""Ctrl+Down""#),
            instruments!(instruments_keys::COLOR, r##""#00ff00""##),
            instruments!(crate::style::SEE_THROUGH, "true"),
            press!(press_keys::PRESS_KIND, r#""keys""#),
            look_setting!(charge_of, crate::keys::trigger::PRESS_HOLD, r#""held""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            press!(press_keys::PRESS_ACTION, r#""v_lights""#),
            press!(press_keys::PRESS_KEYS, r#""Ctrl+F5""#),
        ],
    },
    ActionSettings {
        action: crate::keys::ENCODER_INSTRUMENTS,
        keys: &[
            flight_dial!(flight_dial_keys::START, r#""alt""#),
            flight_dial!(flight_dial_keys::STYLES[0], r#""b""#),
            flight_dial!(flight_dial_keys::STYLES[1], r#""c""#),
            flight_dial!(flight_dial_keys::STYLES[2], r#""e""#),
            flight_dial!(flight_dial_keys::STYLES[3], r#""b""#),
            flight_dial!(flight_dial_keys::STYLES[4], r#""b""#),
            flight_dial!(flight_dial_keys::AUTO, "false"),
            flight_dial!(flight_dial_keys::VIEW_LOW, r#""alt:b""#),
            flight_dial!(flight_dial_keys::VIEW_ATMO, r#""atm""#),
            flight_dial!(flight_dial_keys::VIEW_SPACE, r#""spd:c""#),
            flight_dial!(flight_dial_keys::DENSITY_REF, r#""0.5""#),
            flight_dial!(flight_dial_keys::G_CAUTION, r#""4""#),
            flight_dial!(flight_dial_keys::G_DANGER, r#""7""#),
            instruments!(instruments_keys::STYLE, r#""hud""#),
            instruments!(instruments_keys::EDGES, r#""frame""#),
            instruments!(instruments_keys::FONT, r#""geocon""#),
            turn!(instruments_keys::TURN_KIND, r#""keys""#),
            turn!(instruments_keys::TURN_RIGHT_ACTION, r#""v_vtol_on""#),
            turn!(instruments_keys::TURN_LEFT_ACTION, r#""v_vtol_off""#),
            turn!(instruments_keys::TURN_RIGHT_KEYS, r#""Ctrl+Up""#),
            turn!(instruments_keys::TURN_LEFT_KEYS, r#""Ctrl+Down""#),
            instruments!(instruments_keys::COLOR, r##""#00ff00""##),
            instruments!(crate::style::SEE_THROUGH, "true"),
            press!(press_keys::PRESS_KIND, r#""keys""#),
            look_setting!(charge_of, crate::keys::trigger::PRESS_HOLD, r#""held""#),
            look_setting!(press_effect_of, trigger_keys::PRESS_EFFECT, r#""none""#),
            press!(press_keys::PRESS_ACTION, r#""v_lights""#),
            press!(press_keys::PRESS_KEYS, r#""Ctrl+F5""#),
        ],
    },
];

fn changes<T: PartialEq>(settings: &Value, key: &str, parse: fn(&Value) -> T) -> bool {
    let Some(object) = settings.as_object() else {
        return false;
    };
    if !object.contains_key(key) {
        return false;
    }
    let mut without = object.clone();
    without.remove(key);
    parse(settings) != parse(&Value::Object(without))
}

/// One plugin-wide setting, for the seam tests.
pub struct GlobalKey {
    pub name: &'static str,
    /// A value unlike the default, as the inspector would store it.
    pub sample: &'static str,
    /// Whether `pi.html` has a control for it.
    pub in_inspector: bool,
    pub read: fn(&Value) -> bool,
}

macro_rules! global {
    ($name:expr, $sample:expr, $in_inspector:expr) => {
        GlobalKey {
            name: $name,
            sample: $sample,
            in_inspector: $in_inspector,
            read: |settings: &Value| changes(settings, $name, parsed_globals),
        }
    };
}

/// Every key `GlobalSettings::parse` reads.
pub const GLOBAL_SETTINGS: &[GlobalKey] = &[
    global!("log_level", r#""debug""#, false),
    global!("host", r#""localhost""#, false),
    global!("port", "2943", false),
    global!("remote_enabled", "true", false),
    global!(PASSPHRASE, r#""pilot-vanguard-missile""#, true),
    global!("max_emit_rate", "120", false),
    global!(AUTO_PROFILE_SWITCH, "false", true),
    global!(AUTO_PROFILE_SWITCH_PROMPTED, "true", false),
    global!(DEAD_TIMEOUT, "12", true),
    global!(KEY_INTRO, r#""fade""#, true),
    global!(KEY_INTRO_SPEED, r#""slow""#, true),
    global!(KEY_INTRO_DIRECTION, r#""up""#, true),
    global!(KEY_INTRO_SIZE, r#""small""#, true),
    global!(KEY_INTRO_COLOR, r##""#ff0000""##, true),
    global!(KEY_INTRO_WAVE, r#""rows""#, true),
    global!(DEMO_MODE, r#""data""#, true),
    global!(PROFILE_FLIGHT_WHEN, r#""seat""#, false),
    global!(PROFILE_FLIGHT_PAGE, r#""Ship""#, true),
    global!(PROFILE_SPACE_PAGE, r#""Ship""#, true),
    global!(PROFILE_CREW_PAGE, r#""same""#, true),
    global!(PROFILE_GUNNER_PAGE, r#""Mining""#, true),
    global!(PROFILE_ON_FOOT_PAGE, r#""Social""#, true),
    global!(PROFILE_EVA_PAGE, r#""none""#, true),
    global!(PROFILE_MINING_PAGE, r#""none""#, true),
    global!(PROFILE_SALVAGE_PAGE, r#""none""#, true),
    global!(PROFILE_SCANNING_PAGE, r#""none""#, true),
    global!(PROFILE_SUBMODES_FROM_CREW, "false", true),
    global!(PROFILE_SWITCH_DELAY, "0.5", true),
    global!(PROFILE_ALTITUDE_DELAY, "5", true),
    global!(PROFILE_MANUAL, r#""hold""#, true),
    global!(PROFILE_MANUAL_RETURN, "60", true),
    global!(PROFILE_DECKS_OFF, r#"["DEVICE0"]"#, true),
    global!(PROFILE_ON_LAUNCH, "false", true),
    global!(PASSPHRASE_FROM_GAME, "false", true),
    global!(INSTALLED_DECKS, r#"["DEVICE0"]"#, false),
    global!(TERRAIN_CAUTION, "900", true),
    global!(TERRAIN_WARNING, "600", true),
    global!(TERRAIN_CRITICAL, "50", true),
    global!(TERRAIN_WHEN, r#""always""#, true),
    global!("theme_accent", r##""#ff0000""##, true),
    global!("theme_mode", r##""#00ff00""##, true),
    global!("theme_danger", r##""#0000ff""##, true),
    global!("theme_caution", r##""#ff00ff""##, true),
    global!("theme_active", r##""#00ffff""##, true),
    global!("theme_ready", r##""#123456""##, true),
    global!("theme_charge", r##""#654321""##, true),
    global!("theme_label", r##""#abcdef""##, true),
    global!("theme_value", r##""#fedcba""##, true),
    global!("theme_track", r##""#111111""##, true),
    global!("theme_face", r##""#222222""##, true),
    global!("theme_absent", r##""#333333""##, true),
];

fn parsed_globals(settings: &Value) -> GlobalSettings {
    GlobalSettings::parse(settings).0
}

fn art_face_of(settings: &Value) -> Face {
    Face::from_settings(settings, true, FaceKind::Art)
}

fn drawn_face_of(settings: &Value) -> Face {
    Face::from_settings(settings, true, FaceKind::Drawn)
}

type GaugeLook = (
    GaugeStyle,
    u64,
    Option<String>,
    [Option<f64>; 2],
    Thresholds,
);

fn pilot_look_of(settings: &Value) -> crate::keys::pilot::PilotStyle {
    crate::keys::pilot::PilotStyle::from_settings(settings)
}

fn pilot_press_of(settings: &Value) -> Option<String> {
    crate::keys::pilot::press_action(settings).map(str::to_owned)
}

fn pilot_dial_of(settings: &Value) -> crate::keys::instruments::pilot::PilotDialStyle {
    crate::keys::instruments::pilot::PilotDialStyle::from_settings(settings)
}

fn nav_key_of(settings: &Value) -> crate::keys::navigation::NavKeyStyle {
    crate::keys::navigation::NavKeyStyle::from_settings(settings)
}

fn ship_look_of(settings: &Value) -> crate::keys::ship::key::ShipStyle {
    crate::keys::ship::key::ShipStyle::from_settings(settings)
}

fn ship_press_of(settings: &Value) -> Option<String> {
    crate::keys::ship::key::press_action(settings).map(str::to_owned)
}

fn ship_dial_of(settings: &Value) -> crate::keys::instruments::ship_dial::ShipDialStyle {
    crate::keys::instruments::ship_dial::ShipDialStyle::from_settings(settings)
}

fn flight_dial_of(settings: &Value) -> crate::keys::instruments::flight_dial::FlightDialStyle {
    crate::keys::instruments::flight_dial::FlightDialStyle::from_settings(settings)
}

fn instruments_look_of(settings: &Value) -> InstrumentsLook {
    InstrumentsLook::from_settings(settings)
}

fn caption_of(settings: &Value) -> Option<String> {
    crate::style::text(settings, gauge_keys::CAPTION).map(str::to_owned)
}

fn gauge_look_of(settings: &Value) -> GaugeLook {
    (
        GaugeStyle::from_settings(settings, Layout::Number),
        crate::render::gauge::graph_interval_ms(settings),
        crate::style::text(settings, gauge_keys::LABEL_TEXT).map(str::to_owned),
        [
            crate::style::number(settings, gauge_keys::RANGE_MIN),
            crate::style::number(settings, gauge_keys::RANGE_MAX),
        ],
        Thresholds::custom(settings),
    )
}

fn trigger_look_of(settings: &Value) -> (TriggerStyle, Option<String>, Option<String>) {
    (
        TriggerStyle::from_settings(
            settings,
            &crate::style::Theme::default(),
            crate::keys::trigger::trigger_default(
                action_name(settings).unwrap_or_default(),
                settings,
            ),
        ),
        crate::style::text(settings, trigger_keys::ICON_IMAGE).map(str::to_owned),
        crate::style::text(settings, gauge_keys::LABEL_TEXT).map(str::to_owned),
    )
}

fn press_effect_of(settings: &Value) -> crate::render::trigger_face::PressEffect {
    crate::render::trigger_face::PressEffect::from_settings(settings)
}

fn number_format_of(settings: &Value) -> crate::number::NumberFormat {
    crate::number::NumberFormat::from_settings(settings)
}

fn master_look_of(settings: &Value) -> crate::keys::master_mode::MasterStyle {
    crate::keys::master_mode::MasterStyle::from_settings(settings)
}

fn operator_look_of(settings: &Value) -> crate::keys::operator_mode::OperatorStyle {
    crate::keys::operator_mode::OperatorStyle::from_settings(settings)
}

fn operator_images_of(settings: &Value) -> Vec<Option<String>> {
    crate::keys::operator_mode::images(settings)
}

fn nav_dial_of(settings: &Value) -> crate::keys::instruments::navigation::NavStyle {
    crate::keys::instruments::navigation::NavStyle::from_settings(settings)
}

fn quantum_look_of(settings: &Value) -> crate::keys::quantum_drive::QuantumStyle {
    crate::keys::quantum_drive::QuantumStyle::from_settings(settings)
}

fn charge_of(settings: &Value) -> crate::keys::trigger::Charge {
    crate::keys::trigger::Charge::from_settings(settings)
}

fn lamp_label_of(settings: &Value) -> Option<crate::render::lamp::LampLabel> {
    crate::keys::annunciator::label_of(settings, "SHLD")
}

fn lamp_images_of(settings: &Value) -> [Option<String>; 4] {
    use crate::keys::annunciator::{custom_image, Phase, State};
    [State::Off, State::Nominal, State::Caution, State::Warning]
        .map(|state| custom_image(settings, state, Phase::Steady).map(str::to_owned))
}

fn status_effects_of(settings: &Value) -> crate::keys::game::key::Effects {
    crate::keys::game::key::Effects::from_settings(settings)
}

fn turn_of(settings: &Value) -> (bool, PressAction, PressAction) {
    use crate::keys::instruments::{turn_action, turns};
    (
        turns(settings),
        turn_action(settings, true),
        turn_action(settings, false),
    )
}

fn press_of(settings: &Value) -> PressSettings {
    PressSettings::from_settings(settings)
}

fn mission_look_of(settings: &Value) -> crate::keys::mission::MissionStyle {
    crate::keys::mission::MissionStyle::from_settings(settings)
}

fn mission_dial_of(settings: &Value) -> crate::keys::instruments::mission::MissionDialStyle {
    crate::keys::instruments::mission::MissionDialStyle::from_settings(settings)
}

fn flight_look_of(settings: &Value) -> crate::keys::flight::FlightStyle {
    crate::keys::flight::FlightStyle::from_settings(settings)
}

fn flight_press_of(settings: &Value) -> Option<String> {
    crate::keys::flight::press_action(settings).map(str::to_owned)
}

fn game_look_of(settings: &Value) -> crate::keys::game::key::GameKeyStyle {
    crate::keys::game::key::GameKeyStyle::from_settings(settings)
}

fn game_dial_of(settings: &Value) -> crate::keys::instruments::game_dial::GameDialStyle {
    crate::keys::instruments::game_dial::GameDialStyle::from_settings(settings)
}

fn mission_press_of(settings: &Value) -> Option<String> {
    crate::keys::mission::press_action(settings).map(str::to_owned)
}

fn quantum_press_of(settings: &Value) -> Option<String> {
    crate::keys::quantum_drive::press_action(settings).map(str::to_owned)
}

fn boost_look_of(settings: &Value) -> BoostStyle {
    BoostStyle::from_settings(settings)
}

type NavLook = (
    crate::keys::page_nav::NavKind,
    Option<f64>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    crate::style::Rgb,
    crate::render::gauge::TextSize,
    bool,
);

fn nav_of(settings: &Value) -> NavLook {
    let text = |key| crate::style::text(settings, key).map(str::to_owned);
    (
        crate::keys::page_nav::NavKind::from_settings(settings),
        crate::style::number(settings, nav_keys::PAGE),
        text(nav_keys::ALSO),
        text(nav_keys::LABEL),
        text(nav_keys::ICON),
        text(nav_keys::IMAGE),
        crate::style::color(settings, nav_keys::COLOR, Shade::Role(Role::Accent)),
        crate::render::label::setting(settings),
        crate::style::flag(settings, nav_keys::ARROW, false),
    )
}

fn positions_of(settings: &Value) -> (bool, Option<String>, Option<String>) {
    let text = |key| crate::style::text(settings, key).map(str::to_owned);
    (
        crate::style::flag(settings, toggle_keys::POS_SHOW, false),
        text(toggle_keys::POS_TOP),
        text(toggle_keys::POS_BOTTOM),
    )
}

type ToggleLook = (
    ToggleStyle,
    Option<String>,
    Option<String>,
    [Option<String>; 4],
);

fn toggle_look_of(settings: &Value) -> ToggleLook {
    let text = |key| crate::style::text(settings, key).map(str::to_owned);
    (
        ToggleStyle::from_settings(settings),
        text(gauge_keys::LABEL_TEXT),
        text(toggle_keys::HEADER_TEXT),
        [
            text(toggle_keys::IMAGE_ON),
            text(toggle_keys::IMAGE_OFF),
            text(toggle_keys::IMAGE_MOVING),
            text(toggle_keys::IMAGE_UNKNOWN),
        ],
    )
}

fn reads_action_name(settings: &Value) -> bool {
    action_name(settings).is_some()
}

fn reads_hold_to_confirm(settings: &Value) -> bool {
    hold_to_confirm(settings).is_some()
}

fn reads_field_id(settings: &Value) -> bool {
    field_id(settings).is_some()
}

fn reads_annunciator_system(settings: &Value) -> bool {
    annunciator_system(settings).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn no_settings_at_all_gives_loopback_defaults() {
        for empty in [json!({}), json!(null)] {
            let (settings, complaints) = GlobalSettings::parse(&empty);
            assert_eq!(settings, GlobalSettings::default());
            assert_eq!(settings.addr(), "127.0.0.1:2942");
            assert!(complaints.is_empty(), "{complaints:?}");
        }
    }

    #[test]
    fn a_non_object_payload_complains_but_still_starts() {
        let (settings, complaints) = GlobalSettings::parse(&json!("nonsense"));
        assert_eq!(settings, GlobalSettings::default());
        assert_eq!(complaints.len(), 1, "{complaints:?}");
    }

    #[test]
    fn known_settings_are_read() {
        let (settings, complaints) = GlobalSettings::parse(&json!({
            "log_level": "debug",
            "port": 2943,
            "host": "localhost",
        }));
        assert_eq!(settings.log_level, LogLevel::Debug);
        assert_eq!(settings.port, 2943);
        assert_eq!(settings.addr(), "localhost:2943");
        assert!(complaints.is_empty(), "{complaints:?}");
    }

    #[test]
    fn unknown_settings_are_ignored_without_complaint() {
        let (settings, complaints) = GlobalSettings::parse(&json!({
            "port_scan": true,
            "dim_when_disconnected": false,
            "something_from_the_future": 12,
        }));
        assert_eq!(settings, GlobalSettings::default());
        assert!(complaints.is_empty(), "{complaints:?}");
    }

    #[test]
    fn auto_profile_switch_is_on_unless_turned_off_and_a_bad_value_turns_it_off() {
        assert!(GlobalSettings::default().auto_profile_switch);
        assert!(!GlobalSettings::default().auto_profile_switch_prompted);

        let (settings, complaints) = GlobalSettings::parse(&json!({
            AUTO_PROFILE_SWITCH: true,
            AUTO_PROFILE_SWITCH_PROMPTED: true,
        }));
        assert!(settings.auto_profile_switch);
        assert!(settings.auto_profile_switch_prompted);
        assert!(complaints.is_empty(), "{complaints:?}");

        for bad in [json!("yes"), json!(1), json!(null)] {
            let (settings, complaints) =
                GlobalSettings::parse(&json!({ AUTO_PROFILE_SWITCH: bad }));
            assert!(
                !settings.auto_profile_switch,
                "{bad} must not turn switching on"
            );
            assert_eq!(complaints.len(), 1, "{bad}: {complaints:?}");
        }
    }

    #[test]
    fn a_bad_theme_colour_keeps_the_default_and_complains() {
        let (settings, complaints) = GlobalSettings::parse(&json!({ "theme_mode": "purple" }));
        assert_eq!(
            settings.theme.get(crate::style::Role::Mode),
            crate::style::Rgb(0x9b, 0x7c, 0xf2)
        );
        assert_eq!(complaints.len(), 1, "{complaints:?}");
    }

    #[test]
    fn global_settings_carry_the_auto_switch_keys() {
        assert_eq!(
            GlobalSettings::default().auto_switch,
            AutoSwitchSettings::default()
        );
        let (settings, complaints) = GlobalSettings::parse(&json!({
            PROFILE_MINING_PAGE: "none",
            PROFILE_DECKS_OFF: ["DECK-A"],
        }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(
            settings.auto_switch.rules.mining,
            crate::switching::PageChoice::DontSwitch
        );
        assert!(settings.auto_switch.decks_off.contains("DECK-A"));
    }

    #[test]
    fn the_launch_settings_default_on() {
        let defaults = GlobalSettings::default();
        assert!(defaults.profile_on_launch);
        assert!(defaults.passphrase_from_game);
        assert!(defaults.installed_decks.is_empty());

        let (settings, complaints) = GlobalSettings::parse(&json!({
            PROFILE_ON_LAUNCH: false,
            PASSPHRASE_FROM_GAME: false,
        }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert!(!settings.profile_on_launch);
        assert!(!settings.passphrase_from_game);

        for key in [PROFILE_ON_LAUNCH, PASSPHRASE_FROM_GAME] {
            let (settings, complaints) = GlobalSettings::parse(&json!({ key: "no" }));
            assert!(
                settings.profile_on_launch && settings.passphrase_from_game,
                "{key}"
            );
            assert_eq!(complaints.len(), 1, "{key}: {complaints:?}");
            assert!(complaints[0].contains(key), "{complaints:?}");
        }
    }

    #[test]
    fn installed_decks_reads_device_ids_and_complains_about_others() {
        let (settings, complaints) =
            GlobalSettings::parse(&json!({ INSTALLED_DECKS: [" DECK-A ", "DECK-B"] }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(
            settings
                .installed_decks
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["DECK-A", "DECK-B"]
        );
        assert!(settings.auto_switch.decks_off.is_empty());

        let (settings, complaints) =
            GlobalSettings::parse(&json!({ INSTALLED_DECKS: ["DECK-A", 7, ""] }));
        assert_eq!(
            settings
                .installed_decks
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["DECK-A"]
        );
        assert_eq!(complaints.len(), 2, "{complaints:?}");
        assert!(
            complaints
                .iter()
                .all(|line| line.starts_with(INSTALLED_DECKS)),
            "{complaints:?}"
        );

        let (settings, complaints) = GlobalSettings::parse(&json!({ INSTALLED_DECKS: "DECK-A" }));
        assert!(settings.installed_decks.is_empty());
        assert_eq!(complaints.len(), 1, "{complaints:?}");
        assert!(complaints[0].starts_with(INSTALLED_DECKS), "{complaints:?}");

        let (settings, complaints) = GlobalSettings::parse(&json!({ INSTALLED_DECKS: "" }));
        assert!(settings.installed_decks.is_empty());
        assert!(complaints.is_empty(), "{complaints:?}");
    }

    #[test]
    fn terrain_defaults_are_800_500_100_descending() {
        let config = TerrainConfig::default();
        assert_eq!(
            (config.caution, config.warning, config.critical, config.when),
            (800, 500, 100, TerrainWhen::Descending)
        );
        assert_eq!(TerrainConfig::parse(&json!({})), config);
    }

    #[test]
    fn terrain_heights_out_of_order_are_sorted() {
        let config = TerrainConfig::parse(&json!({
            TERRAIN_CAUTION: 100,
            TERRAIN_WARNING: "900",
            TERRAIN_CRITICAL: 500,
        }));
        assert_eq!(
            (config.critical, config.warning, config.caution),
            (100, 500, 900)
        );
    }

    #[test]
    fn terrain_heights_are_clamped_to_a_thousand() {
        let config = TerrainConfig::parse(&json!({
            TERRAIN_CAUTION: 5000,
            TERRAIN_WARNING: 1200,
            TERRAIN_CRITICAL: -40,
        }));
        assert_eq!(
            (config.critical, config.warning, config.caution),
            (0, 1000, 1000)
        );
    }

    #[test]
    fn terrain_when_reads_each_value_and_falls_back_to_descending() {
        for (text, expected) in [
            ("descending", TerrainWhen::Descending),
            ("not_landed", TerrainWhen::NotLanded),
            ("always", TerrainWhen::Always),
            ("off", TerrainWhen::Off),
            ("sometimes", TerrainWhen::Descending),
        ] {
            let config = TerrainConfig::parse(&json!({ TERRAIN_WHEN: text }));
            assert_eq!(config.when, expected, "{text}");
        }
        assert_eq!(
            TerrainConfig::parse(&json!({ TERRAIN_WHEN: 3 })).when,
            TerrainWhen::Descending
        );
    }

    #[test]
    fn global_settings_carry_the_terrain_config() {
        let (settings, complaints) = GlobalSettings::parse(&json!({
            TERRAIN_CAUTION: 700,
            TERRAIN_WARNING: 400,
            TERRAIN_CRITICAL: 60,
            TERRAIN_WHEN: "not_landed",
        }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(
            settings.terrain,
            TerrainConfig {
                caution: 700,
                warning: 400,
                critical: 60,
                when: TerrainWhen::NotLanded,
            }
        );
        assert_eq!(GlobalSettings::default().terrain, TerrainConfig::default());
    }

    #[test]
    fn the_intro_colour_may_be_a_role() {
        let (settings, complaints) =
            GlobalSettings::parse(&json!({ KEY_INTRO_COLOR: "role:mode" }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(
            settings.key_intro.color,
            crate::style::Shade::Role(crate::style::Role::Mode)
        );
    }

    #[test]
    fn the_intro_reads_every_option_and_keeps_defaults_for_the_rest() {
        use crate::render::intro::{Direction, IntroConfig, IntroStyle, Size, Speed, Wave};

        let (settings, complaints) = GlobalSettings::parse(&json!({
            KEY_INTRO: "squares",
            KEY_INTRO_SPEED: "slow",
            KEY_INTRO_DIRECTION: "left",
            KEY_INTRO_SIZE: "large",
            KEY_INTRO_COLOR: "#ff8800",
            KEY_INTRO_WAVE: "scattered",
        }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(
            settings.key_intro,
            IntroConfig {
                style: IntroStyle::Squares,
                speed: Speed::Slow,
                direction: Direction::Left,
                size: Size::Large,
                color: crate::style::Shade::Fixed(crate::style::Rgb(0xff, 0x88, 0x00)),
                wave: Wave::Scattered,
            }
        );

        let (settings, complaints) = GlobalSettings::parse(&json!({ KEY_INTRO: "sparkles" }));
        assert_eq!(settings.key_intro, IntroConfig::default());
        assert_eq!(complaints.len(), 1, "{complaints:?}");
    }

    #[test]
    fn having_been_prompted_is_independent_of_having_said_yes() {
        let (settings, complaints) = GlobalSettings::parse(&json!({
            AUTO_PROFILE_SWITCH: false,
            AUTO_PROFILE_SWITCH_PROMPTED: true,
        }));
        assert!(!settings.auto_profile_switch);
        assert!(settings.auto_profile_switch_prompted);
        assert!(complaints.is_empty(), "{complaints:?}");
    }

    #[test]
    fn bad_values_fall_back_and_complain() {
        let (settings, complaints) = GlobalSettings::parse(&json!({
            "log_level": "verbose",
            "port": "2942",
            "host": 7,
            "remote_enabled": "yes",
        }));
        assert_eq!(settings, GlobalSettings::default());
        assert_eq!(complaints.len(), 4, "{complaints:?}");
    }

    #[test]
    fn port_zero_is_rejected() {
        let (settings, complaints) = GlobalSettings::parse(&json!({ "port": 0 }));
        assert_eq!(settings.port, DEFAULT_PORT);
        assert_eq!(complaints.len(), 1, "{complaints:?}");
    }

    #[test]
    fn a_remote_host_needs_remote_enabled() {
        let (settings, complaints) = GlobalSettings::parse(&json!({ "host": "192.168.1.20" }));
        assert_eq!(settings.host, DEFAULT_HOST);
        assert_eq!(complaints.len(), 1, "{complaints:?}");

        let (settings, complaints) = GlobalSettings::parse(&json!({
            "host": "192.168.1.20",
            "remote_enabled": true,
        }));
        assert_eq!(settings.host, "192.168.1.20");
        assert_eq!(settings.addr(), "192.168.1.20:2942");
        assert!(complaints.is_empty(), "{complaints:?}");
    }

    #[test]
    fn loopback_is_recognised_in_every_spelling() {
        for host in ["127.0.0.1", "localhost", "LOCALHOST", "127.5.5.5", "::1"] {
            assert!(is_loopback(host), "{host} should count as loopback");
        }
        for host in ["192.168.1.20", "example.com", "0.0.0.0", ""] {
            assert!(!is_loopback(host), "{host} should not count as loopback");
        }
    }

    #[test]
    fn an_ipv6_host_is_bracketed_before_the_port() {
        let (settings, complaints) = GlobalSettings::parse(&json!({ "host": "::1" }));
        assert_eq!(settings.addr(), "[::1]:2942");
        assert!(complaints.is_empty(), "{complaints:?}");
    }

    #[test]
    fn the_emit_rate_valve_defaults_and_rejects_zero() {
        assert_eq!(
            GlobalSettings::default().max_emit_rate,
            crate::outbound::DEFAULT_MAX_EMIT_RATE
        );

        let (settings, complaints) = GlobalSettings::parse(&json!({ "max_emit_rate": 120 }));
        assert_eq!(settings.max_emit_rate, 120);
        assert!(complaints.is_empty(), "{complaints:?}");

        for bad in [json!(0), json!(-5), json!("500")] {
            let (settings, complaints) = GlobalSettings::parse(&json!({ "max_emit_rate": bad }));
            assert_eq!(
                settings.max_emit_rate,
                crate::outbound::DEFAULT_MAX_EMIT_RATE
            );
            assert_eq!(complaints.len(), 1, "{bad}: {complaints:?}");
        }
    }

    #[test]
    fn the_death_tint_timeout_reads_seconds_and_zero_means_wait() {
        assert_eq!(
            GlobalSettings::default().dead_timeout,
            Some(crate::life::DEFAULT_TIMEOUT)
        );
        let (settings, complaints) = GlobalSettings::parse(&json!({ DEAD_TIMEOUT: "12" }));
        assert_eq!(
            settings.dead_timeout,
            Some(std::time::Duration::from_secs(12))
        );
        assert!(complaints.is_empty(), "{complaints:?}");

        let (settings, _) = GlobalSettings::parse(&json!({ DEAD_TIMEOUT: 0 }));
        assert_eq!(settings.dead_timeout, None);

        let (settings, complaints) = GlobalSettings::parse(&json!({ DEAD_TIMEOUT: "soon" }));
        assert_eq!(settings.dead_timeout, Some(crate::life::DEFAULT_TIMEOUT));
        assert_eq!(complaints.len(), 1);
    }

    #[test]
    fn demo_mode_is_off_unless_asked_for() {
        use crate::demo::DemoMode;
        assert_eq!(GlobalSettings::default().demo_mode, DemoMode::Off);
        for (value, mode) in [
            ("off", DemoMode::Off),
            ("data", DemoMode::Data),
            ("deaths", DemoMode::DataAndDeaths),
        ] {
            let (settings, complaints) = GlobalSettings::parse(&json!({ DEMO_MODE: value }));
            assert_eq!(settings.demo_mode, mode, "{value}");
            assert!(complaints.is_empty(), "{complaints:?}");
        }
        let (settings, complaints) = GlobalSettings::parse(&json!({ DEMO_MODE: true }));
        assert_eq!(settings.demo_mode, DemoMode::Off);
        assert_eq!(complaints.len(), 1);
    }

    #[test]
    fn a_field_id_is_read_when_configured() {
        assert_eq!(field_id(&json!({ "field_id": "alt" })), Some("alt"));
        assert_eq!(
            field_id(&json!({ "field_id": " heart_rate " })),
            Some("heart_rate")
        );
        assert_eq!(field_id(&json!({ "field_id": "" })), None);
        assert_eq!(field_id(&json!({ "field_id": 7 })), None);
        assert_eq!(field_id(&json!({})), None);
    }

    #[test]
    fn an_annunciator_system_is_read_in_either_spelling() {
        assert_eq!(
            annunciator_system(&json!({ "field_id": "ann_shld" })),
            Some("shld")
        );
        assert_eq!(
            annunciator_system(&json!({ "field_id": " ann_misl " })),
            Some("misl")
        );
        assert_eq!(
            annunciator_system(&json!({ "field_id": "pwr" })),
            Some("pwr")
        );
        assert_eq!(annunciator_system(&json!({ "field_id": "" })), None);
        assert_eq!(annunciator_system(&json!({ "field_id": 7 })), None);
        assert_eq!(annunciator_system(&json!({})), None);
        assert_eq!(annunciator_system(&json!({ "system": "pwr" })), None);
    }

    #[test]
    fn an_action_name_is_read_when_configured() {
        assert_eq!(
            action_name(&json!({ "action_name": "v_lights" })),
            Some("v_lights")
        );
        assert_eq!(action_name(&json!({ "action_name": "  " })), None);
        assert_eq!(action_name(&json!({ "action_name": 7 })), None);
        assert_eq!(action_name(&json!({})), None);
        assert_eq!(action_name(&json!(null)), None);
    }

    fn auto_switch(settings: Value) -> (AutoSwitchSettings, Vec<String>) {
        let mut complaints = Vec::new();
        let parsed = AutoSwitchSettings::parse(&settings, &mut complaints);
        (parsed, complaints)
    }

    fn page(name: &str) -> crate::switching::PageChoice {
        crate::switching::PageChoice::Page(name.to_owned())
    }

    #[test]
    fn every_auto_switch_key_has_its_default() {
        use crate::switching::{ManualMode, PageChoice, SwitchRules};
        use std::time::Duration;

        let (defaults, complaints) = auto_switch(json!({}));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(defaults, AutoSwitchSettings::default());
        assert_eq!(
            defaults.rules,
            SwitchRules {
                pilot: page("Flight"),
                space: PageChoice::Same,
                crew: page("Ship"),
                gunner: page("Ship Weapons"),
                on_foot: page("On Foot"),
                eva: PageChoice::Same,
                mining: page("Mining"),
                salvage: page("Salvage"),
                scanning: page("Scanning"),
                submodes_from_crew: true,
            }
        );
        assert_eq!(defaults.delays.switch, Duration::from_secs(1));
        assert_eq!(defaults.delays.altitude, Duration::from_secs(3));
        assert_eq!(defaults.manual, ManualMode::Stay);
        assert_eq!(defaults.manual_return, Duration::from_secs(30));
        assert!(defaults.decks_off.is_empty());
    }

    #[test]
    fn every_auto_switch_key_is_read() {
        use crate::switching::{ManualMode, PageChoice, SwitchRules};
        use std::time::Duration;

        let (parsed, complaints) = auto_switch(json!({
            PROFILE_FLIGHT_PAGE: " Cockpit ",
            PROFILE_SPACE_PAGE: "Ship",
            PROFILE_CREW_PAGE: "same",
            PROFILE_GUNNER_PAGE: "Mining",
            PROFILE_ON_FOOT_PAGE: "Social",
            PROFILE_EVA_PAGE: "none",
            PROFILE_MINING_PAGE: "none",
            PROFILE_SALVAGE_PAGE: "Ship",
            PROFILE_SCANNING_PAGE: "Flight",
            PROFILE_SUBMODES_FROM_CREW: false,
            PROFILE_SWITCH_DELAY: "0.5",
            PROFILE_ALTITUDE_DELAY: 10,
            PROFILE_MANUAL: "return",
            PROFILE_MANUAL_RETURN: 600,
            PROFILE_DECKS_OFF: ["DECK-A", "DECK-B"],
        }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(
            parsed.rules,
            SwitchRules {
                pilot: page("Cockpit"),
                space: page("Ship"),
                crew: PageChoice::Same,
                gunner: page("Mining"),
                on_foot: page("Social"),
                eva: PageChoice::DontSwitch,
                mining: PageChoice::DontSwitch,
                salvage: page("Ship"),
                scanning: page("Flight"),
                submodes_from_crew: false,
            }
        );
        assert_eq!(parsed.delays.switch, Duration::from_millis(500));
        assert_eq!(parsed.delays.altitude, Duration::from_secs(10));
        assert_eq!(parsed.manual, ManualMode::Return);
        assert_eq!(parsed.manual_return, Duration::from_secs(600));
        assert_eq!(
            parsed
                .decks_off
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["DECK-A", "DECK-B"]
        );
    }

    #[test]
    fn the_delays_accept_tenths_of_a_second() {
        use std::time::Duration;

        let (parsed, complaints) = auto_switch(json!({
            PROFILE_SWITCH_DELAY: 0.25,
            PROFILE_ALTITUDE_DELAY: "2.5",
        }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(parsed.delays.switch, Duration::from_millis(300));
        assert_eq!(parsed.delays.altitude, Duration::from_millis(2500));

        let (parsed, _) = auto_switch(json!({ PROFILE_SWITCH_DELAY: 0 }));
        assert_eq!(parsed.delays.switch, Duration::ZERO);

        let (parsed, complaints) = auto_switch(json!({
            PROFILE_SWITCH_DELAY: 5,
            PROFILE_MANUAL_RETURN: 5,
        }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(parsed.delays.switch, Duration::from_secs(5));
        assert_eq!(parsed.manual_return, Duration::from_secs(5));
    }

    #[test]
    fn same_is_read_only_on_a_row_with_a_fallback() {
        use crate::switching::PageChoice;

        for key in [
            PROFILE_SPACE_PAGE,
            PROFILE_CREW_PAGE,
            PROFILE_GUNNER_PAGE,
            PROFILE_EVA_PAGE,
        ] {
            let (parsed, complaints) = auto_switch(json!({ key: "same" }));
            assert!(complaints.is_empty(), "{key}: {complaints:?}");
            let row = match key {
                PROFILE_SPACE_PAGE => &parsed.rules.space,
                PROFILE_CREW_PAGE => &parsed.rules.crew,
                PROFILE_GUNNER_PAGE => &parsed.rules.gunner,
                _ => &parsed.rules.eva,
            };
            assert_eq!(row, &PageChoice::Same, "{key}");
        }
        for key in [
            PROFILE_FLIGHT_PAGE,
            PROFILE_ON_FOOT_PAGE,
            PROFILE_MINING_PAGE,
            PROFILE_SALVAGE_PAGE,
            PROFILE_SCANNING_PAGE,
        ] {
            let (parsed, complaints) = auto_switch(json!({ key: "same" }));
            assert_eq!(parsed, AutoSwitchSettings::default(), "{key}");
            assert_eq!(complaints.len(), 1, "{key}: {complaints:?}");
        }
    }

    #[test]
    fn an_empty_deck_list_is_no_deck_list() {
        for empty in [json!(null), json!(""), json!("  ")] {
            let (parsed, complaints) = auto_switch(json!({ PROFILE_DECKS_OFF: empty }));
            assert!(complaints.is_empty(), "{empty}: {complaints:?}");
            assert!(parsed.decks_off.is_empty(), "{empty}");
        }
    }

    #[test]
    fn none_means_dont_switch_while_an_empty_value_means_the_default() {
        use crate::switching::PageChoice;

        let (parsed, complaints) = auto_switch(json!({
            PROFILE_FLIGHT_PAGE: "none",
            PROFILE_ON_FOOT_PAGE: "",
            PROFILE_SPACE_PAGE: "  ",
            PROFILE_SWITCH_DELAY: "",
            PROFILE_MANUAL: "",
        }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(parsed.rules.pilot, PageChoice::DontSwitch);
        assert_eq!(parsed.rules.on_foot, page("On Foot"));
        assert_eq!(parsed.rules.space, PageChoice::Same);
        assert_eq!(parsed.delays, crate::context::Delays::default());
        assert_eq!(parsed.manual, crate::switching::ManualMode::Stay);
    }

    #[test]
    fn flight_when_seat_reads_as_a_crew_seat_same_as_the_pilot_seat() {
        use crate::switching::PageChoice;

        let (parsed, complaints) = auto_switch(json!({ PROFILE_FLIGHT_WHEN: "seat" }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(parsed.rules.crew, PageChoice::Same);

        let (parsed, _) =
            auto_switch(json!({ PROFILE_FLIGHT_WHEN: "seat", PROFILE_CREW_PAGE: "" }));
        assert_eq!(
            parsed.rules.crew,
            PageChoice::Same,
            "an empty crew row is no crew row"
        );

        let (parsed, _) =
            auto_switch(json!({ PROFILE_FLIGHT_WHEN: "seat", PROFILE_CREW_PAGE: "Social" }));
        assert_eq!(parsed.rules.crew, page("Social"), "the new row wins");

        let (parsed, complaints) = auto_switch(json!({ PROFILE_FLIGHT_WHEN: "pilot" }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(parsed.rules.crew, page("Ship"));

        let (parsed, complaints) = auto_switch(json!({ PROFILE_FLIGHT_WHEN: "sometimes" }));
        assert_eq!(parsed.rules.crew, page("Ship"));
        assert_eq!(complaints.len(), 1, "{complaints:?}");
    }

    #[test]
    fn unset_gunner_row_follows_a_saved_crew_page() {
        use crate::switching::PageChoice;

        let (parsed, complaints) = auto_switch(json!({ PROFILE_CREW_PAGE: "Mining" }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(parsed.rules.crew, page("Mining"));
        assert_eq!(parsed.rules.gunner, PageChoice::Same);

        let (parsed, _) =
            auto_switch(json!({ PROFILE_CREW_PAGE: "Mining", PROFILE_GUNNER_PAGE: "" }));
        assert_eq!(
            parsed.rules.gunner,
            PageChoice::Same,
            "an empty row is unset"
        );

        let (parsed, _) =
            auto_switch(json!({ PROFILE_CREW_PAGE: "Mining", PROFILE_GUNNER_PAGE: "Social" }));
        assert_eq!(
            parsed.rules.gunner,
            page("Social"),
            "a saved gunner row wins"
        );

        let (parsed, _) = auto_switch(json!({ PROFILE_CREW_PAGE: " " }));
        assert_eq!(parsed.rules.gunner, page("Ship Weapons"));

        let (parsed, _) = auto_switch(json!({}));
        assert_eq!(parsed.rules.gunner, page("Ship Weapons"));
    }

    #[test]
    fn flight_when_seat_moves_gunner_row() {
        use crate::switching::PageChoice;

        let (parsed, complaints) = auto_switch(json!({ PROFILE_FLIGHT_WHEN: "seat" }));
        assert!(complaints.is_empty(), "{complaints:?}");
        assert_eq!(parsed.rules.gunner, PageChoice::Same);

        let (parsed, _) =
            auto_switch(json!({ PROFILE_FLIGHT_WHEN: "seat", PROFILE_GUNNER_PAGE: " " }));
        assert_eq!(parsed.rules.gunner, PageChoice::Same);

        let (parsed, _) =
            auto_switch(json!({ PROFILE_FLIGHT_WHEN: "seat", PROFILE_GUNNER_PAGE: "Social" }));
        assert_eq!(parsed.rules.gunner, page("Social"), "the named row wins");

        let (parsed, _) = auto_switch(json!({ PROFILE_FLIGHT_WHEN: "pilot" }));
        assert_eq!(parsed.rules.gunner, page("Ship Weapons"));
    }

    #[test]
    fn bad_auto_switch_values_fall_back_and_complain_once_each() {
        for (key, bad) in [
            (PROFILE_SPACE_PAGE, json!(3)),
            (PROFILE_FLIGHT_PAGE, json!("same")),
            (PROFILE_ON_FOOT_PAGE, json!("same")),
            (PROFILE_SUBMODES_FROM_CREW, json!("yes")),
            (PROFILE_SWITCH_DELAY, json!(6)),
            (PROFILE_SWITCH_DELAY, json!(-1)),
            (PROFILE_ALTITUDE_DELAY, json!(11)),
            (PROFILE_ALTITUDE_DELAY, json!("soon")),
            (PROFILE_MANUAL, json!("later")),
            (PROFILE_MANUAL, json!(2)),
            (PROFILE_MANUAL_RETURN, json!(4)),
            (PROFILE_MANUAL_RETURN, json!(601)),
            (PROFILE_DECKS_OFF, json!("DECK-A")),
        ] {
            let (parsed, complaints) = auto_switch(json!({ key: bad }));
            assert_eq!(parsed, AutoSwitchSettings::default(), "{key} {bad}");
            assert_eq!(complaints.len(), 1, "{key} {bad}: {complaints:?}");
        }

        let (parsed, complaints) = auto_switch(json!({ PROFILE_DECKS_OFF: ["DECK-A", 7, ""] }));
        assert_eq!(
            parsed
                .decks_off
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["DECK-A"]
        );
        assert_eq!(complaints.len(), 2, "{complaints:?}");
    }
}
