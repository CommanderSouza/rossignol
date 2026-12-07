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
    std::env::temp_dir().join(format!("rossignol-cli-smoke-{name}-{}", std::process::id()))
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
        .env("ROSSIGNOL_CONFIG_DIR", root.join("config"))
        .env("ROSSIGNOL_DATA_DIR", root.join("data"))
        .env("ROSSIGNOL_CACHE_DIR", root.join("cache"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_RUNTIME_DIR", runtime)
        .env("USER", &user_tag)
        .env("USERNAME", user_tag)
        .env("LANG", "C")
        .env("LC_ALL", "C");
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

    let output = isolated_command(&root, &["doctor", "privacy"])
        .env("ROSSIGNOL_DATA_DIR", &data)
        .output()
        .expect("rossignol doctor privacy should run read-only");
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
                .join(".rossignol-persistence-writer.lock")
                .exists(),
            "reader created a writer lease at {}",
            persistence_root.display()
        );
    }
}

#[test]
fn one_shot_subcommands_handle_help_and_parse_errors_without_launching_tui() {
    for args in [
        &["doctor", "--help"][..],
        &["doctor", "privacy", "--help"][..],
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
