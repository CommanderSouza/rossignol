use super::*;

#[test]
fn ai_submit_without_key_shows_onboarding_error() {
    let mut app = app_playing(1, 0); // ai_available defaults to false
    app.update(Msg::Key(key(KeyCode::Char('g'))));
    for c in "play jazz".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(ask_ai(&cmds).is_none(), "no AskAi without a key");
    assert!(!app.ai.thinking);
    // Transcript holds the user prompt plus an error line.
    let error = app.ai.messages.last().unwrap();
    assert_eq!(error.role, AiRole::Error);
    assert_eq!(
        error.text,
        "Enable DJAI in Settings → DJAI to ask for music."
    );
    assert!(
        app.ai
            .messages
            .iter()
            .any(|m| m.role == AiRole::User && m.text == "play jazz")
    );
}

#[test]
fn ai_submit_with_key_emits_ask_and_sets_thinking() {
    let mut app = app_playing(1, 0);
    app.ai.available = true;
    app.update(Msg::Key(key(KeyCode::Char('g'))));
    for c in "play lofi".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert_eq!(ask_ai(&cmds), Some("play lofi"));
    assert!(app.ai.thinking);
    assert!(app.ai.input.is_empty());
    // A second submit while thinking is ignored (no duplicate request).
    for c in "more".chars() {
        app.update(Msg::Key(key(KeyCode::Char(c))));
    }
    let cmds = app.update(Msg::Key(key(KeyCode::Enter)));
    assert!(ask_ai(&cmds).is_none());
}

#[test]
fn ai_play_tracks_on_empty_queue_starts_playback() {
    let mut app = App::new(100);
    assert!(app.queue.is_empty());
    let mut cmds = app.update(AiMsg::PlayTracks(songs(3)));
    assert!(
        app.queue.is_empty(),
        "preparation must not replace the queue"
    );
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(current(&app), "id0");
    assert_loads_video(&cmds, "id0");
}

#[test]
fn ai_play_tracks_busy_preserves_the_live_queue_until_retry_is_admitted() {
    let mut app = app_playing(2, 0);
    app.mode = Mode::Ai;
    app.status.kind = StatusKind::Info;
    app.status.text = "existing status".to_owned();
    let before = serde_json::to_value(app.queue.snapshot()).unwrap();
    let before_rev = app.queue.rev();

    let cmds = app.update(AiMsg::PlayTracks(songs(3)));
    assert_eq!(serde_json::to_value(app.queue.snapshot()).unwrap(), before);
    assert_eq!(app.queue.rev(), before_rev);
    assert_eq!(app.mode, Mode::Ai);
    assert_eq!(app.status.kind, StatusKind::Info);
    assert_eq!(app.status.text, "existing status");

    assert!(
        reject_player_transition(&mut app, cmds, crate::util::delivery::DeliveryError::Busy,)
            .is_empty()
    );
    assert_eq!(serde_json::to_value(app.queue.snapshot()).unwrap(), before);
    assert_eq!(app.queue.rev(), before_rev);
    assert_eq!(app.mode, Mode::Ai);
    assert_eq!(app.status.kind, StatusKind::Error);
    assert!(!app.status.text.is_empty());

    let mut retry = app.update(AiMsg::PlayTracks(songs(3)));
    admit_player_transition(&mut app, &mut retry);
    assert_eq!(current(&app), "id0");
    assert_ne!(app.queue.rev(), before_rev);
    assert_eq!(app.mode, Mode::Ai);
}

#[test]
fn ai_enqueue_reports_count_and_extends() {
    let mut app = app_playing(2, 0); // queue has id0, id1
    app.update(AiMsg::Enqueue(songs(3)));
    assert_eq!(app.queue.len(), 5);
    assert!(app.status.text.contains("Queued"));
}

#[test]
fn ai_error_clears_thinking() {
    let mut app = app_playing(1, 0);
    app.ai.thinking = true;
    app.update(AiMsg::Error("boom".to_owned()));
    assert!(!app.ai.thinking);
    assert_eq!(app.ai.messages.last().unwrap().role, AiRole::Error);
}

#[test]
fn autoplay_extends_when_queue_runs_low() {
    let mut app = app_playing(2, 0); // remaining = 1 (<= threshold)
    app.ai.available = true;
    app.autoplay_streaming = true;
    // A manual next advances and should fetch the candidate pool first (both DJAI and non-DJAI
    // paths share one pool; the DJAI reranks it once it returns).
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));
    admit_player_transition(&mut app, &mut cmds);
    assert!(
        streaming_fallback(&cmds).is_some(),
        "autoplay should fetch a candidate pool"
    );
    assert!(
        ask_ai(&cmds).is_none(),
        "no free-form DJAI streaming prompt anymore"
    );
    assert!(app.streaming.pending);
    assert!(
        !app.ai.thinking,
        "the rerank only starts once the pool returns"
    );
    // The cooldown / in-flight guard blocks an immediate second request.
    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));
    admit_player_transition(&mut app, &mut cmds);
    assert!(streaming_fallback(&cmds).is_none());
}

#[test]
fn smart_gate_skips_the_ai_call_and_enqueues_the_local_pick() {
    let mut app = app_playing(1, 0); // current id0, remaining 0 → a refill is due
    app.ai.available = true;
    app.autoplay_streaming = true;
    // smart_gate is on by default; a negative ambiguity gap forces the score-gap branch to read
    // as confident, so this test isolates the gated local path.
    app.config.streaming.ai.smart_gate = true;
    app.config.streaming.ai.ambiguity_gap = -1.0;
    app.streaming.pending = true;
    app.streaming.pending_pool_request_id = Some(1);

    let before = app.queue.len();
    let src = CandidateSource::YtdlpStreaming;
    let cmds = app.update(StreamingMsg::Results {
        request_id: 1,
        seed_video_id: "id0".to_owned(),
        candidates: vec![
            (Song::remote("cand1", "Track One", "band one", "3:00"), src),
            (Song::remote("cand2", "Track Two", "band two", "3:10"), src),
            (
                Song::remote("cand3", "Track Three", "band three", "3:20"),
                src,
            ),
        ],
    });

    assert!(
        ai_rerank(&cmds).is_none(),
        "gated: no DJAI rerank command spent"
    );
    assert!(
        !app.ai.thinking,
        "gated path never marks the assistant as thinking"
    );
    assert!(
        app.streaming.pending_rerank.is_none(),
        "gated path stashes nothing to validate"
    );
    assert!(
        app.queue.len() > before,
        "gated refill enqueues the local pick directly"
    );
}

#[test]
fn ai_set_station_profile_applies_mode_and_avoids_artists() {
    let mut app = app_playing(1, 0); // current id0

    let cmds = app.update(AiMsg::SetStationProfile {
        query: "rainy day".to_owned(),
        explore: Some("tight".to_owned()),
        avoid_artists: vec!["Nickelback".to_owned()],
    });

    // The explore level drives the live engine mode, and the profile is stashed for persistence.
    assert_eq!(
        app.config.streaming.mode,
        crate::streaming::StreamingMode::Focused
    );
    assert_eq!(
        app.station.active.as_ref().expect("station stashed").query,
        "rainy day"
    );
    // Both the station and the (now-mode-changed) config are persisted.
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::StationProfile)))
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Config(_))))
    );

    // The avoided artist flows into the station state every refill reads.
    let st = app.build_station_state("id0");
    let want = crate::signals::normalize_artist("Nickelback");
    assert!(
        st.banned_artist_keys.contains(&want),
        "avoided artist is banned in refills"
    );
}

#[test]
fn station_patch_folds_feedback_into_avoid_list_and_clears_inflight() {
    let mut app = app_playing(1, 0);
    app.station.active = Some(crate::station::StationProfile::from_intent(
        "late night",
        Some("wide"),
        &[],
    ));
    app.streaming.feedback_in_flight = true;

    let cmds = app.update(AiMsg::StationPatch {
        down_artists: vec!["Nickelback".to_owned()],
        boost_artists: vec![],
    });

    // The in-flight guard always clears so the next streak can fire again.
    assert!(
        !app.streaming.feedback_in_flight,
        "in-flight guard cleared on patch"
    );
    // The down-voted artist is now avoided in every refill, and the change is persisted.
    let want = crate::signals::normalize_artist("Nickelback");
    assert!(
        app.station
            .active
            .as_ref()
            .unwrap()
            .avoid_artist_keys
            .contains(&want)
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::StationProfile)))
    );
}

#[test]
fn streaming_ai_picks_enqueue_validated_ids_and_top_up_from_local() {
    let mut app = app_playing(2, 0); // queue id0 (current), id1
    app.ai.available = true;
    app.autoplay_streaming = true;
    app.ai.thinking = true;
    app.streaming.pending_rerank = Some(PendingRerank {
        request_id: 1,
        seed_video_id: "id0".to_owned(),
        mode: crate::streaming::StreamingMode::Balanced,
        shortlist: vec![
            Song::remote("s1", "S1", "a", "3:00"),
            Song::remote("s2", "S2", "b", "3:00"),
        ],
        local_pick: vec![
            Song::remote("s2", "S2", "b", "3:00"),
            Song::remote("s1", "S1", "a", "3:00"),
        ],
        cid_map: vec![
            crate::streaming::PackedCand {
                cid: "c1".to_owned(),
                video_id: "s1".to_owned(),
            },
            crate::streaming::PackedCand {
                cid: "c2".to_owned(),
                video_id: "s2".to_owned(),
            },
        ],
        cache_key: 0,
    });

    // DJAI picks one valid cid + one hallucinated cid (dropped); the gap tops up from local.
    app.update(StreamingMsg::AiPicks {
        request_id: 1,
        seed_video_id: "id0".to_owned(),
        picks: vec![
            AiPick {
                cid: "c1".to_owned(),
                role: Some("core".to_owned()),
                reasons: vec!["u".to_owned()],
            },
            AiPick {
                cid: "HALLUCINATED".to_owned(),
                role: None,
                reasons: vec![],
            },
        ],
        conf: Some(0.8),
    });

    assert!(!app.ai.thinking, "rerank finished");
    assert!(app.streaming.pending_rerank.is_none(), "pending consumed");
    assert!(app.queue.contains_video_id("s1"), "valid DJAI id enqueued");
    assert!(
        app.queue.contains_video_id("s2"),
        "topped up from local pick"
    );
    assert!(
        !app.queue.contains_video_id("HALLUCINATED"),
        "hallucinated id dropped"
    );
}

#[test]
fn streaming_ai_picks_require_the_exact_same_seed_generation() {
    let mut app = app_playing(2, 0);
    app.ai.available = true;
    app.autoplay_streaming = true;
    app.ai.thinking = true;
    app.streaming.pending_rerank = Some(PendingRerank {
        request_id: 2,
        seed_video_id: "current-seed".to_owned(),
        mode: crate::streaming::StreamingMode::Balanced,
        shortlist: vec![Song::remote("s1", "S1", "a", "3:00")],
        local_pick: vec![Song::remote("s1", "S1", "a", "3:00")],
        cid_map: vec![crate::streaming::PackedCand {
            cid: "c1".to_owned(),
            video_id: "s1".to_owned(),
        }],
        cache_key: 0,
    });

    // An older result for the same seed must not consume the newer in-flight rerank.
    app.update(StreamingMsg::AiPicks {
        request_id: 1,
        seed_video_id: "current-seed".to_owned(),
        picks: vec![AiPick {
            cid: "c1".to_owned(),
            role: None,
            reasons: vec![],
        }],
        conf: None,
    });
    assert!(
        app.streaming.pending_rerank.is_some(),
        "stale result leaves the current rerank intact"
    );
    assert!(
        app.ai.thinking,
        "stale result leaves the current spinner intact"
    );
    app.update(AiMsg::Thinking(false));
    assert!(
        app.ai.thinking,
        "a canceled generation's trailing telemetry cannot hide the current spinner"
    );
    assert!(!app.queue.contains_video_id("s1"));
}

#[test]
fn why_djai_records_final_rerank_per_track_and_targets_the_queue_selection() {
    let mut app = app_playing(2, 0); // queue id0 (current), id1
    app.ai.available = true;
    app.autoplay_streaming = true;
    app.ai.thinking = true;
    app.streaming.pending_rerank = Some(PendingRerank {
        request_id: 1,
        seed_video_id: "id0".to_owned(),
        mode: crate::streaming::StreamingMode::Balanced,
        shortlist: vec![
            Song::remote("s1", "First Song", "Artist One", "3:00"),
            Song::remote("s2", "Second Song", "Artist Two", "3:00"),
        ],
        local_pick: vec![Song::remote("s2", "Second Song", "Artist Two", "3:00")],
        cid_map: vec![
            crate::streaming::PackedCand {
                cid: "c1".to_owned(),
                video_id: "s1".to_owned(),
            },
            crate::streaming::PackedCand {
                cid: "c2".to_owned(),
                video_id: "s2".to_owned(),
            },
        ],
        cache_key: 0,
    });

    app.update(StreamingMsg::AiPicks {
        request_id: 1,
        seed_video_id: "id0".to_owned(),
        picks: vec![
            AiPick {
                cid: "c1".to_owned(),
                role: Some("bridge".to_owned()),
                reasons: vec!["tr".to_owned(), "u".to_owned()],
            },
            AiPick {
                cid: "c2".to_owned(),
                role: Some("core".to_owned()),
                reasons: vec!["co".to_owned()],
            },
        ],
        conf: Some(0.75),
    });

    let first = app.why_djai_for("s1").expect("final first pick recorded");
    assert_eq!(first.slot, "bridge");
    assert_eq!(first.reasons, ["tr", "u"]);
    assert_eq!(
        first
            .confidence
            .as_ref()
            .and_then(serde_json::Number::as_f64),
        Some(0.75)
    );
    let second = app.why_djai_for("s2").expect("final second pick recorded");
    assert_eq!(second.slot, "core");

    // With Queue open, `w` targets its selected row rather than the current track.
    app.open_queue_popup();
    app.queue_popup.cursor = app
        .queue
        .ordered_iter()
        .position(|song| song.video_id == "s1")
        .expect("s1 is queued");
    app.update(Msg::Key(key(KeyCode::Char('w'))));
    assert_eq!(
        app.overlays.why_djai_video_id.as_deref(),
        Some("s1"),
        "w opens the selected row's card"
    );
    app.update(Msg::Key(key(KeyCode::Char('w'))));
    assert!(
        app.overlays.why_djai_video_id.is_none(),
        "w again dismisses it"
    );
}

#[test]
fn autoplay_uses_streaming_fallback_without_ai_key() {
    let mut app = app_playing(2, 0); // remaining = 1 (<= threshold)
    app.autoplay_streaming = true;

    let mut cmds = app.update(Msg::Key(key(KeyCode::Char('.'))));
    admit_player_transition(&mut app, &mut cmds);
    assert!(
        ask_ai(&cmds).is_none(),
        "no Gemini request without an API key"
    );
    let (seed, seed_video_id, exclude_ids) =
        streaming_fallback(&cmds).expect("a fallback streaming command");
    assert_eq!(seed_video_id, "id1");
    assert!(seed.contains("t1"));
    assert!(exclude_ids.iter().any(|id| id == "id0"));
    assert!(exclude_ids.iter().any(|id| id == "id1"));
    assert!(app.streaming.pending);

    let cmds = app.maybe_autoplay_extend();
    assert!(
        streaming_fallback(&cmds).is_none(),
        "pending fallback blocks duplicate requests"
    );
}

#[test]
fn streaming_mode_change_cancels_every_refill_stage() {
    let mut app = app_playing(1, 0);
    app.set_autoplay_streaming(true);
    let _ = app.force_autoplay_extend();
    app.ai.thinking = true;
    app.streaming.pending_rerank = Some(PendingRerank {
        request_id: 1,
        seed_video_id: "id0".to_owned(),
        mode: crate::streaming::StreamingMode::Balanced,
        shortlist: Vec::new(),
        local_pick: Vec::new(),
        cid_map: Vec::new(),
        cache_key: 0,
    });

    app.select_streaming_mode(crate::streaming::StreamingMode::Discovery);

    assert!(!app.streaming.pending);
    assert!(app.streaming.pending_pool_request_id.is_none());
    assert!(app.streaming.pending_rerank.is_none());
    assert!(app.streaming.pending_why_djai.is_none());
    assert!(app.streaming.pending_queue_revision.is_none());
    assert!(!app.ai.thinking);
}

#[test]
fn streaming_results_run_through_local_engine_and_clear_pending() {
    fastrand::seed(7);
    let mut app = app_playing(2, 0);
    app.autoplay_streaming = true;
    app.streaming.pending = true;
    app.streaming.pending_pool_request_id = Some(1);

    // The local engine excludes the seed (id0) and the already-queued track (id1), dedups
    // the repeated id2, and ranks the rest. Distinct artists + normal durations keep the
    // two survivors out of the artist-cooldown / duration hard filters, so both enqueue.
    let src = CandidateSource::YtdlpStreaming;
    app.update(StreamingMsg::Results {
        request_id: 1,
        seed_video_id: "id0".to_owned(),
        candidates: vec![
            (Song::remote("id0", "current", "a", "3:00"), src), // == seed, dropped
            (Song::remote("id2", "New Song", "c", "3:00"), src), // kept
            (Song::remote("id2", "New Song", "c", "3:00"), src), // canonical duplicate, deduped
            (Song::remote("id1", "queued", "b", "3:00"), src),  // already queued, dropped
            (Song::remote("id3", "Another", "d", "3:00"), src), // kept
        ],
    });

    assert!(!app.streaming.pending, "results clear the in-flight guard");
    assert_eq!(
        app.queue.len(),
        4,
        "two new tracks added to the queue of two"
    );
    assert!(app.queue.contains_video_id("id2"));
    assert!(app.queue.contains_video_id("id3"));
    assert!(app.status.text.contains("Queued 2"));
}

#[test]
fn streaming_error_uses_circuit_breaker() {
    let mut app = app_playing(1, 0);
    app.autoplay_streaming = true;

    for _ in 0..AUTOPLAY_MAX_FAILURES {
        app.streaming.pending = true;
        app.streaming.pending_pool_request_id = Some(1);
        app.update(StreamingMsg::Error {
            request_id: 1,
            seed_video_id: "id0".to_owned(),
            error: "yt-dlp failed".to_owned(),
        });
    }

    assert!(!app.streaming.pending);
    assert!(!app.autoplay_streaming);
    assert!(app.status.text.contains("Autoplay stopped"));
}

#[test]
fn ai_create_and_play_playlist_roundtrip() {
    let mut app = App::new(100);
    let cmds = app.update(AiMsg::CreatePlaylist("Focus".to_owned()));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Playlists)))
    );
    let cmds = app.update(AiMsg::AddToPlaylist {
        playlist: "Focus".to_owned(),
        songs: songs(2),
    });
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Cmd::Persist(PersistCmd::Playlists)))
    );
    assert_eq!(app.playlists.find("Focus").unwrap().songs.len(), 2);
    let mut cmds = app.update(AiMsg::PlayPlaylist("Focus".to_owned()));
    assert!(
        app.queue.is_empty(),
        "preparation must not replace the queue"
    );
    admit_player_transition(&mut app, &mut cmds);
    assert_eq!(current(&app), "id0");
    assert_loads_video(&cmds, "id0");
}
