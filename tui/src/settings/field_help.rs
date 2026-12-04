//! Per-[`Field`] help text for the Settings detail line: what the setting does, kept apart from
//! the row's label and value. The match is exhaustive on purpose, so a new field cannot ship
//! without a description.

use super::{AtlasField, Field};

/// Average render cost of an animation toggle, 1 (lightest) to 5 (heaviest). Mirrors the
/// Graphics-tab section order, which is sorted by the same measure.
pub fn anim_cost(field: Field) -> Option<u8> {
    Some(match field {
        Field::AnimErrorShake
        | Field::AnimLikeBurst
        | Field::AnimTrackIntro
        | Field::AnimSeekFlash
        | Field::AnimPauseFlash
        | Field::AnimVolumeFlash
        | Field::AnimToast => 1,
        Field::AnimAboutFx
        | Field::AnimPopupFade
        | Field::AnimTabs
        | Field::AnimStagger
        | Field::AnimActivity
        | Field::AnimCaret
        | Field::AnimSelection => 2,
        Field::AnimTimeGlow
        | Field::AnimHeart
        | Field::AnimSpinner
        | Field::AnimControls
        | Field::AnimEqBars
        | Field::AnimSeekbar
        | Field::AnimProgressSparkle
        | Field::AnimTitle
        | Field::AnimLyrics
        | Field::AnimBorderChase
        | Field::AnimBorder => 3,
        Field::AnimVisualizer => return None,
        _ => return None,
    })
}

impl Field {
    /// One or two sentences on what the setting changes. Shown under the list for the focused
    /// row; the label and value stay on the row itself.
    pub fn description(self) -> &'static str {
        match self {
            Field::Atlas(field) => atlas_description(field),
            Field::BeginnerMode => {
                "Adds plain-language labels and runs the guided tour on the next launch."
            }
            Field::Language => {
                "Language for menus and messages. DJAI's reply language is set separately."
            }
            Field::StreamingSource => "Where autoplay and DJAI look for the next tracks.",
            Field::SearchYoutube
            | Field::SearchSoundCloud
            | Field::SearchAudius
            | Field::SearchJamendo
            | Field::SearchInternetArchive
            | Field::SearchRadioBrowser => "Show this source in the search source list.",
            Field::AudiusAppName => {
                "App name sent with Audius API requests. Leave empty to use yututui."
            }
            Field::JamendoClientId => "Your Jamendo API client_id. Jamendo search needs it.",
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
            Field::UpdateCheck => {
                "Ask GitHub for a newer release at startup. Off means no version check."
            }
            Field::ExportPersonalData => {
                "Save your library, playlists, and preferences as one JSON file. No keys or passwords."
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
            Field::AutoContinueVideos => {
                "Press v on a YouTube track to open its video. This setting only advances an already-open video window."
            }
            Field::VideoLayout => {
                "Where the video window opens. Shift+V switches it while it is open."
            }
            Field::AlbumArtQuality => {
                "Detail level for online album art. Higher loads larger images."
            }
            Field::LocalCrossfade => "Blend the end of one local file into the next.",
            Field::RadioRecording => "Opens radio recording options.",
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
            Field::AiProvider => "Use a signed-in Claude Code or OpenCode (ChatGPT) provider.",
            Field::DjAiSignIn => "Open a terminal to sign in with your selected subscription provider.",
            Field::AutoplayStreaming => "Keep playing similar tracks when the queue runs out.",
            Field::StreamingMode => "Focused stays close to the seed. Discovery explores further.",
            Field::ThemePreset => "A complete color theme. Color edits below apply on top of it.",
            Field::BackgroundNone => "Let the terminal's own background show through.",
            Field::ThemeColor(_) => {
                "Click the swatch for the palette, or press Enter to type #RRGGBB. none is transparent."
            }
            Field::AnimMaster => "Turns interface animations on or off. The audio spectrum has its own switch.",
            Field::AnimFps => "Animation frame rate. Above 30 fps uses noticeably more CPU.",
            Field::AnimPauseUnfocused => {
                "Stop animating while the terminal window is in the background."
            }
            Field::AnimErrorShake
            | Field::AnimLikeBurst
            | Field::AnimTrackIntro
            | Field::AnimSeekFlash
            | Field::AnimPauseFlash
            | Field::AnimVolumeFlash
            | Field::AnimToast => "A short effect that plays once when this event happens.",
            Field::AnimAboutFx
            | Field::AnimPopupFade
            | Field::AnimTabs
            | Field::AnimStagger
            | Field::AnimActivity
            | Field::AnimCaret
            | Field::AnimSelection => {
                "Motion on lists, tabs, popups, and the text cursor across the app."
            }
            Field::AnimTimeGlow
            | Field::AnimHeart
            | Field::AnimSpinner
            | Field::AnimControls
            | Field::AnimEqBars
            | Field::AnimSeekbar
            | Field::AnimProgressSparkle
            | Field::AnimTitle
            | Field::AnimLyrics
            | Field::AnimBorderChase
            | Field::AnimBorder => "Runs on the player while a track plays.",
            Field::AnimVisualizer => "Show a live spectrum of desktop audio on Now Playing (Cava).",
            Field::LastfmEnabled => "Send finished tracks to your Last.fm profile.",
            Field::LastfmConnect => "Sign in through the browser, or disconnect this account.",
            Field::LastfmLoveSync => "Liking a track here also loves it on Last.fm.",
            Field::ListenBrainzEnabled => "Send finished tracks to ListenBrainz.",
            Field::ListenBrainzToken => "Your user token from listenbrainz.org/settings.",
            Field::ScrobbleLocalFiles => "Also scrobble local files that have a title and artist.",
            Field::SpotifyClientId => "Client ID of your own app from developer.spotify.com.",
            Field::SpotifyRedirectPort => {
                "Local port for sign-in. It must match the redirect URI in your Spotify app."
            }
            Field::SpotifyConnect => "Sign in through the browser, or disconnect this account.",
            Field::SpotifyImportMode => {
                "How imported Spotify playlists are written to your Library."
            }
            Field::SpotifyImport => "Pick one of your Spotify playlists to import.",
        }
    }
}

fn atlas_description(field: AtlasField) -> &'static str {
    match field {
        AtlasField::Renderer => {
            "How the globe is drawn. Auto uses Braille dots; ASCII is available explicitly."
        }
        AtlasField::StationLimit => {
            "How many stations to load. More costs more network and cache, not drawing."
        }
        AtlasField::Panel => "The station list beside the globe. Auto shows it on wide terminals.",
        AtlasField::Coast => "Keep spinning briefly after a drag. Needs animations on.",
        AtlasField::Grid => "Draw latitude and longitude lines every 30°.",
        AtlasField::FollowPlaying => "Turn the globe to a station when it starts playing.",
        AtlasField::Autorotate => "Spin slowly while idle. Needs animations on.",
    }
}
