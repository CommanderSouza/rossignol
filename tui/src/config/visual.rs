use serde::{Deserialize, Serialize};

/// Source/detail level for remote album art shown inside the terminal. `High` preserves the
/// historical max-resolution preference and 768px cap; `Original` keeps the fetched source
/// dimensions intact. Persisted in `config.json`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AlbumArtQuality {
    Standard,
    #[default]
    High,
    Original,
}

impl AlbumArtQuality {
    /// Step through `Standard → High → Original`, wrapping in either direction.
    pub fn cycled(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Standard, true) => Self::High,
            (Self::High, true) => Self::Original,
            (Self::Original, true) => Self::Standard,
            (Self::Standard, false) => Self::Original,
            (Self::High, false) => Self::Standard,
            (Self::Original, false) => Self::High,
        }
    }

    /// Short human label for the Playback settings row.
    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard · up to 640 px",
            Self::High => "High · up to 768 px",
            Self::Original => "Original source",
        }
    }
}
