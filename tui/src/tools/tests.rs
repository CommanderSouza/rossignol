use super::*;

#[test]
fn version_compare_orders_numerically_not_lexically() {
    use Ordering::*;
    let table = [
        ("2025.04.30", "2026.06.09", Less),
        ("2026.06.09", "2026.06.09", Equal),
        ("2026.06.10", "2026.06.09", Greater),
        // A nightly (4 segments) is newer than the stable tag it was cut from.
        ("2026.06.09.233015", "2026.06.09", Greater),
        ("2026.06.09", "2026.06.09.233015", Less),
        // Numeric compare: .9 < .10 (lexicographic would say Greater).
        ("2026.06.9", "2026.06.10", Less),
        // Garbage loses to anything real.
        ("garbage", "2020.01.01", Less),
    ];
    for (a, b, want) in table {
        assert_eq!(compare_versions(a, b), want, "{a} vs {b}");
    }
}

#[test]
fn playback_failure_classification_splits_recovery_policies() {
    use PlaybackFailureClass as C;

    let cases = [
        (
            "mpv could not play this track (unrecognized file format)",
            C::Extraction,
        ),
        (
            "mpv could not play this track (HTTP error 403 Forbidden)",
            C::Http403,
        ),
        (
            "mpv could not play this track (HTTP Error 429: Too Many Requests)",
            C::RateLimited,
        ),
        (
            "mpv could not play this track (connection timed out)",
            C::Network,
        ),
        ("mpv could not play this track", C::Unknown),
    ];

    for (error, expected) in cases {
        assert_eq!(classify_playback_failure(error), expected, "{error}");
    }
}

#[test]
fn ytdlp_failure_classification_matches_expected_classes() {
    let cases = [
        (
            "ERROR: [youtube] abc: Sign in to confirm you're not a bot",
            "YouTube bot check — sign-in cookies may be needed",
        ),
        (
            "ERROR: login required to watch this video",
            "sign-in required",
        ),
        (
            "ERROR: [youtube] abc: Sign in to confirm your age. Use --cookies for the authentication.",
            "sign-in required",
        ),
        (
            "ERROR: This video is not available in your country",
            "geo-blocked",
        ),
        (
            "ERROR: requested format is not available",
            "no playable format (yt-dlp may be stale)",
        ),
        (
            "WARNING: nsig extraction failed: JS runtime not found",
            "JS runtime problem (install deno or node)",
        ),
        (
            "ERROR: HTTP Error 429: Too Many Requests",
            "rate-limited by YouTube",
        ),
        ("ERROR: urlopen error timed out", "network error"),
        (
            "ERROR: ffmpeg postprocess failed while converting",
            "ffmpeg/post-processing failure",
        ),
    ];
    for (stderr, expected) in cases {
        assert_eq!(classify_ytdlp_failure(stderr), Some(expected), "{stderr}");
    }
    assert_eq!(classify_ytdlp_failure("ERROR: something surprising"), None);
}

#[test]
fn js_runtime_args_are_consistent_for_direct_ytdlp_and_mpv_hook() {
    assert_eq!(js_runtimes_flag_for(Some(JsRuntime::Deno)), None);
    assert_eq!(
        ytdlp_js_runtime_args_for(Some(JsRuntime::Node), true),
        Some(["--js-runtimes", "node"])
    );
    assert_eq!(
        ytdlp_js_runtime_args_for(Some(JsRuntime::Bun), true),
        Some(["--js-runtimes", "bun"])
    );
    assert_eq!(
        ytdlp_js_runtime_args_for(Some(JsRuntime::QuickJs), true),
        Some(["--js-runtimes", "quickjs"])
    );
    assert_eq!(ytdlp_js_runtime_args_for(None, true), None);
    assert_eq!(
        mpv_ytdl_js_runtime_arg_for(Some(JsRuntime::Node), true).as_deref(),
        Some("--ytdl-raw-options-append=js-runtimes=node")
    );
    assert_eq!(
        mpv_ytdl_js_runtime_arg_for(Some(JsRuntime::Deno), true),
        None
    );
}

#[test]
fn mpv_ytdl_raw_options_exclude_tv_clients_only_with_cookies() {
    let with_cookies = mpv_ytdl_raw_option_args(Some(Path::new("/tmp/cookies.txt")));
    assert!(
        with_cookies
            .iter()
            .any(|a| a.contains("cookies=/tmp/cookies.txt")),
        "{with_cookies:?}"
    );
    assert!(
        with_cookies.iter().any(|a| {
            a.contains("extractor-args=")
                && a.contains("player_client=default,-tv,-tv_downgraded,-tv_simply")
        }),
        "cookie auth must exclude TVHTML5 clients to avoid CDN 403s: {with_cookies:?}"
    );

    let anonymous = mpv_ytdl_raw_option_args(None);
    assert!(
        anonymous
            .iter()
            .all(|a| !a.contains("extractor-args=") && !a.contains("cookies=")),
        "anonymous playback must not force a player client: {anonymous:?}"
    );
}

#[test]
fn js_runtime_support_enforces_current_yt_dlp_bounds() {
    assert_eq!(
        js_runtime_support(JsRuntime::Deno, Some("2.2.9"), ""),
        (false, Some("requires deno >= 2.3.0"))
    );
    assert_eq!(
        js_runtime_support(JsRuntime::Deno, Some("2.3.0"), ""),
        (true, None)
    );
    assert_eq!(
        js_runtime_support(JsRuntime::Node, Some("20.19.4"), ""),
        (false, Some("requires node >= 22.0.0"))
    );
    assert_eq!(
        js_runtime_support(JsRuntime::Node, Some("22.0.0"), ""),
        (true, None)
    );
    assert_eq!(
        js_runtime_support(JsRuntime::Bun, Some("1.2.10"), ""),
        (false, Some("requires bun >= 1.2.11"))
    );
    assert_eq!(
        js_runtime_support(JsRuntime::Bun, Some("1.2.11"), ""),
        (true, None)
    );
    assert_eq!(
        js_runtime_support(JsRuntime::Bun, Some("1.3.15"), ""),
        (false, Some("requires bun <= 1.3.14"))
    );
    assert_eq!(
        js_runtime_support(JsRuntime::QuickJs, Some("2023.12.8"), ""),
        (false, Some("requires quickjs >= 2023.12.9"))
    );
    assert_eq!(
        js_runtime_support(JsRuntime::QuickJs, Some("2023.12.9"), ""),
        (true, None)
    );
    assert_eq!(
        js_runtime_support(JsRuntime::QuickJs, None, "quickjs-ng 0.10.0"),
        (true, None)
    );
}
