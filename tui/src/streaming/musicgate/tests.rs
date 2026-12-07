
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
fn word_boundary_passes_chain_reaction() {
    // "Chain Reaction" contains the substring "reaction" but is a real song — must pass.
    assert_eq!(non_music_reason("Chain Reaction", "Diana Ross"), None);
    assert_eq!(non_music_reason("Overreaction", "Band"), None);
    assert_eq!(non_music_reason("Reactor", "Band"), None);
}

#[test]
fn rejects_podcast_in_title_and_channel() {
    assert_eq!(
        non_music_reason("The Joe Show Podcast #12", "Some Channel"),
        Some("podcast")
    );
    assert_eq!(
        non_music_reason("Episode 5", "The Music Podcast"),
        Some("podcast channel")
    );
}

#[test]
fn rejects_tutorial_interview_vlog() {
    assert_eq!(
        non_music_reason("Guitar Tutorial for Beginners", "X"),
        Some("tutorial")
    );
    assert_eq!(non_music_reason("How to play piano", "X"), Some("tutorial"));
    assert_eq!(
        non_music_reason("Exclusive Interview", "X"),
        Some("interview")
    );
    assert_eq!(non_music_reason("Tour Vlog day 3", "X"), Some("vlog"));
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

#[test]
fn gimmick_passes_legitimate_versions() {
    // Slowed-only, instrumental, live, acoustic stay (soft-penalized elsewhere, never hard).
    assert_eq!(gimmick_reason("Song (Slowed)"), None);
    assert_eq!(gimmick_reason("Song (Instrumental)"), None);
    assert_eq!(gimmick_reason("Song (Live at Wembley)"), None);
    assert_eq!(gimmick_reason("Song (Acoustic)"), None);
}

#[test]
fn music_tier_ranks_official_over_plain() {
    // Trusted channel = top tier regardless of title.
    assert_eq!(music_tier_score("Anything", "Radiohead - Topic"), 1.0);
    assert_eq!(music_tier_score("whatever", "ArianaGrandeVevo"), 1.0);
    // Explicit "official …" titles = strong tier.
    assert_eq!(music_tier_score("Song (Official Audio)", "Band"), 0.7);
    assert_eq!(music_tier_score("Song (Official Music Video)", "Band"), 0.7);
    // Weaker music markers = mid tier.
    assert_eq!(music_tier_score("Song (Lyric Video)", "Band"), 0.4);
    assert_eq!(music_tier_score("Song MV", "Band"), 0.4);
    // A plain upload earns no bonus.
    assert_eq!(music_tier_score("Just A Song", "Random User"), 0.0);
}

#[test]
fn trusted_channel_detection() {
    assert!(is_trusted_music_channel("Radiohead - Topic"));
    assert!(is_trusted_music_channel("ArianaGrandeVevo"));
    assert!(!is_trusted_music_channel("Some Reaction Channel"));
}
