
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
fn ytdlp_user_config_opt_in_is_exact_trimmed_one() {
    assert!(!respect_user_ytdlp_config(None));
    assert!(respect_user_ytdlp_config(Some("1")));
    assert!(respect_user_ytdlp_config(Some(" 1 ")));
    assert!(!respect_user_ytdlp_config(Some("0")));
    assert!(!respect_user_ytdlp_config(Some("")));
    assert!(!respect_user_ytdlp_config(Some("true")));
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
fn ytdlp_failure_detail_formats_class_and_last_line() {
    let detail =
        ytdlp_failure_detail(b"WARNING: ignored\nERROR: HTTP Error 429: Too Many Requests\n");
    assert_eq!(
        detail,
        " (rate-limited by YouTube; ERROR: HTTP Error 429: Too Many Requests)"
    );

    assert_eq!(
        ytdlp_failure_detail(b"ERROR: completely new failure\n"),
        " (ERROR: completely new failure)"
    );
    assert_eq!(
        ytdlp_failure_detail(b"ERROR: Sign in to confirm you're not a bot\n"),
        " (YouTube bot check \u{2014} sign-in cookies may be needed; ERROR: Sign in to confirm you're not a bot)"
    );
    assert_eq!(ytdlp_failure_detail(b"\n \n"), "");

    let long = format!("ERROR: {}", "x".repeat(250));
    let detail = ytdlp_failure_detail(long.as_bytes());
    assert_eq!(detail.len(), " (".len() + 200 + ")".len());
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
fn a_ytdlp_without_the_option_never_receives_it() {
    // yt-dlp 2025.04.30 accepts `--ignore-config --js-runtimes node --version` (the early
    // `--version` path short-circuits) and then fails every real invocation with
    // `no such option: --js-runtimes`. Search and downloads must degrade instead.
    for runtime in [JsRuntime::Node, JsRuntime::Bun, JsRuntime::QuickJs] {
        assert_eq!(
            ytdlp_js_runtime_args_for(Some(runtime), false),
            None,
            "{runtime:?} must not be wired into an unsupporting yt-dlp"
        );
        assert_eq!(mpv_ytdl_js_runtime_arg_for(Some(runtime), false), None);
    }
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
fn js_runtime_versions_are_parsed_from_common_binaries() {
    assert_eq!(
        parse_js_runtime_version(JsRuntime::Deno, "deno 2.3.0\nv8 14.0\n").as_deref(),
        Some("2.3.0")
    );
    assert_eq!(
        parse_js_runtime_version(JsRuntime::Node, "v22.11.0\n").as_deref(),
        Some("22.11.0")
    );
    assert_eq!(
        parse_js_runtime_version(JsRuntime::Bun, "1.3.14\n").as_deref(),
        Some("1.3.14")
    );
    assert_eq!(
        parse_js_runtime_version(JsRuntime::QuickJs, "QuickJS version 2025-04-26\n").as_deref(),
        Some("2025.04.26")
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

#[test]
fn js_runtime_selection_skips_unsupported_candidates() {
    let probes = vec![
        JsRuntimeProbe {
            runtime: JsRuntime::Deno,
            path: PathBuf::from("/bin/deno"),
            version: Some("2.2.9".to_owned()),
            supported: false,
            reason: Some("requires deno >= 2.3.0"),
        },
        JsRuntimeProbe {
            runtime: JsRuntime::Node,
            path: PathBuf::from("/bin/node"),
            version: Some("22.0.0".to_owned()),
            supported: true,
            reason: None,
        },
    ];
    assert_eq!(select_supported_js_runtime(&probes), Some(JsRuntime::Node));
}
