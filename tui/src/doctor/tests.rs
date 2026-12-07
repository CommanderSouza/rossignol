
use super::terminal::{
    image_protocol_override_supported, terminal_image_override_suggestions,
    terminal_image_probe_timeout_ms, terminal_image_protocol, terminal_keyboard_hint,
    terminal_native_image_hint, terminal_zoom_mode,
};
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
fn terminal_doctor_detects_common_protocol_hints_without_probing() {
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
            terminal_image_protocol(Some("xterm-256color"), Some("iTerm.app"), false, None),
            "iterm2"
        );
        assert_eq!(
            terminal_image_protocol(Some("xterm-256color"), None, true, None),
            "sixel_versioned"
        );
        assert_eq!(
            terminal_zoom_mode(Some("xterm-kitty"), None, false),
            "osc66_versioned"
        );
        assert_eq!(
            terminal_zoom_mode(Some("xterm-256color"), None, true),
            "decdhl_expected"
        );
    });
}

#[test]
fn terminal_doctor_covers_protocol_keyboard_and_zoom_edges() {
    with_var("ROSSIGNOL_TEXT_SIZING", None, || {
        assert_eq!(
            terminal_image_protocol(Some("foot"), None, false, None),
            "sixel"
        );
        assert_eq!(
            terminal_image_protocol(Some("mintty"), None, false, None),
            "sixel"
        );
        assert_eq!(
            terminal_image_protocol(Some("konsole"), None, false, None),
            "halfblocks"
        );
        assert_eq!(
            terminal_image_protocol(Some("xterm-256color"), None, false, Some("invalid")),
            "halfblocks"
        );
        assert_eq!(
            terminal_image_protocol(Some("xterm-256color"), None, false, Some("260399")),
            "halfblocks"
        );
        assert_eq!(
            terminal_image_protocol(Some("konsole-256color"), None, false, Some("260400")),
            "sixel_versioned"
        );
        assert_eq!(
            terminal_image_protocol(Some("xterm-256color"), None, false, Some("260401")),
            "sixel_versioned"
        );
        assert_eq!(
            terminal_image_protocol(Some("ghostty"), Some("ignored"), false, None),
            "kitty"
        );
        assert_eq!(
            terminal_image_protocol(Some("linux"), None, false, None),
            "halfblocks"
        );
        assert_eq!(
            terminal_image_protocol(Some("dumb"), None, false, None),
            "unknown"
        );
        assert_eq!(
            terminal_zoom_mode(Some("plain"), Some("Ghostty"), false),
            "unknown_probe_required"
        );
        assert_eq!(
            terminal_zoom_mode(Some("plain"), Some("WezTerm"), false),
            "unknown_probe_required"
        );
        assert_eq!(terminal_zoom_mode(Some("plain"), None, false), "unknown");
    });

    with_terminal_env(&[("TERM", Some("foot"))], || {
        assert_eq!(terminal_keyboard_hint(), Some(true));
    });
    with_terminal_env(
        &[("TERM", Some("xterm")), ("TERM_PROGRAM", Some("ghostty"))],
        || assert_eq!(terminal_keyboard_hint(), Some(true)),
    );
    with_terminal_env(
        &[("TERM", Some("xterm")), ("WT_SESSION", Some("1"))],
        || {
            assert_eq!(terminal_keyboard_hint(), Some(true));
        },
    );
    with_var("ROSSIGNOL_TEXT_SIZING", Some("false"), || {
        assert_eq!(terminal_zoom_mode(None, None, false), "none_forced");
    });
    with_var("ROSSIGNOL_TEXT_SIZING", Some("DHL"), || {
        assert_eq!(terminal_zoom_mode(None, None, false), "decdhl_forced");
    });
    with_var("ROSSIGNOL_TEXT_SIZING", Some("probe"), || {
        assert_eq!(terminal_zoom_mode(None, None, false), "probe_requested");
    });
}

#[test]
fn terminal_doctor_reports_native_hint_timeout_and_override_guidance() {
    with_terminal_env(&[], || {
        assert!(!terminal_native_image_hint(
            Some("xterm-256color"),
            Some("plain-terminal"),
            false
        ));
        assert_eq!(terminal_image_probe_timeout_ms(false), 250);
        assert!(
            terminal_image_override_suggestions(
                Some("xterm-256color"),
                Some("plain-terminal"),
                false
            )
            .is_empty()
        );
    });

    with_terminal_env(&[("TERM", Some("foot"))], || {
        assert!(terminal_native_image_hint(Some("foot"), None, false));
        assert_eq!(terminal_image_probe_timeout_ms(true), 700);
        assert_eq!(
            terminal_image_override_suggestions(Some("foot"), None, false),
            vec!["ROSSIGNOL_IMAGE_PROTOCOL=sixel"]
        );
    });

    with_terminal_env(&[("TERM", Some("ghostty"))], || {
        assert!(terminal_native_image_hint(Some("ghostty"), None, false));
        assert_eq!(
            terminal_image_override_suggestions(Some("ghostty"), None, false),
            vec!["ROSSIGNOL_IMAGE_PROTOCOL=kitty"]
        );
    });

    with_terminal_env(&[("KONSOLE_VERSION", Some("260400"))], || {
        assert!(terminal_native_image_hint(None, None, false));
        assert_eq!(
            terminal_image_override_suggestions(None, None, false),
            vec!["ROSSIGNOL_IMAGE_PROTOCOL=sixel"]
        );
    });

    with_terminal_env(&[("WEZTERM_EXECUTABLE", Some("wezterm"))], || {
        assert!(terminal_native_image_hint(None, None, false));
        assert_eq!(
            terminal_image_override_suggestions(None, None, false),
            vec![
                "ROSSIGNOL_IMAGE_PROTOCOL=iterm2",
                "ROSSIGNOL_IMAGE_PROTOCOL=kitty",
                "ROSSIGNOL_IMAGE_PROTOCOL=sixel"
            ]
        );
    });
}

#[test]
fn terminal_doctor_validates_image_protocol_overrides() {
    assert!(image_protocol_override_supported("halfblocks"));
    assert!(image_protocol_override_supported("  SIXEL  "));
    assert!(image_protocol_override_supported("kitty"));
    assert!(image_protocol_override_supported("iterm2"));
    assert!(!image_protocol_override_supported("bad"));
}

#[test]
fn terminal_doctor_marks_unknown_keyboard_support_as_unknown() {
    with_terminal_env(&[("TERM", Some("dumb"))], || {
        assert_eq!(terminal_keyboard_hint(), None);
    });
    with_terminal_env(&[("TERM", Some("xterm-kitty"))], || {
        assert_eq!(terminal_keyboard_hint(), Some(true));
    });
    with_terminal_env(&[("KONSOLE_VERSION", Some("260399"))], || {
        assert_eq!(terminal_keyboard_hint(), Some(false));
    });
    with_terminal_env(&[("KONSOLE_VERSION", Some("260400"))], || {
        assert_eq!(terminal_keyboard_hint(), Some(true));
    });
}

#[test]
fn an_existing_writable_dir_is_reported_writable() {
    assert!(dir_is_writable(&std::env::temp_dir()));
}

#[test]
fn a_missing_dir_under_a_writable_parent_is_writable() {
    // The app creates these on demand, so "doesn't exist yet" must still read as usable.
    let nested = std::env::temp_dir().join("rossignol-doctor-nonexistent-xyzzy/sub/dir");
    assert!(!nested.exists());
    assert!(dir_is_writable(&nested));
    // The probe must not have created the target tree.
    assert!(!nested.exists());
}

#[test]
fn a_missing_dir_below_a_file_is_not_writable() {
    let path = std::env::temp_dir().join(format!(
        "rossignol-doctor-file-anchor-{}",
        std::process::id()
    ));
    std::fs::write(&path, b"file").expect("write temp file");

    assert!(!dir_is_writable(&path.join("child")));

    let _ = std::fs::remove_file(path);
}

#[test]
fn privacy_path_redacts_home_prefix() {
    let Some(base) = directories::BaseDirs::new() else {
        return;
    };
    let path = base.home_dir().join(".config/rossignol/config.json");
    let display = privacy_path(&path);
    let home = base.home_dir().to_string_lossy();
    assert!(display.starts_with("~/"), "{display}");
    assert!(!display.contains(home.as_ref()));
}

#[test]
fn run_with_args_handles_help_terminal_json_and_bad_usage_without_full_doctor() {
    assert_eq!(run_with_args(&["--help".to_owned()]), 0);
    assert_eq!(
        run_with_args(&["privacy".to_owned(), "--help".to_owned()]),
        0
    );
    assert_eq!(
        run_with_args(&["terminal".to_owned(), "--help".to_owned()]),
        0
    );
    assert_eq!(
        run_with_args(&["terminal".to_owned(), "--json".to_owned()]),
        0
    );
    assert_eq!(run_with_args(&["--bogus".to_owned()]), 2);
}
