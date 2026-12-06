//! Platform child-tree ownership for transient helper processes.

use crate::util::process::ProcessProfile;

/// Owns every process descended from a child that must not outlive its caller.
///
/// Tokio's `kill_on_drop` and `Child::kill` only target the direct child. Media and yt-dlp
/// processes can also launch ffmpeg, a JavaScript runtime, or other helpers, so they are placed in
/// a process group on Unix and a kill-on-close Job Object on Windows. Owners must terminate this
/// guard before dropping the child because its Windows fallback borrows the process handle.
pub(crate) struct ChildTreeGuard {
    pgid: Option<libc::pid_t>,
    armed: bool,
}

impl ChildTreeGuard {
    pub(crate) fn for_std(child: &std::process::Child, profile: ProcessProfile) -> Self {
        if !profile.owns_child_tree() {
            return Self::unarmed();
        }

        Self::armed(Some(child.id()).and_then(|id| libc::pid_t::try_from(id).ok()))
    }

    pub(crate) fn for_tokio(child: &tokio::process::Child, profile: ProcessProfile) -> Self {
        if !profile.owns_child_tree() {
            return Self::unarmed();
        }

        Self::armed(child.id().and_then(|id| libc::pid_t::try_from(id).ok()))
    }

    fn armed(pgid: Option<libc::pid_t>) -> Self {
        Self { pgid, armed: true }
    }

    fn unarmed() -> Self {
        Self {
            pgid: None,
            armed: false,
        }
    }

    /// Synchronously terminates any remaining member of the owned process tree.
    ///
    /// This is also used after the direct child exits successfully: a detached helper that kept
    /// no output pipe open must still not escape the lifetime of the media/helper invocation.
    pub(crate) fn terminate(&mut self) {
        if !self.armed {
            return;
        }
        if let Some(pgid) = self.pgid {
            super::process::terminate_process_group(pgid);
        }
        self.armed = false;
    }

    /// Stop retaining a raw process-group id without signalling it.
    ///
    /// Unix guardian shutdown uses this only after non-reaping child observation failed and every
    /// emergency pid hook was removed. It must then call `Child::wait` directly; signalling the
    /// group after that wait could target a reused generation.
    pub(crate) fn release_without_termination(&mut self) {
        self.pgid = None;
        self.armed = false;
    }
}

impl Drop for ChildTreeGuard {
    fn drop(&mut self) {
        self.terminate();
    }
}
