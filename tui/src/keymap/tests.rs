use super::*;

fn ev(code: KeyCode, mods: KeyModifiers) -> Chord {
    Chord::from(KeyEvent::new(code, mods))
}

#[test]
fn parse_format_round_trip() {
    for s in [
        "space",
        "ctrl+n",
        "ctrl+q",
        "ctrl+h",
        "ctrl+shift+x",
        "alt+shift+1",
        "L",
        ">",
        "/",
        "?",
        "enter",
        "esc",
        "backtab",
        "f5",
        "capslock",
        "printscreen",
        "media_play_pause",
        "left_shift",
    ] {
        let chord = parse_chord(s).unwrap();
        assert_eq!(
            parse_chord(&chord_to_config(chord)).unwrap(),
            chord,
            "round trip {s}"
        );
    }
}

#[test]
fn korean_2set_keys_normalize_to_qwerty() {
    assert_eq!(
        ev(KeyCode::Char('ㅂ'), KeyModifiers::empty()),
        parse_chord("q").unwrap()
    );
    assert_eq!(
        ev(KeyCode::Char('ㅂ'), KeyModifiers::CONTROL),
        parse_chord("ctrl+q").unwrap()
    );
    assert_eq!(
        ev(
            KeyCode::Char('ㅂ'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT
        ),
        parse_chord("ctrl+shift+q").unwrap()
    );
    assert_eq!(
        ev(KeyCode::Char('ㅃ'), KeyModifiers::CONTROL),
        parse_chord("ctrl+shift+q").unwrap()
    );
    assert_eq!(
        ev(KeyCode::Char('ㄱ'), KeyModifiers::CONTROL),
        parse_chord("ctrl+r").unwrap()
    );
    assert_eq!(
        ev(KeyCode::Char('ㅂ'), KeyModifiers::ALT),
        parse_chord("alt+q").unwrap()
    );
    assert_eq!(
        ev(KeyCode::Char('ㅣ'), KeyModifiers::SHIFT),
        parse_chord("L").unwrap()
    );
    assert_eq!(
        ev(KeyCode::Char('ㅇ'), KeyModifiers::SHIFT),
        parse_chord("D").unwrap()
    );
    assert_eq!(
        ev(KeyCode::Char('ㅆ'), KeyModifiers::empty()),
        parse_chord("T").unwrap()
    );
}

#[test]
fn default_bindings_are_conflict_free() {
    // The default table is hand-maintained. The rebind API rejects conflicts, but
    // nothing checks the table itself: a duplicate (context, chord) would silently
    // shadow one action on lookup, and a duplicate (context, action) would silently
    // drop the earlier chord when `from_labels` collects into its HashMap.
    let mut by_chord = HashMap::new();
    let mut by_action = HashMap::new();
    for (ctx, action, chord) in default_bindings() {
        if let Some(prev) = by_chord.insert((ctx, chord), action) {
            panic!(
                "{ctx:?}: `{}` bound to both {prev:?} and {action:?}",
                format_chord(chord)
            );
        }
        if let Some(prev) = by_action.insert((ctx, action), chord) {
            panic!(
                "{ctx:?} {action:?}: bound to both `{}` and `{}`",
                format_chord(prev),
                format_chord(chord)
            );
        }
    }
    // Global chords are consulted before every per-screen handler, so a non-Global
    // default reusing one is dead at runtime unless dispatch deliberately gives a
    // local context first claim. Mirror the asymmetric conflict definition of
    // `KeyMap::conflict` (Common shadowing, by contrast, is deliberate).
    for (ctx, action, chord) in default_bindings() {
        if ctx == KeyContext::Global {
            continue;
        }
        if let Some(&global) = by_chord.get(&(KeyContext::Global, chord)) {
            if crate::keymap::PRE_GLOBAL_CONTEXTS.contains(&ctx) {
                continue;
            }
            panic!(
                "{ctx:?} {action:?}: `{}` is shadowed by Global {global:?}",
                format_chord(chord)
            );
        }
    }
}

#[test]
fn defaults_resolve_to_actions() {
    let km = KeyMap::default();
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("space").unwrap()),
        Some(Action::TogglePause)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("up").unwrap()),
        Some(Action::VolUp)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("down").unwrap()),
        Some(Action::VolDown)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord(".").unwrap()),
        Some(Action::NextTrack)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord(",").unwrap()),
        Some(Action::PrevTrack)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("m").unwrap()),
        Some(Action::ToggleMute)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("]").unwrap()),
        Some(Action::SpeedUp)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("[").unwrap()),
        Some(Action::SpeedDown)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("o").unwrap()),
        Some(Action::OpenSettings)
    );
    // `p`/`n` are no longer Player transport keys (freed by the mpv remap).
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("n").unwrap()),
        None
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("p").unwrap()),
        None
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("s").unwrap()),
        Some(Action::OpenSearch)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("x").unwrap()),
        Some(Action::ToggleShuffle)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("S").unwrap()),
        Some(Action::SleepTimer)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("!").unwrap()),
        Some(Action::ChapterPrev)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("@").unwrap()),
        Some(Action::ChapterNext)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("l").unwrap()),
        Some(Action::OpenLibrary)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("L").unwrap()),
        Some(Action::ToggleLyrics)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("z").unwrap()),
        Some(Action::LyricsDelayEarlier)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("Z").unwrap()),
        Some(Action::LyricsDelayLater)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("delete").unwrap()),
        Some(Action::QueueRemove)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("alt+shift+r").unwrap()),
        Some(Action::ToggleRadioMode)
    );
    assert_eq!(km.global_action(parse_chord("alt+shift+r").unwrap()), None);
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("alt+shift+r").unwrap()),
        None
    );
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("alt+shift+l").unwrap()),
        Some(Action::ToggleLocalMode)
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("alt+shift+l").unwrap()),
        None
    );
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("q").unwrap()),
        Some(Action::Back)
    );
    // Common nav falls through in a list context.
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("up").unwrap()),
        Some(Action::MoveUp)
    );
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("down").unwrap()),
        Some(Action::MoveDown)
    );
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("q").unwrap()),
        Some(Action::Back)
    );
    // `d` downloads the selected track; `Shift+D` (uppercase, no modifier) downloads the
    // whole list/playlist — distinct bindings in both list contexts.
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("d").unwrap()),
        Some(Action::Download)
    );
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("D").unwrap()),
        Some(Action::DownloadAll)
    );
    assert_eq!(
        km.action(KeyContext::Playlists, parse_chord("D").unwrap()),
        Some(Action::DownloadAll)
    );
    assert_eq!(
        km.action(KeyContext::SearchResults, parse_chord("q").unwrap()),
        Some(Action::Back)
    );
    // `/` filters in every browse context: inline in the Library, popup in Search.
    assert_eq!(
        km.action(KeyContext::SearchResults, parse_chord("/").unwrap()),
        Some(Action::SearchFilter)
    );
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("/").unwrap()),
        Some(Action::LibraryFilter)
    );
    assert_eq!(
        km.global_action(parse_chord("ctrl+q").unwrap()),
        Some(Action::Quit)
    );
    assert_eq!(
        km.global_action(parse_chord("ctrl+h").unwrap()),
        Some(Action::Home)
    );
    assert_eq!(
        km.global_action(parse_chord("?").unwrap()),
        Some(Action::ToggleHelp)
    );
    assert_eq!(
        km.global_action(parse_chord("f1").unwrap()),
        Some(Action::ToggleHelp)
    );
}

#[test]
fn shift_nav_resolves_to_select_actions() {
    let km = KeyMap::default();
    // Shift+nav lives in Common, so it falls through into the list contexts that act on
    // it (Library, Queue) while staying distinct from the plain nav chords.
    for ctx in [KeyContext::Library, KeyContext::Queue] {
        assert_eq!(
            km.action(ctx, parse_chord("shift+up").unwrap()),
            Some(Action::SelectUp)
        );
        assert_eq!(
            km.action(ctx, parse_chord("shift+down").unwrap()),
            Some(Action::SelectDown)
        );
        assert_eq!(
            km.action(ctx, parse_chord("shift+pageup").unwrap()),
            Some(Action::SelectPageUp)
        );
        assert_eq!(
            km.action(ctx, parse_chord("shift+pagedown").unwrap()),
            Some(Action::SelectPageDown)
        );
        assert_eq!(
            km.action(ctx, parse_chord("shift+home").unwrap()),
            Some(Action::SelectToTop)
        );
        assert_eq!(
            km.action(ctx, parse_chord("shift+end").unwrap()),
            Some(Action::SelectToBottom)
        );
        // Plain nav is untouched — Shift didn't shadow it.
        assert_eq!(
            km.action(ctx, parse_chord("up").unwrap()),
            Some(Action::MoveUp)
        );
    }
    for a in [
        Action::SelectUp,
        Action::SelectDown,
        Action::SelectPageUp,
        Action::SelectPageDown,
        Action::SelectToTop,
        Action::SelectToBottom,
    ] {
        assert_ne!(a.id(), "?");
        assert_ne!(a.human_label(), "?");
    }
}

#[test]
fn enter_backslash_and_play_all_resolve_in_library_and_search_results() {
    let km = KeyMap::default();
    // Library: Enter = play selected, `\` = add to queue, `a` = play the whole tab.
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("enter").unwrap()),
        Some(Action::Confirm)
    );
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("\\").unwrap()),
        Some(Action::Enqueue)
    );
    assert_eq!(
        km.action(KeyContext::Library, parse_chord("a").unwrap()),
        Some(Action::PlayAll)
    );
    // Search results: `\` = add to queue (Enter stays fixed in the handler, not the keymap).
    assert_eq!(
        km.action(KeyContext::SearchResults, parse_chord("\\").unwrap()),
        Some(Action::Enqueue)
    );
    assert_eq!(
        km.action(KeyContext::SearchInput, parse_chord("backtab").unwrap()),
        Some(Action::FocusPrev)
    );
    assert_eq!(
        km.context_action(KeyContext::SearchInput, parse_chord("backtab").unwrap()),
        Some(Action::FocusPrev)
    );
    assert_eq!(
        km.context_action(KeyContext::SearchResults, parse_chord("backtab").unwrap()),
        Some(Action::FocusPrev)
    );
    assert_eq!(
        km.action(KeyContext::SearchResults, parse_chord("s").unwrap()),
        Some(Action::FocusInput)
    );
    // The unified play/queue labels read consistently across both surfaces.
    assert_eq!(
        Action::Confirm.human_label_for(KeyContext::Library),
        "Play selected"
    );
    assert_eq!(Action::Enqueue.human_label(), "Add to queue");
    assert_eq!(Action::PlayAll.human_label(), "Play whole tab");
}

#[test]
fn ctrl_a_selects_all_in_text_inputs() {
    let km = KeyMap::default();
    let ctrl_a = parse_chord("ctrl+a").unwrap();
    assert_eq!(
        km.action(KeyContext::SearchInput, ctrl_a),
        Some(Action::SelectAll)
    );
    assert_eq!(
        km.action(KeyContext::AiInput, ctrl_a),
        Some(Action::SelectAll)
    );
    // Ctrl+A isn't a typed character, so it won't leak into the field as text.
    assert!(!ctrl_a.is_typeable());
}

#[test]
fn rebind_rejects_conflict() {
    let mut km = KeyMap::default();
    // `q` is already Back in Player → binding TogglePause to it is rejected, and the
    // rejection names the offending chord, the action holding it, and where.
    let q = parse_chord("q").unwrap();
    let err = km
        .rebind(KeyContext::Player, Action::TogglePause, q)
        .unwrap_err();
    assert_eq!(err.existing, Action::Back);
    assert_eq!(err.chord, q);
    assert_eq!(err.ctx, KeyContext::Player);
    // Space is still pause; q is still back/close.
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("space").unwrap()),
        Some(Action::TogglePause)
    );
    assert_eq!(km.action(KeyContext::Player, q), Some(Action::Back));
}

#[test]
fn rebind_moves_binding() {
    let mut km = KeyMap::default();
    let p_upper = parse_chord("f5").unwrap();
    km.rebind(KeyContext::Player, Action::TogglePause, p_upper)
        .unwrap();
    assert_eq!(
        km.action(KeyContext::Player, p_upper),
        Some(Action::TogglePause)
    );
    // The old space binding is gone.
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("space").unwrap()),
        None
    );
}

#[test]
fn global_rebind_rejects_default_context_conflicts() {
    for (ctx, existing, chord) in [
        (
            KeyContext::Global,
            Action::Quit,
            parse_chord("ctrl+q").unwrap(),
        ),
        (
            KeyContext::Player,
            Action::TogglePause,
            parse_chord("space").unwrap(),
        ),
        (
            KeyContext::Common,
            Action::PageUp,
            parse_chord("pageup").unwrap(),
        ),
        (
            KeyContext::Library,
            Action::LibraryFilter,
            parse_chord("/").unwrap(),
        ),
        (
            KeyContext::SearchInput,
            Action::SelectAll,
            parse_chord("ctrl+a").unwrap(),
        ),
    ] {
        let mut km = KeyMap::default();
        let err = km
            .rebind(KeyContext::Global, Action::ToggleHelp, chord)
            .unwrap_err();
        assert_eq!(err.ctx, ctx);
        assert_eq!(err.existing, existing);
        assert_eq!(err.chord, chord);
    }
}

#[test]
fn overrides_round_trip() {
    let mut km = KeyMap::default();
    km.rebind(
        KeyContext::Player,
        Action::TogglePause,
        parse_chord("f5").unwrap(),
    )
    .unwrap();
    let overrides = km.to_overrides();
    assert_eq!(
        overrides.get("player.toggle_pause").map(String::as_str),
        Some("f5")
    );
    let restored = KeyMap::from_overrides(&overrides);
    assert_eq!(
        restored.action(KeyContext::Player, parse_chord("f5").unwrap()),
        Some(Action::TogglePause)
    );
    assert_eq!(
        restored.action(KeyContext::Player, parse_chord("space").unwrap()),
        None
    );
}

#[test]
fn lyric_delay_remaps_save_and_restore() {
    let mut km = KeyMap::default();
    km.rebind(
        KeyContext::Player,
        Action::LyricsDelayEarlier,
        parse_chord("f8").unwrap(),
    )
    .unwrap();
    km.rebind(
        KeyContext::Player,
        Action::LyricsDelayLater,
        parse_chord("f9").unwrap(),
    )
    .unwrap();

    let restored = KeyMap::from_overrides(&km.to_overrides());
    assert_eq!(
        restored.context_action(KeyContext::Player, parse_chord("f8").unwrap()),
        Some(Action::LyricsDelayEarlier)
    );
    assert_eq!(
        restored.context_action(KeyContext::Player, parse_chord("f9").unwrap()),
        Some(Action::LyricsDelayLater)
    );
    assert_eq!(
        restored.context_action(KeyContext::Player, parse_chord("z").unwrap()),
        None
    );
    assert_eq!(
        restored.context_action(KeyContext::Player, parse_chord("Z").unwrap()),
        None
    );
}

#[test]
fn unknown_overrides_are_ignored() {
    let mut o = BTreeMap::new();
    o.insert("bogus.thing".to_owned(), "x".to_owned());
    o.insert(
        "player.toggle_pause".to_owned(),
        "not a real chord!!".to_owned(),
    );
    // Falls back to defaults; doesn't panic.
    let km = KeyMap::from_overrides(&o);
    assert_eq!(
        km.action(KeyContext::Player, parse_chord("space").unwrap()),
        Some(Action::TogglePause)
    );
}

#[test]
fn editable_entries_cover_every_binding() {
    assert_eq!(editable_entries().len(), default_bindings().len());
    assert!(
        editable_entries().contains(&(KeyContext::Player, Action::QueueRemove)),
        "Settings > Keys should list the player delete binding"
    );
    assert!(
        editable_entries().contains(&(KeyContext::Player, Action::ToggleRadioMode)),
        "Settings > Keys should list the Radio / Normal mode binding"
    );
    assert!(
        editable_entries().contains(&(KeyContext::Library, Action::ToggleLocalMode)),
        "Settings > Keys should list the Local Deck mode binding"
    );
    // Every action has a stable id and label.
    for (_, action, _) in default_bindings() {
        assert_ne!(action.id(), "?");
        assert_ne!(action.human_label(), "?");
    }
}
