
use super::*;

#[test]
fn filesystem_tag_is_safe() {
    let tag = filesystem_user_tag();
    assert!(!tag.is_empty());
    assert!(tag.chars().all(|c| c.is_ascii_alphanumeric()));
}

#[test]
fn runtime_dir_is_under_a_private_app_component() {
    let dir = app_runtime_dir().unwrap();
    assert!(
        dir.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("rossignol-"))
    );
}
