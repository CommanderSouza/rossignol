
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
fn editable_window_uses_display_width_and_grapheme_boundaries() {
    let value = "가나e\u{301}다라";
    let cursor = "가나e\u{301}".len();
    let window = editable_window(value, cursor, 7);
    assert_eq!(window.before, "나e\u{301}");
    assert_eq!(window.after, "다");
    assert!(UnicodeWidthStr::width(window.before.as_str()) <= 4);
    assert!(UnicodeWidthStr::width(window.after.as_str()) <= 2);

    let family = "👨‍👩‍👧‍👦!";
    let window = editable_window(family, "👨‍👩‍👧‍👦".len(), 4);
    assert_eq!(window.before, "👨‍👩‍👧‍👦");
    assert_eq!(window.after, "!");
}

#[test]
fn editable_window_reserves_the_only_cell_for_the_caret() {
    assert_eq!(
        editable_window("abc", 2, 1),
        EditableWindow {
            before: String::new(),
            after: String::new(),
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
fn pad_measures_display_width_not_scalar_count() {
    // Two Korean syllables are 4 display cells, not 2 — padding to 10 must add 6 spaces so the
    // result is exactly 10 cells wide (a `{:<10}` would wrongly add 8 and overrun by 2).
    let p = pad_to_width("가나", 10);
    assert!(p.starts_with("가나"));
    assert_eq!(UnicodeWidthStr::width(p.as_str()), 10);
    // ASCII keeps the obvious behaviour, and an already-wide string is returned unchanged.
    assert_eq!(pad_to_width("ab", 5), "ab   ");
    assert_eq!(pad_to_width("hello", 3), "hello");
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
fn middle_truncation_keeps_both_identifier_ends() {
    assert_eq!(middle_to_width("head-0123456789-tail", 12), "head-0…-tail");
    assert_eq!(middle_to_width("가나다라마바사", 9), "가나…바사");
    assert_eq!(middle_to_width("abcdef", 1), "…");
    assert_eq!(middle_to_width("abcdef", 0), "");
    assert_eq!(middle_to_width("short", 8), "short");
}

#[test]
fn tail_window_keeps_the_editable_cjk_suffix_visible() {
    assert_eq!(tail_to_width("abcdef", 4), "…def");
    assert_eq!(tail_to_width("가나다라마", 5), "…라마");
    assert_eq!(
        UnicodeWidthStr::width(tail_to_width("가나다라마", 4).as_str()),
        3
    );
    assert_eq!(tail_to_width("anything", 0), "");
}

#[test]
fn truncate_owned_reuses_fitting_string() {
    assert_eq!(truncate_owned_to_width("abcdef".to_owned(), 6), "abcdef");
    assert_eq!(truncate_owned_to_width("가나다".to_owned(), 5), "가나");
}

#[test]
fn truncate_str_preserves_graphemes_and_matches_display_width() {
    assert_eq!(truncate_str_to_width("abcdef", 4), ("abcd", 4));
    assert_eq!(truncate_str_to_width("abcdef", 10), ("abcdef", 6));
    assert_eq!(truncate_str_to_width("가나다", 5), ("가나", 4));
    assert_eq!(truncate_str_to_width("가나다", 6), ("가나다", 6));
    // Multi-scalar ZWJ and VS16 emoji must never be split mid-grapheme.
    assert_eq!(truncate_str_to_width("👩‍💻", 2), ("👩‍💻", 2));
    assert_eq!(truncate_str_to_width("👩‍💻", 1), ("", 0));
    assert_eq!(truncate_str_to_width("❤️", 1), ("", 0));
    assert_eq!(truncate_str_to_width("❤️", 2), ("❤️", 2));
    assert_eq!(truncate_str_to_width("a❤️b", 2), ("a", 1));
    assert_eq!(truncate_str_to_width("a❤️b", 3), ("a❤️", 3));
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

#[test]
fn wrap_hard_breaks_an_overlong_word() {
    // A single word longer than the width splits at the cell boundary.
    assert_eq!(
        wrap_to_width("supercalifragilistic", 5),
        vec!["super", "calif", "ragil", "istic"]
    );
}

#[test]
fn wrap_measures_display_width_for_cjk() {
    // Each Korean syllable is 2 cells, so 3 fit in a width of 6, not 5.
    let wrapped = wrap_to_width("가나다라마", 6);
    assert_eq!(wrapped, vec!["가나다", "라마"]);
    for line in &wrapped {
        assert!(UnicodeWidthStr::width(line.as_str()) <= 6);
    }
    // Empty input still yields one (empty) line.
    assert_eq!(wrap_to_width("", 8), vec![String::new()]);
}
