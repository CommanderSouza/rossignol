
use super::*;

#[tokio::test]
async fn sealed_persistence_returns_closed_to_runtime_dispatch() {
    let handle = crate::persist::spawn();
    handle
        .seal_with_snapshots([])
        .expect("test shutdown seal precedes panic sealing");
    let mut app = App::new(50);

    assert_eq!(
        admit(&handle, &mut app, PersistCmd::Library),
        Err(crate::util::delivery::DeliveryError::Closed)
    );
}
