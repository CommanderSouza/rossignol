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
