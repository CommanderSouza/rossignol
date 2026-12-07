use std::cell::Cell;

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AtomicWriteFault {
    Create,
    Write,
    FileSync,
    Rename,
    ParentSync,
}

impl AtomicWriteFault {
    fn label(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Write => "write",
            Self::FileSync => "file-sync",
            Self::Rename => "rename",
            Self::ParentSync => "parent-sync",
        }
    }
}

struct FaultingAtomicWriteOps {
    stage: AtomicWriteFault,
    triggered: Cell<bool>,
}

impl FaultingAtomicWriteOps {
    fn new(stage: AtomicWriteFault) -> Self {
        Self {
            stage,
            triggered: Cell::new(false),
        }
    }

    fn error(&self, stage: AtomicWriteFault) -> io::Error {
        debug_assert_eq!(self.stage, stage);
        self.triggered.set(true);
        io::Error::new(
            io::ErrorKind::StorageFull,
            format!("fault injection: disk full during {}", stage.label()),
        )
    }
}

impl AtomicWriteOps for FaultingAtomicWriteOps {
    fn create(&self, path: &Path) -> io::Result<File> {
        if self.stage == AtomicWriteFault::Create {
            return Err(self.error(AtomicWriteFault::Create));
        }
        RealAtomicWriteOps.create(path)
    }

    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        if self.stage == AtomicWriteFault::Write {
            let partial_len = bytes.len().div_ceil(2);
            RealAtomicWriteOps.write_all(file, &bytes[..partial_len])?;
            return Err(self.error(AtomicWriteFault::Write));
        }
        RealAtomicWriteOps.write_all(file, bytes)
    }

    fn sync_file(&self, file: &File) -> io::Result<()> {
        if self.stage == AtomicWriteFault::FileSync {
            return Err(self.error(AtomicWriteFault::FileSync));
        }
        RealAtomicWriteOps.sync_file(file)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        if self.stage == AtomicWriteFault::Rename {
            return Err(self.error(AtomicWriteFault::Rename));
        }
        RealAtomicWriteOps.rename(from, to)
    }

    fn sync_parent(&self, path: &Path) -> io::Result<()> {
        if self.stage == AtomicWriteFault::ParentSync {
            return Err(self.error(AtomicWriteFault::ParentSync));
        }
        RealAtomicWriteOps.sync_parent(path)
    }
}

fn temp_root(name: &str) -> PathBuf {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).unwrap();
    let suffix = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    std::env::temp_dir().join(format!("rossignol-{name}-{}-{suffix}", std::process::id()))
}

fn atomic_temp_paths(path: &Path) -> Vec<PathBuf> {
    let parent = path.parent().expect("test target has a parent");
    let file_name = path
        .file_name()
        .expect("test target has a file name")
        .to_string_lossy();
    let prefix = format!(".{file_name}.tmp.");
    let mut paths = fs::read_dir(parent)
        .expect("test directory exists")
        .map(|entry| entry.expect("test directory entry").path())
        .filter(|entry| {
            entry
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(&prefix))
        })
        .collect::<Vec<_>>();
    paths.sort();
    paths
}

#[test]
fn writes_and_reads_private_file() {
    let dir = temp_root("safe-fs");
    let path = dir.join("config.json");
    write_private_atomic(&path, br#"{"ok":true}"#).unwrap();
    assert_eq!(read_no_symlink(&path).unwrap(), br#"{"ok":true}"#);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn durable_private_directory_creation_rejects_requested_symlink() {
    use std::os::unix::fs::symlink;

    let root = temp_root("durable-private-dir-symlink");
    let target = root.join("target");
    fs::create_dir_all(&target).unwrap();
    let link = root.join("link");
    symlink(&target, &link).unwrap();
    let error = ensure_private_dir_durable(&link).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn pre_rename_disk_failures_preserve_target_cleanup_temp_and_allow_latest_retry() {
    const OLD: &[u8] = b"known-good snapshot";
    const FAILED: &[u8] = b"partially attempted snapshot";
    const LATEST: &[u8] = b"newest valid snapshot";

    for stage in [
        AtomicWriteFault::Create,
        AtomicWriteFault::Write,
        AtomicWriteFault::FileSync,
        AtomicWriteFault::Rename,
    ] {
        let dir = temp_root(stage.label());
        let path = dir.join("state.json");
        write_private_atomic(&path, OLD).expect("seed target");
        let ops = FaultingAtomicWriteOps::new(stage);

        let error = write_private_atomic_with_ops(&path, FAILED, &ops)
            .expect_err("injected disk failure must surface");

        assert!(ops.triggered.get(), "{stage:?} failpoint was reached");
        assert_eq!(error.kind(), io::ErrorKind::StorageFull, "{stage:?}");
        assert_eq!(
            error.to_string(),
            format!("fault injection: disk full during {}", stage.label())
        );
        assert_eq!(fs::read(&path).unwrap(), OLD, "{stage:?}");
        assert!(
            atomic_temp_paths(&path).is_empty(),
            "{stage:?} must not leave a partial temp file"
        );

        write_private_atomic(&path, LATEST).expect("retry latest snapshot");
        assert_eq!(fs::read(&path).unwrap(), LATEST, "{stage:?}");
        assert!(atomic_temp_paths(&path).is_empty(), "{stage:?}");
        let _ = fs::remove_dir_all(dir);
    }
}

#[test]
fn parent_sync_failure_surfaces_after_new_target_is_visible() {
    const OLD: &[u8] = b"known-good snapshot";
    const NEW: &[u8] = b"renamed but not directory-synced snapshot";

    let dir = temp_root("parent-sync");
    let path = dir.join("state.json");
    write_private_atomic(&path, OLD).expect("seed target");
    let ops = FaultingAtomicWriteOps::new(AtomicWriteFault::ParentSync);

    let error = write_private_atomic_with_ops(&path, NEW, &ops)
        .expect_err("parent sync failure must surface");

    assert!(ops.triggered.get(), "parent-sync failpoint was reached");
    assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    assert_eq!(
        error.to_string(),
        "fault injection: disk full during parent-sync"
    );
    assert_eq!(
        fs::read(&path).unwrap(),
        NEW,
        "rename committed before the failed parent sync; only durability is uncertain"
    );
    assert!(atomic_temp_paths(&path).is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn append_separates_next_record_from_crash_torn_tail() {
    let dir = temp_root("append-torn-tail");
    let path = dir.join("queue.jsonl");
    write_private_atomic(&path, br#"{"interrupted":"record"#).unwrap();

    append_private_jsonl(&path, r#"{"next":true}"#).unwrap();

    let contents = fs::read_to_string(&path).unwrap();
    let lines = contents.lines().collect::<Vec<_>>();
    assert_eq!(lines, [r#"{"interrupted":"record"#, r#"{"next":true}"#]);
    assert!(serde_json::from_str::<serde_json::Value>(lines[0]).is_err());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(lines[1]).unwrap(),
        serde_json::json!({"next": true})
    );
    assert!(contents.ends_with('\n'));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn private_modes_are_enforced() {
    let dir = temp_root("modes");
    ensure_private_dir(&dir).unwrap();
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        private_dir_mode()
    );
    let path = dir.join("secret.json");
    write_private_atomic(&path, b"{}").unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        private_file_mode()
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn symlink_reads_and_appends_are_rejected() {
    use std::os::unix::fs::symlink;

    let dir = temp_root("symlink");
    fs::create_dir_all(&dir).unwrap();
    let real = dir.join("real");
    let link = dir.join("link");
    fs::write(&real, b"secret").unwrap();
    symlink(&real, &link).unwrap();
    assert!(read_no_symlink(&link).is_err());
    assert!(append_private_jsonl(&link, r#"{"overwrite":true}"#).is_err());
    assert_eq!(fs::read(&real).unwrap(), b"secret");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn bounded_regular_reads_enforce_the_hard_byte_cap() {
    let dir = temp_root("bounded-regular-read");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("input.pem");

    fs::write(&path, b"1234").unwrap();
    assert_eq!(read_no_symlink_limited(&path, 4).unwrap(), b"1234");
    fs::write(&path, b"12345").unwrap();
    assert_eq!(
        read_no_symlink_limited(&path, 4).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn limited_load_reads_within_cap_and_sets_oversized_aside() {
    use serde::{Deserialize, Serialize};
    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct S {
        n: u32,
    }
    let dir = temp_root("limited");
    let path = dir.join("s.json");

    // Under the cap → loads normally.
    write_private_atomic(&path, br#"{"n":7}"#).unwrap();
    assert_eq!(load_json_or_default_limited::<S>(&path, 1024), S { n: 7 });

    // Over the cap → default, and the offending file is moved to `*.too-large.bak`
    // (never destroyed, so nothing is silently lost).
    let big = format!(r#"{{"n":7,"pad":"{}"}}"#, "x".repeat(2048));
    write_private_atomic(&path, big.as_bytes()).unwrap();
    assert_eq!(load_json_or_default_limited::<S>(&path, 1024), S::default());
    assert!(!path.exists());
    assert!(path.with_extension("too-large.bak").exists());

    // Invalid UTF-8 under the cap is still present-but-unreadable and must be preserved.
    write_private_atomic(&path, &[0xff, 0xfe, 0xfd]).unwrap();
    assert_eq!(load_json_or_default_limited::<S>(&path, 1024), S::default());
    assert!(!path.exists());
    assert!(path.with_extension("unreadable.bak").exists());

    // Missing file → default (no panic, no backup).
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(load_json_or_default_limited::<S>(&path, 1024), S::default());
}

#[test]
fn present_but_unreadable_file_is_backed_up_not_clobbered() {
    use serde::{Deserialize, Serialize};
    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct S {
        n: u32,
    }
    let dir = temp_root("unreadable");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("s.json");
    // Invalid UTF-8 is present-but-unreadable: preserve it, don't silently default+clobber.
    fs::write(&path, [0xff, 0xfe, 0xfd]).unwrap();
    assert_eq!(load_json_or_default::<S>(&path), S::default());
    assert!(!path.exists(), "the unreadable file is moved aside");
    assert!(
        path.with_extension("unreadable.bak").exists(),
        "present-but-unreadable file must be preserved as a backup",
    );
    // A genuinely missing file leaves no backup.
    let missing = dir.join("missing.json");
    assert_eq!(load_json_or_default::<S>(&missing), S::default());
    assert!(!missing.with_extension("unreadable.bak").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn secret_backup_retention_keeps_newest_and_prunes_old_recovery_files() {
    let dir = temp_root("secret-backup-retention");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    let mut newest = PathBuf::new();

    for idx in 0..(SECRET_BACKUP_RETENTION + 2) {
        fs::write(&path, format!("secret-{idx}")).unwrap();
        newest = backup_aside_secret(&path).unwrap();
    }

    let backups = recovery_backups(&path).unwrap();
    assert_eq!(backups.len(), SECRET_BACKUP_RETENTION);
    assert!(backups.iter().any(|backup| backup.path == newest));
    assert_eq!(
        fs::read_to_string(&newest).unwrap(),
        format!("secret-{}", SECRET_BACKUP_RETENTION + 1)
    );
    assert!(!path.exists());
    let _ = fs::remove_dir_all(dir);
}

mod recover {
    use super::*;
    use serde::{Deserialize, Serialize};
    use serde_json::json;

    #[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Mode {
        #[default]
        Balanced,
        Aggressive,
    }

    #[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Inner {
        mode: Mode,
        weight: f32,
        label: String,
    }

    #[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Row {
        id: String,
        kind: Mode,
    }

    #[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Store {
        volume: u8,
        name: String,
        inner: Inner,
        log: Vec<Row>,
    }

    #[test]
    fn bad_array_element_is_dropped_not_the_whole_log() {
        let value = json!({
            "log": [
                { "id": "a", "kind": "balanced" },
                { "id": "b", "kind": "wild" },        // drifted enum
                { "id": "c", "kind": "aggressive" },
            ],
        });
        let recovered = recover_lenient::<Store>(value);
        assert_eq!(
            recovered.log,
            vec![
                Row {
                    id: "a".into(),
                    kind: Mode::Balanced
                },
                Row {
                    id: "c".into(),
                    kind: Mode::Aggressive
                },
            ],
            "only the drifted record is dropped",
        );
    }

    #[test]
    fn corrupt_file_is_backed_up_and_defaulted() {
        let dir = temp_root("recover-corrupt");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.json");
        fs::write(&path, b"this is not { json").unwrap();

        let recovered = load_json_or_default::<Store>(&path);
        assert_eq!(recovered, Store::default());
        assert!(
            dir.join("store.corrupt.bak").exists(),
            "unparseable file must be preserved as a backup, not destroyed",
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_file_is_default_without_backup() {
        let dir = temp_root("recover-missing");
        let path = dir.join("store.json");
        assert_eq!(load_json_or_default::<Store>(&path), Store::default());
        assert!(!dir.join("store.corrupt.bak").exists());
    }
}
