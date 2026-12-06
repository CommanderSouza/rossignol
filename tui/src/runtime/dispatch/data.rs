//! Runtime dispatch for local-data commands.

use super::super::*;

impl RuntimeHandles {
    pub(super) fn dispatch_data(&mut self, cmd: DataCmd) {
        match cmd {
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
