
use super::*;

#[test]
fn push_query_char_caps_by_utf8_bytes() {
    let mut query = "a".repeat(MAX_FILTER_QUERY_BYTES - 1);
    try_push_query_char(&mut query, 'b', MAX_FILTER_QUERY_BYTES).unwrap();
    assert_eq!(query.len(), MAX_FILTER_QUERY_BYTES);
    assert_eq!(
        try_push_query_char(&mut query, 'c', MAX_FILTER_QUERY_BYTES),
        Err(QueryRejectReason::TooLong {
            max: MAX_FILTER_QUERY_BYTES
        })
    );
}

#[test]
fn submit_query_rejects_control_and_bidi_chars() {
    assert_eq!(
        sanitize_query_for_submit("abc\u{202e}def", MAX_SEARCH_QUERY_BYTES),
        Err(QueryRejectReason::ForbiddenChar)
    );
    assert_eq!(
        sanitize_query_for_submit("abc\ndef", MAX_SEARCH_QUERY_BYTES),
        Err(QueryRejectReason::ForbiddenChar)
    );
}

#[test]
fn log_preview_keeps_lengths_and_safe_prefix() {
    let preview = query_log_preview(&format!("{}{}", "x".repeat(40), "\u{202e}"));
    assert_eq!(preview.bytes, 43);
    assert_eq!(preview.chars, 41);
    assert_eq!(preview.preview, "x".repeat(MAX_QUERY_PREVIEW_CHARS));
    assert!(preview.truncated);
}
