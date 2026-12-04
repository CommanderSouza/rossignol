//! Local-library navigation types.

/// The lists in the library view.
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub enum LibraryTab {
    #[default]
    All,
    Favorites,
    History,
    RadioFavorites,
    Radio,
    Downloads,
    Playlists,
}

impl LibraryTab {
    pub const NORMAL: [Self; 7] = [
        Self::All,
        Self::Favorites,
        Self::History,
        Self::Downloads,
        Self::Playlists,
        Self::RadioFavorites,
        Self::Radio,
    ];

    pub const RADIO_MODE: [Self; 2] = [Self::RadioFavorites, Self::Radio];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Favorites => "Favorites",
            Self::History => "History",
            Self::RadioFavorites => "Radio Likes",
            Self::Radio => "Radio History",
            Self::Downloads => "Downloads",
            Self::Playlists => "Playlists",
        }
    }

    pub fn compact_label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Favorites => "Fav",
            Self::History => "Hist",
            Self::RadioFavorites => "R-Like",
            Self::Radio => "R-Hist",
            Self::Downloads => "Down",
            Self::Playlists => "Lists",
        }
    }
}
