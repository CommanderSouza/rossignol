use std::sync::Arc;

use super::*;
use crate::local::find::{
    LocalFindCorpus, LocalFindCorpusOptions, LocalFindCorpusRevision, LocalFindQuery,
    LocalFindScope, LocalFindSnapshot, LocalFindSort,
};

fn fixture_tracks() -> Vec<crate::local::LocalTrack> {
    vec![
        super::local::local_deck_track(
            "/music/Palette Jam.flac",
            "Palette Jam",
            &["IU"],
            Some("Aurora"),
            Some("IU"),
            &["Pop"],
            30,
        ),
        super::local::local_deck_track(
            "/music/Second Light.flac",
            "Second Light",
            &["IU"],
            Some("Aurora"),
            Some("IU"),
            &["Pop"],
            20,
        ),
        super::local::local_deck_track(
            "/music/Blue Night.ogg",
            "Blue Night",
            &["AKMU"],
            Some("Sailing"),
            Some("AKMU"),
            &["Folk"],
            10,
        ),
    ]
}

fn assert_no_remote_search(commands: &[Cmd]) {
    assert!(
        commands
            .iter()
            .all(|command| !matches!(command, Cmd::Search(_))),
        "Local Find must never emit an online search command"
    );
}

fn corpus_for(app: &App) -> Arc<LocalFindCorpus> {
    Arc::new(LocalFindCorpus::build(
        app.local_mode.index.index.tracks(),
        &[],
        LocalFindCorpusRevision {
            index: app.local_mode.index.revision,
            playlists: app.playlists.revision(),
            downloads: 0,
            options: crate::local::model::stable_hash_segments(&[app
                .config
                .effective_download_dir()
                .to_string_lossy()
                .as_bytes()]),
        },
        &LocalFindCorpusOptions::default(),
    ))
}

fn local_app_before_find() -> App {
    super::local::app_with_local_deck_index(fixture_tracks())
}

fn open_and_install_corpus(app: &mut App) -> Arc<LocalFindCorpus> {
    let commands = app.update(Msg::Key(ctrl(KeyCode::Char('f'))));
    assert_no_remote_search(&commands);
    assert_eq!(app.mode, Mode::Search);
    assert_eq!(app.active_search_surface(), ActiveSearchSurface::Local);
    assert!(matches!(
        commands.as_slice(),
        [Cmd::Local(LocalCmd::BuildFindCorpus { .. })]
    ));

    let generation = app.local_mode.find.corpus_generation;
    let corpus = corpus_for(app);
    let follow_up = app.update(Msg::Local(LocalMsg::FindCorpusReady {
        generation,
        corpus: Arc::clone(&corpus),
    }));
    assert_no_remote_search(&follow_up);
    assert!(follow_up.is_empty(), "blank Find opens on its launchpad");
    corpus
}

fn evaluate_command(
    commands: &[Cmd],
) -> (
    u64,
    u64,
    Arc<LocalFindCorpus>,
    LocalFindQuery,
    LocalFindScope,
    LocalFindSort,
) {
    assert_no_remote_search(commands);
    commands
        .iter()
        .find_map(|command| match command {
            Cmd::Local(LocalCmd::EvaluateFind {
                request_id,
                generation,
                corpus,
                query,
                scope,
                sort,
            }) => Some((
                *request_id,
                *generation,
                Arc::clone(corpus),
                query.clone(),
                *scope,
                *sort,
            )),
            _ => None,
        })
        .expect("Local Find evaluation command")
}

fn submit_and_apply(app: &mut App, query: &str) -> LocalFindSnapshot {
    app.local_mode.find.query = query.to_owned();
    let commands = app.submit_local_find_query();
    let (request_id, generation, corpus, query, scope, sort) = evaluate_command(&commands);
    let snapshot = corpus.search(&query, scope, sort, request_id);
    let follow_up = app.update(Msg::Local(LocalMsg::FindResultsReady {
        request_id,
        generation,
        snapshot: snapshot.clone(),
    }));
    assert_no_remote_search(&follow_up);
    assert!(follow_up.is_empty());
    snapshot
}

#[test]
fn local_find_open_action_is_remappable_and_ctrl_f_is_only_the_default() {
    let mut app = local_app_before_find();
    let replacement = Chord::new(KeyCode::F(12), KeyModifiers::empty());
    app.keymap
        .rebind(KeyContext::LocalDeck, Action::OpenLocalFind, replacement)
        .expect("free Local Deck test chord");

    let old = app.update(Msg::Key(ctrl(KeyCode::Char('f'))));
    assert_no_remote_search(&old);
    assert!(old.is_empty());
    assert_eq!(app.mode, Mode::Library);

    let replacement_commands = app.update(Msg::Key(key(KeyCode::F(12))));
    assert_no_remote_search(&replacement_commands);
    assert_eq!(app.mode, Mode::Search);
    assert!(matches!(
        replacement_commands.as_slice(),
        [Cmd::Local(LocalCmd::BuildFindCorpus { .. })]
    ));
}

#[test]
fn stale_corpus_and_query_results_are_rejected_by_generation_and_revision() {
    let mut app = local_app_before_find();
    let open = app.update(Msg::Key(ctrl(KeyCode::Char('f'))));
    assert_no_remote_search(&open);
    let stale_generation = app.local_mode.find.corpus_generation;
    let stale_corpus = corpus_for(&app);

    app.local_mode.index.revision = app.local_mode.index.revision.wrapping_add(1);
    let rebuild = app.update(Msg::Local(LocalMsg::FindCorpusReady {
        generation: stale_generation,
        corpus: Arc::clone(&stale_corpus),
    }));
    assert_no_remote_search(&rebuild);
    assert!(matches!(
        rebuild.as_slice(),
        [Cmd::Local(LocalCmd::BuildFindCorpus { .. })]
    ));
    let live_generation = app.local_mode.find.corpus_generation;
    assert_ne!(live_generation, stale_generation);
    assert!(app.local_mode.find.corpus.is_none());

    let ignored = app.update(Msg::Local(LocalMsg::FindCorpusReady {
        generation: stale_generation,
        corpus: stale_corpus,
    }));
    assert!(ignored.is_empty());
    assert!(app.local_mode.find.corpus.is_none());

    let live_corpus = corpus_for(&app);
    app.update(Msg::Local(LocalMsg::FindCorpusReady {
        generation: live_generation,
        corpus: Arc::clone(&live_corpus),
    }));
    let first = submit_and_apply(&mut app, "Palette");

    app.local_mode.find.query = "Blue".to_owned();
    let second_commands = app.submit_local_find_query();
    let (second_id, second_generation, corpus, query, scope, sort) =
        evaluate_command(&second_commands);
    let second = corpus.search(&query, scope, sort, second_id);

    let stale_request = app.update(Msg::Local(LocalMsg::FindResultsReady {
        request_id: first.generation,
        generation: second_generation,
        snapshot: first.clone(),
    }));
    assert!(stale_request.is_empty());
    assert_eq!(app.local_mode.find.snapshot.as_ref(), Some(&first));

    app.local_mode.index.revision = app.local_mode.index.revision.wrapping_add(1);
    let rebuild_generation = app.local_mode.find.corpus_generation.wrapping_add(1).max(1);
    let stale_revision = app.update(Msg::Local(LocalMsg::FindResultsReady {
        request_id: second_id,
        generation: second_generation,
        snapshot: second,
    }));
    assert!(matches!(
        stale_revision.as_slice(),
        [Cmd::Local(LocalCmd::BuildFindCorpus { generation, .. })]
            if *generation == rebuild_generation
    ));
    assert_eq!(app.local_mode.find.snapshot.as_ref(), Some(&first));
}

#[test]
fn enter_drills_into_collections_but_activates_tracks() {
    let mut collection_app = local_app_before_find();
    open_and_install_corpus(&mut collection_app);
    collection_app.local_mode.find.scope = LocalFindScope::Albums;
    submit_and_apply(&mut collection_app, "Aurora");
    collection_app.local_mode.find.focus = LocalFindFocus::Results;

    let drill = collection_app.update(Msg::Key(key(KeyCode::Enter)));
    assert_no_remote_search(&drill);
    assert!(drill.is_empty());
    assert_eq!(
        collection_app
            .local_mode
            .find
            .drill
            .as_ref()
            .expect("album drill")
            .track_ids
            .len(),
        2
    );
    assert_eq!(collection_app.mode, Mode::Search);

    let mut track_app = local_app_before_find();
    open_and_install_corpus(&mut track_app);
    track_app.local_mode.find.scope = LocalFindScope::Tracks;
    submit_and_apply(&mut track_app, "t:\"Palette Jam\"");
    track_app.local_mode.find.focus = LocalFindFocus::Results;

    let mut play = track_app.update(Msg::Key(key(KeyCode::Enter)));
    assert_no_remote_search(&play);
    assert!(
        play.iter()
            .flat_map(Cmd::player_commands)
            .any(|command| { matches!(command, PlayerCmd::Load(_)) })
    );
    assert!(track_app.local_mode.find.drill.is_none());
    admit_player_transition(&mut track_app, &mut play);
    assert_eq!(track_app.mode, Mode::Player);
    assert_eq!(
        track_app
            .queue
            .current()
            .and_then(|song| song.local_path.as_deref()),
        Some(std::path::Path::new("/music/Palette Jam.flac"))
    );
}

#[test]
fn escape_unwinds_drill_then_query_then_find_while_q_exits_directly() {
    let mut app = local_app_before_find();
    open_and_install_corpus(&mut app);
    app.local_mode.find.scope = LocalFindScope::Albums;
    submit_and_apply(&mut app, "Aurora");
    app.local_mode.find.focus = LocalFindFocus::Results;
    app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(app.local_mode.find.drill.is_some());

    app.update(Msg::Key(key(KeyCode::Esc)));
    assert!(app.local_mode.find.drill.is_none());
    assert_eq!(app.local_mode.find.query, "Aurora");
    assert_eq!(app.mode, Mode::Search);

    app.update(Msg::Key(key(KeyCode::Esc)));
    assert!(app.local_mode.find.query.is_empty());
    assert_eq!(app.local_mode.find.focus, LocalFindFocus::Input);
    assert_eq!(app.mode, Mode::Search);

    app.update(Msg::Key(key(KeyCode::Esc)));
    assert_eq!(app.mode, Mode::Library);

    app.open_local_find();
    app.local_mode.find.scope = LocalFindScope::Albums;
    submit_and_apply(&mut app, "Aurora");
    app.local_mode.find.focus = LocalFindFocus::Results;
    app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(app.local_mode.find.drill.is_some());
    app.update(Msg::Key(key(KeyCode::Char('q'))));
    assert_eq!(app.mode, Mode::Library);
}

#[test]
fn rebuild_command_requires_explicit_confirmation_before_scanner_admission() {
    let mut app = local_app_before_find();
    open_and_install_corpus(&mut app);
    submit_and_apply(&mut app, "> rebuild");
    app.local_mode.find.focus = LocalFindFocus::Results;

    let opened = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(opened.is_empty());
    assert!(app.local_mode.find.pending_rebuild_confirm);
    assert!(!app.local_mode.index.scanning);

    let admitted = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(matches!(
        admitted.as_slice(),
        [Cmd::Local(LocalCmd::ScanRoots { .. })]
    ));
    assert!(!app.local_mode.find.pending_rebuild_confirm);
    assert!(app.local_mode.index.scanning);

    let mut cancelled = local_app_before_find();
    open_and_install_corpus(&mut cancelled);
    submit_and_apply(&mut cancelled, "> rebuild");
    cancelled.local_mode.find.focus = LocalFindFocus::Results;
    cancelled.update(Msg::Key(key(KeyCode::Enter)));
    let commands = cancelled.update(Msg::Key(key(KeyCode::Esc)));
    assert!(commands.is_empty());
    assert!(!cancelled.local_mode.find.pending_rebuild_confirm);
    assert!(!cancelled.local_mode.index.scanning);
}

#[test]
fn over_capacity_bulk_requires_confirmation_and_never_partially_mutates_early() {
    let mut app = local_app_before_find();
    open_and_install_corpus(&mut app);
    app.local_mode.find.scope = LocalFindScope::Albums;
    submit_and_apply(&mut app, "Aurora");
    app.local_mode.find.focus = LocalFindFocus::Results;
    app.queue.set(songs(Queue::max_len() - 1), 0);
    let before_revision = app.queue.rev();

    let overflow = app.update(Msg::Key(key(KeyCode::Char('a'))));
    assert_no_remote_search(&overflow);
    assert!(overflow.is_empty());
    let pending = app
        .local_mode
        .find
        .pending_bulk_confirm
        .as_ref()
        .expect("capacity confirmation");
    assert_eq!(pending.track_ids.len(), 2);
    assert_eq!(pending.accepted_count, 1);
    assert_eq!(app.queue.len(), Queue::max_len() - 1);
    assert_eq!(app.queue.rev(), before_revision);

    app.update(Msg::Key(key(KeyCode::Esc)));
    assert!(app.local_mode.find.pending_bulk_confirm.is_none());
    assert_eq!(app.queue.len(), Queue::max_len() - 1);
    assert_eq!(app.queue.rev(), before_revision);

    app.update(Msg::Key(key(KeyCode::Char('a'))));
    let mut accepted = app.update(Msg::Key(key(KeyCode::Enter)));
    assert_no_remote_search(&accepted);
    assert!(app.local_mode.find.pending_bulk_confirm.is_none());
    assert_eq!(
        app.queue.len(),
        Queue::max_len() - 1,
        "commit waits for admission"
    );
    admit_player_transition(&mut app, &mut accepted);
    assert_eq!(app.queue.len(), Queue::max_len());
}

#[test]
fn local_find_context_menu_uses_stable_identity_and_supports_keyboard_fallback() {
    let mut app = local_app_before_find();
    open_and_install_corpus(&mut app);
    app.local_mode.find.scope = LocalFindScope::Tracks;
    submit_and_apply(&mut app, "Palette");
    app.local_mode.find.focus = LocalFindFocus::Results;
    render_app(&app);
    let target = MouseTarget::LocalFindRow {
        index: 0,
        stamp: app.local_find_pointer_stamp(),
    };
    let (col, row) = button_center(&app, target.clone());

    let opened = app.update(Msg::MouseRightClick { col, row });
    assert!(opened.is_empty());
    let menu = app
        .overlays
        .context_menu
        .as_ref()
        .expect("Local Find right click should use the Local context menu");
    assert_eq!(menu.items.len(), 3);
    assert_eq!(app.queue.len(), 0);

    submit_and_apply(&mut app, "Blue");
    let stale = app.activate_context_menu_item(0);
    assert!(stale.is_empty());
    assert_eq!(app.queue.len(), 0);
    assert_eq!(app.status.kind, StatusKind::Info);

    app.local_mode.find.scope = LocalFindScope::Tracks;
    submit_and_apply(&mut app, "Palette");
    app.local_mode.find.focus = LocalFindFocus::Results;
    app.local_mode.find.selected = 0;
    render_app(&app);
    let rect = app
        .hits
        .rect_of_target(MouseTarget::LocalFindRow {
            index: 0,
            stamp: app.local_find_pointer_stamp(),
        })
        .expect("selected Local Find row is visible");
    app.update(Msg::Key(shift(KeyCode::F(10))));
    let keyboard_menu = app
        .overlays
        .context_menu
        .as_ref()
        .expect("Shift+F10 should open the selected Local Find row menu");
    assert_eq!(keyboard_menu.anchor_row, rect.y);
    assert_eq!(keyboard_menu.anchor_col, rect.x.saturating_add(1));
    let anchor = (keyboard_menu.anchor_col, keyboard_menu.anchor_row);
    let double = app.update(Msg::MouseRightDoubleClick {
        col: anchor.0,
        row: anchor.1,
    });
    assert!(
        double
            .iter()
            .flat_map(Cmd::player_commands)
            .any(|command| matches!(command, PlayerCmd::Load(_)))
    );
}

#[test]
fn local_find_typing_submit_refine_and_launchpad_never_emit_network_search() {
    let mut app = local_app_before_find();
    let corpus = open_and_install_corpus(&mut app);

    for ch in "Palette".chars() {
        let commands = app.update(Msg::Key(key(KeyCode::Char(ch))));
        assert_no_remote_search(&commands);
        assert!(matches!(
            commands.as_slice(),
            [Cmd::Local(LocalCmd::EvaluateFind { .. })]
        ));
    }
    let submit = app.update(Msg::Key(key(KeyCode::Enter)));
    assert_no_remote_search(&submit);

    let request_id = app.local_mode.find.request_id;
    let snapshot = corpus.search(
        &LocalFindQuery::parse(&app.local_mode.find.query).unwrap(),
        app.local_mode.find.scope,
        app.local_mode.find.sort,
        request_id,
    );
    let result = app.update(Msg::Local(LocalMsg::FindResultsReady {
        request_id,
        generation: app.local_mode.find.corpus_generation,
        snapshot,
    }));
    assert_no_remote_search(&result);

    app.local_mode.find.focus = LocalFindFocus::Results;
    assert_no_remote_search(&app.update(Msg::Key(key(KeyCode::Char('/')))));
    assert_no_remote_search(&app.update(Msg::Key(key(KeyCode::Esc))));
    assert_no_remote_search(&app.activate_local_find_launchpad(0));
}
