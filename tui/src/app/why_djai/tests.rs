use super::*;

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
