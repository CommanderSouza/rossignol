use super::*;

#[test]
fn rejects_reaction_video() {
    assert_eq!(
        non_music_reason("Artist - Song (Reaction)", "Reactor"),
        Some("reaction video")
    );
    assert_eq!(
        non_music_reason("My reaction to this", "X"),
        Some("reaction video")
    );
}

#[test]
fn rejects_shorts() {
    assert_eq!(
        non_music_reason("Cool dance #shorts", "X"),
        Some("youtube shorts")
    );
}

#[test]
fn trusted_channel_bypasses_keyword() {
    // A topic / VEVO channel is pre-curated music: any keyword hit is a false positive.
    assert_eq!(non_music_reason("Interview", "Radiohead - Topic"), None);
    assert_eq!(non_music_reason("Reaction", "TaylorSwiftVEVO"), None);
}

#[test]
fn passes_real_song_titles() {
    let titles = [
        ("Bohemian Rhapsody", "Queen"),
        ("Everything", "The Black Skirts"),
        ("News", "Paramore"),      // "news" deliberately excluded
        ("Under Review", "Band"),  // "review" deliberately excluded
        ("Live Forever", "Oasis"), // "live" stays soft, not a hard reject
        ("Editorial", "Artist"),   // "edit" deliberately excluded
    ];
    for (t, c) in titles {
        assert_eq!(non_music_reason(t, c), None, "{t} should pass");
    }
}

#[test]
fn gimmick_rejects_altered_versions() {
    assert_eq!(gimmick_reason("Song (Nightcore)"), Some("nightcore"));
    assert_eq!(gimmick_reason("Song (Sped Up)"), Some("sped up"));
    assert_eq!(
        gimmick_reason("Song (Slowed + Reverb)"),
        Some("slowed reverb")
    );
    assert_eq!(gimmick_reason("Song (Karaoke Version)"), Some("karaoke"));
    assert_eq!(gimmick_reason("Song (8D Audio)"), Some("8d audio"));
}
