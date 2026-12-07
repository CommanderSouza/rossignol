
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
fn distinguishes_words_from_symbols() {
    assert_eq!(deleted("foo/bar"), "foo/");
    assert_eq!(deleted("foo/"), "foo");
    assert_eq!(deleted("snake_case"), "");
    assert_eq!(deleted("🙂🙂"), "");
}

#[test]
fn keeps_unicode_boundaries_valid() {
    assert_eq!(deleted("비 오는 밤"), "비 오는 ");
    assert_eq!(deleted("日本語 検索"), "日本語 ");
    assert_eq!(deleted("cafe\u{301}"), "");
}

#[test]
fn reports_whether_the_buffer_changed() {
    let mut empty = String::new();
    assert!(!delete_previous_word(&mut empty));
    let mut value = "word".to_owned();
    assert!(delete_previous_word(&mut value));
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

#[test]
fn symbol_graphemes_with_variation_selectors_or_joiners_stay_symbols() {
    for symbol in ["❤️", "👩‍🚀"] {
        let value = format!("{symbol}go");
        let mut cursor = TextCursor::default();
        assert!(cursor.move_word_right(&value));
        assert_eq!(cursor.byte_index(&value), symbol.len());
        assert!(cursor.move_word_right(&value));
        assert_eq!(cursor.byte_index(&value), value.len());
    }
}

#[test]
fn middle_word_delete_preserves_the_suffix() {
    let mut value = "one two three".to_owned();
    let mut cursor = TextCursor::from_byte_index("one two".len());
    assert!(cursor.delete_previous_word(&mut value));
    assert_eq!(value, "one  three");
    assert_eq!(cursor.byte_index(&value), "one ".len());
}

#[test]
fn stale_offsets_clamp_to_the_previous_grapheme_boundary() {
    let value = "a\u{301}🙂";
    assert_eq!(TextCursor::from_byte_index(1).byte_index(value), 0);
    assert_eq!(
        TextCursor::from_byte_index(usize::MAX).byte_index(value),
        value.len()
    );
}
