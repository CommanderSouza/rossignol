use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const MPV_CACHE_FORWARD_DEFAULT: &str = "32MiB";
pub const MPV_CACHE_BACK_DEFAULT: &str = "8MiB";

const fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AudioBackend {
    #[default]
    Mpv,
}

impl AudioBackend {
    pub fn id(self) -> &'static str {
        match self {
            Self::Mpv => "mpv",
        }
    }
}

impl Serialize for AudioBackend {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.id())
    }
}

impl<'de> Deserialize<'de> for AudioBackend {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let _ = String::deserialize(deserializer)?;
        Ok(Self::Mpv)
    }
}

/// User-requested policy for managed long-form seek optimization.
///
/// `Off` remains the release default. `Auto` is intentionally available only as an explicit,
/// experimental opt-in until the cross-platform rollout gate is complete.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LongFormSeekOptimization {
    Auto,
    #[default]
    Off,
    On,
}

impl LongFormSeekOptimization {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Off, Self::On];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Off => "off",
            Self::On => "on",
        }
    }

    /// Strict parser for public mutation boundaries. Persisted config recovery deliberately uses
    /// the repository's lenient leaf recovery instead, so an unknown future value becomes `Off`
    /// without discarding sibling mpv settings.
    pub fn from_id(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "off" => Some(Self::Off),
            "on" => Some(Self::On),
            _ => None,
        }
    }

    pub fn cycled(self, forward: bool) -> Self {
        let index = Self::ALL.iter().position(|mode| *mode == self).unwrap_or(1);
        let next = if forward {
            (index + 1) % Self::ALL.len()
        } else {
            (index + Self::ALL.len() - 1) % Self::ALL.len()
        };
        Self::ALL[next]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AudioConfig {
    pub backend: AudioBackend,
    pub mpv: MpvAudioConfig,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            backend: AudioBackend::Mpv,
            mpv: MpvAudioConfig::default(),
        }
    }
}

impl AudioConfig {
    pub fn effective_backend(&self) -> AudioBackend {
        self.backend
    }

    pub fn runtime(&self) -> AudioRuntimeConfig {
        AudioRuntimeConfig {
            backend: self.effective_backend(),
            mpv: self.mpv.effective(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MpvAudioConfig {
    /// mpv audio output driver (`--ao`). `None`, blank, and `auto` leave mpv on its default.
    pub output: Option<String>,
    /// mpv audio device (`--audio-device`). `None`, blank, and `auto` leave mpv on its default.
    pub device: Option<String>,
    /// Private origin marker for device IDs selected from mpv's detected-device picker.
    /// Missing means the ID was entered manually and must not be subject to
    /// automatic missing-device fallback policy.
    #[serde(rename = "_device_detected", default, skip_serializing_if = "is_false")]
    pub(crate) device_detected: bool,
    /// Forward demuxer cache size (`--demuxer-max-bytes`). Takes effect on the next player launch.
    pub cache_forward: String,
    /// Backward demuxer cache size (`--demuxer-max-back-bytes`). Takes effect on the next player launch.
    pub cache_back: String,
    /// Requested long-form seek policy. Runtime effective state is reported separately.
    pub long_form_seek_optimization: LongFormSeekOptimization,
    /// Config-file escape hatch appended after structured audio args.
    /// Edit `audio.mpv.extra_args` in the config file; there is no settings UI for this yet.
    /// Takes effect on the next player launch (same as output/device/cache).
    pub extra_args: Vec<String>,
}

impl Default for MpvAudioConfig {
    fn default() -> Self {
        Self {
            output: None,
            device: None,
            device_detected: false,
            cache_forward: MPV_CACHE_FORWARD_DEFAULT.to_owned(),
            cache_back: MPV_CACHE_BACK_DEFAULT.to_owned(),
            long_form_seek_optimization: LongFormSeekOptimization::Off,
            extra_args: Vec::new(),
        }
    }
}

impl MpvAudioConfig {
    /// Save a device ID selected from mpv's detected-device list. Device routing owns the output
    /// choice, so a stale explicit `--ao` must be cleared rather than emitted alongside it.
    pub(crate) fn set_detected_device(&mut self, device: String) {
        self.set_picker_device(Some(device), true);
    }

    /// Save a device ID entered through the picker's advanced manual fallback.
    pub(crate) fn set_manual_device(&mut self, device: Option<String>) {
        self.set_picker_device(device, false);
    }

    /// Restore mpv's automatic system-default routing.
    pub(crate) fn set_system_default_device(&mut self) {
        self.set_picker_device(None, false);
    }

    /// Whether the configured ID came from the detected-device picker. Treat malformed external
    /// edits (`_device_detected=true` without a concrete ID) as manual/default defensively.
    pub(crate) fn device_is_detected(&self) -> bool {
        self.device_detected && normalize_optional(&self.device).is_some()
    }

    fn set_picker_device(&mut self, device: Option<String>, detected: bool) {
        self.output = None;
        self.device = normalize_optional(&device);
        self.device_detected = detected && self.device.is_some();
    }

    pub(crate) fn set_cache_forward(&mut self, value: Option<String>) {
        self.cache_forward = value.unwrap_or_else(|| MPV_CACHE_FORWARD_DEFAULT.to_owned());
    }

    pub(crate) fn set_cache_back(&mut self, value: Option<String>) {
        self.cache_back = value.unwrap_or_else(|| MPV_CACHE_BACK_DEFAULT.to_owned());
    }

    pub fn effective(&self) -> MpvAudioRuntimeConfig {
        MpvAudioRuntimeConfig {
            output: normalize_optional(&self.output),
            device: normalize_optional(&self.device),
            cache_forward: normalize_cache(&self.cache_forward, MPV_CACHE_FORWARD_DEFAULT),
            cache_back: normalize_cache(&self.cache_back, MPV_CACHE_BACK_DEFAULT),
            long_form_seek_optimization: self.long_form_seek_optimization,
            extra_args: self
                .extra_args
                .iter()
                .filter_map(|arg| {
                    let arg = arg.trim();
                    (!arg.is_empty()).then(|| arg.to_owned())
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioRuntimeConfig {
    pub backend: AudioBackend,
    pub mpv: MpvAudioRuntimeConfig,
}

impl Default for AudioRuntimeConfig {
    fn default() -> Self {
        AudioConfig::default().runtime()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MpvAudioRuntimeConfig {
    pub output: Option<String>,
    pub device: Option<String>,
    pub cache_forward: String,
    pub cache_back: String,
    pub long_form_seek_optimization: LongFormSeekOptimization,
    pub extra_args: Vec<String>,
}

impl Default for MpvAudioRuntimeConfig {
    fn default() -> Self {
        MpvAudioConfig::default().effective()
    }
}

fn normalize_optional(value: &Option<String>) -> Option<String> {
    let value = value.as_deref()?.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("auto") {
        None
    } else {
        Some(value.to_owned())
    }
}

fn normalize_cache(value: &str, fallback: &str) -> String {
    let value = value.trim();
    if valid_mpv_cache_size(value) {
        value.to_owned()
    } else {
        fallback.to_owned()
    }
}

fn valid_mpv_cache_size(value: &str) -> bool {
    if value.is_empty() || value.starts_with('-') {
        return false;
    }
    let split = value
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(value.len());
    if split == 0 {
        return false;
    }
    let suffix = &value[split..];
    suffix.is_empty()
        || matches!(
            suffix,
            "K" | "M" | "G" | "KB" | "MB" | "GB" | "KiB" | "MiB" | "GiB"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_config_defaults_to_mpv_with_bounded_cache() {
        let cfg = AudioConfig::default();
        let runtime = cfg.runtime();

        assert_eq!(runtime.backend, AudioBackend::Mpv);
        assert_eq!(runtime.mpv.output, None);
        assert_eq!(runtime.mpv.device, None);
        assert!(!cfg.mpv.device_is_detected());
        assert_eq!(runtime.mpv.cache_forward, MPV_CACHE_FORWARD_DEFAULT);
        assert_eq!(runtime.mpv.cache_back, MPV_CACHE_BACK_DEFAULT);
        assert_eq!(
            runtime.mpv.long_form_seek_optimization,
            LongFormSeekOptimization::Off
        );
    }

    #[test]
    fn mpv_audio_runtime_normalizes_auto_blank_cache_and_args() {
        let cfg = MpvAudioConfig {
            output: Some(" auto ".to_owned()),
            device: Some(" pipewire/thing ".to_owned()),
            device_detected: false,
            cache_forward: "bad".to_owned(),
            cache_back: "64MiB".to_owned(),
            long_form_seek_optimization: LongFormSeekOptimization::Auto,
            extra_args: vec!["".to_owned(), " --volume=0 ".to_owned()],
        };

        let runtime = cfg.effective();

        assert_eq!(runtime.output, None);
        assert_eq!(runtime.device.as_deref(), Some("pipewire/thing"));
        assert_eq!(runtime.cache_forward, MPV_CACHE_FORWARD_DEFAULT);
        assert_eq!(runtime.cache_back, "64MiB");
        assert_eq!(
            runtime.long_form_seek_optimization,
            LongFormSeekOptimization::Auto
        );
        assert_eq!(runtime.extra_args, ["--volume=0"]);
    }

    #[test]
    fn long_form_seek_mode_has_stable_ids_order_and_off_default() {
        assert_eq!(
            LongFormSeekOptimization::default(),
            LongFormSeekOptimization::Off
        );
        assert_eq!(
            serde_json::to_string(&LongFormSeekOptimization::Auto).unwrap(),
            r#""auto""#
        );
        assert_eq!(
            serde_json::from_str::<LongFormSeekOptimization>(r#""on""#).unwrap(),
            LongFormSeekOptimization::On
        );
        assert_eq!(
            LongFormSeekOptimization::Auto.cycled(true),
            LongFormSeekOptimization::Off
        );
        assert_eq!(
            LongFormSeekOptimization::Auto.cycled(false),
            LongFormSeekOptimization::On
        );
        assert!(LongFormSeekOptimization::from_id("future").is_none());
    }

    #[test]
    fn unknown_backend_deserializes_as_mpv() {
        let backend: AudioBackend = serde_json::from_str(r#""native""#).unwrap();
        assert_eq!(backend, AudioBackend::Mpv);
    }

    #[test]
    fn legacy_device_ids_default_to_manual_origin() {
        let cfg: MpvAudioConfig = serde_json::from_value(serde_json::json!({
            "device": " wasapi/{legacy-guid} ",
            "cache_forward": "32MiB",
            "cache_back": "8MiB"
        }))
        .unwrap();

        assert!(!cfg.device_is_detected());
        let encoded = serde_json::to_value(cfg).unwrap();
        assert!(encoded.get("_device_detected").is_none());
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

    #[test]
    fn malformed_detected_marker_without_concrete_device_is_not_trusted() {
        for device in [
            serde_json::Value::Null,
            serde_json::json!(""),
            serde_json::json!("auto"),
        ] {
            let cfg: MpvAudioConfig = serde_json::from_value(serde_json::json!({
                "device": device,
                "_device_detected": true
            }))
            .unwrap();
            assert!(!cfg.device_is_detected());
            assert_eq!(cfg.effective().device, None);
        }
    }

}
