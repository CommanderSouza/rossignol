//! Minimal TUI controls for the experimental detailed-history credential.

use super::{App, Cmd, MusicServerBusy, MusicServerCommand, MusicServerHistoryHealth, StatusKind};

impl App {
    pub(in crate::app) fn activate_music_server_history(&mut self) -> Vec<Cmd> {
        match self.server.settings.summary.history {
            MusicServerHistoryHealth::Off => {
                self.status.kind = StatusKind::Info;
                self.status.text =
                    "Enable detailed history with: rossignol server history enable --experimental"
                        .to_owned();
                self.dirty = true;
                Vec::new()
            }
            MusicServerHistoryHealth::Probing
            | MusicServerHistoryHealth::Detailed
            | MusicServerHistoryHealth::PlayCountsOnly
            | MusicServerHistoryHealth::UpdatePassword => {
                let generation = self.server.settings.next_generation();
                self.server.settings.busy = Some(MusicServerBusy::History);
                self.server.settings.failure = None;
                self.dirty = true;
                vec![Cmd::MusicServer(MusicServerCommand::DisableHistory {
                    generation,
                })]
            }
        }
    }
}
