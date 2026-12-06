//! Typed persistence-capability classification for non-interactive CLI entrypoints.
//!
//! Classification deliberately runs before the command parser so help and provable usage errors
//! can exit without contending for the writer lease. Ambiguous forms fail closed as writers; only
//! syntactically provable observational forms are downgraded to read-only access.

use std::ffi::OsString;

#[must_use]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliPersistenceCapability {
    NotRequired,
    ReadOnly,
    Writer,
}

impl CliPersistenceCapability {
    pub const fn requires_persistence(self) -> bool {
        match self {
            Self::NotRequired => false,
            Self::ReadOnly | Self::Writer => true,
        }
    }

    pub const fn allows_writes(self) -> bool {
        match self {
            Self::NotRequired | Self::ReadOnly => false,
            Self::Writer => true,
        }
    }
}

#[must_use]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OneShotCommand {
    Doctor,
}

impl OneShotCommand {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Doctor => "doctor",
        }
    }

    pub fn persistence_capability(self, args: &[String]) -> CliPersistenceCapability {
        match self {
            Self::Doctor => doctor_persistence(args),
        }
    }
}

pub const fn interactive_persistence_capability(new_instance: bool) -> CliPersistenceCapability {
    if new_instance {
        CliPersistenceCapability::ReadOnly
    } else {
        CliPersistenceCapability::Writer
    }
}

/// Preserve the CLI's existing lossy `OsString` boundary without exposing non-Unicode arguments
/// to parsers that have always accepted owned UTF-8 strings.
pub fn collect_lossy_cli_args(args: impl IntoIterator<Item = OsString>) -> Vec<String> {
    args.into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn doctor_persistence(args: &[String]) -> CliPersistenceCapability {
    if matches!(args, [command, flag] if command == "privacy" && flag == "--cleanup") {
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

#[cfg(test)]
mod tests;
