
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

#[test]
fn window_bounds_co_occurrence() {
    let cfg = CoocConfig {
        window: 1,
        ..CoocConfig::default()
    };
    // Within one session: a,b,c. window=1 → a-b and b-c pair, but a-c do not.
    let pl = log(&[("a", 0), ("b", 10), ("c", 20)]);
    let c = Cooc::build(&pl, &cfg);
    assert!(c.weight("a", "b") > 0.0);
    assert!(c.weight("b", "c") > 0.0);
    assert_eq!(c.weight("a", "c"), 0.0);
}

#[test]
fn affinity_takes_the_strongest_context_edge() {
    let cfg = CoocConfig::default();
    let pl = log(&[("seed", 0), ("target", 10), ("seed", 100), ("target", 110)]);
    let c = Cooc::build(&pl, &cfg);
    let direct = c.weight("seed", "target");
    assert!(direct > 0.0);
    // affinity over a context containing the seed equals the seed→target edge.
    assert_eq!(
        c.affinity("target", &["seed".to_owned(), "other".to_owned()]),
        direct
    );
}

#[test]
fn empty_log_yields_empty_graph() {
    let c = Cooc::build(&VecDeque::new(), &CoocConfig::default());
    assert!(c.is_empty());
    assert_eq!(c.weight("a", "b"), 0.0);
}
