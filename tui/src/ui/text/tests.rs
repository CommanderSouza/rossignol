use super::*;

#[test]
fn editable_window_keeps_a_middle_caret_and_both_sides_visible() {
    assert_eq!(
        editable_window("abcdefghij", 5, 6),
        EditableWindow {
            before: "cde".to_owned(),
            after: "fg".to_owned(),
        }
    );
    assert_eq!(
        editable_window("abcdef", 3, 7),
        EditableWindow {
            before: "abc".to_owned(),
            after: "def".to_owned(),
        }
    );
}

#[test]
fn masked_window_never_exposes_secret_graphemes() {
    let window = masked_editable_window("a\u{301}비밀", "a\u{301}비".len(), 5);
    assert_eq!(window.before, "••");
    assert_eq!(window.after, "•");
    assert!(!window.before.contains('비'));
}

#[test]
fn truncate_never_splits_a_wide_char() {
    // "가나다" is 6 cells; capped at 5 only "가나" (4) fits — the third would overrun to 6.
    assert_eq!(truncate_to_width("가나다", 5), "가나");
    assert_eq!(truncate_to_width("가나다", 6), "가나다");
    assert_eq!(truncate_to_width("abcdef", 3), "abc");
    assert_eq!(truncate_to_width("", 4), "");
}

#[test]
fn wrap_breaks_on_word_boundaries() {
    // Wraps between words, packing as many as fit in `width`.
    assert_eq!(
        wrap_to_width("the quick brown fox", 10),
        vec!["the quick", "brown fox"]
    );
    // No line ever exceeds the width.
    for line in wrap_to_width("the quick brown fox jumps over", 12) {
        assert!(UnicodeWidthStr::width(line.as_str()) <= 12);
    }
}
