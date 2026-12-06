//! Section headers for each settings tab, as `(title, field_count)` in field order. The counts
//! must partition [`super::SettingsTab::fields`]; `SettingsState::sections` adjusts them for
//! fields hidden by mode.

use crate::eq;

pub(super) fn general_sections() -> Vec<(&'static str, usize)> {
    vec![
        ("Files & library", 5),
        ("Display & input", 2),
        ("Behavior", 2),
        ("Reset", 2),
        ("Application", 1),
    ]
}

pub(super) fn playback_sections() -> Vec<(&'static str, usize)> {
    vec![
        ("Now Playing", 9),
        ("Audio backend", 3),
        ("EQ", eq::BANDS + 2),
    ]
}

pub(super) fn ai_sections() -> Vec<(&'static str, usize)> {
    vec![("Assistant", 2), ("Curation", 1)]
}
