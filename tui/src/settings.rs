//! Settings-screen state: sections, editable fields, and a draft the user commits on close.
//!
//! The screen edits a [`SettingsDraft`] — a snapshot of the persisted [`Config`] plus the
//! live audio state — without touching `App`'s committed state until the screen closes.
//! Audio-affecting fields (speed, EQ, normalization) are applied to mpv *live* as they
//! change; closing the screen copies the draft into `App` and persists. Rendering lives in
//! [`crate::ui::views::settings`]; key handling in
//! [`crate::app`].

use std::path::{Path, PathBuf};

use crate::config::{
    Config, LocalRootConfig, MPV_CACHE_BACK_DEFAULT, MPV_CACHE_FORWARD_DEFAULT,
    default_cookies_file, default_download_dir,
};
use crate::eq::{self, EqPreset};
use crate::search_source::SearchConfig;
use crate::streaming::StreamingMode;
use crate::util::text_edit::TextCursor;

mod actions;
mod display;
mod field_help;
mod field_meta;
mod sections;
pub use actions::FieldKind;
pub use sections::{fields, sections};

/// Per-band gain keyboard step (dB) for the EQ sliders. The gain limits and the clamp
/// live in [`crate::eq`] (re-exported below) so band semantics have a single home.
pub const BAND_GAIN_STEP: f64 = 1.0;
/// Playback-speed step for the settings slider (←/→).
pub const SPEED_STEP: f64 = 0.1;
/// Seek-step slider step (seconds) for the Playback section (←/→).
pub const SEEK_SECONDS_STEP: f64 = 1.0;

/// One editable setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    // General
    /// Source used for autoplay/DJAI streaming candidate search.
    StreamingSource,
    SearchYoutube,
    SearchRadioBrowser,
    CookiesFile,
    DownloadDir,
    LocalIncludeDownloadDir,
    LocalMusicRoot,
    LocalMusicRootRecursive,
    AutoplayOnStart,
    /// Manual "add to queue" inserts immediately after the current track instead of at the end.
    EnqueueNext,
    About,
    // Playback
    Speed,
    SeekInterval,
    Gapless,
    /// Skip SponsorBlock `music_offtopic` segments of YouTube tracks (`streaming.skip_non_music`).
    SkipNonMusic,
    /// Opens the automatically populated local audio-output picker.
    AudioOutput,
    // Internal draft fields edited through the audio-output picker; not rendered as raw rows.
    AudioMpvOutput,
    AudioMpvDevice,
    /// Demuxer cache sizes, edited as text fields.
    AudioMpvCacheForward,
    AudioMpvCacheBack,
    // EQ
    EqPreset,
    Band(usize),
    Normalize,
    // DJAI
    /// Master on/off for the DJAI assistant. Turning it off keeps the saved key but tears the
    /// assistant down, so DJAI can be disabled without discarding the API key.
    AiEnabled,
    DjAiSignIn,
    AutoplayStreaming,
    /// Who curates the autoplay stream: YouTube-native local engine, or DJAI's AI rerank.
    /// The streaming station's adventurousness (Focused / Balanced / Discovery).
    StreamingMode,
}

/// A human label for band `i`'s center frequency (e.g. `1 kHz`).
pub fn freq_label(i: usize) -> String {
    let hz = eq::BAND_FREQS.get(i).copied().unwrap_or(0);
    if hz >= 1000 {
        format!("{} kHz", hz / 1000)
    } else {
        format!("{hz} Hz")
    }
}

/// The user-editable snapshot.
// No `Debug`: the cookies path and header can be sensitive.
#[derive(Clone)]
pub struct SettingsDraft {
    pub cookies_file: String,
    pub download_dir: String,
    pub local_include_download_dir: bool,
    pub local_music_root: String,
    pub local_music_root_recursive: bool,
    pub search: SearchConfig,
    pub autoplay_on_start: bool,
    pub enqueue_next: bool,
    pub speed: f64,
    /// Seek step (seconds) for the seek-back/-forward keys.
    pub seek_seconds: f64,
    pub gapless: bool,
    /// Skip non-music segments of YouTube tracks using SponsorBlock data.
    pub skip_non_music: bool,
    pub audio_mpv_output: String,
    pub audio_mpv_device: String,
    pub audio_mpv_cache_forward: String,
    pub audio_mpv_cache_back: String,
    pub autoplay_streaming: bool,
    /// Who curates the autoplay stream (YT Native vs DJAI); persists to `streaming.ai.enabled`.
    /// The streaming station's adventurousness (drives MMR λ, sampling temperature, artist spacing).
    pub streaming_mode: StreamingMode,
    pub eq_preset: EqPreset,
    pub eq_bands: [f64; eq::BANDS],
    pub normalize: bool,
    /// Whether the DJAI assistant is enabled. Lets the user keep the key saved but turn DJAI off.
    pub ai_enabled: bool,
}

impl SettingsDraft {
    /// The raw buffer backing a text field, for the view's caret math. `None` for non-text
    /// fields. Mirrors the editable routing in `App::settings_text_buf`.
    pub fn text_value(&self, field: Field) -> Option<&str> {
        match field {
            Field::CookiesFile => Some(&self.cookies_file),
            Field::DownloadDir => Some(&self.download_dir),
            Field::LocalMusicRoot => Some(&self.local_music_root),
            Field::AudioMpvOutput => Some(&self.audio_mpv_output),
            Field::AudioMpvDevice => Some(&self.audio_mpv_device),
            Field::AudioMpvCacheForward => Some(&self.audio_mpv_cache_forward),
            Field::AudioMpvCacheBack => Some(&self.audio_mpv_cache_back),
            _ => None,
        }
    }

    /// Merge the draft's persisted fields into `cfg` (called on save). Live audio fields
    /// are also written so they survive a restart.
    pub fn apply_to(&self, cfg: &mut Config) {
        cfg.cookies_file = blank_to_none(&self.cookies_file).map(PathBuf::from);
        cfg.download_dir = blank_to_none(&self.download_dir).map(PathBuf::from);
        cfg.local.include_download_dir = Some(self.local_include_download_dir);
        set_first_local_root(cfg, &self.local_music_root, self.local_music_root_recursive);
        cfg.search = self.search.clone().normalized();
        cfg.autoplay_on_start = Some(self.autoplay_on_start);
        cfg.enqueue_next = Some(self.enqueue_next);
        cfg.speed = Some(self.speed);
        cfg.seek_seconds = Some(self.seek_seconds);
        cfg.gapless = Some(self.gapless);
        cfg.streaming.skip_non_music = Some(self.skip_non_music);
        cfg.audio.mpv.output = blank_to_none(&self.audio_mpv_output);
        cfg.audio.mpv.device = blank_to_none(&self.audio_mpv_device);
        cfg.audio.mpv.cache_forward = blank_to_none(&self.audio_mpv_cache_forward)
            .unwrap_or_else(|| MPV_CACHE_FORWARD_DEFAULT.to_owned());
        cfg.audio.mpv.cache_back = blank_to_none(&self.audio_mpv_cache_back)
            .unwrap_or_else(|| MPV_CACHE_BACK_DEFAULT.to_owned());
        cfg.autoplay_streaming = Some(self.autoplay_streaming);
        cfg.streaming.mode = self.streaming_mode;
        cfg.streaming.ai.enabled = false;
        cfg.eq_preset = self.eq_preset;
        // Store the explicit band array only when it diverges from the preset's gains, so
        // a plain preset choice stays compact in config.json.
        cfg.eq_bands = if self.eq_bands == self.eq_preset.gains() {
            None
        } else {
            Some(self.eq_bands)
        };
        cfg.normalize = Some(self.normalize);
        cfg.ai_enabled = Some(self.ai_enabled);
    }
}

fn display_path(path: &Path) -> String {
    if let Some(user_dirs) = directories::UserDirs::new()
        && let Ok(stripped) = path.strip_prefix(user_dirs.home_dir())
    {
        let mut shortened = PathBuf::from("~");
        shortened.push(stripped);
        return shortened.display().to_string();
    }
    path.display().to_string()
}

/// The whole settings-screen state, boxed in `App` so it costs nothing when closed.
#[derive(Clone)]
pub struct SettingsState {
    pub row: usize,
    pub draft: SettingsDraft,
    /// Whether the focused text field is in character-entry mode.
    pub editing_text: bool,
    /// Caret within whichever draft string backs the focused text field.
    pub text_cursor: TextCursor,
}

impl SettingsState {
    /// Every field in display order; see [`sections`].
    pub fn fields(&self) -> Vec<Field> {
        fields()
    }

    /// The field the cursor is on. `saturating_sub` matches the view's row clamp; `get`
    /// keeps this panic-free even for an empty list.
    pub fn current_field(&self) -> Option<Field> {
        let fields = self.fields();
        fields
            .get(self.row.min(fields.len().saturating_sub(1)))
            .copied()
    }
}

pub(crate) fn toggle_str(on: bool) -> String {
    if on {
        "[x]".to_owned()
    } else {
        "[ ]".to_owned()
    }
}

fn audio_optional_display(value: &str) -> String {
    blank_to_none(value).unwrap_or_else(|| "auto".to_owned())
}

fn cache_display(value: &str, fallback: &str) -> String {
    blank_to_none(value).unwrap_or_else(|| fallback.to_owned())
}

pub(crate) fn blank_to_none(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_owned())
    }
}

pub(crate) fn set_first_local_root(cfg: &mut Config, path: &str, recursive: bool) {
    let next = blank_to_none(path).map(|path| LocalRootConfig {
        path: PathBuf::from(path),
        enabled: Some(true),
        recursive: Some(recursive),
    });
    match (next, cfg.local.roots.is_empty()) {
        (Some(root), true) => cfg.local.roots.push(root),
        (Some(root), false) => cfg.local.roots[0] = root,
        (None, false) => {
            cfg.local.roots.remove(0);
        }
        (None, true) => {}
    }
}

// Band gain limits + clamp live in `eq`; speed/seek clamps live in `config`. Each is the
// single source the TUI controls apply. Re-exported so
// existing `settings::clamp_band` / `settings::clamp_speed` / `settings::clamp_seek_seconds`
// call sites keep resolving.
pub use crate::config::{clamp_seek_seconds, clamp_speed};
pub use crate::eq::{BAND_GAIN_MAX, BAND_GAIN_MIN, clamp_band};

#[cfg(test)]
mod tests;
