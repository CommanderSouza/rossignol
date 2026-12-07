use super::*;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

mod handle;
mod panic_shadow_seal;
mod personal_state;
mod protocol_model;
mod races;
mod removal;
mod write_queue;

fn temp_dir(name: &str) -> PathBuf {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).unwrap();
    let suffix = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    std::env::temp_dir().join(format!(
        "rossignol-persist-{name}-{}-{suffix}",
        std::process::id()
    ))
}

fn intent_sidecar_count(directory: &Path, base_name: &str) -> usize {
    let prefix = format!("{base_name}.intent.");
    std::fs::read_dir(directory)
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(&prefix) && name.ends_with(".json"))
        })
        .count()
}

fn journal_order(sequence: u64, marker: u8) -> JournalOrder {
    journal_order_in_epoch(1, u128::from(sequence), marker)
}

fn journal_order_in_epoch(process_epoch: u64, sequence: u128, marker: u8) -> JournalOrder {
    JournalOrder {
        process_epoch,
        sequence,
        generation: JournalGeneration([marker; 16]),
    }
}

fn accepted_order(order: JournalOrder) -> AcceptedJournalOrder {
    AcceptedJournalOrder { order, error: None }
}

fn next_test_order() -> AcceptedJournalOrder {
    static NEXT_SEQUENCE: AtomicU64 = AtomicU64::new(1);
    let sequence = NEXT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    accepted_order(journal_order(
        sequence,
        sequence.to_le_bytes()[0].wrapping_add(1),
    ))
}

fn pending_save(snapshot: Snapshot) -> PendingOperation {
    PendingOperation::save(snapshot, next_test_order())
}

fn test_order_source() -> Arc<JournalOrderSource> {
    Arc::new(JournalOrderSource::for_test(1))
}

fn test_operation(
    kind: StoreKind,
    order: JournalOrder,
    storage_path: Option<PathBuf>,
    writer: Arc<dyn Fn() -> std::io::Result<()> + Send + Sync>,
) -> PendingOperation {
    PendingOperation::save(
        Snapshot::Test {
            kind,
            label: "journal interleaving",
            storage_path,
            writer,
        },
        accepted_order(order),
    )
}

#[test]
fn journaled_snapshot_replays_and_clears() {
    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Tiny {
        value: u8,
    }

    let dir = temp_dir("intent");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiny.json");
    let bytes = serde_json::to_vec_pretty(&Tiny { value: 7 }).unwrap();

    write_journal_intent(&JournalIntent::Replace {
        order: journal_order(1, 1),
        kind: StoreKind::Config,
        path: path.clone(),
        bytes,
    })
    .unwrap();

    let record_text = std::fs::read_to_string(intent_journal_path(&path).unwrap()).unwrap();
    let record: serde_json::Value = serde_json::from_str(record_text.trim()).unwrap();
    assert_eq!(record.get("v").and_then(|value| value.as_u64()), Some(1));
    assert_eq!(
        record.get("op").and_then(|value| value.as_str()),
        Some("replace")
    );
    assert_eq!(
        record.get("kind").and_then(|value| value.as_str()),
        Some(StoreKind::Config.label())
    );
    assert!(
        record
            .get("sidecar")
            .and_then(|value| value.as_str())
            .is_some()
    );
    assert!(
        record
            .get("sha256")
            .and_then(|value| value.as_str())
            .is_some()
    );
    assert!(
        record
            .get("generation")
            .and_then(|value| value.as_str())
            .is_some()
    );
    assert!(
        record
            .get("process_epoch")
            .and_then(|value| value.as_str())
            .is_some()
    );
    assert!(
        record
            .get("sequence")
            .and_then(|value| value.as_str())
            .is_some()
    );

    let replayed = replay_journaled_snapshot(StoreKind::Config, &path, Tiny { value: 1 }, 1024);
    assert_eq!(replayed, Tiny { value: 7 });

    clear_store_journal(&path);
    let replayed = replay_journaled_snapshot(StoreKind::Config, &path, Tiny { value: 1 }, 1024);
    assert_eq!(replayed, Tiny { value: 1 });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn stale_journal_completion_cannot_replace_a_newer_save() {
    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Tiny {
        value: u8,
    }

    let dir = temp_dir("stale-journal-completion");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiny.json");
    let pending: SharedPending = Arc::new(Mutex::new(PendingQueue::new()));

    let old_save_order = journal_order(10, 1);
    lock(&pending).insert(
        StoreKind::Station,
        test_operation(
            StoreKind::Station,
            old_save_order,
            None,
            Arc::new(|| Ok(())),
        ),
    );
    let old_save = JournalIntent::Replace {
        order: old_save_order,
        kind: StoreKind::Station,
        path: path.clone(),
        bytes: serde_json::to_vec_pretty(&Tiny { value: 3 }).unwrap(),
    };
    let newer_save_order = journal_order(20, 2);
    lock(&pending).insert(
        StoreKind::Station,
        test_operation(
            StoreKind::Station,
            newer_save_order,
            None,
            Arc::new(|| Ok(())),
        ),
    );
    assert!(matches!(
        write_journal_intent_if_current(&old_save, &pending).unwrap(),
        JournalAppend::Stale
    ));
    write_journal_intent(&JournalIntent::Replace {
        order: newer_save_order,
        kind: StoreKind::Station,
        path: path.clone(),
        bytes: serde_json::to_vec_pretty(&Tiny { value: 9 }).unwrap(),
    })
    .unwrap();

    clear_store_journal(&path);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn compaction_bounds_journal_and_orphans_while_preserving_latest() {
    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Tiny {
        value: u8,
    }

    let dir = temp_dir("bounded-compaction");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiny.json");
    let mut latest = None;
    for value in 1..=32_u8 {
        let order = journal_order(u64::from(value), value);
        latest = Some(order);
        write_journal_intent(&JournalIntent::Replace {
            order,
            kind: StoreKind::Config,
            path: path.clone(),
            bytes: serde_json::to_vec_pretty(&Tiny { value }).unwrap(),
        })
        .unwrap();
    }

    let journal = std::fs::read_to_string(intent_journal_path(&path).unwrap()).unwrap();
    assert_eq!(journal.lines().count(), 1);
    let sidecars = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry.file_name().to_str().is_some_and(|name| {
                name.starts_with("tiny.json.intent.") && name.ends_with(".json")
            })
        })
        .count();
    assert_eq!(sidecars, 1);
    assert_eq!(
        replay_journaled_snapshot(StoreKind::Config, &path, Tiny::default(), 1024),
        Tiny { value: 32 }
    );

    commit_journal_generation(StoreKind::Config, &path, latest.unwrap()).unwrap();
    let journal = std::fs::read_to_string(intent_journal_path(&path).unwrap()).unwrap();
    assert_eq!(
        journal.lines().count(),
        1,
        "the ordered commit frontier remains durable"
    );
    clear_store_journal(&path);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_torn_jsonl_tail_is_normalized_before_the_next_intent() {
    use std::io::Write as _;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Tiny {
        value: u8,
    }

    let dir = temp_dir("normalize-torn-tail");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiny.json");
    write_journal_intent(&JournalIntent::Replace {
        order: journal_order(1, 1),
        kind: StoreKind::Config,
        path: path.clone(),
        bytes: serde_json::to_vec_pretty(&Tiny { value: 1 }).unwrap(),
    })
    .unwrap();
    let journal_path = intent_journal_path(&path).unwrap();
    let mut journal = std::fs::OpenOptions::new()
        .append(true)
        .open(&journal_path)
        .unwrap();
    journal.write_all(b"{\"v\":1").unwrap();
    journal.sync_all().unwrap();
    drop(journal);

    write_journal_intent(&JournalIntent::Replace {
        order: journal_order(2, 2),
        kind: StoreKind::Config,
        path: path.clone(),
        bytes: serde_json::to_vec_pretty(&Tiny { value: 2 }).unwrap(),
    })
    .unwrap();

    let normalized = std::fs::read_to_string(&journal_path).unwrap();
    assert!(normalized.lines().count() <= 2);
    assert!(
        normalized
            .lines()
            .all(|line| serde_json::from_str::<serde_json::Value>(line).is_ok())
    );
    assert_eq!(intent_sidecar_count(&dir, "tiny.json"), 1);
    assert_eq!(
        replay_journaled_snapshot(StoreKind::Config, &path, Tiny::default(), 1024),
        Tiny { value: 2 }
    );
    clear_store_journal(&path);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn failed_prewrite_journal_replacement_removes_its_prepared_sidecar() {
    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Tiny {
        value: u8,
    }

    let dir = temp_dir("prewrite-cleanup");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiny.json");
    let old_order = journal_order(1, 1);
    write_journal_intent(&JournalIntent::Replace {
        order: old_order,
        kind: StoreKind::Config,
        path: path.clone(),
        bytes: serde_json::to_vec_pretty(&Tiny { value: 1 }).unwrap(),
    })
    .unwrap();
    let new_order = journal_order(2, 2);
    let new_intent = JournalIntent::Replace {
        order: new_order,
        kind: StoreKind::Config,
        path: path.clone(),
        bytes: serde_json::to_vec_pretty(&Tiny { value: 2 }).unwrap(),
    };

    for _ in 0..3 {
        let _lock = acquire_intent_lock(&path).unwrap();
        let record = prepare_journal_record(&new_intent).unwrap();
        let error =
            replace_journal_with_record_locked_by(StoreKind::Config, &path, &record, |_, _| {
                Err(std::io::Error::other(
                    "fault injection: disk full before rename",
                ))
            })
            .err()
            .expect("the prewrite failure is returned");
        assert!(error.to_string().contains("disk full"));
        assert!(
            !unique_intent_sidecar_path(&path, new_order)
                .unwrap()
                .exists()
        );
        assert_eq!(intent_sidecar_count(&dir, "tiny.json"), 1);
    }
    assert_eq!(
        replay_journaled_snapshot(StoreKind::Config, &path, Tiny::default(), 1024),
        Tiny { value: 1 }
    );
    clear_store_journal(&path);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn rename_visible_journal_failure_keeps_both_durable_possibilities() {
    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Tiny {
        value: u8,
    }

    let dir = temp_dir("visible-failure-cleanup");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiny.json");
    let old_order = journal_order(1, 1);
    write_journal_intent(&JournalIntent::Replace {
        order: old_order,
        kind: StoreKind::Config,
        path: path.clone(),
        bytes: serde_json::to_vec_pretty(&Tiny { value: 1 }).unwrap(),
    })
    .unwrap();
    let journal_path = intent_journal_path(&path).unwrap();
    let old_journal = std::fs::read(&journal_path).unwrap();
    let old_sidecar = unique_intent_sidecar_path(&path, old_order).unwrap();
    let new_order = journal_order(2, 2);
    let new_intent = JournalIntent::Replace {
        order: new_order,
        kind: StoreKind::Config,
        path: path.clone(),
        bytes: serde_json::to_vec_pretty(&Tiny { value: 2 }).unwrap(),
    };

    {
        let _lock = acquire_intent_lock(&path).unwrap();
        let record = prepare_journal_record(&new_intent).unwrap();
        let error = replace_journal_with_record_locked_by(
            StoreKind::Config,
            &path,
            &record,
            |journal_path, bytes| {
                crate::util::safe_fs::write_private_atomic(journal_path, bytes)?;
                Err(std::io::Error::other(
                    "fault injection: parent sync after visible rename",
                ))
            },
        )
        .err()
        .expect("the visible rename failure is returned");
        assert!(error.to_string().contains("parent sync"));
        assert_eq!(intent_sidecar_count(&dir, "tiny.json"), 2);
        assert!(old_sidecar.exists());
        assert!(
            unique_intent_sidecar_path(&path, new_order)
                .unwrap()
                .exists()
        );
        let journal = std::fs::read_to_string(&journal_path).unwrap();
        assert!(journal.lines().count() <= 2);
    }
    assert_eq!(
        replay_journaled_snapshot(StoreKind::Config, &path, Tiny::default(), 1024),
        Tiny { value: 2 }
    );

    crate::util::safe_fs::write_private_atomic(&journal_path, &old_journal).unwrap();
    assert_eq!(
        replay_journaled_snapshot(StoreKind::Config, &path, Tiny::default(), 1024),
        Tiny { value: 1 },
        "a crash rollback to the previous journal must retain its payload"
    );

    write_journal_intent(&new_intent).unwrap();
    assert_eq!(intent_sidecar_count(&dir, "tiny.json"), 1);
    assert!(!old_sidecar.exists());
    assert_eq!(
        replay_journaled_snapshot(StoreKind::Config, &path, Tiny::default(), 1024),
        Tiny { value: 2 }
    );
    clear_store_journal(&path);
    let _ = std::fs::remove_dir_all(dir);
}
