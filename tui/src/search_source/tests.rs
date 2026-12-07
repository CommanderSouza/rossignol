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
