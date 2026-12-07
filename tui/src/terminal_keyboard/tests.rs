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
