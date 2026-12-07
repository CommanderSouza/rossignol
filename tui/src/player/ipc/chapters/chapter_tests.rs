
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

#[test]
fn caps_and_dedups_noise_boundaries() {
    // Two boundaries 0.4 s apart collapse to one; a hostile 10k-entry list truncates.
    let mut entries = vec![
        json!({ "title": "a", "time": 10.0 }),
        json!({ "title": "b", "time": 10.4 }),
    ];
    for i in 0..10_000 {
        entries.push(json!({ "title": format!("c{i}"), "time": (i as f64 + 1.0) * 1000.0 }));
    }
    let chapters = parse(json!(entries));
    // 10.0/10.4 dedup to one entry, then the synthetic list caps at MAX_CHAPTERS.
    assert_eq!(chapters.len(), chapter_policy::MAX_CHAPTERS);
    assert_eq!(chapters[0].start_secs, 10.0);
    assert!(
        chapters
            .windows(2)
            .all(|w| w[0].start_secs < w[1].start_secs)
    );
}

#[test]
fn non_array_property_is_empty() {
    assert!(parse(json!({ "title": "no list" })).is_empty());
    assert!(parse(json!("not a list")).is_empty());
}
