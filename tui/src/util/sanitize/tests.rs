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
