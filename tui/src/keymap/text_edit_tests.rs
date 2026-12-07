use super::*;

#[test]
fn text_edit_bindings_remap_unbind_and_round_trip() {
    let mut km = KeyMap::default();
    let f5 = parse_chord("f5").unwrap();
    km.rebind(KeyContext::Common, Action::MoveCursorWordLeft, f5)
        .unwrap();
    km.unbind(KeyContext::Common, Action::MoveCursorRight);

    assert_eq!(km.text_edit_action(f5), Some(Action::MoveCursorWordLeft));
    assert_eq!(km.text_edit_action(parse_chord("ctrl+left").unwrap()), None);
    assert_eq!(km.text_edit_action(parse_chord("right").unwrap()), None);

    let overrides = km.to_overrides();
    assert_eq!(
        overrides
            .get("common.move_cursor_word_left")
            .map(String::as_str),
        Some("f5")
    );
    assert_eq!(
        overrides
            .get("common.move_cursor_right")
            .map(String::as_str),
        Some("")
    );

    let restored = KeyMap::from_overrides(&overrides);
    assert_eq!(
        restored.text_edit_action(f5),
        Some(Action::MoveCursorWordLeft)
    );
    assert_eq!(
        restored.chord(KeyContext::Common, Action::MoveCursorRight),
        None
    );
}
