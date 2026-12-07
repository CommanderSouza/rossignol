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
