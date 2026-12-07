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
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Favorites,
        Self::History,
        Self::Downloads,
        Self::Playlists,
        Self::RadioFavorites,
        Self::Radio,
    ];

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

    pub fn from_digit(ch: char) -> Option<Self> {
        let digit = ch.to_digit(10)?;
        let index = digit.checked_sub(1)? as usize;
        Self::ALL.get(index).copied()
    }
}
