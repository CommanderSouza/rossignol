/// A semantic command, decoupled from the physical key that triggers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    // Player transport / playback.
    TogglePause,
    SeekBack,
    SeekForward,
    VolUp,
    VolDown,
    ToggleMute,
    NextTrack,
    PrevTrack,
    Favorite,
    CycleRating,
    OpenLibrary,
    OpenQueue,
    ToggleLyrics,
    LyricsDelayEarlier,
    LyricsDelayLater,
    Download,
    /// Download every song in the current list/playlist at once (deduped), distinct from the
    /// single-track `Download`.
    DownloadAll,
    AcceptAllImportReview,
    ToggleShuffle,
    CycleRepeat,
    CycleEq,
    ToggleNormalize,
    SpeedUp,
    SpeedDown,
    /// Open the sleep-timer popup (set minutes or turn the timer off).
    SleepTimer,
    /// Jump to the previous/next chapter of the current long-form track.
    ChapterPrev,
    ChapterNext,
    /// Cycle (Off → A → A–B → Off) or clear the track-scoped A–B loop.
    AbLoopCycle,
    AbLoopClear,
    OpenSettings,
    OpenAi,
    OpenSearch,
    /// Open the collection-wide Local Find surface while dedicated Local Deck mode is active.
    OpenLocalFind,
    /// Nudge the local-file crossfade length without leaving Local Deck.
    LocalCrossfadeDown,
    LocalCrossfadeUp,
    Quit,
    Home,
    // Shared navigation (interpreted per context).
    MoveUp,
    MoveDown,
    PageUp,
    PageDown,
    JumpTop,
    JumpBottom,
    // Shift+nav range multi-select: extend the anchor..=cursor selection instead of
    // collapsing it (the keyboard mirror of a mouse drag-select). Only the Library and
    // Queue surfaces act on these; other list contexts ignore them.
    SelectUp,
    SelectDown,
    SelectPageUp,
    SelectPageDown,
    SelectToTop,
    SelectToBottom,
    Confirm,
    Enqueue,
    Back,
    FocusNext,
    FocusPrev,
    DeleteChar,
    DeleteWord,
    MoveCursorLeft,
    MoveCursorRight,
    MoveCursorWordLeft,
    MoveCursorWordRight,
    SelectAll,
    ToggleSearchSourceMenu,
    /// Search box: cycle between searching tracks, public YouTube playlists, and artists.
    ToggleSearchKind,
    // Queue window.
    QueueRemove,
    // Library list.
    LibraryRemove,
    LibraryFilter,
    PlayAll,
    // Playlists tab.
    PlaylistCreate,
    AddToPlaylist,
    // Settings screen.
    SettingsCancel,
    ChangeDecrease,
    ChangeIncrease,
    // Search / DJAI results.
    FocusInput,
    /// Search results: open the results-filter popup.
    SearchFilter,
    // Global (active in any non-text-entry context).
    ToggleStreaming,
    ToggleRadioMode,
    ToggleLocalMode,
    ToggleHelp,
    /// Open the fuzzy command & jump palette (`Ctrl+K`).
    OpenCommandPalette,
    /// Open the selected row's context menu (keyboard accessibility fallback).
    OpenContextMenu,
    ToggleAbout,
    ToggleAnimations,
    /// Collapse/expand the docked control box on non-Player screens (Bottom bar mode).
    ToggleControlBox,
    WhyAi,
    TextZoomIn,
    TextZoomOut,
    ToggleZoomWheelLock,
    // Player extras: copy link + external mpv video overlay.
    CopyLink,
    PlayVideo,
    ToggleVideoLayout,
    VideoTogglePause,
    VideoNext,
    VideoPrev,
    VideoClose,
    VideoToggleFullscreen,
    VideoToggleMute,
    /// The "what's playing" (지듣노) radio identify overlay.
    IdentifyNowPlaying,
    /// Open the radio recordings browser (Decide-mode save/discard/play).
    ToggleRecordings,
    // Inside the "what's playing" card.
    NowPlayingFavorite,
    NowPlayingAskAi,
    /// Open / close the Atlas globe inside dedicated Radio mode.
    ToggleAtlas,
    // Inside the Atlas globe.
    AtlasRotateLeft,
    AtlasRotateRight,
    AtlasRotateUp,
    AtlasRotateDown,
    AtlasZoomIn,
    AtlasZoomOut,
    AtlasResetView,
    AtlasNextSignal,
    AtlasPrevSignal,
    AtlasActivate,
    AtlasBrowseCountry,
    AtlasRandom,
    AtlasFavorite,
    AtlasGoToPlaying,
    AtlasSearch,
    AtlasFocusNext,
    AtlasFocusPrev,
    AtlasToggleGrid,
    AtlasToggleAutorotate,
    AtlasClose,
    BanTrack,
    BanArtist,
    OpenStationCard,
    StationForget,
    OpenBookmarks,
    OpenDjPresets,
    OpenPassport,
    ListeningAdd,
    ListeningEdit,
    ListeningDetails,
    ListeningOverwrite,
    ListeningDelete,
    ListeningRestart,
    ListeningToggleResume,
    ListeningClearPassport,
}

/// Stable id (for config keys) + English + Korean + Japanese human label (for the editor
/// and cheat-sheet), in a single table so they never fall out of sync. The `id` is never
/// translated — it is the persisted config key.
const ACTION_META: &[(Action, &str, &str)] = &[
    (Action::TogglePause, "toggle_pause", "Play / pause"),
    (Action::SeekBack, "seek_back", "Seek backward"),
    (Action::SeekForward, "seek_forward", "Seek forward"),
    (Action::VolUp, "vol_up", "Volume up"),
    (Action::VolDown, "vol_down", "Volume down"),
    (Action::ToggleMute, "toggle_mute", "Mute / unmute"),
    (Action::NextTrack, "next_track", "Next track"),
    (Action::PrevTrack, "prev_track", "Previous track"),
    (Action::Favorite, "favorite", "Favorite / unfavorite"),
    (Action::CycleRating, "cycle_rating", "Rate: like / dislike"),
    (Action::OpenLibrary, "open_library", "Open library"),
    (Action::OpenQueue, "open_queue", "Open queue"),
    (Action::ToggleLyrics, "toggle_lyrics", "Toggle lyrics"),
    (
        Action::LyricsDelayEarlier,
        "lyrics_delay_earlier",
        "Lyrics earlier",
    ),
    (
        Action::LyricsDelayLater,
        "lyrics_delay_later",
        "Lyrics later",
    ),
    (Action::Download, "download", "Download track"),
    (Action::DownloadAll, "download_all", "Download all"),
    (
        Action::AcceptAllImportReview,
        "accept_all_import_review",
        "Mark all import tracks Ready",
    ),
    (Action::ToggleShuffle, "toggle_shuffle", "Toggle shuffle"),
    (Action::CycleRepeat, "cycle_repeat", "Cycle repeat"),
    (Action::CycleEq, "cycle_eq", "Cycle EQ preset"),
    (
        Action::ToggleNormalize,
        "toggle_normalize",
        "Toggle normalization",
    ),
    (Action::SpeedUp, "speed_up", "Speed up"),
    (Action::SpeedDown, "speed_down", "Speed down"),
    (Action::OpenSettings, "open_settings", "Open settings"),
    (Action::OpenAi, "open_ai", "Open DJAI assistant"),
    (Action::OpenSearch, "open_search", "Open search"),
    (Action::Quit, "quit", "Quit"),
    (Action::Home, "home", "Go home"),
    (Action::MoveUp, "move_up", "Move up"),
    (Action::MoveDown, "move_down", "Move down"),
    (Action::PageUp, "page_up", "Page up"),
    (Action::PageDown, "page_down", "Page down"),
    (Action::JumpTop, "jump_top", "Jump to top"),
    (Action::JumpBottom, "jump_bottom", "Jump to bottom"),
    (Action::SelectUp, "select_up", "Extend selection up"),
    (Action::SelectDown, "select_down", "Extend selection down"),
    (
        Action::SelectPageUp,
        "select_page_up",
        "Extend selection a page up",
    ),
    (
        Action::SelectPageDown,
        "select_page_down",
        "Extend selection a page down",
    ),
    (
        Action::SelectToTop,
        "select_to_top",
        "Extend selection to top",
    ),
    (
        Action::SelectToBottom,
        "select_to_bottom",
        "Extend selection to bottom",
    ),
    (Action::Confirm, "confirm", "Confirm / select"),
    (Action::Enqueue, "enqueue", "Add to queue"),
    (Action::Back, "back", "Back / close"),
    (Action::FocusNext, "focus_next", "Next tab / focus"),
    (Action::FocusPrev, "focus_prev", "Previous tab / focus"),
    (Action::DeleteChar, "delete_char", "Delete character"),
    (
        Action::DeleteWord,
        "delete_word",
        "Delete previous word (text inputs)",
    ),
    (
        Action::MoveCursorLeft,
        "move_cursor_left",
        "Move cursor left",
    ),
    (
        Action::MoveCursorRight,
        "move_cursor_right",
        "Move cursor right",
    ),
    (
        Action::MoveCursorWordLeft,
        "move_cursor_word_left",
        "Move cursor to previous word",
    ),
    (
        Action::MoveCursorWordRight,
        "move_cursor_word_right",
        "Move cursor to next word",
    ),
    (Action::SelectAll, "select_all", "Select all"),
    (
        Action::ToggleSearchSourceMenu,
        "toggle_search_source_menu",
        "Search source menu",
    ),
    (
        Action::ToggleSearchKind,
        "toggle_search_kind",
        "Search songs / playlists / artists",
    ),
    (Action::OpenLocalFind, "open_local_find", "Open Local Find"),
    (
        Action::LocalCrossfadeDown,
        "local_crossfade_down",
        "Shorten local crossfade",
    ),
    (
        Action::LocalCrossfadeUp,
        "local_crossfade_up",
        "Lengthen local crossfade",
    ),
    (Action::QueueRemove, "queue_remove", "Remove from queue"),
    (Action::LibraryRemove, "library_remove", "Remove / delete"),
    (Action::LibraryFilter, "library_filter", "Filter library"),
    (
        Action::SearchFilter,
        "search_filter",
        "Filter results (popup)",
    ),
    (Action::PlayAll, "play_all", "Play whole tab"),
    (Action::PlaylistCreate, "playlist_create", "New playlist"),
    (Action::AddToPlaylist, "add_to_playlist", "Add to playlist"),
    (Action::SettingsCancel, "settings_cancel", "Close settings"),
    (Action::ChangeDecrease, "change_decrease", "Decrease value"),
    (Action::ChangeIncrease, "change_increase", "Increase value"),
    (Action::FocusInput, "focus_input", "Focus input box"),
    (
        Action::ToggleStreaming,
        "toggle_streaming",
        "Toggle autoplay",
    ),
    (
        Action::ToggleRadioMode,
        "toggle_radio_mode",
        "Browse radio stations",
    ),
    (
        Action::ToggleLocalMode,
        "toggle_local_mode",
        "Open Local Library",
    ),
    (Action::ToggleHelp, "toggle_help", "Toggle help"),
    (
        Action::OpenCommandPalette,
        "open_command_palette",
        "Command palette",
    ),
    (
        Action::OpenContextMenu,
        "open_context_menu",
        "Open context menu",
    ),
    (Action::ToggleAbout, "toggle_about", "About Rossignol"),
    (
        Action::ToggleAnimations,
        "toggle_animations",
        "Toggle animations",
    ),
    (
        Action::ToggleControlBox,
        "toggle_control_box",
        "Collapse / expand player bar",
    ),
    (Action::WhyAi, "why_ai", "Why this pick"),
    (
        Action::IdentifyNowPlaying,
        "identify_now_playing",
        "What's playing (radio)",
    ),
    (
        Action::ToggleRecordings,
        "toggle_recordings",
        "Radio recordings",
    ),
    (
        Action::NowPlayingFavorite,
        "now_playing_favorite",
        "Save to music favorites",
    ),
    (
        Action::NowPlayingAskAi,
        "now_playing_ask_ai",
        "Tell me more (DJAI)",
    ),
    (Action::ToggleAtlas, "toggle_atlas", "Atlas globe (radio)"),
    (Action::AtlasRotateLeft, "atlas_rotate_left", "Rotate west"),
    (
        Action::AtlasRotateRight,
        "atlas_rotate_right",
        "Rotate east",
    ),
    (Action::AtlasRotateUp, "atlas_rotate_up", "Rotate north"),
    (Action::AtlasRotateDown, "atlas_rotate_down", "Rotate south"),
    (Action::AtlasZoomIn, "atlas_zoom_in", "Zoom in"),
    (Action::AtlasZoomOut, "atlas_zoom_out", "Zoom out"),
    (Action::AtlasResetView, "atlas_reset_view", "Reset view"),
    (Action::AtlasNextSignal, "atlas_next_signal", "Next signal"),
    (
        Action::AtlasPrevSignal,
        "atlas_prev_signal",
        "Previous signal",
    ),
    (
        Action::AtlasActivate,
        "atlas_activate",
        "Tune highlighted station",
    ),
    (
        Action::AtlasBrowseCountry,
        "atlas_browse_country",
        "Browse country",
    ),
    (Action::AtlasRandom, "atlas_random", "Random station"),
    (Action::AtlasFavorite, "atlas_favorite", "Favorite station"),
    (
        Action::AtlasGoToPlaying,
        "atlas_go_to_playing",
        "Go to playing station",
    ),
    (Action::AtlasSearch, "atlas_search", "Search stations"),
    (
        Action::AtlasFocusNext,
        "atlas_focus_next",
        "Focus globe / panel",
    ),
    (
        Action::AtlasFocusPrev,
        "atlas_focus_prev",
        "Focus previous pane",
    ),
    (
        Action::AtlasToggleGrid,
        "atlas_toggle_grid",
        "Toggle graticule",
    ),
    (
        Action::AtlasToggleAutorotate,
        "atlas_toggle_autorotate",
        "Toggle autorotate",
    ),
    (Action::AtlasClose, "atlas_close", "Close Atlas"),
    (Action::SleepTimer, "sleep_timer", "Sleep timer"),
    (Action::ChapterPrev, "chapter_prev", "Previous chapter"),
    (Action::ChapterNext, "chapter_next", "Next chapter"),
    (
        Action::AbLoopCycle,
        "ab_loop_cycle",
        "A–B loop (set A / B / clear)",
    ),
    (Action::AbLoopClear, "ab_loop_clear", "Clear A–B loop"),
    (Action::TextZoomIn, "text_zoom_in", "Text size up"),
    (Action::TextZoomOut, "text_zoom_out", "Text size down"),
    (
        Action::ToggleZoomWheelLock,
        "toggle_zoom_wheel_lock",
        "Ctrl+wheel zoom lock",
    ),
    (Action::CopyLink, "copy_link", "Copy track link"),
    (Action::PlayVideo, "play_video", "Video overlay (mpv)"),
    (
        Action::ToggleVideoLayout,
        "toggle_video_layout",
        "Video size / position",
    ),
    (
        Action::VideoTogglePause,
        "video_toggle_pause",
        "Video play / pause",
    ),
    (Action::VideoNext, "video_next", "Next video"),
    (Action::VideoPrev, "video_prev", "Previous video"),
    (Action::VideoClose, "video_close", "Close video"),
    (
        Action::VideoToggleFullscreen,
        "video_toggle_fullscreen",
        "Fullscreen",
    ),
    (
        Action::VideoToggleMute,
        "video_toggle_mute",
        "Mute / unmute",
    ),
    (Action::BanTrack, "ban_track", "Ban this track"),
    (Action::BanArtist, "ban_artist", "Ban this artist"),
    (
        Action::OpenStationCard,
        "open_station_card",
        "Open station card",
    ),
    (
        Action::StationForget,
        "station_forget",
        "Forget selected ban or seed",
    ),
    (
        Action::OpenBookmarks,
        "open_bookmarks",
        "Bookmarks and resume",
    ),
    (Action::OpenDjPresets, "open_dj_presets", "Saved DJ presets"),
    (Action::OpenPassport, "open_passport", "Listening passport"),
    (Action::ListeningAdd, "listening_add", "Save a new record"),
    (
        Action::ListeningEdit,
        "listening_edit",
        "Edit selected record",
    ),
    (
        Action::ListeningDetails,
        "listening_details",
        "View record details",
    ),
    (
        Action::ListeningOverwrite,
        "listening_overwrite",
        "Overwrite preset",
    ),
    (
        Action::ListeningDelete,
        "listening_delete",
        "Delete selected record",
    ),
    (
        Action::ListeningRestart,
        "listening_restart",
        "Start from beginning",
    ),
    (
        Action::ListeningToggleResume,
        "listening_toggle_resume",
        "Toggle automatic resume",
    ),
    (
        Action::ListeningClearPassport,
        "listening_clear_passport",
        "Clear listening passport",
    ),
];

impl Action {
    /// The stable identifier used in `config.json` keys.
    pub fn id(self) -> &'static str {
        ACTION_META
            .iter()
            .find(|(a, ..)| *a == self)
            .map(|(_, id, ..)| *id)
            .unwrap_or("?")
    }

    /// A human-readable name for the editor / cheat-sheet, in the active UI language.
    pub fn human_label(self) -> &'static str {
        ACTION_META
            .iter()
            .find(|(a, ..)| *a == self)
            .map(|(_, _, label)| *label)
            .unwrap_or("?")
    }

    /// A human-readable label when the same action needs screen-specific wording.
    pub fn human_label_for(self, ctx: KeyContext) -> &'static str {
        match (ctx, self) {
            (KeyContext::Player, Action::QueueRemove) => "Remove current from queue",
            (KeyContext::Library, Action::Confirm) => "Play selected",
            (KeyContext::Library, Action::Back) => "Close Library",
            (KeyContext::Library, Action::LibraryRemove) => "Remove / delete",
            (KeyContext::Library, Action::ToggleLocalMode) => "Open Local Library",
            (KeyContext::LocalDeck, Action::OpenLocalFind) => "Find across Local Deck",
            (KeyContext::LocalDeck, Action::LocalCrossfadeDown) => "Crossfade −0.1s",
            (KeyContext::LocalDeck, Action::LocalCrossfadeUp) => "Crossfade +0.1s",
            (KeyContext::Playlists, Action::Confirm) => "Open / play selected",
            (KeyContext::Playlists, Action::PlayAll) => "Play playlist",
            (KeyContext::Playlists, Action::Enqueue) => "Enqueue playlist / song",
            (KeyContext::Playlists, Action::LibraryRemove) => "Delete playlist / remove song",
            (KeyContext::Library, Action::DownloadAll) => "Download whole list",
            (KeyContext::Playlists, Action::DownloadAll) => "Download playlist",
            (KeyContext::Playlists, Action::Back) => "Back / close",
            (KeyContext::Queue, Action::Confirm) => "Play / jump to track",
            (KeyContext::Queue, Action::Back) => "Close queue",
            (KeyContext::Queue, Action::QueueRemove) => "Remove selected from queue",
            (KeyContext::SearchInput, Action::Confirm) => "Search",
            (KeyContext::SearchInput, Action::ToggleSearchSourceMenu)
            | (KeyContext::SearchResults, Action::ToggleSearchSourceMenu) => "Open source menu",
            (KeyContext::AiInput, Action::Confirm) => "Send",
            (KeyContext::SearchResults, Action::Confirm) => "Play selected",
            (KeyContext::SearchInput, Action::FocusPrev) => "Focus search results",
            (KeyContext::SearchResults, Action::FocusPrev) => "Focus search box",
            (KeyContext::SearchResults, Action::Back) => "Close Search Results",
            (KeyContext::Settings, Action::SettingsCancel) => "Save + quit",
            _ => self.human_label(),
        }
    }

    pub fn from_id(id: &str) -> Option<Action> {
        if id == "toggle_radio" {
            return Some(Action::ToggleStreaming);
        }
        ACTION_META
            .iter()
            .find(|(_, i, ..)| *i == id)
            .map(|(a, ..)| *a)
    }
}

/// Which input surface a binding applies to. Mirrors the handler / focus structure in
/// [`crate::app`]. `Common` is a fallback consulted for every screen (shared navigation);
/// `Global` holds bindings active regardless of mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyContext {
    Player,
    Common,
    Global,
    Library,
    LocalDeck,
    Playlists,
    Queue,
    SearchInput,
    SearchResults,
    Settings,
    AiInput,
    AiSuggestions,
    /// The "what's playing" (지듣노) identify card over the player.
    NowPlaying,
    /// Keybindings installed into the external mpv music-video overlay window.
    MpvOverlay,
    /// The Atlas globe surface inside dedicated Radio mode.
    Atlas,
    Station,
    StationCard,
    Listening,
}

const CONTEXT_META: &[(KeyContext, &str, &str)] = &[
    (KeyContext::Player, "player", "Player"),
    (KeyContext::NowPlaying, "now_playing", "What's playing card"),
    (KeyContext::MpvOverlay, "mpv_overlay", "mpv video overlay"),
    (
        KeyContext::Common,
        "common",
        "Common navigation & text editing",
    ),
    (KeyContext::Global, "global", "Global"),
    (KeyContext::Library, "library", "Library"),
    (KeyContext::LocalDeck, "local_deck", "Local Deck"),
    (KeyContext::Playlists, "playlists", "Playlists"),
    (KeyContext::Queue, "queue", "Queue window"),
    (KeyContext::SearchInput, "search_input", "Search box"),
    (
        KeyContext::SearchResults,
        "search_results",
        "Search results",
    ),
    (KeyContext::Settings, "settings", "Settings"),
    (KeyContext::AiInput, "ai_input", "DJAI box"),
    (KeyContext::AiSuggestions, "ai_suggestions", "DJAI results"),
    (KeyContext::Atlas, "atlas", "Atlas globe"),
    (
        KeyContext::Station,
        "station",
        "Radio station (while streaming)",
    ),
    (KeyContext::StationCard, "station_card", "Station card"),
    (KeyContext::Listening, "listening", "Listening records"),
];

impl KeyContext {
    pub fn id(self) -> &'static str {
        CONTEXT_META
            .iter()
            .find(|(c, ..)| *c == self)
            .map(|(_, id, ..)| *id)
            .unwrap_or("?")
    }

    /// The group title for the help cheat-sheet / Keys tab, in the active UI language.
    pub fn title(self) -> &'static str {
        CONTEXT_META
            .iter()
            .find(|(c, ..)| *c == self)
            .map(|(_, _, label)| *label)
            .unwrap_or("?")
    }

    pub fn from_id(id: &str) -> Option<KeyContext> {
        CONTEXT_META
            .iter()
            .find(|(_, i, ..)| *i == id)
            .map(|(c, ..)| *c)
    }
}

pub(super) fn all_contexts() -> impl Iterator<Item = KeyContext> {
    CONTEXT_META.iter().map(|(ctx, ..)| *ctx)
}
