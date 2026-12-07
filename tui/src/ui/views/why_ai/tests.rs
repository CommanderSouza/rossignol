
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::api::Song;
use crate::why_djai::WhyDjAiModel;

fn card_app(model: WhyDjAiModel) -> App {
    let mut app = App::new(50);
    app.queue.set(
        vec![Song::remote("track", "Test Track", "Test Artist", "3:00")],
        0,
    );
    app.why_djai.upsert("track".to_owned(), model);
    app.overlays.why_djai_video_id = Some("track".to_owned());
    app.overlays.why_djai_queue_index = Some(0);
    app.overlays.why_djai_queue_revision = Some(app.queue.rev());
    app
}

fn render_text(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| render(frame, app, frame.area()))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

#[test]
fn wrapping_is_nonzero_and_saturating_for_tiny_widths() {
    assert_eq!(wrapped_rows("", 0), 1);
    assert_eq!(wrapped_rows("abcd", 0), 4);
    assert_eq!(wrapped_rows("한글", 2), 2);
}

#[test]
fn centered_card_never_escapes_tiny_area() {
    for area in [
        Rect::new(0, 0, 0, 0),
        Rect::new(4, 7, 1, 1),
        Rect::new(u16::MAX - 2, u16::MAX - 2, 2, 2),
    ] {
        let card = centered_fixed(area, CARD_WIDTH, u16::MAX);
        assert_eq!(card.intersection(area), card);
    }
}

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

#[test]
fn source_only_card_omits_confidence_and_reason_copy() {
    let app = card_app(WhyDjAiModel {
        slot: "Balanced".to_owned(),
        reasons: Vec::new(),
        confidence: None,
    });
    let text = render_text(&app, 80, 24);
    assert!(text.contains("Test Track"));
    assert!(text.contains("Balanced station"));
    assert!(!text.contains("Confidence"));
    assert!(!text.contains("- "));
}

#[test]
fn detailed_card_localizes_known_model_codes_and_clamps_confidence() {
    let app = card_app(WhyDjAiModel {
        slot: "bridge".to_owned(),
        reasons: vec!["tr".to_owned(), "raw-control\u{1b}".to_owned()],
        confidence: serde_json::Number::from_f64(1.4),
    });
    let text = render_text(&app, 80, 24);
    assert!(text.contains("Bridge"));
    assert!(text.contains("smooth transition"));
    assert!(text.contains("100%"));
    assert!(!text.contains("raw-control"));
}

#[test]
fn discovery_source_and_discovery_role_are_not_confused() {
    let source = card_app(WhyDjAiModel {
        slot: "Discovery".to_owned(),
        reasons: Vec::new(),
        confidence: None,
    });
    let source_text = render_text(&source, 80, 24);
    assert!(source_text.contains("Source: Discovery station"));
    assert!(!source_text.contains("Role: Discovery"));

    let role = card_app(WhyDjAiModel {
        slot: "discovery".to_owned(),
        reasons: vec!["nov".to_owned()],
        confidence: serde_json::Number::from_f64(0.8),
    });
    let role_text = render_text(&role, 80, 24);
    assert!(role_text.contains("Source: DJAI"));
    assert!(role_text.contains("Role: Discovery"));
    assert!(!role_text.contains("Source: Discovery station"));
}

#[test]
fn duplicate_video_card_uses_the_selected_queue_occurrence_metadata() {
    let mut app = App::new(50);
    app.queue.set(
        vec![
            Song::remote("dup", "First Occurrence", "First Artist", "3:00"),
            Song::remote("dup", "Second Occurrence", "Second Artist", "3:00"),
        ],
        0,
    );
    app.why_djai.upsert(
        "dup".to_owned(),
        WhyDjAiModel {
            slot: "Balanced".to_owned(),
            reasons: Vec::new(),
            confidence: None,
        },
    );
    app.overlays.why_djai_video_id = Some("dup".to_owned());
    app.overlays.why_djai_queue_index = Some(1);
    app.overlays.why_djai_queue_revision = Some(app.queue.rev());

    let text = render_text(&app, 80, 24);
    assert!(text.contains("Second Occurrence"));
    assert!(text.contains("Second Artist"));
    assert!(!text.contains("First Occurrence"));
}

#[test]
fn card_render_does_not_panic_on_tiny_surfaces() {
    let app = card_app(WhyDjAiModel {
        slot: "Balanced".to_owned(),
        reasons: vec!["co".to_owned(), "tr".to_owned()],
        confidence: None,
    });
    for (width, height) in [(1, 1), (2, 2), (12, 4), (34, 10)] {
        let _ = render_text(&app, width, height);
    }
}
