use super::*;

fn temp_cache_path(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir()
        .join(format!(
            "rossignol-mpv-probe-cache-{label}-{}-{seq}",
            std::process::id()
        ))
        .join(CACHE_FILE_NAME)
}

#[test]
fn flag_and_lifeline_round_trip_and_invalidate_on_stamp_change() {
    let cache_file = temp_cache_path("round-trip");
    let dir = cache_file.parent().unwrap().to_path_buf();
    let stamp_v1 = BinaryStamp {
        path: "/usr/bin/mpv".to_owned(),
        mtime_unix: 100,
        mtime_nanos: 123_456_789,
        len: 4096,
    };
    let stamp_same_sec_diff_nanos = BinaryStamp {
        path: "/usr/bin/mpv".to_owned(),
        mtime_unix: 100,
        mtime_nanos: 987_654_321,
        len: 4096,
    };
    let stamp_v2 = BinaryStamp {
        path: "/usr/bin/mpv".to_owned(),
        mtime_unix: 200,
        mtime_nanos: 0,
        len: 4096,
    };

    assert_eq!(
        lookup_flag_at(&cache_file, &stamp_v1, "--example-flag="),
        None
    );
    assert_eq!(lookup_lifeline_at(&cache_file, &stamp_v1), None);

    store_flag_at(&cache_file, stamp_v1.clone(), "--example-flag=", true);
    store_flag_at(&cache_file, stamp_v1.clone(), "--media-controls=no", false);
    store_lifeline_at(&cache_file, stamp_v1.clone(), true);

    assert_eq!(
        lookup_flag_at(&cache_file, &stamp_v1, "--example-flag="),
        Some(true)
    );
    assert_eq!(
        lookup_flag_at(&cache_file, &stamp_v1, "--media-controls=no"),
        Some(false)
    );
    assert_eq!(lookup_lifeline_at(&cache_file, &stamp_v1), Some(true));

    // Equal-length replacement within the same second invalidates via subsecond precision.
    assert_eq!(
        lookup_flag_at(&cache_file, &stamp_same_sec_diff_nanos, "--example-flag="),
        None
    );
    assert_eq!(
        lookup_lifeline_at(&cache_file, &stamp_same_sec_diff_nanos),
        None
    );

    // Upgrading the binary (different mtime/len) invalidates cached answers.
    assert_eq!(
        lookup_flag_at(&cache_file, &stamp_v2, "--example-flag="),
        None
    );
    assert_eq!(lookup_lifeline_at(&cache_file, &stamp_v2), None);

    let _ = std::fs::remove_dir_all(dir);
}
