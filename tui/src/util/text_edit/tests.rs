use super::*;

fn deleted(input: &str) -> String {
    let mut value = input.to_owned();
    delete_previous_word(&mut value);
    value
}

#[test]
fn deletes_word_and_trailing_space_runs() {
    assert_eq!(deleted("lofi hip hop"), "lofi hip ");
    assert_eq!(deleted("lofi hip   "), "lofi ");
    assert_eq!(deleted("one"), "");
    assert_eq!(deleted("   "), "");
    assert_eq!(deleted(""), "");
}

#[test]
fn moves_and_edits_at_grapheme_boundaries() {
    let mut value = "a\u{301}🙂‍🚀한".to_owned();
    let mut cursor = TextCursor::at_end(&value);
    assert!(cursor.move_left(&value));
    assert_eq!(cursor.byte_index(&value), "a\u{301}🙂‍🚀".len());
    assert!(cursor.move_left(&value));
    assert_eq!(cursor.byte_index(&value), "a\u{301}".len());
    assert!(cursor.delete_previous_grapheme(&mut value));
    assert_eq!(value, "🙂‍🚀한");
    assert_eq!(cursor.byte_index(&value), 0);
    cursor.insert_char(&mut value, '日');
    assert_eq!(value, "日🙂‍🚀한");
    assert_eq!(cursor.byte_index(&value), "日".len());
}

#[test]
fn word_movement_distinguishes_words_symbols_and_spaces() {
    let value = "foo/bar  baz";
    let mut cursor = TextCursor::default();
    assert!(cursor.move_word_right(value));
    assert_eq!(cursor.byte_index(value), 3); // slash run
    assert!(cursor.move_word_right(value));
    assert_eq!(cursor.byte_index(value), 4); // bar run
    assert!(cursor.move_word_right(value));
    assert_eq!(cursor.byte_index(value), 9); // baz, after spaces
    assert!(cursor.move_word_left(value));
    assert_eq!(cursor.byte_index(value), 4);
    assert!(cursor.move_word_left(value));
    assert_eq!(cursor.byte_index(value), 3);
}
