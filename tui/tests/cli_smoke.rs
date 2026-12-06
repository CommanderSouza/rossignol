use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rossignol"))
        .args(args)
        .output()
        .expect("rossignol command should run")
}

fn isolated_root(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("ytt-cli-smoke-{name}-{}", std::process::id()))
}

fn isolated_command(root: &Path, args: &[&str]) -> Command {
    let runtime = root.join("runtime");
    std::fs::create_dir_all(&runtime).expect("isolated runtime dir should be creatable");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700))
        .expect("isolated runtime dir should be private");

    let user_tag = isolated_user_tag(root);
    let mut command = Command::new(env!("CARGO_BIN_EXE_rossignol"));
    command
        .args(args)
        .env("HOME", root)
        .env("APPDATA", root.join("config"))
        .env("LOCALAPPDATA", root.join("local"))
        .env("YTM_CONFIG_DIR", root.join("config"))
        .env("YTM_DATA_DIR", root.join("data"))
        .env("YTM_CACHE_DIR", root.join("cache"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_RUNTIME_DIR", runtime)
        .env("YTM_TOOLS_DIR", root.join("tools"))
        .env("USER", &user_tag)
        .env("USERNAME", user_tag)
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .env_remove("YTM_YTDLP")
        .env_remove("YTM_MPV");
    command
}

fn isolated_user_tag(root: &Path) -> String {
    let mut hasher = DefaultHasher::new();
    root.hash(&mut hasher);
    format!("smoke{:x}", hasher.finish())
        .chars()
        .take(16)
        .collect()
}

fn stdout(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn top_level_help_and_version_exit_before_tui_startup() {
    let help = run(&["--help"]);
    assert!(help.status.success(), "stderr: {}", stderr(&help));
    let help_out = stdout(&help);
    assert!(help_out.contains("Usage: rossignol [OPTIONS]"));
    assert!(help_out.contains("rossignol doctor terminal --json"));
    assert!(help_out.contains("--new-instance"));

    let version = run(&["--version"]);
    assert!(version.status.success(), "stderr: {}", stderr(&version));
    assert!(stdout(&version).starts_with("rossignol "));
}

#[test]
fn observational_cli_does_not_create_persistence_roots_or_writer_locks() {
    let root = isolated_root("reader-no-lease");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("isolated root should be creatable");
    let config = root.join("config");
    let data = root.join("data");
    let cache = root.join("cache");

    let output = isolated_command(&root, &["tools", "status"])
        .env("YTM_DATA_DIR", &data)
        .output()
        .expect("rossignol tools status should run read-only");
    assert!(
        matches!(output.status.code(), Some(0) | Some(1)),
        "stdout={}, stderr={}",
        stdout(&output),
        stderr(&output)
    );
    for persistence_root in [&config, &data, &cache] {
        assert!(
            !persistence_root.exists(),
            "reader created persistence root {}",
            persistence_root.display()
        );
        assert!(
            !persistence_root
                .join(".ytt-persistence-writer.lock")
                .exists(),
            "reader created a writer lease at {}",
            persistence_root.display()
        );
    }
}

#[test]
fn missing_tools_args_and_help_do_not_create_persistence_roots() {
    for (name, args, expected) in [
        ("tools-use-missing", &["tools", "use"][..], 2),
        ("tools-reset-missing", &["tools", "reset"][..], 2),
        (
            "doctor-privacy-help",
            &["doctor", "privacy", "--help"][..],
            0,
        ),
    ] {
        let root = isolated_root(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("isolated root should be creatable");
        let config = root.join("config");
        let data = root.join("data");
        let cache = root.join("cache");

        let output = isolated_command(&root, args)
            .env("YTM_DATA_DIR", &data)
            .output()
            .expect("one-shot command should run");
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{args:?}: stdout={}, stderr={}",
            stdout(&output),
            stderr(&output)
        );
        for persistence_root in [&config, &data, &cache] {
            assert!(
                !persistence_root.exists(),
                "{args:?} created persistence root {}",
                persistence_root.display()
            );
        }
    }
}

#[test]
fn one_shot_subcommands_handle_help_and_parse_errors_without_launching_tui() {
    for args in [
        &["doctor", "--help"][..],
        &["doctor", "privacy", "--help"][..],
        &["tools", "--help"][..],
        &["tools", "status", "--help"][..],
    ] {
        let output = run(args);
        assert!(
            output.status.success(),
            "{args:?} failed: {}",
            stderr(&output)
        );
        assert!(
            stdout(&output).contains("Usage:"),
            "{args:?} did not print usage"
        );
    }

    for args in [
        &["tools", "use"][..],
        &["tools", "reset"][..],
    ] {
        let output = run(args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?} should be a usage failure; stdout={}, stderr={}",
            stdout(&output),
            stderr(&output)
        );
    }
}

#[test]
fn doctor_privacy_reports_secret_files_without_tui_startup() {
    let root = isolated_root("doctor-privacy");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("isolated root should be creatable");

    let output = isolated_command(&root, &["doctor", "privacy"])
        .output()
        .expect("rossignol doctor privacy should run");
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let out = stdout(&output);
    assert!(out.contains("Privacy-sensitive files"), "{out}");
    assert!(out.contains("config.json"), "{out}");
    assert!(out.contains("recovery backups:"), "{out}");

    let cleanup = isolated_command(&root, &["doctor", "privacy", "--cleanup"])
        .output()
        .expect("rossignol doctor privacy --cleanup should run");
    assert!(cleanup.status.success(), "stderr: {}", stderr(&cleanup));
    assert!(
        stdout(&cleanup).contains("cleanup: removed"),
        "{}",
        stdout(&cleanup)
    );
}

#[test]
fn doctor_terminal_json_reports_capabilities_without_config_or_runtime_startup() {
    let output = run(&["doctor", "terminal", "--json"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));

    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("doctor terminal JSON");
    assert!(
        json.get("image_protocol")
            .and_then(|v| v.as_str())
            .is_some()
    );
    assert!(
        json.get("native_image_hint")
            .and_then(|v| v.as_bool())
            .is_some()
    );
    assert!(
        json.get("image_probe_timeout_ms")
            .and_then(|v| v.as_u64())
            .is_some()
    );
    assert!(
        json.get("image_protocol_override_suggestions")
            .and_then(|v| v.as_array())
            .is_some()
    );
    assert!(json.get("zoom_mode").and_then(|v| v.as_str()).is_some());
    assert!(
        json.get("mouse_capture_configured")
            .is_some_and(|v| v.is_null())
    );
    assert_eq!(
        json.get("mouse_capture_source").and_then(|v| v.as_str()),
        Some("not_loaded_by_read_only_diagnostic")
    );

    let run_konsole_doctor = |version: &str| {
        Command::new(env!("CARGO_BIN_EXE_rossignol"))
            .args(["doctor", "terminal", "--json"])
            .env("TERM", "xterm-256color")
            .env("KONSOLE_VERSION", version)
            .env_remove("TERM_PROGRAM")
            .env_remove("WEZTERM_EXECUTABLE")
            .env_remove("KITTY_WINDOW_ID")
            .env_remove("WT_SESSION")
            .output()
            .expect("Konsole doctor terminal JSON")
    };
    for (version, expected) in [
        ("260399", "halfblocks"),
        ("260400", "sixel_versioned"),
        ("260401", "sixel_versioned"),
    ] {
        let output = run_konsole_doctor(version);
        assert!(output.status.success(), "stderr: {}", stderr(&output));
        let json: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("Konsole doctor terminal JSON");
        assert_eq!(
            json.get("image_protocol").and_then(|value| value.as_str()),
            Some(expected),
            "KONSOLE_VERSION={version}"
        );
    }
}

#[test]
fn doctor_verbose_reports_full_environment_without_tui_startup() {
    let root = isolated_root("doctor-verbose");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("isolated root should be creatable");

    let output = isolated_command(&root, &["doctor", "--verbose"])
        .output()
        .expect("rossignol doctor should run");
    assert!(
        matches!(output.status.code(), Some(0) | Some(1)),
        "stdout={}, stderr={}",
        stdout(&output),
        stderr(&output)
    );
    let out = stdout(&output);
    assert!(out.contains("rossignol doctor"), "{out}");
    assert!(out.contains("External tools"), "{out}");
    assert!(out.contains("Managed yt-dlp"), "{out}");
    assert!(out.contains("yt-dlp details"), "{out}");
    assert!(out.contains("managed enabled:"), "{out}");
    assert!(out.contains("PATH candidates:"), "{out}");
    assert!(out.contains("JS runtime:"), "{out}");
    assert!(out.contains("Directories"), "{out}");
    assert!(
        out.contains("OK: all required tools") || out.contains("Problems found:"),
        "{out}"
    );
}

#[test]
fn tools_status_diagnose_unpin_and_reset_use_only_isolated_state() {
    let root = isolated_root("tools-state");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("isolated root should be creatable");

    let status = isolated_command(&root, &["tools", "status", "--why"])
        .output()
        .expect("rossignol tools status should run");
    assert!(
        matches!(status.status.code(), Some(0) | Some(1)),
        "stdout={}, stderr={}",
        stdout(&status),
        stderr(&status)
    );
    let status_out = stdout(&status);
    assert!(status_out.contains("yt-dlp:"), "{status_out}");
    assert!(status_out.contains("managed:"), "{status_out}");
    assert!(status_out.contains("mpv:"), "{status_out}");
    assert!(status_out.contains("Selection reasons"), "{status_out}");
    assert!(status_out.contains("system candidates"), "{status_out}");
    assert!(status_out.contains("JS runtime:"), "{status_out}");

    let diagnose = isolated_command(&root, &["tools", "diagnose"])
        .output()
        .expect("rossignol tools diagnose should run");
    assert!(
        diagnose.status.success(),
        "stdout={}, stderr={}",
        stdout(&diagnose),
        stderr(&diagnose)
    );
    let diagnose_out = stdout(&diagnose);
    let report_path = diagnose_out
        .strip_prefix("diagnostic file: ")
        .and_then(|line| line.lines().next())
        .map(PathBuf::from)
        .expect("diagnose should print report path");
    assert!(
        report_path.starts_with(&root),
        "report path escaped isolated root: {}",
        report_path.display()
    );
    let report = std::fs::read_to_string(&report_path).expect("diagnostic report should exist");
    assert!(report.contains("Rossignol "), "{report}");
    assert!(report.contains("target_os:"), "{report}");
    assert!(report.contains("YTM_YTDLP: <unset>"), "{report}");
    assert!(report.contains("JS runtimes:"), "{report}");

    let unpin = isolated_command(&root, &["tools", "unpin"])
        .output()
        .expect("rossignol tools unpin should run");
    assert!(unpin.status.success(), "stderr={}", stderr(&unpin));
    assert!(
        stdout(&unpin).contains("yt-dlp unpinned"),
        "stdout={}",
        stdout(&unpin)
    );

    let reset = isolated_command(&root, &["tools", "reset", "--playback"])
        .output()
        .expect("rossignol tools reset should run");
    assert!(
        matches!(reset.status.code(), Some(0) | Some(1)),
        "stdout={}, stderr={}",
        stdout(&reset),
        stderr(&reset)
    );
    let reset_out = stdout(&reset);
    assert!(reset_out.contains("session cache:"), "{reset_out}");
    assert!(
        reset_out.contains("yt-dlp probe cache: cleared"),
        "{reset_out}"
    );
    assert!(reset_out.contains("yt-dlp update lock:"), "{reset_out}");
}
