
use super::*;
use crate::api::PlayableRef;

fn song() -> Song {
    Song::remote("seed-id", "Current Track", "Current Artist", "3:00")
}

fn radio() -> Song {
    let mut song = Song::remote("radio-id", "Live Station", "Station", "");
    song.playable = Some(PlayableRef::RadioStream {
        url: "https://radio.example/live.mp3".to_owned(),
    });
    song
}

#[test]
fn autoplay_refill_admission_truth_table() {
    let current = song();
    let radio = radio();
    let recent = AUTOPLAY_COOLDOWN - Duration::from_nanos(1);

    for active in [false, true] {
        for refill_pending in [false, true] {
            for force in [false, true] {
                for remaining in [AUTOPLAY_THRESHOLD, AUTOPLAY_THRESHOLD + 1] {
                    for since_last in [None, Some(recent), Some(AUTOPLAY_COOLDOWN)] {
                        // 0 = playable current, 1 = live radio, 2 = missing current.
                        for current_kind in 0..3 {
                            let current_song = match current_kind {
                                0 => Some(&current),
                                1 => Some(&radio),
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
                                current_song,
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
    let current = song();
    assert_eq!(
        plan_autoplay_refill(true, false, false, 0, None, Some(&current)),
        Some(AutoplayRefill {
            seed: "Current Track — Current Artist".to_owned(),
            seed_video_id: "seed-id".to_owned(),
        })
    );
}
