
use super::*;

#[test]
fn identical_upsert_is_not_an_observable_mutation() {
    let mut ledger = WhyDjAiLedger::default();
    assert!(ledger.upsert("a".to_owned(), 1));
    let revision = ledger.revision();
    assert!(!ledger.upsert("a".to_owned(), 1));
    assert_eq!(ledger.revision(), revision);

    assert!(ledger.upsert("a".to_owned(), 2));
    assert!(ledger.revision() > revision);
    assert_eq!(ledger.get("a"), Some(&2));
    assert_eq!(ledger.ids(), vec!["a"]);
}

#[test]
fn batches_bump_revision_once_and_last_duplicate_wins() {
    let mut ledger = WhyDjAiLedger::default();
    assert!(ledger.upsert_many([
        ("a".to_owned(), 1),
        ("b".to_owned(), 2),
        ("a".to_owned(), 3),
    ]));
    assert_eq!(ledger.revision(), 1);
    assert_eq!(ledger.ids(), vec!["a", "b"]);
    assert_eq!(ledger.get("a"), Some(&3));
}

#[test]
fn ledger_evicts_the_oldest_entry_at_the_queue_cap() {
    let mut ledger = WhyDjAiLedger::default();
    ledger.upsert_many((0..WHY_GEM_MAX).map(|i| (format!("v{i}"), i)));
    let revision = ledger.revision();
    assert!(ledger.upsert("new".to_owned(), WHY_GEM_MAX));
    assert_eq!(ledger.len(), WHY_GEM_MAX);
    assert!(!ledger.contains("v0"));
    assert!(ledger.contains("new"));
    assert_eq!(ledger.revision(), revision + 1);
}

#[test]
fn retain_and_forget_only_bump_when_an_entry_disappears() {
    let mut ledger = WhyDjAiLedger::default();
    ledger.upsert_many([("a".to_owned(), 1), ("b".to_owned(), 2)]);
    let revision = ledger.revision();

    assert!(!ledger.retain_video_ids(1, ["a", "b", "manual"]));
    assert!(!ledger.retain_video_ids(1, std::iter::empty()));
    assert!(!ledger.forget("missing"));
    assert_eq!(ledger.revision(), revision);

    assert!(ledger.retain_video_ids(2, ["b"]));
    assert_eq!(ledger.ids(), vec!["b"]);
    assert!(ledger.forget_many(["b", "b"]));
    assert!(ledger.is_empty());
}

#[test]
fn replace_is_atomic_and_deduplicates_with_the_latest_value() {
    let mut ledger = WhyDjAiLedger::default();
    ledger.upsert("old".to_owned(), 0);
    let revision = ledger.revision();
    assert!(ledger.replace([
        ("a".to_owned(), 1),
        ("a".to_owned(), 2),
        ("b".to_owned(), 3),
    ]));
    assert_eq!(ledger.revision(), revision + 1);
    assert_eq!(ledger.ids(), vec!["a", "b"]);
    assert_eq!(ledger.get("a"), Some(&2));

    let revision = ledger.revision();
    assert!(!ledger.replace([("a".to_owned(), 2), ("b".to_owned(), 3)]));
    assert_eq!(ledger.revision(), revision);
}

#[test]
fn batch_round_trip_is_not_an_observable_mutation() {
    let mut ledger = WhyDjAiLedger::default();
    ledger.upsert("a".to_owned(), 1);
    let revision = ledger.revision();

    assert!(!ledger.upsert_many([("a".to_owned(), 2), ("a".to_owned(), 1)]));
    assert_eq!(ledger.get("a"), Some(&1));
    assert_eq!(ledger.revision(), revision);
}

#[test]
fn repeated_key_around_cap_eviction_keeps_the_last_value() {
    let mut ledger = WhyDjAiLedger::default();
    ledger.upsert_many((0..WHY_GEM_MAX).map(|index| (format!("v{index}"), index)));

    assert!(ledger.upsert_many([
        ("v0".to_owned(), WHY_GEM_MAX + 1),
        ("new".to_owned(), WHY_GEM_MAX + 2),
        ("v0".to_owned(), WHY_GEM_MAX + 3),
    ]));
    assert_eq!(ledger.get("v0"), Some(&(WHY_GEM_MAX + 3)));
    assert!(ledger.contains("new"));
    assert!(!ledger.contains("v1"));
    assert_eq!(ledger.len(), WHY_GEM_MAX);
}

#[test]
fn full_cap_rotation_back_to_the_original_is_revision_neutral() {
    let mut ledger = WhyDjAiLedger::default();
    ledger.upsert_many((0..WHY_GEM_MAX).map(|index| (format!("v{index}"), index)));
    let revision = ledger.revision();
    let original_ids = ledger.ids();
    let batch = std::iter::once(("new".to_owned(), WHY_GEM_MAX))
        .chain((0..WHY_GEM_MAX).map(|index| (format!("v{index}"), index)));

    assert!(!ledger.upsert_many(batch));
    assert_eq!(ledger.revision(), revision);
    assert_eq!(ledger.ids(), original_ids);
}
