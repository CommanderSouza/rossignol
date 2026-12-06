use crate::app::App;
use crate::keymap::{Action, KeyContext, format_chord};
use crate::queue::Repeat;

/// The current track's tri-state rating glyph: 👍 liked, 👎 disliked, 🤔 neither. Language-neutral
/// Unicode — all three are width-2, so the status line never shifts as the state changes.
pub(super) fn rating_glyph(liked: bool, disliked: bool) -> &'static str {
    match (liked, disliked) {
        (true, _) => "👍",
        (false, true) => "👎",
        (false, false) => "🤔",
    }
}

/// Both shuffle states share one display width, so the centered status line stays fixed.
pub(super) fn shuffle_glyph(on: bool) -> &'static str {
    if on { "🔀" } else { "✗ " }
}

pub(super) fn player_action_key_label(app: &App, action: Action) -> String {
    app.keymap
        .chord(KeyContext::Player, action)
        .map(format_chord)
        .unwrap_or_else(|| "—".to_owned())
}

/// Repeat-all, repeat-one, and off use equal-width glyphs.
pub(super) fn repeat_glyph(mode: Repeat) -> &'static str {
    match mode {
        Repeat::Off => "✗ ",
        Repeat::All => "🔁",
        Repeat::One => "🔂",
    }
}

/// The shuffle slot's stand-in on a live radio stream: the `LIVE:` sync verdict.
pub(super) fn live_sync_glyph(synced: Option<bool>) -> &'static str {
    match synced {
        Some(true) => "✓ ",
        Some(false) => "✗ ",
        None => "· ",
    }
}

/// The repeat slot's stand-in on a live radio stream: the `SYNC:` re-sync action.
pub(super) fn resync_glyph() -> &'static str {
    "🔄"
}
