//! Logging to the Stream Deck app log via `logMessage`, the plugin's only diagnosis path.

use std::sync::atomic::{AtomicU8, Ordering};

use parking_lot::Mutex;
use sd_protocol::Outbound;
use tokio::sync::mpsc::UnboundedSender;

use crate::outbound::ControlSender;

/// How much to say, least to most verbose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    #[default]
    Error,
    Warn,
    Info,
    Debug,
}

impl LogLevel {
    /// Parses the `log_level` global setting, case-insensitively; `None` for anything unrecognised.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "error" => Some(LogLevel::Error),
            "warn" | "warning" => Some(LogLevel::Warn),
            "info" => Some(LogLevel::Info),
            "debug" | "trace" => Some(LogLevel::Debug),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            LogLevel::Error => "error",
            LogLevel::Warn => "warn",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
        }
    }

    fn label(self) -> &'static str {
        match self {
            LogLevel::Error => "ERROR",
            LogLevel::Warn => "WARN ",
            LogLevel::Info => "INFO ",
            LogLevel::Debug => "DEBUG",
        }
    }

    fn as_u8(self) -> u8 {
        self as u8
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => LogLevel::Warn,
            2 => LogLevel::Info,
            3 => LogLevel::Debug,
            _ => LogLevel::Error,
        }
    }
}

pub const LOG_LEVEL_ENV: &str = "SC_STREAMDECK_LOG";

pub struct Logger {
    out: ControlSender,
    level: AtomicU8,
    pinned: Option<LogLevel>,
    last_error: Mutex<Option<String>>,
}

impl Logger {
    pub fn new(out: UnboundedSender<Outbound>) -> Self {
        Self::with_sender(ControlSender::Elgato(out))
    }

    pub(crate) fn with_sender(out: ControlSender) -> Self {
        Self::build(
            out,
            std::env::var(LOG_LEVEL_ENV)
                .ok()
                .as_deref()
                .and_then(LogLevel::parse),
        )
    }

    fn build(out: ControlSender, pinned: Option<LogLevel>) -> Self {
        Self {
            out,
            level: AtomicU8::new(pinned.unwrap_or_default().as_u8()),
            pinned,
            last_error: Mutex::new(None),
        }
    }

    pub fn pinned(&self) -> Option<LogLevel> {
        self.pinned
    }

    pub fn level(&self) -> LogLevel {
        LogLevel::from_u8(self.level.load(Ordering::Relaxed))
    }

    /// Returns whether the level changed; a no-op while [`LOG_LEVEL_ENV`] pins it.
    pub fn set_level(&self, level: LogLevel) -> bool {
        if self.pinned.is_some() {
            return false;
        }
        self.level.swap(level.as_u8(), Ordering::Relaxed) != level.as_u8()
    }

    pub fn enabled(&self, level: LogLevel) -> bool {
        level <= self.level()
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().clone()
    }

    pub fn set_last_error(&self, error: Option<String>) {
        *self.last_error.lock() = error;
    }

    pub fn error(&self, message: impl Into<String>) {
        let message = message.into();
        self.set_last_error(Some(message.clone()));
        self.log(LogLevel::Error, message);
    }

    pub fn warn(&self, message: impl Into<String>) {
        self.log(LogLevel::Warn, message);
    }

    pub fn info(&self, message: impl Into<String>) {
        self.log(LogLevel::Info, message);
    }

    /// Takes a closure so a suppressed line is never formatted; keep the closure side-effect free.
    pub fn debug(&self, message: impl FnOnce() -> String) {
        if self.enabled(LogLevel::Debug) {
            self.log(LogLevel::Debug, message());
        }
    }

    pub fn log(&self, level: LogLevel, message: impl Into<String>) {
        if !self.enabled(level) {
            return;
        }
        self.out.send(Outbound::log_message(format!(
            "{} {}",
            level.label(),
            message.into()
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

    fn logger() -> (Logger, UnboundedReceiver<Outbound>) {
        let (tx, rx) = unbounded_channel();
        (Logger::new(tx), rx)
    }

    fn messages(rx: &mut UnboundedReceiver<Outbound>) -> Vec<String> {
        let mut out = Vec::new();
        while let Ok(command) = rx.try_recv() {
            match command {
                Outbound::LogMessage { payload } => out.push(payload.message),
                other => panic!("the logger should only emit logMessage, got {other:?}"),
            }
        }
        out
    }

    #[test]
    fn levels_order_from_quietest_to_loudest() {
        assert!(LogLevel::Error < LogLevel::Warn);
        assert!(LogLevel::Warn < LogLevel::Info);
        assert!(LogLevel::Info < LogLevel::Debug);
        assert_eq!(LogLevel::default(), LogLevel::Error);
    }

    #[test]
    fn parsing_accepts_the_documented_names_and_rejects_the_rest() {
        assert_eq!(LogLevel::parse("error"), Some(LogLevel::Error));
        assert_eq!(LogLevel::parse("WARN"), Some(LogLevel::Warn));
        assert_eq!(LogLevel::parse(" Info "), Some(LogLevel::Info));
        assert_eq!(LogLevel::parse("debug"), Some(LogLevel::Debug));
        assert_eq!(LogLevel::parse("verbose"), None);
        assert_eq!(LogLevel::parse(""), None);
    }

    #[test]
    fn the_default_level_emits_errors_only() {
        let (logger, mut rx) = logger();
        logger.error("boom");
        logger.warn("hmm");
        logger.info("fyi");
        logger.debug(|| "noise".to_owned());

        let emitted = messages(&mut rx);
        assert_eq!(emitted, vec!["ERROR boom".to_owned()]);
    }

    #[test]
    fn debug_emits_everything() {
        let (logger, mut rx) = logger();
        assert!(logger.set_level(LogLevel::Debug));
        logger.error("boom");
        logger.warn("hmm");
        logger.info("fyi");
        logger.debug(|| "noise".to_owned());

        assert_eq!(
            messages(&mut rx),
            vec![
                "ERROR boom".to_owned(),
                "WARN  hmm".to_owned(),
                "INFO  fyi".to_owned(),
                "DEBUG noise".to_owned(),
            ]
        );
    }

    #[test]
    fn a_suppressed_debug_line_is_never_formatted() {
        let (logger, mut rx) = logger();
        let mut formatted = 0;
        logger.debug(|| {
            formatted += 1;
            "expensive".to_owned()
        });
        assert_eq!(
            formatted, 0,
            "the closure ran despite the level being error"
        );
        assert!(messages(&mut rx).is_empty());
    }

    #[test]
    fn a_pinned_level_survives_the_global_settings_that_arrive_after_startup() {
        let (tx, mut rx) = unbounded_channel();
        let logger = Logger::build(ControlSender::Elgato(tx), Some(LogLevel::Info));
        assert_eq!(logger.pinned(), Some(LogLevel::Info));

        assert!(
            !logger.set_level(LogLevel::Error),
            "a pinned level must not report a change it did not make"
        );
        assert_eq!(logger.level(), LogLevel::Info);

        logger.info("fyi");
        logger.debug(|| "noise".to_owned());
        assert_eq!(messages(&mut rx), vec!["INFO  fyi".to_owned()]);
    }

    #[test]
    fn pinning_changes_what_is_emitted_and_nothing_else() {
        let outcomes: Vec<(Option<String>, usize)> =
            [None, Some(LogLevel::Error), Some(LogLevel::Debug)]
                .into_iter()
                .map(|pinned| {
                    let (tx, mut rx) = unbounded_channel();
                    let logger = Logger::build(ControlSender::Elgato(tx), pinned);

                    logger.set_level(LogLevel::Error);
                    logger.warn("hmm");
                    logger.error("could not reach the game");
                    logger.info("fyi");

                    (logger.last_error(), messages(&mut rx).len())
                })
                .collect();

        let errors: Vec<&Option<String>> = outcomes.iter().map(|(error, _)| error).collect();
        assert_eq!(
            errors,
            vec![&Some("could not reach the game".to_owned()); 3],
            "the status key's tooltip must not depend on the log level"
        );

        let emitted: Vec<usize> = outcomes.iter().map(|(_, count)| *count).collect();
        assert_eq!(
            emitted,
            vec![1, 1, 3],
            "unpinned and pinned-quiet emit the error alone"
        );
    }

    #[test]
    fn setting_the_same_level_twice_reports_no_change() {
        let (logger, _rx) = logger();
        assert!(logger.set_level(LogLevel::Info));
        assert!(!logger.set_level(LogLevel::Info));
        assert_eq!(logger.level(), LogLevel::Info);
    }

    #[test]
    fn the_last_error_survives_for_the_tooltip_even_when_suppressed() {
        let (logger, mut rx) = logger();
        assert!(logger.set_level(LogLevel::Warn));
        logger.set_last_error(Some("could not reach the game".to_owned()));
        assert_eq!(
            logger.last_error(),
            Some("could not reach the game".to_owned())
        );
        assert!(messages(&mut rx).is_empty(), "set_last_error must not log");

        logger.set_last_error(None);
        assert_eq!(logger.last_error(), None);
    }

    #[test]
    fn logging_an_error_records_it_for_the_tooltip() {
        let (logger, _rx) = logger();
        logger.error("malformed telemetry frame");
        assert_eq!(
            logger.last_error(),
            Some("malformed telemetry frame".to_owned())
        );
    }
}
