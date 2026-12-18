//! Owns the game task's lifetime from the deck side; `sc-telemetry-client` owns the connection.

use std::sync::Arc;

use sc_telemetry_client::{
    stream::{self, GameTask, Receivers},
    ActionsReceiver, ChannelReceiver, ConnectionStatus, FrameReceiver, LifeEvents, Link,
    Passphrase, StatusReceiver, TrackedContract,
};
use sc_telemetry_proto::v1::TriggerableAction;
use tokio::time::Instant;

use crate::log::Logger;

pub struct GameSupervisor {
    addr: String,
    passphrase: Option<Passphrase>,
    task: Option<GameTask>,
    senders: Option<stream::Senders>,
    receivers: Receivers,
    restarted: bool,
    fast_until: Option<Instant>,
}

impl Drop for GameSupervisor {
    fn drop(&mut self) {
        self.abort();
    }
}

impl GameSupervisor {
    pub fn new(addr: impl Into<String>) -> Self {
        let (senders, receivers) = stream::channels();
        Self {
            addr: addr.into(),
            passphrase: None,
            task: None,
            senders: Some(senders),
            receivers,
            restarted: false,
            fast_until: None,
        }
    }

    pub fn addr(&self) -> &str {
        &self.addr
    }

    pub fn is_running(&self) -> bool {
        self.task.as_ref().is_some_and(|task| !task.is_finished())
    }

    /// Does nothing if the task is already running.
    pub fn start(&mut self) {
        if self.is_running() {
            return;
        }
        let senders = match self.senders.take() {
            Some(senders) => senders,
            None => {
                let (senders, receivers) = stream::channels();
                self.receivers = receivers;
                self.restarted = true;
                senders
            }
        };
        self.task = Some(stream::spawn(self.dial(), senders));
    }

    /// Redials if the task is already running.
    pub fn set_addr(&mut self, addr: impl Into<String>, logger: &Arc<Logger>) {
        let addr = addr.into();
        if addr == self.addr {
            return;
        }
        self.addr = addr;
        self.redial(&format!("redialling at {}", self.addr), logger);
    }

    /// Closes any open stream and redials with the new passphrase if the task is running.
    pub fn set_passphrase(&mut self, passphrase: Option<Passphrase>, logger: &Arc<Logger>) {
        if passphrase == self.passphrase {
            return;
        }
        self.passphrase = passphrase;
        self.redial("the telemetry passphrase changed; redialling", logger);
    }

    pub(crate) fn configure(
        &mut self,
        addr: String,
        passphrase: Option<Passphrase>,
        logger: &Arc<Logger>,
    ) {
        if addr != self.addr || passphrase != self.passphrase {
            self.addr = addr;
            self.passphrase = passphrase;
            self.redial("telemetry settings changed; redialling", logger);
        }
    }

    /// Starts the task, or replaces any task not connected, retrying fast until `fast_until`.
    pub fn relaunch(&mut self, fast_until: Instant, logger: &Arc<Logger>) {
        self.fast_until = Some(fast_until);
        if self.is_running() && self.is_connected() {
            return;
        }
        logger.info("the game started; reconnecting now");
        if self.is_running() {
            self.respawn();
        } else {
            self.start();
        }
    }

    fn redial(&mut self, why: &str, logger: &Arc<Logger>) {
        if !self.is_running() {
            return;
        }
        logger.info(why);
        self.respawn();
    }

    fn respawn(&mut self) {
        let dial = self.dial();
        self.abort();
        let (senders, receivers) = stream::channels();
        self.receivers = receivers;
        self.restarted = true;
        self.task = Some(stream::spawn(dial, senders));
    }

    fn dial(&self) -> stream::Dial {
        stream::Dial {
            addr: self.addr.clone(),
            passphrase: self.passphrase.clone(),
            after_rejection: self.status() == ConnectionStatus::Unauthenticated,
            fast_until: self.fast_until,
        }
    }

    pub fn reconnect_now(&self) {
        if let Some(task) = &self.task {
            task.reconnect_now();
        }
    }

    pub fn abort(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }

    pub fn take_restarted(&mut self) -> bool {
        std::mem::take(&mut self.restarted)
    }

    pub fn status(&self) -> ConnectionStatus {
        self.receivers.status.borrow().clone()
    }

    pub fn is_connected(&self) -> bool {
        *self.receivers.status.borrow() == ConnectionStatus::Connected
    }

    pub fn status_receiver(&self) -> StatusReceiver {
        self.receivers.status.clone()
    }

    pub fn frame_receiver(&self) -> FrameReceiver {
        self.receivers.frames.clone()
    }

    pub fn life(&self) -> LifeEvents {
        *self.receivers.life.borrow()
    }

    pub fn contract(&self) -> Option<TrackedContract> {
        self.receivers.contract.borrow().current().cloned()
    }

    pub fn channel_receiver(&self) -> ChannelReceiver {
        self.receivers.channel.clone()
    }

    /// `None` when no session is live; a fresh `Some` arrives exactly once per connect.
    pub fn actions_receiver(&self) -> ActionsReceiver {
        self.receivers.actions.clone()
    }

    pub fn actions(&self) -> Option<Arc<[TriggerableAction]>> {
        self.receivers.actions.borrow().clone()
    }

    /// `None` means no session is live; the caller reports "not connected" rather than dialling.
    pub fn channel(&self) -> Option<Link> {
        self.receivers.channel.borrow().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    fn logger() -> Arc<Logger> {
        Arc::new(Logger::new(unbounded_channel().0))
    }

    #[tokio::test]
    async fn nothing_is_dialled_until_the_first_key_appears() {
        let supervisor = GameSupervisor::new("127.0.0.1:2942");
        assert!(!supervisor.is_running());
        assert_eq!(supervisor.status(), ConnectionStatus::disconnected());
        assert!(supervisor.channel().is_none());
    }

    #[tokio::test]
    async fn starting_twice_keeps_one_task() {
        let mut supervisor = GameSupervisor::new("127.0.0.1:1");
        supervisor.start();
        assert!(supervisor.is_running());
        assert!(!supervisor.take_restarted());

        supervisor.start();
        assert!(
            !supervisor.take_restarted(),
            "a second start must not replace the running task"
        );
        supervisor.abort();
    }

    #[tokio::test]
    async fn changing_the_address_before_starting_needs_no_restart() {
        let mut supervisor = GameSupervisor::new("127.0.0.1:2942");
        supervisor.set_addr("127.0.0.1:2943", &logger());
        assert_eq!(supervisor.addr(), "127.0.0.1:2943");
        assert!(!supervisor.take_restarted());
        assert!(!supervisor.is_running());
    }

    #[tokio::test]
    async fn changing_the_address_while_running_replaces_the_task_and_its_channels() {
        let mut supervisor = GameSupervisor::new("127.0.0.1:1");
        supervisor.start();
        let stale = supervisor.status_receiver();

        supervisor.set_addr("127.0.0.1:2", &logger());
        assert_eq!(supervisor.addr(), "127.0.0.1:2");
        assert!(supervisor.take_restarted());
        assert!(!supervisor.take_restarted(), "the flag is taken, not read");
        assert!(supervisor.is_running());

        let fresh = supervisor.status_receiver();
        assert!(!stale.same_channel(&fresh));
        supervisor.abort();
    }

    #[tokio::test]
    async fn an_unchanged_address_does_not_restart_anything() {
        let mut supervisor = GameSupervisor::new("127.0.0.1:1");
        supervisor.start();
        supervisor.set_addr("127.0.0.1:1", &logger());
        assert!(!supervisor.take_restarted());
        supervisor.abort();
    }

    #[tokio::test]
    async fn restarting_after_an_abort_makes_new_channels() {
        let mut supervisor = GameSupervisor::new("127.0.0.1:1");
        supervisor.start();
        let first = supervisor.status_receiver();
        supervisor.abort();

        supervisor.start();
        assert!(supervisor.take_restarted());
        assert!(!first.same_channel(&supervisor.status_receiver()));
        supervisor.abort();
    }
}

#[cfg(test)]
mod passphrase_tests {
    use super::*;
    use sc_telemetry_mock::{sample_frames, MockServer};
    use std::time::Duration;
    use tokio::sync::mpsc::unbounded_channel;

    async fn wait_for(supervisor: &GameSupervisor, want: &ConnectionStatus) {
        let mut status = supervisor.status_receiver();
        tokio::time::timeout(Duration::from_secs(5), async {
            while *status.borrow_and_update() != *want {
                status.changed().await.expect("status stays open");
            }
        })
        .await
        .unwrap_or_else(|_| panic!("never reached {want:?}"));
    }

    #[tokio::test]
    async fn a_new_passphrase_after_a_refusal_waits_out_the_throttle_and_connects() {
        let logger = Arc::new(Logger::new(unbounded_channel().0));
        let mock = MockServer::builder()
            .frames(sample_frames(1))
            .passphrase("right-words-here")
            .start()
            .await;
        let mut supervisor = GameSupervisor::new(mock.addr().to_string());
        supervisor.set_passphrase(Passphrase::parse("wrong").expect("valid"), &logger);
        supervisor.start();
        wait_for(&supervisor, &ConnectionStatus::Unauthenticated).await;
        let refused_at = std::time::Instant::now();

        supervisor.set_passphrase(
            Passphrase::parse("right-words-here").expect("valid"),
            &logger,
        );
        assert!(supervisor.take_restarted());
        wait_for(&supervisor, &ConnectionStatus::Connected).await;
        assert!(refused_at.elapsed() >= stream::AUTH_RETRY_GAP);
        assert_eq!(mock.counters().rejected_calls, 1);
        supervisor.abort();
    }

    fn launch_deadline() -> tokio::time::Instant {
        tokio::time::Instant::now() + Duration::from_secs(180)
    }

    #[tokio::test]
    async fn a_launch_starts_a_task_that_was_not_running() {
        let logger = Arc::new(Logger::new(unbounded_channel().0));
        let mut supervisor = GameSupervisor::new("127.0.0.1:1");
        let deadline = launch_deadline();

        supervisor.relaunch(deadline, &logger);
        assert!(supervisor.is_running());
        assert_eq!(supervisor.dial().fast_until, Some(deadline));
        supervisor.abort();
    }

    #[tokio::test]
    async fn a_launch_replaces_a_refused_task_after_the_gap() {
        let logger = Arc::new(Logger::new(unbounded_channel().0));
        let mock = MockServer::builder()
            .frames(sample_frames(1))
            .passphrase("right-words-here")
            .start()
            .await;
        let mut supervisor = GameSupervisor::new(mock.addr().to_string());
        supervisor.set_passphrase(Passphrase::parse("held-words").expect("valid"), &logger);
        supervisor.start();
        wait_for(&supervisor, &ConnectionStatus::Unauthenticated).await;
        mock.reconfigure(|behaviour| behaviour.passphrase = Some("held-words".into()));
        let before = mock.counters();

        supervisor.relaunch(launch_deadline(), &logger);
        assert!(supervisor.take_restarted());
        tokio::time::sleep(Duration::from_millis(900)).await;
        let during_gap = mock.counters();
        assert_eq!(during_gap.rejected_calls, before.rejected_calls);
        assert_eq!(during_gap.stream_opens, before.stream_opens);
        assert_eq!(
            during_gap.list_actions_calls.len(),
            before.list_actions_calls.len()
        );

        wait_for(&supervisor, &ConnectionStatus::Connected).await;
        supervisor.abort();
    }

    #[tokio::test]
    async fn a_launch_while_connected_keeps_the_task_and_widens_the_next_dial() {
        let logger = Arc::new(Logger::new(unbounded_channel().0));
        let mock = MockServer::builder().frames(sample_frames(1)).start().await;
        let mut supervisor = GameSupervisor::new(mock.addr().to_string());
        supervisor.start();
        wait_for(&supervisor, &ConnectionStatus::Connected).await;
        let deadline = launch_deadline();

        supervisor.relaunch(deadline, &logger);
        assert!(!supervisor.take_restarted());
        assert!(supervisor.is_connected());
        assert_eq!(supervisor.dial().fast_until, Some(deadline));
        supervisor.abort();
    }

    #[tokio::test]
    async fn the_launch_window_survives_a_passphrase_redial() {
        let logger = Arc::new(Logger::new(unbounded_channel().0));
        let mut supervisor = GameSupervisor::new("127.0.0.1:1");
        let deadline = launch_deadline();
        supervisor.relaunch(deadline, &logger);
        supervisor.take_restarted();

        supervisor.set_passphrase(Passphrase::parse("new-words").expect("valid"), &logger);
        assert!(supervisor.take_restarted());
        assert!(supervisor.is_running());
        assert_eq!(supervisor.dial().fast_until, Some(deadline));
        supervisor.abort();
    }
}
