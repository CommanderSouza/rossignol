
use super::*;

#[test]
fn default_mode_is_balanced() {
    assert_eq!(StreamingMode::default(), StreamingMode::Balanced);
    assert_eq!(StreamingConfig::default().mode, StreamingMode::Balanced);
}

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
fn mode_params_are_ordered_by_adventurousness() {
    // More adventurous → lower λ (more diversity), higher temperature, wider artist gap.
    assert!(StreamingMode::Focused.mmr_lambda() > StreamingMode::Discovery.mmr_lambda());
    assert!(StreamingMode::Focused.temperature() < StreamingMode::Discovery.temperature());
    assert!(StreamingMode::Focused.artist_gap() < StreamingMode::Discovery.artist_gap());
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

#[test]
fn musicgate_defaults_and_fill_missing() {
    let cfg = StreamingConfig::default();
    assert!(cfg.gate.enabled);
    assert!(cfg.gate.gate_watch_playlist);
    assert!(!cfg.gate.block_altered_versions);
    // Old configs (no `gate` key, or a partial one) fill from defaults.
    let bare: StreamingConfig = serde_json::from_str("{}").unwrap();
    assert!(bare.gate.enabled);
    let partial: StreamingConfig =
        serde_json::from_str(r#"{"gate":{"block_altered_versions":true}}"#).unwrap();
    assert!(partial.gate.enabled, "missing sub-field fills from default");
    assert!(partial.gate.block_altered_versions);
}
