use super::*;

fn temp_root(name: &str) -> PathBuf {
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).expect("random test suffix");
    let suffix = random
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    std::env::temp_dir().join(format!(
        "rossignol-owner-only-{name}-{}-{suffix}",
        std::process::id()
    ))
}

#[test]
fn bounded_read_and_atomic_overwrite_use_only_complete_contents() {
    let directory = temp_root("overwrite");
    let path = directory.join("vault.key");

    write_owner_only_atomic(&path, b"old private value").expect("write old value");
    assert_eq!(
        read_owner_only_limited(&path, 17).expect("read exact bound"),
        b"old private value"
    );
    assert_eq!(
        read_owner_only_limited(&path, 16)
            .expect_err("reject oversized value")
            .kind(),
        io::ErrorKind::InvalidData
    );

    write_owner_only_atomic(&path, b"new").expect("replace with new value");
    assert_eq!(
        read_owner_only_limited(&path, 3).expect("read replacement"),
        b"new"
    );
    let temp_prefix = format!(
        ".{}.tmp.",
        path.file_name().expect("file name").to_string_lossy()
    );
    assert!(
        fs::read_dir(&directory)
            .expect("read private directory")
            .all(|entry| !entry
                .expect("directory entry")
                .file_name()
                .to_string_lossy()
                .starts_with(&temp_prefix))
    );
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn unix_symlink_is_rejected_without_touching_its_target() {
    use std::os::unix::fs::symlink;

    let directory = temp_root("unix-link");
    super::super::ensure_private_dir(&directory).expect("private test directory");
    let target = directory.join("target");
    let link = directory.join("device.key");
    write_owner_only_atomic(&target, b"original").expect("write target");
    symlink(&target, &link).expect("create link");

    assert!(read_owner_only_limited(&link, 1024).is_err());
    assert!(write_owner_only_atomic(&link, b"replacement").is_err());
    assert!(remove_owner_only_file_durable(&link).is_err());
    assert_eq!(
        read_owner_only_limited(&target, 1024).expect("read unchanged target"),
        b"original"
    );
    let _ = fs::remove_dir_all(directory);
}
