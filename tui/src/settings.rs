//! Settings-screen state: tabs, editable fields, and a draft the user commits on close.
//!
//! The screen edits a [`SettingsDraft`] — a snapshot of the persisted [`Config`] plus the
//! live audio state — without touching `App`'s committed state until the screen closes.
//! Audio-affecting fields (speed, EQ, normalization) are applied to mpv *live* as they
//! change; closing the screen copies the draft into `App` and persists. Rendering lives in
//! [`crate::ui::views::settings`]; key handling in
//! [`crate::app`].

use std::path::{Path, PathBuf};

use crate::ai::AiProvider;
use crate::config::{
    AlbumArtQuality, AnimationsConfig, BeginnerTutorialProgress, Config, LocalRootConfig,
    LongFormSeekOptimization, MPV_CACHE_BACK_DEFAULT, MPV_CACHE_FORWARD_DEFAULT, SpotifyImportMode,
    default_cookies_file, default_download_dir,
};
use crate::eq::{self, EqPreset};
use crate::i18n::Language;
use crate::keymap::{Action, KeyContext, KeyMap};
use crate::mousemap::MouseMap;
use crate::search_source::SearchConfig;
use crate::streaming::StreamingMode;
use crate::theme::{ThemeConfig, ThemeRole};
use crate::util::text_edit::TextCursor;

mod actions;
mod atlas;
pub use atlas::AtlasField;
mod color_picker;
mod display;
mod field_help;
mod field_meta;
mod sections;
pub use field_help::anim_cost;
use sections::{
    accounts_sections, ai_sections, general_sections, graphics_sections, playback_sections,
};
pub mod sync;
pub use actions::{FieldKind, PersonalDataExportStatus};
pub use color_picker::{
    COLOR_PICKER_CHOICE_COUNT, ColorPickerChoice, ColorPickerSelection, ColorPickerState,
    color_picker_choice,
};

#[cfg(test)]
mod spotify_tests;

/// Per-band gain keyboard step (dB) for the EQ sliders. The gain limits and the clamp
/// live in [`crate::eq`] (re-exported below) so band semantics have a single home.
pub const BAND_GAIN_STEP: f64 = 1.0;
/// Playback-speed step for the settings slider (←/→).
pub const SPEED_STEP: f64 = 0.1;
/// Seek-step slider step (seconds) for the Playback tab (←/→).
pub const SEEK_SECONDS_STEP: f64 = 1.0;
/// Animation frame-rate slider step (fps) for the Graphics tab (←/→). Values are clamped to
/// [`crate::config::FPS_MIN`]..=[`crate::config::FPS_MAX`] on change.
pub const ANIM_FPS_STEP: u16 = 5;

/// The settings tabs, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    /// Playback controls + the EQ, shown as two sub-categories (see [`Self::sections`]).
    Playback,
    /// The remappable-keybinding editor (its own render/navigation path).
    Keys,
    /// Theme preset, color roles, and animation toggles grouped by feature and expected cost.
    Graphics,
    Ai,
    /// External accounts: Last.fm / ListenBrainz scrobbling (and later Spotify), as
    /// per-service sub-categories.
    Accounts,
    MusicServer,
    /// Encrypted personal-state sync. This tab has its own render/navigation path.
    Sync,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 7] = [
        SettingsTab::General,
        SettingsTab::Playback,
        SettingsTab::Keys,
        SettingsTab::Graphics,
        SettingsTab::Ai,
        SettingsTab::MusicServer,
        SettingsTab::Sync,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "General",
            SettingsTab::Playback => "Playback",
            SettingsTab::Keys => "Hotkeys",
            SettingsTab::Graphics => "Graphics",
            SettingsTab::Ai => "DJAI",
            SettingsTab::Accounts => "Accounts",
            SettingsTab::MusicServer => "Music Server",
            SettingsTab::Sync => "Sync",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }

    /// The next/previous tab (wraps), for Tab / BackTab.
    pub fn stepped(self, forward: bool) -> Self {
        let n = Self::ALL.len();
        let i = self.index();
        let j = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        Self::ALL[j]
    }

    /// The ordered fields shown under this tab. Merged tabs concatenate their sub-categories'
    /// fields in display order; [`Self::sections`] supplies the headers drawn between them.
    pub fn fields(self) -> Vec<Field> {
        match self {
            SettingsTab::General => vec![
                Field::CookiesFile,
                Field::DownloadDir,
                Field::LocalIncludeDownloadDir,
                Field::LocalMusicRoot,
                Field::LocalMusicRootRecursive,
                Field::Mouse,
                Field::AlbumArt,
                Field::AutoplayOnStart,
                Field::EnqueueNext,
                Field::ExportPersonalData,
                Field::ResetKeybindings,
                Field::ResetAll,
                Field::About,
            ],
            // "Now Playing" controls then the EQ (preset + ten bands + normalize).
            SettingsTab::Playback => {
                let mut f = vec![
                    Field::Speed,
                    Field::SeekInterval,
                    Field::MouseWheelVolume,
                    Field::Gapless,
                    Field::MediaControls,
                    Field::AutoplayStreaming,
                    Field::AutoContinueVideos,
                    Field::SkipNonMusic,
                    Field::VideoLayout,
                    Field::AlbumArtQuality,
                    Field::LocalCrossfade,
                    // Radio-only entry (the recording popup); filtered out by
                    // `SettingsState::fields` when not in radio mode. Keep it last in the
                    // "Now Playing" section so the static count below stays partition-correct.
                    Field::RadioRecording,
                ];
                f.extend(AtlasField::ALL.map(Field::Atlas));
                f.extend([
                    Field::AudioBackend,
                    Field::AudioOutput,
                    Field::LongFormSeekOptimization,
                    Field::EqPreset,
                ]);
                f.extend((0..eq::BANDS).map(Field::Band));
                f.push(Field::Normalize);
                f
            }
            // Theme/colors, then animation groups from low to high average render cost.
            SettingsTab::Graphics => {
                let mut f = vec![Field::ThemePreset, Field::BackgroundNone];
                f.extend(ThemeRole::ALL.iter().copied().map(Field::ThemeColor));
                f.extend([
                    Field::AnimMaster,
                    Field::AnimPauseUnfocused,
                    Field::AnimFps,
                    Field::AnimErrorShake,
                    Field::AnimLikeBurst,
                    Field::AnimTrackIntro,
                    Field::AnimSeekFlash,
                    Field::AnimPauseFlash,
                    Field::AnimVolumeFlash,
                    Field::AnimToast,
                    Field::AnimAboutFx,
                    Field::AnimPopupFade,
                    Field::AnimTabs,
                    Field::AnimStagger,
                    Field::AnimActivity,
                    Field::AnimCaret,
                    Field::AnimSelection,
                    Field::AnimTimeGlow,
                    Field::AnimHeart,
                    Field::AnimSpinner,
                    Field::AnimControls,
                    Field::AnimEqBars,
                    Field::AnimSeekbar,
                    Field::AnimProgressSparkle,
                    Field::AnimTitle,
                    Field::AnimLyrics,
                    Field::AnimBorderChase,
                    Field::AnimBorder,
                    Field::AnimVisualizer,
                ]);
                f
            }
            SettingsTab::Ai => vec![
                Field::AiEnabled,
                Field::AiProvider,
                Field::DjAiSignIn,
                Field::StreamingMode,
            ],
            // Per-service account sections; see `sections` for the headers.
            SettingsTab::Accounts => vec![
                Field::LastfmEnabled,
                Field::LastfmConnect,
                Field::LastfmLoveSync,
                Field::ListenBrainzEnabled,
                Field::ListenBrainzToken,
                Field::SpotifyClientId,
                Field::SpotifyRedirectPort,
                Field::SpotifyConnect,
                Field::SpotifyImportMode,
                Field::SpotifyImport,
                Field::ScrobbleLocalFiles,
            ],
            // The Keys tab is a list of remappable bindings, not `Field`s; it has its own
            // navigation and rendering paths (see `crate::keymap::editable_entries`).
            SettingsTab::Keys | SettingsTab::Sync | SettingsTab::MusicServer => Vec::new(),
        }
    }

    /// Sub-category headers for tabs that group their fields, each as `(title, field_count)`
    /// in field order; the counts partition [`Self::fields`] exactly. An empty result means the
    /// tab renders as a flat list with no headers.
    pub fn sections(self) -> Vec<(&'static str, usize)> {
        match self {
            SettingsTab::General => general_sections(),
            SettingsTab::Playback => playback_sections(),
            SettingsTab::Graphics => graphics_sections(),
            SettingsTab::Accounts => accounts_sections(),
            SettingsTab::Ai => ai_sections(),
            SettingsTab::Keys | SettingsTab::Sync | SettingsTab::MusicServer => Vec::new(),
        }
    }
}

/// One editable setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// Atlas globe rows (Playback tab, radio mode only).
    Atlas(AtlasField),
    // General
    /// Explanatory labels plus the interactive walkthrough on the next writable launch.
    BeginnerMode,
    /// The UI language (English / 한국어), cycled like any other Select field.
    Language,
    /// Default source selected in the search box.
    /// Source used for autoplay/DJAI streaming candidate search.
    StreamingSource,
    SearchYoutube,
    SearchSoundCloud,
    SearchAudius,
    AudiusAppName,
    SearchJamendo,
    JamendoClientId,
    SearchInternetArchive,
    SearchRadioBrowser,
    CookiesFile,
    DownloadDir,
    LocalIncludeDownloadDir,
    LocalMusicRoot,
    LocalMusicRootRecursive,
    Mouse,
    AlbumArt,
    AutoplayOnStart,
    /// Manual "add to queue" inserts immediately after the current track instead of at the end.
    EnqueueNext,
    /// Check GitHub on startup for a newer Rossignol release (the About-card update notice).
    UpdateCheck,
    /// A non-destructive button that exports the portable personal-data snapshot to Downloads.
    ExportPersonalData,
    /// A button (not a value): restores all keybindings to their built-in defaults.
    ResetKeybindings,
    /// A button (not a value): activates "reset every setting to defaults".
    ResetAll,
    About,
    // Playback
    Speed,
    SeekInterval,
    MouseWheelVolume,
    Gapless,
    /// Publish playback to the OS media session (Now Playing / SMTC / MPRIS) and
    /// accept media keys / widget control. Applied live on save.
    MediaControls,
    /// When the `v` video overlay is open, auto-play the next queue track's video at the
    /// end of the current one (TUI only).
    AutoContinueVideos,
    /// Skip SponsorBlock `music_offtopic` segments of YouTube tracks (`streaming.skip_non_music`).
    SkipNonMusic,
    /// Which layout the `v` video overlay opens in by default (Compact / Large / Fullscreen);
    /// a Select field cycled like the others. `Shift+V` still cycles the live window.
    VideoLayout,
    /// Detail level for remote album art rendered inside the terminal.
    AlbumArtQuality,
    /// Crossfade between two local files, off to 3.0s.
    LocalCrossfade,
    /// Opens the radio-recording settings popup. Radio-mode only — hidden outside it by
    /// [`SettingsState::fields`]; lives in the "Now Playing" section.
    RadioRecording,
    /// The selected audio backend. v1 exposes mpv as the only backend.
    AudioBackend,
    /// Opens the automatically populated local audio-output picker.
    AudioOutput,
    // Kept as internal draft/edit compatibility fields; no longer rendered as raw rows.
    AudioMpvOutput,
    AudioMpvDevice,
    /// Managed long-form seek policy. Auto remains explicitly experimental.
    LongFormSeekOptimization,
    /// Hidden legacy advanced fields retained for config and old remote compatibility.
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
    AiProvider,
    DjAiSignIn,
    AutoplayStreaming,
    /// Who curates the autoplay stream: YouTube-native local engine, or DJAI's AI rerank.
    /// The streaming station's adventurousness (Focused / Balanced / Discovery).
    StreamingMode,
    // Theme
    ThemePreset,
    /// Toggle the background to "no color" (transparent), letting the terminal show through.
    BackgroundNone,
    ThemeColor(ThemeRole),
    // Animations — `AnimMaster` is the global enable and `AnimFps` is the frame-rate slider; the
    // rest are per-effect on/off toggles, each mapping to a flag in [`AnimationsConfig`] via
    // `anim_flag`. `AnimFps` is the one non-toggle here (a `Slider`), so it is excluded from
    // `anim_flag` and handled on its own in `kind`/`value_display`/`settings_change`.
    AnimMaster,
    AnimFps,
    /// Behaviour knob (a toggle): pause the animation tick while the terminal is unfocused.
    /// Maps to `AnimationsConfig::pause_unfocused`, handled explicitly (not via `anim_flag`,
    /// which is for visual effects only).
    AnimPauseUnfocused,
    AnimTitle,
    AnimHeart,
    AnimSeekbar,
    AnimSpinner,
    AnimEqBars,
    AnimControls,
    AnimBorder,
    // Player one-shots (event feedback).
    AnimTrackIntro,
    AnimLyrics,
    AnimToast,
    AnimVolumeFlash,
    AnimLikeBurst,
    AnimSeekFlash,
    AnimPauseFlash,
    AnimErrorShake,
    // UI-wide effects (Search / Library / Settings / DJAI / popups).
    AnimSelection,
    AnimStagger,
    AnimCaret,
    AnimTabs,
    AnimPopupFade,
    AnimActivity,
    AnimAboutFx,
    // Second-wave Now Playing element effects.
    AnimTimeGlow,
    AnimProgressSparkle,
    AnimBorderChase,
    // Audio spectrum.
    AnimVisualizer,
    // Accounts
    /// Scrobble to Last.fm (kept separate from connecting, so the session survives an off).
    LastfmEnabled,
    /// A button: starts the browser authorization flow, or disconnects when connected.
    LastfmConnect,
    /// Mirror in-app like/unlike to Last.fm love/unlove.
    LastfmLoveSync,
    ListenBrainzEnabled,
    /// The user token from listenbrainz.org/settings (masked like the API key).
    ListenBrainzToken,
    /// Scrobble local files too (when they carry title + artist metadata).
    ScrobbleLocalFiles,
    /// The user's own Spotify app Client ID (a public identifier, not a secret).
    SpotifyClientId,
    /// Loopback port — must match the app's registered redirect URI.
    SpotifyRedirectPort,
    /// A button: run the PKCE browser flow, or disconnect when connected.
    SpotifyConnect,
    /// How TUI Spotify imports write local Library playlists.
    SpotifyImportMode,
    /// A button: list Spotify playlists and import the picked one.
    SpotifyImport,
}

/// Settings actions that require an explicit confirmation before mutating state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsConfirm {
    ResetKeybindings,
    ResetAll,
    LastfmDisconnect,
    SpotifyDisconnect,
}

impl SettingsConfirm {
    pub fn title(self) -> &'static str {
        match self {
            SettingsConfirm::ResetKeybindings => " Confirm reset keybindings ",
            SettingsConfirm::ResetAll => " Confirm reset all settings ",
            SettingsConfirm::LastfmDisconnect => " Confirm Last.fm disconnect ",
            SettingsConfirm::SpotifyDisconnect => " Confirm Spotify disconnect ",
        }
    }

    pub fn prompt(self) -> &'static str {
        match self {
            SettingsConfirm::ResetKeybindings => "Reset every keybinding to default?",
            SettingsConfirm::ResetAll => "Restore every setting to its default?",
            SettingsConfirm::LastfmDisconnect => "Disconnect Last.fm?",
            SettingsConfirm::SpotifyDisconnect => "Disconnect Spotify?",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            SettingsConfirm::ResetKeybindings => {
                "The edited keymap will be replaced in this settings draft."
            }
            SettingsConfirm::ResetAll => "Includes keybindings and theme.",
            SettingsConfirm::LastfmDisconnect => {
                "Scrobbling stops; queued scrobbles are kept until you reconnect."
            }
            SettingsConfirm::SpotifyDisconnect => {
                "Removes the saved token; the Client ID stays configured."
            }
        }
    }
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
// No `Debug`: legacy account details can be sensitive.
#[derive(Clone)]
pub struct SettingsDraft {
    pub beginner_mode: bool,
    /// Internal save intent: re-enabling Beginner Mode and Reset All restart the walkthrough at
    /// Welcome on the next launch. This is projected into `Config`, but is not itself persisted.
    pub restart_beginner_tutorial: bool,
    pub cookies_file: String,
    pub download_dir: String,
    pub local_include_download_dir: bool,
    pub local_music_root: String,
    pub local_music_root_recursive: bool,
    pub search: SearchConfig,
    pub mouse: bool,
    pub album_art: bool,
    pub album_art_quality: AlbumArtQuality,
    pub autoplay_on_start: bool,
    pub enqueue_next: bool,
    /// Whether the startup app-update check runs (the About-card update notice).
    pub update_check_enabled: bool,
    pub atlas: crate::config::AtlasConfig,
    pub speed: f64,
    /// Seek step (seconds) for the seek-back/-forward keys.
    pub seek_seconds: f64,
    /// Local-file crossfade length.
    pub local_crossfade: crate::crossfade::LocalCrossfade,
    /// Whether wheel events over the player volume cluster nudge volume.
    pub mouse_wheel_volume: bool,
    pub gapless: bool,
    /// Publish playback to the OS media session (Now Playing / SMTC / MPRIS).
    pub media_controls: bool,
    /// The video overlay auto-continues into the next queue track's video on EOF.
    pub auto_continue_videos: bool,
    /// Skip non-music segments of YouTube tracks using SponsorBlock data.
    pub skip_non_music: bool,
    /// Which layout the `v` video overlay opens in by default.
    pub video_layout: crate::config::VideoOverlay,
    pub audio_backend: crate::config::AudioBackend,
    pub audio_mpv_output: String,
    pub audio_mpv_device: String,
    pub long_form_seek_optimization: LongFormSeekOptimization,
    pub audio_mpv_cache_forward: String,
    pub audio_mpv_cache_back: String,
    pub autoplay_streaming: bool,
    /// Who curates the autoplay stream (YT Native vs DJAI); persists to `streaming.ai.enabled`.
    /// The streaming station's adventurousness (drives MMR λ, sampling temperature, artist spacing).
    pub streaming_mode: StreamingMode,
    pub eq_preset: EqPreset,
    pub eq_bands: [f64; eq::BANDS],
    pub normalize: bool,
    pub ai_provider: AiProvider,
    /// Whether the DJAI assistant is enabled. Lets the user keep the key saved but turn DJAI off.
    pub ai_enabled: bool,
    /// Whether CJK track names should be shown as Latin-script display overlays.
    /// The language DJAI replies in, independent of `language`. Holds the *raw* choice
    /// (including `Auto`); retro's English override is applied at read time in
    /// [`Config::effective_dj_ai_language`], so toggling retro never discards the pick.
    /// Color theme preset plus role overrides.
    pub theme: ThemeConfig,
    /// Linux basic TTY compatibility: English UI + Retro theme + ASCII-safe rendering.
    /// UI language. Applied live (via [`crate::i18n::set_language`]) as the user cycles the
    /// dropdown, and persisted on close.
    pub language: Language,
    /// Player-view animation toggles (the Animations tab). Edited in place; the whole struct
    /// is copied into `Config` on save. See [`AnimationsConfig`].
    pub animations: AnimationsConfig,
    pub lastfm_enabled: bool,
    pub lastfm_love_sync: bool,
    /// The stored session key; not edited directly (the Connect flow / disconnect set it),
    /// carried in the draft so closing the screen round-trips it via `apply_to`.
    pub lastfm_session_key: String,
    /// Display-only: whose account the session belongs to (set by the Connect flow).
    pub lastfm_username: String,
    pub listenbrainz_enabled: bool,
    /// The ListenBrainz user token (masked like the API key).
    pub listenbrainz_token: String,
    pub scrobble_local_files: bool,
    pub spotify_client_id: String,
    /// Edited as text; validated + parsed on apply.
    pub spotify_redirect_port: String,
    /// Spotify playlist import mode for the TUI picker.
    pub spotify_import_mode: SpotifyImportMode,
    /// Display-only: whether a saved token exists (checked when the screen opens) /
    /// the display name once a connect flow completes this session.
    pub spotify_connected: bool,
    /// A saved token exists but the connection is *orphaned*: config lost the Client
    /// ID (e.g. an older reset) or it no longer matches the token's. The row then
    /// offers a one-press browser reconnect instead of disconnect.
    pub spotify_stale: bool,
    pub spotify_username: String,
    /// Recording mode (Off / Decide / Save all); the `RadioRecording` button summarizes it.
    pub recording_mode: crate::recorder::RecordingMode,
    pub recording_min_seconds: u32,
    pub recording_max_seconds: u32,
    /// Recordings folder ("" = the default). Edited inside the recording popup, not as a
    /// top-level text field — so the Playback tab stays at one radio item.
    pub recording_dir: String,
    pub recording_past_tracks: usize,
    pub recording_notify: bool,
}

impl SettingsDraft {
    /// The raw buffer backing a text field, for the view's caret/masking math (so a secret
    /// field is masked by *its own* length rather than a hardcoded one). `None` for
    /// non-text fields. Mirrors the editable routing in `App::settings_text_buf`.
    pub fn text_value(&self, field: Field) -> Option<&str> {
        match field {
            Field::CookiesFile => Some(&self.cookies_file),
            Field::DownloadDir => Some(&self.download_dir),
            Field::LocalMusicRoot => Some(&self.local_music_root),
            Field::AudioMpvOutput => Some(&self.audio_mpv_output),
            Field::AudioMpvDevice => Some(&self.audio_mpv_device),
            Field::AudioMpvCacheForward => Some(&self.audio_mpv_cache_forward),
            Field::AudioMpvCacheBack => Some(&self.audio_mpv_cache_back),
            Field::AudiusAppName => self.search.audius_app_name.as_deref(),
            Field::JamendoClientId => self.search.jamendo_client_id.as_deref(),
            Field::ListenBrainzToken => Some(&self.listenbrainz_token),
            Field::SpotifyClientId => Some(&self.spotify_client_id),
            Field::SpotifyRedirectPort => Some(&self.spotify_redirect_port),
            Field::ThemeColor(role) => self
                .theme
                .active_overrides()
                .get(role.id())
                .map(String::as_str),
            _ => None,
        }
    }

    /// Merge the draft's persisted fields into `cfg` (called on save). Live audio fields
    /// are also written so they survive a restart.
    pub fn apply_to(&self, cfg: &mut Config) {
        cfg.beginner_mode = self.beginner_mode;
        if self.beginner_mode && self.restart_beginner_tutorial {
            cfg.beginner_tutorial = BeginnerTutorialProgress::start();
        }
        cfg.cookies_file = blank_to_none(&self.cookies_file).map(PathBuf::from);
        cfg.download_dir = blank_to_none(&self.download_dir).map(PathBuf::from);
        cfg.local.include_download_dir = Some(self.local_include_download_dir);
        set_first_local_root(cfg, &self.local_music_root, self.local_music_root_recursive);
        cfg.search = self.search.clone().normalized();
        cfg.mouse = Some(self.mouse);
        cfg.album_art = Some(self.album_art);
        cfg.album_art_quality = self.album_art_quality;
        cfg.atlas = self.atlas.clone();
        cfg.autoplay_on_start = Some(self.autoplay_on_start);
        cfg.enqueue_next = Some(self.enqueue_next);
        cfg.speed = Some(self.speed);
        cfg.seek_seconds = Some(self.seek_seconds);
        cfg.local_crossfade_secs = Some(self.local_crossfade.as_secs_f64());
        cfg.mouse_wheel_volume = Some(self.mouse_wheel_volume);
        cfg.gapless = Some(self.gapless);
        cfg.update_check_enabled = self.update_check_enabled;
        cfg.media_controls = Some(self.media_controls);
        cfg.auto_continue_videos = Some(self.auto_continue_videos);
        cfg.streaming.skip_non_music = Some(self.skip_non_music);
        cfg.video_layout = self.video_layout;
        cfg.audio.backend = self.audio_backend;
        cfg.audio.mpv.output = blank_to_none(&self.audio_mpv_output);
        cfg.audio.mpv.device = blank_to_none(&self.audio_mpv_device);
        cfg.audio.mpv.long_form_seek_optimization = self.long_form_seek_optimization;
        cfg.audio.mpv.cache_forward = blank_to_none(&self.audio_mpv_cache_forward)
            .unwrap_or_else(|| MPV_CACHE_FORWARD_DEFAULT.to_owned());
        cfg.audio.mpv.cache_back = blank_to_none(&self.audio_mpv_cache_back)
            .unwrap_or_else(|| MPV_CACHE_BACK_DEFAULT.to_owned());
        cfg.audio.mpv.mark_cache_defaults_current();
        // Radio recording. Keep max strictly above min so the two sliders can't invert.
        cfg.recording.mode = self.recording_mode;
        cfg.recording.min_duration_secs = self.recording_min_seconds;
        cfg.recording.max_duration_secs = self
            .recording_max_seconds
            .max(self.recording_min_seconds + 1);
        cfg.recording.track_directory =
            blank_to_none(&self.recording_dir).map(std::path::PathBuf::from);
        cfg.recording.past_tracks_count = self.recording_past_tracks;
        cfg.recording.notify = self.recording_notify;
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
        cfg.ai_provider = self.ai_provider;
        cfg.ai_enabled = Some(self.ai_enabled);
        cfg.theme = self.theme.normalized();
        cfg.language = self.language;
        cfg.animations = self.animations;
        cfg.scrobble.lastfm.enabled = Some(self.lastfm_enabled);
        cfg.scrobble.lastfm.love_sync = Some(self.lastfm_love_sync);
        cfg.scrobble.lastfm.session_key = blank_to_none(&self.lastfm_session_key);
        cfg.scrobble.lastfm.username = blank_to_none(&self.lastfm_username);
        cfg.scrobble.listenbrainz.enabled = Some(self.listenbrainz_enabled);
        cfg.scrobble.listenbrainz.token = blank_to_none(&self.listenbrainz_token);
        cfg.scrobble.local_files = Some(self.scrobble_local_files);
        cfg.spotify.client_id = blank_to_none(&self.spotify_client_id);
        // Invalid port text falls back to the default rather than persisting garbage.
        cfg.spotify.redirect_port = self.spotify_redirect_port.trim().parse::<u16>().ok();
        cfg.spotify.import_mode = self.spotify_import_mode;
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
// No `Debug`: carries `secret_restore` (a captured copy of the API key) and the `draft` above,
// so it must not be `{:?}`-printable.
#[derive(Clone)]
pub struct SettingsState {
    pub tab: SettingsTab,
    pub row: usize,
    pub draft: SettingsDraft,
    /// Whether the focused text field is in character-entry mode.
    pub editing_text: bool,
    /// Caret within whichever draft string backs the focused text field.
    pub text_cursor: TextCursor,
    /// Open color picker for the focused theme role. Owned here (rather than the global overlay
    /// mask) so closing Settings always drops it and does not consume an album-art mask bit.
    pub color_picker: Option<ColorPickerState>,
    /// The masked secret's value captured when its editor opened. The buffer is cleared
    /// on edit-start (blind-paste of a whole new key), so this lets a commit that typed
    /// nothing restore the prior key instead of wiping it. `None` outside a secret edit.
    pub secret_restore: Option<String>,
    /// A working copy of the keymap edited on the Keys tab; committed to `App.keymap` and
    /// persisted when settings closes.
    pub keymap: KeyMap,
    /// Working copy of the safe mouse gesture presets edited after the keyboard rows.
    pub mousemap: MouseMap,
    /// The binding being rebound (Keys tab), while waiting to capture its new key.
    pub capturing: Option<(KeyContext, Action)>,
    /// Open Settings dropdown for the Spotify import mode. Holds the highlighted option index.
    pub spotify_import_mode_dropdown: Option<usize>,
    /// Progress/result for the non-destructive personal-data export button.
    pub personal_data_export: PersonalDataExportStatus,
    /// Whether the user was in a radio context when Settings opened — dedicated Radio mode OR
    /// a radio station currently loaded/playing. Gates the radio-only `RadioRecording` item's
    /// visibility. Captured once at open (neither input can change while Settings is open), so
    /// it never goes stale mid-session.
    pub radio_mode: bool,
}

impl SettingsState {
    /// The current tab's fields after applying draft/mode-dependent visibility rules.
    pub fn fields(&self) -> Vec<Field> {
        let mut fields = self.tab.fields();
        if self.tab == SettingsTab::Playback && !self.radio_mode {
            fields.retain(|field| !matches!(field, Field::RadioRecording | Field::Atlas(_)));
        }
        fields
    }

    /// Section headers whose counts partition [`Self::fields`] exactly, after applying the
    /// same visibility rules. `render_fields` and the mouse scroll-length math walk these in
    /// lockstep with `fields()`, so both MUST go through this (not `self.tab.sections()`) — a
    /// hidden field otherwise desyncs the counts and `fields[i]` panics. This also fixes the
    /// pre-existing Ai+retro desync (Assistant count) for free.
    pub fn sections(&self) -> Vec<(&'static str, usize)> {
        let mut sections = self.tab.sections();
        match self.tab {
            // `RadioRecording` lives in "Now Playing" (section 0); hidden outside radio mode.
            SettingsTab::Playback if !self.radio_mode => {
                if let Some((_, n)) = sections.first_mut() {
                    *n = n.saturating_sub(1 + AtlasField::ALL.len());
                }
            }
            SettingsTab::General
            | SettingsTab::Playback
            | SettingsTab::Keys
            | SettingsTab::Graphics
            | SettingsTab::Ai
            | SettingsTab::Accounts
            | SettingsTab::Sync | SettingsTab::MusicServer => {}
        }
        sections
    }

    /// The field the cursor is on, or `None` when the tab has no `Field`s (Keys and Sync use
    /// dedicated presentation paths). `saturating_sub` matches the view's row clamp; `get`
    /// keeps this panic-free even for an empty tab, so callers reached on any tab (e.g. the
    /// per-keystroke "is this a color row?" check) stay sound.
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
// single source both the TUI controls and the headless daemon apply. Re-exported so
// existing `settings::clamp_band` / `settings::clamp_speed` / `settings::clamp_seek_seconds`
// call sites keep resolving.
pub use crate::config::{clamp_seek_seconds, clamp_speed};
pub use crate::eq::{BAND_GAIN_MAX, BAND_GAIN_MIN, clamp_band};

#[cfg(test)]
mod tests;
