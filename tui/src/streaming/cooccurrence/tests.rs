use super::*;

fn log(events: &[(&str, i64)]) -> VecDeque<(String, i64)> {
    events.iter().map(|(v, t)| ((*v).to_owned(), *t)).collect()
}

#[test]
fn co_occurring_tracks_get_positive_edges() {
    // a→b appears repeatedly in tight succession; both directions should link positively.
    // (Note: SPPMI normalizes by marginal frequency, so for symmetric alternating data the
    // forward edge is NOT guaranteed ≥ the reverse — only that co-occurring pairs are > 0.)
    let cfg = CoocConfig::default();
    let pl = log(&[
        ("a", 0),
        ("b", 10),
        ("a", 100),
        ("b", 110),
        ("a", 200),
        ("b", 210),
    ]);
    let c = Cooc::build(&pl, &cfg);
    assert!(c.weight("a", "b") > 0.0);
    assert!(c.weight("b", "a") > 0.0);
    // A track never seen has no edge.
    assert_eq!(c.weight("a", "zzz"), 0.0);
}

#[test]
fn session_gap_splits_the_sequence() {
    // 'a' and 'b' are separated by a > 20-min gap → never co-occur.
    let cfg = CoocConfig::default();
    let pl = log(&[("a", 0), ("b", 30 * 60)]);
    let c = Cooc::build(&pl, &cfg);
    assert_eq!(c.weight("a", "b"), 0.0);
}
