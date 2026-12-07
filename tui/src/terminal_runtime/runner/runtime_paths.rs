use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct TerminalRuntimePaths {
    /// Read-only consumers (for example external-tool cookie lookup) may still inspect data.
    pub(super) data_dir: Option<PathBuf>,
    /// Every field below is a mutation destination and is absent for observational instances.
    pub(super) writable_data_dir: Option<PathBuf>,
    pub(super) writable_cache_dir: Option<PathBuf>,
}

pub(super) fn resolve(persistence_read_only: bool) -> TerminalRuntimePaths {
    let data_dir = crate::paths::data_dir();
    let cache_dir = crate::paths::cache_dir();
    let (writable_data_dir, writable_cache_dir) = if persistence_read_only {
        (None, None)
    } else {
        (data_dir.clone(), cache_dir)
    };
    TerminalRuntimePaths {
        data_dir,
        writable_data_dir,
        writable_cache_dir,
    }
}

#[cfg(test)]
mod tests;
