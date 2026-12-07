
use std::cell::{Cell, RefCell};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::super::{
    JournalIntent, JournalOrderSource, PendingOperation, Snapshot, clear_store_journal,
    intent_journal_path, read_journal_state, unique_intent_sidecar_path, write_journal_intent,
    write_panic_operation,
};
use super::*;

#[test]
fn transient_contention_retries_after_the_first_five_second_slice() {
    let base = Instant::now();
    let elapsed = Cell::new(Duration::ZERO);
    let attempts = Cell::new(0_u64);
    let budgets = RefCell::new(Vec::new());

    let acquired = acquire_coherent_load_lock_with(
        StoreKind::Config,
        Path::new("config.json"),
        Duration::from_secs(15),
        Duration::from_secs(5),
        |_, budget| {
            budgets.borrow_mut().push(budget);
            let attempt = attempts.get() + 1;
            attempts.set(attempt);
            if attempt == 1 {
                elapsed.set(Duration::from_secs(5));
                Err(std::io::Error::new(
                    std::io::ErrorKind::WouldBlock,
                    "first lock slice still contended",
                ))
            } else {
                elapsed.set(Duration::from_secs(6));
                Ok("coherent lock")
            }
        },
        || base + elapsed.get(),
    )
    .unwrap();

    assert_eq!(acquired, "coherent lock");
    assert_eq!(attempts.get(), 2);
    assert_eq!(elapsed.get(), Duration::from_secs(6));
    assert_eq!(
        *budgets.borrow(),
        [Duration::from_secs(5), Duration::from_secs(5)]
    );
}

#[test]
fn permanent_contention_returns_a_typed_error_at_the_total_deadline() {
    let base = Instant::now();
    let elapsed = Cell::new(Duration::ZERO);
    let budgets = RefCell::new(Vec::new());

    let error = acquire_coherent_load_lock_with::<(), _, _>(
        StoreKind::Library,
        Path::new("library.json"),
        Duration::from_millis(12),
        Duration::from_millis(5),
        |_, budget| {
            budgets.borrow_mut().push(budget);
            elapsed.set(elapsed.get() + budget);
            Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "lock remains held",
            ))
        },
        || base + elapsed.get(),
    )
    .unwrap_err();

    assert!(matches!(
        error,
        RecoveryLockError::ContentionDeadline {
            store: StoreKind::Library,
            attempts: 3,
            budget
        } if budget == Duration::from_millis(12)
    ));
    assert_eq!(
        *budgets.borrow(),
        [
            Duration::from_millis(5),
            Duration::from_millis(5),
            Duration::from_millis(2),
        ]
    );
    assert_eq!(elapsed.get(), Duration::from_millis(12));
}

#[test]
fn timeout_latches_startup_abort_without_running_loaders_finalizers_or_new_writes() {
    #[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    struct Tiny {
        value: u8,
    }

    clear_startup_recovery_error_for_test();
    let mut suffix = [0_u8; 8];
    getrandom::fill(&mut suffix).unwrap();
    let suffix = suffix
        .into_iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let directory = std::env::temp_dir().join(format!(
        "rossignol-recovery-startup-abort-{}-{suffix}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("library.json");
    crate::util::safe_fs::write_private_atomic(
        &path,
        serde_json::to_vec(&Tiny { value: 1 }).unwrap().as_slice(),
    )
    .unwrap();

    let load_calls = Cell::new(0_u32);
    let finalizer_calls = Cell::new(0_u32);
    let loaded = load_with_journal_recovery_then_using(
        StoreKind::Library,
        &path,
        1024,
        || {
            load_calls.set(load_calls.get() + 1);
            Tiny { value: 2 }
        },
        |_| finalizer_calls.set(finalizer_calls.get() + 1),
        || {
            Err::<(), _>(RecoveryLockError::ContentionDeadline {
                store: StoreKind::Library,
                attempts: 3,
                budget: Duration::from_secs(15),
            })
        },
    );

    assert_eq!(loaded, Tiny { value: 1 });
    assert_eq!(load_calls.get(), 0);
    assert_eq!(finalizer_calls.get(), 0);
    assert!(matches!(
        ensure_startup_recovery_coherent(),
        Err(StartupRecoveryError {
            store: StoreKind::Library,
            failure: StartupRecoveryFailure::ContentionDeadline {
                attempts: 3,
                budget
            }
        }) if budget == Duration::from_secs(15)
    ));
    assert_eq!(
        crate::util::safe_fs::load_json_or_default_limited::<Tiny>(&path, 1024),
        Tiny { value: 1 },
        "read-only timeout handling must not mutate the store"
    );

    // Simulate the old lock owner committing after our deadline. Non-TUI callers can miss the
    // startup preflight, so the process-wide write gate itself must preserve this completion.
    std::fs::write(
        &path,
        serde_json::to_vec(&Tiny { value: 9 }).unwrap().as_slice(),
    )
    .unwrap();

    let non_store_path = directory.join("other-checkpoint.json");
    let non_store_error =
        crate::util::safe_fs::write_private_atomic(&non_store_path, b"checkpoint").unwrap_err();
    assert_eq!(non_store_error.kind(), std::io::ErrorKind::WouldBlock);
    assert!(!non_store_path.exists());

    let direct_error = write_store_json(&path, &Tiny { value: 2 }).unwrap_err();
    assert_eq!(direct_error.kind(), std::io::ErrorKind::WouldBlock);

    let accepted = JournalOrderSource::for_test(41).accept();
    let journal_error = write_journal_intent(&JournalIntent::Replace {
        order: accepted.order,
        kind: StoreKind::Library,
        path: path.clone(),
        bytes: serde_json::to_vec(&Tiny { value: 3 }).unwrap(),
    })
    .unwrap_err();
    assert_eq!(journal_error.kind(), std::io::ErrorKind::WouldBlock);
    assert!(!intent_journal_path(&path).unwrap().exists());

    let panic_path = path.clone();
    let panic_operation = PendingOperation::save(
        Snapshot::Test {
            kind: StoreKind::Library,
            label: "blocked non-TUI panic writer",
            storage_path: Some(path.clone()),
            writer: Arc::new(move || {
                crate::util::safe_fs::write_private_atomic(&panic_path, b"panic")
            }),
        },
        JournalOrderSource::for_test(42).accept(),
    )
    .panic_operation()
    .unwrap();
    let panic_error = write_panic_operation(&panic_operation).unwrap_err();
    assert_eq!(panic_error.kind(), std::io::ErrorKind::WouldBlock);
    assert!(!intent_journal_path(&path).unwrap().exists());

    assert_eq!(
        crate::util::safe_fs::load_json_or_default_limited::<Tiny>(&path, 1024),
        Tiny { value: 9 },
        "direct, journal, and panic writes must not overwrite the old writer's completion"
    );

    let later_acquire_calls = Cell::new(0_u32);
    let later_load_calls = Cell::new(0_u32);
    let later_finish_calls = Cell::new(0_u32);
    let later = load_with_journal_recovery_then_using(
        StoreKind::Signals,
        &path,
        1024,
        || {
            later_load_calls.set(later_load_calls.get() + 1);
            Tiny { value: 3 }
        },
        |_| later_finish_calls.set(later_finish_calls.get() + 1),
        || {
            later_acquire_calls.set(later_acquire_calls.get() + 1);
            Ok(())
        },
    );
    assert_eq!(later, Tiny { value: 9 });
    assert_eq!(later_acquire_calls.get(), 0);
    assert_eq!(later_load_calls.get(), 0);
    assert_eq!(later_finish_calls.get(), 0);

    clear_startup_recovery_error_for_test();
    let _ = std::fs::remove_dir_all(directory);
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct ArtifactState {
    preserved: u8,
    drifted: u8,
}

fn artifact_test_dir(label: &str) -> std::path::PathBuf {
    let mut suffix = [0_u8; 8];
    getrandom::fill(&mut suffix).unwrap();
    let suffix = suffix
        .into_iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let directory = std::env::temp_dir().join(format!(
        "rossignol-recovery-{label}-{}-{suffix}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

fn seed_artifact_intent(
    path: &Path,
    bytes: Vec<u8>,
    epoch: u64,
) -> (JournalOrder, std::path::PathBuf) {
    let accepted = JournalOrderSource::for_test(epoch).accept();
    write_journal_intent(&JournalIntent::Replace {
        order: accepted.order,
        kind: StoreKind::Config,
        path: path.to_path_buf(),
        bytes,
    })
    .unwrap();
    let sidecar = unique_intent_sidecar_path(path, accepted.order).unwrap();
    (accepted.order, sidecar)
}

fn seed_ordered_config_receipt(
    label: &str,
    epoch: u64,
) -> (
    std::path::PathBuf,
    std::path::PathBuf,
    JournalOrder,
    std::path::PathBuf,
    ConfigRecoveryReceipt,
) {
    let directory = artifact_test_dir(label);
    let path = directory.join("config.json");
    let bytes = serde_json::to_vec(&ArtifactState {
        preserved: 7,
        drifted: 9,
    })
    .unwrap();
    let (order, sidecar) = seed_artifact_intent(&path, bytes, epoch);
    let (_, receipt) = replay_config_locked(&path, 1024).unwrap().unwrap();
    (directory, path, order, sidecar, receipt)
}

#[test]
fn ordered_settlement_faults_preserve_retry_or_recognize_commit() {
    clear_startup_recovery_error_for_test();
    let (directory, path, order, sidecar, receipt) =
        seed_ordered_config_receipt("ordered-commit-pre-visible", 81);
    let journal = intent_journal_path(&path).unwrap();
    let original_journal = std::fs::read(&journal).unwrap();
    let original_sidecar = std::fs::read(&sidecar).unwrap();

    let error = settle_config_recovery_locked_using(&path, &receipt, |_, _| {
        Err(std::io::Error::other("injected pre-visible commit failure"))
    })
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Other);
    assert_eq!(std::fs::read(&journal).unwrap(), original_journal);
    assert_eq!(std::fs::read(&sidecar).unwrap(), original_sidecar);

    settle_config_recovery_locked(&path, &receipt).unwrap();
    let state = read_journal_state(StoreKind::Config, &path).unwrap();
    assert_eq!(state.committed_through, Some(order));
    assert!(state.candidate.is_none());
    assert!(!sidecar.exists());
    std::fs::remove_dir_all(directory).unwrap();

    let (directory, path, order, sidecar, receipt) =
        seed_ordered_config_receipt("ordered-commit-post-visible", 82);
    let error = settle_config_recovery_locked_using(&path, &receipt, |path, order| {
        super::super::commit_journal_generation_locked(StoreKind::Config, path, order)?;
        Err(std::io::Error::other(
            "injected failure after visible commit",
        ))
    })
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Other);
    let state = read_journal_state(StoreKind::Config, &path).unwrap();
    assert_eq!(state.committed_through, Some(order));
    assert!(state.candidate.is_none());
    assert!(!sidecar.exists());
    assert!(replay_config_locked(&path, 1024).unwrap().is_none());
    std::fs::remove_dir_all(directory).unwrap();
}

fn assert_unverifiable_artifact_latches_without_supersession<F>(
    label: &str,
    bytes: Vec<u8>,
    mutate: F,
) where
    F: FnOnce(&Path),
{
    clear_startup_recovery_error_for_test();
    let directory = artifact_test_dir(label);
    let path = directory.join("config.json");
    crate::util::safe_fs::write_private_atomic_json(
        &path,
        &ArtifactState {
            preserved: 1,
            drifted: 2,
        },
    )
    .unwrap();
    let (original_order, sidecar) = seed_artifact_intent(&path, bytes, 71);
    mutate(&sidecar);

    let load_calls = Cell::new(0_u32);
    let finalizer_calls = Cell::new(0_u32);
    let loaded = load_with_journal_recovery_then_using(
        StoreKind::Config,
        &path,
        1024,
        || {
            load_calls.set(load_calls.get() + 1);
            ArtifactState {
                preserved: 9,
                drifted: 9,
            }
        },
        |_| finalizer_calls.set(finalizer_calls.get() + 1),
        || Ok(()),
    );

    assert_eq!(
        loaded,
        ArtifactState {
            preserved: 1,
            drifted: 2,
        }
    );
    assert_eq!(load_calls.get(), 0, "{label}: base loader must not run");
    assert_eq!(finalizer_calls.get(), 0, "{label}: finalizer must not run");
    assert!(matches!(
        ensure_startup_recovery_coherent(),
        Err(StartupRecoveryError {
            store: StoreKind::Config,
            failure: StartupRecoveryFailure::ArtifactUnverifiable { .. }
        })
    ));

    let replacement = JournalOrderSource::for_test(72).accept();
    let error = write_journal_intent(&JournalIntent::Replace {
        order: replacement.order,
        kind: StoreKind::Config,
        path: path.clone(),
        bytes: serde_json::to_vec(&ArtifactState::default()).unwrap(),
    })
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    assert_eq!(
        read_journal_state(StoreKind::Config, &path)
            .unwrap()
            .candidate
            .map(|candidate| candidate.order),
        Some(original_order),
        "{label}: failed recovery must not be superseded later in the process"
    );

    clear_startup_recovery_error_for_test();
    if sidecar.is_dir() {
        std::fs::remove_dir(&sidecar).unwrap();
    }
    clear_store_journal(&path);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn missing_authoritative_sidecar_latches_read_only_before_base_loader() {
    assert_unverifiable_artifact_latches_without_supersession(
        "missing-sidecar",
        serde_json::to_vec(&ArtifactState::default()).unwrap(),
        |sidecar| std::fs::remove_file(sidecar).unwrap(),
    );
}

#[test]
fn unreadable_authoritative_sidecar_latches_read_only_before_base_loader() {
    assert_unverifiable_artifact_latches_without_supersession(
        "unreadable-sidecar",
        serde_json::to_vec(&ArtifactState::default()).unwrap(),
        |sidecar| {
            std::fs::remove_file(sidecar).unwrap();
            std::fs::create_dir(sidecar).unwrap();
        },
    );
}

#[test]
fn checksum_mismatch_latches_read_only_before_base_loader() {
    assert_unverifiable_artifact_latches_without_supersession(
        "checksum-mismatch",
        serde_json::to_vec(&ArtifactState::default()).unwrap(),
        |sidecar| std::fs::write(sidecar, br#"{"preserved":99}"#).unwrap(),
    );
}

#[test]
fn non_json_sidecar_latches_read_only_after_strict_decode_failure() {
    assert_unverifiable_artifact_latches_without_supersession(
        "strict-decode",
        b"{not-json".to_vec(),
        |_| {},
    );
}

#[test]
fn valid_json_schema_drift_uses_lenient_recovery_without_latching() {
    clear_startup_recovery_error_for_test();
    let directory = artifact_test_dir("schema-drift");
    let path = directory.join("config.json");
    let bytes = serde_json::to_vec(&serde_json::json!({
        "preserved": 7,
        "drifted": "old-enum-variant"
    }))
    .unwrap();
    seed_artifact_intent(&path, bytes, 81);
    let load_calls = Cell::new(0_u32);
    let finish_calls = Cell::new(0_u32);

    let loaded = load_with_journal_recovery_then_using(
        StoreKind::Config,
        &path,
        1024,
        || {
            load_calls.set(load_calls.get() + 1);
            ArtifactState {
                preserved: 1,
                drifted: 2,
            }
        },
        |_| finish_calls.set(finish_calls.get() + 1),
        || Ok(()),
    );

    assert_eq!(
        loaded,
        ArtifactState {
            preserved: 7,
            drifted: 0,
        }
    );
    assert_eq!(load_calls.get(), 0);
    assert_eq!(finish_calls.get(), 1);
    assert!(ensure_startup_recovery_coherent().is_ok());

    clear_store_journal(&path);
    let _ = std::fs::remove_dir_all(directory);
}
