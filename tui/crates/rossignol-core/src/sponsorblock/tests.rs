
use super::*;

fn policy_with(id: &str, segments: &[(f64, f64)]) -> SkipPolicy {
    let mut policy = SkipPolicy::default();
    policy.on_load(1);
    policy.set_segments(id.to_owned(), sanitize(segments, None));
    policy
}

fn obs(position: f64, epoch: u64) -> Observation<'static> {
    Observation {
        position,
        duration: Some(200.0),
        epoch,
        track_id: Some("vid"),
        blocked: false,
    }
}

#[test]
fn sanitize_drops_invalid_short_and_oversized_segments() {
    let raw = [
        (f64::NAN, 10.0),
        (10.0, f64::INFINITY),
        (30.0, 20.0),
        (40.0, 41.5),
        (50.0, 60.0),
        (250.0, 260.0),
        (10.0, 195.0),
    ];
    let out = sanitize(&raw, Some(200.0));
    assert_eq!(
        out,
        vec![Segment {
            start: 50.0,
            end: 60.0
        }]
    );
}

#[test]
fn sanitize_clamps_sorts_merges_and_caps() {
    let out = sanitize(
        &[(30.0, 40.0), (-5.0, 5.0), (4.0, 12.0), (39.0, 50.0)],
        None,
    );
    assert_eq!(
        out,
        vec![
            Segment {
                start: 0.0,
                end: 12.0
            },
            Segment {
                start: 30.0,
                end: 50.0
            }
        ]
    );
    let many: Vec<(f64, f64)> = (0..80)
        .map(|i| (f64::from(i) * 10.0, f64::from(i) * 10.0 + 5.0))
        .collect();
    assert_eq!(sanitize(&many, None).len(), MAX_SEGMENTS);
}

/// Feed one report per second from `from` up to and including `to`. Returns every skip.
fn play(policy: &mut SkipPolicy, from: u32, to: u32, epoch: u64) -> Vec<f64> {
    (from..=to)
        .filter_map(|second| policy.observe(obs(f64::from(second), epoch)))
        .collect()
}

#[test]
fn playback_running_into_a_segment_skips_it_once() {
    let mut policy = policy_with("vid", &[(60.0, 90.0)]);
    assert_eq!(play(&mut policy, 0, 59, 1), Vec::<f64>::new());
    assert_eq!(policy.observe(obs(60.0, 1)), Some(90.0));
}

#[test]
fn a_seek_that_lands_inside_a_segment_plays_it() {
    let mut policy = policy_with("vid", &[(60.0, 90.0)]);
    play(&mut policy, 0, 10, 1);
    assert_eq!(play(&mut policy, 70, 95, 2), Vec::<f64>::new());
}

#[test]
fn a_report_that_predates_the_seek_does_not_fake_an_entry() {
    let mut policy = policy_with("vid", &[(60.0, 90.0)]);
    play(&mut policy, 0, 58, 1);
    assert_eq!(policy.observe(obs(59.0, 2)), None);
    assert_eq!(play(&mut policy, 68, 95, 2), Vec::<f64>::new());
}

#[test]
fn a_short_seek_onto_a_segment_start_plays_it_despite_a_stale_report() {
    let mut policy = policy_with("vid", &[(60.0, 90.0)]);
    play(&mut policy, 0, 57, 1);
    assert_eq!(policy.observe(obs(58.0, 2)), None);
    assert_eq!(play(&mut policy, 60, 95, 2), Vec::<f64>::new());
}

/// Reports alone cannot tell a landing one second before a segment from a report that
/// predates the seek, so this case plays the segment.
#[test]
fn a_seek_landing_one_report_before_a_segment_plays_it() {
    let mut policy = policy_with("vid", &[(60.0, 90.0)]);
    play(&mut policy, 0, 10, 1);
    assert_eq!(play(&mut policy, 59, 95, 2), Vec::<f64>::new());
}

#[test]
fn a_short_seek_into_a_segment_after_two_stale_reports_plays_it() {
    let mut policy = policy_with("vid", &[(60.0, 90.0)]);
    play(&mut policy, 0, 56, 1);
    assert_eq!(policy.observe(obs(57.0, 2)), None);
    assert_eq!(policy.observe(obs(58.0, 2)), None);
    assert_eq!(play(&mut policy, 61, 95, 2), Vec::<f64>::new());
}

#[test]
fn a_fresh_load_whose_first_report_is_a_few_seconds_in_still_skips_a_leading_segment() {
    let mut policy = policy_with("vid", &[(0.0, 20.0)]);
    assert_eq!(policy.observe(obs(3.0, 1)), Some(20.0));
}

#[test]
fn a_seek_landing_two_reports_before_a_segment_skips_it() {
    let mut policy = policy_with("vid", &[(60.0, 90.0)]);
    play(&mut policy, 0, 10, 1);
    assert_eq!(play(&mut policy, 58, 60, 2), vec![90.0]);
}

#[test]
fn a_load_that_starts_far_from_zero_plays_the_segment_it_lands_in() {
    let mut policy = policy_with("vid", &[(290.0, 320.0)]);
    assert_eq!(
        policy.observe(Observation {
            duration: Some(600.0),
            ..obs(300.0, 1)
        }),
        None
    );
}

#[test]
fn segment_at_zero_skips_on_a_fresh_load() {
    let mut policy = policy_with("vid", &[(0.0, 20.0)]);
    assert_eq!(policy.observe(obs(0.0, 1)), Some(20.0));
}

#[test]
fn a_fresh_load_does_not_skip_an_oversized_span_before_duration_is_known() {
    let mut policy = policy_with("vid", &[(0.0, 190.0)]);
    let at_zero = Observation {
        duration: None,
        ..obs(0.0, 1)
    };
    assert_eq!(policy.observe(at_zero), None);
    assert_eq!(
        policy.observe(Observation {
            duration: Some(0.0),
            ..obs(0.0, 1)
        }),
        None
    );
    assert_eq!(policy.observe(obs(1.0, 1)), None);
}

#[test]
fn a_leading_segment_skips_once_duration_is_known() {
    let mut policy = policy_with("vid", &[(0.0, 20.0)]);
    assert_eq!(
        policy.observe(Observation {
            duration: None,
            ..obs(0.0, 1)
        }),
        None
    );
    assert_eq!(policy.observe(obs(1.0, 1)), Some(20.0));
}

#[test]
fn segments_that_arrive_after_playback_started_still_skip() {
    let mut policy = SkipPolicy::default();
    policy.on_load(1);
    assert_eq!(policy.observe(obs(0.0, 1)), None);
    policy.set_segments("vid".to_owned(), sanitize(&[(0.0, 20.0)], None));
    assert_eq!(policy.observe(obs(1.0, 1)), Some(20.0));
}

#[test]
fn stale_position_after_the_skip_is_ignored() {
    let mut policy = policy_with("vid", &[(60.0, 90.0), (95.0, 120.0)]);
    play(&mut policy, 0, 59, 1);
    assert_eq!(policy.observe(obs(60.0, 1)), Some(90.0));
    policy.skip_committed();
    assert_eq!(policy.observe(obs(61.0, 2)), None);
    assert_eq!(policy.observe(obs(90.0, 2)), None);
    assert_eq!(policy.pending_skip, None);
    assert_eq!(play(&mut policy, 91, 95, 2), vec![120.0]);
}

#[test]
fn foreign_bump_clears_the_pending_skip() {
    let mut policy = policy_with("vid", &[(60.0, 90.0)]);
    play(&mut policy, 0, 59, 1);
    assert_eq!(policy.observe(obs(60.0, 1)), Some(90.0));
    policy.skip_committed();
    assert_eq!(policy.observe(obs(20.0, 3)), None);
    assert_eq!(policy.pending_skip, None);
}

#[test]
fn tail_segment_targets_one_second_before_the_end() {
    let mut policy = policy_with("vid", &[(150.0, 200.0)]);
    assert_eq!(play(&mut policy, 0, 150, 1), vec![199.0]);
}

#[test]
fn ninety_percent_and_short_segments_are_ignored() {
    let mut policy = policy_with("vid", &[(5.0, 190.0), (100.0, 101.5)]);
    assert_eq!(play(&mut policy, 0, 110, 1), Vec::<f64>::new());
}

#[test]
fn id_mismatch_does_not_skip() {
    let mut policy = policy_with("other", &[(60.0, 90.0)]);
    assert_eq!(play(&mut policy, 0, 70, 1), Vec::<f64>::new());
}

#[test]
fn a_blocked_report_does_not_skip_and_the_next_free_one_does() {
    let mut policy = policy_with("vid", &[(60.0, 90.0)]);
    play(&mut policy, 0, 59, 1);
    let blocked = Observation {
        blocked: true,
        ..obs(60.0, 1)
    };
    assert_eq!(policy.observe(blocked), None);
    assert_eq!(policy.observe(obs(61.0, 1)), Some(90.0));
}

#[test]
fn less_than_half_a_second_left_is_not_worth_a_seek() {
    let mut policy = policy_with("vid", &[(60.0, 90.4)]);
    play(&mut policy, 0, 10, 1);
    assert_eq!(play(&mut policy, 86, 89, 2), Vec::<f64>::new());
    assert_eq!(policy.observe(obs(90.0, 2)), None);
}
