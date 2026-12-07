
use super::*;
use crate::player::{guardian, ipc};

#[test]
fn outer_player_start_timeout_covers_guardian_and_ipc_connect() {
    assert!(
        PLAYER_START_TIMEOUT >= guardian::STARTUP_TIMEOUT + ipc::MPV_IPC_CONNECT_TIMEOUT,
        "PLAYER_START_TIMEOUT ({:?}) is shorter than guardian::STARTUP_TIMEOUT ({:?}) + ipc::MPV_IPC_CONNECT_TIMEOUT ({:?})",
        PLAYER_START_TIMEOUT,
        guardian::STARTUP_TIMEOUT,
        ipc::MPV_IPC_CONNECT_TIMEOUT
    );
}
