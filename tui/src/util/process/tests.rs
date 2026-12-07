use super::*;

fn child_tree_test_root(label: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!(
        "rossignol-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn read_fixture_pid(pid_file: &std::path::Path) -> libc::pid_t {
    // Shell redirection creates the file before `echo` writes the pid. Under a busy parallel
    // test run, observing pathname existence therefore does not yet prove the record is
    // complete. Wait for one parseable record rather than turning that tiny publication
    // window into a flaky process-lifetime failure.
    for _ in 0..100 {
        if let Ok(contents) = std::fs::read_to_string(pid_file)
            && let Ok(pid) = contents.trim().parse()
        {
            return pid;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "pid file should contain a pid: {:?}",
        std::fs::read_to_string(pid_file)
    );
}

fn process_is_alive(pid: libc::pid_t) -> bool {
    process_exists_for_test(pid)
}

async fn assert_process_exits(pid: libc::pid_t, root: &std::path::Path) {
    for _ in 0..40 {
        if !process_is_alive(pid) {
            let _ = std::fs::remove_dir_all(root);
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let _ = std::fs::remove_dir_all(root);
    panic!("grandchild process {pid} survived child-tree cleanup");
}

#[test]
fn unreaped_child_pid_remains_owned_while_its_guardian_finishes() {
    let mut child = StdCommand::new("sleep")
        .arg("30")
        .spawn()
        .expect("spawn direct child fixture");
    let pid = libc::pid_t::try_from(child.id()).expect("child pid fits pid_t");
    assert_eq!(direct_child_exit_without_reap(pid).unwrap(), None);

    child.kill().expect("terminate direct child fixture");
    let mut observed_exit = false;
    for _ in 0..100 {
        if direct_child_exit_without_reap(pid).unwrap().is_some() {
            observed_exit = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(observed_exit, "waitid should observe the exited child");
    assert!(
        process_exists_for_test(pid),
        "WNOWAIT must retain the exited child's pid while its guardian is live"
    );
    assert!(direct_child_exit_without_reap(pid).unwrap().is_some());
    // WNOWAIT must leave ownership with the Child handle rather than consuming its status.
    child.wait().expect("reap direct child fixture");
    assert!(!process_exists_for_test(pid));
}

#[test]
fn sensitive_keys_are_not_inherited() {
    for key in [
        "GEMINI_API_KEY",
        "AWS_SECRET_ACCESS_KEY",
        "NPM_TOKEN",
        "GITHUB_TOKEN",
        "SERVICE_PASSWORD",
    ] {
        assert!(!should_inherit(key, ProcessProfile::YtDlp));
    }
}

#[test]
fn required_runtime_keys_are_inherited() {
    assert!(should_inherit("PATH", ProcessProfile::YtDlp));
    assert!(should_inherit("HOME", ProcessProfile::Media));
    assert!(should_inherit("USER", ProcessProfile::DesktopOpen));
    assert!(should_inherit("USERNAME", ProcessProfile::DesktopOpen));
    assert!(should_inherit("XDG_RUNTIME_DIR", ProcessProfile::Media));
    assert!(should_inherit("HTTPS_PROXY", ProcessProfile::YtDlp));
    assert!(!should_inherit("ROSSIGNOL_YTDLP", ProcessProfile::YtDlp));
    assert!(!should_inherit(
        "ROSSIGNOL_YTDLP_USER_CONFIG",
        ProcessProfile::YtDlp
    ));
    assert!(!should_inherit("HTTPS_PROXY", ProcessProfile::Clipboard));
}

#[test]
fn std_output_limited_captures_and_bounds_stdout() {
    let exe = std::env::current_exe().unwrap();
    let mut ok = StdCommand::new(&exe);
    ok.arg("--help");
    let out = std_output_limited(
        ok,
        ProcessProfile::Media,
        Duration::from_secs(5),
        128 * 1024,
    )
    .unwrap();
    assert!(out.status.success());
    assert!(!out.stdout.is_empty());
    assert!(out.stderr_tail.is_empty());

    let mut too_large = StdCommand::new(exe);
    too_large.arg("--help");
    assert!(
        std_output_limited(too_large, ProcessProfile::Media, Duration::from_secs(5), 1).is_err()
    );
}

#[tokio::test]
async fn tokio_output_limited_kills_ytdlp_process_group_on_timeout() {
    let root = child_tree_test_root("tokio-timeout-tree");
    let pid_file = root.join("grandchild.pid");
    let script = format!("sleep 30 & echo $! > '{}'; sleep 30", pid_file.display());
    let mut cmd = tokio_command("sh", ProcessProfile::YtDlp);
    cmd.args(["-c", &script]);

    let result =
        tokio_output_limited(cmd, ProcessProfile::YtDlp, Duration::from_millis(250), 128).await;
    assert!(result.is_err(), "the fake yt-dlp process should time out");

    assert_process_exits(read_fixture_pid(&pid_file), &root).await;
}

#[test]
fn std_output_limited_kills_ytdlp_process_group_on_timeout() {
    let root = child_tree_test_root("std-timeout-tree");
    let pid_file = root.join("grandchild.pid");
    let script = format!("sleep 30 & echo $! > '{}'; sleep 30", pid_file.display());
    let mut cmd = std_command("sh", ProcessProfile::YtDlp);
    cmd.args(["-c", &script]);

    let result = std_output_limited(cmd, ProcessProfile::YtDlp, Duration::from_millis(250), 128);
    assert!(result.is_err(), "the fake yt-dlp process should time out");

    let pid = read_fixture_pid(&pid_file);
    for _ in 0..40 {
        if !process_is_alive(pid) {
            let _ = std::fs::remove_dir_all(&root);
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(&root);
    panic!("grandchild process {pid} survived child-tree cleanup");
}

#[tokio::test]
async fn tokio_output_limited_cleans_tree_on_oversized_stdout() {
    let root = child_tree_test_root("tokio-oversize-tree");
    let pid_file = root.join("grandchild.pid");
    let script = format!(
        "sleep 30 </dev/null >/dev/null 2>/dev/null & echo $! > '{}'; \
             head -c 1024 /dev/zero",
        pid_file.display()
    );
    let mut cmd = tokio_command("sh", ProcessProfile::YtDlp);
    cmd.args(["-c", &script]);

    let result = tokio_output_limited(cmd, ProcessProfile::YtDlp, Duration::from_secs(5), 64).await;
    let Err(error) = result else {
        panic!("oversized stdout must fail");
    };
    assert!(error.to_string().contains("stdout too large"));

    assert_process_exits(read_fixture_pid(&pid_file), &root).await;
}

#[tokio::test]
async fn dropping_tokio_output_limited_kills_ytdlp_process_group() {
    let root = child_tree_test_root("tokio-cancel-tree");
    let pid_file = root.join("grandchild.pid");
    let script = format!("sleep 30 & echo $! > '{}'; sleep 30", pid_file.display());
    let mut cmd = tokio_command("sh", ProcessProfile::YtDlp);
    cmd.args(["-c", &script]);
    let task = tokio::spawn(tokio_output_limited(
        cmd,
        ProcessProfile::YtDlp,
        Duration::from_secs(30),
        128,
    ));

    tokio::time::timeout(Duration::from_secs(5), async {
        while !pid_file.exists() {
            tokio::task::yield_now().await;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("grandchild did not start before cancellation");
    let pid = read_fixture_pid(&pid_file);
    task.abort();
    assert!(matches!(task.await, Err(error) if error.is_cancelled()));

    assert_process_exits(pid, &root).await;
}
