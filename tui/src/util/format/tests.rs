
use super::*;

#[test]
fn formats_minutes_seconds() {
    assert_eq!(time(0.0), "0:00");
    assert_eq!(time(5.0), "0:05");
    assert_eq!(time(75.0), "1:15");
    assert_eq!(time(-3.0), "0:00");
}

#[test]
fn formats_hours() {
    assert_eq!(time(3661.0), "1:01:01");
}

#[test]
fn seekbar_ratio_handles_missing_and_extreme_inputs() {
    // Nothing playing yet: no position, no duration → empty bar (no div-by-zero).
    assert_eq!(seekbar_ratio(None, None), 0.0);
    // Position known but duration not (fresh load) → still empty, no div-by-zero.
    assert_eq!(seekbar_ratio(Some(30.0), None), 0.0);
    // A reported zero duration is treated the same as absent.
    assert_eq!(seekbar_ratio(Some(30.0), Some(0.0)), 0.0);
    // Normal midpoint.
    assert_eq!(seekbar_ratio(Some(30.0), Some(120.0)), 0.25);
    // Position past the end clamps to a full bar rather than overflowing.
    assert_eq!(seekbar_ratio(Some(200.0), Some(120.0)), 1.0);
    // A spurious negative position clamps to empty.
    assert_eq!(seekbar_ratio(Some(-5.0), Some(120.0)), 0.0);
    // A non-finite position coalesces to empty rather than a NaN ratio (Gauge panics on NaN).
    assert_eq!(seekbar_ratio(Some(f64::NAN), Some(120.0)), 0.0);
    assert_eq!(seekbar_ratio(Some(f64::INFINITY), Some(120.0)), 0.0);
}

#[test]
fn seekbar_label_shows_dashes_until_duration_is_known() {
    assert_eq!(seekbar_label(None, None), "0:00 / --:--");
    assert_eq!(seekbar_label(Some(75.0), None), "1:15 / --:--");
    assert_eq!(seekbar_label(Some(75.0), Some(0.0)), "1:15 / --:--");
    assert_eq!(seekbar_label(Some(75.0), Some(200.0)), "1:15 / 3:20");
}

#[test]
fn radio_seekbar_full_bar_and_live_label_at_the_edge() {
    assert_eq!(
        radio_seekbar(Some(75.0), Some(3.0), Some(true)),
        (1.0, "1:15 · LIVE".to_owned())
    );
    // Unknown sync state but a running position: presume live (the glyph carries
    // the uncertainty; cache-less streams are effectively always at the edge).
    assert_eq!(
        radio_seekbar(Some(75.0), None, None),
        (1.0, "1:15 · LIVE".to_owned())
    );
}

#[test]
fn radio_seekbar_backs_off_proportionally_when_behind() {
    let (ratio, label) = radio_seekbar(Some(75.0), Some(60.0), Some(false));
    assert_eq!(label, "1:15 · -60s");
    assert!((ratio - 0.9).abs() < 1e-9);
    // A huge timeshift clamps to a visible sliver rather than an empty/negative bar.
    let (ratio, label) = radio_seekbar(Some(75.0), Some(100_000.0), Some(false));
    assert_eq!(label, "1:15 · -100000s");
    assert_eq!(ratio, 0.05);
}

#[test]
fn radio_seekbar_connecting_stream_matches_todays_empty_state() {
    assert_eq!(
        radio_seekbar(None, None, None),
        (0.0, "0:00 / --:--".to_owned())
    );
}
