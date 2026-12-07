use super::*;

#[test]
fn rating_key_cycles_neutral_like_dislike() {
    let mut app = app_playing(2, 0);
    let id = current(&app).to_owned();
    // Starts neutral: neither favorited nor disliked.
    assert!(!app.library.is_favorite(&id));
    assert!(!app.signals.is_disliked(&id));
    // First `f` → like (favorite); persists both library and signals.
    let cmds = app.update(Msg::Key(key(KeyCode::Char('f'))));
    assert!(app.library.is_favorite(&id));
    assert!(!app.signals.is_disliked(&id));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Library)))
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Signals)))
    );
    // Second `f` → dislike; flips the flag and drops the favorite.
    let cmds = app.update(Msg::Key(key(KeyCode::Char('f'))));
    assert!(!app.library.is_favorite(&id));
    assert!(app.signals.is_disliked(&id));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Library)))
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Signals)))
    );
    // Third `f` → back to neutral.
    app.update(Msg::Key(key(KeyCode::Char('f'))));
    assert!(!app.library.is_favorite(&id));
    assert!(!app.signals.is_disliked(&id));
}

#[test]
fn manual_next_records_signals_then_advances() {
    let mut app = app_playing(3, 0);
    let id = current(&app).to_owned();
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));
    admit_player_transition(&mut app, &mut cmds);
    // The skipped track is persisted (SaveSignals) and playback advances.
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Signals)))
    );
    assert_ne!(current(&app), id);
}

#[test]
fn eof_records_signals_for_the_finished_track() {
    let mut app = app_playing(3, 0);
    let mut cmds = app.update(PlayerMsg::Eof);
    admit_player_transition(&mut app, &mut cmds);
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Signals)))
    );
}
