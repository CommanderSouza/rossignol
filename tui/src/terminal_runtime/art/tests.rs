
use crate::test_util::env::{with_var, with_vars};
use ratatui_image::picker::ProtocolType;

use super::*;

const TERMINAL_ENV: &[(&str, Option<&str>)] = &[
    ("KITTY_WINDOW_ID", None),
    ("WEZTERM_EXECUTABLE", None),
    ("KONSOLE_VERSION", None),
    ("WT_SESSION", None),
    ("TERM", None),
    ("TERM_PROGRAM", None),
];

fn with_terminal_env<T>(vars: &[(&str, Option<&str>)], f: impl FnOnce() -> T) -> T {
    let mut scoped = TERMINAL_ENV.to_vec();
    scoped.extend_from_slice(vars);
    with_vars(&scoped, f)
}

#[test]
fn art_cache_uses_the_override_and_read_only_access_never_creates_it() {
    let mut suffix = [0_u8; 8];
    getrandom::fill(&mut suffix).unwrap();
    let suffix = suffix
        .into_iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let cache = std::env::temp_dir().join(format!(
        "rossignol-art-cache-{}-{suffix}",
        std::process::id()
    ));
    let cache_env = cache.to_string_lossy().into_owned();

    with_terminal_env(&[("ROSSIGNOL_CACHE_DIR", Some(cache_env.as_str()))], || {
        assert_eq!(
            art_picker_cache_path(),
            Some(cache.join("art-picker.cache"))
        );
        store_halfblocks_art_picker_cache(&crate::persist::PersistenceAccess::ReadOnly {
            reason: std::sync::Arc::from("test observational owner"),
        });
        assert!(
            !cache.exists(),
            "read-only art probing must not create the overridden cache root"
        );

        store_halfblocks_art_picker_cache(&crate::persist::PersistenceAccess::Writable);
        assert!(cache.join("art-picker.cache").is_file());
    });
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn image_protocol_override_accepts_supported_protocol_names() {
    assert_eq!(
        parse_image_protocol_override("halfblocks"),
        Some(ProtocolType::Halfblocks)
    );
    assert_eq!(
        parse_image_protocol_override("sixel"),
        Some(ProtocolType::Sixel)
    );
    assert_eq!(
        parse_image_protocol_override("kitty"),
        Some(ProtocolType::Kitty)
    );
    assert_eq!(
        parse_image_protocol_override("iterm2"),
        Some(ProtocolType::Iterm2)
    );
    assert_eq!(
        parse_image_protocol_override("  SIXEL  "),
        Some(ProtocolType::Sixel)
    );
    assert_eq!(parse_image_protocol_override("bad"), None);
}

#[test]
fn image_protocol_override_reads_environment_exactly() {
    with_var("ROSSIGNOL_IMAGE_PROTOCOL", Some("kitty"), || {
        assert_eq!(image_protocol_override(), Some(ProtocolType::Kitty));
    });
    with_var("ROSSIGNOL_IMAGE_PROTOCOL", Some("unsupported"), || {
        assert_eq!(image_protocol_override(), None);
    });
    with_var("ROSSIGNOL_IMAGE_PROTOCOL", None, || {
        assert_eq!(image_protocol_override(), None);
    });
}

#[test]
fn terminal_native_image_hints_follow_known_env_vars() {
    with_terminal_env(&[], || assert!(!terminal_has_native_image_hint()));

    with_terminal_env(&[("KITTY_WINDOW_ID", Some("1"))], || {
        assert!(terminal_has_native_image_hint());
    });
    with_terminal_env(&[("TERM", Some("xterm-kitty"))], || {
        assert!(terminal_has_native_image_hint());
    });
    with_terminal_env(&[("WT_SESSION", Some("1"))], || {
        assert!(terminal_has_native_image_hint());
    });
    with_terminal_env(&[("TERM", Some("foot"))], || {
        assert!(terminal_has_native_image_hint());
    });
    with_terminal_env(&[("TERM", Some("mintty"))], || {
        assert!(terminal_has_native_image_hint());
    });
    with_terminal_env(&[("TERM", Some("mlterm"))], || {
        assert!(terminal_has_native_image_hint());
    });
    with_terminal_env(&[("TERM", Some("rio"))], || {
        assert!(terminal_has_native_image_hint());
    });
    with_terminal_env(&[("TERM", Some("contour"))], || {
        assert!(terminal_has_native_image_hint());
    });
    with_terminal_env(&[("TERM_PROGRAM", Some("WezTerm"))], || {
        assert!(terminal_has_native_image_hint());
    });
    with_terminal_env(&[("TERM_PROGRAM", Some("iTerm.app"))], || {
        assert!(terminal_has_native_image_hint());
    });
    with_terminal_env(&[("TERM_PROGRAM", Some("plain-terminal"))], || {
        assert!(!terminal_has_native_image_hint());
    });
}

#[test]
fn terminal_image_probe_timeout_only_extends_for_native_hints() {
    assert_eq!(
        terminal_image_probe_timeout(false),
        Duration::from_millis(250)
    );
    assert_eq!(
        terminal_image_probe_timeout(true),
        Duration::from_millis(700)
    );
}

#[test]
fn image_probe_timeout_is_clamped_to_the_shared_startup_deadline() {
    let now = Instant::now();
    assert_eq!(
        terminal_probe_timeout_until(
            Duration::from_millis(700),
            Some(now + Duration::from_millis(125)),
            now,
        ),
        Some(Duration::from_millis(125))
    );
    assert_eq!(
        terminal_probe_timeout_until(Duration::from_millis(250), Some(now), now),
        None
    );
    assert_eq!(
        terminal_probe_timeout_until(Duration::from_millis(250), None, now),
        Some(Duration::from_millis(250))
    );
}

#[test]
fn trusted_protocol_hint_uses_only_strong_native_hints() {
    with_terminal_env(&[], || assert_eq!(trusted_protocol_hint(), None));

    with_terminal_env(&[("KITTY_WINDOW_ID", Some("1"))], || {
        assert_eq!(trusted_protocol_hint(), Some(ProtocolType::Kitty));
    });
    with_terminal_env(&[("TERM", Some("xterm-kitty"))], || {
        assert_eq!(trusted_protocol_hint(), Some(ProtocolType::Kitty));
    });
    with_terminal_env(&[("TERM", Some("ghostty"))], || {
        assert_eq!(trusted_protocol_hint(), Some(ProtocolType::Kitty));
    });
    with_terminal_env(&[("TERM_PROGRAM", Some("iTerm.app"))], || {
        assert_eq!(trusted_protocol_hint(), Some(ProtocolType::Iterm2));
    });
    with_terminal_env(&[("WT_SESSION", Some("1"))], || {
        assert_eq!(trusted_protocol_hint(), None);
    });
    with_terminal_env(&[("TERM", Some("foot"))], || {
        assert_eq!(trusted_protocol_hint(), None);
    });
}

#[test]
fn terminal_probe_cache_key_changes_with_relevant_environment() {
    let base = with_var("ROSSIGNOL_IMAGE_PROTOCOL", None, terminal_probe_cache_key);
    with_var("ROSSIGNOL_IMAGE_PROTOCOL", Some("sixel"), || {
        assert_ne!(terminal_probe_cache_key(), base);
    });
}

#[test]
fn env_nonempty_distinguishes_absent_empty_and_present() {
    with_var("ROSSIGNOL_TEST_ENV_NONEMPTY", None, || {
        assert!(!env_nonempty("ROSSIGNOL_TEST_ENV_NONEMPTY"));
    });
    with_var("ROSSIGNOL_TEST_ENV_NONEMPTY", Some(""), || {
        assert!(!env_nonempty("ROSSIGNOL_TEST_ENV_NONEMPTY"));
    });
    with_var("ROSSIGNOL_TEST_ENV_NONEMPTY", Some("1"), || {
        assert!(env_nonempty("ROSSIGNOL_TEST_ENV_NONEMPTY"));
    });
}
