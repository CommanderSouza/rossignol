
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

/// A snapshot whose art query is a (nonexistent) local file: the artwork actor
/// touches no network, and `art_requested` records the accepted request.
fn art_snapshot(key: &str) -> MediaSnapshot {
    MediaSnapshot {
        track: Some(MediaTrack {
            key: key.to_owned(),
            title: "t".to_owned(),
            artist: "a".to_owned(),
            album: None,
            duration: Some(180.0),
            is_live: false,
            url: None,
            art_remote_url: None,
            art_file: None,
            art_query: Some(artwork::ArtQuery::LocalFile(PathBuf::from(
                "/nonexistent/never-created.mp3",
            ))),
            liked: false,
            disliked: false,
        }),
        status: MediaPlaybackStatus::Paused,
        position: 0.0,
        captured_at: Instant::now(),
        rate: 1.0,
        shuffle: false,
        repeat: Repeat::Off,
        volume: 0.5,
        caps: MediaCaps {
            can_next: false,
            can_previous: false,
            can_seek: true,
            can_play: true,
            can_pause: true,
        },
        position_epoch: 0,
    }
}

#[tokio::test]
async fn failed_session_still_requests_artwork() {
    let mut media = MediaSession::new_cancellable(
        |_command, _cancellation| Ok(crate::util::delivery::DeliveryReceipt::Enqueued),
        |_| {},
    );
    media.failed = true;
    media.publish(art_snapshot("vid-failed"));
    assert_eq!(
        media.art_requested.as_deref(),
        Some("vid-failed"),
        "the platform gate must not stop artwork requests"
    );
    assert!(media.backend.is_none(), "no platform session when failed");
}

#[tokio::test]
async fn retiring_backend_defers_without_latching_the_fresh_generation() {
    let mut media = MediaSession::new_cancellable(
        |_command, _cancellation| Ok(crate::util::delivery::DeliveryReceipt::Enqueued),
        |_| {},
    );
    media.activated = true;
    media.defer_backend_init_retry();

    assert!(!media.failed);
    assert!(!media.activated);
    assert!(!media.callback_cancellation.is_cancelled());
    assert!(media.backend_retry_after.is_some());
    assert!(!media.publish_due());
    media.backend_retry_after = Some(Instant::now());
    assert!(media.publish_due());
    assert!(media.publish_deadline().is_some());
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

#[test]
fn concatenated_urls_are_not_ids() {
    // Two URLs pasted back to back: the id run ends at the second URL's `:` — a
    // mangled paste, not an id. (Regression: this used to yield "-UfI1X-MSighttps".)
    assert_eq!(
        parse_youtube_video_id(
            "https://youtu.be/-UfI1X-MSighttps://www.youtube.com/watch?v=dQw4w9WgXcQ"
        ),
        None
    );
    assert_eq!(
        parse_youtube_video_id(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQhttps://youtu.be/-UfI1X-MSig"
        ),
        None
    );
    assert_eq!(
        parse_youtube_playlist_id(
            "https://www.youtube.com/playlist?list=PLabcdefgh1234https://youtu.be/x"
        ),
        None
    );
    // Legitimate boundaries still parse: query params, fragments, trailing slashes.
    assert_eq!(
        parse_youtube_video_id("https://youtu.be/dQw4w9WgXcQ#t=10").as_deref(),
        Some("dQw4w9WgXcQ")
    );
    assert_eq!(
        parse_youtube_video_id("https://youtu.be/dQw4w9WgXcQ/").as_deref(),
        Some("dQw4w9WgXcQ")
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
fn identical_snapshots_produce_no_changes() {
    let a = snap(Some("a"));
    let mut b = a.clone();
    // Progress alone (position value + capture time) is not a change.
    b.position = 42.0;
    b.captured_at = Instant::now();
    assert_eq!(diff(&a, &b), MediaChanges::default());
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
fn duration_correction_rebuilds_metadata_without_announcing_a_seek() {
    let a = snap(Some("a"));
    let mut b = a.clone();
    b.track.as_mut().unwrap().duration = Some(42.0);
    let changes = diff(&a, &b);
    assert!(changes.track);
    assert!(!changes.position);
}

#[tokio::test]
async fn noisy_duration_is_coalesced_without_delaying_playback_controls() {
    let mut media = MediaSession::new(|_| unreachable!(), |_| {});
    let now = Instant::now();
    let first = snap(Some("a"));
    let initial_duration = first.track.as_ref().unwrap().duration;
    media.remember_published(first.clone(), now);

    let mut update = first.clone();
    update.track.as_mut().unwrap().duration = Some(245.0);
    update.status = MediaPlaybackStatus::Paused;
    media.coalesce_duration(&mut update, now + Duration::from_millis(33));
    assert_eq!(update.track.as_ref().unwrap().duration, initial_duration);
    assert_eq!(
        diff(&first, &update),
        MediaChanges {
            status: true,
            ..MediaChanges::default()
        }
    );
    let deadline = now + MEDIA_DURATION_UPDATE_INTERVAL;
    assert_eq!(media.publish_deadline(), Some(deadline));
    media.remember_published(update.clone(), now + Duration::from_millis(33));

    update.track.as_mut().unwrap().duration = Some(260.0);
    media.coalesce_duration(&mut update, deadline);
    assert_eq!(update.track.as_ref().unwrap().duration, Some(260.0));
    assert_eq!(media.publish_deadline(), None);
    media.remember_published(update, deadline);

    let replacement = snap(Some("b"));
    let mut next = replacement.clone();
    media.coalesce_duration(&mut next, deadline);
    assert_eq!(
        next.track.unwrap().duration,
        replacement.track.unwrap().duration
    );
    assert_eq!(media.publish_deadline(), None);
}

#[test]
fn delivery_clock_copies_core_epoch_without_bumping_again() {
    let mut delivered = snap(Some("a"));
    delivered.copy_delivery_clock_from_core(7);
    assert_eq!(delivered.position_epoch, 7);
}

#[test]
fn artwork_arrival_marks_artwork_only() {
    let a = snap(Some("a"));
    let mut b = a.clone();
    b.track.as_mut().unwrap().art_file = Some(std::path::PathBuf::from("/tmp/x.jpg"));
    let d = diff(&a, &b);
    assert!(d.artwork);
    assert!(!d.track && !d.position);
}

#[test]
fn status_and_options_flag_independently() {
    let a = snap(Some("a"));
    let mut b = a.clone();
    b.status = MediaPlaybackStatus::Paused;
    b.volume = 0.8;
    b.shuffle = true;
    let d = diff(&a, &b);
    assert!(d.status && d.options);
    assert!(!d.track && !d.position);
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
fn queue_end_marks_track_change() {
    let a = snap(Some("a"));
    let b = snap(None);
    assert!(diff(&a, &b).track);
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

#[tokio::test]
async fn scalar_rebase_updates_retained_clock_without_rebuilding_metadata() {
    let mut session = MediaSession::new(
        |_| Ok(crate::util::delivery::DeliveryReceipt::Enqueued),
        |_| {},
    );
    session.activated = true;
    session.last = Some(snap(Some("same-track")));
    let track_before = session.last.as_ref().unwrap().track.clone();
    let captured_at = Instant::now();

    assert!(!session.rebase_position(47.5, captured_at));

    let retained = session.last.as_ref().unwrap();
    assert_eq!(retained.position, 47.5);
    assert_eq!(retained.captured_at, captured_at);
    assert_eq!(retained.track, track_before);
    assert_eq!(retained.position_epoch, 1);
}

#[tokio::test]
async fn first_progress_requests_lazy_platform_activation_snapshot() {
    let mut session = MediaSession::new(
        |_| Ok(crate::util::delivery::DeliveryReceipt::Enqueued),
        |_| {},
    );
    assert!(session.rebase_position(1.0, Instant::now()));
}
