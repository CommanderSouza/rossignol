use std::collections::HashMap;

use super::*;

#[test]
fn multiplexer_detection_is_fail_closed_when_identity_is_incomplete() {
    let env = HashMap::from([
        ("TERM", OsString::from("screen-256color")),
        ("TMUX", OsString::from("/tmp/tmux.sock,1,0")),
    ]);
    let detected = TerminalOwnerProbe::detect_with(|key| env.get(key).cloned());
    assert!(matches!(detected, TerminalOwnerProbe::Unsupported { .. }));

    let env = HashMap::from([("ZELLIJ", OsString::from("0"))]);
    let detected = TerminalOwnerProbe::detect_with(|key| env.get(key).cloned());
    assert!(matches!(detected, TerminalOwnerProbe::Unsupported { .. }));

    for env in [
        HashMap::from([
            ("TMUX", OsString::from("/tmp/tmux.sock,1,0")),
            ("TMUX_PANE", OsString::new()),
        ]),
        HashMap::from([
            ("ZELLIJ", OsString::from("0")),
            ("ZELLIJ_SESSION_NAME", OsString::new()),
        ]),
        HashMap::from([("STY", OsString::new())]),
    ] {
        assert!(matches!(
            TerminalOwnerProbe::detect_with(|key| env.get(key).cloned()),
            TerminalOwnerProbe::Unsupported { .. }
        ));
    }
}

#[test]
fn failed_owner_command_does_not_expose_raw_output() {
    use std::os::unix::process::ExitStatusExt;

    let marker = "private-pane-%7 /private/socket/path";
    let output = CommandOutput {
        status: std::process::ExitStatus::from_raw(9 << 8),
        stdout: marker.as_bytes().to_vec(),
        stderr: marker.as_bytes().to_vec(),
    };
    let message = command_failure("tmux attachment query", &output).to_string();
    assert!(message.contains("tmux attachment query"));
    assert!(message.contains('9'));
    assert!(!message.contains(marker));
    assert!(!message.contains("%7"));
    assert!(!message.contains("/private"));
}
