use super::*;

#[test]
fn mode_cycles_through_all_three_both_ways() {
    assert_eq!(
        StreamingMode::Balanced.cycled(true),
        StreamingMode::Discovery
    );
    assert_eq!(
        StreamingMode::Discovery.cycled(true),
        StreamingMode::Focused
    ); // wraps
    assert_eq!(
        StreamingMode::Focused.cycled(false),
        StreamingMode::Discovery
    ); // wraps back
    // Every mode has a distinct, non-empty label (English default, asserted under lock).
    let labels: Vec<&str> = StreamingMode::CYCLE.iter().map(|m| m.label()).collect();
    assert_eq!(labels, vec!["Focused", "Balanced", "Discovery"]);
}

#[test]
fn config_round_trips_and_defaults_fill_missing() {
    let cfg = StreamingConfig::default();
    let json = serde_json::to_string(&cfg).unwrap();
    let back: StreamingConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(back.sample_top_k, cfg.sample_top_k);
    // A bare object fills every field from defaults.
    let bare: StreamingConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(bare.weights.cooccurrence, 0.40);
    assert_eq!(bare.cooc.window, 8);
}
