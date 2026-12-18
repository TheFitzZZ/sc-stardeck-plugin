//! The Stream Deck plugin: deck task, game task, render tick and outbound writer, in one process.

macro_rules! plugin_uuid {
    () => {
        "com.cloudimperiumgames.stardeck"
    };
}

pub const PLUGIN_UUID: &str = plugin_uuid!();

pub const BUNDLE_DIR: &str = concat!(plugin_uuid!(), ".sdPlugin");

pub mod actions;
pub mod assistant;
pub mod context;
pub mod deck;
pub mod demo;
pub mod game;
pub mod game_install;
pub mod game_process;
pub mod keys;
pub mod life;
pub mod log;
pub mod number;
pub mod outbound;
pub mod press;
pub mod profiles;
pub mod render;
pub mod settings;
pub mod stale;
#[cfg(target_os = "linux")]
pub mod streamcontroller;
pub mod style;
pub mod switching;
pub mod tick;
