
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    Accepted(PlaybackModeState, bool),
    Incompatible,
}

#[test]
fn playback_mode_transition_truth_table_is_exhaustive() {
    use PlaybackModeAction::{CycleRepeat, SetRepeat, SetStreaming};
    use Repeat::{All, Off, One};

    const fn accepted(repeat: Repeat, streaming: bool, changed: bool) -> Expected {
        Expected::Accepted(PlaybackModeState::new(repeat, streaming), changed)
    }

    // Each row covers every action for one of the 3 repeat × 2 streaming input states.
    // Keeping this table explicit makes legacy-invalid inputs part of the contract too.
    let rows = [
        (
            PlaybackModeState::new(Off, false),
            [
                accepted(All, false, true),
                accepted(Off, false, false),
                accepted(All, false, true),
                accepted(One, false, true),
                accepted(Off, false, false),
                accepted(Off, true, true),
            ],
        ),
        (
            PlaybackModeState::new(All, false),
            [
                accepted(One, false, true),
                accepted(Off, false, true),
                accepted(All, false, false),
                accepted(One, false, true),
                accepted(All, false, false),
                Expected::Incompatible,
            ],
        ),
        (
            PlaybackModeState::new(One, false),
            [
                accepted(Off, false, true),
                accepted(Off, false, true),
                accepted(All, false, true),
                accepted(One, false, false),
                accepted(One, false, false),
                Expected::Incompatible,
            ],
        ),
        (
            PlaybackModeState::new(Off, true),
            [
                Expected::Incompatible,
                accepted(Off, true, false),
                Expected::Incompatible,
                Expected::Incompatible,
                accepted(Off, false, true),
                accepted(Off, true, false),
            ],
        ),
        (
            PlaybackModeState::new(All, true),
            [
                accepted(One, true, true),
                accepted(Off, true, true),
                Expected::Incompatible,
                Expected::Incompatible,
                accepted(All, false, true),
                Expected::Incompatible,
            ],
        ),
        (
            PlaybackModeState::new(One, true),
            [
                accepted(Off, true, true),
                accepted(Off, true, true),
                Expected::Incompatible,
                Expected::Incompatible,
                accepted(One, false, true),
                Expected::Incompatible,
            ],
        ),
    ];
    let actions = [
        CycleRepeat,
        SetRepeat(Off),
        SetRepeat(All),
        SetRepeat(One),
        SetStreaming(false),
        SetStreaming(true),
    ];

    for (state, expected) in rows {
        for (action, expected) in actions.into_iter().zip(expected) {
            let actual = match state.transition(action) {
                Ok(result) => Expected::Accepted(result.state, result.changed),
                Err(PlaybackModeTransitionError::IncompatiblePlaybackModes) => {
                    Expected::Incompatible
                }
            };
            assert_eq!(actual, expected, "state={state:?}, action={action:?}");
        }
    }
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
fn positions_and_durations_reject_non_finite_and_negative() {
    assert_eq!(norm_position(42.5), 42.5);
    assert_eq!(norm_position(0.0), 0.0);
    assert_eq!(norm_position(-3.0), 0.0);
    assert_eq!(norm_position(f64::NAN), 0.0);
    assert_eq!(norm_position(f64::INFINITY), 0.0);
    assert_eq!(norm_position(f64::NEG_INFINITY), 0.0);
    // Duration shares the rule; a garbage length collapses to "unknown" (0).
    assert_eq!(norm_duration(180.0), 180.0);
    assert_eq!(norm_duration(f64::NAN), 0.0);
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
fn volume_event_clamps_and_ignores_non_finite() {
    assert_eq!(norm_volume_event(73.0), Some(73));
    assert_eq!(norm_volume_event(73.4), Some(73));
    assert_eq!(norm_volume_event(73.6), Some(74));
    assert_eq!(norm_volume_event(150.0), Some(VOLUME_MAX));
    assert_eq!(norm_volume_event(-5.0), Some(0));
    assert_eq!(norm_volume_event(f64::NAN), None);
    assert_eq!(norm_volume_event(f64::INFINITY), None);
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

#[test]
fn autoplay_refill_captures_the_owner_effect_payload() {
    let current = RefillSeedTrack {
        title: "Current Track",
        artist: "Current Artist",
        video_id: "seed-id",
        is_radio_station: false,
    };
    assert_eq!(
        plan_autoplay_refill(true, false, false, 0, None, Some(current)),
        Some(AutoplayRefill {
            seed: "Current Track — Current Artist".to_owned(),
            seed_video_id: "seed-id".to_owned(),
        })
    );
}
