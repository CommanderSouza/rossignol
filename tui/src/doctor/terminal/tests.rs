
use super::*;
use crate::test_util::env::{with_var, with_vars};

const TERMINAL_ENV: &[(&str, Option<&str>)] = &[
    ("KITTY_WINDOW_ID", None),
    ("WEZTERM_EXECUTABLE", None),
    ("KONSOLE_VERSION", None),
    ("WT_SESSION", None),
    ("TERM", None),
    ("TERM_PROGRAM", None),
    ("TMUX", None),
    ("TMUX_PANE", None),
    ("STY", None),
    ("ZELLIJ", None),
    ("ZELLIJ_SESSION_NAME", None),
    ("SSH_CONNECTION", None),
    ("SSH_CLIENT", None),
    ("SSH_TTY", None),
    ("ROSSIGNOL_KEYBOARD_ENHANCEMENT", None),
    ("ROSSIGNOL_WIN32_INPUT", None),
];

fn with_terminal_env<T>(vars: &[(&str, Option<&str>)], f: impl FnOnce() -> T) -> T {
    let mut scoped = TERMINAL_ENV.to_vec();
    scoped.extend_from_slice(vars);
    with_vars(&scoped, f)
}

#[test]
fn detects_protocol_zoom_and_keyboard_hints_without_probing() {
    with_var("ROSSIGNOL_TEXT_SIZING", None, || {
        assert_eq!(
            terminal_image_protocol(Some("xterm-kitty"), None, false, None),
            "kitty"
        );
        assert_eq!(
            terminal_image_protocol(Some("xterm-256color"), Some("WezTerm"), false, None),
            "iterm2_or_kitty_or_sixel"
        );
        assert_eq!(
            terminal_image_protocol(Some("konsole"), None, false, Some("260400")),
            "sixel_versioned"
        );
        assert_eq!(
            terminal_zoom_mode(Some("xterm-kitty"), None, false),
            "osc66_versioned"
        );
    });
    with_terminal_env(&[("TERM", Some("foot"))], || {
        assert_eq!(terminal_keyboard_hint(), Some(true));
    });
}

#[test]
fn reports_native_hint_timeout_and_override_guidance() {
    with_terminal_env(&[("KONSOLE_VERSION", Some("260400"))], || {
        assert!(terminal_native_image_hint(None, None, false));
        assert_eq!(terminal_image_probe_timeout_ms(true), 700);
        assert_eq!(
            terminal_image_override_suggestions(None, None, false),
            vec!["ROSSIGNOL_IMAGE_PROTOCOL=sixel"]
        );
    });
    assert!(image_protocol_override_supported("  SIXEL  "));
    assert!(!image_protocol_override_supported("bad"));
}

#[test]
fn owner_context_contains_only_layer_types() {
    with_terminal_env(
        &[
            ("TERM", Some("screen-256color")),
            ("TMUX", Some("/private/path,123,0")),
            ("TMUX_PANE", Some("%42")),
        ],
        || {
            let (layers, mode, warnings) = owner_context(Some("screen-256color"));
            assert_eq!(layers, vec!["tmux"]);
            assert_eq!(mode, "cpr_and_owner_probe");
            assert!(warnings.is_empty());
            assert!(!format!("{layers:?}").contains("%42"));
        },
    );
}

#[test]
fn incomplete_owner_context_is_explicit() {
    with_terminal_env(&[("TERM", Some("tmux-256color"))], || {
        let (layers, mode, warnings) = owner_context(Some("tmux-256color"));
        assert_eq!(layers, vec!["tmux"]);
        assert_eq!(mode, "owner_probe_unavailable");
        assert_eq!(warnings.len(), 1);
    });
}

#[test]
fn terminal_family_treats_yakuake_as_konsolepart() {
    with_terminal_env(&[("KONSOLE_VERSION", Some("260403"))], || {
        assert_eq!(
            terminal_family(Some("xterm-256color"), None, false, Some("260403")),
            "konsole"
        );
    });
}

#[test]
fn empty_terminal_hint_variables_are_not_treated_as_present() {
    with_terminal_env(
        &[
            ("WT_SESSION", Some("")),
            ("KITTY_WINDOW_ID", Some("")),
            ("WEZTERM_EXECUTABLE", Some("")),
            ("KONSOLE_VERSION", Some("")),
        ],
        || {
            assert!(!env_nonempty("WT_SESSION"));
            assert_eq!(
                terminal_family(Some("xterm"), None, false, Some("")),
                "unknown"
            );
            assert!(!terminal_native_image_hint(
                Some("xterm"),
                Some("plain-terminal"),
                false
            ));
        },
    );
}
