//! The playback-report actor: owns the monitor and the durable queue of exact music-server
//! (OpenSubsonic) play submissions. Fed by [`super::ScrobbleHandle::observe`]; talks back with
//! music-server submissions and rare queue-health notices.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicU8;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::Receiver;
#[cfg(test)]
use tokio::sync::oneshot;

use super::monitor::{ScrobbleAction, ScrobbleMonitor};
use super::queue::{
    OPEN_SUBSONIC_QUEUE_CAP, QueueDropSummary, QueueEntry, QueueFile, QueueFlushLock, compact,
};
use super::{
    ObservationBatch, PendingCommands, ScrobbleHandle, ScrobbleTrack, ShutdownRequest,
    take_terminal_retry, wait_until_pending_drained,
};
use crate::util::backpressure::{SCROBBLE_CONTROL_QUEUE, SCROBBLE_QUEUE, bounded_channel};
use crate::util::delivery::DeliveryError;

mod open_subsonic_ack;
pub use open_subsonic_ack::OpenSubsonicSubmissionAck;
#[cfg(test)]
use open_subsonic_ack::{MARKER_ACK_IDLE, MARKER_ACK_QUEUED, OpenSubsonicMarkerAckStage};
use open_subsonic_ack::{OpenSubsonicMarkerAckRequest, PendingOpenSubsonicMarkerAcks};

/// Debounce between a queue append and the flush that delivers it.
const FLUSH_DEBOUNCE: Duration = Duration::from_secs(2);
/// Poll cadence while entries remain pending (also the backoff floor).
const FLUSH_RETRY: Duration = Duration::from_secs(30);
/// First flush after spawn — delivers leftovers from the previous run.
const FLUSH_ON_START: Duration = Duration::from_secs(10);
/// Leave room inside the run loop's outer 1.5s quit budget for scheduling and acknowledgement.
const SHUTDOWN_FLUSH_BUDGET: Duration = Duration::from_secs(1);

pub enum ScrobbleCmd {
    Observe(Box<ObservationBatch>),
}

/// Events back to the app.
#[allow(
    clippy::large_enum_variant,
    reason = "submission events cross a bounded channel and retaining the full track avoids a second allocation"
)]
pub enum ScrobbleEvent {
    /// Scrobbles are piling up undelivered (emitted at most once an hour), or a durable
    /// append failed. `pending == 0` is the one-shot recovery signal after append storage
    /// becomes writable again; it does not claim that network delivery is complete.
    QueueStalled { pending: usize },
    /// A queue retention category exceeded its cap and eligible delivery markers were dropped.
    /// `dropped` is the actor-lifetime cumulative total, so a latest-value event transport
    /// may coalesce repeated notifications without understating permanent data loss.
    QueueDropped { dropped: usize },
    /// An exact OpenSubsonic item crossed a playback threshold. Delivery to the server
    /// bridge stays on the playback owner's durable work lane; the scrobble actor never
    /// owns server credentials or mutates the bridge store directly.
    OpenSubsonic {
        event_id: String,
        kind: crate::open_subsonic::OpenSubsonicScrobbleKind,
        track: ScrobbleTrack,
        /// Present only for durable submissions. Now-playing remains an ephemeral notification.
        confirmation: Option<OpenSubsonicSubmissionAck>,
    },
}

type EventSink = Arc<dyn Fn(ScrobbleEvent) + Send + Sync>;

/// Spawn the actor; returns the run loop's handle. The default queue path is used —
/// tests drive [`Actor`] pieces directly instead.
pub fn spawn(emit: impl Fn(ScrobbleEvent) + Send + Sync + 'static) -> ScrobbleHandle {
    let (tx, rx) = bounded_channel(SCROBBLE_QUEUE);
    let (shutdown_tx, shutdown_rx) = bounded_channel(SCROBBLE_CONTROL_QUEUE);
    let pending = Arc::new(PendingCommands::default());
    let queue = if crate::persist::persistence_access().is_read_only() {
        // Keep a live inert owner so shutdown remains coherent, but do not read, deliver, append,
        // or compact any durable playback-report state in a secondary process.
        None
    } else {
        QueueFile::default_path().map(QueueFile::at)
    };
    let actor_thread =
        match spawn_actor_thread(rx, shutdown_rx, Arc::clone(&pending), Arc::new(emit), queue) {
            Ok(actor_thread) => Some(actor_thread),
            Err(error) => {
                tracing::error!(error = %error, "failed to spawn isolated scrobble actor thread");
                None
            }
        };
    ScrobbleHandle::with_pending(tx, shutdown_tx, pending, actor_thread)
}

/// Keep durable append/fsync and queue compaction off the application's Tokio workers. A stuck
/// filesystem cannot prevent the main runtime's signal timers from running. The returned join
/// handle stays owned by [`ScrobbleHandle`], so a diagnostic shutdown deadline never turns this
/// isolated worker into a detached process-exit race.
fn spawn_actor_thread(
    rx: Receiver<ScrobbleCmd>,
    shutdown_rx: Receiver<ShutdownRequest>,
    pending: Arc<PendingCommands>,
    emit: EventSink,
    queue: Option<QueueFile>,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("ytt-scrobble-actor".to_owned())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    tracing::error!(error = %error, "failed to build scrobble actor runtime");
                    return;
                }
            };
            runtime.block_on(run_actor(rx, shutdown_rx, pending, emit, queue));
        })
}

struct Actor {
    emit: EventSink,
    monitor: ScrobbleMonitor,
    queue: Option<QueueFile>,
    next_flush: Option<Instant>,
    /// Threshold crossings whose durable append failed. The retention cap may briefly be
    /// exceeded while the redacted loss audit is unavailable; command ingress pauses until
    /// retry resolves that durable boundary.
    pending_appends: VecDeque<QueueEntry>,
    pending_open_subsonic_appends: usize,
    /// Queue ownership retained across an ambiguous append result. A retry uses `append_locked`
    /// with this exact guard, avoiding self-deadlock and excluding cross-process resubmission.
    pending_append_lock: Option<QueueFlushLock>,
    /// Latches append-health notifications so a full disk produces one failure and one recovery
    /// event instead of a toast on every observation/retry.
    append_failure_active: bool,
    /// A malformed/unreadable queue is fail-closed and surfaces one needs-attention event until a
    /// later strict load succeeds.
    queue_read_failure_active: bool,
    /// Actor-lifetime cumulative permanent loss. Events publish this total rather than a delta,
    /// which makes replacement/coalescing safe under event-channel pressure.
    dropped_total: usize,
    /// A cap replacement whose write acknowledgement was ambiguous. The next strict queue load
    /// decides whether the audited removal was installed before publishing its loss notification.
    pending_queue_drop_outcome: Option<QueueDropSummary>,
    /// Separate from the observation inbox so a bridge durability acknowledgement never waits
    /// behind heartbeat coalescing or participates in its shutdown admission barrier.
    open_subsonic_ack_tx: tokio::sync::mpsc::Sender<OpenSubsonicMarkerAckRequest>,
    /// Owner-confirmed markers waiting for one successful atomic queue rewrite.
    pending_open_subsonic_acks: HashMap<String, PendingOpenSubsonicMarkerAcks>,
    /// Durable submissions are announced once per actor lifetime unless the credential owner's
    /// bounded queue explicitly defers them. The shared flag permits a same-process retry while
    /// the map remains bounded by the exact durable queue cap.
    announced_open_subsonic: HashMap<String, Arc<AtomicBool>>,
}

async fn run_actor(
    mut rx: Receiver<ScrobbleCmd>,
    mut shutdown_rx: Receiver<ShutdownRequest>,
    pending: Arc<PendingCommands>,
    emit: EventSink,
    queue: Option<QueueFile>,
) {
    let (open_subsonic_ack_tx, mut open_subsonic_ack_rx) = bounded_channel(SCROBBLE_CONTROL_QUEUE);
    let mut actor = Actor {
        emit,
        monitor: ScrobbleMonitor::new(),
        queue,
        next_flush: None,
        pending_appends: VecDeque::new(),
        pending_open_subsonic_appends: 0,
        pending_append_lock: None,
        append_failure_active: false,
        queue_read_failure_active: false,
        dropped_total: 0,
        pending_queue_drop_outcome: None,
        open_subsonic_ack_tx,
        pending_open_subsonic_acks: HashMap::new(),
        announced_open_subsonic: HashMap::new(),
    };
    // Leftovers from the previous run include durable OpenSubsonic submissions, so every
    // writable queue gets an early replay pass.
    if actor.queue.is_some() {
        actor.schedule_flush(FLUSH_ON_START);
    }

    loop {
        let deadline = actor.next_flush;
        tokio::select! {
            biased;
            shutdown = shutdown_rx.recv() => match shutdown {
                Some(done) => {
                    finish_shutdown(&mut actor, &mut rx, &pending, Some(done)).await;
                    break;
                }
                None => {
                    finish_shutdown(&mut actor, &mut rx, &pending, None).await;
                    break;
                }
            },
            acknowledgement = open_subsonic_ack_rx.recv() => {
                if let Some(event_id) = acknowledgement {
                    actor.confirm_open_subsonic_submission(event_id);
                }
            },
            cmd = rx.recv(), if actor.accepts_command_ingress() => match cmd {
                None => break,
                Some(ScrobbleCmd::Observe(obs)) => actor.record_observation_batch(*obs),
            },
            _ = tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now).into()),
                if deadline.is_some() => {
                    let interrupted = tokio::select! {
                        biased;
                        shutdown = shutdown_rx.recv() => Some(shutdown),
                        result = actor.flush() => {
                            if let Err(error) = result {
                                tracing::debug!(
                                    delivery_outcome = error.reason(),
                                    "scrobble queue flush remains pending"
                                );
                            }
                            None
                        },
                    };
                    match interrupted {
                        Some(Some(done)) => {
                            finish_shutdown(&mut actor, &mut rx, &pending, Some(done)).await;
                            break;
                        }
                        Some(None) => {
                            finish_shutdown(&mut actor, &mut rx, &pending, None).await;
                            break;
                        }
                        None => {}
                    }
                },
        }
    }
}

async fn finish_shutdown(
    actor: &mut Actor,
    rx: &mut Receiver<ScrobbleCmd>,
    pending: &PendingCommands,
    request: Option<ShutdownRequest>,
) {
    // Refuse new work and drain everything that crossed the bounded inbox boundary before the
    // final network flush. Durable file appends are synchronous and deliberately non-cancellable:
    // a slow fsync may extend the nominal budget, but accepted threshold observations are never
    // abandoned merely to make the timer fire.
    let shutdown_started = Instant::now();
    let done = request.map(|request| request.done);
    loop {
        tokio::select! {
            biased;
            result = wait_until_pending_drained(pending) => {
                if let Err(error) = result {
                    tracing::warn!(%error, "scrobble shutdown admission barrier failed");
                }
                break;
            }
            command = rx.recv() => match command {
                Some(command) => record_shutdown_command(actor, command),
                None => break,
            },
        }
    }
    rx.close();
    while let Some(cmd) = rx.recv().await {
        record_shutdown_command(actor, cmd);
    }
    if let Some(observation) = take_terminal_retry(pending) {
        // This snapshot was explicitly rejected with `Busy`, so it must not overtake admitted
        // FIFO work. Shutdown is its sole actor-side owner after sealing admission above: apply
        // the latest terminal tail only after the inbox is closed and fully drained.
        record_shutdown_command(actor, ScrobbleCmd::Observe(observation));
    }

    // Spend only the remainder of the internal quit budget. `flush` distinguishes queue-lock
    // contention from an I/O durability failure, and neither is acknowledged as a clean exit.
    let remaining = SHUTDOWN_FLUSH_BUDGET.saturating_sub(shutdown_started.elapsed());
    let mut outcome = if remaining.is_zero() {
        Err(DeliveryError::Busy)
    } else {
        match tokio::time::timeout(remaining, actor.flush()).await {
            Ok(result) => result,
            Err(_) => Err(DeliveryError::Busy),
        }
    };
    if outcome.is_ok() && actor.has_pending_durability() {
        outcome = Err(DeliveryError::Saturated);
    }

    let elapsed = shutdown_started.elapsed();
    if let Err(error) = &outcome {
        tracing::warn!(
            elapsed_ms = elapsed.as_millis(),
            delivery_outcome = error.reason(),
            pending_appends = actor.pending_appends.len(),
            append_lock_held = actor.pending_append_lock.is_some(),
            "scrobble shutdown could not confirm all queue durability; in-memory appends may be lost on exit"
        );
    } else if elapsed > SHUTDOWN_FLUSH_BUDGET {
        tracing::warn!(
            elapsed_ms = elapsed.as_millis(),
            "scrobble shutdown confirmed durability after its internal budget"
        );
    }
    if let Some(done) = done {
        let _ = done.send(outcome);
    }
}

fn record_shutdown_command(actor: &mut Actor, command: ScrobbleCmd) {
    match command {
        ScrobbleCmd::Observe(obs) => actor.record_observation_batch(*obs),
    }
}

fn emit_queue_drop(dropped_total: &mut usize, emit: &EventSink, dropped: usize) {
    *dropped_total = dropped_total.saturating_add(dropped);
    emit(ScrobbleEvent::QueueDropped {
        dropped: *dropped_total,
    });
}

fn publish_queue_drop(dropped_total: &mut usize, emit: &EventSink, dropped: &QueueDropSummary) {
    tracing::warn!(
        open_subsonic_dropped = dropped.open_subsonic_dropped(),
        "scrobble queue exceeded a retention cap; dropped eligible markers"
    );
    emit_queue_drop(dropped_total, emit, dropped.affected_entries());
}

fn announce_open_subsonic_submission(
    emit: &EventSink,
    acknowledgement_tx: &tokio::sync::mpsc::Sender<OpenSubsonicMarkerAckRequest>,
    announced: &mut HashMap<String, Arc<AtomicBool>>,
    entry: &QueueEntry,
) {
    if !entry.open_subsonic_pending
        || !entry.open_subsonic_handoff_started
        || entry.open_subsonic_item.is_none()
    {
        return;
    }
    let (deferred_submission, should_emit) = match announced.entry(entry.id.clone()) {
        std::collections::hash_map::Entry::Vacant(slot) => {
            let signal = Arc::new(AtomicBool::new(false));
            slot.insert(Arc::clone(&signal));
            (signal, true)
        }
        std::collections::hash_map::Entry::Occupied(slot) => {
            let signal = Arc::clone(slot.get());
            let retry = signal.swap(false, Ordering::AcqRel);
            (signal, retry)
        }
    };
    if !should_emit {
        return;
    }
    (emit)(ScrobbleEvent::OpenSubsonic {
        event_id: entry.id.clone(),
        kind: crate::open_subsonic::OpenSubsonicScrobbleKind::Submission,
        track: entry.to_track(),
        confirmation: Some(OpenSubsonicSubmissionAck::with_bridge_marker_state(
            entry.id.clone(),
            acknowledgement_tx.clone(),
            entry.open_subsonic_bridge_durable,
            deferred_submission,
        )),
    });
}

fn prune_announced_open_subsonic(
    announced: &mut HashMap<String, Arc<AtomicBool>>,
    durable_entries: &[QueueEntry],
) {
    let pending = durable_entries
        .iter()
        .filter(|entry| entry.open_subsonic_pending)
        .map(|entry| entry.id.as_str())
        .collect::<HashSet<_>>();
    announced.retain(|event_id, _| pending.contains(event_id.as_str()));
    debug_assert!(announced.len() <= OPEN_SUBSONIC_QUEUE_CAP);
}

impl Actor {
    fn accepts_command_ingress(&self) -> bool {
        // Stop polling the bounded inbox after an accepted batch crosses either cap. Flush,
        // acknowledgement, and shutdown lanes remain live while its loss audit is retried.
        self.pending_open_subsonic_appends <= OPEN_SUBSONIC_QUEUE_CAP
    }

    fn record_observation_batch(&mut self, batch: ObservationBatch) {
        let (first, tail) = batch.into_parts();
        let mut actions = self.monitor.observe(&first);
        if let Some((latest, preserved_credit)) = tail {
            actions.extend(
                self.monitor
                    .observe_with_preserved_credit(&latest, preserved_credit),
            );
        }
        self.record_durable_actions(actions);
    }

    fn record_durable_actions(&mut self, actions: Vec<ScrobbleAction>) {
        for action in actions {
            match action {
                ScrobbleAction::NowPlaying(track) => self.emit_open_subsonic_now_playing(&track),
                ScrobbleAction::Scrobble(track) => self.enqueue_scrobble(track),
            }
        }
    }

    fn emit_open_subsonic_now_playing(&self, track: &ScrobbleTrack) {
        if track.open_subsonic_item.is_some() {
            (self.emit)(ScrobbleEvent::OpenSubsonic {
                event_id: super::queue::next_event_id(track.started_unix),
                kind: crate::open_subsonic::OpenSubsonicScrobbleKind::NowPlaying,
                track: track.clone(),
                confirmation: None,
            });
        }
    }

    fn confirm_open_subsonic_submission(&mut self, request: OpenSubsonicMarkerAckRequest) {
        let event_id = request.event_id.clone();
        if !self.pending_open_subsonic_acks.contains_key(&event_id)
            && self.pending_open_subsonic_acks.len() >= OPEN_SUBSONIC_QUEUE_CAP
        {
            // The durable JSONL marker remains untouched and will replay on restart. Never evict
            // an already accepted acknowledgement merely to make room for another one.
            tracing::warn!(
                capacity = OPEN_SUBSONIC_QUEUE_CAP,
                "music server acknowledgement hand-off is full; durable marker remains queued"
            );
            request.retry();
        } else {
            self.pending_open_subsonic_acks
                .entry(event_id)
                .or_default()
                .push(request);
        }
        self.schedule_flush(Duration::ZERO);
    }

    /// Durability first: the entry hits the JSONL queue before any network attempt. A failed
    /// append retains this exact entry (and therefore its dedupe id) for bounded retry.
    fn enqueue_scrobble(&mut self, mut track: ScrobbleTrack) {
        let Some(_queue) = &self.queue else { return };
        if track.open_subsonic_item.is_none() {
            return;
        }
        // Clock-skew guard: never record a listen in the future.
        let now_unix = crate::signals::unix_now();
        if track.started_unix > now_unix + 60 {
            track.started_unix = now_unix - 1;
        }
        self.retain_pending_append(QueueEntry::from_track(&track));
        let _ = self.retry_pending_appends();
    }

    fn retain_pending_append(&mut self, entry: QueueEntry) {
        if entry.has_pending_delivery() {
            self.pending_open_subsonic_appends += usize::from(entry.open_subsonic_pending);
            self.pending_appends.push_back(entry);
        }
    }

    /// Retry retained appends in listen order. An append error can be ambiguous (the line may
    /// have reached the file before a later sync failed), so the same `QueueEntry::id` is reused;
    /// `QueueFile::load` deduplicates that id and exposes the listen exactly once. Queue ownership
    /// stays held from the first uncertain result through its successful retry so another process
    /// cannot observe, submit, and remove that id between attempts.
    fn retry_pending_appends(&mut self) -> Result<(), DeliveryError> {
        let exact_excess = self
            .pending_open_subsonic_appends
            .saturating_sub(OPEN_SUBSONIC_QUEUE_CAP);
        if exact_excess > 0 {
            if self.pending_append_lock.is_none() {
                let lock = match self
                    .queue
                    .as_ref()
                    .expect("pending appends require a durable queue")
                    .try_lock_result()
                {
                    Ok(Some(lock)) => lock,
                    Ok(None) => {
                        self.note_append_failure(None);
                        return Err(DeliveryError::Busy);
                    }
                    Err(error) => {
                        self.note_append_failure(Some(&error));
                        return Err(DeliveryError::Saturated);
                    }
                };
                self.pending_append_lock = Some(lock);
            }
            let mut dropped = QueueDropSummary::default();
            let exact_ids = self
                .pending_appends
                .iter()
                .rev()
                .filter(|entry| entry.open_subsonic_pending && !entry.open_subsonic_handoff_started)
                .take(exact_excess)
                .map(|entry| entry.id.clone())
                .collect::<HashSet<_>>();
            for entry_id in &exact_ids {
                dropped.note_open_subsonic(entry_id);
            }
            if exact_ids.len() != exact_excess {
                tracing::error!(
                    excess = exact_excess,
                    eligible = exact_ids.len(),
                    "protected pending delivery marker cannot be evicted from append memory"
                );
                self.note_append_failure(None);
                return Err(DeliveryError::Saturated);
            }
            let audit = self
                .queue
                .as_ref()
                .expect("pending appends require a durable queue")
                .record_drop_audit_locked(
                    &dropped,
                    crate::signals::unix_now(),
                    self.pending_append_lock
                        .as_ref()
                        .expect("pending overflow audit owns the queue lock"),
                );
            if let Err(error) = audit {
                self.note_append_failure(Some(&error));
                return Err(DeliveryError::Saturated);
            }
            for entry in &mut self.pending_appends {
                if exact_ids.contains(&entry.id) {
                    entry.open_subsonic_pending = false;
                    entry.open_subsonic_handoff_started = false;
                    entry.open_subsonic_bridge_durable = false;
                }
            }
            self.pending_appends
                .retain(QueueEntry::has_pending_delivery);
            self.pending_open_subsonic_appends = self
                .pending_appends
                .iter()
                .filter(|entry| entry.open_subsonic_pending)
                .count();
            publish_queue_drop(&mut self.dropped_total, &self.emit, &dropped);
        }

        let mut appended = 0usize;
        while let Some(entry) = self.pending_appends.front().cloned() {
            if self.pending_append_lock.is_none() {
                let lock = match self
                    .queue
                    .as_ref()
                    .expect("pending appends require a durable queue")
                    .try_lock_result()
                {
                    Ok(Some(lock)) => lock,
                    Ok(None) => {
                        self.note_append_failure(None);
                        return Err(DeliveryError::Busy);
                    }
                    Err(error) => {
                        self.note_append_failure(Some(&error));
                        return Err(DeliveryError::Saturated);
                    }
                };
                self.pending_append_lock = Some(lock);
            }
            let result = self
                .queue
                .as_ref()
                .expect("pending appends require a durable queue")
                .append_locked(
                    &entry,
                    self.pending_append_lock
                        .as_ref()
                        .expect("append retry owns queue lock"),
                );
            match result {
                Ok(()) => {
                    let appended_entry = self
                        .pending_appends
                        .pop_front()
                        .expect("the appended entry remains at the queue front");
                    self.pending_open_subsonic_appends = self
                        .pending_open_subsonic_appends
                        .saturating_sub(usize::from(appended_entry.open_subsonic_pending));
                    // A confirmed append ends this ownership interval. A later pending entry
                    // obtains a fresh guard so other processes are not excluded unnecessarily.
                    self.pending_append_lock = None;
                    appended += 1;
                }
                Err(error) => {
                    self.note_append_failure(Some(&error));
                    return Err(DeliveryError::Saturated);
                }
            }
        }

        self.pending_append_lock = None;
        if appended > 0 {
            self.schedule_flush(FLUSH_DEBOUNCE);
        }
        if self.append_failure_active {
            self.append_failure_active = false;
            (self.emit)(ScrobbleEvent::QueueStalled { pending: 0 });
        }
        Ok(())
    }

    fn note_append_failure(&mut self, error: Option<&std::io::Error>) {
        if let Some(error) = error {
            tracing::warn!(
                error = %error,
                pending = self.pending_appends.len(),
                lock_held = self.pending_append_lock.is_some(),
                "failed to append scrobble queue entry; retained for retry"
            );
        } else {
            tracing::debug!(
                pending = self.pending_appends.len(),
                "scrobble append waits for queue ownership"
            );
        }
        if !self.append_failure_active {
            self.append_failure_active = true;
            (self.emit)(ScrobbleEvent::QueueStalled {
                pending: self.pending_appends.len(),
            });
        }
        self.schedule_flush(FLUSH_RETRY);
    }

    fn schedule_flush(&mut self, after: Duration) {
        let at = Instant::now() + after;
        self.next_flush = Some(self.next_flush.map_or(at, |cur| cur.min(at)));
    }

    fn has_pending_durability(&self) -> bool {
        !self.pending_appends.is_empty() || self.pending_append_lock.is_some()
    }

    /// Drain the queue: apply music-server acknowledgements, compact, announce surviving exact
    /// submissions, and reschedule while anything stays pending.
    async fn flush(&mut self) -> Result<(), DeliveryError> {
        self.next_flush = None;
        // Retained appends own the same kernel lock the flush needs. Recover and release it
        // first; otherwise a newly queued listen can make this actor contend with its own guard.
        self.retry_pending_appends()?;
        debug_assert!(self.pending_appends.is_empty());
        debug_assert!(self.pending_append_lock.is_none());
        let Some(queue) = &self.queue else {
            return if self.has_pending_durability() {
                Err(DeliveryError::Saturated)
            } else {
                Ok(())
            };
        };

        let lock = match queue.try_lock_result() {
            Ok(Some(lock)) => lock,
            Ok(None) => {
                self.schedule_flush(FLUSH_RETRY);
                return Err(DeliveryError::Busy);
            }
            Err(error) => {
                tracing::warn!(error = %error, "failed to acquire scrobble queue lock");
                self.schedule_flush(FLUSH_RETRY);
                return Err(DeliveryError::Saturated);
            }
        };
        let loaded = queue.load();
        if loaded.read_failed {
            // Present but unreadable: skip the whole round so we never compact-to-empty and
            // delete a queue we simply couldn't read. Retried on the next natural flush.
            if !self.queue_read_failure_active {
                self.queue_read_failure_active = true;
                (self.emit)(ScrobbleEvent::QueueStalled { pending: 1 });
            }
            self.schedule_flush(FLUSH_RETRY);
            return Err(DeliveryError::Saturated);
        }
        if self.queue_read_failure_active {
            self.queue_read_failure_active = false;
            (self.emit)(ScrobbleEvent::QueueStalled { pending: 0 });
        }
        if loaded.corrupt > 0 {
            tracing::warn!(corrupt = loaded.corrupt, "scrobble queue had corrupt lines");
        }
        let mut entries = loaded.entries;
        if let Some(pending) = self.pending_queue_drop_outcome.take()
            && pending.is_installed_in(&entries)
        {
            publish_queue_drop(&mut self.dropped_total, &self.emit, &pending);
        }
        let applying_open_subsonic_acks = !self.pending_open_subsonic_acks.is_empty();
        let mut scope_retirements = QueueDropSummary::default();
        for entry in &entries {
            if entry.open_subsonic_pending
                && self
                    .pending_open_subsonic_acks
                    .get(&entry.id)
                    .is_some_and(|acks| !acks.scope_retired.is_empty())
            {
                scope_retirements.note_scope_retired(&entry.id);
            }
        }
        if !scope_retirements.is_empty()
            && let Err(error) = queue.record_drop_audit_locked(
                &scope_retirements,
                crate::signals::unix_now(),
                &lock,
            )
        {
            tracing::warn!(
                error = %error,
                retired = scope_retirements.scope_retired(),
                "failed to persist retired music-server scope audit; source markers left intact"
            );
            self.schedule_flush(FLUSH_RETRY);
            return Err(DeliveryError::Saturated);
        }
        let invalid_source_ack = entries.iter().any(|entry| {
            entry.open_subsonic_pending
                && !entry.open_subsonic_bridge_durable
                && self
                    .pending_open_subsonic_acks
                    .get(&entry.id)
                    .is_some_and(|acks| {
                        acks.scope_retired.is_empty() && !acks.source_acknowledged.is_empty()
                    })
        });
        if invalid_source_ack {
            for (_, acknowledgements) in self.pending_open_subsonic_acks.drain() {
                acknowledgements.retry();
            }
            tracing::warn!(
                "music server source acknowledgement arrived before its intermediate marker"
            );
            self.schedule_flush(FLUSH_RETRY);
            return Err(DeliveryError::Saturated);
        }
        for entry in &mut entries {
            let Some(acknowledgements) = self.pending_open_subsonic_acks.get(&entry.id) else {
                continue;
            };
            if entry.open_subsonic_pending && !acknowledgements.scope_retired.is_empty() {
                entry.open_subsonic_pending = false;
                entry.open_subsonic_handoff_started = false;
                entry.open_subsonic_bridge_durable = false;
                continue;
            }
            if entry.open_subsonic_pending && !acknowledgements.bridge_queued.is_empty() {
                entry.open_subsonic_handoff_started = true;
                entry.open_subsonic_bridge_durable = true;
            }
            if entry.open_subsonic_pending && !acknowledgements.source_acknowledged.is_empty() {
                entry.open_subsonic_pending = false;
                entry.open_subsonic_handoff_started = false;
                entry.open_subsonic_bridge_durable = false;
            }
        }
        let now_unix = crate::signals::unix_now();
        let (mut entries, capped) = compact(entries);
        if !capped.is_empty()
            && let Err(error) = queue.record_drop_audit_locked(&capped, now_unix, &lock)
        {
            tracing::warn!(
                error = %error,
                "failed to persist scrobble retention loss audit; queue left intact"
            );
            self.schedule_flush(FLUSH_RETRY);
            return Err(DeliveryError::Saturated);
        }
        let mut started_handoffs = false;
        for entry in &mut entries {
            if entry.open_subsonic_pending && !entry.open_subsonic_handoff_started {
                entry.open_subsonic_handoff_started = true;
                started_handoffs = true;
            }
        }
        if applying_open_subsonic_acks || !capped.is_empty() || started_handoffs {
            // Commit every source-journal decision before exposing a surviving exact event to
            // the credential owner. After this boundary, compaction protects the marker even if
            // the bridge accepts it and the process crashes before its acknowledgement returns.
            if let Err(error) = queue.rewrite_locked(&entries, &lock) {
                if !capped.is_empty() {
                    self.pending_queue_drop_outcome = Some(capped.clone());
                }
                tracing::warn!(
                    error = %error,
                    "failed to persist music server playback handoff state"
                );
                self.schedule_flush(FLUSH_RETRY);
                return Err(DeliveryError::Saturated);
            }
            if !capped.is_empty() {
                publish_queue_drop(&mut self.dropped_total, &self.emit, &capped);
            }
            prune_announced_open_subsonic(&mut self.announced_open_subsonic, &entries);
            for (_, acknowledgements) in self.pending_open_subsonic_acks.drain() {
                acknowledgements.mark_durable();
            }
        }
        for entry in &entries {
            announce_open_subsonic_submission(
                &self.emit,
                &self.open_subsonic_ack_tx,
                &mut self.announced_open_subsonic,
                entry,
            );
        }

        if let Err(e) = queue.rewrite_locked(&entries, &lock) {
            tracing::warn!(error = %e, "failed to rewrite scrobble queue");
            self.schedule_flush(FLUSH_RETRY);
            return Err(DeliveryError::Saturated);
        }
        prune_announced_open_subsonic(&mut self.announced_open_subsonic, &entries);
        for (_, acknowledgements) in self.pending_open_subsonic_acks.drain() {
            acknowledgements.mark_durable();
        }
        if entries.iter().any(|entry| entry.open_subsonic_pending) {
            self.schedule_flush(FLUSH_RETRY);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
