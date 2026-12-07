//! OS media-session command application + snapshot production.
//!
//! Inbound: maps a [`MediaCommand`] (media keys, Now Playing / SMTC / MPRIS surfaces)
//! onto the **same** reducer paths a keypress uses, so OS controls work regardless of
//! the TUI's input mode. Commands the current
//! state can't honor (Next at the queue end, seek on a live stream) are ignored
//! quietly, since the OS button state was already reported as disabled.
//!
//! Outbound: [`App::media_snapshot`] is the single translation from app state to the
//! platform-independent [`MediaSnapshot`] the adapters publish to the OS.

use std::hash::{Hash, Hasher};
use std::time::Instant;

use super::*;
use crate::media::{
    MediaCaps, MediaCommand, MediaPlaybackStatus, MediaSnapshot, MediaTrack, parse_youtube_video_id,
};
use crate::streaming::candidate::parse_duration_secs;

/// Reducer projection paired with the Stop player batch. None of the playback, loaded-track, or
/// video-latch state is changed until the runtime accepts the complete batch.
#[derive(Clone)]
pub struct PlaybackStopPlan {
    expected_queue_rev: u64,
    expected_cursor: usize,
    expected_video_id: Option<String>,
    expected_loaded_video_id: Option<String>,
}

impl App {
    pub fn media_fingerprint(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let current = self.queue.current();
        current.map(|song| song.video_id.as_str()).hash(&mut h);
        self.playback.paused.hash(&mut h);
        self.playback.speed.to_bits().hash(&mut h);
        self.playback.volume.hash(&mut h);
        self.playback.position_epoch.hash(&mut h);
        self.queue.shuffle.hash(&mut h);
        match self.queue.repeat {
            crate::queue::Repeat::Off => 0u8,
            crate::queue::Repeat::All => 1,
            crate::queue::Repeat::One => 2,
        }
        .hash(&mut h);
        self.queue.len().hash(&mut h);
        self.queue.position().hash(&mut h);
        self.queue
            .peek_next()
            .map(|song| song.video_id.as_str())
            .hash(&mut h);
        self.media_can_seek().hash(&mut h);
        self.playback.duration.map(f64::to_bits).hash(&mut h);

        if let Some(song) = current {
            let is_live = song.is_radio_station();
            is_live.hash(&mut h);
            self.display_title(song).as_ref().hash(&mut h);
            self.display_artist(song).as_ref().hash(&mut h);
            if is_live {
                if let Some(now) = &self.playback.stream_now_playing {
                    now.title.as_deref().hash(&mut h);
                    now.artist.as_deref().hash(&mut h);
                    now.raw.hash(&mut h);
                }
            } else {
                song.album.as_deref().hash(&mut h);
                song.duration.hash(&mut h);
            }
            song.youtube_id().hash(&mut h);
            song.local_path.hash(&mut h);
            if song.local_path.is_some() && song.youtube_id().is_none() {
                self.library.rev.hash(&mut h);
                self.library_ui.downloaded_rev.hash(&mut h);
                self.library.favorites.len().hash(&mut h);
                self.library.history.len().hash(&mut h);
                self.library_ui.downloaded.len().hash(&mut h);
            }
            self.library.is_favorite(&song.video_id).hash(&mut h);
            self.signals.is_disliked(&song.video_id).hash(&mut h);
            self.media_art
                .as_ref()
                .filter(|art| art.key == song.video_id)
                .map(|art| (&art.key, &art.path))
                .hash(&mut h);
        }

        h.finish()
    }

    /// Apply one OS media-session command, returning effects for the run loop.
    pub(in crate::app) fn apply_media(&mut self, cmd: MediaCommand) -> Vec<Cmd> {
        tracing::debug!(?cmd, "media command");
        match cmd {
            // Idempotent per the spec: Play while playing / Pause while paused no-op.
            MediaCommand::Play => {
                if self.queue.current().is_some()
                    && (self.playback.paused || self.current_needs_load())
                {
                    return self.on_player_action(Action::TogglePause);
                }
                Vec::new()
            }
            MediaCommand::Pause => {
                if self.queue.current().is_some()
                    && !self.playback.paused
                    && !self.current_needs_load()
                {
                    return self.on_player_action(Action::TogglePause);
                }
                Vec::new()
            }
            MediaCommand::Toggle => {
                if self.queue.current().is_some() {
                    return self.on_player_action(Action::TogglePause);
                }
                Vec::new()
            }
            MediaCommand::Stop => self.media_stop(),
            MediaCommand::Next => {
                if self.queue.peek_next().is_some() {
                    return self.on_player_action(Action::NextTrack);
                }
                Vec::new()
            }
            MediaCommand::Previous => {
                // Mirrors the TUI key: steps back, or restarts the current track at
                // the front of the queue — the usual media-key Previous semantics.
                if self.queue.current().is_some() {
                    return self.on_player_action(Action::PrevTrack);
                }
                Vec::new()
            }
            MediaCommand::SeekBy(secs) => {
                if !self.media_can_seek() || !secs.is_finite() {
                    return Vec::new();
                }
                let from = self.playback.time_pos.unwrap_or(0.0);
                let mut target = (from + secs).max(0.0);
                if let Some(d) = self.playback.duration {
                    target = target.min(d);
                }
                self.player_intent(
                    "seek_relative",
                    PlayerCmd::SeekRelative(secs),
                    PlayerCommit::Seek {
                        optimistic_position: Some(target),
                    },
                )
            }
            MediaCommand::SeekTo(pos) => {
                // Reject non-finite (a NaN/inf `SetPosition` would poison `time_pos`) and
                // negatives.
                if !self.media_can_seek() || !pos.is_finite() || pos < 0.0 {
                    return Vec::new();
                }
                // Out-of-range SetPosition is ignored per the MPRIS spec (a stale
                // scrubber drag for a longer, already-gone track).
                if let Some(d) = self.playback.duration
                    && pos > d + 0.5
                {
                    return Vec::new();
                }
                self.player_intent(
                    "seek_absolute",
                    PlayerCmd::interactive_seek(pos),
                    PlayerCommit::Seek {
                        optimistic_position: Some(pos),
                    },
                )
            }
            MediaCommand::SetShuffle(on) => {
                // On a live radio stream shuffle is meaningless (the TUI slot shows the
                // live-sync state instead) — an OS widget toggle must not mutate it.
                if self.current_is_radio_stream() || self.queue.shuffle == on {
                    return Vec::new();
                }
                self.queue.set_shuffle(on);
                self.dirty = true;
                vec![self.save_playback_modes_cmd()]
            }
            MediaCommand::SetRepeat(mode) => {
                // Same radio guard as SetShuffle — and never remote-trigger a re-sync. Also
                // enforce the music-mode invariant: an OS widget can't enable repeat while
                // autoplay streaming is on.
                if self.current_is_radio_stream() {
                    return Vec::new();
                }
                let transition = PlaybackModeState::new(self.queue.repeat, self.autoplay_streaming)
                    .transition(PlaybackModeAction::SetRepeat(mode));
                let Ok(transition) = transition else {
                    self.show_repeat_streaming_conflict();
                    return Vec::new();
                };
                if !transition.changed {
                    return Vec::new();
                }
                self.queue.repeat = transition.state.repeat;
                self.dirty = true;
                vec![self.save_playback_modes_cmd()]
            }
            MediaCommand::SetVolume(v) => {
                // A non-finite MPRIS Volume write is ignored rather than silently muting
                // (`NaN.clamp(0,1)*100` rounds to 0).
                let Some(volume) = crate::playback_policy::volume_percent_from_unit(v) else {
                    return Vec::new();
                };
                if volume == self.playback.volume {
                    return Vec::new();
                }
                self.player_intent(
                    "set_volume",
                    PlayerCmd::SetVolume(volume),
                    PlayerCommit::Volume {
                        volume,
                        pre_mute_volume: None,
                    },
                )
            }
            MediaCommand::SetRate(rate) => {
                // MPRIS: writing 0.0 to Rate must act as Pause.
                if rate == 0.0 {
                    return self.apply_media(MediaCommand::Pause);
                }
                // `clamp_speed` rounds/clamps and normalizes a
                // non-finite rate to 1.0 so a stray NaN/inf can't poison `playback.speed`.
                let speed = crate::config::clamp_speed(rate);
                if (speed - self.playback.speed).abs() < f64::EPSILON {
                    return Vec::new();
                }
                self.player_intent(
                    "set_speed",
                    PlayerCmd::SetProperty {
                        name: "speed".to_owned(),
                        value: serde_json::Value::from(speed),
                    },
                    PlayerCommit::Speed {
                        speed,
                        announce: true,
                        persist: false,
                    },
                )
            }
            MediaCommand::Like => self.media_set_rating(true),
            MediaCommand::Dislike => self.media_set_rating(false),
            MediaCommand::OpenUri(uri) => self.media_open_uri(&uri),
            MediaCommand::Quit => self.quit_app(),
        }
    }

    fn media_can_seek(&self) -> bool {
        self.prefetch.loaded_video_id.is_some()
            && self
                .queue
                .current()
                .is_some_and(|song| !song.is_radio_station())
    }

    #[cfg(test)]
    pub(crate) fn install_seek_parity_state(
        &mut self,
        video_id: &str,
        position: f64,
        duration: f64,
    ) {
        self.prefetch.loaded_video_id = Some(video_id.to_owned());
        self.playback.time_pos = Some(position);
        self.playback.duration = Some(duration);
    }

    /// MPRIS `Stop`: halt playback but keep the queue and current track, so a later
    /// Play restarts the track from the top. (The TUI itself has no Stop control —
    /// this exists purely for the OS media surface.)
    fn media_stop(&self) -> Vec<Cmd> {
        if self.queue.current().is_none() && self.prefetch.loaded_video_id.is_none() {
            return Vec::new();
        }
        let mut commands = Vec::new();
        self.push_ab_loop_clear_if_set(&mut commands);
        commands.push(PlayerCmd::Stop);
        let plan = PlaybackStopPlan {
            expected_queue_rev: self.queue.rev(),
            expected_cursor: self.queue.cursor_pos(),
            expected_video_id: self.queue.current().map(|song| song.video_id.clone()),
            expected_loaded_video_id: self.prefetch.loaded_video_id.clone(),
        };
        vec![Cmd::PlayerControl(PlayerControl::Intent(Box::new(
            PlayerIntent::batch("media_stop", commands, PlayerCommit::Stop(Box::new(plan))),
        )))]
    }

    pub(in crate::app) fn media_stop_is_current(&self, plan: &PlaybackStopPlan) -> bool {
        self.queue.planned_transition_matches(
            plan.expected_queue_rev,
            plan.expected_cursor,
            plan.expected_video_id.as_deref(),
            plan.expected_video_id
                .as_ref()
                .map(|_| plan.expected_cursor),
        ) && self.prefetch.loaded_video_id == plan.expected_loaded_video_id
    }

    pub(in crate::app) fn commit_media_stop(&mut self, plan: PlaybackStopPlan) -> Vec<Cmd> {
        let PlaybackStopPlan {
            expected_queue_rev,
            expected_cursor,
            expected_video_id,
            expected_loaded_video_id,
        } = plan;
        self.queue.validate_planned_transition(
            expected_queue_rev,
            expected_cursor,
            expected_video_id.as_deref(),
            expected_video_id.as_ref().map(|_| expected_cursor),
        );
        assert_eq!(
            self.prefetch.loaded_video_id, expected_loaded_video_id,
            "loaded track changed before media Stop commit"
        );
        self.playback.paused = true;
        self.playback.ab_loop = rossignol_core::ab_loop::AbLoopState::Off;
        self.playback.time_pos = None;
        self.playback.time_pos_at = None;
        self.bump_position_epoch(PositionEpochReason::Stop);
        self.playback.stream_now_playing = None;
        self.anim.last_shown_sec = -1;
        // Dropping the loaded id makes the next play action reload from the start
        // instead of just unpausing mid-track.
        self.prefetch.loaded_video_id = None;
        self.dirty = true;
        Vec::new()
    }

    /// OS media like/dislike commands: a targeted set/clear of the same tri-state the
    /// `f` key cycles (favorite ↔ dislike, mutually exclusive), with the same signal
    /// bookkeeping so the streaming engine learns from OS-widget feedback too.
    fn media_set_rating(&mut self, like: bool) -> Vec<Cmd> {
        let Some(song) = self.queue.current().cloned() else {
            return Vec::new();
        };
        if song.is_radio_station() {
            // Stations only have favorite membership; a dislike has no meaning.
            let change = if like {
                crate::rating::toggle_liked(
                    Arc::make_mut(&mut self.library),
                    Arc::make_mut(&mut self.signals),
                    &song,
                    signals::unix_now(),
                )
            } else {
                crate::rating::toggle_disliked(
                    Arc::make_mut(&mut self.library),
                    Arc::make_mut(&mut self.signals),
                    &song,
                    signals::unix_now(),
                )
            };
            self.record_rating_session_event(&song, change);
            self.dirty |= change.changed();
            return change
                .changed()
                .then_some(Cmd::Persist(PersistCmd::Library))
                .into_iter()
                .collect();
        }
        let now = signals::unix_now();
        let change = if like {
            crate::rating::toggle_liked(
                Arc::make_mut(&mut self.library),
                Arc::make_mut(&mut self.signals),
                &song,
                now,
            )
        } else {
            crate::rating::toggle_disliked(
                Arc::make_mut(&mut self.library),
                Arc::make_mut(&mut self.signals),
                &song,
                now,
            )
        };
        self.dirty = true;
        self.record_rating_session_event(&song, change);
        change
            .changed()
            .then_some(Cmd::Persist(PersistCmd::Library))
            .into_iter()
            .collect()
    }

    /// MPRIS `OpenUri`: parse a YouTube / YouTube Music URL and play it now (inserted
    /// after the current track, like every other "play this" gesture). Known tracks
    /// are recovered from favorites/history so the widget shows real metadata.
    fn media_open_uri(&mut self, uri: &str) -> Vec<Cmd> {
        let Some(id) = parse_youtube_video_id(uri) else {
            tracing::debug!(uri, "media OpenUri ignored: not a recognizable YouTube URL");
            return Vec::new();
        };
        let song = self
            .library
            .favorites
            .iter()
            .chain(self.library.history.iter())
            .find(|s| s.youtube_id() == Some(id.as_str()))
            .cloned()
            .unwrap_or_else(|| Song::remote(id.clone(), format!("YouTube {id}"), "", ""));
        self.play_now(song)
    }

    /// Build the point-in-time media-session snapshot from app state. Called by the
    /// run loop after every reducer turn; the session facade diffs it and forwards
    /// only real changes to the OS.
    pub fn media_snapshot(&self) -> MediaSnapshot {
        let current = self.queue.current();
        let track = current.map(|song| {
            let is_live = song.is_radio_station();
            // Live radio: surface the stream's own now-playing metadata when the
            // station exposes it (title = the song on air, artist = the station),
            // mirroring what the player view shows.
            let (title, artist) = match (&self.playback.stream_now_playing, is_live) {
                (Some(now), true) => {
                    let station = self.display_title(song).into_owned();
                    match (&now.title, &now.artist) {
                        (Some(t), Some(a)) => (t.clone(), format!("{a} — {station}")),
                        (Some(t), None) => (t.clone(), station),
                        _ => (now.raw.clone(), station),
                    }
                }
                _ => (
                    self.display_title(song).into_owned(),
                    self.display_artist(song).into_owned(),
                ),
            };
            let duration = if is_live {
                None
            } else {
                // mpv's reported duration is authoritative once the track opens;
                // until then fall back to the catalog's "3:45"-style string.
                self.playback
                    .duration
                    .filter(|d| *d > 0.0)
                    .or_else(|| parse_duration_secs(&song.duration).map(f64::from))
            };
            let youtube_id = self.recover_youtube_id(song);
            let url = youtube_id
                .as_deref()
                .map(|id| format!("https://music.youtube.com/watch?v={id}"));
            // Prefer embedded tag art for local files (no network); otherwise the
            // YouTube thumbnail. Radio stations have no artwork source.
            let art_query = match (&song.local_path, &youtube_id) {
                (Some(path), _) => Some(crate::media::artwork::ArtQuery::LocalFile(path.clone())),
                (None, Some(id)) if !is_live => {
                    Some(crate::media::artwork::ArtQuery::Youtube { id: id.clone() })
                }
                _ => None,
            };
            MediaTrack {
                key: song.video_id.clone(),
                title,
                artist,
                album: if is_live { None } else { song.album.clone() },
                duration,
                is_live,
                url,
                art_remote_url: youtube_id
                    .as_deref()
                    .filter(|_| !is_live)
                    .map(crate::media::artwork::remote_thumbnail_url),
                art_file: self
                    .media_art
                    .as_ref()
                    .filter(|art| art.key == song.video_id)
                    .map(|art| art.path.clone()),
                art_query,
                liked: self.library.is_favorite(&song.video_id),
                disliked: self.signals.is_disliked(&song.video_id),
            }
        });
        let status = if track.is_none() {
            MediaPlaybackStatus::Stopped
        } else if self.playback.paused {
            MediaPlaybackStatus::Paused
        } else {
            MediaPlaybackStatus::Playing
        };
        let caps = MediaCaps {
            can_next: self.queue.peek_next().is_some(),
            can_previous: track.is_some(),
            can_play: track.is_some(),
            can_pause: track.is_some(),
            can_seek: self.media_can_seek() && track.as_ref().is_some_and(|t| t.duration.is_some()),
        };
        MediaSnapshot {
            track,
            status,
            position: self.playback.time_pos.unwrap_or(0.0),
            captured_at: self.playback.time_pos_at.unwrap_or_else(Instant::now),
            rate: self.playback.speed,
            shuffle: self.queue.shuffle,
            repeat: self.queue.repeat,
            volume: (self.playback.volume as f64 / 100.0).clamp(0.0, 1.0),
            caps,
            position_epoch: self.playback.position_epoch,
        }
    }
}

#[cfg(test)]
mod tests;
