//! Audio files and folders named on the command line or handed over by a second launch.

use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::api::Song;

use super::{LocalIndex, LocalScanRoot, LocalTrack, metadata, scan_roots};

/// Resolve each path to a canonical one, so the player (which may run in another working
/// directory) opens exactly what the launcher meant.
pub fn canonicalize_inputs(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    paths
        .into_iter()
        .map(|path| {
            path.canonicalize()
                .with_context(|| format!("Could not open {}", path.display()))
        })
        .collect()
}

/// Read every file, and every audio file under every folder, as playable songs.
pub fn read_inputs(paths: Vec<PathBuf>) -> Result<Vec<Song>> {
    let mut songs = Vec::new();
    for path in paths {
        let name = path.display().to_string();
        read_input(path, &mut songs).with_context(|| format!("Could not open {name}"))?;
    }
    Ok(songs)
}

fn read_input(path: PathBuf, songs: &mut Vec<Song>) -> Result<()> {
    let path = path.canonicalize()?;
    let file_metadata = path.metadata()?;
    if file_metadata.is_dir() {
        let scan = scan_roots(
            &[LocalScanRoot::recursive(path.clone())],
            &LocalIndex::default(),
        );
        anyhow::ensure!(
            !scan.index.tracks().is_empty(),
            "No audio files in {}",
            path.display()
        );
        songs.extend(scan.index.tracks().iter().map(LocalTrack::to_song));
        return Ok(());
    }
    anyhow::ensure!(
        file_metadata.is_file(),
        "Not a regular audio file: {}",
        path.display()
    );
    let modified = file_metadata
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64);
    songs.push(
        metadata::read_track(path, file_metadata.len(), modified)
            .track
            .to_song(),
    );
    Ok(())
}
