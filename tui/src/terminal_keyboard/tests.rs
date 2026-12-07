
use std::collections::HashMap;

use super::*;

fn environment(values: &[(&str, &str)]) -> KeyboardEnvironment {
    let values: HashMap<&str, &str> = values.iter().copied().collect();
    KeyboardEnvironment::from_lookup(|key| values.get(key).map(OsString::from))
}

fn plan(values: &[(&str, &str)]) -> KeyboardInputPlan {
    KeyboardInputPlan::from_environment(&environment(values))
}

#[test]
fn modern_direct_terminals_are_kitty_probe_candidates() {
    for values in [
        [("TERM", "xterm-kitty")],
        [("TERM_PROGRAM", "Ghostty")],
        [("TERM", "foot")],
        [("TERM", "alacritty")],
        [("TERM_PROGRAM", "WezTerm")],
        [("TERM_PROGRAM", "iTerm.app")],
    ] {
        let plan = plan(&values);
        assert!(plan.probe_kitty(), "fixture: {values:?}");
        assert_eq!(plan.exact_hint(), Some(true));
    }
}

#[test]
fn windows_terminal_and_konsole_use_win32_only_as_a_fallback() {
    let windows_terminal = plan(&[("WT_SESSION", "session")]);
    assert!(windows_terminal.probe_kitty());
    assert!(windows_terminal.win32_fallback());

    let before = plan(&[("KONSOLE_VERSION", "260399")]);
    assert!(before.probe_kitty());
    assert!(!before.win32_fallback());
    assert_eq!(before.exact_hint(), Some(false));

    let supported = plan(&[("KONSOLE_VERSION", "260400")]);
    assert!(supported.probe_kitty());
    assert!(supported.win32_fallback());
    assert_eq!(supported.exact_hint(), Some(true));
}

#[test]
fn indirect_sessions_default_to_the_safe_legacy_path() {
    for marker in [
        "TMUX",
        "STY",
        "ZELLIJ",
        "ZELLIJ_SESSION_NAME",
        "SSH_CONNECTION",
        "SSH_CLIENT",
        "SSH_TTY",
    ] {
        let fixture = [("TERM_PROGRAM", "Ghostty"), (marker, "present")];
        let plan = plan(&fixture);
        assert!(!plan.probe_kitty(), "marker: {marker}");
        assert!(!plan.win32_fallback(), "marker: {marker}");
        assert_eq!(plan.exact_hint(), Some(false));
    }
}

#[test]
fn explicit_overrides_bypass_auto_suppression_but_keep_kitty_priority() {
    let plan = plan(&[
        ("TERM_PROGRAM", "Ghostty"),
        ("WT_SESSION", "session"),
        ("TMUX", "present"),
        ("ROSSIGNOL_KEYBOARD_ENHANCEMENT", "ON"),
        ("ROSSIGNOL_WIN32_INPUT", "true"),
    ]);
    assert!(plan.probe_kitty());
    assert!(plan.win32_fallback());
    assert_eq!(plan.exact_hint(), Some(true));
}

#[test]
fn disabling_protocols_and_invalid_overrides_are_deterministic() {
    let disabled = plan(&[
        ("TERM_PROGRAM", "Ghostty"),
        ("ROSSIGNOL_KEYBOARD_ENHANCEMENT", "false"),
        ("ROSSIGNOL_WIN32_INPUT", "0"),
    ]);
    assert!(!disabled.probe_kitty());
    assert!(!disabled.win32_fallback());
    assert_eq!(disabled.exact_hint(), Some(false));

    let invalid = plan(&[
        ("TERM_PROGRAM", "Ghostty"),
        ("ROSSIGNOL_KEYBOARD_ENHANCEMENT", "maybe"),
    ]);
    assert!(invalid.probe_kitty());

    let unknown = plan(&[("TERM", "dumb")]);
    assert!(!unknown.probe_kitty());
    assert!(!unknown.win32_fallback());
    assert_eq!(unknown.exact_hint(), None);
}
