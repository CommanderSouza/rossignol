use super::*;

#[test]
fn interactive_instances_have_explicit_capabilities() {
    assert_eq!(
        interactive_persistence_capability(true),
        CliPersistenceCapability::ReadOnly
    );
    assert_eq!(
        interactive_persistence_capability(false),
        CliPersistenceCapability::Writer
    );
}

#[test]
fn capability_policy_truth_table_is_explicit_and_write_implies_persistence() {
    let cases = [
        (CliPersistenceCapability::NotRequired, false, false),
        (CliPersistenceCapability::ReadOnly, true, false),
        (CliPersistenceCapability::Writer, true, true),
    ];
    for (capability, requires_persistence, allows_writes) in cases {
        assert_eq!(
            capability.requires_persistence(),
            requires_persistence,
            "{capability:?} persistence policy"
        );
        assert_eq!(
            capability.allows_writes(),
            allows_writes,
            "{capability:?} write policy"
        );
        assert!(!capability.allows_writes() || capability.requires_persistence());
    }
}
