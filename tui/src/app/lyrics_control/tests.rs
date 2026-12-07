
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::api::Song;
use crate::lyrics::{LyricDelay, LyricLine};
use crate::ui::layout::UiTier;

fn app_with_synced_lyrics(times: &[f64], now: Instant, pos: f64, speed: f64) -> App {
    let mut app = App::new(100);
    app.mode = Mode::Player;
    app.focused = true;
    app.bridges.ui_tier.set(UiTier::Full);
    let song = Song::remote("vid-1", "Song", "Artist", "3:00");
    app.queue.set(vec![song], 0);
    app.prefetch.loaded_video_id = Some("vid-1".to_owned());
    app.playback.paused = false;
    app.playback.speed = speed;
    app.playback.time_pos = Some(pos);
    app.playback.time_pos_at = Some(now);
    app.playback.duration = Some(180.0);
    app.lyrics.visible = true;
    app.lyrics.track = Some(TrackLyrics {
        video_id: Arc::from("vid-1"),
        lines: Arc::from(
            times
                .iter()
                .enumerate()
                .map(|(i, &time)| LyricLine {
                    time,
                    text: format!("line {i}"),
                })
                .collect::<Vec<_>>(),
        ),
    });
    app.refresh_lyrics_active_at(now);
    app
}

#[test]
fn lyrics_deadline_tracks_next_boundary_speed_delay_seek_pause_and_end() {
    let t0 = Instant::now();
    let mut app = app_with_synced_lyrics(&[5.0, 10.0, 10.0, 20.0], t0, 6.0, 1.0);
    assert_eq!(app.lyrics.active_index, Some(0));

    // Next boundary is 10.0s -> 4.0s + 1ms at 1.0x speed.
    let d1 = app
        .next_lyrics_deadline_at(t0)
        .expect("deadline before next line");
    assert_eq!(d1.duration_since(t0), Duration::from_millis(4_001));

    // At 2.0x speed, the same 4.0s playback delta takes 2.0s + 1ms wall time.
    app.playback.speed = 2.0;
    let d2 = app
        .next_lyrics_deadline_at(t0)
        .expect("deadline at 2.0x speed");
    assert_eq!(d2.duration_since(t0), Duration::from_millis(2_001));

    // At 0.5x speed, 4.0s playback delta takes 8.0s + 1ms wall time.
    app.playback.speed = 0.5;
    let d3 = app
        .next_lyrics_deadline_at(t0)
        .expect("deadline at 0.5x speed");
    assert_eq!(d3.duration_since(t0), Duration::from_millis(8_001));
    app.playback.speed = 1.0;

    // Adjusting delay +0.5s delays the 10.0s line to 10.5s -> 4.5s + 1ms.
    app.lyrics.delay = LyricDelay::from_steps(5);
    app.refresh_lyrics_active_at(t0);
    let d_delay = app
        .next_lyrics_deadline_at(t0)
        .expect("deadline after delay shift");
    assert_eq!(d_delay.duration_since(t0), Duration::from_millis(4_501));
    app.lyrics.delay = LyricDelay::ZERO;

    // Seeking onto duplicate timestamp 10.0s advances active_index to the last duplicate (2)
    // and schedules the 20.0s line (10.0s away), never spinning on duplicates.
    app.playback.time_pos = Some(10.0);
    app.playback.time_pos_at = Some(t0);
    app.refresh_lyrics_active_at(t0);
    assert_eq!(app.lyrics.active_index, Some(2));
    let d_dup = app
        .next_lyrics_deadline_at(t0)
        .expect("deadline after duplicate timestamp");
    assert_eq!(d_dup.duration_since(t0), Duration::from_millis(10_001));

    // If time advances past 20.0s before refresh, deadline fires immediately (`Some(now)`).
    let t_late = t0 + Duration::from_secs(11);
    assert_eq!(app.next_lyrics_deadline_at(t_late), Some(t_late));
    assert!(app.lyrics_tick_at(t_late));
    assert_eq!(app.lyrics.active_index, Some(3));

    // Past the final line -> fully parked (`None`).
    assert_eq!(app.next_lyrics_deadline_at(t_late), None);

    // Pausing parks immediately even before the final line.
    app.playback.time_pos = Some(6.0);
    app.playback.time_pos_at = Some(t0);
    app.refresh_lyrics_active_at(t0);
    app.playback.paused = true;
    assert_eq!(app.next_lyrics_deadline_at(t0), None);

    // Resuming re-arms immediately.
    app.playback.paused = false;
    assert!(app.next_lyrics_deadline_at(t0).is_some());

    // Switching track clears lyrics and parks until new lyrics load.
    app.associate_lyrics_with_track("vid-2");
    assert_eq!(app.next_lyrics_deadline_at(t0), None);
}

#[test]
fn lyrics_deadline_parks_when_next_line_exceeds_duration() {
    let t0 = Instant::now();
    let mut app = app_with_synced_lyrics(&[5.0, 250.0], t0, 6.0, 1.0);
    app.playback.duration = Some(180.0);
    assert_eq!(app.next_lyrics_deadline_at(t0), None);
}

#[test]
fn lyrics_deadline_never_rearms_immediately_on_float_rounding_or_duration_clamp() {
    let t0 = Instant::now();
    // `256.2 - 0.3` rounds just below `255.9` while `255.9 + 0.3 == 256.2`, leaving
    // `delta_playback == 0.0`. At the duration clamp the position cannot advance further,
    // so the clock must park instead of spinning on `Some(now)`.
    let mut app = app_with_synced_lyrics(&[5.0, 255.9], t0, 256.2, 1.0);
    app.playback.duration = Some(256.2);
    app.lyrics.delay = LyricDelay::from_steps(3);
    app.refresh_lyrics_active_at(t0);
    assert_eq!(app.next_lyrics_deadline_at(t0), None);

    // Before the duration clamp, the same float-rounding edge sleeps 1 ms so playback
    // advances past the boundary instead of returning an already-due deadline.
    app.playback.duration = Some(300.0);
    assert_eq!(
        app.next_lyrics_deadline_at(t0),
        Some(t0 + Duration::from_millis(1))
    );
}
