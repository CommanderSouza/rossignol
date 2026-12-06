use serde::{Deserialize, Serialize};

/// Search/playback source selected from the Search screen and persisted in config.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SearchSource {
    #[default]
    Youtube,
    OpenSubsonic,
    RadioBrowser,
    All,
}

impl SearchSource {
    pub const CONCRETE: [SearchSource; 3] = [
        SearchSource::Youtube,
        SearchSource::RadioBrowser,
        SearchSource::OpenSubsonic,
    ];

    pub fn code(self) -> &'static str {
        match self {
            SearchSource::Youtube => "YT",
            SearchSource::OpenSubsonic => "SUB",
            SearchSource::RadioBrowser => "RAD",
            SearchSource::All => "ALL",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SearchSource::Youtube => "YouTube Music",
            SearchSource::OpenSubsonic => "Music server",
            SearchSource::RadioBrowser => "Radio",
            SearchSource::All => "All enabled",
        }
    }

    pub fn id_prefix(self) -> &'static str {
        match self {
            SearchSource::Youtube => "yt",
            SearchSource::OpenSubsonic => "sub",
            SearchSource::RadioBrowser => "rad",
            SearchSource::All => "all",
        }
    }

    pub fn is_youtube(source: &Self) -> bool {
        *source == SearchSource::Youtube
    }
}

/// Persisted search-source preferences and provider identifiers.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SearchConfig {
    /// The source selected by default in the search box.
    pub source: SearchSource,
    /// The source used to fetch autoplay/DJAI streaming candidates.
    ///
    /// Radio Browser entries are live streams rather than tracks, so normalization keeps
    /// `RadioBrowser` out of this setting even if it is enabled for the Search screen.
    pub streaming_source: SearchSource,
    pub youtube: bool,
    /// Enabled only while a complete OpenSubsonic profile is active.
    pub open_subsonic: bool,
    pub radio_browser: bool,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            source: SearchSource::Youtube,
            streaming_source: SearchSource::Youtube,
            youtube: true,
            open_subsonic: false,
            radio_browser: true,
        }
    }
}

impl SearchConfig {
    pub fn is_enabled(&self, source: SearchSource) -> bool {
        match source {
            SearchSource::Youtube => self.youtube,
            SearchSource::OpenSubsonic => self.open_subsonic,
            SearchSource::RadioBrowser => self.radio_browser,
            SearchSource::All => true,
        }
    }

    pub fn set_enabled(&mut self, source: SearchSource, enabled: bool) {
        match source {
            SearchSource::Youtube => self.youtube = enabled,
            SearchSource::OpenSubsonic => self.open_subsonic = enabled,
            SearchSource::RadioBrowser => self.radio_browser = enabled,
            SearchSource::All => {}
        }
        self.source = self.normalized_source(self.source);
        self.streaming_source = self.normalized_streaming_source(self.streaming_source);
    }

    pub fn enabled_sources(&self) -> Vec<SearchSource> {
        SearchSource::CONCRETE
            .into_iter()
            .filter(|&source| self.is_enabled(source))
            .collect()
    }

    /// Sources handled by the existing public-provider search client.
    ///
    /// OpenSubsonic owns credentials and origin policy in a separate actor, so it must never
    /// reach the public-provider fan-out even when it participates in the app-level `All` view.
    pub fn enabled_public_sources(&self) -> Vec<SearchSource> {
        self.enabled_sources()
            .into_iter()
            .filter(|source| *source != SearchSource::OpenSubsonic)
            .collect()
    }

    pub fn selectable_sources(&self) -> Vec<SearchSource> {
        let mut sources = self.enabled_sources();
        if sources.is_empty() {
            sources.push(SearchSource::Youtube);
        }
        sources
    }

    pub fn streaming_enabled_sources(&self) -> Vec<SearchSource> {
        self.enabled_sources()
            .into_iter()
            .filter(|source| {
                !matches!(
                    *source,
                    SearchSource::OpenSubsonic | SearchSource::RadioBrowser
                )
            })
            .collect()
    }

    pub fn selectable_streaming_sources(&self) -> Vec<SearchSource> {
        let mut sources = self.streaming_enabled_sources();
        if sources.len() > 1 {
            sources.push(SearchSource::All);
        }
        if sources.is_empty() {
            sources.push(SearchSource::Youtube);
        }
        sources
    }

    pub fn normalized_source(&self, source: SearchSource) -> SearchSource {
        if source != SearchSource::All && self.is_enabled(source) {
            source
        } else {
            self.enabled_sources()
                .into_iter()
                .next()
                .unwrap_or(SearchSource::Youtube)
        }
    }

    pub fn normalized_streaming_source(&self, source: SearchSource) -> SearchSource {
        if source == SearchSource::All {
            return if self.streaming_enabled_sources().len() > 1 {
                SearchSource::All
            } else {
                self.streaming_enabled_sources()
                    .into_iter()
                    .next()
                    .unwrap_or(SearchSource::Youtube)
            };
        }
        if !matches!(
            source,
            SearchSource::OpenSubsonic | SearchSource::RadioBrowser
        ) && self.is_enabled(source)
        {
            source
        } else {
            self.streaming_enabled_sources()
                .into_iter()
                .next()
                .unwrap_or(SearchSource::Youtube)
        }
    }

    pub fn cycled_source(&self, current: SearchSource, forward: bool) -> SearchSource {
        let sources = self.selectable_sources();
        let i = sources.iter().position(|&s| s == current).unwrap_or(0);
        let n = sources.len();
        if n == 0 {
            return SearchSource::Youtube;
        }
        let j = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        sources[j]
    }

    pub fn cycled_streaming_source(&self, current: SearchSource, forward: bool) -> SearchSource {
        let sources = self.selectable_streaming_sources();
        let i = sources.iter().position(|&s| s == current).unwrap_or(0);
        let n = sources.len();
        if n == 0 {
            return SearchSource::Youtube;
        }
        let j = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        sources[j]
    }

    pub fn normalized(mut self) -> Self {
        self.source = self.normalized_source(self.source);
        self.streaming_source = self.normalized_streaming_source(self.streaming_source);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_sources_exclude_live_radio_and_open_subsonic() {
        let cfg = SearchConfig {
            open_subsonic: true,
            ..SearchConfig::default()
        };

        assert!(cfg.enabled_sources().contains(&SearchSource::RadioBrowser));
        assert!(cfg.enabled_sources().contains(&SearchSource::OpenSubsonic));
        assert!(
            !cfg.enabled_public_sources()
                .contains(&SearchSource::OpenSubsonic)
        );
        assert!(
            !cfg.streaming_enabled_sources()
                .contains(&SearchSource::RadioBrowser)
        );
        assert!(
            !cfg.selectable_streaming_sources()
                .contains(&SearchSource::RadioBrowser)
        );
        assert!(
            !cfg.streaming_enabled_sources()
                .contains(&SearchSource::OpenSubsonic)
        );
        assert!(
            !cfg.selectable_streaming_sources()
                .contains(&SearchSource::OpenSubsonic)
        );
    }

    #[test]
    fn radio_browser_streaming_source_normalizes_to_track_source() {
        let cfg = SearchConfig {
            streaming_source: SearchSource::RadioBrowser,
            radio_browser: true,
            ..SearchConfig::default()
        }
        .normalized();

        assert_eq!(cfg.streaming_source, SearchSource::Youtube);
    }

    #[test]
    fn open_subsonic_is_disabled_by_default_and_selectable_only_when_enabled() {
        let mut cfg = SearchConfig::default();
        assert!(!cfg.open_subsonic);
        assert!(
            !cfg.selectable_sources()
                .contains(&SearchSource::OpenSubsonic)
        );

        cfg.set_enabled(SearchSource::OpenSubsonic, true);
        assert!(
            cfg.selectable_sources()
                .contains(&SearchSource::OpenSubsonic)
        );

        let before = SearchSource::RadioBrowser;
        assert_eq!(cfg.cycled_source(before, true), SearchSource::OpenSubsonic);
        assert_eq!(cfg.cycled_source(SearchSource::OpenSubsonic, false), before);

        cfg.source = SearchSource::OpenSubsonic;
        cfg.set_enabled(SearchSource::OpenSubsonic, false);
        assert_eq!(cfg.source, SearchSource::Youtube);
    }

    #[test]
    fn old_search_config_defaults_open_subsonic_to_off() {
        let cfg: SearchConfig = serde_json::from_str("{}").unwrap();

        assert!(!cfg.open_subsonic);
        assert_eq!(cfg.source, SearchSource::Youtube);
    }

    #[test]
    fn saved_config_naming_a_removed_source_falls_back_to_youtube() {
        let saved = serde_json::json!({
            "source": "sound_cloud",
            "streaming_source": "jamendo",
            "soundcloud": true,
            "radio_browser": false,
        });
        let cfg = crate::util::safe_fs::recover_lenient::<SearchConfig>(saved);

        assert_eq!(cfg.source, SearchSource::Youtube);
        assert_eq!(cfg.streaming_source, SearchSource::Youtube);
        assert!(!cfg.radio_browser);
    }

    #[test]
    fn open_subsonic_never_normalizes_as_a_streaming_source() {
        let cfg = SearchConfig {
            streaming_source: SearchSource::OpenSubsonic,
            open_subsonic: true,
            radio_browser: false,
            ..SearchConfig::default()
        }
        .normalized();

        assert_eq!(cfg.streaming_source, SearchSource::Youtube);
        assert!(
            !cfg.streaming_enabled_sources()
                .contains(&SearchSource::OpenSubsonic)
        );
    }
}
