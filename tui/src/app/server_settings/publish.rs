//! Publishing one downloaded track into the music server's folder, from the Library.
//!
//! Deliberately without a confirmation step. Publication never overwrites and never deletes — an
//! occupied name is reported, not replaced — so there is nothing here for a user to undo, and
//! `rossignol server publish` omits the prompt for the same reason. Adding one on this surface only
//! would make the two disagree about how dangerous the same operation is.

use super::*;
use crate::api::Song;

impl App {
    pub(in crate::app) fn start_publish_track_to_server(&mut self, song: &Song) -> Vec<Cmd> {
        if self.server.settings.busy.is_some() {
            return Vec::new();
        }
        if song.local_path.is_none() {
            self.status.kind = StatusKind::Error;
            self.status.text = "Download this track before copying it to the server".to_owned();
            self.dirty = true;
            return Vec::new();
        }
        let generation = self.server.settings.next_generation();
        self.server.settings.busy = Some(MusicServerBusy::PlaylistRecovery);
        self.status.kind = StatusKind::Info;
        self.status.text = "Copying into the music server's folder…".to_owned();
        self.dirty = true;
        vec![Cmd::MusicServer(MusicServerCommand::PublishTrack {
            generation,
            video_id: song.video_id.clone(),
        })]
    }

    pub(super) fn finish_track_published(
        &mut self,
        result: Result<TrackPublishOutcome, MusicServerFailure>,
    ) -> Vec<Cmd> {
        self.server.settings.busy = None;
        match result {
            Ok(outcome) => {
                self.status.kind = match outcome.report {
                    TrackPublishReport::Conflict => StatusKind::Error,
                    _ => StatusKind::Info,
                };
                self.status.text = publish_status_text(&outcome);
            }
            Err(failure) => {
                self.status.kind = StatusKind::Error;
                self.status.text = failure.label().to_owned();
            }
        }
        self.dirty = true;
        Vec::new()
    }
}

/// Say what was established and nothing more.
///
/// A copy proves only that bytes reached the folder the user named. Whether the server can see
/// them is a separate claim, and the configured path cannot be checked against the server at all —
/// `getMusicFolders` returns ids and names, never paths.
fn publish_status_text(outcome: &TrackPublishOutcome) -> String {
    use crate::open_subsonic::LibraryScanRequest as Scan;

    let copied = match outcome.report {
        TrackPublishReport::Published => "Copied to the music server",
        TrackPublishReport::AlreadyPublished => "Already on the music server, unchanged",
        TrackPublishReport::Conflict => {
            return "A different file already has that name on the server; nothing was replaced"
                .to_owned();
        }
    };

    let scan = match outcome.scan {
        Scan::Started => "your server is rescanning",
        Scan::NoServer => "no server is connected to rescan",
        Scan::Unsupported => "it appears at your server's next scan",
        Scan::NotPermitted => {
            "this account cannot start a scan, so it appears at the next scheduled one"
        }
        Scan::Unavailable => "the server could not be reached to rescan",
    };
    format!("{copied} — {scan}")
}

#[cfg(test)]
mod tests;
