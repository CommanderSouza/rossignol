//! Commands accepted by the DJAI actor and events returned to an active owner.

use std::sync::Arc;

use crate::api::Song;

use super::dto::{AiContext, AiPick};
use super::model::AiProvider;

/// Commands sent to the DJAI actor.
pub enum AiCmd {
    Ask {
        prompt: String,
        context: Box<AiContext>,
    },
    /// One-shot streaming rerank over a local candidate pack (the autoplay path); the model picks
    /// opaque cids the reducer resolves back to tracks.
    Rerank {
        request_id: u64,
        seed_video_id: String,
        prompt: String,
    },
    /// Off-path: distill a recent-feedback digest into station avoid/boost artists.
    SummarizeFeedback { digest: String },
    /// Switch the model used for subsequent requests (settings save).
    SetModel(AiProvider),
}

/// Events emitted by the DJAI actor.
pub enum AiEvent {
    Thinking(bool),
    Chat(String),
    Error(String),
    PlayTracks(Vec<Song>),
    Enqueue(Vec<Song>),
    Suggestions(Vec<Song>),
    SetAutoplay(bool),
    SetStationProfile {
        query: String,
        explore: Option<String>,
        avoid_artists: Vec<String>,
    },
    CreatePlaylist(String),
    AddToPlaylist {
        playlist: String,
        songs: Vec<Song>,
    },
    PlayPlaylist(String),
    StreamingPicks {
        request_id: u64,
        seed_video_id: String,
        picks: Vec<AiPick>,
        conf: Option<f32>,
    },
    StationPatch {
        down_artists: Vec<String>,
        boost_artists: Vec<String>,
    },
}

pub(crate) type EventSink = Arc<dyn Fn(AiEvent) + Send + Sync>;
