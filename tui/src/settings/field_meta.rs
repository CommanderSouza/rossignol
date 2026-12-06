//! Per-[`Field`] metadata: widget kind, display label, secrecy.

use super::{Field, FieldKind, freq_label};

impl Field {
    pub fn kind(self) -> FieldKind {
        match self {
            Field::CookiesFile
            | Field::DownloadDir
            | Field::LocalMusicRoot
            | Field::AudioMpvOutput
            | Field::AudioMpvDevice
            | Field::AudioMpvCacheForward
            | Field::AudioMpvCacheBack => FieldKind::Text,
            Field::Mouse
            | Field::AlbumArt
            | Field::LocalIncludeDownloadDir
            | Field::LocalMusicRootRecursive
            | Field::AutoplayOnStart
            | Field::EnqueueNext
            | Field::SearchYoutube
            | Field::SearchRadioBrowser
            | Field::MouseWheelVolume
            | Field::Gapless
            | Field::MediaControls
            | Field::SkipNonMusic
            | Field::AutoplayStreaming
            | Field::Normalize
            | Field::AiEnabled => FieldKind::Toggle,
            Field::StreamingSource
            | Field::EqPreset
            | Field::AudioBackend
            | Field::LongFormSeekOptimization
            | Field::AlbumArtQuality
            | Field::StreamingMode => FieldKind::Select,
            Field::Speed
            | Field::SeekInterval
            | Field::LocalCrossfade
            | Field::Band(_) => FieldKind::Slider,
            Field::DjAiSignIn
            | Field::About
            | Field::ResetKeybindings
            | Field::ResetAll
            | Field::AudioOutput => FieldKind::Button,
        }
    }

    pub fn label(self) -> String {
        match self {
            Field::StreamingSource => "Streaming source".to_owned(),
            Field::SearchYoutube => "YouTube".to_owned(),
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
            Field::DjAiSignIn => "Sign in".to_owned(),
        }
    }
}
