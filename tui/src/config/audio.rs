use serde::{Deserialize, Serialize};

pub const MPV_CACHE_FORWARD_DEFAULT: &str = "32MiB";
pub const MPV_CACHE_BACK_DEFAULT: &str = "8MiB";

const fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AudioConfig {
    pub mpv: MpvAudioConfig,
}

impl AudioConfig {
    pub fn runtime(&self) -> AudioRuntimeConfig {
        AudioRuntimeConfig {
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
mod tests;
