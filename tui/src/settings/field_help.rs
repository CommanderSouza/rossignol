//! Per-[`Field`] help text for the Settings detail line: what the setting does, kept apart from
//! the row's label and value. The match is exhaustive on purpose, so a new field cannot ship
//! without a description.

use super::Field;

impl Field {
    /// One or two sentences on what the setting changes. Shown under the list for the focused
    /// row; the label and value stay on the row itself.
    pub fn description(self) -> &'static str {
        match self {
            Field::StreamingSource => "Where autoplay and DJAI look for the next tracks.",
            Field::SearchYoutube | Field::SearchRadioBrowser => {
                "Show this source in the search source list."
            }
            Field::CookiesFile => {
                "Netscape cookies.txt used for YouTube sign-in. Empty uses the default path."
            }
            Field::DownloadDir => "Folder for downloaded tracks. Empty uses the default folder.",
            Field::LocalIncludeDownloadDir => "Also list the download folder in the local library.",
            Field::LocalMusicRoot => "Your music folder for the local library.",
            Field::LocalMusicRootRecursive => "Scan folders inside the music folder too.",
            Field::Mouse => {
                "Clickable buttons, click-to-seek, and wheel scrolling. Applies after a restart."
            }
            Field::AlbumArt => "Draw album art inside the terminal.",
            Field::About => "Show the version, project links, and credits.",
            Field::AutoplayOnStart => "Resume the last track as soon as the app opens.",
            Field::EnqueueNext => {
                "Added tracks play right after the current one instead of at the end."
            }
            Field::ResetKeybindings => "Restore every hotkey to its default. Asks first.",
            Field::ResetAll => "Restore every setting to its default. Asks first.",
            Field::Speed => "How fast tracks play. 1.0x is normal speed.",
            Field::SeekInterval => "How far one seek key jumps.",
            Field::MouseWheelVolume => "Scroll over the volume control to change volume.",
            Field::Gapless => "No silence between tracks. Applies after a restart.",
            Field::MediaControls => "Show playback in the OS media panel and accept media keys.",
            Field::SkipNonMusic => {
                "Uses SponsorBlock data to skip talk and other non-music parts of YouTube tracks. Sends the first 4 characters of a hash of the video ID to sponsor.ajay.app. Off by default. Applies from the next track."
            }
            Field::AlbumArtQuality => {
                "Detail level for online album art. Higher loads larger images."
            }
            Field::LocalCrossfade => "Blend the end of one local file into the next.",
            Field::AudioBackend => "The audio engine. mpv is the only one available.",
            Field::AudioOutput => "Opens a list of detected speakers and headphones.",
            Field::AudioMpvOutput => "mpv audio output driver. Empty or auto uses mpv's default.",
            Field::AudioMpvDevice => "mpv audio device. Empty or auto uses mpv's default.",
            Field::LongFormSeekOptimization => {
                "Faster seeking in long videos and mixes. Auto is experimental."
            }
            Field::AudioMpvCacheForward => "How much mpv buffers ahead. Applies after a restart.",
            Field::AudioMpvCacheBack => {
                "How much mpv keeps behind the playhead. Applies after a restart."
            }
            Field::EqPreset => {
                "A starting curve for the ten bands below. Moving a band makes it custom."
            }
            Field::Band(_) => "Boost or cut this frequency band.",
            Field::Normalize => "Even out loud and quiet tracks.",
            Field::AiEnabled => "Turns DJAI chat on or off without signing you out.",
            Field::DjAiSignIn => {
                "Open a terminal to sign in with your selected subscription provider."
            }
            Field::AutoplayStreaming => "Keep playing similar tracks when the queue runs out.",
            Field::StreamingMode => "Focused stays close to the seed. Discovery explores further.",
        }
    }
}
