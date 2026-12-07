use super::*;
use std::cell::{Cell, RefCell};

fn test_dir(label: &str) -> PathBuf {
    let mut suffix = [0_u8; 8];
    getrandom::fill(&mut suffix).unwrap();
    let suffix = suffix
        .into_iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    std::env::temp_dir().join(format!(
        "rossignol-writer-lease-{}-{label}-{suffix}",
        std::process::id()
    ))
}

fn assert_read_only(state: &InitializedWriterState) {
    assert!(matches!(state.access(), PersistenceAccess::ReadOnly { .. }));
    assert_eq!(
        state.ensure_writable().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

fn empty_writable_state() -> InitializedWriterState {
    InitializedWriterState::Writable(PersistenceWriterLease { _locks: Vec::new() })
}

#[test]
fn uninitialized_writer_state_is_default_deny() {
    const REASON: &str = "the process did not initialize its persistence writer lease";
    let state = ProcessWriterState::Uninitialized;

    assert_eq!(
        state.access(),
        PersistenceAccess::ReadOnly {
            reason: Arc::from(REASON)
        }
    );
    let error = state.ensure_writable().unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    assert_eq!(
        error.to_string(),
        format!("persistence is read-only: {REASON}")
    );
}

#[test]
fn writer_state_transitions_are_terminal_and_configured_once() {
    let acquisitions = Cell::new(0_u8);
    let configurations = RefCell::new(Vec::new());
    let mut state = ProcessWriterState::Uninitialized;

    assert_eq!(
        initialize_writer_state(
            &mut state,
            std::iter::empty::<PathBuf>(),
            false,
            |_, allow_read_only| {
                assert!(!allow_read_only);
                acquisitions.set(acquisitions.get() + 1);
                Ok(empty_writable_state())
            },
            |access| {
                configurations.borrow_mut().push(access.is_ok());
                Ok(())
            },
        )
        .unwrap(),
        PersistenceAccess::Writable
    );
    assert!(matches!(state, ProcessWriterState::Writable(_)));
    assert_eq!(acquisitions.get(), 1);
    assert_eq!(&*configurations.borrow(), &[true]);

    assert_eq!(
        initialize_writer_state(
            &mut state,
            std::iter::empty::<PathBuf>(),
            false,
            |_, _| panic!("an initialized writer must not reacquire its lease"),
            |_| panic!("an initialized writer must not reconfigure mutations"),
        )
        .unwrap(),
        PersistenceAccess::Writable
    );
    assert_eq!(
        initialize_reader_state(&mut state, Arc::from("reader"), |_| {
            panic!("a writer-to-reader request must not reconfigure mutations")
        })
        .unwrap_err()
        .kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert!(matches!(state, ProcessWriterState::Writable(_)));
}

#[test]
fn shared_root_is_deduplicated_and_only_one_writer_wins() {
    let root = test_dir("dedupe");
    let primary = acquire_state_for_roots([&root, &root, &root], false).unwrap();
    primary.ensure_writable().unwrap();
    let secondary = acquire_state_for_roots([&root], true).unwrap();
    assert_read_only(&secondary);
    drop(primary);
    acquire_state_for_roots([&root], false)
        .unwrap()
        .ensure_writable()
        .unwrap();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn fully_split_roots_allow_independent_writers() {
    let a = [
        test_dir("a-config"),
        test_dir("a-data"),
        test_dir("a-cache"),
    ];
    let b = [
        test_dir("b-config"),
        test_dir("b-data"),
        test_dir("b-cache"),
    ];
    let first = acquire_state_for_roots(&a, false).unwrap();
    let second = acquire_state_for_roots(&b, false).unwrap();
    first.ensure_writable().unwrap();
    second.ensure_writable().unwrap();
    drop((first, second));
    for path in a.into_iter().chain(b) {
        let _ = std::fs::remove_dir_all(path);
    }
}

#[test]
fn partial_acquisition_failure_releases_all_earlier_roots() {
    let earlier = test_dir("a-earlier");
    let later = test_dir("z-later");
    let held_later = crate::util::safe_fs::try_lock_private_file(
        &normalize_root(&later).unwrap().join(WRITER_LEASE_FILE),
    )
    .unwrap()
    .unwrap();

    let failed = acquire_state_for_roots([&earlier, &later], true).unwrap();
    assert_read_only(&failed);
    let earlier_lock = crate::util::safe_fs::try_lock_private_file(
        &normalize_root(&earlier).unwrap().join(WRITER_LEASE_FILE),
    )
    .unwrap();
    assert!(
        earlier_lock.is_some(),
        "partial lease stranded the first root"
    );

    drop((earlier_lock, held_later));
    let _ = std::fs::remove_dir_all(earlier);
    let _ = std::fs::remove_dir_all(later);
}
