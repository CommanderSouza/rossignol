
use super::*;

#[test]
fn overrides_are_used_and_read_only_owners_receive_no_write_root() {
    let base = std::env::temp_dir().join(format!("rossignol-runtime-paths-{}", std::process::id()));
    let data = base.join("data-override");
    let cache = base.join("cache-override");
    let data_env = data.to_string_lossy().into_owned();
    let cache_env = cache.to_string_lossy().into_owned();

    crate::test_util::env::with_vars(
        &[
            ("ROSSIGNOL_DATA_DIR", Some(data_env.as_str())),
            ("ROSSIGNOL_CACHE_DIR", Some(cache_env.as_str())),
        ],
        || {
            assert_eq!(
                resolve(false),
                TerminalRuntimePaths {
                    data_dir: Some(data.clone()),
                    writable_data_dir: Some(data.clone()),
                    writable_cache_dir: Some(cache.clone()),
                }
            );
            assert_eq!(
                resolve(true),
                TerminalRuntimePaths {
                    data_dir: Some(data.clone()),
                    writable_data_dir: None,
                    writable_cache_dir: None,
                },
                "an observational instance may read data but cannot receive a write path"
            );
        },
    );
}
