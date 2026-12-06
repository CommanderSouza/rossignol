use std::collections::VecDeque;
use std::time::Duration;

use anyhow::Result;

use crate::app::App;
use crate::runtime::RuntimeEvent;
use crate::{media, persist, runtime};

use super::buffered_events::BufferedWorkerEvents;
use super::player_startup::PlayerStartup;
use super::{TerminalBackgroundTasks, flush_owner_persistence};

const SECONDARY_OWNER_IO_MARKER: &str = "; secondary owner I/O failure: ";

/// One ordered teardown protocol shared by clean exits and fatal owner-loop errors.
///
/// Keeping the ordering in a small driver makes it impossible for a newly added error branch to
/// return between actor shutdown steps, and lets tests exercise the contract without launching a
/// terminal, mpv, or any background actor.
pub(super) trait OwnerTeardown {
    fn retire_player(&mut self);
    fn deactivate_media(&mut self);
    fn close_ingress(&mut self);
    async fn drain_owner_ingress(&mut self);
    async fn reap_player_startup(&mut self);
    async fn shutdown_terminal_background(&mut self) -> Option<std::io::Error>;
    async fn shutdown_resolver(&mut self);
    async fn shutdown_runtime_background(&mut self) -> runtime::BackgroundShutdown;
    async fn shutdown_downloads(&mut self);
    async fn finalize_runtime_background(&mut self);
    async fn flush_persistence(&mut self) -> Result<()>;
}

pub(super) struct LiveOwnerTeardown<'a> {
    pub(super) app: &'a mut App,
    pub(super) handles: &'a mut runtime::RuntimeHandles,
    pub(super) player_startup: &'a mut PlayerStartup,
    pub(super) terminal_background: &'a mut TerminalBackgroundTasks,
    pub(super) media: &'a mut media::MediaSession,
    pub(super) persist: &'a persist::PersistHandle,
    pub(super) pending_worker_events: &'a mut BufferedWorkerEvents,
    pub(super) pending_shutdown_events: &'a mut VecDeque<RuntimeEvent>,
    pub(super) worker_rx: &'a mut tokio::sync::mpsc::Receiver<RuntimeEvent>,
}

impl LiveOwnerTeardown<'_> {
    fn reduce_runtime_shutdown_event(&mut self, event: RuntimeEvent) {
        match event {
            RuntimeEvent::TelemetryWake => {
                for coalesced in self.handles.drain_background_coalesced() {
                    self.reduce_runtime_shutdown_event(coalesced);
                }
            }
            event => self.handles.reduce_shutdown_event(self.app, event),
        }
    }
}

impl OwnerTeardown for LiveOwnerTeardown<'_> {
    fn retire_player(&mut self) {
        self.handles.begin_player_shutdown(self.app);
    }

    fn deactivate_media(&mut self) {
        let _ = self.media.set_enabled(false);
    }

    fn close_ingress(&mut self) {
        // Reject new producers without closing the receiver: callback retries are released, while
        // already accepted main/deferred/coalesced events remain available to the final drain.
        self.handles.close_event_ingress();
    }

    async fn drain_owner_ingress(&mut self) {
        while let Some(event) = self.pending_worker_events.pop_front() {
            self.reduce_runtime_shutdown_event(event);
        }
        while let Some(event) = self.pending_shutdown_events.pop_front() {
            self.reduce_runtime_shutdown_event(event);
        }
        loop {
            while let Ok(event) = self.worker_rx.try_recv() {
                self.reduce_runtime_shutdown_event(event);
            }
            if self.handles.background_ingress_is_idle() {
                match self.worker_rx.try_recv() {
                    Ok(event) => {
                        self.reduce_runtime_shutdown_event(event);
                        continue;
                    }
                    Err(
                        tokio::sync::mpsc::error::TryRecvError::Empty
                        | tokio::sync::mpsc::error::TryRecvError::Disconnected,
                    ) => break,
                }
            }
            // The drainer may publish after the empty try-receive or may have completed its final
            // send without retiring in-flight accounting yet. Yield and recheck both predicates;
            // never wait on a receiver whose sender handles deliberately remain alive.
            tokio::task::yield_now().await;
        }
        for coalesced in self.handles.drain_background_coalesced() {
            self.reduce_runtime_shutdown_event(coalesced);
        }
        self.worker_rx.close();
    }

    async fn reap_player_startup(&mut self) {
        self.player_startup.cancel_and_join().await;
    }

    async fn shutdown_terminal_background(&mut self) -> Option<std::io::Error> {
        self.terminal_background.shutdown().await
    }

    async fn shutdown_resolver(&mut self) {
        self.handles
            .resolver_shutdown(Duration::from_millis(3500))
            .await;
    }

    async fn shutdown_runtime_background(&mut self) -> runtime::BackgroundShutdown {
        // Runtime-local jobs close admission together with the player barrier. Cancellable work
        // is aborted; real blocking work gets a bounded join window and reports exact leftovers.
        // The teardown driver preserves a timeout and invokes this once more after the download
        // actor stops, before persistence flush.
        self.handles
            .background_shutdown(Duration::from_millis(3500))
            .await
    }

    async fn shutdown_downloads(&mut self) {
        // Stop yt-dlp/ffmpeg process groups before slower persistence work.
        self.handles
            .download_shutdown(Duration::from_millis(3500))
            .await;
    }

    async fn finalize_runtime_background(&mut self) {
        let fallback = self.handles.finalize_background().await;
        // Main/deferred/coalesced work was settled before the ingress drain. Only
        // exact terminal completions which crossed the closed-ingress boundary remain here.
        for event in fallback {
            self.handles.reduce_shutdown_event(self.app, event);
        }
    }

    async fn flush_persistence(&mut self) -> Result<()> {
        // Publish all authoritative quit snapshots, then drain the actor. A timeout retries every
        // still-owned journal frontier and reports any operation whose durability is unconfirmed.
        flush_owner_persistence(self.app, self.persist).await
    }
}

pub(super) async fn complete_owner_teardown<T: OwnerTeardown>(
    teardown: &mut T,
    owner_error: Option<anyhow::Error>,
) -> Result<()> {
    teardown.retire_player();
    // Remove the OS media surface before slower durability work so a fast successor can become the
    // active system media target.
    teardown.deactivate_media();
    // Close producer-facing ingress before other actor joins to break callback saturation cycles.
    teardown.close_ingress();
    // Settle every event accepted before the ingress boundary while the ordinary reducer
    // dependencies are still live. Post-boundary task completions are retained separately and
    // applied by the final background barrier below.
    teardown.drain_owner_ingress().await;
    teardown.reap_player_startup().await;
    let terminal_background_error = teardown.shutdown_terminal_background().await;
    teardown.shutdown_resolver().await;
    let first_background_shutdown = teardown.shutdown_runtime_background().await;
    teardown.shutdown_downloads().await;
    // A started `spawn_blocking` closure cannot be aborted. Reap it again only after the actor
    // shutdown windows have elapsed, but still before the final App snapshots are flushed. This
    // both gives real work a second bounded completion window and prevents a timed-out deletion
    // job from racing a clean-looking persistence barrier unnoticed.
    if !first_background_shutdown.is_drained() {
        let _retry_diagnostic = teardown.shutdown_runtime_background().await;
    }
    // Diagnostic deadlines may expire, but the persistence frontier may not cross a live direct
    // mutator. Recover every non-abortable join and synchronously apply all retained completions.
    teardown.finalize_runtime_background().await;
    let persistence_error = teardown.flush_persistence().await.err();

    let mut terminal_error = merge_terminal_shutdown_error(owner_error, terminal_background_error);
    if let Some(persistence_error) = persistence_error {
        terminal_error = Some(match terminal_error {
            Some(error) => error.context(format!(
                "persistence shutdown also failed: {persistence_error:#}"
            )),
            None => persistence_error,
        });
    }
    terminal_error.map_or(Ok(()), Err)
}

/// Preserve an already-observed owner failure while adding terminal-worker teardown diagnostics.
/// A later FailureStore snapshot can be the same liveness failure with join context appended; in
/// that case use the enriched snapshot instead of repeating the primary message twice.
pub(super) fn merge_terminal_shutdown_error(
    primary: Option<anyhow::Error>,
    terminal: Option<std::io::Error>,
) -> Option<anyhow::Error> {
    match (primary, terminal) {
        (None, None) => None,
        (Some(primary), None) => Some(primary),
        (None, Some(terminal)) => Some(terminal.into()),
        (Some(primary), Some(terminal)) => {
            let primary_message = primary.to_string();
            let terminal_message = terminal.to_string();
            if terminal_message == primary_message {
                Some(primary)
            } else if terminal_message.starts_with(&format!(
                "{primary_message}; secondary terminal shutdown failures:"
            )) {
                Some(terminal.into())
            } else if let Some((terminal_primary, owner_secondary)) =
                primary_message.split_once(SECONDARY_OWNER_IO_MARKER)
                && (terminal_message == terminal_primary
                    || terminal_message.starts_with(&format!(
                        "{terminal_primary}; secondary terminal shutdown failures:"
                    )))
            {
                Some(
                    std::io::Error::new(
                        terminal.kind(),
                        format!("{terminal_message}{SECONDARY_OWNER_IO_MARKER}{owner_secondary}"),
                    )
                    .into(),
                )
            } else {
                Some(primary.context(format!(
                    "terminal worker shutdown also failed: {terminal_message}"
                )))
            }
        }
    }
}

/// Prefer a terminal cause already published by FailureStore over the owner write error caused by
/// its output cancellation. Preserve the derived owner failure as bounded string context while
/// retaining the terminal I/O kind and terminal message as the top-level error.
pub(super) fn prefer_terminal_failure(
    derived_owner: Option<anyhow::Error>,
    terminal: Option<std::io::Error>,
) -> Option<anyhow::Error> {
    match (derived_owner, terminal) {
        (None, None) => None,
        (Some(owner), None) => Some(owner),
        (None, Some(terminal)) => Some(terminal.into()),
        (Some(owner), Some(terminal)) => {
            let owner_message = format!("{owner:#}");
            let terminal_message = terminal.to_string();
            if owner.to_string() == terminal_message {
                Some(terminal.into())
            } else {
                Some(
                    std::io::Error::new(
                        terminal.kind(),
                        format!("{terminal_message}{SECONDARY_OWNER_IO_MARKER}{owner_message}"),
                    )
                    .into(),
                )
            }
        }
    }
}
