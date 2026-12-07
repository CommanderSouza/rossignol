
use super::*;

#[test]
fn redacts_known_prefixes_and_cookies() {
    let text = "key sk-abc1234567890abcdef token SID=secret; SAPISID=alsosecret";
    let out = sanitize_error_text(text);
    assert!(out.contains("sk-<redacted>"));
    assert!(out.contains("SID=<redacted>"));
    assert!(out.contains("SAPISID=<redacted>"));
    assert!(!out.contains("alsosecret"));
}

#[test]
fn redacts_long_mixed_tokens() {
    let out = sanitize_error_text("bad token abcdefghijklmnop1234567890 end");
    assert!(out.contains("<redacted>"));
    assert!(!out.contains("abcdefghijklmnop1234567890"));
}

#[test]
fn redacts_named_params_and_bearer_tokens() {
    // URL/form params (short values the long-token heuristic would miss).
    let out = sanitize_error_text("GET /cb?access_token=short1&code=xyz refresh_token=r2");
    assert!(out.contains("access_token=<redacted>"), "{out}");
    assert!(out.contains("refresh_token=<redacted>"), "{out}");
    assert!(out.contains("code=xyz"), "non-secret params kept: {out}");

    // JSON error body.
    let out = sanitize_error_text(r#"{"client_secret":"s3","error":"bad"}"#);
    assert!(out.contains(r#""client_secret":"<redacted>""#), "{out}");
    assert!(
        out.contains(r#""error":"bad""#),
        "non-secret fields kept: {out}"
    );

    // Authorization header.
    let out = sanitize_error_text("Authorization: Bearer ya29.abcDEF");
    assert!(out.contains("Bearer <redacted>"), "{out}");
    assert!(!out.contains("ya29.abcDEF"), "{out}");

    // Extra YouTube cookies.
    let out = sanitize_error_text("Cookie: LOGIN_INFO=deadbeef; VISITOR_INFO1_LIVE=abc");
    assert!(out.contains("LOGIN_INFO=<redacted>"), "{out}");
    assert!(out.contains("VISITOR_INFO1_LIVE=<redacted>"), "{out}");
}

#[test]
fn keyed_redaction_does_not_mangle_ordinary_prose() {
    // A sensitive word without an assignment operator is left untouched.
    let out = sanitize_error_text("the password could not be verified");
    assert_eq!(out, "the password could not be verified");
}

#[test]
fn truncating_long_non_ascii_text_never_panics_mid_codepoint() {
    // Multi-byte chars straddling the 1 KiB cap must not panic `String::truncate`.
    // "가" is 3 bytes; a long run guarantees a codepoint crosses the boundary.
    let out = sanitize_error_text("가".repeat(2000));
    assert!(out.ends_with("..."));
    assert!(out.len() <= MAX_ERROR_TEXT + 3); // "..." appended
    // Still valid UTF-8 (didn't split a codepoint).
    assert!(out.chars().all(|c| c == '가' || c == '.'));
}
