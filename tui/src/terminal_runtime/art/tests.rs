use crate::test_util::env::with_vars;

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
