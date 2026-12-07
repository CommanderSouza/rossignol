use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

#[tokio::test]
async fn resolve_url_uses_fake_ytdlp_stdout() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let fake = write_executable(
        &dir,
        "yt-dlp",
        "#!/bin/sh\nprintf '%s\\n' 'https://cdn.example/audio.m4a'\n",
    );

    let resolved = resolve_url_with_program(
        fake.to_str().unwrap(),
        "https://music.youtube.com/watch?v=abc123",
        None,
    )
    .await;

    assert_eq!(
        resolved.stream_url.as_deref(),
        Some("https://cdn.example/audio.m4a")
    );
    let _ = fs::remove_dir_all(dir);
}

#[tokio::test]
async fn resolve_url_passes_cookie_file_to_ytdlp() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let args_log = dir.join("args.txt");
    let cookies = dir.join("cookies.txt");
    fs::write(&cookies, "# Netscape HTTP Cookie File\n").unwrap();
    let fake = write_executable(
        &dir,
        "yt-dlp",
        &format!(
            "#!/bin/sh\nfor arg do printf '%s\\n' \"$arg\"; done > '{}'\nprintf '%s\\n' 'https://cdn.example/audio.m4a'\n",
            args_log.display()
        ),
    );

    let resolved = resolve_url_with_program(
        fake.to_str().unwrap(),
        "https://music.youtube.com/watch?v=abc123",
        Some(cookies.as_path()),
    )
    .await;

    assert_eq!(
        resolved.stream_url.as_deref(),
        Some("https://cdn.example/audio.m4a")
    );
    let args: Vec<String> = fs::read_to_string(&args_log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let cookie_arg = cookies.to_string_lossy().into_owned();
    assert!(args.iter().any(|arg| arg == "--cookies"));
    assert!(args.iter().any(|arg| arg == &cookie_arg));
    let _ = fs::remove_dir_all(dir);
}

#[tokio::test]
async fn resolve_url_rejects_non_http_scheme() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    // A broken/hostile yt-dlp emitting a local path or file: URL must not reach mpv.
    let fake = write_executable(
        &dir,
        "yt-dlp",
        "#!/bin/sh\nprintf '%s\\n' 'file:///etc/passwd'\n",
    );
    let resolved =
        resolve_url_with_program(fake.to_str().unwrap(), "https://x/watch?v=abc123", None).await;
    assert_eq!(resolved.stream_url, None, "non-http scheme is rejected");
    let _ = fs::remove_dir_all(dir);
}

#[tokio::test]
async fn resolve_url_flags_rejected_cookies_even_when_it_resolves() {
    let dir = temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let cookies = dir.join("cookies.txt");
    fs::write(&cookies, "# Netscape HTTP Cookie File\n").unwrap();
    let fake = write_executable(
        &dir,
        "yt-dlp",
        "#!/bin/sh\necho 'WARNING: [youtube] The provided YouTube account cookies are no longer valid. They have likely been rotated in the browser as a security measure.' >&2\nprintf '%s\\n' 'https://cdn.example/audio.m4a'\n",
    );
    let watch = "https://music.youtube.com/watch?v=abc123";

    let with_cookies =
        resolve_url_with_program(fake.to_str().unwrap(), watch, Some(cookies.as_path())).await;
    assert_eq!(
        with_cookies.stream_url.as_deref(),
        Some("https://cdn.example/audio.m4a")
    );
    assert!(with_cookies.cookies_rejected);

    let anonymous = resolve_url_with_program(fake.to_str().unwrap(), watch, None).await;
    assert!(
        !anonymous.cookies_rejected,
        "without a cookie file the warning cannot be about ours"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn stream_url_guard_allows_http_and_rejects_junk() {
    assert!(is_acceptable_stream_url("https://cdn.example/a.m4a"));
    assert!(is_acceptable_stream_url("HTTP://cdn.example/a.m4a"));
    assert!(!is_acceptable_stream_url("file:///etc/passwd"));
    assert!(!is_acceptable_stream_url("data:audio/mp3;base64,AAAA"));
    assert!(!is_acceptable_stream_url("/local/path.m4a"));
    assert!(!is_acceptable_stream_url("https://a\x1b.example/x"));
    assert!(!is_acceptable_stream_url(""));
}

fn write_executable(dir: &std::path::Path, name: &str, contents: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, contents).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn temp_dir() -> PathBuf {
    // A per-call sequence, not just a timestamp: these tests start simultaneously and
    // coarse clocks can collide — two tests sharing a dir overwrite each other's fake
    // `yt-dlp`.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "rossignol-resolver-test-{}-{nanos}-{seq}",
        std::process::id()
    ))
}
