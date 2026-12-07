use super::*;

#[tokio::test]
async fn retiring_media_cancels_a_blocked_callback_before_worker_join() {
    let (started_tx, started_rx) = std::sync::mpsc::sync_channel(1);
    let mut media = MediaSession::new_cancellable(
        move |_command, cancellation| {
            started_tx.send(()).expect("announce fake callback");
            while !cancellation.is_cancelled() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Err(crate::util::delivery::DeliveryError::Closed)
        },
        |_| {},
    );
    let sink = Arc::clone(&media.cmd_sink);
    let callback_cancellation = media.callback_cancellation.clone();
    let worker = std::thread::spawn(move || sink(MediaCommand::Next, &callback_cancellation));

    started_rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("fake callback entered");
    media.retire();
    assert_eq!(
        worker.join().expect("join fake SMTC callback"),
        Err(crate::util::delivery::DeliveryError::Closed)
    );
}

#[test]
fn parse_playlist_id_variants() {
    for url in [
        "https://www.youtube.com/playlist?list=PLabcdefgh1234",
        "https://music.youtube.com/playlist?list=PLabcdefgh1234",
        "http://m.youtube.com/playlist?list=PLabcdefgh1234&si=xyz",
    ] {
        assert_eq!(
            parse_youtube_playlist_id(url).as_deref(),
            Some("PLabcdefgh1234"),
            "{url}"
        );
    }
    // A watch URL with a list param means the video, not the playlist.
    assert_eq!(
        parse_youtube_playlist_id(
            "https://www.youtube.com/watch?v=abc12345678&list=PLabcdefgh1234"
        ),
        None
    );
    // Non-YouTube hosts, schemeless strings, and truncated ids are rejected.
    assert_eq!(
        parse_youtube_playlist_id("https://example.com/playlist?list=PLabcdefgh1234"),
        None
    );
    assert_eq!(
        parse_youtube_playlist_id("youtube.com/playlist?list=PLabcdefgh1234"),
        None
    );
    assert_eq!(
        parse_youtube_playlist_id("https://www.youtube.com/playlist?list=PL1"),
        None
    );
}

fn track(key: &str) -> MediaTrack {
    MediaTrack {
        key: key.to_owned(),
        title: format!("title-{key}"),
        artist: "artist".to_owned(),
        album: None,
        duration: Some(180.0),
        is_live: false,
        url: None,
        art_remote_url: None,
        art_file: None,
        art_query: None,
        liked: false,
        disliked: false,
    }
}

fn snap(key: Option<&str>) -> MediaSnapshot {
    MediaSnapshot {
        track: key.map(track),
        status: MediaPlaybackStatus::Playing,
        position: 10.0,
        captured_at: Instant::now(),
        rate: 1.0,
        shuffle: false,
        repeat: Repeat::Off,
        volume: 0.5,
        caps: MediaCaps::default(),
        position_epoch: 1,
    }
}

#[test]
fn track_change_marks_track_artwork_and_position() {
    let a = snap(Some("a"));
    let b = snap(Some("b"));
    let d = diff(&a, &b);
    assert!(d.track && d.artwork && d.position);
    assert!(!d.status && !d.options && !d.caps);
}

#[test]
fn epoch_bump_marks_position_only() {
    let a = snap(Some("a"));
    let mut b = a.clone();
    b.position_epoch += 1;
    let d = diff(&a, &b);
    assert!(d.position);
    assert!(!d.track && !d.status && !d.options);
}

#[test]
fn coalesced_media_changes_preserve_every_intermediate_facet() {
    let mut accumulated = MediaChanges {
        status: true,
        position: true,
        ..MediaChanges::default()
    };
    accumulated.merge(MediaChanges {
        artwork: true,
        options: true,
        ..MediaChanges::default()
    });

    assert!(accumulated.status);
    assert!(accumulated.position);
    assert!(accumulated.artwork);
    assert!(accumulated.options);
    assert!(!accumulated.track);
}

#[test]
fn like_state_marks_feedback() {
    let a = snap(Some("a"));
    let mut b = a.clone();
    b.track.as_mut().unwrap().liked = true;
    let d = diff(&a, &b);
    assert!(d.feedback);
    assert!(!d.track);
}

#[test]
fn position_now_freezes_while_paused() {
    let mut s = snap(Some("a"));
    s.status = MediaPlaybackStatus::Paused;
    s.position = 30.0;
    assert!((s.position_now() - 30.0).abs() < 1e-9);
}

#[test]
fn position_now_clamps_to_duration() {
    let mut s = snap(Some("a"));
    s.position = 500.0; // past the 180s duration
    assert!((s.position_now() - 180.0).abs() < 1e-9);
}
