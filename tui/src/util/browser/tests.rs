
use super::*;

#[test]
fn linux_candidates_start_with_xdg_and_include_desktop_fallbacks() {
    let candidates = linux_open_candidates("https://example.test", None, false);
    let openers: Vec<_> = candidates.iter().map(|c| c.opener.as_str()).collect();
    assert_eq!(openers.first(), Some(&"xdg-open"));
    assert!(openers.contains(&"gio open"));
    assert!(openers.contains(&"kde-open5"));
    assert!(!openers.contains(&"wslview"));
}

#[test]
fn linux_candidates_include_wsl_fallbacks_when_detected() {
    let candidates = linux_open_candidates("https://example.test", None, true);
    let openers: Vec<_> = candidates.iter().map(|c| c.opener.as_str()).collect();
    assert!(openers.contains(&"wslview"));
    assert!(openers.contains(&"wsl-open"));
    assert!(openers.contains(&"powershell.exe Start-Process"));
}

#[test]
fn browser_env_candidates_are_shell_free() {
    let candidates = browser_env_candidates(
        "https://example.test",
        "firefox --new-tab %s:echo %s:bad;rm:chromium",
    );
    assert_eq!(
        candidates
            .iter()
            .map(|c| c.opener.as_str())
            .collect::<Vec<_>>(),
        vec!["$BROWSER:firefox", "$BROWSER:chromium"]
    );
    assert_eq!(
        candidates[0].args,
        vec!["--new-tab".to_string(), "https://example.test".to_string()]
    );
    assert_eq!(candidates[1].args, vec!["https://example.test".to_string()]);
}

#[test]
fn command_failure_captures_exit_and_stderr() {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "echo opener failed >&2; exit 7"]);
    match run_command(&mut cmd) {
        BrowserOpenOutcome::Exited { code, stderr } => {
            assert_eq!(code, Some(7));
            assert!(stderr.contains("opener failed"));
        }
        other => panic!("expected failed exit, got {other:?}"),
    }
}

#[test]
fn long_running_command_is_treated_as_handoff() {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "sleep 2"]);
    assert_eq!(run_command(&mut cmd), BrowserOpenOutcome::StillRunning);
}
