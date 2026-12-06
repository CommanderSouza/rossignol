//! Handle-relative creation inside a directory whose kernel identity has been pinned.
//!
//! This module intentionally has no pathname cleanup path. Once a child has been created, a
//! failure leaves that exact generation in place for explicit recovery; deleting by name after
//! losing the handle would risk removing a replacement installed by another process.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Component, Path};
use std::sync::Arc;

use super::{FileObjectId, ensure_process_mutation_allowed, file_object_id};

/// An existing directory held open by kernel handle rather than trusted by pathname after open.
#[derive(Clone, Debug)]
pub(crate) struct PinnedDir {
    inner: Arc<PinnedDirInner>,
}

#[derive(Debug)]
struct PinnedDirInner {
    handle: File,
    identity: FileObjectId,
    private_namespace: bool,
}

/// A newly-created, exclusively-owned child generation inside a [`PinnedDir`].
///
/// The child is never unlinked from `Drop`: an interrupted write is safer to retain for explicit
/// reconciliation than to remove through a pathname which may have been exchanged meanwhile.
#[derive(Debug)]
pub(crate) struct OwnedGeneration {
    parent: PinnedDir,
    file: File,
    identity: FileObjectId,
    basename: OsString,
    residence: GenerationResidence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GenerationResidence {
    Named,
}

impl PinnedDir {
    /// Pin `trusted_root/relative` without following any component below `trusted_root`.
    ///
    /// `trusted_root` must be an absolute, existing, non-symlink/reparse directory. Its ancestors
    /// are the caller's trust boundary. Every component in `relative` is opened relative to the
    /// preceding directory handle with no-follow semantics.
    pub(crate) fn open_existing(trusted_root: &Path, relative: &Path) -> io::Result<Self> {
        Self::open_existing_with_policy(trusted_root, relative, false)
    }

    fn open_existing_with_policy(
        trusted_root: &Path,
        relative: &Path,
        private_namespace: bool,
    ) -> io::Result<Self> {
        if !trusted_root.is_absolute() {
            return Err(invalid_input("trusted root must be an absolute path"));
        }
        if relative.is_absolute() {
            return Err(invalid_input("pinned directory path must be relative"));
        }

        let mut handle = platform::open_root(trusted_root)?;
        ensure_directory_handle(&handle)?;
        if private_namespace {
            ensure_private_directory_handle(&handle)?;
        }

        for component in relative.components() {
            match component {
                Component::Normal(name) => {
                    handle = platform::open_directory_at(&handle, name)?;
                    ensure_directory_handle(&handle)?;
                    if private_namespace {
                        ensure_private_directory_handle(&handle)?;
                    }
                }
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(invalid_input(
                        "pinned directory path may contain only normal relative components",
                    ));
                }
            }
        }

        let identity = file_object_id(&handle)?;
        Ok(Self {
            inner: Arc::new(PinnedDirInner {
                handle,
                identity,
                private_namespace,
            }),
        })
    }

    /// Return the stable object identity captured from the final directory handle.
    pub(crate) fn identity(&self) -> FileObjectId {
        self.inner.identity
    }

    /// Recheck that the held handle still names the pinned non-reparse directory object.
    pub(crate) fn verify(&self) -> io::Result<()> {
        ensure_directory_handle(&self.inner.handle)?;
        verify_identity(
            &self.inner.handle,
            self.inner.identity,
            "pinned directory handle changed identity",
        )
    }

    /// Create one new regular child by a single basename, without replacing any existing name.
    pub(crate) fn create_new(&self, basename: &OsStr) -> io::Result<OwnedGeneration> {
        ensure_process_mutation_allowed()?;
        validate_basename(basename)?;
        self.verify()?;

        let file = platform::create_new_file_at(&self.inner.handle, basename)?;
        ensure_regular_handle(&file)?;
        let identity = file_object_id(&file)?;

        Ok(OwnedGeneration {
            parent: self.clone(),
            file,
            identity,
            basename: basename.to_owned(),
            residence: GenerationResidence::Named,
        })
    }

    /// Open one existing regular child relative to the pinned directory and capture its identity.
    pub(crate) fn open_child(&self, basename: &OsStr) -> io::Result<OwnedGeneration> {
        validate_basename(basename)?;
        self.verify()?;
        let file = platform::open_file_at(&self.inner.handle, basename)?;
        ensure_regular_handle(&file)?;
        let identity = file_object_id(&file)?;
        Ok(OwnedGeneration {
            parent: self.clone(),
            file,
            identity,
            basename: basename.to_owned(),
            residence: GenerationResidence::Named,
        })
    }

    /// Open one existing regular child with read-only kernel access.
    ///
    /// This is the source-copy/readback path. In particular, it does not require write or delete
    /// access on Windows and therefore also works for user-provided read-only artifacts.
    pub(crate) fn open_child_readonly(&self, basename: &OsStr) -> io::Result<OwnedGeneration> {
        validate_basename(basename)?;
        self.verify()?;
        let file = platform::open_file_at_readonly(&self.inner.handle, basename)?;
        ensure_regular_handle(&file)?;
        let identity = file_object_id(&file)?;
        Ok(OwnedGeneration {
            parent: self.clone(),
            file,
            identity,
            basename: basename.to_owned(),
            residence: GenerationResidence::Named,
        })
    }

    /// Durably flush directory metadata through the pinned directory handle.
    pub(crate) fn sync_directory(&self) -> io::Result<()> {
        ensure_process_mutation_allowed()?;
        self.verify()?;
        platform::sync_directory(&self.inner.handle)?;
        self.verify()
    }
}

impl OwnedGeneration {
    /// Borrow the already-open child for handle-only reads.
    pub(crate) fn file(&self) -> io::Result<&File> {
        self.verify()?;
        Ok(&self.file)
    }

    /// Borrow the already-open, exclusively-created file handle for writing.
    ///
    /// Callers should keep this borrow short and call [`Self::sync_durable`] before treating the
    /// generation as published. The mutation gate is checked both here and at the durability
    /// boundary.
    pub(crate) fn file_mut(&mut self) -> io::Result<&mut File> {
        ensure_process_mutation_allowed()?;
        self.verify()?;
        Ok(&mut self.file)
    }

    /// Stable identity of the open child file.
    pub(crate) fn identity(&self) -> FileObjectId {
        self.identity
    }

    /// Set Unix permission bits on this exact owned generation, without resolving its name.
    pub(crate) fn set_mode(&mut self, mode: u32) -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt as _;

        ensure_process_mutation_allowed()?;
        self.verify()?;
        self.file
            .set_permissions(std::fs::Permissions::from_mode(mode & 0o777))?;
        self.verify()
    }

    /// Publish this open generation under a new name in `destination` without replacing a name.
    ///
    /// Linux creates a hard link from the open file object; macOS uses `fclonefileat`, whose
    /// source is likewise the open handle. Unsupported filesystems fail closed. The owned source
    /// generation is intentionally retained.
    pub(crate) fn publish_noreplace(
        &self,
        destination: &PinnedDir,
        basename: &OsStr,
    ) -> io::Result<OwnedGeneration> {
        ensure_process_mutation_allowed()?;
        validate_basename(basename)?;
        self.parent.verify()?;
        destination.verify()?;
        self.verify()?;
        platform::publish_file_at(&self.file, &destination.inner.handle, basename)?;
        destination.sync_directory()?;
        destination.open_child_readonly(basename)
    }

    /// Promote an owned copy into `destination` without replacement and without a successful
    /// stage entry remaining behind.
    ///
    /// Anonymous generations are linked from their exact handle. Named fallbacks are moved with
    /// the platform's no-replace primitive; Windows binds the rename directly to this file
    /// handle. The returned handle is reopened read-only at the final name.
    ///
    /// A named stage may also be promoted inside a directory the app does not privately own, but
    /// only when it never leaves that one directory: the source parent and `destination` must be
    /// the same pinned object. Staying inside one directory is what makes a user-selected
    /// destination reachable at all, because the anonymous residence is Linux-only and a rename
    /// out of an app-owned staging directory fails with `EXDEV` across a mount. The private
    /// namespace was standing in for the identity checks that bracket the rename below, which
    /// still run. What it cannot promise for a directory other writers can reach is that the name
    /// is not swapped between the pre-rename check and the rename itself; a swap is detected
    /// afterwards and reported, and it grants nothing a writer of that directory did not already
    /// have.
    pub(crate) fn promote_noreplace(
        self,
        destination: &PinnedDir,
        basename: &OsStr,
    ) -> io::Result<OwnedGeneration> {
        ensure_process_mutation_allowed()?;
        validate_basename(basename)?;
        self.parent.verify()?;
        destination.verify()?;
        self.verify()?;
        self.file.sync_all()?;

        let promotes_within_one_directory = self.parent.identity() == destination.identity();
        if self.residence == GenerationResidence::Named
            && !self.parent.inner.private_namespace
            && !promotes_within_one_directory
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "named no-replace promotion out of its own directory requires an app-owned private source namespace",
            ));
        }

        let source_is_named = true;
        if self.residence == GenerationResidence::Named {
            match self.parent.open_child_readonly(&self.basename) {
                Ok(current) if current.identity() == self.identity => {}
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "owned stage name was replaced before promotion",
                    ));
                }
                Err(error) => return Err(error),
            }
        }
        platform::promote_file_at(
            &self.file,
            &self.parent.inner.handle,
            &self.basename,
            source_is_named,
            &destination.inner.handle,
            basename,
        )?;
        self.parent.sync_directory()?;
        destination.sync_directory()?;
        let published = destination.open_child_readonly(basename)?;
        if published.identity() != self.identity {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "promoted destination does not match its owned stage identity",
            ));
        }
        Ok(published)
    }

    /// Flush file contents and metadata, then flush the containing pinned directory handle.
    pub(crate) fn sync_durable(&mut self) -> io::Result<()> {
        ensure_process_mutation_allowed()?;
        self.parent.verify()?;
        self.verify()?;
        self.file.flush()?;
        self.file.sync_all()?;
        self.verify()?;
        self.parent.sync_directory()
    }

    fn verify(&self) -> io::Result<()> {
        ensure_regular_handle(&self.file)?;
        verify_identity(
            &self.file,
            self.identity,
            "owned child handle changed identity",
        )
    }
}

fn validate_basename(basename: &OsStr) -> io::Result<()> {
    let mut components = Path::new(basename).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(name)), None) if name == basename => {
            platform::validate_native_basename(basename)
        }
        _ => Err(invalid_input(
            "child name must be exactly one non-empty normal basename",
        )),
    }
}

fn verify_identity(file: &File, expected: FileObjectId, message: &str) -> io::Result<()> {
    let observed = file_object_id(file)?;
    if observed == expected {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::PermissionDenied, message))
    }
}

fn invalid_input(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn ensure_directory_handle(file: &File) -> io::Result<()> {
    if file.metadata()?.is_dir() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "pinned handle is not a directory",
        ))
    }
}

fn ensure_private_directory_handle(file: &File) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;

    let metadata = file.metadata()?;
    // SAFETY: geteuid has no preconditions and only reads process credentials.
    let effective_uid = unsafe { libc::geteuid() };
    if metadata.is_dir() && metadata.uid() == effective_uid && metadata.mode() & 0o777 == 0o700 {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "private pinned directory must be owned by the effective uid with mode 0700",
        ))
    }
}

fn ensure_regular_handle(file: &File) -> io::Result<()> {
    if file.metadata()?.is_file() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "owned generation handle is not a regular file",
        ))
    }
}

mod platform {
    use std::ffi::{CString, OsStr};
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    pub(super) fn open_root(path: &Path) -> io::Result<File> {
        let encoded = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| super::invalid_input("trusted root contains a NUL byte"))?;
        // SAFETY: `encoded` is NUL-terminated, flags request an existing directory, and the
        // returned descriptor is immediately transferred into exactly one `File` owner.
        let fd = unsafe {
            libc::open(
                encoded.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        owned_fd(fd)
    }

    pub(super) fn open_directory_at(parent: &File, name: &OsStr) -> io::Result<File> {
        let encoded = component_cstring(name)?;
        // SAFETY: `parent` owns a live directory descriptor and `encoded` is a single,
        // NUL-terminated component. O_NOFOLLOW rejects a symlink in the opened component.
        let fd = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                encoded.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        owned_fd(fd)
    }

    pub(super) fn create_new_file_at(parent: &File, name: &OsStr) -> io::Result<File> {
        let encoded = component_cstring(name)?;
        // SAFETY: `parent` owns a live directory descriptor and `encoded` is a single,
        // NUL-terminated component. O_EXCL is the no-replace publication boundary, while
        // O_NOFOLLOW prevents a pre-existing symlink from being opened.
        let fd = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                encoded.as_ptr(),
                libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600,
            )
        };
        owned_fd(fd)
    }

    pub(super) fn open_file_at(parent: &File, name: &OsStr) -> io::Result<File> {
        let encoded = component_cstring(name)?;
        // SAFETY: the parent descriptor and single-component C string remain live through the
        // call; O_NOFOLLOW rejects a final symlink and the returned fd has one File owner.
        let fd = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                encoded.as_ptr(),
                libc::O_RDWR | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        owned_fd(fd)
    }

    pub(super) fn open_file_at_readonly(parent: &File, name: &OsStr) -> io::Result<File> {
        let encoded = component_cstring(name)?;
        // SAFETY: the parent descriptor and single-component C string remain live through the
        // call; O_NOFOLLOW rejects a final symlink and O_RDONLY does not require source write
        // permission.
        let fd = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                encoded.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        owned_fd(fd)
    }

    pub(super) fn publish_file_at(
        source: &File,
        destination: &File,
        name: &OsStr,
    ) -> io::Result<()> {
        let encoded = component_cstring(name)?;
        let empty = c"";
        // SAFETY: both descriptors are live, the destination is a pinned directory, and
        // AT_EMPTY_PATH binds the hard link to `source` itself rather than a mutable source name.
        let result = unsafe {
            libc::linkat(
                source.as_raw_fd(),
                empty.as_ptr(),
                destination.as_raw_fd(),
                encoded.as_ptr(),
                libc::AT_EMPTY_PATH,
            )
        };
        if result == 0 {
            return Ok(());
        }
        let first = io::Error::last_os_error();
        if !matches!(first.raw_os_error(), Some(libc::EPERM | libc::ENOENT)) {
            return Err(first);
        }

        // Some Linux policies deny AT_EMPTY_PATH without CAP_DAC_READ_SEARCH. `/proc/self/fd`
        // still names this exact open handle; AT_SYMLINK_FOLLOW dereferences that procfs handle,
        // never a caller-controlled source pathname.
        let proc_path = CString::new(format!("/proc/self/fd/{}", source.as_raw_fd()))
            .expect("decimal file descriptor contains no NUL");
        // SAFETY: proc_path and encoded are live C strings and both descriptors remain open.
        let result = unsafe {
            libc::linkat(
                libc::AT_FDCWD,
                proc_path.as_ptr(),
                destination.as_raw_fd(),
                encoded.as_ptr(),
                libc::AT_SYMLINK_FOLLOW,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub(super) fn promote_file_at(
        source: &File,
        source_parent: &File,
        source_name: &OsStr,
        source_is_named: bool,
        destination: &File,
        destination_name: &OsStr,
    ) -> io::Result<()> {
        if !source_is_named {
            return publish_file_at(source, destination, destination_name);
        }
        let source_name = component_cstring(source_name)?;
        let destination_name = component_cstring(destination_name)?;
        // SAFETY: both pinned directory descriptors and component strings remain live for this
        // atomic no-replace move. The caller holds the private writer lease for the named
        // fallback and verifies its exact identity immediately before this call.
        let result = unsafe {
            libc::renameat2(
                source_parent.as_raw_fd(),
                source_name.as_ptr(),
                destination.as_raw_fd(),
                destination_name.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub(super) fn sync_directory(directory: &File) -> io::Result<()> {
        directory.sync_all()
    }

    pub(super) fn validate_native_basename(name: &OsStr) -> io::Result<()> {
        component_cstring(name).map(|_| ())
    }

    fn component_cstring(name: &OsStr) -> io::Result<CString> {
        CString::new(name.as_bytes())
            .map_err(|_| super::invalid_input("child name contains a NUL byte"))
    }

    fn owned_fd(fd: libc::c_int) -> io::Result<File> {
        if fd < 0 {
            Err(io::Error::last_os_error())
        } else {
            // SAFETY: successful open/openat returned a fresh owned descriptor.
            Ok(unsafe { File::from_raw_fd(fd) })
        }
    }
}

#[cfg(test)]
#[path = "pinned/tests.rs"]
mod tests;
