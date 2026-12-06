//! The Noctalia palette: semantic color roles mapped onto the terminal's ANSI colors.
//!
//! The UI never hard-codes terminal colors. Views ask for a role here and get one of the
//! terminal's own ANSI colors, so the generated Noctalia theme of the terminal (Kitty) sets
//! the actual look and the app follows it live.

use ratatui::style::{Color, Style};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeRole {
    Background,
    TextPrimary,
    TextMuted,
    TextSubtle,
    TextInverse,
    BorderPrimary,
    BorderFocused,
    BorderMuted,
    Accent,
    AccentAlt,
    Success,
    Warning,
    Error,
    SelectionFg,
    SelectionBg,
    SelectionInactiveFg,
    SelectionInactiveBg,
    GaugeFilled,
    GaugeEmpty,
    PlayerControl,
    PlayerLabel,
    HelpGroup,
    HelpKey,
    HelpAction,
    SettingsGroup,
    SettingsLabel,
    SettingsValue,
    SettingsValueFocused,
    AiUser,
    AiAssistant,
    AiError,
    AiThinking,
    LyricsCurrent,
    LyricsDim,
}

impl ThemeRole {
    fn ansi(self) -> Color {
        use ThemeRole::*;
        match self {
            Background | TextPrimary | SelectionInactiveFg | PlayerControl | SettingsValue
            | HelpAction => Color::Reset,
            TextInverse | SelectionFg => Color::Black,
            TextMuted | TextSubtle | BorderMuted | LyricsDim | SettingsLabel => Color::Gray,
            GaugeEmpty | SelectionInactiveBg => Color::DarkGray,
            BorderPrimary | BorderFocused | Accent | PlayerLabel | HelpGroup
            | SettingsValueFocused | AiUser | LyricsCurrent | SettingsGroup => Color::Blue,
            AccentAlt | SelectionBg => Color::Cyan,
            Success | GaugeFilled | AiAssistant => Color::Green,
            Warning | HelpKey | AiThinking => Color::Yellow,
            Error | AiError => Color::Red,
        }
    }
}

/// The terminal color for `role`.
pub fn color(role: ThemeRole) -> Color {
    role.ansi()
}

/// Foreground `role` on the default background.
pub fn style(role: ThemeRole) -> Style {
    Style::default().fg(color(role)).bg(Color::Reset)
}
