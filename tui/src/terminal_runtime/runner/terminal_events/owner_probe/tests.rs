
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};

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
fn explicit_tmux_identity_does_not_invent_a_screen_layer_from_term() {
    let env = HashMap::from([
        ("TERM", OsString::from("screen-256color")),
        ("TMUX", OsString::from("/tmp/tmux.sock,1,0")),
        ("TMUX_PANE", OsString::from("%4")),
    ]);
    assert_eq!(
        TerminalOwnerProbe::detect_with(|key| env.get(key).cloned()),
        TerminalOwnerProbe::Layers(vec![TerminalOwnerLayer::Tmux {
            pane: OsString::from("%4")
        }])
    );
}

#[test]
fn every_explicit_nested_multiplexer_layer_is_retained() {
    let env = HashMap::from([
        ("TERM", OsString::from("screen-256color")),
        ("ZELLIJ", OsString::from("0")),
        ("ZELLIJ_SESSION_NAME", OsString::from("outer-zellij")),
        ("TMUX", OsString::from("/tmp/tmux.sock,1,0")),
        ("TMUX_PANE", OsString::from("%4")),
        ("STY", OsString::from("123.inner-screen")),
    ]);
    assert_eq!(
        TerminalOwnerProbe::detect_with(|key| env.get(key).cloned()),
        TerminalOwnerProbe::Layers(vec![
            TerminalOwnerLayer::Zellij {
                session: OsString::from("outer-zellij"),
            },
            TerminalOwnerLayer::Tmux {
                pane: OsString::from("%4"),
            },
            TerminalOwnerLayer::Screen {
                session: OsString::from("123.inner-screen"),
            },
        ])
    );
}

#[test]
fn term_only_multiplexer_identity_remains_fail_closed() {
    for term in ["tmux-256color", "screen-256color"] {
        let env = HashMap::from([("TERM", OsString::from(term))]);
        assert!(matches!(
            TerminalOwnerProbe::detect_with(|key| env.get(key).cloned()),
            TerminalOwnerProbe::Unsupported { .. }
        ));
    }
}

#[test]
fn nested_multiplexer_queries_run_in_parallel_under_one_deadline() {
    let probe = TerminalOwnerProbe::Layers(vec![
        TerminalOwnerLayer::Zellij {
            session: OsString::from("zellij"),
        },
        TerminalOwnerLayer::Tmux {
            pane: OsString::from("%1"),
        },
        TerminalOwnerLayer::Screen {
            session: OsString::from("123.screen"),
        },
    ]);
    let rendezvous = Arc::new((Mutex::new(0usize), Condvar::new()));
    let rendezvous_check = Arc::clone(&rendezvous);

    probe
        .check_layers_with(Duration::from_millis(250), move |_layer, deadline| {
            let (entered, changed) = &*rendezvous_check;
            let mut count = entered
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *count += 1;
            changed.notify_all();
            while *count < 3 {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "nested attachment checks did not overlap",
                    ));
                }
                let waited = changed.wait_timeout(count, remaining);
                let (next, timed) = waited.unwrap_or_else(std::sync::PoisonError::into_inner);
                count = next;
                if timed.timed_out() && *count < 3 {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "nested attachment checks did not overlap",
                    ));
                }
            }
            Ok(())
        })
        .expect("all explicit multiplexer checks must overlap");
    assert_eq!(*rendezvous.0.lock().unwrap(), 3);
}

#[test]
fn screen_listing_distinguishes_attached_and_detached() {
    let session = OsString::from("123.music");
    assert_eq!(
        screen_session_attached(b"\t123.music\t(Attached)\n", &session),
        Some(true)
    );
    assert_eq!(
        screen_session_attached(b"\t123.music\t(Detached)\n", &session),
        Some(false)
    );
    assert_eq!(
        screen_session_attached(b"\t123.music\t(Multi, attached)\n", &session),
        Some(true)
    );
    assert_eq!(
        screen_session_attached(
            b"\t9123.music\t(Detached)\n\t123.music\t(Attached)\n",
            &session,
        ),
        Some(true),
        "a near-collision session must not be attributed to the current owner",
    );
    assert_eq!(
        screen_session_attached(b"\t9123.music\t(Detached)\n", &session),
        None,
    );
}

#[test]
fn tmux_client_listing_accepts_nested_and_control_mode_terminals() {
    assert_eq!(tmux_has_attached_client(b"0\txterm-256color\n"), Some(true));
    assert_eq!(
        tmux_has_attached_client(b"1\txterm-256color\n0\tlinux\n"),
        Some(true)
    );
    assert_eq!(tmux_has_attached_client(b""), Some(false));
    assert_eq!(tmux_has_attached_client(b"1\txterm-256color\n"), Some(true));
    assert_eq!(tmux_has_attached_client(b"0\ttmux-256color\n"), Some(true));
    assert_eq!(
        tmux_has_attached_client(b"0\tscreen-256color\n"),
        Some(true)
    );
    assert_eq!(tmux_has_attached_client(b"0\t\n"), Some(false));
    assert_eq!(tmux_has_attached_client(b"no-delimiter\n"), None);
    assert_eq!(tmux_has_attached_client(b"yes\txterm\n"), None);
    assert_eq!(
        tmux_has_attached_client(b"0\txterm\n0\txterm\textra\n"),
        None
    );
    assert_eq!(tmux_has_attached_client(b"\xff\n"), None);
}

#[test]
fn zellij_client_listing_requires_header_and_a_client_row() {
    assert_eq!(
        zellij_has_attached_client(b"CLIENT_ID ZELLIJ_PANE_ID RUNNING_COMMAND\n1 2 rossignol\n"),
        Some(true)
    );
    assert_eq!(
        zellij_has_attached_client(b"CLIENT_ID ZELLIJ_PANE_ID RUNNING_COMMAND\n"),
        Some(false)
    );
    assert_eq!(zellij_has_attached_client(b"old zellij output\n"), None);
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
