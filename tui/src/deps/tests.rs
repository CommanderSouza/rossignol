use super::*;

#[test]
fn hint_names_each_missing_tool() {
    let h = install_hint(&["mpv", "yt-dlp"]);
    assert!(h.contains("mpv"));
    assert!(h.contains("yt-dlp"));
}

#[test]
fn ffmpeg_is_download_only_and_never_a_startup_requirement() {
    // ffmpeg is a known tool tagged download-only…
    let need = TOOLS.iter().find(|(b, _)| *b == "ffmpeg").map(|(_, n)| *n);
    assert_eq!(need, Some(Need::Downloads));
    // …so it can never appear in the startup preflight, which is Core-only —
    // regardless of whether ffmpeg happens to be installed on this machine.
    assert!(!missing().contains(&"ffmpeg"));
}
