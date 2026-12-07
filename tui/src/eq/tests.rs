use super::*;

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
fn preset_round_trips_as_snake_case() {
    let json = serde_json::to_string(&EqPreset::BassBoost).unwrap();
    assert_eq!(json, "\"bass_boost\"");
    let back: EqPreset = serde_json::from_str("\"treble_boost\"").unwrap();
    assert_eq!(back, EqPreset::TrebleBoost);
}
