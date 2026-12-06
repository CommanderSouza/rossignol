//! Runtime dispatch for download actor and filesystem commands.

use super::super::*;

impl RuntimeHandles {
    pub(super) fn dispatch_download(&mut self, app: &mut App, cmd: DownloadCmd) {
        match cmd {
            DownloadCmd::Scan(dir) => {
                // Directory scan does per-file IO — keep it off the loop task too.
                let emitter = self.background_tasks.emitter(self.worker_tx.clone());
                self.background_tasks
                    .spawn_blocking("scan_downloads", move || {
                        let scan = crate::library::scan_downloads(&dir);
                        emitter.emit_terminal_blocking(RuntimeEvent::App(Msg::Data(
                            crate::app::DataMsg::DownloadsScanned(scan),
                        )));
                    });
            }
            DownloadCmd::Delete { paths, root } => {
                let emitter = self.background_tasks.emitter(self.worker_tx.clone());
                self.background_tasks
                    .spawn_blocking("delete_downloads", move || {
                        let (deleted, failures) =
                            crate::download::delete_download_files(paths, &root);
                        for (path, error) in &failures {
                            tracing::warn!(
                                path = %crate::util::sanitize::sanitize_error_text(path.display().to_string()),
                                error = %crate::util::sanitize::sanitize_error_text(error.to_string()),
                                "refused or failed to delete downloaded file"
                            );
                        }
                        emitter.emit_terminal_blocking(RuntimeEvent::App(Msg::DownloadsDeleted {
                            root,
                            deleted,
                            failed: failures.len(),
                        }));
                    });
            }
            DownloadCmd::Start(song) => {
                if let Err(error) = self.download_handle.start(*song) {
                    tracing::warn!(video_id = %error.video_id, "download request rejected; surfacing retry status");
                    for follow_up in recover_download_admission(app, error) {
                        self.dispatch(app, follow_up);
                    }
                }
            }
            DownloadCmd::SetDir(dir) => {
                if let Err(error) = self.download_handle.set_dir(dir) {
                    tracing::warn!(dir = %error.dir().display(), %error, "could not update download directory");
                    let follow_ups = app.update(Msg::Download(crate::app::DownloadMsg::DirError {
                        error: error.to_string(),
                    }));
                    for follow_up in follow_ups {
                        self.dispatch(app, follow_up);
                    }
                }
            }
        }
    }
}
