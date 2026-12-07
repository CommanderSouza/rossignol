//! Compatibility facade for pure playback policy now owned by the internal core crate.
//!
//! The App keeps this path stable while the side-effect-free rules live below it in
//! `rossignol-core`.

pub use rossignol_core::playback::*;

#[cfg(test)]
mod tests {
    use super::PlaybackModeState;
    use crate::queue::Repeat;

    #[test]
    fn root_reexports_preserve_repeat_identity_and_serde_wire_format() {
        fn accepts_core(_: rossignol_core::Repeat) {}

        let repeat = Repeat::One;
        accepts_core(repeat);
        let state = PlaybackModeState::new(repeat, false);
        let _: rossignol_core::playback::PlaybackModeState = state;
        assert_eq!(serde_json::to_string(&repeat).unwrap(), "\"one\"");
        assert_eq!(
            serde_json::from_str::<Repeat>("\"all\"").unwrap(),
            Repeat::All
        );
    }
}
