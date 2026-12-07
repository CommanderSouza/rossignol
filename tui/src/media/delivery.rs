//! Bounded ordered media-event delivery for the MPRIS worker.
//!
//! Metadata, status, option, capability, feedback, and position-discontinuity
//! publications retain a complete snapshot in FIFO order. Pure playback progress
//! replaces one compact scalar clock. Both platforms bound total pending work
//! (ordered events plus the progress slot) at 256 items.
//!
//! If the ordered FIFO is full, a newer ordered publication replaces the tail
//! snapshot and ORs its changed facets into that tail. This bounded coalescing may
//! omit intermediate events, but it always retains a coherent newest external
//! state without waiting for a future progress publication. A receiver removes
//! one item per lock acquisition, so producer contention is independent of queue
//! length.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

use super::{MediaChanges, MediaPlaybackStatus, MediaSnapshot};

/// Total pending-work capacity for both platform workers.
pub(super) const MAX_PENDING_UPDATES: usize = 256;

#[derive(Debug, Clone, Copy)]
pub(super) struct PositionClock {
    pub(super) position_epoch: u64,
    position: f64,
    captured_at: Instant,
    rate: f64,
    volume: f64,
    status: MediaPlaybackStatus,
}

impl PositionClock {
    fn from_snapshot(snapshot: &MediaSnapshot) -> Self {
        Self {
            position_epoch: snapshot.position_epoch,
            position: snapshot.position,
            captured_at: snapshot.captured_at,
            rate: snapshot.rate,
            volume: snapshot.volume,
            status: snapshot.status,
        }
    }

    pub(super) fn apply_to(self, snapshot: &mut MediaSnapshot) {
        snapshot.position = self.position;
        snapshot.captured_at = self.captured_at;
        snapshot.rate = self.rate;
        snapshot.volume = self.volume;
        snapshot.status = self.status;
        snapshot.copy_delivery_clock_from_core(self.position_epoch);
    }
}

/// One logical non-progress publication. Snapshot and changes remain coupled so
/// metadata and position can never come from different core publications.
#[derive(Debug)]
pub(super) struct OrderedMediaEvent {
    pub(super) snapshot: MediaSnapshot,
    pub(super) changes: MediaChanges,
}

/// Exactly one item crosses the receiver lock per call. This enum deliberately
/// keeps the hot ordered event inline: boxing every event would add one allocation
/// merely to silence a size lint, while at most one item is in flight.
#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub(super) enum DeliveryItem {
    Ordered(OrderedMediaEvent),
    Progress(PositionClock),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SubmitOutcome {
    /// Pending work was previously empty and fully observed; wake the worker.
    Wake,
    /// The worker is already awake or has not yet observed the queue as empty.
    Coalesced,
    /// A pure-progress update could not claim a new slot at total capacity.
    Dropped,
    /// The receiver has gone away or this sender was closed.
    Closed,
}

pub(super) struct LatestMediaSender {
    inner: Arc<Inner>,
}

pub(super) struct LatestMediaReceiver {
    inner: Arc<Inner>,
}

struct Inner {
    pending: Mutex<Pending>,
    ready: Condvar,
    capacity: usize,
}

struct Pending {
    events: VecDeque<OrderedMediaEvent>,
    progress: Option<PositionClock>,
    /// One platform wake covers all work until the receiver observes the queue
    /// completely empty while holding this mutex.
    wake_pending: bool,
    sender_open: bool,
    receiver_open: bool,
}

/// Both platform workers use the same bounded total-work policy.
pub(super) fn latest_media_channel_bounded() -> (LatestMediaSender, LatestMediaReceiver) {
    latest_media_channel_with_capacity(MAX_PENDING_UPDATES)
}

fn latest_media_channel_with_capacity(capacity: usize) -> (LatestMediaSender, LatestMediaReceiver) {
    assert!(capacity > 0);
    let inner = Arc::new(Inner {
        pending: Mutex::new(Pending {
            // Do not reserve 256 large snapshot slots for the common one-item case.
            events: VecDeque::new(),
            progress: None,
            wake_pending: false,
            sender_open: true,
            receiver_open: true,
        }),
        ready: Condvar::new(),
        capacity,
    });
    (
        LatestMediaSender {
            inner: Arc::clone(&inner),
        },
        LatestMediaReceiver { inner },
    )
}

impl LatestMediaSender {
    /// Publish one logical media update without waiting for consumer capacity.
    pub(super) fn submit(&self, snapshot: &MediaSnapshot, changes: MediaChanges) -> SubmitOutcome {
        let mut pending = self.inner.lock();
        if !pending.sender_open || !pending.receiver_open {
            return SubmitOutcome::Closed;
        }

        let needs_wake = !pending.wake_pending;
        if changes == MediaChanges::default() {
            if pending.progress.is_none() && pending.len() >= self.inner.capacity {
                // The new progress value is dropped, but after a failed platform
                // wake this submit must still re-arm delivery of existing work.
                if needs_wake {
                    pending.wake_pending = true;
                    drop(pending);
                    self.inner.ready.notify_one();
                    return SubmitOutcome::Wake;
                }
                return SubmitOutcome::Dropped;
            }
            pending.progress = Some(PositionClock::from_snapshot(snapshot));
        } else {
            // The complete ordered snapshot is newer than any scalar progress and
            // can reuse that slot before checking the ordered capacity.
            pending.progress = None;
            if pending.events.len() >= self.inner.capacity {
                let tail = pending
                    .events
                    .back_mut()
                    .expect("positive capacity and a full queue imply a tail");
                tail.snapshot = snapshot.clone();
                merge_changes(&mut tail.changes, changes);
            } else {
                pending.events.push_back(OrderedMediaEvent {
                    snapshot: snapshot.clone(),
                    changes,
                });
            }
        }

        pending.wake_pending = true;
        drop(pending);
        if needs_wake {
            self.inner.ready.notify_one();
            SubmitOutcome::Wake
        } else {
            SubmitOutcome::Coalesced
        }
    }

    /// Re-arm wake delivery after a platform notification failed. Pending work
    /// remains intact; a later publication requests another platform wake.
    #[cfg(test)]
    pub(super) fn wake_failed(&self) {
        let mut pending = self.inner.lock();
        if pending.has_work() {
            pending.wake_pending = false;
        }
    }

    pub(super) fn close(&self) {
        let mut pending = self.inner.lock();
        if !pending.sender_open {
            return;
        }
        pending.sender_open = false;
        drop(pending);
        self.inner.ready.notify_all();
    }
}

impl Drop for LatestMediaSender {
    fn drop(&mut self) {
        self.close();
    }
}

impl LatestMediaReceiver {
    pub(super) fn try_take(&self) -> Option<DeliveryItem> {
        take_next(&mut self.inner.lock())
    }

    pub(super) fn is_closed(&self) -> bool {
        let pending = self.inner.lock();
        !pending.sender_open && !pending.has_work()
    }

    #[cfg(test)]
    fn recv_blocking(&self) -> Option<DeliveryItem> {
        let mut pending = self.inner.lock();
        loop {
            if let Some(item) = take_next(&mut pending) {
                return Some(item);
            }
            if !pending.sender_open {
                return None;
            }
            pending = self
                .inner
                .ready
                .wait(pending)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    #[cfg(test)]
    fn pending_shape(&self) -> PendingShape {
        let pending = self.inner.lock();
        PendingShape {
            events: pending.events.len(),
            progress: pending.progress.is_some(),
            wake_pending: pending.wake_pending,
        }
    }
}

impl Drop for LatestMediaReceiver {
    fn drop(&mut self) {
        self.inner.lock().receiver_open = false;
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Pending {
    fn has_work(&self) -> bool {
        !self.events.is_empty() || self.progress.is_some()
    }

    fn len(&self) -> usize {
        self.events.len() + usize::from(self.progress.is_some())
    }
}

/// Pop exactly one item while holding the mutex. `wake_pending` deliberately
/// remains set after the last item is removed: a submit racing before the next
/// empty observation coalesces into the worker that is already draining.
fn take_next(pending: &mut Pending) -> Option<DeliveryItem> {
    if let Some(event) = pending.events.pop_front() {
        return Some(DeliveryItem::Ordered(event));
    }
    if let Some(progress) = pending.progress.take() {
        return Some(DeliveryItem::Progress(progress));
    }
    pending.wake_pending = false;
    None
}

fn merge_changes(into: &mut MediaChanges, update: MediaChanges) {
    into.track |= update.track;
    into.artwork |= update.artwork;
    into.status |= update.status;
    into.position |= update.position;
    into.options |= update.options;
    into.caps |= update.caps;
    into.feedback |= update.feedback;
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PendingShape {
    events: usize,
    progress: bool,
    wake_pending: bool,
}

#[cfg(test)]
mod tests;
