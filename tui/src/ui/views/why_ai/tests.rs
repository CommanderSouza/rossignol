use super::*;

#[test]
fn reasons_drop_unknown_codes_and_duplicates() {
    let codes = vec![
        "tr".to_owned(),
        "model-output".to_owned(),
        "tr".to_owned(),
        "u".to_owned(),
    ];
    let reasons = safe_reasons(&codes);
    assert_eq!(reasons.len(), 2);
    assert!(reasons[0].contains("transition"));
    assert!(reasons[1].contains("preferences"));
}
