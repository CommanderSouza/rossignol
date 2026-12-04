//! Settings confirmations, text editing, resets, and committed-save reduction.

use super::super::*;

impl App {
    pub(in crate::app) fn settings_request_confirm(&mut self, confirm: SettingsConfirm) {
        self.overlays.pending_settings_confirm = Some(confirm);
        self.status.text.clear();
        self.dirty = true;
    }

    pub(in crate::app) fn settings_apply_confirm(&mut self, confirm: SettingsConfirm) -> Vec<Cmd> {
        self.overlays.pending_settings_confirm = None;
        match confirm {
            SettingsConfirm::ResetKeybindings => self.settings_reset_keybindings(),
            SettingsConfirm::ResetAll => self.settings_reset_all(),
            SettingsConfirm::LastfmDisconnect => {
                if let Some(st) = self.settings.as_mut() {
                    st.draft.lastfm_session_key.clear();
                    st.draft.lastfm_username.clear();
                }
                self.config.scrobble.lastfm.session_key = None;
                self.config.scrobble.lastfm.username = None;
                self.status.text = "Last.fm disconnected".to_owned();
                self.status.kind = StatusKind::Info;
                vec![
                    Cmd::Persist(PersistCmd::Config(Box::new(self.config.clone()))),
                    Cmd::Scrobble(ScrobbleCmd::Reconfigure(Box::new(
                        self.config.scrobble_settings(),
                    ))),
                ]
            }
            SettingsConfirm::SpotifyDisconnect => {
                // The actor deletes the token file and answers with `Disconnected`,
                // which flips the draft's display state.
                vec![Cmd::Transfer(
                    crate::transfer::actor::TransferCmd::Disconnect,
                )]
            }
        }
    }

    pub(in crate::app) fn settings_reset_keybindings(&mut self) -> Vec<Cmd> {
        let Some(st) = self.settings.as_mut() else {
            return Vec::new();
        };
        st.keymap = KeyMap::default();
        st.mousemap.reset_all();
        st.capturing = None;
        self.status.text = "Keybindings reset to defaults".to_owned();
        self.dirty = true;
        Vec::new()
    }

    /// Clear only the generated Latin-script display overlays. Source metadata, library rows,
    /// settings, and provider settings are left untouched.
    pub(in crate::app) fn settings_edit_text(&mut self, k: KeyEvent) -> Vec<Cmd> {
        let Some(field) = self.settings.as_ref().and_then(|s| s.current_field()) else {
            return Vec::new();
        };
        self.dirty = true;
        if let Some(action) = self.keymap.text_edit_action(k.into()) {
            if let Some(st) = self.settings.as_mut() {
                let mut cursor = st.text_cursor;
                if let Some(buf) = Self::settings_text_buf(st) {
                    let _ = apply_text_edit_action(action, &mut cursor, buf);
                }
                st.text_cursor = cursor;
            }
            return Vec::new();
        }
        match k.code {
            KeyCode::Enter | KeyCode::Esc => {
                if let Field::ThemeColor(role) = field {
                    return self.settings_commit_color(role);
                }
                if let Some(st) = self.settings.as_mut() {
                    st.editing_text = false;
                    // Secret editor opened but left empty (no new key typed): restore the
                    // prior value rather than wiping the saved key.
                    if let Some(prev) = st.secret_restore.take()
                        && let Some(buf) = Self::settings_text_buf(st)
                        && buf.is_empty()
                    {
                        *buf = prev;
                    }
                }
                self.settings_persist_text_field(field)
            }
            KeyCode::Char(c) => {
                if let Some(st) = self.settings.as_mut() {
                    let mut cursor = st.text_cursor;
                    if let Some(buf) = Self::settings_text_buf(st) {
                        cursor.insert_char(buf, c);
                    }
                    st.text_cursor = cursor;
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub(in crate::app) fn settings_commit_color(&mut self, role: ThemeRole) -> Vec<Cmd> {
        let value = self
            .settings
            .as_ref()
            .and_then(|s| s.draft.text_value(Field::ThemeColor(role)))
            .unwrap_or_default()
            .to_owned();
        let Some(st) = self.settings.as_mut() else {
            return Vec::new();
        };
        match st.draft.theme.set_override(role, &value) {
            Ok(()) => {
                st.editing_text = false;
                self.theme = st.draft.theme.normalized();
                let label = role.label();
                let hex = st.draft.theme.effective_hex(role);
                self.status.text = format!("Set {label} to {hex}");
            }
            Err(msg) => {
                st.editing_text = true;
                self.status.text = msg;
            }
        }
        self.dirty = true;
        Vec::new()
    }

    /// The draft string backing the focused text field, if it is a text field.
    pub(in crate::app) fn settings_text_buf(st: &mut SettingsState) -> Option<&mut String> {
        match st.current_field()? {
            Field::CookiesFile => Some(&mut st.draft.cookies_file),
            Field::DownloadDir => Some(&mut st.draft.download_dir),
            Field::LocalMusicRoot => Some(&mut st.draft.local_music_root),
            Field::AudioMpvOutput => Some(&mut st.draft.audio_mpv_output),
            Field::AudioMpvDevice => Some(&mut st.draft.audio_mpv_device),
            Field::AudioMpvCacheForward => Some(&mut st.draft.audio_mpv_cache_forward),
            Field::AudioMpvCacheBack => Some(&mut st.draft.audio_mpv_cache_back),
            Field::AudiusAppName => st.draft.search.audius_app_name.as_mut(),
            Field::JamendoClientId => st.draft.search.jamendo_client_id.as_mut(),
            Field::ListenBrainzToken => Some(&mut st.draft.listenbrainz_token),
            Field::SpotifyClientId => Some(&mut st.draft.spotify_client_id),
            Field::SpotifyRedirectPort => Some(&mut st.draft.spotify_redirect_port),
            Field::ThemeColor(role) => st.draft.theme.override_value_mut(role),
            _ => None,
        }
    }

    pub(in crate::app) fn finish_settings_text_edit(&mut self) {
        let Some(st) = self.settings.as_mut() else {
            return;
        };
        if !st.editing_text {
            return;
        }
        st.editing_text = false;
        if let Some(prev) = st.secret_restore.take()
            && let Some(buf) = Self::settings_text_buf(st)
            && buf.is_empty()
        {
            *buf = prev;
        }
    }

    /// Apply a Settings snapshot whose complete player-audio batch was already admitted.
    pub(in crate::app) fn apply_settings_save(&mut self, st: SettingsState) -> Vec<Cmd> {
        self.overlays.pending_settings_confirm = None;
        // Drop the top-level overlays that live over the Settings screen so leaving it (Esc/q,
        // or any early-return path below) can't strand them painting on top of the Player.
        self.overlays.recording_settings = None;
        self.overlays.recordings_browser = None;
        self.overlays.spotify_picker = None;
        self.overlays.audio_output_picker = None;
        // A connection test may still be completing off-thread. Bump its generation and drop
        // every move-only form before the Settings surface disappears; any late result is inert.
        self.cancel_music_server_session();
        self.settings = None;
        self.mode = Mode::Player;
        self.dirty = true;
        let d = &st.draft;
        self.playback.speed = d.speed;
        self.audio.seek_seconds = d.seek_seconds;
        self.audio.local_crossfade = d.local_crossfade;
        self.audio.bands = d.eq_bands;
        self.audio.preset = d.eq_preset;
        self.audio.normalize = d.normalize;
        let old_autoplay_streaming = self.autoplay_streaming;
        let old_streaming_mode = self.config.streaming.mode;
        let old_streaming_ai_enabled = self.config.streaming.ai.enabled;
        let old_streaming_source = self.config.effective_search().streaming_source;
        // This is the post-admission commit boundary only: do not reset the streaming failure
        // counter or start a refill from here.
        self.autoplay_streaming = d.autoplay_streaming;
        let model_changed = self.ai.model != d.ai_provider;
        self.ai.model = d.ai_provider;
        let old_beginner_mode = self.config.beginner_mode;
        let old_ai_enabled = self.config.effective_ai_enabled();
        let old_album_art_quality = self.config.album_art_quality;
        let old_download_dir = self.config.effective_download_dir();
        let old_local_roots = self.local_scan_roots();
        let normal_theme = if self.radio_dedicated_mode {
            Some(
                self.radio_mode
                    .normal_mode_theme
                    .clone()
                    .unwrap_or_else(|| self.config.effective_theme()),
            )
        } else if self.local_dedicated_mode {
            Some(
                self.local_mode
                    .normal_mode_theme
                    .clone()
                    .unwrap_or_else(|| self.config.effective_theme()),
            )
        } else {
            None
        };
        d.apply_to(&mut self.config);
        let streaming_generation_changed = (old_autoplay_streaming && !self.autoplay_streaming)
            || old_streaming_mode != self.config.streaming.mode
            || old_streaming_ai_enabled != self.config.streaming.ai.enabled
            || old_streaming_source != self.config.effective_search().streaming_source
            || old_ai_enabled != self.config.effective_ai_enabled()
            || model_changed;
        if streaming_generation_changed {
            self.cancel_pending_streaming_recommendation();
        }
        if old_ai_enabled != self.config.effective_ai_enabled()
            || model_changed
        {
            self.streaming.ai_cache.clear();
        }
        let album_art_quality_changed = self.config.album_art_quality != old_album_art_quality;
        self.search.source = self.config.effective_search().source;
        // Commit the edited keybindings (live + persisted as compact overrides).
        self.keymap = st.keymap.clone();
        self.config.keybindings = self.keymap.to_overrides();
        self.mousemap = st.mousemap.clone();
        self.config.mouse_bindings = self.mousemap.to_overrides();
        self.theme = st.draft.theme.normalized();
        if self.radio_dedicated_mode {
            self.radio_mode.radio_mode_theme = Some(self.theme.clone());
            // Persist the radio theme in its own slot; `config.theme` stays the normal
            // theme (below) so a radio-mode save can't clobber it.
            self.config.radio_theme = Some(self.theme.clone());
            if let Some(normal_theme) = normal_theme {
                self.radio_mode.normal_mode_theme = Some(normal_theme.clone());
                self.config.theme = normal_theme;
            }
        } else if self.local_dedicated_mode {
            self.local_mode.local_mode_theme = Some(self.theme.clone());
            // Persist the Local theme in its own slot. `SettingsDraft::apply_to` writes the
            // visible draft into `config.theme`, so restore the stashed normal slot afterward.
            self.config.local_theme = Some(self.theme.clone());
            if let Some(normal_theme) = normal_theme {
                self.local_mode.normal_mode_theme = Some(normal_theme.clone());
                self.config.theme = normal_theme;
            }
        } else {
            self.config.theme = self.theme.clone();
        }
        self.ensure_radio_mode_constraints();
        let ai_enabled_changed = self.config.effective_ai_enabled() != old_ai_enabled;
        // Volume controls change the live value in place; fold it in so a save
        // doesn't persist the stale startup value.
        self.config.volume = self.playback.volume;
        self.sync_playback_modes_to_config();
        self.status.text = "Settings saved".to_owned();
        // The transition owns tutorial completion/restart and its user-facing toast. Keep it
        // after the generic save message but before cloning the one persisted Config snapshot.
        self.apply_beginner_mode_settings_transition(
            old_beginner_mode,
            d.restart_beginner_tutorial,
        );
        let mut cmds = vec![Cmd::Persist(PersistCmd::Config(Box::new(
            self.config.clone(),
        )))];
        if ai_enabled_changed {
            cmds.push(Cmd::ReloadAi {
                model: self.ai.model,
                assistant_enabled: self.config.effective_ai_enabled(),
            });
        } else if model_changed {
            cmds.push(Cmd::SetAiModel(self.ai.model));
        }
        let new_download_dir = self.config.effective_download_dir();
        if new_download_dir != old_download_dir {
            cmds.push(Cmd::Download(DownloadCmd::SetDir(new_download_dir.clone())));
            cmds.push(Cmd::Download(DownloadCmd::Scan(new_download_dir)));
        }
        if self.local_dedicated_mode && self.local_scan_roots() != old_local_roots {
            cmds.extend(self.request_local_scan(false));
        }
        cmds.extend(self.reconcile_recorder());
        // Hand the scrobble actor the committed account settings. Unconditional: the
        // snapshot is a few strings and the actor's swap is trivial, so this is cheaper
        // than tracking which of the scrobble fields changed.
        cmds.push(Cmd::Scrobble(ScrobbleCmd::Reconfigure(Box::new(
            self.config.scrobble_settings(),
        ))));
        // React to an album-art toggle or quality change. Turning it off drops the held image
        // (frees RAM). Turning it on or selecting a different quality fetches the current track's
        // art live: the graphics protocol is probed unconditionally at startup, so the picker is
        // always present and `artwork_source` resolves without a relaunch.
        if !self.config.effective_album_art() {
            self.clear_artwork();
        } else if let Some(song) = self.queue.current().cloned() {
            // Local embedded covers keep the legacy 768px cap, so a remote-quality change must
            // not re-read and decode the same local file.
            if album_art_quality_changed && song.local_path.is_none() {
                self.clear_artwork();
            }
            if self.art.video_id.as_deref() != Some(song.video_id.as_str())
                && let Some(source) = self.artwork_source(&song)
            {
                self.art.loading = true;
                cmds.push(Cmd::FetchArtwork {
                    video_id: song.video_id.clone(),
                    source,
                });
            }
        }
        cmds
    }
}
