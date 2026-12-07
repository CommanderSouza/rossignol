use super::*;

/// A neutral draft the value/apply tests can tweak one field at a time.
fn base_draft() -> SettingsDraft {
    SettingsDraft {
        cookies_file: String::new(),
        download_dir: String::new(),
        local_include_download_dir: true,
        local_music_root: String::new(),
        local_music_root_recursive: true,
        search: SearchConfig::default(),
        autoplay_on_start: false,
        enqueue_next: false,
        speed: 1.0,
        seek_seconds: 10.0,
        gapless: true,
        skip_non_music: false,
        audio_mpv_output: String::new(),
        audio_mpv_device: String::new(),
        audio_mpv_cache_forward: MPV_CACHE_FORWARD_DEFAULT.to_owned(),
        audio_mpv_cache_back: MPV_CACHE_BACK_DEFAULT.to_owned(),
        autoplay_streaming: false,

        streaming_mode: StreamingMode::Balanced,
        eq_preset: EqPreset::Flat,
        eq_bands: EqPreset::Flat.gains(),
        normalize: false,

        ai_enabled: true,
    }
}

#[test]
fn apply_to_stores_preset_without_band_array_when_unmodified() {
    let draft = SettingsDraft {
        download_dir: "  ".to_owned(),
        eq_preset: EqPreset::BassBoost,
        eq_bands: EqPreset::BassBoost.gains(),
        ..base_draft()
    };
    let mut cfg = Config::default();
    draft.apply_to(&mut cfg);
    assert_eq!(cfg.eq_preset, EqPreset::BassBoost);
    assert_eq!(cfg.eq_bands, None); // matches preset → not stored explicitly
    assert_eq!(cfg.download_dir, None); // whitespace → none
    assert_eq!(cfg.cookies_file, None);
}

#[test]
fn apply_to_stores_custom_band_array() {
    let mut bands = EqPreset::Flat.gains();
    bands[0] = 5.0;
    let draft = SettingsDraft {
        cookies_file: "/c.txt".to_owned(),
        autoplay_on_start: true,
        speed: 1.5,
        gapless: false,
        autoplay_streaming: true,
        eq_preset: EqPreset::Custom,
        eq_bands: bands,
        normalize: true,
        ..base_draft()
    };
    let mut cfg = Config::default();
    draft.apply_to(&mut cfg);
    assert_eq!(cfg.eq_bands, Some(bands));
    assert_eq!(cfg.speed, Some(1.5));
    assert_eq!(cfg.cookies_file, Some(PathBuf::from("/c.txt")));
    assert_eq!(cfg.autoplay_on_start, Some(true));
}

#[test]
fn band_and_speed_clamps() {
    assert_eq!(clamp_band(99.0), BAND_GAIN_MAX);
    assert_eq!(clamp_band(-99.0), BAND_GAIN_MIN);
    assert_eq!(clamp_speed(9.0), crate::config::SPEED_MAX);
    assert_eq!(clamp_speed(0.0), crate::config::SPEED_MIN);
}
