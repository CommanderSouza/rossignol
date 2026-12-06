//! Library tab cycling and playback-mode persistence helpers.

use super::*;

impl App {
    pub(in crate::app) fn next_library_tab(
        &self,
        current: LibraryTab,
        forward: bool,
    ) -> LibraryTab {
        let tabs = &LibraryTab::NORMAL;
        let i = tabs.iter().position(|&tab| tab == current).unwrap_or(0);
        let n = tabs.len();
        let j = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        tabs[j]
    }

    pub(in crate::app) fn ensure_search_source_allowed(&mut self) {
        let search = self.search_config_for_mode();
        self.search.source = search.normalized_source(self.search.source);
    }

    pub(in crate::app) fn sync_playback_modes_to_config(&mut self) {
        self.config.shuffle = Some(self.queue.shuffle);
        self.config.repeat = self.queue.repeat;
        self.config.autoplay_streaming = Some(self.autoplay_streaming);
    }

    pub(in crate::app) fn save_playback_modes_cmd(&mut self) -> Cmd {
        self.sync_playback_modes_to_config();
        Cmd::Persist(PersistCmd::Config(Box::new(self.config.clone())))
    }
}
