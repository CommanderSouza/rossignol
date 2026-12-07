use super::*;

#[test]
fn request_frame_is_bounded_and_round_trips() {
    let request = GuardianRequest {
        program: "mpv".to_owned(),
        args: vec!["--version".to_owned()],
        detached: false,
        mode: GuardianMode::Probe {
            timeout_ms: 250,
            stdout_max: 1024,
        },
    };
    let mut frame = Vec::new();
    write_request(&mut frame, &request).unwrap();
    let decoded = read_request(&mut frame.as_slice()).unwrap();
    assert_eq!(decoded.program, "mpv");
    assert_eq!(decoded.args, ["--version"]);
    assert!(matches!(decoded.mode, GuardianMode::Probe { .. }));
}

#[test]
fn closed_owner_lease_terminates_the_whole_media_group() {
    let mut command = process::std_command("sh", ProcessProfile::Media);
    command
        .args(["-c", "sleep 30 & wait"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = command.spawn().unwrap();
    let pid = libc::pid_t::try_from(child.id()).unwrap();
    let mut child = ProtectedChild::new(child, ProcessProfile::Media);
    let (tx, rx) = mpsc::channel();
    tx.send(LeaseEvent::Closed).unwrap();
    let result = supervise(&mut child, &rx, None);
    assert_eq!(result.unwrap(), None);
    assert!(child.is_reaped());
    assert!(!process::process_exists_for_test(pid));
}

#[test]
fn natural_mpv_exit_is_reaped_before_guardian_completion() {
    let mut command = process::std_command("sh", ProcessProfile::Media);
    command
        .args(["-c", "exit 0"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = command.spawn().unwrap();
    let pid = libc::pid_t::try_from(child.id()).unwrap();
    let mut child = ProtectedChild::new(child, ProcessProfile::Media);
    let (_lease_owner, lease) = mpsc::channel();

    assert_eq!(supervise(&mut child, &lease, None).unwrap(), Some(true));
    assert!(child.is_reaped());
    assert!(
        !process::process_exists_for_test(pid),
        "the guardian must never leave its exited mpv for container PID 1 to reap"
    );
}

#[test]
fn cooperative_guardian_termination_kills_and_reaps_mpv() {
    let mut command = process::std_command("sh", ProcessProfile::Media);
    command
        .args(["-c", "sleep 30 & wait"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = command.spawn().unwrap();
    let pid = libc::pid_t::try_from(child.id()).unwrap();
    let mut child = ProtectedChild::new(child, ProcessProfile::Media);
    let (_lease_owner, lease) = mpsc::channel();

    let result = supervise_with_termination(&mut child, &lease, None, || true).unwrap();
    assert_eq!(result, None);
    assert!(child.is_reaped());
    assert!(
        !process::process_exists_for_test(pid),
        "cooperative SIGTERM handling must retain the guardian long enough to reap mpv"
    );
}
