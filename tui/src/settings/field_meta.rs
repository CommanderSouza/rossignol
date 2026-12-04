//! Per-[`Field`] metadata: widget kind, animation-flag mapping, display label, secrecy.

use crate::config::AnimationsConfig;

use super::{Field, FieldKind, freq_label};

impl Field {
    pub fn kind(self) -> FieldKind {
        match self {
            Field::Atlas(field) => field.kind(),
            Field::CookiesFile
            | Field::DownloadDir
            | Field::LocalMusicRoot
            | Field::AudioMpvOutput
            | Field::AudioMpvDevice
            | Field::AudioMpvCacheForward
            | Field::AudioMpvCacheBack
            | Field::AudiusAppName
            | Field::JamendoClientId
            | Field::ListenBrainzToken
            | Field::SpotifyClientId
            | Field::SpotifyRedirectPort
            | Field::ThemeColor(_) => FieldKind::Text,
            Field::BeginnerMode
            | Field::Mouse
            | Field::AlbumArt
            | Field::LocalIncludeDownloadDir
            | Field::LocalMusicRootRecursive
            | Field::AutoplayOnStart
            | Field::EnqueueNext
            | Field::SearchYoutube
            | Field::SearchSoundCloud
            | Field::SearchAudius
            | Field::SearchJamendo
            | Field::SearchInternetArchive
            | Field::SearchRadioBrowser
            | Field::MouseWheelVolume
            | Field::Gapless
            | Field::MediaControls
            | Field::AutoContinueVideos
            | Field::SkipNonMusic
            | Field::UpdateCheck
            | Field::AutoplayStreaming
            | Field::Normalize
            | Field::AiEnabled
            | Field::BackgroundNone
            | Field::AnimPauseUnfocused
            | Field::AnimMaster
            | Field::AnimTitle
            | Field::AnimHeart
            | Field::AnimSeekbar
            | Field::AnimSpinner
            | Field::AnimEqBars
            | Field::AnimControls
            | Field::AnimBorder
            | Field::AnimTrackIntro
            | Field::AnimLyrics
            | Field::AnimToast
            | Field::AnimVolumeFlash
            | Field::AnimLikeBurst
            | Field::AnimSeekFlash
            | Field::AnimSelection
            | Field::AnimStagger
            | Field::AnimCaret
            | Field::AnimTabs
            | Field::AnimPopupFade
            | Field::AnimActivity
            | Field::AnimAboutFx
            | Field::AnimPauseFlash
            | Field::AnimErrorShake
            | Field::AnimTimeGlow
            | Field::AnimProgressSparkle
            | Field::AnimBorderChase
            | Field::AnimVisualizer
            | Field::LastfmEnabled
            | Field::LastfmLoveSync
            | Field::ListenBrainzEnabled
            | Field::ScrobbleLocalFiles => FieldKind::Toggle,
            Field::Language
            | Field::StreamingSource
            | Field::EqPreset
            | Field::AiProvider
            | Field::ThemePreset
            | Field::AudioBackend
            | Field::LongFormSeekOptimization
            | Field::VideoLayout
            | Field::AlbumArtQuality
            | Field::SpotifyImportMode
            | Field::StreamingMode => FieldKind::Select,
            Field::Speed
            | Field::SeekInterval
            | Field::LocalCrossfade
            | Field::Band(_)
            | Field::AnimFps => FieldKind::Slider,
            Field::ExportPersonalData
            | Field::DjAiSignIn
            | Field::About
            | Field::ResetKeybindings
            | Field::ResetAll
            | Field::RadioRecording
            | Field::AudioOutput
            | Field::LastfmConnect
            | Field::SpotifyConnect
            | Field::SpotifyImport => FieldKind::Button,
        }
    }

    /// For an animation toggle field, a mutable handle to its flag inside an
    /// [`AnimationsConfig`]; `None` for any non-animation field. This single mapping is the
    /// source of truth used for both rendering the checkbox and flipping it on input — so the
    /// 41 toggles (master + 40 effects) never drift out of sync across the display / toggle /
    /// persist paths.
    pub(crate) fn anim_flag(self, a: &mut AnimationsConfig) -> Option<&mut bool> {
        Some(match self {
            Field::AnimMaster => &mut a.master,
            Field::AnimTitle => &mut a.title,
            Field::AnimHeart => &mut a.heart,
            Field::AnimSeekbar => &mut a.seekbar,
            Field::AnimSpinner => &mut a.spinner,
            Field::AnimEqBars => &mut a.eq_bars,
            Field::AnimControls => &mut a.controls,
            Field::AnimBorder => &mut a.border,
            Field::AnimTrackIntro => &mut a.track_intro,
            Field::AnimLyrics => &mut a.lyrics,
            Field::AnimToast => &mut a.toast,
            Field::AnimVolumeFlash => &mut a.volume_flash,
            Field::AnimLikeBurst => &mut a.like_burst,
            Field::AnimSeekFlash => &mut a.seek_flash,
            Field::AnimSelection => &mut a.selection,
            Field::AnimStagger => &mut a.stagger,
            Field::AnimCaret => &mut a.caret,
            Field::AnimTabs => &mut a.tabs,
            Field::AnimPopupFade => &mut a.popup_fade,
            Field::AnimActivity => &mut a.activity,
            Field::AnimAboutFx => &mut a.about_fx,
            Field::AnimPauseFlash => &mut a.pause_flash,
            Field::AnimErrorShake => &mut a.error_shake,
            Field::AnimTimeGlow => &mut a.time_glow,
            Field::AnimProgressSparkle => &mut a.progress_sparkle,
            Field::AnimBorderChase => &mut a.border_chase,
            Field::AnimVisualizer => &mut a.visualizer,
            _ => return None,
        })
    }

    pub fn label(self) -> String {
        match self {
            Field::Atlas(field) => field.label(),
            Field::BeginnerMode => "Beginner Mode".to_owned(),
            Field::Language => "Language".to_owned(),
            Field::StreamingSource => "Streaming source".to_owned(),
            Field::SearchYoutube => "YouTube".to_owned(),
            Field::SearchSoundCloud => "SoundCloud".to_owned(),
            Field::SearchAudius => "Audius".to_owned(),
            Field::AudiusAppName => "Audius app name".to_owned(),
            Field::SearchJamendo => "Jamendo".to_owned(),
            Field::JamendoClientId => "Jamendo client_id".to_owned(),
            Field::SearchInternetArchive => "Internet Archive".to_owned(),
            Field::SearchRadioBrowser => "Radio Browser".to_owned(),
            Field::CookiesFile => "Cookies file".to_owned(),
            Field::DownloadDir => "Download dir".to_owned(),
            Field::LocalIncludeDownloadDir => "Include downloads".to_owned(),
            Field::LocalMusicRoot => "Music folder".to_owned(),
            Field::LocalMusicRootRecursive => "Scan subfolders".to_owned(),
            Field::Mouse => "Mouse (next launch)".to_owned(),
            Field::AlbumArt => "Album art".to_owned(),
            Field::AlbumArtQuality => "Album art quality".to_owned(),
            Field::AutoplayOnStart => "Autoplay on launch".to_owned(),
            Field::EnqueueNext => "Enqueue as next".to_owned(),
            Field::UpdateCheck => "Check for updates".to_owned(),
            Field::ExportPersonalData => "Export personal data".to_owned(),
            Field::ResetKeybindings => "Reset keybindings".to_owned(),
            Field::ResetAll => "Reset all settings".to_owned(),
            Field::About => "About Rossignol".to_owned(),
            Field::Speed => "Playback speed".to_owned(),
            Field::SeekInterval => "Seek interval".to_owned(),
            Field::LocalCrossfade => "Local crossfade".to_owned(),
            Field::MouseWheelVolume => "Wheel volume".to_owned(),
            Field::Gapless => "Gapless (next launch)".to_owned(),
            Field::MediaControls => "OS media controls".to_owned(),
            Field::SkipNonMusic => "Skip non-music segments".to_owned(),
            Field::AutoContinueVideos => "Continue video window".to_owned(),
            Field::VideoLayout => "Video window".to_owned(),
            Field::RadioRecording => "Radio recording".to_owned(),
            Field::AudioBackend => "Backend (mpv)".to_owned(),
            Field::AudioOutput => "Audio output".to_owned(),
            Field::AudioMpvOutput => "mpv output (next launch)".to_owned(),
            Field::AudioMpvDevice => "mpv device (next launch)".to_owned(),
            Field::LongFormSeekOptimization => "Long-form seek".to_owned(),
            Field::AudioMpvCacheForward => "Cache forward (next launch)".to_owned(),
            Field::AudioMpvCacheBack => "Cache back (next launch)".to_owned(),
            Field::AutoplayStreaming => "Autoplay".to_owned(),
            Field::StreamingMode => "Curating style".to_owned(),
            Field::EqPreset => "Preset".to_owned(),
            Field::Band(i) => format!("{:>5}", freq_label(i)),
            Field::Normalize => "Normalize (loudness)".to_owned(),
            Field::AiEnabled => "DJAI chat".to_owned(),
            Field::AiProvider => "Provider".to_owned(),
            Field::DjAiSignIn => "Sign in".to_owned(),
            Field::ThemePreset => "Preset".to_owned(),
            Field::BackgroundNone => "Background: None".to_owned(),
            Field::ThemeColor(role) => role.label().to_owned(),
            Field::AnimMaster => "Enable animations".to_owned(),
            Field::AnimFps => "Frame rate".to_owned(),
            Field::AnimPauseUnfocused => "Pause when unfocused".to_owned(),
            Field::AnimTitle => "Title shimmer".to_owned(),
            Field::AnimHeart => "Beating heart".to_owned(),
            Field::AnimSeekbar => "Seekbar glow".to_owned(),
            Field::AnimSpinner => "Now-playing spinner".to_owned(),
            Field::AnimEqBars => "EQ bars".to_owned(),
            Field::AnimControls => "Control pulse".to_owned(),
            Field::AnimBorder => "Breathing border".to_owned(),
            Field::AnimTrackIntro => "Track intro reveal".to_owned(),
            Field::AnimLyrics => "Lyrics glow".to_owned(),
            Field::AnimToast => "Status typewriter".to_owned(),
            Field::AnimVolumeFlash => "Volume flash".to_owned(),
            Field::AnimLikeBurst => "Like heart burst".to_owned(),
            Field::AnimSeekFlash => "Seek ripple".to_owned(),
            Field::AnimSelection => "Selection breathing".to_owned(),
            Field::AnimStagger => "List cascade".to_owned(),
            Field::AnimCaret => "Caret blink".to_owned(),
            Field::AnimTabs => "Tab pop".to_owned(),
            Field::AnimPopupFade => "Popup fade-in".to_owned(),
            Field::AnimActivity => "Activity dots".to_owned(),
            Field::AnimAboutFx => "About sparkles".to_owned(),
            Field::AnimPauseFlash => "Pause light wave".to_owned(),
            Field::AnimErrorShake => "Error shake".to_owned(),
            Field::AnimTimeGlow => "Second-tick glow".to_owned(),
            Field::AnimProgressSparkle => "Playhead sparkles".to_owned(),
            Field::AnimBorderChase => "Border comet".to_owned(),
            Field::AnimVisualizer => "Audio spectrum".to_owned(),
            Field::LastfmEnabled => "Scrobble to Last.fm".to_owned(),
            Field::LastfmConnect => "Last.fm account".to_owned(),
            Field::LastfmLoveSync => "Sync likes as loves".to_owned(),
            Field::ListenBrainzEnabled => "Scrobble to ListenBrainz".to_owned(),
            Field::ListenBrainzToken => "User token".to_owned(),
            Field::ScrobbleLocalFiles => "Scrobble local files".to_owned(),
            Field::SpotifyClientId => "Client ID".to_owned(),
            Field::SpotifyRedirectPort => "Redirect port".to_owned(),
            Field::SpotifyConnect => "Spotify account".to_owned(),
            Field::SpotifyImportMode => "Spotify import mode".to_owned(),
            Field::SpotifyImport => "Import from Spotify…".to_owned(),
        }
    }

    /// Whether the field's value must be hidden when displayed (keys / tokens).
    pub fn is_secret(self) -> bool {
        matches!(self, Field::ListenBrainzToken)
    }
}
