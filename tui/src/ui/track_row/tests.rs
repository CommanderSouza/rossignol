
use super::*;

fn text(spans: &[Span<'_>]) -> String {
    spans.iter().map(|s| s.content.as_ref()).collect()
}

#[test]
fn duration_stays_whole_while_the_body_clips() {
    let spans = spans(
        "A very long title indeed",
        "Artist",
        "3:05",
        24,
        None,
        Style::default(),
        Style::default(),
    );
    let line = text(&spans);
    assert_eq!(UnicodeWidthStr::width(line.as_str()), 24);
    assert!(line.ends_with("  3:05"), "{line}");
    assert!(line.contains('…'), "{line}");
}

#[test]
fn fitting_rows_split_title_and_artist_and_pad_to_the_column() {
    let spans = spans(
        "Lovely",
        "Billie",
        "0:10",
        30,
        None,
        Style::default(),
        Style::default(),
    );
    assert_eq!(spans[0].content, "Lovely");
    assert_eq!(spans[1].content, " — ");
    assert_eq!(spans[2].content, "Billie");
    assert_eq!(UnicodeWidthStr::width(text(&spans).as_str()), 30);
    assert!(text(&spans).ends_with("  0:10"));
}

#[test]
fn narrow_rows_drop_the_duration_before_the_title() {
    let line = text(&spans(
        "한국어 제목",
        "가수",
        "12:34",
        14,
        None,
        Style::default(),
        Style::default(),
    ));
    assert!(!line.contains("12:34"), "{line}");
    assert!(UnicodeWidthStr::width(line.as_str()) <= 14);
}
