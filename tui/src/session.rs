//! Small last-session cache: the queue snapshot restored on the next launch.
//!
//! Track history still lives in the library. This cache stores the queue order and cursor that
//! history cannot reconstruct. Because it is transient playback state, an app/schema version
//! mismatch discards it instead of trying to reinterpret stale queue entries.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::queue::QueueSnapshot;
use crate::util::safe_fs;

const SESSION_CACHE_FILE: &str = "session.json";
const SESSION_SCHEMA_VERSION: u32 = 2;
const SESSION_CACHE_MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionCache {
    pub schema_version: u32,
    pub app_version: String,
    pub queue: Option<QueueSnapshot>,
}

impl Default for SessionCache {
    fn default() -> Self {
        Self {
            schema_version: SESSION_SCHEMA_VERSION,
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            queue: None,
        }
    }
}

impl SessionCache {
    pub(crate) fn preflight_persistence_recovery()
    -> Result<(), crate::persist::StartupRecoveryError> {
        let Some(path) = session_cache_path() else {
            return Ok(());
        };
        crate::persist::preflight_journal_recovery::<Self>(
            crate::persist::StoreKind::Session,
            &path,
            SESSION_CACHE_MAX_BYTES,
        )
    }

    pub fn with_queue(queue: QueueSnapshot) -> Self {
        Self {
            queue: Some(queue),
            ..Self::default()
        }
    }

    pub fn active_queue(&self) -> Option<&QueueSnapshot> {
        self.queue.as_ref().filter(|snapshot| !snapshot.is_empty())
    }

    pub fn load() -> Self {
        let Some(path) = session_cache_path() else {
            return Self::default();
        };
        Self::load_from_path(&path)
    }

    pub fn save(&self) -> std::io::Result<()> {
        crate::persist::ensure_persistence_writes_allowed()?;
        let Some(path) = session_cache_path() else {
            return Ok(());
        };
        self.save_to_path(&path)
    }

    pub fn clear() -> std::io::Result<bool> {
        crate::persist::ensure_persistence_writes_allowed()?;
        let Some(path) = session_cache_path() else {
            return Ok(false);
        };
        crate::persist::remove_store_file(&path)
    }

    fn load_from_path(path: &Path) -> Self {
        // A corrupt/duplicated/synced multi-GB session.json is set aside (never slurped into
        // memory at startup), mirroring the size-capped config load; the queue snapshot it
        // holds is itself capped on restore.
        let cache = crate::persist::load_with_journal_recovery(
            crate::persist::StoreKind::Session,
            path,
            SESSION_CACHE_MAX_BYTES,
            || safe_fs::load_json_or_default_limited::<SessionCache>(path, SESSION_CACHE_MAX_BYTES),
        );
        if cache.schema_version != SESSION_SCHEMA_VERSION
            || cache.app_version != env!("CARGO_PKG_VERSION")
        {
            tracing::info!(
                schema = cache.schema_version,
                app_version = %cache.app_version,
                "discarding stale session cache"
            );
            return Self::default();
        }
        cache
    }

    fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        crate::persist::write_store_json(path, self)
    }
}

pub(crate) fn session_cache_path() -> Option<PathBuf> {
    crate::paths::cache_dir().map(|d| d.join(SESSION_CACHE_FILE))
}

#[cfg(test)]
mod tests;
