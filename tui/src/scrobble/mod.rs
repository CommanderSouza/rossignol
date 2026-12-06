//! Playback reports for the music server.
//!
//! A pure snapshot-diff state machine ([`monitor`]) decides *when* a listen counts, and a
//! durable JSONL queue ([`queue`]) makes exact OpenSubsonic submissions crash-safe until the
//! server bridge confirms them. Both run loops (TUI and daemon) feed the actor ([`actor`]) the
//! same [`crate::media::MediaSnapshot`] they already publish to the OS media session — the one
//! place the two playback owners converge — via [`ScrobbleHandle::observe`], which derives an
//! [`Observation`] and rate-gates the channel traffic.

pub mod actor;
mod lifetime;
pub mod monitor;
pub mod queue;

#[cfg(test)]
mod handle_closed_tests;
#[cfg(test)]
mod terminal_delivery_tests;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub use actor::{OpenSubsonicSubmissionAck, ScrobbleCmd, ScrobbleEvent, spawn};
pub use monitor::{Observation, ObservedTrack};

use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, mpsc::Sender};

use crate::util::delivery::{DeliveryError, DeliveryReceipt, DeliveryResult};

/// One listen's metadata, as recorded in the queue and handed to the music-server bridge.
/// No secrets — `Debug` is fine and useful in queue logs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScrobbleTrack {
    /// Stable track identity (the app's `video_id`); keys queue entries and dedupe.
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_subsonic_item: Option<crate::open_subsonic::OpenSubsonicItemRef>,
    pub artist: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// Whole seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u32>,
    /// Shareable track URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_url: Option<String>,
    /// Listen START time, UTC unix seconds.
    pub started_unix: i64,
}

impl Observation {
    /// Derive an observation from the snapshot both run loops already build. Injects the
    /// clocks here so the monitor stays deterministic under test.
    pub fn from_media(snapshot: &crate::media::MediaSnapshot) -> Self {
        use crate::media::MediaPlaybackStatus;
        let track = snapshot.track.as_ref().map(|t| {
            let is_local = t.key.starts_with("local:");
            ObservedTrack {
                key: t.key.clone(),
                open_subsonic_item: t.open_subsonic_item.clone(),
                title: t.title.clone(),
                // `Song::local_file` fills a "Local file" placeholder for untagged files;
                // that is display text, not an artist — scrobbling treats it as absent.
                artist: if is_local && t.artist == "Local file" {
                    String::new()
                } else {
                    t.artist.clone()
                },
                album: t.album.clone(),
                duration: t.duration,
                is_live: t.is_live,
                is_local,
                origin_url: t.url.clone(),
            }
        });
        Self {
            playing: snapshot.status == MediaPlaybackStatus::Playing,
            stopped: snapshot.status == MediaPlaybackStatus::Stopped,
            position: snapshot.position_now(),
            position_epoch: snapshot.position_epoch,
            rate: snapshot.rate,
            at: Instant::now(),
            wall_unix: crate::signals::unix_now(),
            track,
        }
    }
}

/// Bounded delivery envelope for observations. Compatible heartbeats retain the first and latest
/// snapshots plus cumulative track-time evidence, avoiding both unbounded buffering and lost
/// scrobble-threshold credit while the actor inbox is saturated.
#[derive(Clone)]
pub struct ObservationBatch {
    first: Observation,
    latest: Option<Observation>,
    preserved_credit: f64,
}

impl ObservationBatch {
    pub(crate) fn single(observation: Observation) -> Self {
        Self {
            first: observation,
            latest: None,
            preserved_credit: 0.0,
        }
    }

    fn merge(&mut self, incoming: Self) {
        debug_assert!(self.can_merge(&incoming));
        let previous = self.latest.as_ref().unwrap_or(&self.first);
        let bridge_credit = previous.credit_until(&incoming.first);
        self.preserved_credit = (self.preserved_credit + bridge_credit + incoming.preserved_credit)
            .min(monitor::MAX_PRESERVED_CREDIT);
        self.latest = Some(incoming.latest.unwrap_or(incoming.first));
    }

    fn can_merge(&self, incoming: &Self) -> bool {
        observations_are_merge_compatible(
            self.latest.as_ref().unwrap_or(&self.first),
            &incoming.first,
        )
    }

    fn ends_terminal(&self) -> bool {
        !self.latest.as_ref().unwrap_or(&self.first).playing
    }

    pub(crate) fn into_parts(self) -> (Observation, Option<(Observation, f64)>) {
        let tail = self.latest.map(|latest| (latest, self.preserved_credit));
        (self.first, tail)
    }

    #[cfg(test)]
    fn latest(&self) -> &Observation {
        self.latest.as_ref().unwrap_or(&self.first)
    }
}

fn observations_are_merge_compatible(previous: &Observation, next: &Observation) -> bool {
    previous.playing == next.playing
        && previous.stopped == next.stopped
        && previous.position_epoch == next.position_epoch
        && match (&previous.track, &next.track) {
            (None, None) => true,
            (Some(previous), Some(next)) => previous == next,
            _ => false,
        }
}

/// The run loops' handle: derives + rate-gates observations, forwards commands.
///
/// The TUI publishes a snapshot after *every* reducer message (scrolling included), so
/// `observe` only forwards when the scrobble-relevant fingerprint changed or a ~1s
/// heartbeat is due while playing — the actor sees ~1 Hz, the reducer path stays free of
/// channel traffic.
pub struct ScrobbleHandle {
    tx: Sender<ScrobbleCmd>,
    shutdown_tx: Sender<ShutdownRequest>,
    pending: Arc<PendingCommands>,
    /// The actor owns durable append/fsync work on an isolated OS thread. Retaining its join
    /// handle is the process-lifetime half of the admission contract: a caller may stop waiting
    /// for a receipt, but normal teardown cannot detach accepted work and then exit underneath it.
    actor_thread: Option<std::thread::JoinHandle<()>>,
    last_fingerprint: Option<Fingerprint>,
    last_sent: Option<Instant>,
    last_rejection_log: Option<Instant>,
    retry_needed: bool,
}

pub(crate) struct ShutdownRequest {
    done: tokio::sync::oneshot::Sender<Result<(), DeliveryError>>,
}

const PENDING_COMMAND_CAPACITY: usize = 16;
const PENDING_TERMINAL_CAPACITY: usize = PENDING_COMMAND_CAPACITY;

#[derive(Default)]
struct PendingCommands {
    state: Mutex<PendingState>,
    drained: Notify,
}

#[derive(Default)]
struct PendingState {
    commands: VecDeque<Box<ObservationBatch>>,
    /// One observation-only tail slot, used once the ordinary backlog is full.
    observation_reserve: Option<Box<ObservationBatch>>,
    /// A bounded paused/stopped FIFO after the ordinary transition budget. Only compatible
    /// observations coalesce: stop, track, and epoch changes stay ordered. Overflow is
    /// `Busy` rather than an acknowledged lossy first/latest summary.
    terminal_observations: VecDeque<Box<ObservationBatch>>,
    /// Latest terminal observation rejected with `Busy`. This is deliberately outside the
    /// admitted FIFO: ordinary retries still receive an honest rejection and may admit a newer
    /// snapshot, while shutdown seals this single bounded tail and applies it only after every
    /// accepted command. Keeping it in actor-shared state makes that final recovery independent
    /// of the caller's paused/stopped retry timer and future lifetime.
    terminal_retry: Option<Box<ObservationBatch>>,
    drainer_running: bool,
    closed: bool,
    shutting_down: bool,
}

impl PendingState {
    fn backlog_is_empty(&self) -> bool {
        self.commands.is_empty()
            && self.observation_reserve.is_none()
            && self.terminal_observations.is_empty()
    }
}

#[derive(PartialEq)]
struct Fingerprint {
    track: Option<ObservedTrack>,
    playing: bool,
    stopped: bool,
    epoch: u64,
    rate_bits: u64,
}

impl ScrobbleHandle {
    #[cfg(test)]
    pub(crate) fn new(tx: Sender<ScrobbleCmd>, shutdown_tx: Sender<ShutdownRequest>) -> Self {
        Self::with_pending(tx, shutdown_tx, Arc::new(PendingCommands::default()), None)
    }

    fn with_pending(
        tx: Sender<ScrobbleCmd>,
        shutdown_tx: Sender<ShutdownRequest>,
        pending: Arc<PendingCommands>,
        actor_thread: Option<std::thread::JoinHandle<()>>,
    ) -> Self {
        Self {
            tx,
            shutdown_tx,
            pending,
            actor_thread,
            last_fingerprint: None,
            last_sent: None,
            last_rejection_log: None,
            retry_needed: false,
        }
    }

    pub fn observe(&mut self, snapshot: &crate::media::MediaSnapshot) -> DeliveryResult {
        self.observe_derived(Observation::from_media(snapshot))
    }

    /// Seal the current playback interval at a fresh monotonic instant before the audio owner is
    /// retired.
    ///
    /// Marking the snapshot non-playing makes it a terminal observation for the bounded delivery
    /// lane, so saturation retains it in the shutdown-only retry slot. The track itself remains
    /// present: the monitor first credits the elapsed playing interval, evaluates its threshold,
    /// and only then disarms further wall-clock credit.
    pub fn observe_shutdown(&mut self, snapshot: &crate::media::MediaSnapshot) -> DeliveryResult {
        let mut observation = Observation::from_media(snapshot);
        observation.playing = false;
        self.observe_derived(observation)
    }

    fn observe_derived(&mut self, obs: Observation) -> DeliveryResult {
        let terminal = !obs.playing;
        let fingerprint = Fingerprint {
            track: obs.track.clone(),
            playing: obs.playing,
            stopped: obs.stopped,
            epoch: obs.position_epoch,
            rate_bits: crate::util::finite_or(obs.rate, 1.0).to_bits(),
        };
        let heartbeat_due = self
            .last_sent
            .is_none_or(|t| t.elapsed().as_secs_f64() >= 1.0);
        if !self.retry_needed
            && self.last_fingerprint.as_ref() == Some(&fingerprint)
            && !(obs.playing && heartbeat_due)
        {
            return Ok(DeliveryReceipt::Coalesced {
                replaced_existing: true,
                evicted_oldest: false,
            });
        }

        let receipt = match self.admit_observation(Box::new(ObservationBatch::single(obs))) {
            Ok(receipt) => receipt,
            Err(error) => {
                self.retry_needed = error == DeliveryError::Busy;
                if self
                    .last_rejection_log
                    .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(5))
                {
                    if terminal {
                        tracing::warn!(
                            delivery_outcome = error.reason(),
                            "scrobble observation queue rejected terminal snapshot"
                        );
                    } else {
                        tracing::debug!(
                            delivery_outcome = error.reason(),
                            "scrobble observation queue rejected snapshot"
                        );
                    }
                    self.last_rejection_log = Some(Instant::now());
                }
                return Err(error);
            }
        };
        self.retry_needed = false;
        self.last_fingerprint = Some(fingerprint);
        self.last_sent = Some(Instant::now());
        Ok(receipt)
    }

    pub fn heartbeat_due(&self) -> bool {
        self.last_sent
            .is_none_or(|t| t.elapsed().as_secs_f64() >= 1.0)
    }

    /// A prior `Busy` result must be retried even while playback is paused/stopped and therefore
    /// has no ordinary heartbeat. Owner loops use this to park a low-rate retry timer.
    pub fn retry_needed(&self) -> bool {
        self.retry_needed
    }

    fn admit_observation(&self, observation: Box<ObservationBatch>) -> DeliveryResult {
        let mut state = lock_pending(&self.pending.state);
        if state.closed || state.shutting_down || self.tx.is_closed() {
            state.closed |= self.tx.is_closed();
            return Err(DeliveryError::Closed);
        }

        let terminal_retry = observation.ends_terminal().then(|| observation.clone());

        if !state.drainer_running && state.backlog_is_empty() {
            match self.tx.try_send(ScrobbleCmd::Observe(observation)) {
                Ok(()) => {
                    state.terminal_retry = None;
                    return Ok(DeliveryReceipt::Enqueued);
                }
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                    state.closed = true;
                    return Err(DeliveryError::Closed);
                }
                Err(tokio::sync::mpsc::error::TrySendError::Full(ScrobbleCmd::Observe(
                    observation,
                ))) => {
                    let result =
                        stage_pending_locked(&self.tx, &self.pending, &mut state, observation);
                    update_terminal_retry(&mut state, terminal_retry, &result);
                    return result;
                }
            }
        }

        let result = stage_pending_locked(&self.tx, &self.pending, &mut state, observation);
        update_terminal_retry(&mut state, terminal_retry, &result);
        result
    }
}

fn update_terminal_retry(
    state: &mut PendingState,
    terminal_retry: Option<Box<ObservationBatch>>,
    result: &DeliveryResult,
) {
    match result {
        Ok(_) => state.terminal_retry = None,
        Err(DeliveryError::Busy) => {
            // A newer rejected terminal snapshot supersedes the previous rejected candidate.
            // A rejected playing heartbeat does not erase the last terminal edge; its eventual
            // successful retry will clear the slot atomically.
            if terminal_retry.is_some() {
                state.terminal_retry = terminal_retry;
            }
        }
        Err(_) => {}
    }
}

fn take_terminal_retry(pending: &PendingCommands) -> Option<Box<ObservationBatch>> {
    lock_pending(&pending.state).terminal_retry.take()
}

fn lock_pending(pending: &Mutex<PendingState>) -> std::sync::MutexGuard<'_, PendingState> {
    pending.lock().unwrap_or_else(|poisoned| {
        tracing::warn!("scrobble command backlog mutex poisoned; recovering");
        poisoned.into_inner()
    })
}

fn stage_pending_locked(
    tx: &Sender<ScrobbleCmd>,
    pending: &Arc<PendingCommands>,
    state: &mut PendingState,
    latest: Box<ObservationBatch>,
) -> DeliveryResult {
    let started_drainer = !state.drainer_running;
    if started_drainer {
        state.drainer_running = true;
        // Spawn while the mutex is held. The new thread cannot inspect an empty backlog before
        // the command below is staged, and failure is explicit without publishing a receipt for
        // work that has nowhere to go.
        if !spawn_pending_drainer(tx.clone(), Arc::clone(pending)) {
            state.drainer_running = false;
            return Err(DeliveryError::Busy);
        }
    }

    let replaced_existing = if !state.terminal_observations.is_empty() {
        stage_terminal_observation(state, latest)?
    } else if let Some(reserved) = state.observation_reserve.as_mut() {
        if reserved.can_merge(&latest) {
            reserved.merge(*latest);
            true
        } else if latest.ends_terminal() {
            // The ordinary reserve may contain an incompatible playing/track edge. Keep it
            // ordered and retain the final pause/stop in the dedicated tail slot.
            stage_terminal_observation(state, latest)?
        } else {
            return Err(DeliveryError::Busy);
        }
    } else if state
        .commands
        .back()
        .is_some_and(|current| current.can_merge(&latest))
    {
        let current = state
            .commands
            .back_mut()
            .expect("compatible pending observation changed under the mutex");
        current.merge(*latest);
        true
    } else if state.commands.len() < PENDING_COMMAND_CAPACITY {
        state.commands.push_back(latest);
        false
    } else {
        state.observation_reserve = Some(latest);
        false
    };

    if !started_drainer {
        return if replaced_existing {
            Ok(DeliveryReceipt::Coalesced {
                replaced_existing,
                evicted_oldest: false,
            })
        } else {
            Ok(DeliveryReceipt::Deferred)
        };
    }
    Ok(DeliveryReceipt::Deferred)
}

fn stage_terminal_observation(
    state: &mut PendingState,
    latest: Box<ObservationBatch>,
) -> Result<bool, DeliveryError> {
    if let Some(current) = state.terminal_observations.back_mut()
        && current.can_merge(&latest)
    {
        current.merge(*latest);
        Ok(true)
    } else if !latest.ends_terminal() {
        Err(DeliveryError::Busy)
    } else if state.terminal_observations.len() < PENDING_TERMINAL_CAPACITY {
        state.terminal_observations.push_back(latest);
        Ok(false)
    } else {
        Err(DeliveryError::Busy)
    }
}

fn spawn_pending_drainer(tx: Sender<ScrobbleCmd>, pending: Arc<PendingCommands>) -> bool {
    std::thread::Builder::new()
        .name("ytt-scrobble-delivery".to_owned())
        .spawn(move || {
            loop {
                {
                    let mut state = lock_pending(&pending.state);
                    if state.backlog_is_empty() {
                        state.drainer_running = false;
                        pending.drained.notify_waiters();
                        return;
                    }
                }
                let observation = {
                    let mut state = lock_pending(&pending.state);
                    let next = state
                        .commands
                        .pop_front()
                        .or_else(|| state.observation_reserve.take())
                        .or_else(|| state.terminal_observations.pop_front());
                    match next {
                        Some(observation) => observation,
                        None => {
                            state.drainer_running = false;
                            pending.drained.notify_waiters();
                            return;
                        }
                    }
                };
                if tx.blocking_send(ScrobbleCmd::Observe(observation)).is_err() {
                    let mut state = lock_pending(&pending.state);
                    state.commands.clear();
                    state.observation_reserve = None;
                    state.terminal_observations.clear();
                    state.terminal_retry = None;
                    state.drainer_running = false;
                    state.closed = true;
                    pending.drained.notify_waiters();
                    return;
                }
            }
        })
        .is_ok()
}

async fn wait_until_pending_drained(pending: &PendingCommands) -> Result<(), DeliveryError> {
    loop {
        let notified = pending.drained.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        {
            let state = lock_pending(&pending.state);
            if state.closed {
                return Err(DeliveryError::Closed);
            }
            if !state.drainer_running && state.backlog_is_empty() {
                return Ok(());
            }
        }
        notified.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_handle(
        capacity: usize,
    ) -> (
        ScrobbleHandle,
        tokio::sync::mpsc::Receiver<ScrobbleCmd>,
        tokio::sync::mpsc::Receiver<ShutdownRequest>,
    ) {
        let (tx, rx) = tokio::sync::mpsc::channel(capacity);
        let (shutdown_tx, shutdown_rx) = tokio::sync::mpsc::channel(1);
        (ScrobbleHandle::new(tx, shutdown_tx), rx, shutdown_rx)
    }

    fn filler() -> ScrobbleCmd {
        ScrobbleCmd::Observe(Box::new(ObservationBatch::single(Observation::from_media(
            &crate::media::MediaSnapshot::idle(),
        ))))
    }

    #[tokio::test(flavor = "current_thread")]
    async fn full_inbox_retains_latest_observation_without_another_heartbeat() {
        let (mut handle, mut rx, _shutdown_rx) = test_handle(1);
        assert!(handle.tx.try_send(filler()).is_ok());

        let first = crate::media::MediaSnapshot::idle();
        let mut stopped = crate::media::MediaSnapshot::idle();
        stopped.position_epoch = 7;
        assert!(handle.observe(&first).is_ok());
        assert!(handle.observe(&stopped).is_ok());
        assert_eq!(handle.last_fingerprint.as_ref().map(|f| f.epoch), Some(7));
        assert!(handle.last_sent.is_some());

        assert!(matches!(rx.recv().await, Some(ScrobbleCmd::Observe(_))));
        assert!(matches!(
            rx.recv().await,
            Some(ScrobbleCmd::Observe(observation)) if observation.latest().position_epoch == 0
        ));
        assert!(matches!(
            rx.recv().await,
            Some(ScrobbleCmd::Observe(observation)) if observation.latest().position_epoch == 7
        ));
    }

    #[test]
    fn saturated_pre_config_backlog_retains_final_pause_stop_after_incompatible_reserve() {
        let (mut handle, _rx, _shutdown_rx) = test_handle(1);
        {
            let mut state = lock_pending(&handle.pending.state);
            // Model a drainer blocked on a full actor inbox: sixteen distinct transitions occupy
            // the ordinary queue and an incompatible playing edge already owns its reserve.
            state.drainer_running = true;
            for epoch in 1..=PENDING_COMMAND_CAPACITY as u64 {
                let mut edge = Observation::from_media(&crate::media::MediaSnapshot::idle());
                edge.playing = true;
                edge.stopped = false;
                edge.position_epoch = epoch;
                state
                    .commands
                    .push_back(Box::new(ObservationBatch::single(edge)));
            }
            let mut reserved = Observation::from_media(&crate::media::MediaSnapshot::idle());
            reserved.playing = true;
            reserved.stopped = false;
            reserved.position_epoch = 500;
            state.observation_reserve = Some(Box::new(ObservationBatch::single(reserved)));
        }

        let mut paused = crate::media::MediaSnapshot::idle();
        paused.status = crate::media::MediaPlaybackStatus::Paused;
        paused.position_epoch = 777;
        assert!(handle.observe(&paused).is_ok());
        let mut stopped = crate::media::MediaSnapshot::idle();
        stopped.position_epoch = 778;
        assert!(handle.observe(&stopped).is_ok());

        assert_eq!(handle.last_fingerprint.as_ref().map(|f| f.epoch), Some(778));
        let state = lock_pending(&handle.pending.state);
        assert_eq!(state.commands.len(), PENDING_COMMAND_CAPACITY);
        assert_eq!(
            state
                .observation_reserve
                .as_ref()
                .expect("playing reserve remains ordered first")
                .latest()
                .position_epoch,
            500
        );
        assert_eq!(state.terminal_observations.len(), 2);
        let paused = state.terminal_observations.front().unwrap().latest();
        assert_eq!(paused.position_epoch, 777);
        assert!(!paused.playing);
        assert!(!paused.stopped);
        let stopped = state.terminal_observations.back().unwrap().latest();
        assert_eq!(stopped.position_epoch, 778);
        assert!(!stopped.playing);
        assert!(stopped.stopped);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn saturated_incompatible_lane_delivers_terminal_edges_in_order_without_retry() {
        let (mut handle, mut rx, _shutdown_rx) = test_handle(1);
        assert!(
            handle.tx.try_send(filler()).is_ok(),
            "actor inbox starts full"
        );
        {
            let mut state = lock_pending(&handle.pending.state);
            // Model the delivery thread blocked on that full inbox. Its ordinary reserve already
            // contains an incompatible playing edge, forcing terminal states into the dedicated
            // bounded lane without relying on scheduler timing.
            state.drainer_running = true;
            let mut reserved = Observation::from_media(&crate::media::MediaSnapshot::idle());
            reserved.playing = true;
            reserved.stopped = false;
            reserved.position_epoch = 500;
            state.observation_reserve = Some(Box::new(ObservationBatch::single(reserved)));
        }

        for (epoch, status) in [
            (777, crate::media::MediaPlaybackStatus::Paused),
            (778, crate::media::MediaPlaybackStatus::Stopped),
            (779, crate::media::MediaPlaybackStatus::Paused),
            (780, crate::media::MediaPlaybackStatus::Stopped),
        ] {
            let mut terminal = crate::media::MediaSnapshot::idle();
            terminal.status = status;
            terminal.position_epoch = epoch;
            assert!(handle.observe(&terminal).is_ok());
        }
        {
            let state = lock_pending(&handle.pending.state);
            assert_eq!(state.terminal_observations.len(), 4);
            assert_eq!(
                state
                    .terminal_observations
                    .iter()
                    .map(|batch| batch.latest().position_epoch)
                    .collect::<Vec<_>>(),
                vec![777, 778, 779, 780]
            );
        }

        assert!(spawn_pending_drainer(
            handle.tx.clone(),
            Arc::clone(&handle.pending)
        ));
        assert!(matches!(rx.recv().await, Some(ScrobbleCmd::Observe(_))));
        assert!(matches!(
            rx.recv().await,
            Some(ScrobbleCmd::Observe(observation))
                if observation.latest().position_epoch == 500
        ));
        for epoch in 777..=780 {
            assert!(matches!(
                rx.recv().await,
                Some(ScrobbleCmd::Observe(terminal))
                    if terminal.latest().position_epoch == epoch
            ));
        }
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            wait_until_pending_drained(&handle.pending),
        )
        .await
        .expect("delivery thread drains deterministically")
        .expect("actor lane remains open");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn thirty_heartbeats_during_saturation_preserve_threshold_credit() {
        let (handle, mut rx, _shutdown_rx) = test_handle(1);
        assert!(handle.tx.try_send(filler()).is_ok());
        let track = ObservedTrack {
            key: "saturated-track".to_owned(),
            open_subsonic_item: None,
            title: "Saturated Track".to_owned(),
            artist: "Artist".to_owned(),
            album: None,
            duration: Some(40.0),
            is_live: false,
            is_local: false,
            origin_url: None,
        };
        let started_at = Instant::now();
        let started_unix = crate::signals::unix_now();
        for step in 0..=30_u64 {
            let observation = Observation {
                track: Some(track.clone()),
                playing: true,
                stopped: false,
                position: step as f64,
                position_epoch: 1,
                rate: 1.0,
                at: started_at + std::time::Duration::from_secs(step),
                wall_unix: started_unix + step as i64,
            };
            assert!(
                handle
                    .admit_observation(Box::new(ObservationBatch::single(observation,)))
                    .is_ok()
            );
        }

        assert!(matches!(rx.recv().await, Some(ScrobbleCmd::Observe(_))));
        let mut monitor = monitor::ScrobbleMonitor::new();
        let mut actions = Vec::new();
        let mut previous: Option<Observation> = None;
        let mut delivered_credit = 0.0;
        loop {
            let Some(ScrobbleCmd::Observe(batch)) = rx.recv().await else {
                panic!("coalesced heartbeat batch must reach the actor")
            };
            let (first, tail) = batch.into_parts();
            if let Some(previous) = previous.as_ref() {
                delivered_credit += previous.credit_until(&first);
            }
            actions.extend(monitor.observe(&first));
            let latest = if let Some((latest, preserved_credit)) = tail {
                delivered_credit += preserved_credit;
                actions.extend(monitor.observe_with_preserved_credit(&latest, preserved_credit));
                latest
            } else {
                first
            };
            let complete = latest.position == 30.0;
            previous = Some(latest);
            if complete {
                break;
            }
        }

        assert!(actions.iter().any(|action| matches!(
            action,
            monitor::ScrobbleAction::Scrobble(track) if track.key == "saturated-track"
        )));
        assert_eq!(delivered_credit, 30.0);
    }
}
