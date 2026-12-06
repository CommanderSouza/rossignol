//! Playback-report actor event handling.

use super::*;

impl App {
    /// Queue-health notices from the playback-report actor.
    pub(in crate::app) fn on_scrobble_event(
        &mut self,
        event: crate::scrobble::ScrobbleEvent,
    ) -> Vec<Cmd> {
        use crate::scrobble::ScrobbleEvent;
        self.dirty = true;
        match event {
            ScrobbleEvent::OpenSubsonic { .. } => {
                // The runtime owner intercepts this durable work item before App reduction.
                Vec::new()
            }
            ScrobbleEvent::QueueStalled { pending } => {
                self.status.text = if pending == 0 {
                    "Play report storage recovered; retained listens were saved".to_owned()
                } else {
                    format!("{pending} music server plays waiting to be delivered")
                };
                self.status.kind = StatusKind::Info;
                Vec::new()
            }
            ScrobbleEvent::QueueDropped { dropped } => {
                self.status.text = {
                    format!("Offline play report queue was full; dropped {dropped} oldest plays")
                };
                self.status.kind = StatusKind::Error;
                Vec::new()
            }
        }
    }
}
