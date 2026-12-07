
use super::*;
use crossterm::event::{KeyEvent, KeyEventState};

fn key(code: KeyCode, modifiers: KeyModifiers, kind: KeyEventKind) -> Event {
    Event::Key(KeyEvent {
        code,
        modifiers,
        kind,
        state: KeyEventState::NONE,
    })
}

#[test]
fn filters_release_and_repeat_key_events() {
    let mut input = Translator::default();
    assert!(
        input
            .translate(
                key(
                    KeyCode::Char('q'),
                    KeyModifiers::NONE,
                    KeyEventKind::Release,
                ),
                1,
                1
            )
            .is_none()
    );
    // A char repeat stays dropped so held letters don't auto-spam text fields / commands.
    assert!(
        input
            .translate(
                key(KeyCode::Char('q'), KeyModifiers::NONE, KeyEventKind::Repeat,),
                1,
                1
            )
            .is_none()
    );
}

#[test]
fn forwards_repeat_for_nav_keys_but_still_drops_their_release() {
    let mut input = Translator::default();
    // Held arrow (Repeat) is forwarded so holding a nav key keeps scrolling.
    assert!(matches!(
        input.translate(
            key(KeyCode::Down, KeyModifiers::NONE, KeyEventKind::Repeat),
            1,
            1
        ),
        Some(Msg::Key(k)) if k.code == KeyCode::Down
    ));
    // Release is always dropped, even for a nav key.
    assert!(
        input
            .translate(
                key(KeyCode::Down, KeyModifiers::NONE, KeyEventKind::Release),
                1,
                1
            )
            .is_none()
    );
}

#[test]
fn keymap_translation_forwards_only_lyric_delay_character_repeats() {
    let mut input = Translator::default();
    let mut keymap = KeyMap::default();

    for character in ['z', 'Z'] {
        assert!(matches!(
            input.translate_with_keymap(
                key(
                    KeyCode::Char(character),
                    KeyModifiers::NONE,
                    KeyEventKind::Repeat,
                ),
                1,
                1,
                &keymap,
            ),
            Some(Msg::Key(k)) if k.code == KeyCode::Char(character)
        ));
    }
    assert!(
        input
            .translate_with_keymap(
                key(KeyCode::Char('q'), KeyModifiers::NONE, KeyEventKind::Repeat,),
                1,
                1,
                &keymap,
            )
            .is_none()
    );

    keymap
        .rebind(
            KeyContext::Player,
            Action::LyricsDelayEarlier,
            Chord::new(KeyCode::F(8), KeyModifiers::NONE),
        )
        .unwrap();
    assert!(
        input
            .translate_with_keymap(
                key(KeyCode::Char('z'), KeyModifiers::NONE, KeyEventKind::Repeat,),
                1,
                1,
                &keymap,
            )
            .is_none()
    );
    assert!(matches!(
        input.translate_with_keymap(
            key(KeyCode::F(8), KeyModifiers::NONE, KeyEventKind::Repeat),
            1,
            1,
            &keymap,
        ),
        Some(Msg::Key(k)) if k.code == KeyCode::F(8)
    ));
}

#[test]
fn held_modifiers_are_merged_before_repeat_keymap_matching() {
    let mut input = Translator::default();
    let keymap = KeyMap::default();
    assert!(
        input
            .translate_with_keymap(
                key(
                    KeyCode::Modifier(ModifierKeyCode::LeftShift),
                    KeyModifiers::NONE,
                    KeyEventKind::Press,
                ),
                1,
                1,
                &keymap,
            )
            .is_none()
    );

    assert!(matches!(
        input.translate_with_keymap(
            key(
                KeyCode::Char('z'),
                KeyModifiers::NONE,
                KeyEventKind::Repeat,
            ),
            1,
            1,
            &keymap,
        ),
        Some(Msg::Key(k))
            if k.code == KeyCode::Char('z')
                && k.modifiers.contains(KeyModifiers::SHIFT)
    ));
}

#[test]
fn keymap_translation_still_drops_releases_for_lyric_delay_keys() {
    let mut input = Translator::default();
    let keymap = KeyMap::default();
    assert!(
        input
            .translate_with_keymap(
                key(
                    KeyCode::Char('z'),
                    KeyModifiers::NONE,
                    KeyEventKind::Release,
                ),
                1,
                1,
                &keymap,
            )
            .is_none()
    );
}

#[test]
fn resize_reports_the_zoom_adjusted_logical_grid() {
    let mut input = Translator::default();
    assert!(matches!(
        input.translate(Event::Resize(80, 24), 2, 2),
        Some(Msg::TerminalResize {
            width: 40,
            height: 12
        })
    ));
    assert!(matches!(
        input.translate(Event::Resize(80, 24), 1, 2),
        Some(Msg::TerminalResize {
            width: 40,
            height: 12
        })
    ));
    assert!(matches!(
        input.translate(Event::Resize(50, 28), 1, 2),
        Some(Msg::TerminalResize {
            width: 25,
            height: 14
        })
    ));
}

#[test]
fn two_quick_presses_at_same_cell_are_a_double_click() {
    let mut t = Translator::default();
    let t0 = Instant::now();
    assert!(matches!(
        t.classify_left_down_at(t0, 10, 5),
        Msg::MouseClick {
            col: 10,
            row: 5,
            multi: false
        }
    ));
    // Within the window, same cell -> double click.
    assert!(matches!(
        t.classify_left_down_at(t0 + Duration::from_millis(200), 10, 5),
        Msg::MouseDoubleClick { col: 10, row: 5 }
    ));
    // A third quick press is a fresh single click (state reset after the double).
    assert!(matches!(
        t.classify_left_down_at(t0 + Duration::from_millis(300), 10, 5),
        Msg::MouseClick { .. }
    ));
}

#[test]
fn slow_or_moved_presses_stay_single_clicks() {
    let mut t = Translator::default();
    let t0 = Instant::now();
    assert!(matches!(
        t.classify_left_down_at(t0, 10, 5),
        Msg::MouseClick { .. }
    ));
    // Too slow.
    assert!(matches!(
        t.classify_left_down_at(t0 + Duration::from_millis(600), 10, 5),
        Msg::MouseClick { .. }
    ));
    // Different cell.
    assert!(matches!(
        t.classify_left_down_at(t0 + Duration::from_millis(650), 11, 5),
        Msg::MouseClick { .. }
    ));
}

#[test]
fn two_quick_right_presses_at_same_cell_are_a_double_click() {
    let mut t = Translator::default();
    let t0 = Instant::now();
    assert!(matches!(
        t.classify_right_down_at(t0, 10, 5),
        Msg::MouseRightClick { col: 10, row: 5 }
    ));
    assert!(matches!(
        t.classify_right_down_at(t0 + Duration::from_millis(200), 10, 5),
        Msg::MouseRightDoubleClick { col: 10, row: 5 }
    ));
    // A third quick press starts a new sequence rather than extending the double-click.
    assert!(matches!(
        t.classify_right_down_at(t0 + Duration::from_millis(300), 10, 5),
        Msg::MouseRightClick { col: 10, row: 5 }
    ));
}

#[test]
fn slow_or_moved_right_presses_stay_single_clicks() {
    let mut t = Translator::default();
    let t0 = Instant::now();
    assert!(matches!(
        t.classify_right_down_at(t0, 10, 5),
        Msg::MouseRightClick { .. }
    ));
    assert!(matches!(
        t.classify_right_down_at(t0 + Duration::from_millis(600), 10, 5),
        Msg::MouseRightClick { .. }
    ));
    assert!(matches!(
        t.classify_right_down_at(t0 + Duration::from_millis(650), 11, 5),
        Msg::MouseRightClick { .. }
    ));
}

#[test]
fn focus_loss_resets_right_double_click_detection() {
    let mut t = Translator::default();
    let t0 = Instant::now();
    assert!(matches!(
        t.classify_right_down_at(t0, 10, 5),
        Msg::MouseRightClick { .. }
    ));
    assert!(matches!(
        t.translate(Event::FocusLost, 1, 1),
        Some(Msg::Focus(false))
    ));
    assert!(matches!(
        t.classify_right_down_at(t0 + Duration::from_millis(200), 10, 5),
        Msg::MouseRightClick { .. }
    ));
}

#[test]
fn left_drag_becomes_a_drag_message() {
    let mut t = Translator::default();
    let ev = Event::Mouse(crossterm::event::MouseEvent {
        kind: MouseEventKind::Drag(MouseButton::Left),
        column: 7,
        row: 3,
        modifiers: KeyModifiers::NONE,
    });
    assert!(matches!(
        t.translate(ev, 1, 1),
        Some(Msg::MouseDrag { col: 7, row: 3 })
    ));
}

#[test]
fn moved_while_left_button_is_down_becomes_a_drag_message() {
    let mut t = Translator::default();
    let moved = |column, row| {
        Event::Mouse(crossterm::event::MouseEvent {
            kind: MouseEventKind::Moved,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    assert!(matches!(
        t.translate(moved(7, 3), 1, 1),
        Some(Msg::MouseMove { col: 7, row: 3 })
    ));

    assert!(matches!(
        t.translate(
            Event::Mouse(crossterm::event::MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 7,
                row: 3,
                modifiers: KeyModifiers::NONE,
            }),
            1,
            1
        ),
        Some(Msg::MouseClick { .. })
    ));
    assert!(matches!(
        t.translate(moved(8, 4), 1, 1),
        Some(Msg::MouseDrag { col: 8, row: 4 })
    ));
    assert!(matches!(
        t.translate(
            Event::Mouse(crossterm::event::MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                column: 8,
                row: 4,
                modifiers: KeyModifiers::NONE,
            }),
            1,
            1
        ),
        Some(Msg::MouseLeftUp)
    ));
    assert!(matches!(
        t.translate(moved(9, 5), 1, 1),
        Some(Msg::MouseMove { col: 9, row: 5 })
    ));
}

#[test]
fn left_button_up_ends_drag_selection() {
    let mut t = Translator::default();
    let ev = Event::Mouse(crossterm::event::MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column: 7,
        row: 3,
        modifiers: KeyModifiers::NONE,
    });
    assert!(matches!(t.translate(ev, 1, 1), Some(Msg::MouseLeftUp)));
}

#[test]
fn wheel_scroll_becomes_a_scroll_message() {
    let mut t = Translator::default();
    let wheel = |kind| {
        Event::Mouse(crossterm::event::MouseEvent {
            kind,
            column: 4,
            row: 9,
            modifiers: KeyModifiers::NONE,
        })
    };
    assert!(matches!(
        t.translate(wheel(MouseEventKind::ScrollUp), 1, 1),
        Some(Msg::MouseScroll {
            up: true,
            col: 4,
            row: 9,
            ctrl: false
        })
    ));
    assert!(matches!(
        t.translate(wheel(MouseEventKind::ScrollDown), 1, 1),
        Some(Msg::MouseScroll {
            up: false,
            col: 4,
            row: 9,
            ctrl: false
        })
    ));
}

#[test]
fn ctrl_wheel_is_flagged_for_text_zoom() {
    let mut t = Translator::default();
    // Modifier encoded in the SGR mouse report itself.
    let ev = Event::Mouse(crossterm::event::MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 4,
        row: 9,
        modifiers: KeyModifiers::CONTROL,
    });
    assert!(matches!(
        t.translate(ev, 1, 1),
        Some(Msg::MouseScroll { ctrl: true, .. })
    ));

    // Modifier known only from a held-Ctrl key event (enhanced keyboard protocol).
    assert!(
        t.translate(
            key(
                KeyCode::Modifier(ModifierKeyCode::LeftControl),
                KeyModifiers::CONTROL,
                KeyEventKind::Press,
            ),
            1,
            1,
        )
        .is_none()
    );
    let ev = Event::Mouse(crossterm::event::MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 4,
        row: 9,
        modifiers: KeyModifiers::NONE,
    });
    assert!(matches!(
        t.translate(ev, 1, 1),
        Some(Msg::MouseScroll { ctrl: true, .. })
    ));
}

#[test]
fn modifier_click_becomes_a_toggle_click_and_never_a_double_click() {
    let mut t = Translator::default();
    let down = |modifiers| {
        Event::Mouse(crossterm::event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 10,
            row: 5,
            modifiers,
        })
    };
    // Ctrl encoded in the SGR mouse report itself.
    assert!(matches!(
        t.translate(down(KeyModifiers::CONTROL), 1, 1),
        Some(Msg::MouseClick {
            col: 10,
            row: 5,
            multi: true
        })
    ));
    // A second quick modifier press at the same cell stays a toggle click — a
    // Ctrl/Cmd click sequence must never be promoted to a double-click…
    assert!(matches!(
        t.translate(down(KeyModifiers::CONTROL), 1, 1),
        Some(Msg::MouseClick { multi: true, .. })
    ));
    // …and a quick plain press right after starts a fresh single click too.
    assert!(matches!(
        t.translate(down(KeyModifiers::NONE), 1, 1),
        Some(Msg::MouseClick { multi: false, .. })
    ));
}

#[test]
fn held_cmd_key_flags_the_next_click_as_a_toggle() {
    // Super known only from a held-Super key event (enhanced keyboard protocol) —
    // some terminals never encode it in the SGR mouse report.
    let mut t = Translator::default();
    assert!(
        t.translate(
            key(
                KeyCode::Modifier(ModifierKeyCode::LeftSuper),
                KeyModifiers::SUPER,
                KeyEventKind::Press,
            ),
            1,
            1,
        )
        .is_none()
    );
    let down = Event::Mouse(crossterm::event::MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 3,
        row: 4,
        modifiers: KeyModifiers::NONE,
    });
    assert!(matches!(
        t.translate(down.clone(), 1, 1),
        Some(Msg::MouseClick {
            col: 3,
            row: 4,
            multi: true
        })
    ));
    // Releasing Cmd restores plain clicks.
    assert!(
        t.translate(
            key(
                KeyCode::Modifier(ModifierKeyCode::LeftSuper),
                KeyModifiers::SUPER,
                KeyEventKind::Release,
            ),
            1,
            1,
        )
        .is_none()
    );
    assert!(matches!(
        t.translate(down, 1, 1),
        Some(Msg::MouseClick {
            col: 3,
            row: 4,
            multi: false
        })
    ));
}

#[test]
fn mouse_cells_map_onto_the_zoomed_virtual_grid() {
    let mut t = Translator::default();
    // Physical cell (9, 5) at scale 2 → virtual cell (4, 2).
    assert!(matches!(
        t.translate(
            Event::Mouse(crossterm::event::MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 9,
                row: 5,
                modifiers: KeyModifiers::NONE,
            }),
            2,
            2,
        ),
        Some(Msg::MouseClick {
            col: 4,
            row: 2,
            multi: false
        })
    ));
    // A second press one physical cell over lands in the same virtual cell and must
    // count as a double-click — the whole point of dividing in the translator.
    assert!(matches!(
        t.translate(
            Event::Mouse(crossterm::event::MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 8,
                row: 4,
                modifiers: KeyModifiers::NONE,
            }),
            2,
            2,
        ),
        Some(Msg::MouseDoubleClick { col: 4, row: 2 })
    ));
}

#[test]
fn right_double_clicks_use_the_zoomed_virtual_grid() {
    let mut t = Translator::default();
    let down = |column, row| {
        Event::Mouse(crossterm::event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    // These adjacent physical cells collapse onto the same virtual cell at 2x zoom.
    assert!(matches!(
        t.translate(down(9, 5), 2, 2),
        Some(Msg::MouseRightClick { col: 4, row: 2 })
    ));
    assert!(matches!(
        t.translate(down(8, 4), 2, 2),
        Some(Msg::MouseRightDoubleClick { col: 4, row: 2 })
    ));
}

#[test]
fn decdhl_mouse_keeps_the_column_logical_and_halves_the_row() {
    // Large-text (DECDHL) mode is geometrically asymmetric: each virtual row is two
    // physical rows (ESC#3/ESC#4) but the column is addressed logically, so
    // `ZoomHandle::mouse_scale()` is (col=1, row=2). Dividing the column too — as a
    // single scalar would — lands clicks half a screen left of the glyph under the
    // pointer, which was the large-text mouse bug on Windows Terminal.
    let mut t = Translator::default();
    let down = |column, row| {
        Event::Mouse(crossterm::event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    // Physical (40, 10) → virtual (40, 5): column unchanged, only the row halved.
    assert!(matches!(
        t.translate(down(40, 10), 1, 2),
        Some(Msg::MouseClick {
            col: 40,
            row: 5,
            multi: false
        })
    ));
    // A second press on the other physical half of the same virtual row (row 11 → 5) at
    // the same column is a double-click — proof that only the row collapses.
    assert!(matches!(
        t.translate(down(40, 11), 1, 2),
        Some(Msg::MouseDoubleClick { col: 40, row: 5 })
    ));
}

#[test]
fn held_shift_modifier_is_applied_to_following_key_events() {
    let mut input = Translator::default();
    assert!(
        input
            .translate(
                key(
                    KeyCode::Modifier(ModifierKeyCode::LeftShift),
                    KeyModifiers::SHIFT,
                    KeyEventKind::Press,
                ),
                1,
                1
            )
            .is_none()
    );

    let Some(Msg::Key(k)) = input.translate(
        key(KeyCode::Char('ㅣ'), KeyModifiers::NONE, KeyEventKind::Press),
        1,
        1,
    ) else {
        panic!("expected a key message");
    };
    assert!(k.modifiers.contains(KeyModifiers::SHIFT));

    assert!(
        input
            .translate(
                key(
                    KeyCode::Modifier(ModifierKeyCode::LeftShift),
                    KeyModifiers::SHIFT,
                    KeyEventKind::Release,
                ),
                1,
                1
            )
            .is_none()
    );

    let Some(Msg::Key(k)) = input.translate(
        key(KeyCode::Char('ㅣ'), KeyModifiers::NONE, KeyEventKind::Press),
        1,
        1,
    ) else {
        panic!("expected a key message");
    };
    assert!(!k.modifiers.contains(KeyModifiers::SHIFT));
}
