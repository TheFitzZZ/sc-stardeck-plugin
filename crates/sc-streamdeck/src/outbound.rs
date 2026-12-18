//! Per-key coalescing map of each key's latest payload, and the writer that drains it.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use indexmap::IndexMap;
use parking_lot::Mutex;
use sd_protocol::Outbound;
use tokio::sync::{mpsc, Notify};
use tokio::task::JoinHandle;
use tokio::time::{Duration, Instant};

use crate::log::Logger;

pub const DEFAULT_MAX_EMIT_RATE: u32 = 500;

pub const SATURATION_WARN_AFTER: Duration = Duration::from_secs(2);

pub const RENDER_QUEUE_DEPTH: usize = 8;

#[derive(Clone)]
pub(crate) enum ControlSender {
    Elgato(mpsc::UnboundedSender<Outbound>),
    #[cfg(target_os = "linux")]
    StreamController(mpsc::Sender<Outbound>, Arc<Notify>),
}

impl ControlSender {
    pub(crate) fn send(&self, command: Outbound) {
        match self {
            Self::Elgato(sender) => {
                let _ = sender.send(command);
            }
            #[cfg(target_os = "linux")]
            Self::StreamController(sender, overflow) => {
                if matches!(
                    sender.try_send(command),
                    Err(mpsc::error::TrySendError::Full(_))
                ) {
                    overflow.notify_one();
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrainClass {
    Flash,
    Gauge,
}

pub const COMPOSITED: &str = "\u{1e}";

#[derive(Clone, Debug, PartialEq)]
pub struct KeyUpdate {
    pub class: DrainClass,
    pub digest: String,
    pub commands: Vec<Outbound>,
}

impl KeyUpdate {
    pub fn new(class: DrainClass, digest: impl Into<String>, commands: Vec<Outbound>) -> Self {
        Self {
            class,
            digest: digest.into(),
            commands,
        }
    }
}

pub struct Outbox {
    pending: Mutex<Pending>,
    wake: Notify,
    max_emit_rate: AtomicU32,
}

#[derive(Default)]
struct Pending {
    flash: IndexMap<String, KeyUpdate>,
    gauge: IndexMap<String, KeyUpdate>,
    sent: HashMap<String, Option<String>>,
    /// Bumped by [`Outbox::invalidate_all`]; a commit for an update taken before it is stale.
    generation: u64,
    taken_generation: u64,
}

impl Default for Outbox {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_EMIT_RATE)
    }
}

impl Outbox {
    pub fn new(max_emit_rate: u32) -> Self {
        Self {
            pending: Mutex::new(Pending::default()),
            wake: Notify::new(),
            max_emit_rate: AtomicU32::new(max_emit_rate),
        }
    }

    /// Messages per second. `0` disables the valve.
    pub fn max_emit_rate(&self) -> u32 {
        self.max_emit_rate.load(Ordering::Relaxed)
    }

    pub fn set_max_emit_rate(&self, rate: u32) {
        self.max_emit_rate.store(rate, Ordering::Relaxed);
    }

    pub fn register(&self, context: &str) {
        self.pending
            .lock()
            .sent
            .entry(context.to_owned())
            .or_insert(None);
    }

    pub fn forget(&self, context: &str) {
        let mut pending = self.pending.lock();
        pending.flash.shift_remove(context);
        pending.gauge.shift_remove(context);
        pending.sent.remove(context);
    }

    /// Marks every registered context as unpainted so the next pass redraws it.
    pub fn invalidate_all(&self) {
        let mut pending = self.pending.lock();
        pending.generation += 1;
        pending.flash.clear();
        pending.gauge.clear();
        for slot in pending.sent.values_mut() {
            *slot = None;
        }
    }

    pub fn enqueue_if_changed(&self, context: &str, update: KeyUpdate) -> bool {
        let mut pending = self.pending.lock();

        if !pending.sent.contains_key(context) {
            return false;
        }
        if pending.current_digest(context) == Some(update.digest.as_str()) {
            return false;
        }

        match update.class {
            DrainClass::Flash => {
                pending.gauge.shift_remove(context);
                pending.flash.insert(context.to_owned(), update);
            }
            DrainClass::Gauge => {
                pending.flash.shift_remove(context);
                pending.gauge.insert(context.to_owned(), update);
            }
        }
        drop(pending);

        self.wake.notify_one();
        true
    }

    /// The next payload to send, flash class first; peeks, so [`Outbox::commit`] clears it after the write.
    pub fn take_next(&self) -> Option<(String, KeyUpdate)> {
        let mut pending = self.pending.lock();
        pending.taken_generation = pending.generation;
        pending
            .flash
            .get_index(0)
            .or_else(|| pending.gauge.get_index(0))
            .map(|(context, update)| (context.clone(), update.clone()))
    }

    pub fn commit(&self, context: &str, digest: &str) {
        let mut pending = self.pending.lock();
        if pending.taken_generation != pending.generation {
            return;
        }
        let Some(slot) = pending.sent.get_mut(context) else {
            return;
        };
        *slot = Some(digest.to_owned());

        if pending
            .flash
            .get(context)
            .is_some_and(|update| update.digest == digest)
        {
            pending.flash.shift_remove(context);
        }
        if pending
            .gauge
            .get(context)
            .is_some_and(|update| update.digest == digest)
        {
            pending.gauge.shift_remove(context);
        }
    }

    pub fn depth(&self) -> usize {
        let pending = self.pending.lock();
        pending.flash.len() + pending.gauge.len()
    }

    /// The digest a key is showing, or `None` if it has never been painted or is not live.
    pub fn sent_digest(&self, context: &str) -> Option<String> {
        self.pending.lock().sent.get(context).cloned().flatten()
    }

    pub fn is_current(&self, context: &str, digest: &str) -> bool {
        self.pending.lock().current_digest(context) == Some(digest)
    }

    pub fn is_showing_composited(&self, context: &str) -> bool {
        self.pending
            .lock()
            .current_digest(context)
            .is_some_and(|digest| digest.starts_with(COMPOSITED))
    }

    pub async fn wait(&self) {
        self.wake.notified().await;
    }
}

impl Pending {
    fn current_digest(&self, context: &str) -> Option<&str> {
        if let Some(update) = self.flash.get(context).or_else(|| self.gauge.get(context)) {
            return Some(update.digest.as_str());
        }
        self.sent.get(context)?.as_deref()
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the deck socket is closed")]
pub struct SinkClosed;

pub trait CommandSink: Send {
    fn send(&mut self, command: Outbound) -> impl Future<Output = Result<(), SinkClosed>> + Send;
}

impl CommandSink for mpsc::Sender<Outbound> {
    async fn send(&mut self, command: Outbound) -> Result<(), SinkClosed> {
        mpsc::Sender::send(self, command)
            .await
            .map_err(|_| SinkClosed)
    }
}

pub fn spawn<S>(outbox: Arc<Outbox>, sink: S, logger: Arc<Logger>) -> JoinHandle<()>
where
    S: CommandSink + 'static,
{
    tokio::spawn(run(outbox, sink, logger))
}

pub async fn run<S: CommandSink>(outbox: Arc<Outbox>, mut sink: S, logger: Arc<Logger>) {
    let mut pace = Pace::new();
    let mut saturated_since: Option<Instant> = None;
    let mut warned = false;

    loop {
        let Some((context, update)) = outbox.take_next() else {
            saturated_since = None;
            warned = false;
            outbox.wait().await;
            continue;
        };

        for command in update.commands.iter().cloned() {
            let waited = pace.acquire(outbox.max_emit_rate()).await;
            if waited.is_zero() {
                saturated_since = None;
            } else {
                let since = *saturated_since.get_or_insert_with(Instant::now);
                if !warned && since.elapsed() >= SATURATION_WARN_AFTER {
                    warned = true;
                    logger.warn(format!(
                        "the deck is being fed at its {} msg/sec limit and has been for {}s; keys \
                         are still converging, just less often",
                        outbox.max_emit_rate(),
                        SATURATION_WARN_AFTER.as_secs()
                    ));
                }
            }

            if sink.send(command).await.is_err() {
                return;
            }
        }

        outbox.commit(&context, &update.digest);
    }
}

// Absorbs timer granularity only; an idle plugin must not bank a burst.
const BURST_SECONDS: f64 = 0.02;

struct Pace {
    tokens: f64,
    refilled_at: Instant,
}

impl Pace {
    fn new() -> Self {
        Self {
            // The first refill clamps this to capacity, so the bucket starts full without knowing the rate.
            tokens: f64::MAX,
            refilled_at: Instant::now(),
        }
    }

    async fn acquire(&mut self, rate: u32) -> Duration {
        if rate == 0 {
            return Duration::ZERO;
        }
        let rate = f64::from(rate);
        let capacity = (rate * BURST_SECONDS).max(1.0);

        self.refill(rate, capacity);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            return Duration::ZERO;
        }

        let waited = Duration::from_secs_f64((1.0 - self.tokens) / rate);
        tokio::time::sleep(waited).await;
        self.refill(rate, capacity);
        self.tokens = (self.tokens - 1.0).max(0.0);
        waited
    }

    fn refill(&mut self, rate: f64, capacity: f64) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.refilled_at).as_secs_f64();
        self.refilled_at = now;
        self.tokens = (self.tokens + elapsed * rate).min(capacity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    fn logger() -> Arc<Logger> {
        Arc::new(Logger::new(unbounded_channel().0))
    }

    fn update(class: DrainClass, digest: &str) -> KeyUpdate {
        KeyUpdate::new(
            class,
            digest,
            vec![Outbound::set_title("ctx", digest.to_owned())],
        )
    }

    struct Recorder {
        written: Arc<Mutex<Vec<(String, Instant)>>>,
        delay: Duration,
    }

    impl CommandSink for Recorder {
        async fn send(&mut self, command: Outbound) -> Result<(), SinkClosed> {
            if !self.delay.is_zero() {
                tokio::time::sleep(self.delay).await;
            }
            let title = match command {
                Outbound::SetTitle { payload, .. } => payload.title.unwrap_or_default(),
                other => panic!("the tests only write setTitle, got {other:?}"),
            };
            self.written.lock().push((title, Instant::now()));
            Ok(())
        }
    }

    #[test]
    fn invalidate_all_repaints_without_unregistering() {
        let outbox = Outbox::default();
        outbox.register("key-1");
        assert!(outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417")));
        outbox.commit("key-1", "1417");
        assert!(!outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417")));

        outbox.invalidate_all();

        assert!(outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417")));
    }

    #[test]
    fn invalidate_all_drops_a_commit_in_flight() {
        let outbox = Outbox::default();
        outbox.register("key-1");
        assert!(outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417")));
        let (_, in_flight) = outbox.take_next().expect("queued");

        outbox.invalidate_all();
        outbox.commit("key-1", &in_flight.digest);

        assert!(outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417")));
    }

    #[test]
    fn a_newer_payload_supersedes_the_pending_one() {
        let outbox = Outbox::default();
        outbox.register("key-1");

        assert!(outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417")));
        assert!(outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1418")));
        assert_eq!(outbox.depth(), 1, "one key, one pending payload");

        let (context, drained) = outbox.take_next().expect("something is queued");
        assert_eq!(context, "key-1");
        assert_eq!(drained.digest, "1418");
    }

    #[test]
    fn an_unchanged_render_is_not_queued() {
        let outbox = Outbox::default();
        outbox.register("key-1");

        assert!(outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417")));
        assert!(
            !outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417")),
            "the pending payload already says this"
        );

        outbox.commit("key-1", "1417");
        assert!(
            !outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417")),
            "the key is showing this already"
        );
        assert_eq!(outbox.depth(), 0);
    }

    #[test]
    fn the_digest_commits_on_write_and_not_on_enqueue() {
        let outbox = Outbox::default();
        outbox.register("key-1");

        outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417"));
        assert_eq!(
            outbox.sent_digest("key-1"),
            None,
            "nothing has been written"
        );

        outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1418"));
        assert_eq!(outbox.sent_digest("key-1"), None);

        let (_, drained) = outbox.take_next().expect("queued");
        outbox.commit("key-1", &drained.digest);
        assert_eq!(outbox.sent_digest("key-1"), Some("1418".to_owned()));
        assert_eq!(outbox.depth(), 0);
    }

    #[test]
    fn a_payload_superseded_mid_write_stays_queued() {
        let outbox = Outbox::default();
        outbox.register("key-1");
        outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417"));

        let (_, in_flight) = outbox.take_next().expect("queued");
        outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1419"));
        outbox.commit("key-1", &in_flight.digest);

        assert_eq!(outbox.sent_digest("key-1"), Some("1417".to_owned()));
        assert_eq!(
            outbox.take_next().map(|(_, u)| u.digest),
            Some("1419".to_owned()),
            "the newer payload must survive the commit of the older one"
        );
    }

    #[test]
    fn the_flash_class_drains_first() {
        let outbox = Outbox::default();
        for context in ["gauge-1", "gauge-2", "ann-1"] {
            outbox.register(context);
        }
        outbox.enqueue_if_changed("gauge-1", update(DrainClass::Gauge, "a"));
        outbox.enqueue_if_changed("gauge-2", update(DrainClass::Gauge, "b"));
        outbox.enqueue_if_changed("ann-1", update(DrainClass::Flash, "on"));

        let (first, _) = outbox.take_next().expect("queued");
        assert_eq!(first, "ann-1");

        outbox.commit("ann-1", "on");
        assert_eq!(
            outbox.take_next().map(|(c, _)| c),
            Some("gauge-1".to_owned())
        );
    }

    #[test]
    fn within_a_class_the_longest_waiting_key_goes_first() {
        let outbox = Outbox::default();
        for context in ["a", "b", "c"] {
            outbox.register(context);
            outbox.enqueue_if_changed(context, update(DrainClass::Gauge, "1"));
        }
        outbox.enqueue_if_changed("a", update(DrainClass::Gauge, "2"));
        assert_eq!(outbox.take_next().map(|(c, _)| c), Some("a".to_owned()));
    }

    #[test]
    fn changing_class_moves_the_payload_rather_than_duplicating_it() {
        let outbox = Outbox::default();
        outbox.register("key-1");
        outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417"));
        outbox.enqueue_if_changed("key-1", update(DrainClass::Flash, "HOLD"));

        assert_eq!(outbox.depth(), 1, "a key has at most one pending payload");
        assert_eq!(
            outbox.take_next().map(|(_, u)| u.digest),
            Some("HOLD".to_owned())
        );
    }

    #[test]
    fn a_key_that_disappeared_is_forgotten_entirely() {
        let outbox = Outbox::default();
        outbox.register("key-1");
        outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417"));
        outbox.commit("key-1", "1417");

        outbox.forget("key-1");
        assert_eq!(outbox.sent_digest("key-1"), None);
        assert!(
            !outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1418")),
            "a dead context has nowhere to render to"
        );

        outbox.register("key-1");
        assert!(outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417")));
    }

    #[test]
    fn a_commit_for_a_key_that_disappeared_is_dropped() {
        let outbox = Outbox::default();
        outbox.register("key-1");
        outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, "1417"));
        let (_, in_flight) = outbox.take_next().expect("queued");

        outbox.forget("key-1");
        outbox.commit("key-1", &in_flight.digest);
        assert_eq!(outbox.sent_digest("key-1"), None);
        assert_eq!(outbox.depth(), 0);
    }

    #[test]
    fn depth_is_bounded_by_the_live_key_count() {
        let outbox = Outbox::default();
        for index in 0..96 {
            outbox.register(&format!("key-{index}"));
        }
        for round in 0..50 {
            for index in 0..96 {
                outbox.enqueue_if_changed(
                    &format!("key-{index}"),
                    update(DrainClass::Gauge, &format!("{round}")),
                );
            }
        }
        assert_eq!(outbox.depth(), 96);
    }

    #[tokio::test(start_paused = true)]
    async fn the_writer_respects_max_emit_rate() {
        const RATE: u32 = 100;
        const MESSAGES: usize = 40;

        let outbox = Arc::new(Outbox::new(RATE));
        let written = Arc::new(Mutex::new(Vec::new()));
        let sink = Recorder {
            written: Arc::clone(&written),
            delay: Duration::ZERO,
        };

        for index in 0..MESSAGES {
            let context = format!("key-{index}");
            outbox.register(&context);
            outbox.enqueue_if_changed(&context, update(DrainClass::Gauge, &format!("{index}")));
        }

        let started = Instant::now();
        let writer = spawn(Arc::clone(&outbox), sink, logger());
        while outbox.depth() > 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        writer.abort();

        assert_eq!(written.lock().len(), MESSAGES);
        let burst = (f64::from(RATE) * BURST_SECONDS).max(1.0) as usize;
        let paid_for = MESSAGES - burst;
        let floor = Duration::from_secs_f64(paid_for as f64 / f64::from(RATE)) * 9 / 10;
        assert!(
            started.elapsed() >= floor,
            "{MESSAGES} messages went out in {:?}, faster than {RATE} msg/sec allows",
            started.elapsed()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_burst_is_bounded_however_long_the_game_was_closed() {
        let mut pace = Pace::new();
        pace.acquire(500).await;
        tokio::time::sleep(Duration::from_secs(3600)).await;

        let mut free = 0;
        while pace.acquire(500).await.is_zero() {
            free += 1;
            assert!(free < 100, "the valve let an unbounded burst through");
        }
        assert_eq!(free, (500.0 * BURST_SECONDS) as u32);
    }

    #[tokio::test(start_paused = true)]
    async fn sustained_traffic_converges_on_the_configured_rate() {
        let mut pace = Pace::new();
        let started = Instant::now();
        for _ in 0..1_000 {
            pace.acquire(500).await;
        }
        let elapsed = started.elapsed().as_secs_f64();
        let rate = 1_000.0 / elapsed;
        assert!(
            (450.0..=525.0).contains(&rate),
            "1000 messages went out at {rate:.0} msg/sec against a 500 msg/sec valve"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_zero_rate_disables_the_valve() {
        let mut pace = Pace::new();
        for _ in 0..1_000 {
            assert_eq!(pace.acquire(0).await, Duration::ZERO);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn sustained_saturation_warns_once() {
        let (tx, mut log_rx) = unbounded_channel();
        let logger = Arc::new(Logger::new(tx));
        logger.set_level(crate::log::LogLevel::Warn);

        let outbox = Arc::new(Outbox::new(50));
        let sink = Recorder {
            written: Arc::new(Mutex::new(Vec::new())),
            delay: Duration::ZERO,
        };
        for index in 0..64 {
            outbox.register(&format!("key-{index}"));
        }

        let writer = spawn(Arc::clone(&outbox), sink, Arc::clone(&logger));

        let feeding = tokio::spawn({
            let outbox = Arc::clone(&outbox);
            async move {
                for round in 0..600u32 {
                    for index in 0..64 {
                        outbox.enqueue_if_changed(
                            &format!("key-{index}"),
                            update(DrainClass::Gauge, &format!("{round}")),
                        );
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
        });

        tokio::time::sleep(Duration::from_secs(4)).await;
        feeding.abort();
        writer.abort();

        let warnings: Vec<String> = std::iter::from_fn(|| log_rx.try_recv().ok())
            .filter_map(|command| match command {
                Outbound::LogMessage { payload } => Some(payload.message),
                _ => None,
            })
            .filter(|line| line.contains("msg/sec limit"))
            .collect();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_sink_coalesces_rather_than_falling_behind() {
        let outbox = Arc::new(Outbox::new(0));
        let written = Arc::new(Mutex::new(Vec::new()));
        let sink = Recorder {
            written: Arc::clone(&written),
            delay: Duration::from_millis(50),
        };
        outbox.register("key-1");

        let writer = spawn(Arc::clone(&outbox), sink, logger());
        for round in 0..20 {
            outbox.enqueue_if_changed("key-1", update(DrainClass::Gauge, &format!("{round}")));
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        while outbox.depth() > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        writer.abort();

        let seen = written.lock().clone();
        assert!(seen.len() < 20, "the sink was not actually a bottleneck");
        assert_eq!(
            seen.last().map(|(title, _)| title.as_str()),
            Some("19"),
            "the last thing written must be the last thing rendered"
        );
        assert_eq!(outbox.sent_digest("key-1"), Some("19".to_owned()));
    }
}
