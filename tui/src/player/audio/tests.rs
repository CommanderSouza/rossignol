use super::*;
use serde_json::json;

#[test]
fn parses_deduplicates_and_sanitizes_device_entries() {
    let devices = parse_audio_device_list(&json!([
        {"name":"auto", "description":"Autoselect device"},
        {"name":"wasapi/{speaker}", "description":"  Speakers\n  (USB)  "},
        {"name":"wasapi/{speaker}", "description":"duplicate"},
        {"name":"coreaudio/output", "description":"Built-in\u{202e} Output"},
        {"name":"bad\u{1b}[2J", "description":"unsafe ID"},
        {"description":"missing name"}
    ]));

    assert_eq!(
        devices,
        vec![
            AudioDevice {
                name: "auto".to_owned(),
                description: "Autoselect device".to_owned(),
            },
            AudioDevice {
                name: "wasapi/{speaker}".to_owned(),
                description: "Speakers (USB)".to_owned(),
            },
            AudioDevice {
                name: "coreaudio/output".to_owned(),
                description: "Built-in Output".to_owned(),
            },
        ]
    );
}

#[test]
fn selection_normalizes_auto_and_rejects_unsafe_ids() {
    assert_eq!(normalize_audio_device_request(None), Ok(None));
    assert_eq!(
        normalize_audio_device_request(Some(" auto ".to_owned())),
        Ok(None)
    );
    assert_eq!(
        normalize_audio_device_request(Some(" alsa/default ".to_owned())),
        Ok(Some("alsa/default".to_owned()))
    );
    assert!(normalize_audio_device_request(Some("bad\nname".to_owned())).is_err());
    assert!(normalize_audio_device_request(Some("\u{202e}bad".to_owned())).is_err());
    assert!(normalize_audio_device_request(Some("가".repeat(171))).is_err());
}
