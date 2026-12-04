//! Section headers for each settings tab, as `(title, field_count)` in field order. The counts
//! must partition [`super::SettingsTab::fields`]; `SettingsState::sections` adjusts them for
//! fields hidden by mode.

use super::AtlasField;
use crate::eq;
use crate::theme::ThemeRole;

pub(super) fn general_sections() -> Vec<(&'static str, usize)> {
    vec![
        ("Files & library", 5),
        ("Display & input", 2),
        ("Behavior", 2),
        ("Data & reset", 3),
        ("Application", 1),
    ]
}

pub(super) fn playback_sections() -> Vec<(&'static str, usize)> {
    vec![
        ("Now Playing", 12 + AtlasField::ALL.len()),
        ("Audio backend", 3),
        ("EQ", eq::BANDS + 2),
    ]
}

pub(super) fn graphics_sections() -> Vec<(&'static str, usize)> {
    // Animation sections and the fields within each are ordered by average resource
    // usage under typical use, lightest first (the user-facing sorting contract).
    vec![
        ("Theme", 2),
        ("Colors", ThemeRole::ALL.len()),
        ("Animation controls", 3),
        ("Event feedback", 7),
        ("Interface motion", 7),
        ("Now playing", 11),
        ("Audio spectrum", 1),
    ]
}

pub(super) fn accounts_sections() -> Vec<(&'static str, usize)> {
    vec![
        ("Last.fm", 3),
        ("ListenBrainz", 2),
        ("Spotify", 5),
        ("Scrobbling", 1),
    ]
}

pub(super) fn ai_sections() -> Vec<(&'static str, usize)> {
    vec![("Assistant", 3), ("Curation", 1)]
}
