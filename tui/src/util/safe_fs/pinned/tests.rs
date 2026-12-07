use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::PinnedDir;
use crate::util::safe_fs::clear_process_mutation_revoke_for_test;

struct MutationRevokeReset;

impl MutationRevokeReset {
    fn clear() -> Self {
        clear_process_mutation_revoke_for_test();
        Self
    }
}

impl Drop for MutationRevokeReset {
    fn drop(&mut self) {
        clear_process_mutation_revoke_for_test();
    }
}

#[test]
fn collision_preserves_existing_sentinel() {
    let _revoke_reset = MutationRevokeReset::clear();
    let root = temp_root("collision");
    let destination = root.join("destination");
    fs::create_dir_all(&destination).unwrap();
    let sentinel = destination.join("artifact.part");
    fs::write(&sentinel, b"sentinel").unwrap();

    let pinned = PinnedDir::open_existing(&root, PathBuf::from("destination").as_path())
        .expect("pin destination");
    let error = pinned
        .create_new(OsStr::new("artifact.part"))
        .expect_err("collision must fail");
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&sentinel).unwrap(), b"sentinel");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn pathname_swap_targets_pinned_original_or_fails_closed() {
    let _revoke_reset = MutationRevokeReset::clear();
    let root = temp_root("path-swap");
    let original_path = root.join("destination");
    let moved_original = root.join("moved-original");
    fs::create_dir_all(&original_path).unwrap();
    let pinned = PinnedDir::open_existing(&root, PathBuf::from("destination").as_path())
        .expect("pin destination");

    fs::rename(&original_path, &moved_original).expect("move pinned directory");
    fs::create_dir(&original_path).expect("install replacement directory");

    if let Ok(mut generation) = pinned.create_new(OsStr::new("owned.part")) {
        generation.file_mut().unwrap().write_all(b"owned").unwrap();
        generation.sync_durable().expect("sync in pinned directory");
        assert_eq!(
            fs::read(moved_original.join("owned.part")).unwrap(),
            b"owned"
        );
    }
    assert!(
        !original_path.join("owned.part").exists(),
        "replacement pathname must never receive the child"
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn rejects_symlink_directory_component() {
    use std::os::unix::fs::symlink;

    let _revoke_reset = MutationRevokeReset::clear();
    let root = temp_root("symlink-component");
    let outside = temp_root("symlink-outside");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();
    symlink(&outside, root.join("redirect")).unwrap();

    assert!(PinnedDir::open_existing(&root, PathBuf::from("redirect").as_path()).is_err());

    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(outside);
}

fn temp_root(label: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "rossignol-safe-fs-pinned-{label}-{}-{nonce}",
        std::process::id()
    ))
}
