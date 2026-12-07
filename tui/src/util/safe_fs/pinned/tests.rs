use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use super::PinnedDir;
use crate::util::safe_fs::{clear_process_mutation_revoke_for_test, revoke_process_mutations};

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
fn read_only_child_opens_without_write_or_delete_access() {
    let _revoke_reset = MutationRevokeReset::clear();
    let root = temp_root("read-only-child");
    fs::create_dir_all(&root).unwrap();
    let source = root.join("source.audio");
    fs::write(&source, b"read-only payload").unwrap();
    let mut permissions = fs::metadata(&source).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&source, permissions).unwrap();

    let pinned = PinnedDir::open_existing(&root, PathBuf::new().as_path()).unwrap();
    let source = pinned
        .open_child_readonly(OsStr::new("source.audio"))
        .expect("read-only source handle");
    let mut file = source.file().unwrap().try_clone().unwrap();
    let mut payload = Vec::new();
    file.read_to_end(&mut payload).unwrap();
    assert_eq!(payload, b"read-only payload");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn rejects_non_basename_children() {
    let _revoke_reset = MutationRevokeReset::clear();
    let root = temp_root("bad-basename");
    fs::create_dir_all(&root).unwrap();
    let pinned = PinnedDir::open_existing(&root, PathBuf::new().as_path()).unwrap();

    for invalid in ["", ".", "..", "nested/child"] {
        let error = pinned
            .create_new(OsStr::new(invalid))
            .expect_err("non-basename must fail");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }

    let _ = fs::remove_dir_all(root);
}

#[test]
fn mutation_revocation_blocks_creation() {
    let _revoke_reset = MutationRevokeReset::clear();
    let root = temp_root("revoked");
    fs::create_dir_all(&root).unwrap();
    let pinned = PinnedDir::open_existing(&root, PathBuf::new().as_path()).unwrap();

    revoke_process_mutations(Arc::from("test recovery failure"));
    let error = pinned
        .create_new(OsStr::new("must-not-exist"))
        .expect_err("revoked mutation must fail");
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    assert!(!root.join("must-not-exist").exists());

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
