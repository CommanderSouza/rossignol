use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Serialize, de::DeserializeOwned};

use super::{
    INTENT_SNAPSHOT_MAX_BYTES, JournalCandidate, JournalOrder, StoreKind,
    acquire_intent_lock_with_budget, read_journal_state, sha256_hex, sibling_path_from_record,
};

const COHERENT_LOAD_LOCK_TOTAL_BUDGET: Duration = Duration::from_secs(15);
const COHERENT_LOAD_LOCK_ATTEMPT_BUDGET: Duration = Duration::from_secs(5);

/// Coherent ownership for one config load, acquired before the base file is inspected.
///
/// Config recovery can back up an invalid base, repair raw JSON, and write
/// the resulting snapshot. Keeping this guard alive across that entire sequence prevents a base
/// value read before a concurrent writer's commit from being installed after that newer commit.
pub(crate) struct ConfigRecoveryGuard {
    state: ConfigRecoveryGuardState,
}

enum ConfigRecoveryGuardState {
    Coherent {
        path: PathBuf,
        lock: crate::util::safe_fs::AdvisoryFileLock,
    },
    ReadOnly {
        path: PathBuf,
    },
}

struct ConfigRecoveryReceipt {
    order: JournalOrder,
    raw_line: String,
}

/// Raw config plus the exact journal candidate that produced it, while coherent ownership is
/// still held. Installation consumes the transaction so settlement cannot be performed twice.
pub(crate) struct ConfigRecoveryTransaction {
    state: ConfigRecoveryTransactionState,
}

enum ConfigRecoveryTransactionState {
    Coherent {
        path: PathBuf,
        lock: crate::util::safe_fs::AdvisoryFileLock,
        value: serde_json::Value,
        receipt: Option<ConfigRecoveryReceipt>,
    },
    ReadOnly {
        value: serde_json::Value,
    },
}

#[derive(Debug)]
enum RecoveryLockError {
    ContentionDeadline {
        store: StoreKind,
        attempts: u64,
        budget: Duration,
    },
    Io {
        store: StoreKind,
        error: std::io::Error,
    },
}

impl std::fmt::Display for RecoveryLockError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ContentionDeadline {
                store,
                attempts,
                budget,
            } => write!(
                formatter,
                "timed out loading {} after {attempts} lock attempts over {budget:?}",
                store.label()
            ),
            Self::Io { error, .. } => error.fmt(formatter),
        }
    }
}

impl std::error::Error for RecoveryLockError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ContentionDeadline { .. } => None,
            Self::Io { error, .. } => Some(error),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupRecoveryFailure {
    ContentionDeadline {
        attempts: u64,
        budget: Duration,
    },
    LockFailure {
        kind: std::io::ErrorKind,
        error: String,
    },
    ArtifactUnverifiable {
        kind: std::io::ErrorKind,
        error: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupRecoveryError {
    pub store: StoreKind,
    pub failure: StartupRecoveryFailure,
}

impl std::fmt::Display for StartupRecoveryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "startup refused to continue after {} recovery lock failure: ",
            self.store.label()
        )?;
        match &self.failure {
            StartupRecoveryFailure::ContentionDeadline { attempts, budget } => write!(
                formatter,
                "another writer remained active for {budget:?} ({attempts} attempts); refusing to overwrite its newer state"
            ),
            StartupRecoveryFailure::LockFailure { error, .. } => write!(
                formatter,
                "{error}; refusing to run without coherent persistence ownership"
            ),
            StartupRecoveryFailure::ArtifactUnverifiable { error, .. } => write!(
                formatter,
                "{error}; refusing to supersede an unverifiable recovery artifact"
            ),
        }
    }
}

impl std::error::Error for StartupRecoveryError {}

impl RecoveryLockError {
    fn startup_error(&self) -> StartupRecoveryError {
        match self {
            Self::ContentionDeadline {
                store,
                attempts,
                budget,
            } => StartupRecoveryError {
                store: *store,
                failure: StartupRecoveryFailure::ContentionDeadline {
                    attempts: *attempts,
                    budget: *budget,
                },
            },
            Self::Io { store, error } => StartupRecoveryError {
                store: *store,
                failure: StartupRecoveryFailure::LockFailure {
                    kind: error.kind(),
                    error: error.to_string(),
                },
            },
        }
    }
}

impl StartupRecoveryError {
    pub(crate) fn artifact(store: StoreKind, error: std::io::Error) -> Self {
        Self {
            store,
            failure: StartupRecoveryFailure::ArtifactUnverifiable {
                kind: error.kind(),
                error: error.to_string(),
            },
        }
    }
}

#[cfg(not(test))]
static STARTUP_RECOVERY_ERROR: std::sync::OnceLock<std::sync::Mutex<Option<StartupRecoveryError>>> =
    std::sync::OnceLock::new();

#[cfg(test)]
thread_local! {
    static STARTUP_RECOVERY_ERROR: std::cell::RefCell<Option<StartupRecoveryError>> = const {
        std::cell::RefCell::new(None)
    };
}

#[cfg(not(test))]
fn startup_recovery_error() -> Option<StartupRecoveryError> {
    STARTUP_RECOVERY_ERROR
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| {
            tracing::error!("recovering poisoned startup persistence error latch");
            poisoned.into_inner()
        })
        .clone()
}

#[cfg(test)]
fn startup_recovery_error() -> Option<StartupRecoveryError> {
    STARTUP_RECOVERY_ERROR.with(|error| error.borrow().clone())
}

fn latch_startup_recovery_error(error: StartupRecoveryError) {
    tracing::error!(%error, "persistence startup preflight will abort");
    let mutation_revoke_reason = std::sync::Arc::from(error.to_string());
    #[cfg(not(test))]
    {
        let mut latched = STARTUP_RECOVERY_ERROR
            .get_or_init(|| std::sync::Mutex::new(None))
            .lock()
            .unwrap_or_else(|poisoned| {
                tracing::error!("recovering poisoned startup persistence error latch");
                poisoned.into_inner()
            });
        if latched.is_none() {
            *latched = Some(error);
        }
    }
    #[cfg(test)]
    STARTUP_RECOVERY_ERROR.with(|latched| {
        let mut latched = latched.borrow_mut();
        if latched.is_none() {
            *latched = Some(error);
        }
    });
    crate::util::safe_fs::revoke_process_mutations(mutation_revoke_reason);
}

pub fn ensure_startup_recovery_coherent() -> Result<(), StartupRecoveryError> {
    match startup_recovery_error() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Refuse every persistence mutation after coherent recovery ownership was lost.
///
/// Some callers (maintenance CLI paths) do not have the TUI startup preflight, and a
/// runtime store reload can fail after actors are already running. Keeping this guard process-wide
/// ensures those paths can continue read-only without ever overwriting the writer whose lock timed
/// out. The typed startup error remains available through [`ensure_startup_recovery_coherent`];
/// write APIs surface the same failure through their existing `io::Result` contracts.
pub(crate) fn ensure_persistence_writes_allowed() -> std::io::Result<()> {
    super::writer_lease_allows_mutation()?;
    ensure_startup_recovery_coherent().map_err(|error| {
        std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            format!("persistence writes are disabled: {error}"),
        )
    })
}

pub(crate) fn write_store_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    ensure_persistence_writes_allowed()?;
    crate::util::safe_fs::write_private_atomic_json(path, value)
}

/// Serialize a direct config save with the same intent lock used by journaled actor writes and
/// config recovery. Actor-owned snapshots call [`write_store_json`] only after their outer
/// journal transaction has already acquired this lock.
pub(crate) fn write_config_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    ensure_persistence_writes_allowed()?;
    let _lock = super::acquire_intent_lock(path)?;
    write_store_json(path, value)
}

pub(crate) fn remove_store_file(path: &Path) -> std::io::Result<bool> {
    ensure_persistence_writes_allowed()?;
    let existed = match std::fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    // Sync the parent after unlink (and
    // after an already-absent retry) before the caller is allowed to advance that commit frontier.
    crate::util::safe_fs::remove_private_file_durable(path)?;
    Ok(existed)
}

/// Inspect one store's recovery frontier without invoking its ordinary base loader or migration
/// finalizer. Startup calls this for *every* store before any loader is allowed to back up,
/// repair, migrate, or save bytes.
pub(crate) fn preflight_journal_recovery<T>(
    kind: StoreKind,
    path: &Path,
    max_bytes: u64,
) -> Result<(), StartupRecoveryError>
where
    T: DeserializeOwned + Serialize + Default,
{
    ensure_startup_recovery_coherent()?;
    if super::persistence_access().is_read_only() {
        // Deliberate secondary/reader processes never replay or repair recovery artifacts. Their
        // later loaders use the strict byte-for-byte read-only path as well.
        return Ok(());
    }
    let _lock = acquire_coherent_load_lock(kind, path).map_err(|error| {
        let error = error.startup_error();
        latch_startup_recovery_error(error.clone());
        error
    })?;
    replay_locked::<T>(kind, path, max_bytes)
        .map(|_| ())
        .map_err(|error| {
            let error = StartupRecoveryError::artifact(kind, error);
            latch_startup_recovery_error(error.clone());
            error
        })
}

#[cfg(test)]
pub(crate) fn clear_startup_recovery_error_for_test() {
    STARTUP_RECOVERY_ERROR.with(|error| *error.borrow_mut() = None);
    crate::util::safe_fs::clear_process_mutation_revoke_for_test();
}

#[cfg(test)]
pub(crate) fn latch_startup_recovery_error_for_test(store: StoreKind) {
    clear_startup_recovery_error_for_test();
    latch_startup_recovery_error(StartupRecoveryError {
        store,
        failure: StartupRecoveryFailure::ArtifactUnverifiable {
            kind: std::io::ErrorKind::InvalidData,
            error: "injected unverifiable recovery artifact".to_owned(),
        },
    });
}

/// Load the base store and its recovery journal while holding the same advisory lock used by
/// writers. A committed/no-candidate frontier is therefore paired with the post-commit store,
/// never with a base value read before the writer acquired the lock.
pub(crate) fn load_with_journal_recovery<T, F>(
    kind: StoreKind,
    path: &Path,
    max_bytes: u64,
    load_current: F,
) -> T
where
    T: DeserializeOwned + Serialize + Default,
    F: FnOnce() -> T,
{
    load_with_journal_recovery_then(kind, path, max_bytes, load_current, |_| {})
}

/// Config migration uses the finalizer to persist a recovered default before releasing the
/// journal lock. Other stores should use [`load_with_journal_recovery`].
pub(crate) fn load_with_journal_recovery_then<T, F, G>(
    kind: StoreKind,
    path: &Path,
    max_bytes: u64,
    load_current: F,
    finish: G,
) -> T
where
    T: DeserializeOwned + Serialize + Default,
    F: FnOnce() -> T,
    G: FnOnce(&T),
{
    load_with_journal_recovery_then_using(kind, path, max_bytes, load_current, finish, || {
        acquire_coherent_load_lock(kind, path)
    })
}

fn load_with_journal_recovery_then_using<T, F, G, L, H>(
    kind: StoreKind,
    path: &Path,
    max_bytes: u64,
    load_current: F,
    finish: G,
    acquire: L,
) -> T
where
    T: DeserializeOwned + Serialize + Default,
    F: FnOnce() -> T,
    G: FnOnce(&T),
    L: FnOnce() -> Result<H, RecoveryLockError>,
{
    if let super::PersistenceAccess::ReadOnly { reason } = super::persistence_access() {
        tracing::warn!(
            store = kind.label(),
            %reason,
            "loading store through the strict read-only persistence path"
        );
        // Writer-lease losers may run only as explicit secondary read-only instances. Do not call
        // ordinary loaders: they can back up corrupt files, repair counts,
        // or run a migration finalizer before the first frame explains the read-only mode.
        return load_read_only(path, max_bytes);
    }
    if let Err(error) = ensure_startup_recovery_coherent() {
        tracing::warn!(
            store = kind.label(),
            blocked_by = error.store.label(),
            "loading store read-only after an earlier persistence startup failure"
        );
        return load_read_only(path, max_bytes);
    }
    match acquire() {
        Ok(_lock) => {
            let recovered = match replay_locked(kind, path, max_bytes) {
                Ok(Some(recovered)) => recovered,
                Ok(None) => load_current(),
                Err(error) => {
                    let startup_error = StartupRecoveryError::artifact(kind, error);
                    latch_startup_recovery_error(startup_error.clone());
                    tracing::warn!(
                        store = kind.label(),
                        error = %startup_error,
                        "loading store read-only after unverifiable persistence recovery"
                    );
                    // The normal loader can move corrupt state aside and the finalizer can save
                    // migrations. An authoritative intent that cannot be verified must latch the
                    // process read-only before either closure gets a chance to mutate the base.
                    return load_read_only(path, max_bytes);
                }
            };
            finish(&recovered);
            recovered
        }
        Err(error) => {
            latch_startup_recovery_error(error.startup_error());
            tracing::warn!(
                store = kind.label(),
                error = %error,
                "loading store read-only after persistence intent-lock failure"
            );
            // Neither supplied closure is safe without ownership: normal base loaders may move
            // corrupt files aside, while `finish` may persist migrated/default state. Use a
            // strictly read-only decoder so failed lock setup cannot trigger an uncoordinated
            // mutation. Lock contention itself is retried through the finite coherent-load
            // deadline above; after that, read-only fallback is the explicit recoverable outcome.
            load_read_only(path, max_bytes)
        }
    }
}

fn acquire_coherent_load_lock(
    kind: StoreKind,
    path: &Path,
) -> Result<crate::util::safe_fs::AdvisoryFileLock, RecoveryLockError> {
    acquire_coherent_load_lock_with(
        kind,
        path,
        COHERENT_LOAD_LOCK_TOTAL_BUDGET,
        COHERENT_LOAD_LOCK_ATTEMPT_BUDGET,
        acquire_intent_lock_with_budget,
        Instant::now,
    )
}

fn acquire_coherent_load_lock_with<T, A, N>(
    kind: StoreKind,
    path: &Path,
    total_budget: Duration,
    attempt_budget: Duration,
    mut acquire: A,
    now: N,
) -> Result<T, RecoveryLockError>
where
    A: FnMut(&Path, Duration) -> std::io::Result<T>,
    N: Fn() -> Instant,
{
    let started = now();
    let deadline = started + total_budget;
    let mut attempts = 0_u64;
    loop {
        let remaining = deadline.saturating_duration_since(now());
        if remaining.is_zero() {
            return Err(RecoveryLockError::ContentionDeadline {
                store: kind,
                attempts,
                budget: total_budget,
            });
        }
        let slice = remaining.min(attempt_budget);
        match acquire(path, slice) {
            Ok(lock) => return Ok(lock),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                attempts = attempts.saturating_add(1);
                if now() >= deadline {
                    return Err(RecoveryLockError::ContentionDeadline {
                        store: kind,
                        attempts,
                        budget: total_budget,
                    });
                }
                tracing::warn!(
                    store = kind.label(),
                    attempts,
                    remaining_ms = deadline.saturating_duration_since(now()).as_millis(),
                    "waiting for persistence writer before loading a coherent snapshot"
                );
            }
            Err(error) => return Err(RecoveryLockError::Io { store: kind, error }),
        }
    }
}

fn load_read_only<T>(path: &Path, max_bytes: u64) -> T
where
    T: DeserializeOwned + Serialize + Default,
{
    let Ok(bytes) = crate::util::safe_fs::read_no_symlink_limited(path, max_bytes) else {
        return T::default();
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return T::default();
    };
    if let Ok(current) = serde_json::from_str::<T>(&text) {
        return current;
    }
    serde_json::from_str::<serde_json::Value>(&text)
        .map(crate::util::safe_fs::recover_lenient::<T>)
        .unwrap_or_default()
}

/// Replay a pending snapshot while holding the same coherent advisory lock used by PR40's
/// startup loaders. `serde_json::Value` callers retain unknown config keys and can migrate the
/// raw object before typed recovery; the status remains false on any lock/artifact failure.
#[cfg(test)]
pub(crate) fn replay_journaled_snapshot_with_status<T>(
    kind: StoreKind,
    path: &Path,
    current: T,
    max_bytes: u64,
) -> (T, bool)
where
    T: DeserializeOwned + Serialize + Default,
{
    if super::persistence_access().is_read_only() {
        return (current, false);
    }
    if ensure_startup_recovery_coherent().is_err() {
        return (current, false);
    }
    let _lock = match acquire_coherent_load_lock(kind, path) {
        Ok(lock) => lock,
        Err(error) => {
            latch_startup_recovery_error(error.startup_error());
            return (current, false);
        }
    };
    match replay_locked(kind, path, max_bytes) {
        Ok(Some(replayed)) => (replayed, true),
        Ok(None) => (current, false),
        Err(error) => {
            latch_startup_recovery_error(StartupRecoveryError::artifact(kind, error));
            (current, false)
        }
    }
}

/// Begin a config load before inspecting its base file.
///
/// Reader processes and processes that already lost coherent recovery ownership retain the
/// existing strict read-only behavior and therefore carry no lock. A fresh lock failure is
/// latched before the caller can run a mutating backup or migration path.
pub(crate) fn begin_config_recovery(path: &Path) -> ConfigRecoveryGuard {
    if super::persistence_access().is_read_only() || ensure_startup_recovery_coherent().is_err() {
        return ConfigRecoveryGuard {
            state: ConfigRecoveryGuardState::ReadOnly {
                path: path.to_owned(),
            },
        };
    }
    match acquire_coherent_load_lock(StoreKind::Config, path) {
        Ok(lock) => ConfigRecoveryGuard {
            state: ConfigRecoveryGuardState::Coherent {
                path: path.to_owned(),
                lock,
            },
        },
        Err(error) => {
            latch_startup_recovery_error(error.startup_error());
            ConfigRecoveryGuard {
                state: ConfigRecoveryGuardState::ReadOnly {
                    path: path.to_owned(),
                },
            }
        }
    }
}

impl ConfigRecoveryGuard {
    fn path(&self) -> &Path {
        match &self.state {
            ConfigRecoveryGuardState::Coherent { path, .. }
            | ConfigRecoveryGuardState::ReadOnly { path } => path,
        }
    }

    /// Read the config base through the guard so production callers cannot inspect a stale base
    /// before coherent ownership has been resolved.
    pub(crate) fn read_base(&self, max_bytes: u64) -> std::io::Result<Vec<u8>> {
        crate::util::safe_fs::read_no_symlink_limited(self.path(), max_bytes)
    }

    #[cfg(test)]
    pub(crate) fn read_base_with(
        &self,
        max_bytes: u64,
        read: impl FnOnce(&Path, u64) -> std::io::Result<Vec<u8>>,
    ) -> std::io::Result<Vec<u8>> {
        read(self.path(), max_bytes)
    }

    /// Replay a pending raw config object without releasing coherent ownership. Invalid
    /// scalar/array roots remain pending for a future compatible reader and never replace the
    /// valid base object supplied by the caller.
    pub(crate) fn replay(
        self,
        current: serde_json::Value,
        max_bytes: u64,
    ) -> ConfigRecoveryTransaction {
        match self.state {
            ConfigRecoveryGuardState::ReadOnly { .. } => ConfigRecoveryTransaction {
                state: ConfigRecoveryTransactionState::ReadOnly { value: current },
            },
            ConfigRecoveryGuardState::Coherent { path, lock } => {
                let base = current.clone();
                match replay_config_locked(&path, max_bytes) {
                    Ok(Some((candidate, _receipt))) if !candidate.is_object() => {
                        tracing::warn!("refusing non-object pending config snapshot");
                        ConfigRecoveryTransaction {
                            state: ConfigRecoveryTransactionState::Coherent {
                                path,
                                lock,
                                value: base,
                                receipt: None,
                            },
                        }
                    }
                    Ok(Some((value, receipt))) => ConfigRecoveryTransaction {
                        state: ConfigRecoveryTransactionState::Coherent {
                            path,
                            lock,
                            value,
                            receipt: Some(receipt),
                        },
                    },
                    Ok(None) => ConfigRecoveryTransaction {
                        state: ConfigRecoveryTransactionState::Coherent {
                            path,
                            lock,
                            value: current,
                            receipt: None,
                        },
                    },
                    Err(error) => {
                        latch_startup_recovery_error(StartupRecoveryError::artifact(
                            StoreKind::Config,
                            error,
                        ));
                        drop(lock);
                        ConfigRecoveryTransaction {
                            state: ConfigRecoveryTransactionState::ReadOnly { value: current },
                        }
                    }
                }
            }
        }
    }
}

impl ConfigRecoveryTransaction {
    pub(crate) fn has_replayed_candidate(&self) -> bool {
        matches!(
            &self.state,
            ConfigRecoveryTransactionState::Coherent {
                receipt: Some(_),
                ..
            }
        )
    }

    pub(crate) fn into_value(self) -> serde_json::Value {
        match self.state {
            ConfigRecoveryTransactionState::Coherent { lock, value, .. } => {
                drop(lock);
                value
            }
            ConfigRecoveryTransactionState::ReadOnly { value } => value,
        }
    }

    /// Atomically install the raw config and settle only the exact candidate that was replayed.
    /// Any write or settlement error drops coherent ownership without advancing the journal, so
    /// a later load can retry from the same durable receipt.
    pub(crate) fn install_and_settle(self) -> (serde_json::Value, std::io::Result<()>) {
        self.install_and_settle_using(|path, value| {
            crate::util::safe_fs::write_private_atomic_json(path, value)
        })
    }

    #[cfg(test)]
    pub(crate) fn install_and_settle_with(
        self,
        write: impl FnOnce(&Path, &serde_json::Value) -> std::io::Result<()>,
    ) -> (serde_json::Value, std::io::Result<()>) {
        self.install_and_settle_using(write)
    }

    fn install_and_settle_using(
        self,
        write: impl FnOnce(&Path, &serde_json::Value) -> std::io::Result<()>,
    ) -> (serde_json::Value, std::io::Result<()>) {
        match self.state {
            ConfigRecoveryTransactionState::Coherent {
                path,
                lock,
                value,
                receipt,
            } => {
                let result = ensure_persistence_writes_allowed()
                    .and_then(|()| write(&path, &value))
                    .and_then(|()| match receipt {
                        Some(receipt) => settle_config_recovery_locked(&path, &receipt),
                        None => Ok(()),
                    });
                drop(lock);
                (value, result)
            }
            ConfigRecoveryTransactionState::ReadOnly { value } => {
                let result = ensure_persistence_writes_allowed().and_then(|()| {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::WouldBlock,
                        "config recovery has no coherent writer ownership",
                    ))
                });
                (value, result)
            }
        }
    }
}

fn replay_config_locked(
    path: &Path,
    max_bytes: u64,
) -> std::io::Result<Option<(serde_json::Value, ConfigRecoveryReceipt)>> {
    let state = read_journal_state(StoreKind::Config, path).map_err(|error| {
        std::io::Error::new(
            error.kind(),
            format!("could not read config recovery journal: {error}"),
        )
    })?;
    let Some(candidate) = state.candidate.as_ref() else {
        return Ok(None);
    };
    let receipt = ConfigRecoveryReceipt {
        order: candidate.order,
        raw_line: candidate.raw_line.clone(),
    };
    replay_candidate(StoreKind::Config, path, max_bytes, Some(candidate))
        .map(|value| value.map(|value| (value, receipt)))
}

fn settle_config_recovery_locked(
    path: &Path,
    receipt: &ConfigRecoveryReceipt,
) -> std::io::Result<()> {
    settle_config_recovery_locked_using(path, receipt, |path, order| {
        super::commit_journal_generation_locked(StoreKind::Config, path, order)
    })
}

fn settle_config_recovery_locked_using(
    path: &Path,
    receipt: &ConfigRecoveryReceipt,
    commit_ordered: impl FnOnce(&Path, JournalOrder) -> std::io::Result<()>,
) -> std::io::Result<()> {
    ensure_persistence_writes_allowed()?;
    let state = read_journal_state(StoreKind::Config, path)?;
    let Some(candidate) = state.candidate.as_ref() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "installed config recovery candidate is no longer current",
        ));
    };
    if candidate.order == receipt.order && candidate.raw_line == receipt.raw_line {
        commit_ordered(path, receipt.order)
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "installed config recovery receipt no longer matches the journal candidate",
        ))
    }
}

#[cfg(test)]
pub(super) fn replay_journaled_snapshot<T>(
    kind: StoreKind,
    path: &Path,
    current: T,
    max_bytes: u64,
) -> T
where
    T: DeserializeOwned + Serialize + Default,
{
    replay_journaled_snapshot_with_status(kind, path, current, max_bytes).0
}

fn replay_locked<T>(kind: StoreKind, path: &Path, max_bytes: u64) -> std::io::Result<Option<T>>
where
    T: DeserializeOwned + Serialize + Default,
{
    let state = read_journal_state(kind, path).map_err(|error| {
        std::io::Error::new(
            error.kind(),
            format!("could not read {} recovery journal: {error}", kind.label()),
        )
    })?;
    replay_candidate(kind, path, max_bytes, state.candidate.as_ref())
}

fn replay_candidate<T>(
    kind: StoreKind,
    path: &Path,
    max_bytes: u64,
    candidate: Option<&JournalCandidate>,
) -> std::io::Result<Option<T>>
where
    T: DeserializeOwned + Serialize + Default,
{
    let Some(candidate) = candidate else {
        return Ok(None);
    };
    let JournalCandidate {
        sidecar, sha256, ..
    } = candidate;
    let sidecar_path = sibling_path_from_record(path, sidecar).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{} recovery journal names an invalid sidecar", kind.label()),
        )
    })?;
    let cap = max_bytes.min(INTENT_SNAPSHOT_MAX_BYTES);
    let snapshot_bytes = crate::util::safe_fs::read_no_symlink_limited(&sidecar_path, cap)
        .map_err(|error| {
            std::io::Error::new(
                error.kind(),
                format!(
                    "could not verify {} recovery sidecar {}: {error}",
                    kind.label(),
                    sidecar_path.display()
                ),
            )
        })?;
    if sha256_hex(&snapshot_bytes) != *sha256 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{} recovery sidecar checksum mismatch", kind.label()),
        ));
    }
    match serde_json::from_slice::<T>(&snapshot_bytes) {
        Ok(snapshot) => {
            tracing::info!(store = kind.label(), "replayed pending persistence intent");
            Ok(Some(snapshot))
        }
        Err(strict_error) => {
            let value = serde_json::from_slice::<serde_json::Value>(&snapshot_bytes)
                .map_err(|json_error| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!(
                            "{} recovery sidecar is not valid JSON after strict decode failed ({strict_error}): {json_error}",
                            kind.label()
                        ),
                    )
                })?;
            tracing::warn!(
                store = kind.label(),
                error = %strict_error,
                "recovering schema-drifted persistence intent field-by-field"
            );
            Ok(Some(crate::util::safe_fs::recover_lenient::<T>(value)))
        }
    }
}

#[cfg(test)]
mod tests;
