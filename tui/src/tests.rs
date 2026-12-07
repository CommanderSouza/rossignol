
use super::*;
use rossignol::cli_capability::CliPersistenceCapability;

#[test]
fn explicit_new_instance_is_always_an_observational_reader() {
    assert_eq!(
        interactive_persistence_capability(true),
        CliPersistenceCapability::ReadOnly
    );
}

#[test]
fn ordinary_interactive_owner_requests_the_writer_capability() {
    assert_eq!(
        interactive_persistence_capability(false),
        CliPersistenceCapability::Writer
    );
}

#[test]
fn terminal_restore_failure_is_returned_without_hiding_a_runtime_failure() {
    let restore_only = merge_terminal_restore(
        Ok(()),
        Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "normal terminal restore timed out at leave-alt",
        )),
    )
    .unwrap_err();
    assert!(restore_only.to_string().contains("leave-alt"));

    let combined = merge_terminal_restore(
        Err(anyhow::anyhow!("primary terminal liveness failure")),
        Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "restore phase timed out",
        )),
    )
    .unwrap_err();
    assert_eq!(
        combined.to_string(),
        "bounded terminal restore also failed: restore phase timed out"
    );
    assert!(format!("{combined:#}").contains("primary terminal liveness failure"));
}
