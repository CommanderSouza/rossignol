
use super::*;

/// An override that silently failed to apply would leave every caller sharing the sandbox
/// again while still passing, so assert the redirection rather than assuming it.
#[test]
fn isolated_data_dir_redirects_and_differs_per_call() {
    let shared = crate::paths::data_dir().expect("sandboxed data dir");

    let first = with_isolated_data_dir("selftest", || {
        let dir = crate::paths::data_dir().expect("isolated data dir");
        assert_ne!(dir, shared, "the override did not take effect");
        assert_eq!(
            crate::playlists::playlists_path().expect("playlists path"),
            dir.join("playlists.json"),
            "playlists.json must follow the override"
        );
        dir
    });

    let second = with_isolated_data_dir("selftest", || {
        crate::paths::data_dir().expect("isolated dir")
    });
    assert_ne!(first, second, "two calls must not share a directory");
    assert_eq!(
        crate::paths::data_dir(),
        Some(shared),
        "the override must not outlive its scope"
    );
}

/// `session.json` lives under the cache dir, not the data dir. Isolating only the data half
/// left every parity test writing one shared file, and on Windows a failed write there turns
/// an engine command into `durability_unconfirmed` while the App still reports success.
#[test]
fn isolated_scope_moves_the_session_cache_too() {
    let shared = crate::session::session_cache_path().expect("sandboxed session path");

    let first = with_isolated_data_dir("selftest-cache", || {
        let cache = crate::paths::cache_dir().expect("isolated cache dir");
        let path = crate::session::session_cache_path().expect("isolated session path");
        assert_ne!(path, shared, "session.json did not follow the override");
        assert_eq!(
            path,
            cache.join("session.json"),
            "session.json must resolve inside the isolated cache dir"
        );
        path
    });

    let second = with_isolated_data_dir("selftest-cache", || {
        crate::session::session_cache_path().expect("isolated session path")
    });
    assert_ne!(first, second, "two calls must not share a session file");
    assert_eq!(
        crate::session::session_cache_path(),
        Some(shared),
        "the override must not outlive its scope"
    );
}

/// The whole point of the helper is that a duplicate label stops being a collision, so assert
/// the duplicate case rather than the easy one where the labels already differ.
#[test]
fn isolated_socket_paths_differ_even_for_one_repeated_label() {
    let first = isolated_socket_path("selftest-socket");
    let second = isolated_socket_path("selftest-socket");
    assert_ne!(first, second, "two calls must not share a socket path");
}

/// A path over `sun_path` fails at bind, not here, so a silent overflow would only surface as
/// an unrelated-looking macOS failure. Asserts the budget the code promises, not the platform
/// cap it sits under, so shrinking headroom cannot pass unnoticed. The non-ASCII label is the
/// case that catches spending a byte budget a character at a time.
#[test]
fn isolated_socket_path_spends_no_more_than_its_budget() {
    // With nothing left to truncate the helper cannot get under the budget on a temp dir long
    // enough to blow it unaided, so that length is the honest floor to compare against.
    let floor = isolated_socket_path("").len();

    for label in ["x".repeat(200), "재생큐".repeat(60)] {
        let path = isolated_socket_path(&label);
        assert!(
            path.len() <= MAX_SOCKET_PATH_LEN.max(floor),
            "truncation overshot the {MAX_SOCKET_PATH_LEN}-byte budget: {} bytes for {path}",
            path.len()
        );
    }
}

/// Truncation may eat the label, but never the counter that makes the path unique.
#[test]
fn isolated_socket_path_keeps_the_counter_when_the_label_is_truncated() {
    let first = isolated_socket_path(&"x".repeat(200));
    let second = isolated_socket_path(&"x".repeat(200));
    assert_ne!(
        first, second,
        "truncation dropped the unique part instead of the label"
    );
}

#[test]
fn unique_socket_tags_never_repeat() {
    let tags: std::collections::HashSet<String> =
        (0..64).map(|_| unique_socket_tag("selftest")).collect();
    assert_eq!(tags.len(), 64, "the shared counter handed out a duplicate");
}

#[test]
fn block_on_isolated_applies_the_override_inside_the_future() {
    let shared = crate::paths::data_dir().expect("sandboxed data dir");
    let inside = block_on_isolated("selftest-async", async {
        crate::paths::data_dir().expect("isolated data dir")
    });
    assert_ne!(inside, shared, "the future ran outside the override scope");
}
