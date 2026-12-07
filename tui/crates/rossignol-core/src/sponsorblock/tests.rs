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
fn segment_at_zero_skips_on_a_fresh_load() {
    let mut policy = policy_with("vid", &[(0.0, 20.0)]);
    assert_eq!(policy.observe(obs(0.0, 1)), Some(20.0));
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
fn tail_segment_targets_one_second_before_the_end() {
    let mut policy = policy_with("vid", &[(150.0, 200.0)]);
    assert_eq!(play(&mut policy, 0, 150, 1), vec![199.0]);
}

#[test]
fn id_mismatch_does_not_skip() {
    let mut policy = policy_with("other", &[(60.0, 90.0)]);
    assert_eq!(play(&mut policy, 0, 70, 1), Vec::<f64>::new());
}
