
use std::path::Path;

struct RecoveryLatchReset;

impl Drop for RecoveryLatchReset {
    fn drop(&mut self) {
        crate::persist::clear_startup_recovery_error_for_test();
    }
}

fn test_dir() -> std::path::PathBuf {
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).unwrap();
    let suffix = random
        .into_iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let directory = std::env::temp_dir().join(format!(
        "rossignol-two-phase-preflight-{}-{suffix}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

fn snapshot_without_lock_files(directory: &Path) -> Vec<(String, Vec<u8>)> {
    let mut snapshot = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, entry.path())
        })
        .filter(|(name, _)| !name.ends_with(".intent.lock"))
        .map(|(name, path)| (name, std::fs::read(path).unwrap()))
        .collect::<Vec<_>>();
    snapshot.sort_by(|left, right| left.0.cmp(&right.0));
    snapshot
}

#[test]
fn later_unverifiable_frontier_cannot_trigger_earlier_config_backup_or_save() {
    let _reset = RecoveryLatchReset;
    crate::persist::clear_startup_recovery_error_for_test();
    let directory = test_dir();
    let config = directory.join("config.json");
    let station = directory.join("station.json");
    let corrupt_config = b"{not-json-with-secret-sentinel";
    std::fs::write(&config, corrupt_config).unwrap();
    std::fs::write(&station, br#"{"active":null}"#).unwrap();
    let journal = crate::persist::intent_journal_path(&station).unwrap();
    let missing_sidecar = "station.json.intent.missing.json";
    let record = serde_json::json!({
        "v": 1,
        "op": "replace",
        "kind": crate::persist::StoreKind::Station.label(),
        "sidecar": missing_sidecar,
        "sha256": "00",
        "generation": "5a".repeat(16),
        "process_epoch": "1",
        "sequence": "1",
    });
    std::fs::write(&journal, format!("{record}\n")).unwrap();
    let before = snapshot_without_lock_files(&directory);

    crate::persist::preflight_journal_recovery::<crate::config::Config>(
        crate::persist::StoreKind::Config,
        &config,
        1024 * 1024,
    )
    .expect("a recoverable corrupt base is inspected without running its loader");
    let error = crate::persist::preflight_journal_recovery::<crate::station::StationStore>(
        crate::persist::StoreKind::Station,
        &station,
        16 * 1024 * 1024,
    )
    .expect_err("the later missing authoritative sidecar must abort phase one");

    assert_eq!(error.store, crate::persist::StoreKind::Station);
    assert_eq!(std::fs::read(&config).unwrap(), corrupt_config);
    assert_eq!(snapshot_without_lock_files(&directory), before);
    assert!(
        crate::util::safe_fs::recovery_backups(&config)
            .unwrap()
            .is_empty()
    );
    assert!(!directory.join(missing_sidecar).exists());

    crate::persist::clear_startup_recovery_error_for_test();
    let _ = std::fs::remove_dir_all(directory);
}
