
use super::*;

#[test]
fn flat_with_no_normalize_is_none() {
    assert!(build_af_string(&[0.0; BANDS], false).is_none());
}

#[test]
fn normalize_only_emits_dynaudnorm() {
    assert_eq!(
        build_af_string(&[0.0; BANDS], true).as_deref(),
        Some("dynaudnorm")
    );
}

#[test]
fn any_nonzero_band_emits_all_ten_labeled_bands() {
    let mut bands = [0.0; BANDS];
    bands[0] = 5.0;
    let af = build_af_string(&bands, false).unwrap();
    // All ten labels present so af-command can target any band later.
    for i in 0..BANDS {
        assert!(
            af.contains(&format!("@eq{i}:")),
            "missing label eq{i} in {af}"
        );
    }
    assert!(af.contains("f=31:width_type=o:width=2:g=5"));
    assert!(af.contains("f=62:width_type=o:width=2:g=0"));
}

#[test]
fn normalize_precedes_bands() {
    let mut bands = [0.0; BANDS];
    bands[9] = 3.0;
    let af = build_af_string(&bands, true).unwrap();
    assert!(af.starts_with("dynaudnorm,@eq0:"), "got {af}");
}

#[test]
fn preset_cycle_wraps_and_skips_custom() {
    assert_eq!(EqPreset::Flat.cycled(), EqPreset::BassBoost);
    assert_eq!(EqPreset::Jazz.cycled(), EqPreset::Flat);
    // Custom isn't in the cycle; it folds back to Flat's successor.
    assert_eq!(EqPreset::Custom.cycled(), EqPreset::BassBoost);
}

#[test]
fn clamp_band_guards_non_finite_and_range() {
    assert_eq!(clamp_band(5.0), 5.0);
    // Finite out-of-range clamps to the band limits.
    assert_eq!(clamp_band(99.0), BAND_GAIN_MAX);
    assert_eq!(clamp_band(-99.0), BAND_GAIN_MIN);
    // Non-finite (NaN or ±inf) coalesces to flat/neutral — never a boost.
    assert_eq!(clamp_band(f64::NAN), 0.0);
    assert_eq!(clamp_band(f64::INFINITY), 0.0);
    assert_eq!(clamp_band(f64::NEG_INFINITY), 0.0);
}

#[test]
fn build_af_string_never_emits_non_finite_gain() {
    let mut bands = [0.0; BANDS];
    bands[0] = f64::NAN; // corrupt/hand-edited persisted gain
    bands[3] = 200.0; // out of range
    let af = build_af_string(&bands, false).unwrap();
    assert!(!af.contains("NaN"), "must never emit g=NaN: {af}");
    assert!(!af.contains("inf"), "must never emit g=inf: {af}");
    // band 0's NaN clamps to flat; band 3's 200 clamps to the max.
    assert!(af.contains("f=31:width_type=o:width=2:g=0"), "{af}");
    assert!(
        af.contains(&format!("f=250:width_type=o:width=2:g={BAND_GAIN_MAX}")),
        "{af}"
    );
}

#[test]
fn flat_and_custom_gains_are_zero() {
    assert_eq!(EqPreset::Flat.gains(), [0.0; BANDS]);
    assert_eq!(EqPreset::Custom.gains(), [0.0; BANDS]);
    assert!(EqPreset::BassBoost.gains().iter().any(|&g| g > 0.0));
}

#[test]
fn preset_round_trips_as_snake_case() {
    let json = serde_json::to_string(&EqPreset::BassBoost).unwrap();
    assert_eq!(json, "\"bass_boost\"");
    let back: EqPreset = serde_json::from_str("\"treble_boost\"").unwrap();
    assert_eq!(back, EqPreset::TrebleBoost);
}
