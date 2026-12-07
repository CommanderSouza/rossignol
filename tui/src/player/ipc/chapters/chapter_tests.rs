use super::*;
use serde_json::json;

fn parse(json: serde_json::Value) -> Vec<Chapter> {
    parse_chapter_list(&json)
}

#[test]
fn parses_ordered_chapters_and_drops_garbage() {
    let chapters = parse(json!([
        { "title": "Intro", "time": 0.0 },
        { "title": "Drop", "time": 120.5 },
        { "title": 42, "time": "not-a-number" },
        "not-an-object",
        { "title": "Outro", "time": f64::NAN },
        { "title": "Negative", "time": -3.0 },
        { "title": "End", "time": 600.0 },
    ]));
    assert_eq!(
        chapters,
        vec![
            Chapter {
                title: "Intro".into(),
                start_secs: 0.0
            },
            Chapter {
                title: "Drop".into(),
                start_secs: 120.5
            },
            Chapter {
                title: "End".into(),
                start_secs: 600.0
            },
        ]
    );
}
