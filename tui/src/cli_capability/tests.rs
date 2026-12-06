use super::*;

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn interactive_instances_have_explicit_capabilities() {
    assert_eq!(
        interactive_persistence_capability(true),
        CliPersistenceCapability::ReadOnly
    );
    assert_eq!(
        interactive_persistence_capability(false),
        CliPersistenceCapability::Writer
    );
}

#[test]
fn capability_policy_truth_table_is_explicit_and_write_implies_persistence() {
    let cases = [
        (CliPersistenceCapability::NotRequired, false, false),
        (CliPersistenceCapability::ReadOnly, true, false),
        (CliPersistenceCapability::Writer, true, true),
    ];
    for (capability, requires_persistence, allows_writes) in cases {
        assert_eq!(
            capability.requires_persistence(),
            requires_persistence,
            "{capability:?} persistence policy"
        );
        assert_eq!(
            capability.allows_writes(),
            allows_writes,
            "{capability:?} write policy"
        );
        assert!(!capability.allows_writes() || capability.requires_persistence());
    }
}

#[test]
fn obvious_parse_errors_do_not_initialize_persistence() {
    let tools = |values: &[&str]| OneShotCommand::Tools.persistence_capability(&args(values));
    assert_eq!(tools(&["use"]), CliPersistenceCapability::NotRequired);
    assert_eq!(tools(&["reset"]), CliPersistenceCapability::NotRequired);
    assert_eq!(tools(&["use", "system"]), CliPersistenceCapability::Writer);
    assert_eq!(
        tools(&["use", "system", "extra"]),
        CliPersistenceCapability::Writer
    );
    assert_eq!(
        tools(&["reset", "--not-playback"]),
        CliPersistenceCapability::Writer
    );
}

#[test]
fn compatibility_corpus_preserves_parser_precedence() {
    let cases: &[(OneShotCommand, &[&str], CliPersistenceCapability)] = &[
        (
            OneShotCommand::Tools,
            &[],
            CliPersistenceCapability::ReadOnly,
        ),
        (
            OneShotCommand::Tools,
            &["status", "--unknown", "ignored"],
            CliPersistenceCapability::ReadOnly,
        ),
        (
            OneShotCommand::Tools,
            &["use"],
            CliPersistenceCapability::NotRequired,
        ),
        (
            OneShotCommand::Tools,
            &["use", "--help"],
            CliPersistenceCapability::Writer,
        ),
        (
            OneShotCommand::Tools,
            &["unknown"],
            CliPersistenceCapability::NotRequired,
        ),
        (
            OneShotCommand::Doctor,
            &[],
            CliPersistenceCapability::ReadOnly,
        ),
        (
            OneShotCommand::Doctor,
            &["--help", "ignored"],
            CliPersistenceCapability::NotRequired,
        ),
        (
            OneShotCommand::Doctor,
            &["privacy", "--cleanup"],
            CliPersistenceCapability::Writer,
        ),
        (
            OneShotCommand::Doctor,
            &["privacy", "--cleanup", "extra"],
            CliPersistenceCapability::ReadOnly,
        ),
        (
            OneShotCommand::Doctor,
            &["privacy", "--help"],
            CliPersistenceCapability::ReadOnly,
        ),
    ];

    for &(command, values, expected) in cases {
        assert_eq!(
            command.persistence_capability(&args(values)),
            expected,
            "command {command:?}, args {values:?}"
        );
    }
}

#[derive(Clone, Copy)]
struct DeterministicFuzz(u64);

impl DeterministicFuzz {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }

    fn token(&mut self) -> String {
        const TOKENS: &[&str] = &[
            "",
            "list",
            "jobs",
            "sessions",
            "session",
            "report",
            "review",
            "download",
            "organize",
            "import",
            "export",
            "backup",
            "resume",
            "status",
            "use",
            "unpin",
            "update",
            "reset",
            "diagnose",
            "privacy",
            "--cleanup",
            "--status",
            "--help",
            "-h",
            "help",
            "--all",
            "--review",
            "--accepted",
            "--rejected",
            "--skipped",
            "--undecided",
            "--root",
            "--template",
            "--dry-run",
            "--apply",
            "--yes",
            "--unknown",
            "session-1",
            "/tmp/library",
        ];
        if !self.next().is_multiple_of(4) {
            return TOKENS[self.next() as usize % TOKENS.len()].to_owned();
        }

        const CHARS: &[char] = &[
            'a', 'Z', '0', '-', '_', '/', '\\', ' ', '\0', 'é', '한', '🦀', '\u{fffd}',
        ];
        let len = self.next() as usize % 24;
        (0..len)
            .map(|_| CHARS[self.next() as usize % CHARS.len()])
            .collect()
    }

    fn argv(&mut self) -> Vec<String> {
        let len = self.next() as usize % 12;
        (0..len).map(|_| self.token()).collect()
    }
}

fn model(command: OneShotCommand, args: &[String]) -> CliPersistenceCapability {
    match command {
        OneShotCommand::Doctor => {
            if args == ["privacy", "--cleanup"] {
                CliPersistenceCapability::Writer
            } else if matches!(
                args.first().map(String::as_str),
                Some("--help" | "-h" | "help")
            ) {
                CliPersistenceCapability::NotRequired
            } else {
                CliPersistenceCapability::ReadOnly
            }
        }
        OneShotCommand::Tools => match args.first().map(String::as_str) {
            None | Some("status") => CliPersistenceCapability::ReadOnly,
            Some("use" | "reset") if args.len() == 1 => CliPersistenceCapability::NotRequired,
            Some("use" | "unpin" | "update" | "reset" | "diagnose") => {
                CliPersistenceCapability::Writer
            }
            Some(_) => CliPersistenceCapability::NotRequired,
        },
    }
}

#[test]
fn classifier_matches_reference_model_across_deterministic_fuzz_corpus() {
    const COMMANDS: [OneShotCommand; 2] = [OneShotCommand::Doctor, OneShotCommand::Tools];
    let mut fuzz = DeterministicFuzz(0x6a09_e667_f3bc_c909);
    for case in 0..25_000 {
        let args = fuzz.argv();
        for command in COMMANDS {
            let actual = command.persistence_capability(&args);
            assert_eq!(
                actual,
                model(command, &args),
                "case {case}, command {command:?}, args {args:?}"
            );
            assert_eq!(
                actual,
                command.persistence_capability(&args),
                "classification must be deterministic"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn non_unicode_unix_arguments_are_normalized_without_panicking() {
    use std::os::unix::ffi::OsStringExt;

    let normalized = collect_lossy_cli_args([
        OsString::from("privacy"),
        OsString::from_vec(b"--clean\xffup".to_vec()),
    ]);
    assert_eq!(
        OneShotCommand::Doctor.persistence_capability(&normalized),
        CliPersistenceCapability::ReadOnly
    );
    let replaced = normalized
        .iter()
        .find(|arg| arg.contains('\u{fffd}'))
        .expect("invalid bytes must be replaced");
    assert_ne!(replaced, "--cleanup");

    let invalid_action =
        collect_lossy_cli_args([OsString::from("use"), OsString::from_vec(vec![b'a', 0xff])]);
    assert_eq!(
        OneShotCommand::Tools.persistence_capability(&invalid_action),
        CliPersistenceCapability::Writer
    );
}

#[cfg(windows)]
#[test]
fn non_unicode_windows_arguments_are_normalized_without_panicking() {
    use std::os::windows::ffi::OsStringExt;

    let normalized =
        collect_lossy_cli_args([OsString::from("privacy"), OsString::from_wide(&[0xd800])]);
    assert_eq!(
        OneShotCommand::Doctor.persistence_capability(&normalized),
        CliPersistenceCapability::ReadOnly
    );
    let replaced = normalized
        .iter()
        .find(|arg| arg.contains('\u{fffd}'))
        .expect("unpaired surrogate must be replaced");
    assert_ne!(replaced, "--cleanup");

    let invalid_action =
        collect_lossy_cli_args([OsString::from("use"), OsString::from_wide(&[0xd800])]);
    assert_eq!(
        OneShotCommand::Tools.persistence_capability(&invalid_action),
        CliPersistenceCapability::Writer
    );
}
