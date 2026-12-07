
use std::net::IpAddr;

use super::*;

#[test]
fn blocks_special_ipv4_ranges_beyond_std_private_helpers() {
    for ip in [
        "0.1.2.3",
        "100.64.0.1",
        "192.0.2.1",
        "198.18.0.1",
        "198.51.100.2",
        "203.0.113.3",
        "240.0.0.1",
    ] {
        assert!(is_blocked_playable_ip(ip.parse().unwrap()), "{ip}");
    }
    assert!(!is_blocked_playable_ip("93.184.216.34".parse().unwrap()));
}

#[test]
fn blocks_special_ipv6_and_ipv4_mapped_ranges() {
    for ip in [
        "2001:db8::1",
        "2002::1",
        "64:ff9b:1::1",
        "::ffff:192.168.0.1",
        "3fff::1",
    ] {
        assert!(is_blocked_playable_ip(ip.parse().unwrap()), "{ip}");
    }
    assert!(!is_blocked_playable_ip(
        "2606:2800:220:1:248:1893:25c8:1946".parse().unwrap()
    ));
}

#[test]
fn resolved_ip_policy_rejects_any_private_answer() {
    let ips = ["93.184.216.34", "10.0.0.1"]
        .into_iter()
        .map(|ip| ip.parse::<IpAddr>().unwrap());
    let err = validate_resolved_ips("stream.example", ips).unwrap_err();
    assert!(matches!(
        err,
        PlayableUrlError::DestinationBlockedIp { ref host, ref ip }
            if host == "stream.example" && ip == "10.0.0.1"
    ));
}

#[test]
fn redirect_target_string_policy_rejects_private_location() {
    let base = Url::parse("https://stream.example/audio").unwrap();
    let target = redirect_target(&base, "http://127.0.0.1/private").unwrap();
    assert!(matches!(
        validate_playable_url(SearchSource::All, target.as_str()).unwrap_err(),
        PlayableUrlError::BlockedIp(_)
    ));
}

#[tokio::test]
async fn trusted_youtube_handoff_does_not_probe_network() {
    let url = "https://music.youtube.com/watch?v=dQw4w9WgXcQ";
    assert_eq!(
        validate_playback_target_for_handoff(url).await.unwrap(),
        url
    );
}

#[test]
fn local_file_path_accepts_exactly_what_the_handoff_guard_waves_through() {
    for path in [
        "/home/me/Music/track.flac",
        "./track.flac",
        "relative/track.flac",
        "/home/me/Music/weird name (1).mp3",
    ] {
        assert_eq!(local_file_path(path), Some(path), "{path}");
    }
    for url in [
        "https://rr3---sn-x.googlevideo.com/videoplayback?id=1",
        "http://127.0.0.1:32123/stream/token",
        "https://stream.example/live.mp3",
        "file:///home/me/Music/track.flac",
    ] {
        assert_eq!(local_file_path(url), None, "{url}");
    }
    assert_eq!(local_file_path("   "), None);
}
