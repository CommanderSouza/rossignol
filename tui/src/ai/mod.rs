//! DJAI subscription-based playback assistant.

mod actor;
pub mod client;
mod context;
mod dto;
mod login;
pub mod model;
mod model_control;
mod protocol;
pub mod tools;

pub use actor::{AiHandle, spawn};
pub use dto::{AiContext, AiPick, PlaylistInfo};
pub use model::AiProvider;
pub use protocol::{AiCmd, AiEvent};

pub(crate) use protocol::EventSink;

