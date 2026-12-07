
use super::*;

fn sink(tx: tokio::sync::mpsc::UnboundedSender<AiEvent>) -> EventSink {
    std::sync::Arc::new(move |event| {
        let _ = tx.send(event);
    })
}

#[test]
fn str_list_arg_trims_drops_blanks_and_non_strings() {
    let args = json!({ "avoid_artists": ["  A  ", "", "B", 7, "  "] });
    assert_eq!(
        str_list_arg(&args, "avoid_artists"),
        vec!["A".to_owned(), "B".to_owned()]
    );
    assert!(str_list_arg(&args, "missing").is_empty());
    assert!(str_list_arg(&json!({ "avoid_artists": "notanarray" }), "avoid_artists").is_empty());
}

#[test]
fn start_streaming_advertises_vibe_shaping_params() {
    let decls = declarations();
    let sr = decls
        .iter()
        .find(|d| d["name"] == "start_streaming")
        .expect("start_streaming declared");
    let props = &sr["parameters"]["properties"];
    assert!(props.get("explore").is_some(), "explore param advertised");
    assert!(
        props.get("avoid_artists").is_some(),
        "avoid_artists param advertised"
    );
    assert_eq!(
        props["explore"]["enum"][0], "tight",
        "explore is a constrained enum"
    );
}

#[test]
fn all_thirteen_tools_declared() {
    let decls = declarations();
    assert_eq!(decls.len(), 13);
    // Every declaration has the required shape.
    for d in &decls {
        assert!(d.get("name").and_then(Value::as_str).is_some());
        assert!(d.get("description").is_some());
        assert_eq!(d["parameters"]["type"], "object");
    }
    let names: Vec<&str> = decls.iter().filter_map(|d| d["name"].as_str()).collect();
    for expected in [
        "search_tracks",
        "play_music",
        "add_to_queue",
        "get_queue",
        "start_streaming",
        "stop_streaming",
        "get_suggestions",
        "get_user_playlists",
        "play_playlist",
        "create_playlist",
        "add_to_playlist",
        "get_track_info",
        "get_user_favorites",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }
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
async fn get_queue_reports_radio_stream_now_playing() {
    let mut ctx = ctx();
    ctx.current_track = Some("Groove Radio — US / MP3 / 128k".to_owned());
    ctx.current_radio_station = ctx.current_track.clone();
    ctx.current_radio_now_playing = Some("Track — Artist".to_owned());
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

    assert_eq!(q["radioStation"], "Groove Radio — US / MP3 / 128k");
    assert_eq!(q["radioNowPlaying"], "Track — Artist");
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
