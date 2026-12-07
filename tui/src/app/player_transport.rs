//! Recovery from an unexpected loss of the main mpv IPC transport.

use super::*;

impl App {
    /// Reset transport-derived state and ask the runtime for one fresh mpv actor. The current
    /// queue item is loaded directly, deliberately bypassing `load_song`: reconnecting must not
    /// duplicate library history, session activity, signals, artwork, lyrics, or prefetch work.
    pub(in crate::app) fn recover_player_transport(&mut self, reason: String) -> Vec<Cmd> {
        self.supersede_source_recovery();
        let reason = crate::util::sanitize::sanitize_error_text(reason);
        let was_paused = self.playback.paused;

        self.playback.time_pos = None;
        self.playback.time_pos_at = None;
        self.bump_position_epoch(PositionEpochReason::TransportRecovery);
        self.playback.duration = None;
        self.playback.paused = was_paused;
        self.playback.stream_now_playing = None;
        self.playback.cache_time = None;
        self.playback.cache_time_at = None;
        self.anim.last_shown_sec = -1;
        self.anim.last_shown_cache_sec = -1;
        self.radio_resync_at = None;
        self.dirty = true;
        self.status.kind = StatusKind::Error;
        self.status.text = format!("{}: {reason}", "Player disconnected; restarting");

        let mut cmds = Vec::new();
        let restore = Vec::new();
        let Some(song) = self.queue.current().cloned() else {
            self.playback.ab_loop = rossignol_core::ab_loop::AbLoopState::Off;
            cmds.push(Cmd::PlayerControl(PlayerControl::Restart { restore }));
            return cmds;
        };
        let target = match song.playback_target_checked() {
            Ok(target) => target,
            Err(error) => {
                tracing::warn!(
                    video_id = %song.video_id,
                    %error,
                    "could not reload current track after player transport failure"
                );
                self.status.text = format!(
                    "{}: {}",
                    "Player restarted, but the current track cannot be reloaded",
                    crate::util::sanitize::sanitize_error_text(error.to_string())
                );
                self.playback.ab_loop = rossignol_core::ab_loop::AbLoopState::Off;
                cmds.push(Cmd::PlayerControl(PlayerControl::Restart { restore }));
                return cmds;
            }
        };

        let af = match self.settings.as_deref() {
            Some(st) => eq::build_af_string(&st.draft.eq_bands, st.draft.normalize),
            None => self.current_af(),
        };
        let restore = self.with_ab_loop_restore(
            crate::player::recovery::TransportRestorePlan::reload_if_loaded(
                self.prefetch.loaded_video_id.as_deref(),
                &song.video_id,
                target,
                was_paused,
            )
            .into_commands(af),
        );
        self.prefetch.last_load_prefetched = false;
        cmds.push(Cmd::PlayerControl(PlayerControl::Restart { restore }));
        cmds
    }
}
