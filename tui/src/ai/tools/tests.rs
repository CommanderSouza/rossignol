use super::*;

fn sink(tx: tokio::sync::mpsc::UnboundedSender<AiEvent>) -> EventSink {
    std::sync::Arc::new(move |event| {
        let _ = tx.send(event);
    })
}

fn ctx() -> AiContext {
    AiContext {
        current_track: Some("Now — Artist".to_owned()),
        current_radio_station: None,
        current_radio_now_playing: None,
        queue_upcoming: vec!["Next — Artist".to_owned()],
        queue_len: 2,
        queue_remaining: 1,
        recent_history: vec![],
        favorites: vec!["Fave — Artist".to_owned()],
        playlists: vec![],
        search: crate::search_source::SearchConfig::default(),
        authenticated: false,
        autoplay_streaming: false,
        repeat_on: false,
    }
}

#[tokio::test]
async fn read_tools_answer_from_context_without_side_effects() {
    let ctx = ctx();
    let mut cache = HashMap::new();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let emit = sink(tx);
    let mut side = false;
    let mut deps = ToolDeps {
        ctx: &ctx,
        cache: &mut cache,
        emit: &emit,
        side_effected: &mut side,
    };

    let q = execute_tool("get_queue", &json!({}), &mut deps).await;
    assert_eq!(q["current"], "Now — Artist");
    assert_eq!(q["remaining"], 1);

    let f = execute_tool("get_user_favorites", &json!({}), &mut deps).await;
    assert_eq!(f["favorites"][0], "Fave — Artist");

    assert!(!side, "read tools must not set the side-effect flag");
}

#[tokio::test]
async fn play_music_by_cached_video_id_emits_intent() {
    let ctx = ctx();
    let mut cache = HashMap::new();
    cache.insert("vid1".to_owned(), Song::remote("vid1", "T", "A", "1:00"));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let emit = sink(tx);
    let mut side = false;
    let mut deps = ToolDeps {
        ctx: &ctx,
        cache: &mut cache,
        emit: &emit,
        side_effected: &mut side,
    };

    let r = execute_tool("play_music", &json!({ "videoId": "vid1" }), &mut deps).await;
    assert_eq!(r["playing"], "T — A");
    assert!(side, "play_music is a mutation");
    match rx.try_recv().unwrap() {
        AiEvent::PlayTracks(songs) => assert_eq!(songs[0].video_id, "vid1"),
        _ => panic!("expected PlayTracks"),
    }
}

#[tokio::test]
async fn stop_streaming_emits_autoplay_off() {
    let ctx = ctx();
    let mut cache = HashMap::new();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let emit = sink(tx);
    let mut side = false;
    let mut deps = ToolDeps {
        ctx: &ctx,
        cache: &mut cache,
        emit: &emit,
        side_effected: &mut side,
    };
    execute_tool("stop_streaming", &json!({}), &mut deps).await;
    assert!(matches!(
        rx.try_recv().unwrap(),
        AiEvent::SetAutoplay(false)
    ));
}

#[tokio::test]
async fn start_streaming_rejects_repeat_before_network_or_events() {
    let mut ctx = ctx();
    ctx.repeat_on = true;
    let mut cache = HashMap::new();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let emit = sink(tx);
    let mut side = false;
    let mut deps = ToolDeps {
        ctx: &ctx,
        cache: &mut cache,
        emit: &emit,
        side_effected: &mut side,
    };

    let result = execute_tool(
        "start_streaming",
        &json!({
            "seed": "must-not-resolve",
            "explore": "wide",
            "avoid_artists": ["Example"]
        }),
        &mut deps,
    )
    .await;

    assert_eq!(result, json!({ "started": false, "error": "repeat_is_on" }));
    assert!(!side, "a rejected tool must not claim a side effect");
    assert!(
        cache.is_empty(),
        "a rejected tool must not resolve/cache tracks"
    );
    assert!(
        rx.try_recv().is_err(),
        "a rejected tool emitted an owner event"
    );
}
