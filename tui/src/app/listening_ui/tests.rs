use super::*;
use crate::listening::DjPresetId;

fn app() -> App {
    let mut app = App::new(50);
    app.config.listening_records_enabled = Some(true);
    app.config.listening_local_scope = Some("listening-ui-tests".to_owned());
    let state = crate::personal_state::state_from_runtime(
        &app.library,
        &app.playlists,
        &app.signals,
        &app.station,
    )
    .unwrap();
    app.install_personal_state_runtime(state).unwrap();
    app
}

fn preset(name: &str) -> DjPreset {
    DjPreset {
        preset_id: DjPresetId::new("test-preset").unwrap(),
        name: name.to_owned(),
        snapshot: crate::streaming::SessionTaste::default().snapshot(),
    }
}

fn saved_app() -> App {
    let mut app = app();
    let commands = app.commit_listening_change(ListeningOperation::UpsertDjPreset {
        preset: preset("Quiet work"),
    });
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, Cmd::Persist(_)))
    );
    app.open_listening(ListeningTab::Presets);
    app
}

#[test]
fn first_open_requires_activation_without_upgrading_the_ledger() {
    let mut app = app();
    app.config.listening_records_enabled = Some(false);
    let schema = app.personal_state.ledger.schema_version;
    assert!(app.open_listening(ListeningTab::Bookmarks).is_empty());
    assert!(!app.listening_records_enabled());
    assert!(matches!(
        app.overlays.listening.as_ref().unwrap().editing,
        Some(ListeningEdit::Enable)
    ));
    let commands = app.listening_control(ListeningControl::Confirm);
    assert!(app.listening_records_enabled());
    assert_eq!(app.personal_state.ledger.schema_version, schema);
    assert!(
        commands
            .iter()
            .all(|command| matches!(command, Cmd::Persist(PersistCmd::Config(_))))
    );
    assert!(app.overlays.listening.as_ref().unwrap().editing.is_none());
}

#[test]
fn preset_editor_saves_a_snapshot_without_touching_playback() {
    let mut app = app();
    app.queue.set(
        vec![Song::remote("dQw4w9WgXcQ", "Track", "Artist", "4:00")],
        0,
    );
    let before = app.queue.snapshot();
    app.open_listening(ListeningTab::Presets);
    app.listening_control(ListeningControl::New);
    app.overlays.listening.as_mut().unwrap().input = "집중 시간".to_owned();
    let commands = app.listening_control(ListeningControl::Confirm);
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, Cmd::Persist(_)))
    );
    let records = ListeningProjection::from_ledger(&app.personal_state.ledger).unwrap();
    assert_eq!(
        records.dj_presets.values().next().unwrap().name,
        "집중 시간"
    );
    assert_eq!(
        serde_json::to_value(app.queue.snapshot()).unwrap(),
        serde_json::to_value(before).unwrap()
    );
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, Cmd::PlayerControl(_)))
    );
}

#[test]
fn incoming_change_rejects_a_stale_editor_and_mouse_action() {
    let mut app = saved_app();
    let old_revision = app.personal_state.ledger.revision;
    app.listening_control(ListeningControl::Edit);
    app.overlays.listening.as_mut().unwrap().input = "Stale draft".to_owned();
    app.commit_listening_change(ListeningOperation::UpsertDjPreset {
        preset: preset("Changed elsewhere"),
    });
    assert!(app.listening_control(ListeningControl::Confirm).is_empty());
    assert!(app.overlays.listening.as_ref().unwrap().error.is_some());
    assert!(
        app.listening_mouse(ListeningAction {
            revision: old_revision,
            control: ListeningControl::Delete
        })
        .is_empty()
    );
    assert_eq!(
        ListeningProjection::from_ledger(&app.personal_state.ledger)
            .unwrap()
            .dj_presets
            .values()
            .next()
            .unwrap()
            .name,
        "Changed elsewhere"
    );
}
