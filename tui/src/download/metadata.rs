use std::path::Path;

use anyhow::{Context as _, Result, bail};

use crate::api::Song;

/// Open the reported file without following symlinks and check that it really resolves under
/// the download directory.
pub(super) fn validate_downloaded_path(path: &Path, directory: &Path) -> Result<std::fs::Metadata> {
    let file = crate::util::safe_fs::open_regular_no_symlink(path)
        .with_context(|| format!("downloaded file not found: {}", path.display()))?;
    let metadata = file.metadata()?;
    let canonical_directory = std::fs::canonicalize(directory).with_context(|| {
        format!(
            "download directory could not be resolved: {}",
            directory.display()
        )
    })?;
    let resolved = std::fs::canonicalize(path)
        .with_context(|| format!("downloaded path could not be resolved: {}", path.display()))?;
    if !resolved.starts_with(&canonical_directory) {
        bail!(
            "downloaded path escaped the download directory: {}",
            path.display()
        );
    }
    Ok(metadata)
}

/// Best-effort tags and sidecar for a finished download.
pub(super) fn write_download_metadata(song: &Song, path: &Path) {
    if let Err(error) = crate::downloads::write_audio_tags_staged(song, path) {
        tracing::warn!(%error, path = %path.display(), "could not write download audio tags");
    }
    if let Err(error) = crate::downloads::write_sidecar(song, path) {
        tracing::warn!(%error, path = %path.display(), "could not write download sidecar");
    }
}
