
use super::*;

#[test]
fn normalization_is_cjk_safe_and_keeps_recording_versions() {
    assert_eq!(normalize("ＴＴ"), "tt");
    assert_eq!(normalize("사건의 지평선"), "사건의 지평선");
    assert_eq!(normalize_stripped("Celebrity (Official MV)"), "celebrity");
    assert_eq!(normalize_stripped("Song (Live)"), "song live");
    assert_eq!(normalize_stripped("Song (Remix)"), "song remix");
    assert_eq!(
        normalize_stripped("Song (Instrumental)"),
        "song instrumental"
    );
}

#[test]
fn explicit_version_mismatches_fail_closed_without_misreading_plain_words() {
    assert!(versions_compatible("Live Forever", "Live Forever"));
    assert!(versions_compatible("Song (Live)", "Song - Live at Seoul"));
    assert!(!versions_compatible("Song", "Song (Live)"));
    assert!(!versions_compatible("Song (Remix)", "Song"));
    assert!(!versions_compatible("Song", "Song (Instrumental)"));
    assert!(!versions_compatible("Song", "Song (Cover)"));
    assert!(!versions_compatible(
        "Love Story (Taylor's Version)",
        "Love Story"
    ));
}
