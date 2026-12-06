//! DJAI subscription-based playback assistant.

mod actor;
pub mod client;
mod context;
mod dto;
mod login;
mod protocol;
pub mod tools;

pub use actor::{AiHandle, spawn};
pub use dto::{AiContext, AiPick, PlaylistInfo};
pub use protocol::{AiCmd, AiEvent};

pub(crate) use protocol::EventSink;

