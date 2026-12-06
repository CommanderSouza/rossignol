//! Bounded SHA-256 identity of a file being published into a music library.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use sha2::{Digest as _, Sha256};

/// Largest audio file the publisher will identify and copy.
pub(crate) const ARTIFACT_AUDIO_MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArtifactFileIdentity {
    pub(crate) len: u64,
    pub(crate) sha256: String,
}

pub(crate) fn file_identity_from_open(
    file: &mut File,
    path: &Path,
    max_bytes: u64,
) -> io::Result<ArtifactFileIdentity> {
    let initial = file.metadata()?;
    if initial.len() > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "artifact exceeds the {max_bytes} byte identity limit: {}",
                path.display()
            ),
        ));
    }
    file.seek(SeekFrom::Start(0))?;
    let mut reader = BufReader::new(&mut *file);
    let identity = hash_exact_len(&mut reader, initial.len())?;
    drop(reader);
    let final_metadata = file.metadata()?;
    let modified_changed = match (initial.modified(), final_metadata.modified()) {
        (Ok(initial), Ok(final_metadata)) => initial != final_metadata,
        _ => false,
    };
    if final_metadata.len() != initial.len() || modified_changed {
        return Err(io::Error::other(format!(
            "artifact changed while it was identified: {}",
            path.display()
        )));
    }
    Ok(identity)
}

pub(crate) fn hash_exact_len<R: Read>(
    reader: &mut R,
    expected_len: u64,
) -> io::Result<ArtifactFileIdentity> {
    let limit = expected_len
        .checked_add(1)
        .ok_or_else(|| io::Error::other("artifact size cannot be bounded"))?;
    let mut bounded = reader.take(limit);
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut len = 0_u64;
    loop {
        let read = bounded.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        len = len
            .checked_add(read as u64)
            .ok_or_else(|| io::Error::other("artifact size overflow"))?;
        hasher.update(&buffer[..read]);
    }
    if len != expected_len {
        return Err(io::Error::other(format!(
            "artifact changed while it was identified (expected {expected_len} bytes, read {len})"
        )));
    }
    Ok(ArtifactFileIdentity {
        len,
        sha256: hex_digest(&hasher.finalize()),
    })
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}
