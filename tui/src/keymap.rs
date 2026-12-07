//! Central keybinding map: the single source of truth for which key triggers which
//! semantic [`Action`], per input [`KeyContext`].
//!
//! Intent (`Action`) is decoupled from the physical key ([`Chord`]): handlers resolve an
//! `Action` for their context and act on it, while footers and the `?` cheat-sheet render
//! the bound chords back out — so on-screen hints can never drift from behavior.
//!
//! The bindings are a fixed table ([`default_bindings`]); nothing is remappable.

mod chord;
mod defaults;
mod display;
mod map;
mod metadata;

pub use chord::Chord;
pub use defaults::{default_bindings, groups};
pub use display::format_chord;
pub use map::KeyMap;
pub use metadata::{Action, KeyContext};

#[cfg(test)]
mod tests;
