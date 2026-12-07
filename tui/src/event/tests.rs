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
