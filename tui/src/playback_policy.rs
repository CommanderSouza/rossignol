//! Compatibility facade for pure playback policy now owned by the internal core crate.
//!
//! The App keeps this path stable while the side-effect-free rules live below it in
//! `rossignol-core`.

pub use rossignol_core::playback::*;

#[cfg(test)]
mod tests;
