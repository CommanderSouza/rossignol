use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    Accepted(PlaybackModeState, bool),
    Incompatible,
}

#[test]
fn clamp_seek_target_bounds_unknown_duration_and_respects_known() {
    // Unknown duration: a finite-but-absurd value caps at the day ceiling; a non-finite
    // (inf/NaN) or negative value coalesces to 0.0 — either way mpv never sees garbage.
    assert_eq!(clamp_seek_target(1e18, None), MAX_SEEK_SECONDS);
    assert_eq!(clamp_seek_target(f64::INFINITY, None), 0.0);
    assert_eq!(clamp_seek_target(-5.0, None), 0.0);
    assert_eq!(clamp_seek_target(f64::NAN, None), 0.0);
    assert_eq!(clamp_seek_target(90.0, None), 90.0);
    // Known duration clamps tighter; a zero/unknown duration does not pin the target to 0.
    assert_eq!(clamp_seek_target(90.0, Some(180.0)), 90.0);
    assert_eq!(clamp_seek_target(999.0, Some(180.0)), 180.0);
    assert_eq!(clamp_seek_target(500.0, Some(0.0)), 500.0);
}

#[test]
fn unit_volume_maps_clamps_and_ignores_nan() {
    assert_eq!(volume_percent_from_unit(0.0), Some(0));
    assert_eq!(volume_percent_from_unit(0.5), Some(50));
    assert_eq!(volume_percent_from_unit(1.0), Some(100));
    // Out-of-range finite values clamp into the band.
    assert_eq!(volume_percent_from_unit(1.5), Some(100));
    assert_eq!(volume_percent_from_unit(-0.2), Some(0));
    // Non-finite is ignored (no silent mute).
    assert_eq!(volume_percent_from_unit(f64::NAN), None);
    assert_eq!(volume_percent_from_unit(f64::INFINITY), None);
}

#[test]
fn config_seed_tiebreak_drops_streaming_when_repeat_is_on() {
    // Streaming survives only when repeat is fully off.
    assert!(streaming_enabled_with_repeat(true, Repeat::Off));
    // Repeat wins the tie in either repeat mode.
    assert!(!streaming_enabled_with_repeat(true, Repeat::All));
    assert!(!streaming_enabled_with_repeat(true, Repeat::One));
    // No streaming preference → stays off regardless of repeat.
    assert!(!streaming_enabled_with_repeat(false, Repeat::Off));
    assert!(!streaming_enabled_with_repeat(false, Repeat::All));
}

#[test]
fn autoplay_refill_admission_truth_table() {
    let track = RefillSeedTrack {
        title: "Current Track",
        artist: "Current Artist",
        video_id: "seed-id",
        is_radio_station: false,
    };
    let radio = RefillSeedTrack {
        is_radio_station: true,
        ..track
    };
    let recent = AUTOPLAY_COOLDOWN - Duration::from_nanos(1);

    for active in [false, true] {
        for refill_pending in [false, true] {
            for force in [false, true] {
                for remaining in [AUTOPLAY_THRESHOLD, AUTOPLAY_THRESHOLD + 1] {
                    for since_last in [None, Some(recent), Some(AUTOPLAY_COOLDOWN)] {
                        // 0 = seedable current, 1 = live radio, 2 = missing current.
                        for current_kind in 0..3 {
                            let current = match current_kind {
                                0 => Some(track),
                                1 => Some(radio),
                                _ => None,
                            };
                            let cooldown_elapsed = match since_last {
                                Some(elapsed) => elapsed >= AUTOPLAY_COOLDOWN,
                                None => true,
                            };
                            let expected = active
                                && !refill_pending
                                && (force || remaining <= AUTOPLAY_THRESHOLD)
                                && (force || cooldown_elapsed)
                                && current_kind == 0;

                            let actual = plan_autoplay_refill(
                                active,
                                refill_pending,
                                force,
                                remaining,
                                since_last,
                                current,
                            );
                            assert_eq!(
                                actual.is_some(),
                                expected,
                                "active={active} pending={refill_pending} force={force} \
                                     remaining={remaining} since_last={since_last:?} \
                                     current_kind={current_kind}"
                            );
                        }
                    }
                }
            }
        }
    }
}
