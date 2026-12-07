
use super::*;

#[test]
fn streaming_sources_exclude_live_radio() {
    let cfg = SearchConfig::default();

    assert!(cfg.enabled_sources().contains(&SearchSource::RadioBrowser));
    assert!(
        !cfg.streaming_enabled_sources()
            .contains(&SearchSource::RadioBrowser)
    );
    assert!(
        !cfg.selectable_streaming_sources()
            .contains(&SearchSource::RadioBrowser)
    );
}

#[test]
fn radio_browser_streaming_source_normalizes_to_track_source() {
    let cfg = SearchConfig {
        streaming_source: SearchSource::RadioBrowser,
        radio_browser: true,
        ..SearchConfig::default()
    }
    .normalized();

    assert_eq!(cfg.streaming_source, SearchSource::Youtube);
}

#[test]
fn saved_config_naming_a_removed_source_falls_back_to_youtube() {
    let saved = serde_json::json!({
        "source": "open_subsonic",
        "streaming_source": "jamendo",
        "open_subsonic": true,
        "soundcloud": true,
        "radio_browser": false,
    });
    let cfg = crate::util::safe_fs::recover_lenient::<SearchConfig>(saved);

    assert_eq!(cfg.source, SearchSource::Youtube);
    assert_eq!(cfg.streaming_source, SearchSource::Youtube);
    assert!(!cfg.radio_browser);
}
