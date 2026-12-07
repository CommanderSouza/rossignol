
use super::*;

#[test]
fn model_normalizes_unknown_codes_and_confidence() {
    let pick = AiPick {
        cid: "cid".to_owned(),
        role: Some("raw\u{1b}".to_owned()),
        reasons: vec!["tr".to_owned(), "raw".to_owned(), "tr".to_owned()],
    };
    let model = model_from_ai_pick(&pick, Some(1.7));
    assert_eq!(model.slot, DJAI_SLOT);
    assert_eq!(model.reasons, ["tr"]);
    assert_eq!(model.confidence.and_then(|value| value.as_f64()), Some(1.0));
    assert!(
        model_from_ai_pick(&pick, Some(f32::NAN))
            .confidence
            .is_none()
    );
    assert_eq!(
        model_from_ai_pick(&pick, Some(-0.5))
            .confidence
            .and_then(|value| value.as_f64()),
        Some(0.0)
    );
}

#[test]
fn final_song_models_preserve_detail_and_fill_origin() {
    let songs = vec![
        Song::remote("a", "A", "Artist", "3:00"),
        Song::remote("b", "B", "Artist", "3:00"),
    ];
    let detail = WhyDjAiPick::new(
        "a",
        WhyDjAiModel {
            slot: "bridge".to_owned(),
            reasons: vec!["tr".to_owned()],
            confidence: None,
        },
    );
    let origin = streaming_origin_model(StreamingMode::Balanced);
    let models = models_for_songs(&songs, std::slice::from_ref(&detail), &origin);
    assert_eq!(models[0], detail);
    assert_eq!(models[1].model, origin);
}

#[test]
fn streaming_origin_slots_do_not_overlap_lowercase_model_roles() {
    for (mode, slot) in [
        (StreamingMode::Focused, "Focused"),
        (StreamingMode::Balanced, "Balanced"),
        (StreamingMode::Discovery, "Discovery"),
    ] {
        let model = streaming_origin_model(mode);
        assert_eq!(model.slot, slot);
        assert!(!is_known_role(&model.slot));
    }
}

#[test]
fn queue_affordance_opens_the_exact_row_without_closing_queue() {
    let mut app = App::new(50);
    app.queue.set(
        vec![
            Song::remote("a", "A", "Artist", "3:00"),
            Song::remote("b", "B", "Artist", "3:00"),
        ],
        0,
    );
    app.why_djai.upsert("b".to_owned(), dj_ai_origin_model());
    app.open_queue_popup();

    app.on_mouse_target(MouseTarget::QueueWhyDjAi(1));

    assert_eq!(app.overlays.why_djai_video_id.as_deref(), Some("b"));
    assert_eq!(app.overlays.why_djai_queue_index, Some(1));
    assert_eq!(app.overlays.why_djai_queue_revision, Some(app.queue.rev()));
    assert!(app.queue_popup.open);
}

#[test]
fn why_djai_mouse_modal_consumes_inside_and_outside_clicks() {
    let mut app = App::new(50);
    app.queue.set(
        vec![
            Song::remote("a", "A", "Artist", "3:00"),
            Song::remote("b", "B", "Artist", "3:00"),
        ],
        0,
    );
    app.why_djai.upsert("b".to_owned(), dj_ai_origin_model());
    app.open_queue_popup();
    app.overlays.why_djai_video_id = Some("b".to_owned());
    app.overlays.why_djai_queue_index = Some(1);
    app.overlays.why_djai_queue_revision = Some(app.queue.rev());
    app.register_mouse_button(Rect::new(0, 0, 1, 1), MouseTarget::QueueDel(0));
    app.register_mouse_button(Rect::new(2, 2, 4, 3), MouseTarget::WhyDjAiCard);

    app.on_mouse_click(3, 3, false);
    assert_eq!(app.queue.len(), 2, "inside click is inert");
    assert_eq!(app.overlays.why_djai_video_id.as_deref(), Some("b"));

    app.on_mouse_click(0, 0, false);
    assert_eq!(app.queue.len(), 2, "outside click never reaches QueueDel");
    assert!(app.overlays.why_djai_video_id.is_none());
    assert!(app.queue_popup.open, "the covered queue stays open");
}

#[test]
fn queue_revision_change_closes_duplicate_card_before_pruning_shared_provenance() {
    let mut app = App::new(50);
    app.queue.set(
        vec![
            Song::remote("dup", "First", "Artist", "3:00"),
            Song::remote("dup", "Second", "Artist", "3:00"),
        ],
        0,
    );
    app.why_djai.upsert("dup".to_owned(), dj_ai_origin_model());
    app.overlays.why_djai_video_id = Some("dup".to_owned());
    app.overlays.why_djai_queue_index = Some(1);
    app.overlays.why_djai_queue_revision = Some(app.queue.rev());

    app.queue.remove_at(0);
    app.reconcile_why_djai();
    assert!(app.why_djai.contains("dup"));
    assert!(app.overlays.why_djai_video_id.is_none());

    app.queue.remove_at(0);
    app.reconcile_why_djai();
    assert!(!app.why_djai.contains("dup"));
    assert!(app.overlays.why_djai_video_id.is_none());
}

#[test]
fn manual_enqueue_forgets_stale_origin_while_dj_enqueue_records_one() {
    let mut app = App::new(50);
    app.queue
        .set(vec![Song::remote("seed", "Seed", "Artist", "3:00")], 0);
    app.prefetch.loaded_video_id = Some("seed".to_owned());
    app.why_djai.upsert("dup".to_owned(), dj_ai_origin_model());

    app.enqueue(Song::remote("dup", "Manual", "Artist", "3:00"));
    assert!(!app.why_djai.contains("dup"));

    app.extend_queue_from_dj_ai(vec![Song::remote(
        "recommended",
        "Recommended",
        "Artist",
        "3:00",
    )]);
    assert_eq!(
        app.why_djai_for("recommended")
            .map(|model| model.slot.as_str()),
        Some(DJAI_SLOT)
    );
}
