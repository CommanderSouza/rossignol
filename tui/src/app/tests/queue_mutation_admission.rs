use super::*;

fn ordered_ids(queue: &crate::queue::Queue) -> Vec<String> {
    queue
        .ordered()
        .into_iter()
        .map(|song| song.video_id.clone())
        .collect()
}

fn history_count(app: &App, video_id: &str) -> usize {
    app.library
        .history
        .iter()
        .filter(|song| song.video_id == video_id)
        .count()
}

#[test]
fn play_now_busy_and_closed_leave_state_retryable_and_commit_once() {
    use crate::util::delivery::DeliveryError;

    for error in [DeliveryError::Busy, DeliveryError::Closed] {
        let mut app = app_playing(3, 0);
        app.mode = Mode::Search;
        app.status.kind = StatusKind::Info;
        app.status.text = "keep until admission".to_owned();
        let before_order = ordered_ids(&app.queue);
        let before_rev = app.queue.rev();
        let before_epoch = app.playback.position_epoch;
        let before_history = app.library.history.len();
        let inserted = Song::remote("retry000001", "Retry", "Artist", "3:00");

        let cmds = app.play_now_many(vec![inserted.clone()]);

        assert_loads_video(&cmds, &inserted.video_id);
        assert_eq!(ordered_ids(&app.queue), before_order);
        assert_eq!(app.queue.rev(), before_rev);
        assert_eq!(app.mode, Mode::Search);
        assert_eq!(app.status.text, "keep until admission");
        assert_eq!(app.playback.position_epoch, before_epoch);
        assert_eq!(app.library.history.len(), before_history);

        assert!(reject_player_transition(&mut app, cmds, error).is_empty());
        assert_eq!(ordered_ids(&app.queue), before_order);
        assert_eq!(app.queue.rev(), before_rev);
        assert_eq!(app.mode, Mode::Search);
        assert_eq!(app.playback.position_epoch, before_epoch);
        assert_eq!(app.library.history.len(), before_history);

        let mut retry = app.play_now_many(vec![inserted.clone()]);
        assert_loads_video(&retry, &inserted.video_id);
        assert_eq!(ordered_ids(&app.queue), before_order);
        admit_player_transition(&mut app, &mut retry);

        assert_eq!(current(&app), inserted.video_id);
        assert_eq!(app.queue.len(), 4, "the rejected attempt was not inserted");
        assert_ne!(app.queue.rev(), before_rev);
        assert_eq!(app.mode, Mode::Player);
        assert!(app.status.text.is_empty());
        assert_eq!(app.playback.position_epoch, before_epoch + 1);
        assert_eq!(app.library.history.len(), before_history + 1);
        assert_eq!(history_count(&app, "retry000001"), 1);
    }
}

#[test]
fn idle_enqueue_busy_and_closed_leave_append_retryable_and_commit_once() {
    use crate::util::delivery::DeliveryError;

    for error in [DeliveryError::Busy, DeliveryError::Closed] {
        let mut app = App::new(100);
        app.queue.set(songs(2), 0);
        app.mode = Mode::Library;
        app.status.text = "idle".to_owned();
        let before_order = ordered_ids(&app.queue);
        let before_rev = app.queue.rev();
        let before_epoch = app.playback.position_epoch;
        let appended = Song::remote("idle0000001", "Idle", "Artist", "3:00");

        let cmds = app.enqueue_many(vec![appended.clone()]);

        assert_loads_video(&cmds, &appended.video_id);
        assert_eq!(ordered_ids(&app.queue), before_order);
        assert_eq!(app.queue.rev(), before_rev);
        assert_eq!(app.mode, Mode::Library);
        assert_eq!(app.status.text, "idle");
        assert_eq!(app.playback.position_epoch, before_epoch);

        assert!(reject_player_transition(&mut app, cmds, error).is_empty());
        assert_eq!(ordered_ids(&app.queue), before_order);
        assert_eq!(app.queue.rev(), before_rev);
        assert_eq!(app.mode, Mode::Library);

        let mut retry = app.enqueue_many(vec![appended.clone()]);
        assert_eq!(ordered_ids(&app.queue), before_order);
        admit_player_transition(&mut app, &mut retry);

        assert_eq!(current(&app), appended.video_id);
        assert_eq!(app.queue.len(), 3, "the rejected append was not retained");
        assert_ne!(app.queue.rev(), before_rev);
        assert_eq!(app.mode, Mode::Player);
        assert_eq!(app.playback.position_epoch, before_epoch + 1);
        assert_eq!(history_count(&app, "idle0000001"), 1);
    }
}

#[test]
fn current_range_busy_and_closed_preserve_queue_popup_and_playback_until_retry() {
    use crate::util::delivery::DeliveryError;

    for error in [DeliveryError::Busy, DeliveryError::Closed] {
        let mut app = app_playing(5, 1);
        app.open_queue_popup();
        app.queue_popup.anchor = 1;
        app.queue_popup.cursor = 3;
        app.art.video_id = Some("art-id1".to_owned());
        app.lyrics.track = Some(TrackLyrics {
            video_id: "id1".into(),
            lines: Vec::new().into(),
        });
        let before_ids = ordered_ids(&app.queue);
        let before_rev = app.queue.rev();
        let before_bumps = app.queue.revision_bumps();
        let before_epoch = app.playback.position_epoch;
        let before_loaded = app.prefetch.loaded_video_id.clone();
        let before_history = app.library.history.len();

        let cmds = app.remove_queue_range(1, 3);

        assert_loads_video(&cmds, "id4");
        assert_eq!(ordered_ids(&app.queue), before_ids);
        assert_eq!(app.queue.rev(), before_rev);
        assert_eq!(app.queue.revision_bumps(), before_bumps);
        assert_eq!((app.queue_popup.cursor, app.queue_popup.anchor), (3, 1));
        assert_eq!(app.prefetch.loaded_video_id, before_loaded);
        assert_eq!(app.playback.position_epoch, before_epoch);
        assert_eq!(app.art.video_id.as_deref(), Some("art-id1"));
        assert_eq!(
            app.lyrics
                .track
                .as_ref()
                .map(|lyrics| lyrics.video_id.as_ref()),
            Some("id1")
        );

        assert!(reject_player_transition(&mut app, cmds, error).is_empty());
        assert_eq!(ordered_ids(&app.queue), before_ids);
        assert_eq!(app.queue.rev(), before_rev);
        assert_eq!(app.queue.revision_bumps(), before_bumps);
        assert_eq!((app.queue_popup.cursor, app.queue_popup.anchor), (3, 1));
        assert_eq!(app.prefetch.loaded_video_id, before_loaded);
        assert_eq!(app.playback.position_epoch, before_epoch);
        assert_eq!(app.library.history.len(), before_history);
        assert_eq!(app.art.video_id.as_deref(), Some("art-id1"));

        let mut retry = app.remove_queue_range(1, 3);
        admit_player_transition(&mut app, &mut retry);
        assert_eq!(ordered_ids(&app.queue), vec!["id0", "id4"]);
        assert_eq!(current(&app), "id4");
        assert_eq!(app.queue.revision_bumps(), before_bumps + 1);
        assert_eq!((app.queue_popup.cursor, app.queue_popup.anchor), (1, 1));
        assert!(app.queue_popup.open);
        assert_eq!(app.playback.position_epoch, before_epoch + 1);
        assert_eq!(app.prefetch.loaded_video_id.as_deref(), Some("id4"));
    }
}

#[test]
fn full_queue_delete_waits_for_stop_admission_and_commits_once() {
    let mut app = app_playing(3, 1);
    app.open_queue_popup();
    app.queue_popup.anchor = 0;
    app.queue_popup.cursor = 2;
    let before_bumps = app.queue.revision_bumps();
    let before_epoch = app.playback.position_epoch;

    let mut cmds = app.remove_queue_range(0, usize::MAX);

    assert!(has_stop(&cmds));
    assert_eq!(app.queue.len(), 3);
    assert!(app.queue_popup.open);
    assert_eq!(app.playback.position_epoch, before_epoch);
    admit_player_transition(&mut app, &mut cmds);
    assert!(app.queue.is_empty());
    assert_eq!(app.queue.revision_bumps(), before_bumps + 1);
    assert!(!app.queue_popup.open);
    assert_eq!((app.queue_popup.cursor, app.queue_popup.anchor), (0, 0));
    assert!(app.playback.paused);
    assert!(app.prefetch.loaded_video_id.is_none());
    assert_eq!(app.playback.position_epoch, before_epoch + 1);
}
