use serde::{Deserialize, Serialize};

/// Search/playback source selected from the Search screen and persisted in config.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SearchSource {
    #[default]
    Youtube,
    YoutubeMusic,
    RadioBrowser,
    All,
}

impl SearchSource {
    pub const CONCRETE: [SearchSource; 2] = [SearchSource::Youtube, SearchSource::RadioBrowser];

    pub fn code(self) -> &'static str {
        match self {
            SearchSource::Youtube => "YT",
            SearchSource::YoutubeMusic => "YTM",
            SearchSource::RadioBrowser => "RAD",
            SearchSource::All => "ALL",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SearchSource::Youtube => "YouTube",
            SearchSource::YoutubeMusic => "YouTube Music",
            SearchSource::RadioBrowser => "Radio",
            SearchSource::All => "All enabled",
        }
    }

    pub fn id_prefix(self) -> &'static str {
        match self {
            SearchSource::Youtube | SearchSource::YoutubeMusic => "yt",
            SearchSource::RadioBrowser => "rad",
            SearchSource::All => "all",
        }
    }

    pub fn is_youtube(source: &Self) -> bool {
        *source == SearchSource::Youtube
    }
}

/// Result category within the YouTube Music catalog.
#[derive(Debug, PartialEq, Eq, Clone, Copy, Default)]
pub enum SearchKind {
    #[default]
    Songs,
    Artists,
    Albums,
    Playlists,
}

impl SearchKind {
    pub fn next(self) -> Self {
        match self {
            Self::Songs => Self::Artists,
            Self::Artists => Self::Albums,
            Self::Albums => Self::Playlists,
            Self::Playlists => Self::Songs,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Songs => "Songs",
            Self::Artists => "Artists",
            Self::Albums => "Albums",
            Self::Playlists => "Playlists",
        }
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
    pub radio_browser: bool,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            source: SearchSource::Youtube,
            streaming_source: SearchSource::Youtube,
            youtube: true,
            radio_browser: true,
        }
    }
}

impl SearchConfig {
    pub fn is_enabled(&self, source: SearchSource) -> bool {
        match source {
            SearchSource::Youtube | SearchSource::YoutubeMusic => self.youtube,
            SearchSource::RadioBrowser => self.radio_browser,
            SearchSource::All => true,
        }
    }

    pub fn set_enabled(&mut self, source: SearchSource, enabled: bool) {
        match source {
            SearchSource::Youtube | SearchSource::YoutubeMusic => self.youtube = enabled,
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

    pub fn selectable_sources(&self) -> Vec<SearchSource> {
        let mut sources = self.enabled_sources();
        if self.youtube {
            sources.insert(1, SearchSource::YoutubeMusic);
        }
        if sources.is_empty() {
            sources.push(SearchSource::Youtube);
        }
        sources
    }

    pub fn streaming_enabled_sources(&self) -> Vec<SearchSource> {
        self.enabled_sources()
            .into_iter()
            .filter(|source| *source != SearchSource::RadioBrowser)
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
        if source == SearchSource::Youtube && self.is_enabled(source) {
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
mod tests;
