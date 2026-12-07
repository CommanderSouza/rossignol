
use super::*;

#[test]
fn test_dirs_stay_inside_the_process_sandbox() {
    // Under cfg(test) with no env override, every base dir must resolve inside the
    // per-process temp sandbox — never the real user directories.
    let base = test_base();
    for dir in [config_dir(), data_dir(), cache_dir()] {
        let dir = dir.expect("test dirs are always Some");
        assert!(
            dir.starts_with(&base),
            "{dir:?} escaped the test sandbox {base:?}"
        );
    }
}

#[test]
fn config_data_cache_are_distinct_subdirs() {
    assert_ne!(config_dir(), data_dir());
    assert_ne!(data_dir(), cache_dir());
}

#[test]
fn local_index_uses_the_central_test_data_directory() {
    assert_eq!(local_index_data_dir(), data_dir());
}

#[test]
fn scoped_override_does_not_escape_to_parallel_path_readers() {
    let base = test_base();
    let overridden = base.join("scoped-data-override");
    let value = overridden.to_string_lossy().into_owned();

    crate::test_util::env::with_var("ROSSIGNOL_DATA_DIR", Some(value.as_str()), || {
        assert_eq!(data_dir(), Some(overridden.clone()));
        assert_eq!(local_index_data_dir(), Some(overridden.clone()));

        let parallel = std::thread::spawn(data_dir)
            .join()
            .expect("parallel path reader should not panic");
        assert_eq!(parallel, Some(base.join("data")));
    });

    assert_eq!(data_dir(), Some(base.join("data")));
}
