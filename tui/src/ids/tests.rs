use super::*;

#[test]
fn video_id_preserves_value_across_accessors_display_and_serde() {
    let id = VideoId::from("dQw4w9WgXcQ");

    assert_eq!(id.as_str(), "dQw4w9WgXcQ");
    assert_eq!(id.to_string(), "dQw4w9WgXcQ");
    assert_eq!(serde_json::to_string(&id).unwrap(), r#""dQw4w9WgXcQ""#);
    assert_eq!(
        serde_json::from_str::<VideoId>(r#""dQw4w9WgXcQ""#).unwrap(),
        id
    );
    assert_eq!(id.into_string(), "dQw4w9WgXcQ");
}
