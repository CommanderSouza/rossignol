//! Fail-closed filesystem primitives for credentials and device private keys.
//!
//! Unlike the older private-state helpers, these functions never repair an existing file while
//! reading it. A secret is accepted only from an already-open regular, non-link file with the
//! platform's exact current-user protection.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const TEMP_ATTEMPTS: usize = 8;

/// Atomically replace `path` with bytes stored in a current-user-only file.
///
/// The complete temporary file is protected and synced before publication. If the final parent
/// sync initially fails, an exact protected readback is followed by one parent-sync retry. This
/// makes a response-lost publication idempotent without accepting a different visible file.
pub fn write_owner_only_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    super::ensure_process_mutation_allowed()?;
    if let Some(parent) = path.parent() {
        super::ensure_private_dir(parent)?;
    }
    platform::validate_existing_target(path)?;

    let (temp_path, file) = create_temp_for(path)?;
    let result = write_and_publish(&temp_path, path, file, bytes);
    if result.is_err() {
        cleanup_temp(&temp_path);
    }
    result
}

fn create_temp_for(path: &Path) -> io::Result<(PathBuf, File)> {
    for _ in 0..TEMP_ATTEMPTS {
        let temp_path = super::temp_path_for(path)?;
        match platform::create(&temp_path) {
            Ok(file) => return Ok((temp_path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a private staging file",
    ))
}

fn write_and_publish(
    temp_path: &Path,
    path: &Path,
    mut file: File,
    bytes: &[u8],
) -> io::Result<()> {
    file.write_all(bytes)?;
    file.sync_all()?;
    platform::validate(&file)?;
    let expected = platform::identity(&file)?;
    drop(file);

    super::atomic_replace(temp_path, path)?;

    let final_file = platform::open(path)?;
    platform::validate(&final_file)?;
    if platform::identity(&final_file)? != expected {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "private file identity changed during publication",
        ));
    }
    drop(final_file);
    match super::sync_parent_dir(path) {
        Ok(()) => Ok(()),
        Err(first_error) => {
            let published = read_owner_only_limited(path, bytes.len() as u64)?;
            if published != bytes {
                return Err(first_error);
            }
            super::sync_parent_dir(path)
        }
    }
}

fn cleanup_temp(path: &Path) {
    if fs::remove_file(path).is_ok() {
        let _ = super::sync_parent_dir(path);
    }
}

/// Read a bounded current-user-only file without following a link or repairing permissions.
pub fn read_owner_only_limited(path: &Path, max_bytes: u64) -> io::Result<Vec<u8>> {
    let file = platform::open(path)?;
    platform::validate(&file)?;
    let metadata = file.metadata()?;
    if metadata.len() > max_bytes {
        return Err(too_large());
    }

    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Validate an existing current-user-only regular file without reading its contents.
///
/// This is used before an explicit reset inventories exact private-state artifacts. The later
/// removal still repeats the identity check, so a path replacement between the two operations
/// fails closed.
pub fn validate_owner_only_file(path: &Path) -> io::Result<()> {
    let file = platform::open(path)?;
    platform::validate(&file)?;
    let expected = platform::identity(&file)?;
    platform::require_path_identity(path, &expected)
}

fn too_large() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "private file exceeds its size limit",
    )
}

/// Durably remove a validated current-user-only file.
///
/// A missing file remains an idempotent success followed by the same parent durability boundary.
pub fn remove_owner_only_file_durable(path: &Path) -> io::Result<()> {
    super::ensure_process_mutation_allowed()?;
    let file = match platform::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return super::sync_parent_dir(path);
        }
        Err(error) => return Err(error),
    };
    platform::validate(&file)?;
    let expected = platform::identity(&file)?;
    platform::require_path_identity(path, &expected)?;
    drop(file);

    fs::remove_file(path)?;
    super::sync_parent_dir(path)
}

mod platform {
    use super::*;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

    #[derive(Debug, PartialEq, Eq)]
    pub(super) struct Identity {
        device: u64,
        inode: u64,
    }

    pub(super) fn create(path: &Path) -> io::Result<File> {
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?;
        let hardened = (|| {
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
            validate(&file)
        })();
        match hardened {
            Ok(()) => Ok(file),
            Err(error) => {
                drop(file);
                let _ = fs::remove_file(path);
                Err(error)
            }
        }
    }

    pub(super) fn open(path: &Path) -> io::Result<File> {
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
    }

    pub(super) fn validate(file: &File) -> io::Result<()> {
        let metadata = file.metadata()?;
        if !metadata.is_file()
            || !super::super::is_owned_by_current_user(&metadata)
            || metadata.permissions().mode() & 0o7777 != 0o600
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "private file is not a current-user 0600 regular file",
            ));
        }
        Ok(())
    }

    pub(super) fn identity(file: &File) -> io::Result<Identity> {
        let metadata = file.metadata()?;
        Ok(Identity {
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }

    pub(super) fn require_path_identity(path: &Path, expected: &Identity) -> io::Result<()> {
        let metadata = fs::symlink_metadata(path)?;
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.dev() != expected.device
            || metadata.ino() != expected.inode
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "private file identity changed before removal",
            ));
        }
        Ok(())
    }

    pub(super) fn validate_existing_target(path: &Path) -> io::Result<()> {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "refusing to replace a link or non-file private path",
                ))
            }
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests;
