use super::*;

#[test]
fn metadata_sanitizer_handles_deterministic_fuzz_corpus() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..512 {
        let mut raw = String::new();
        for _ in 0..420 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            raw.push(match state % 12 {
                0 => '\n',
                1 => '\r',
                2 => '\t',
                3 => '\u{202e}',
                4 => '\u{2066}',
                5 => '\u{200d}',
                6 => '한',
                7 => 'é',
                _ => char::from_u32(0x20 + (state % 0x5f) as u32).unwrap(),
            });
        }
        let clean = sanitize_metadata_text(&raw, 37);
        assert!(clean.chars().count() <= 37);
        assert!(!clean.chars().any(char::is_control));
        assert!(!clean.chars().any(is_forbidden_metadata_char));
    }
}

#[test]
fn playable_url_validator_accepts_public_http_urls() {
    let url = validate_playable_url(
        SearchSource::RadioBrowser,
        " HTTPS://Example.com/audio.mp3 ",
    )
    .expect("public https URL should be accepted");
    assert_eq!(url, "https://example.com/audio.mp3");
}

#[test]
fn playable_url_validator_rejects_unsafe_schemes_and_hosts() {
    for raw in [
        "file:///tmp/song.mp3",
        "smb://example.com/share/song.mp3",
        "ftp://example.com/song.mp3",
        "data:text/plain,hello",
        "javascript:alert(1)",
        "https://user:pass@example.com/song.mp3",
        "http://localhost/song.mp3",
        "http://127.0.0.1/song.mp3",
        "http://10.0.0.4/song.mp3",
        "http://169.254.169.254/latest/meta-data",
        "http://[::1]/song.mp3",
        "http://[fd00::1]/song.mp3",
        "https://example.com/bad\npath",
    ] {
        assert!(
            validate_playable_url(SearchSource::RadioBrowser, raw).is_err(),
            "{raw} should be rejected"
        );
    }
}
