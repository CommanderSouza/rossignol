use super::*;

#[test]
fn mpv_audio_runtime_normalizes_auto_blank_cache_and_args() {
    let cfg = MpvAudioConfig {
        output: Some(" auto ".to_owned()),
        device: Some(" pipewire/thing ".to_owned()),
        device_detected: false,
        cache_forward: "bad".to_owned(),
        cache_back: "64MiB".to_owned(),
        extra_args: vec!["".to_owned(), " --volume=0 ".to_owned()],
    };

    let runtime = cfg.effective();

    assert_eq!(runtime.output, None);
    assert_eq!(runtime.device.as_deref(), Some("pipewire/thing"));
    assert_eq!(runtime.cache_forward, MPV_CACHE_FORWARD_DEFAULT);
    assert_eq!(runtime.cache_back, "64MiB");
    assert_eq!(runtime.extra_args, ["--volume=0"]);
}

#[test]
fn picker_device_setters_clear_output_normalize_and_track_origin() {
    let mut cfg = MpvAudioConfig {
        output: Some("pipewire".to_owned()),
        ..MpvAudioConfig::default()
    };

    cfg.set_detected_device("  pipewire/42  ".to_owned());
    assert_eq!(cfg.output, None);
    assert_eq!(cfg.device.as_deref(), Some("pipewire/42"));
    assert!(cfg.device_is_detected());
    let detected_json = serde_json::to_value(&cfg).unwrap();
    assert_eq!(detected_json["_device_detected"], true);
    let detected_round_trip: MpvAudioConfig = serde_json::from_value(detected_json).unwrap();
    assert!(detected_round_trip.device_is_detected());
    assert_eq!(detected_round_trip.device.as_deref(), Some("pipewire/42"));

    cfg.output = Some("alsa".to_owned());
    cfg.set_manual_device(Some("  alsa/custom  ".to_owned()));
    assert_eq!(cfg.output, None);
    assert_eq!(cfg.device.as_deref(), Some("alsa/custom"));
    assert!(!cfg.device_is_detected());
    assert!(
        serde_json::to_value(&cfg)
            .unwrap()
            .get("_device_detected")
            .is_none()
    );

    for value in [None, Some(String::new()), Some(" auto ".to_owned())] {
        cfg.output = Some("wasapi".to_owned());
        cfg.set_manual_device(value);
        assert_eq!(cfg.output, None);
        assert_eq!(cfg.device, None);
        assert!(!cfg.device_is_detected());
    }

    cfg.output = Some("coreaudio".to_owned());
    cfg.set_detected_device(" auto ".to_owned());
    assert_eq!(cfg.output, None);
    assert_eq!(cfg.device, None);
    assert!(!cfg.device_is_detected());

    cfg.output = Some("coreaudio".to_owned());
    cfg.set_system_default_device();
    assert_eq!(cfg.output, None);
    assert_eq!(cfg.device, None);
    assert!(!cfg.device_is_detected());
}
