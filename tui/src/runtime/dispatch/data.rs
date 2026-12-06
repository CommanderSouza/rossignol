//! Runtime dispatch for data and export commands.

use super::super::*;

impl RuntimeHandles {
    pub(super) fn dispatch_data(&mut self, cmd: DataCmd) {
        match cmd {
            DataCmd::PersonalDataExport(PersonalDataExportCmd::Export {
                directory,
                schema,
                sources,
                reply,
            }) => {
                let emitter = self.background_tasks.emitter(self.worker_tx.clone());
                self.background_tasks
                    .spawn_blocking("personal_data_export", move || {
                        let result = if schema == 1 {
                            let snapshot = crate::data_export::ExportSnapshot::new(
                                &sources.config,
                                &sources.library,
                                &sources.playlists,
                                &sources.signals,
                                &sources.station,
                            );
                            drop(sources);
                            crate::data_export::export_snapshot(&directory, &snapshot)
                        } else {
                            let schema = match schema {
                                0 => crate::data_export::ExportSchema::Current,
                                2 => crate::data_export::ExportSchema::V2,
                                3 => crate::data_export::ExportSchema::V3,
                                _ => unreachable!("remote export schema was validated"),
                            };
                            crate::data_export::export_personal_state_from_sources(
                                &directory,
                                schema,
                                &sources.personal_state,
                                sources.personal_state_device_id.as_ref(),
                                &sources.library,
                                &sources.playlists,
                                &sources.signals,
                                &sources.station,
                            )
                        }
                        .map_err(|error| {
                            crate::util::sanitize::sanitize_error_text(error.to_string())
                        });
                        emitter.emit_terminal_blocking(RuntimeEvent::App(Msg::Data(
                            crate::app::DataMsg::PersonalDataExport(
                                crate::app::PersonalDataExportMsg::Finished { result, reply },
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
