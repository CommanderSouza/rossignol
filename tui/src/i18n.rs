//! Legacy profile language tags and English text for recommendation codes.

use serde::{Deserialize, Serialize};

/// Recognize the values written by earlier versions of the profile format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Korean,
    Japanese,
}

impl Language {
    pub const CYCLE: [Self; 1] = [Self::English];

    pub fn native_name(self) -> &'static str {
        "English"
    }

    pub fn cycled(self, _forward: bool) -> Self {
        Self::English
    }
}

/// Recognize old DJAI language settings when reading saved profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DjAiLanguage {
    Auto,
    #[default]
    English,
    Korean,
    Japanese,
    ChineseSimplified,
    ChineseTraditional,
}

impl DjAiLanguage {
    pub fn picker_label(self) -> &'static str {
        "English"
    }

    pub fn cycled(self, _forward: bool) -> Self {
        Self::English
    }
}

pub fn set_language(_language: Language) {}

pub fn current() -> Language {
    Language::English
}

#[cfg(test)]
pub(crate) fn lock_for_test() {}

/// English display text for the recommendation codes returned by DJAI.
pub mod why_djai {
    /// Card title and keymap action label.
    pub fn title() -> &'static str {
        "Why this pick"
    }

    /// Label before the recommendation source.
    pub fn origin_label() -> &'static str {
        "Source"
    }

    /// Label before an optional DJAI role.
    pub fn role_label() -> &'static str {
        "Role"
    }

    /// Label before an optional model confidence percentage.
    pub fn confidence_label() -> &'static str {
        "Confidence"
    }

    /// Info toast shown when the contextual queue/current track has no recommendation provenance.
    pub fn no_provenance() -> &'static str {
        "No recommendation reason is available for this track."
    }

    /// Human copy for a stable WhyDjAi source slot.
    ///
    /// `StreamingMode` currently serializes with title-case variant names, while older callers
    /// and fixtures may use lowercase wire names. Both forms intentionally render identically.
    /// An unknown slot is still recommendation provenance, but is not trusted as terminal copy;
    /// it falls back to the generic DJAI source.
    pub fn origin(slot: &str) -> &'static str {
        match slot {
            "Focused" | "focused" => "Focused station",
            "Balanced" | "balanced" => "Balanced station",
            "Discovery" | "discovery" => "Discovery station",
            "DJAI" | "dj_ai" => "DJAI",
            _ => "DJAI recommendation",
        }
    }

    /// Localized model role, or `None` when a model returned an unknown value.
    pub fn role(role: &str) -> Option<&'static str> {
        Some(match role {
            "core" => "Core",
            "bridge" => "Bridge",
            "adjacent" => "Adjacent",
            "discovery" => "Discovery",
            "stabilizer" => "Stabilizer",
            "recovery" => "Recovery",
            _ => return None,
        })
    }

    /// Full localized sentence for one model evidence code.
    pub fn reason(code: &str) -> Option<&'static str> {
        Some(match code {
            "co" => "It often appears alongside what you have been listening to.",
            "tr" => "It makes a smooth transition from the current track.",
            "u" => "It matches your listening preferences.",
            "nov" => "It adds something new without straying too far.",
            "cont" => "It continues the current source naturally.",
            "comp" => "You tend to listen through tracks like this.",
            "m" => "It is a strongly verified official music release.",
            _ => return None,
        })
    }
}
