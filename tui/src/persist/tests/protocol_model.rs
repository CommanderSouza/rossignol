use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct OperationView {
    sidecar: String,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CandidateView {
    order: JournalOrder,
    operation: OperationView,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ProtocolState {
    committed_through: Option<JournalOrder>,
    candidate: Option<CandidateView>,
}

fn implementation_state(state: &JournalState) -> ProtocolState {
    ProtocolState {
        committed_through: state.committed_through,
        candidate: state.candidate.as_ref().map(|candidate| CandidateView {
            order: candidate.order,
            operation: OperationView {
                sidecar: candidate.sidecar.clone(),
                sha256: candidate.sha256.clone(),
            },
        }),
    }
}

#[derive(Clone, Copy, Debug)]
struct CandidateSpec(u8);

#[derive(Clone, Copy, Debug)]
enum InitialJournal {
    Ordered(CandidateSpec),
    FrontierOnly,
    FrontierAndCandidate,
}

#[derive(Clone, Copy, Debug)]
enum IncomingRecord {
    Candidate(CandidateSpec),
    Commit,
}

#[derive(Clone, Copy, Debug)]
enum PublishFault {
    BeforeVisible,
    AfterVisible,
}

#[derive(Clone, Copy, Debug)]
enum FullWriterPath {
    Actor,
    Panic,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct TinyState {
    value: u8,
}

fn payload(spec: CandidateSpec) -> Vec<u8> {
    serde_json::to_vec(&TinyState { value: spec.0 }).expect("serialize test state")
}

fn candidate_intent(spec: CandidateSpec, order: JournalOrder, path: &Path) -> JournalIntent {
    JournalIntent::Replace {
        order,
        kind: StoreKind::Station,
        path: path.to_path_buf(),
        bytes: payload(spec),
    }
}

fn candidate_view_for(spec: CandidateSpec, order: JournalOrder, path: &Path) -> CandidateView {
    let operation = OperationView {
        sidecar: unique_intent_sidecar_path(path, order)
            .and_then(|sidecar| {
                sidecar
                    .file_name()
                    .map(|name| name.to_string_lossy().into())
            })
            .expect("test order produces a sidecar path"),
        sha256: sha256_hex(&payload(spec)),
    };
    CandidateView { order, operation }
}

fn apply_ordered_record(
    mut state: ProtocolState,
    incoming: IncomingRecord,
    order: JournalOrder,
    path: &Path,
) -> ProtocolState {
    match incoming {
        IncomingRecord::Candidate(spec) => {
            let candidate = candidate_view_for(spec, order, path);
            if state
                .candidate
                .as_ref()
                .is_none_or(|current| order > current.order)
            {
                state.candidate = Some(candidate);
            }
        }
        IncomingRecord::Commit => {
            state.committed_through = Some(
                state
                    .committed_through
                    .map_or(order, |current| current.max(order)),
            );
        }
    }
    if state.committed_through.is_some_and(|frontier| {
        state
            .candidate
            .as_ref()
            .map(|candidate| candidate.order)
            .is_some_and(|candidate_order| candidate_order <= frontier)
    }) {
        state.candidate = None;
    }
    state
}

fn prepare_incoming(
    incoming: IncomingRecord,
    order: JournalOrder,
    path: &Path,
) -> PreparedJournalRecord {
    match incoming {
        IncomingRecord::Candidate(spec) => {
            prepare_journal_record(&candidate_intent(spec, order, path))
                .expect("prepare incoming candidate")
        }
        IncomingRecord::Commit => {
            PreparedJournalRecord::without_sidecar(commit_record(StoreKind::Station, order))
        }
    }
}

fn retry_incoming(incoming: IncomingRecord, order: JournalOrder, path: &Path) {
    match incoming {
        IncomingRecord::Candidate(spec) => {
            write_journal_intent(&candidate_intent(spec, order, path))
                .expect("candidate retry converges");
        }
        IncomingRecord::Commit => {
            commit_journal_generation(StoreKind::Station, path, order)
                .expect("commit retry converges");
        }
    }
}

fn referenced_sidecars(state: &ProtocolState) -> BTreeSet<String> {
    state
        .candidate
        .iter()
        .map(|candidate| candidate.operation.sidecar.clone())
        .collect()
}

fn assert_replayable(path: &Path, state: &ProtocolState) {
    if let Some(OperationView { sidecar, sha256 }) = state
        .candidate
        .as_ref()
        .map(|candidate| &candidate.operation)
    {
        let bytes = std::fs::read(path.parent().expect("test path has parent").join(sidecar))
            .expect("every accepted replace candidate retains its sidecar");
        assert_eq!(sha256_hex(&bytes), *sha256);
        let _: TinyState = serde_json::from_slice(&bytes).expect("generated sidecar decodes");
    }
}

fn assert_referenced_sidecar_available(path: &Path, state: &ProtocolState) {
    let Some(CandidateView {
        operation: OperationView { sidecar, sha256 },
        ..
    }) = &state.candidate
    else {
        return;
    };
    let bytes = std::fs::read(path.parent().expect("test path has parent").join(sidecar))
        .expect("every durable possibility retains its replace sidecar");
    assert_eq!(sha256_hex(&bytes), *sha256);
}

fn atomic_temp_artifacts(directory: &Path) -> Vec<String> {
    std::fs::read_dir(directory)
        .expect("test directory is readable")
        .map(|entry| {
            entry
                .expect("test directory entry is readable")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.contains(".tmp."))
        .collect()
}

fn seed_initial_journal(initial: InitialJournal, path: &Path) {
    let frontier = journal_order_in_epoch(4, 20, 0x41);
    match initial {
        InitialJournal::Ordered(spec) => {
            write_journal_intent(&candidate_intent(spec, frontier, path))
                .expect("seed ordered candidate");
        }
        InitialJournal::FrontierOnly => {
            commit_journal_generation(StoreKind::Station, path, frontier)
                .expect("seed committed frontier");
        }
        InitialJournal::FrontierAndCandidate => {
            commit_journal_generation(StoreKind::Station, path, frontier)
                .expect("seed committed frontier");
            let candidate = journal_order_in_epoch(4, 30, 0x42);
            write_journal_intent(&candidate_intent(CandidateSpec(1), candidate, path))
                .expect("seed candidate above frontier");
        }
    }
}

fn write_base_with_one_shot_fault(
    path: &Path,
    bytes: &[u8],
    fault: PublishFault,
    fail_once: &std::sync::atomic::AtomicBool,
) -> std::io::Result<()> {
    if !fail_once.swap(false, std::sync::atomic::Ordering::SeqCst) {
        return crate::util::safe_fs::write_private_atomic(path, bytes);
    }
    match fault {
        PublishFault::BeforeVisible => Err(std::io::Error::other(
            "fault injection before store base publish",
        )),
        PublishFault::AfterVisible => {
            crate::util::safe_fs::write_private_atomic(path, bytes)?;
            Err(std::io::Error::other(
                "fault injection after store base publish",
            ))
        }
    }
}

#[test]
fn actor_and_panic_full_transactions_never_commit_a_failed_base_write() {
    for (case, (writer_path, fault)) in [
        (FullWriterPath::Actor, PublishFault::BeforeVisible),
        (FullWriterPath::Actor, PublishFault::AfterVisible),
        (FullWriterPath::Panic, PublishFault::BeforeVisible),
        (FullWriterPath::Panic, PublishFault::AfterVisible),
    ]
    .into_iter()
    .enumerate()
    {
        clear_startup_recovery_error_for_test();
        let directory = temp_dir(&format!("full-writer-fault-{case}"));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("config.json");
        let old_bytes = br#"{"value":1}"#;
        let recovered_bytes = serde_json::to_vec(&serde_json::Value::Null).unwrap();
        crate::util::safe_fs::write_private_atomic(&path, old_bytes).unwrap();
        let order = journal_order_in_epoch(12, case as u128 + 1, 0x81 + case as u8);
        let fail_once = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));

        match writer_path {
            FullWriterPath::Actor => {
                let writer_path = path.clone();
                let writer_bytes = recovered_bytes.clone();
                let writer_fail_once = std::sync::Arc::clone(&fail_once);
                let operation = PendingOperation::save(
                    Snapshot::Test {
                        kind: StoreKind::Config,
                        label: "fault-injected actor replace",
                        storage_path: Some(path.clone()),
                        writer: std::sync::Arc::new(move || {
                            write_base_with_one_shot_fault(
                                &writer_path,
                                &writer_bytes,
                                fault,
                                &writer_fail_once,
                            )
                        }),
                    },
                    accepted_order(order),
                );
                assert_eq!(
                    write_operation_durable(&operation).unwrap_err().kind(),
                    std::io::ErrorKind::Other
                );
                assert_failed_base_write_remains_pending(
                    &path,
                    order,
                    fault,
                    old_bytes,
                    &recovered_bytes,
                );
                write_operation_durable(&operation).expect("actor retry commits");
            }
            FullWriterPath::Panic => {
                let writer_fail_once = std::sync::Arc::clone(&fail_once);
                let operation = PanicOperation::replace_with_writer_for_test(
                    order,
                    StoreKind::Config,
                    path.clone(),
                    recovered_bytes.clone(),
                    std::sync::Arc::new(move |path, bytes| {
                        write_base_with_one_shot_fault(path, bytes, fault, &writer_fail_once)
                    }),
                );
                assert_eq!(
                    write_panic_operation(&operation).unwrap_err().kind(),
                    std::io::ErrorKind::Other
                );
                assert_failed_base_write_remains_pending(
                    &path,
                    order,
                    fault,
                    old_bytes,
                    &recovered_bytes,
                );
                write_panic_operation(&operation).expect("panic retry commits");
            }
        }

        let settled = read_journal_state(StoreKind::Config, &path).unwrap();
        assert_eq!(settled.committed_through, Some(order));
        assert!(settled.candidate.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), recovered_bytes);
        assert!(!unique_intent_sidecar_path(&path, order).unwrap().exists());
        assert!(atomic_temp_artifacts(&directory).is_empty());
        std::fs::remove_dir_all(directory).unwrap();
    }
    clear_startup_recovery_error_for_test();
}

fn assert_failed_base_write_remains_pending(
    path: &Path,
    order: JournalOrder,
    fault: PublishFault,
    old_bytes: &[u8],
    recovered_bytes: &[u8],
) {
    let pending = read_journal_state(StoreKind::Config, path).unwrap();
    assert_eq!(pending.committed_through, None);
    assert_eq!(
        pending.candidate.as_ref().map(|candidate| candidate.order),
        Some(order)
    );
    assert!(unique_intent_sidecar_path(path, order).unwrap().exists());
    let expected_base = match fault {
        PublishFault::BeforeVisible => old_bytes,
        PublishFault::AfterVisible => recovered_bytes,
    };
    assert_eq!(std::fs::read(path).unwrap(), expected_base);
    drop(acquire_intent_lock(path).expect("failed full transaction released its lock"));
}

#[test]
fn journal_publish_fault_matrix_preserves_all_recoverable_frontiers() {
    let mut case = 0_u64;
    for initial in [
        InitialJournal::Ordered(CandidateSpec(1)),
        InitialJournal::FrontierOnly,
        InitialJournal::FrontierAndCandidate,
    ] {
        for incoming in [
            IncomingRecord::Candidate(CandidateSpec(2)),
            IncomingRecord::Commit,
        ] {
            for (sequence, marker) in [(10_u128, 0x31_u8), (40, 0x51)] {
                let incoming_order = journal_order_in_epoch(4, sequence, marker);
                for fault in [PublishFault::BeforeVisible, PublishFault::AfterVisible] {
                    case += 1;
                    clear_startup_recovery_error_for_test();
                    let directory = temp_dir(&format!("protocol-fault-{case}"));
                    std::fs::create_dir_all(&directory).unwrap();
                    let path = directory.join("store.json");
                    seed_initial_journal(initial, &path);
                    let before = implementation_state(
                        &read_journal_state(StoreKind::Station, &path).unwrap(),
                    );
                    let journal_path = intent_journal_path(&path).unwrap();
                    let before_journal = std::fs::read(&journal_path).unwrap();
                    let desired =
                        apply_ordered_record(before.clone(), incoming, incoming_order, &path);

                    {
                        let _lock = acquire_intent_lock(&path).unwrap();
                        let record = prepare_incoming(incoming, incoming_order, &path);
                        let error = replace_journal_with_record_locked_by(
                            StoreKind::Station,
                            &path,
                            &record,
                            |journal_path, bytes| match fault {
                                PublishFault::BeforeVisible => Err(std::io::Error::other(
                                    "fault injection before journal publish",
                                )),
                                PublishFault::AfterVisible => {
                                    crate::util::safe_fs::write_private_atomic(
                                        journal_path,
                                        bytes,
                                    )?;
                                    Err(std::io::Error::other(
                                        "fault injection after journal publish",
                                    ))
                                }
                            },
                        )
                        .err()
                        .expect("injected journal publication fault surfaces");
                        assert_eq!(error.kind(), std::io::ErrorKind::Other);
                    }

                    let observed = implementation_state(
                        &read_journal_state(StoreKind::Station, &path).unwrap(),
                    );
                    let observed_journal = std::fs::read(&journal_path).unwrap();
                    let expected_observed = match fault {
                        PublishFault::BeforeVisible => &before,
                        PublishFault::AfterVisible => &desired,
                    };
                    assert_eq!(
                        &observed, expected_observed,
                        "wrong visible frontier for {initial:?} -> {incoming:?} at {fault:?}"
                    );

                    // A failed atomic replacement has two possible durable outcomes. Every
                    // sidecar referenced by either one must remain until a confirmed retry.
                    assert_referenced_sidecar_available(&path, &before);
                    assert_referenced_sidecar_available(&path, &observed);
                    assert_replayable(&path, &observed);
                    {
                        let _lock = acquire_intent_lock(&path).unwrap();
                        crate::util::safe_fs::write_private_atomic(&journal_path, &before_journal)
                            .expect("simulate crash rollback to the previous journal");
                    }
                    assert_replayable(&path, &before);
                    {
                        let _lock = acquire_intent_lock(&path).unwrap();
                        crate::util::safe_fs::write_private_atomic(
                            &journal_path,
                            &observed_journal,
                        )
                        .expect("restore the observed journal before retry");
                    }
                    assert_replayable(&path, &observed);
                    let ambiguous_sidecars = referenced_sidecars(&before)
                        .into_iter()
                        .chain(referenced_sidecars(&observed))
                        .collect::<BTreeSet<_>>();
                    assert_eq!(
                        intent_sidecar_count(&directory, "store.json"),
                        ambiguous_sidecars.len(),
                        "ambiguous publication retained the wrong sidecar set"
                    );
                    assert!(atomic_temp_artifacts(&directory).is_empty());
                    drop(acquire_intent_lock(&path).expect("intent lock is reacquirable"));

                    retry_incoming(incoming, incoming_order, &path);
                    let settled = implementation_state(
                        &read_journal_state(StoreKind::Station, &path).unwrap(),
                    );
                    assert_eq!(settled, desired, "retry did not converge");
                    assert_replayable(&path, &settled);
                    assert_eq!(
                        intent_sidecar_count(&directory, "store.json"),
                        referenced_sidecars(&settled).len(),
                        "confirmed retry did not reclaim obsolete sidecars"
                    );
                    let journal = std::fs::read_to_string(intent_journal_path(&path).unwrap())
                        .expect("settled journal remains readable");
                    assert!(journal.lines().count() <= 2);
                    assert!(atomic_temp_artifacts(&directory).is_empty());
                    std::fs::remove_dir_all(directory).unwrap();
                }
            }
        }
    }
    clear_startup_recovery_error_for_test();
}

#[test]
fn config_base_publish_faults_keep_the_exact_candidate_for_restart_retry() {
    let old_value = serde_json::json!({"theme": "old"});
    let recovered_value = serde_json::json!({"theme": "recovered"});
    for (case, fault) in [PublishFault::BeforeVisible, PublishFault::AfterVisible]
        .into_iter()
        .enumerate()
    {
        clear_startup_recovery_error_for_test();
        let directory = temp_dir(&format!("config-base-fault-{case}"));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("config.json");
        crate::util::safe_fs::write_private_atomic_json(&path, &old_value).unwrap();
        let order = journal_order_in_epoch(11, case as u128 + 1, 0x71 + case as u8);
        write_journal_intent(&JournalIntent::Replace {
            order,
            kind: StoreKind::Config,
            path: path.clone(),
            bytes: serde_json::to_vec(&recovered_value).unwrap(),
        })
        .unwrap();
        let sidecar = unique_intent_sidecar_path(&path, order).unwrap();

        let transaction = begin_config_recovery(&path).replay(old_value.clone(), 1024);
        assert!(transaction.has_replayed_candidate());
        let (value, result) = transaction.install_and_settle_with(|path, value| match fault {
            PublishFault::BeforeVisible => Err(std::io::Error::other(
                "fault injection before config base publish",
            )),
            PublishFault::AfterVisible => {
                crate::util::safe_fs::write_private_atomic_json(path, value)?;
                Err(std::io::Error::other(
                    "fault injection after config base publish",
                ))
            }
        });
        assert_eq!(value, recovered_value);
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Other);
        let expected_base = match fault {
            PublishFault::BeforeVisible => &old_value,
            PublishFault::AfterVisible => &recovered_value,
        };
        let visible_base = serde_json::from_slice::<serde_json::Value>(
            &crate::util::safe_fs::read_no_symlink_limited(&path, 1024).unwrap(),
        )
        .unwrap();
        assert_eq!(&visible_base, expected_base);
        let pending = read_journal_state(StoreKind::Config, &path).unwrap();
        assert_eq!(
            pending.candidate.as_ref().map(|candidate| candidate.order),
            Some(order)
        );
        assert!(sidecar.exists());
        drop(acquire_intent_lock(&path).expect("failed transaction released its lock"));

        // A restart may observe either base image, but the exact pending receipt remains
        // authoritative and converges both possibilities to the same installed value.
        let current = serde_json::from_slice::<serde_json::Value>(
            &crate::util::safe_fs::read_no_symlink_limited(&path, 1024).unwrap(),
        )
        .unwrap();
        let retry = begin_config_recovery(&path).replay(current, 1024);
        assert!(retry.has_replayed_candidate());
        let (installed, result) = retry.install_and_settle();
        result.expect("restart retry installs and settles the candidate");
        assert_eq!(installed, recovered_value);
        let on_disk = serde_json::from_slice::<serde_json::Value>(
            &crate::util::safe_fs::read_no_symlink_limited(&path, 1024).unwrap(),
        )
        .unwrap();
        assert_eq!(on_disk, recovered_value);
        let settled = read_journal_state(StoreKind::Config, &path).unwrap();
        assert_eq!(settled.committed_through, Some(order));
        assert!(settled.candidate.is_none());
        assert!(!sidecar.exists());
        assert!(atomic_temp_artifacts(&directory).is_empty());
        std::fs::remove_dir_all(directory).unwrap();
    }
    clear_startup_recovery_error_for_test();
}
