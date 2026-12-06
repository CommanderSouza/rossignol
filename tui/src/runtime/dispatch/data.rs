//! Runtime dispatch for data and export commands.

use super::super::*;

impl RuntimeHandles {
    pub(super) fn dispatch_data(&mut self, cmd: DataCmd) {
        match cmd {
            DataCmd::PersonalDataExport(PersonalDataExportCmd::Export { directory, sources }) => {
                let emitter = self.background_tasks.emitter(self.worker_tx.clone());
                self.background_tasks
                    .spawn_blocking("personal_data_export", move || {
                        let result = crate::data_export::export_personal_state_from_sources(
                            &directory,
                            crate::data_export::ExportSchema::Current,
                            &sources.personal_state,
                            sources.personal_state_device_id.as_ref(),
                            &sources.library,
                            &sources.playlists,
                            &sources.signals,
                            &sources.station,
                        )
                        .map_err(|error| {
                            crate::util::sanitize::sanitize_error_text(error.to_string())
                        });
                        emitter.emit_terminal_blocking(RuntimeEvent::App(Msg::Data(
                            crate::app::DataMsg::PersonalDataExport(
                                crate::app::PersonalDataExportMsg::Finished { result },
                            ),
                        )));
                    });
            }
            DataCmd::ScanDownloads(dir) => {
                let emitter = self.background_tasks.emitter(self.worker_tx.clone());
                self.background_tasks
                    .spawn_blocking("scan_downloads_data", move || {
                        let scan = crate::library::scan_downloads(&dir);
                        emitter.emit_terminal_blocking(RuntimeEvent::App(Msg::Data(
                            crate::app::DataMsg::DownloadsScanned(scan),
                        )));
                    });
            }
        }
    }
}
