//! Settings-screen reducer arms: draft navigation, per-field value cycling, and save/cancel.
use super::*;

mod commit;
mod navigation;
mod persist_text;

fn draft_toggle_flag(field: Field, draft: &mut SettingsDraft) -> Option<&mut bool> {
    Some(match field {
        Field::Mouse => &mut draft.mouse,
        Field::AlbumArt => &mut draft.album_art,
        Field::MediaControls => &mut draft.media_controls,
        Field::SkipNonMusic => &mut draft.skip_non_music,
        Field::LocalIncludeDownloadDir => &mut draft.local_include_download_dir,
        Field::LocalMusicRootRecursive => &mut draft.local_music_root_recursive,
        Field::AutoplayOnStart => &mut draft.autoplay_on_start,
        Field::EnqueueNext => &mut draft.enqueue_next,
        Field::Gapless => &mut draft.gapless,
        Field::MouseWheelVolume => &mut draft.mouse_wheel_volume,
        Field::AnimPauseUnfocused => &mut draft.animations.pause_unfocused,
        Field::AiEnabled => &mut draft.ai_enabled,
        _ => return None,
    })
}

fn search_source_for(field: Field) -> Option<SearchSource> {
    Some(match field {
        Field::SearchYoutube => SearchSource::Youtube,
        Field::SearchRadioBrowser => SearchSource::RadioBrowser,
        _ => return None,
    })
}

impl App {
    fn settings_launch_djai_sign_in(&mut self) -> Vec<Cmd> {
        let auth = ["claude", "auth", "login"];
        let launched = std::process::Command::new("kitty")
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .env_remove("TERM_PROGRAM")
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("ANTHROPIC_AUTH_TOKEN")
            .args([
                "--session",
                "none",
                "--title",
                "DJAI subscription sign-in",
                "--",
            ])
            .args(auth)
            .spawn();
        match launched {
            Ok(mut terminal) => {
                std::thread::spawn(move || {
                    let _ = terminal.wait();
                });
                self.status.kind = StatusKind::Info;
                self.status.text = "Complete Claude sign-in in the new terminal.".to_owned();
            }
            Err(error) => {
                self.status.kind = StatusKind::Error;
                self.status.text = format!(
                    "Could not open sign-in: {error}. Run `{}` in a terminal.",
                    auth.join(" ")
                );
            }
        }
        self.dirty = true;
        Vec::new()
    }
    /// The live settings draft, mutable. Valid **only** in `Mode::Settings`, where the reducer
    /// upholds the invariant that `self.settings` is `Some`: `open_settings` sets it on entry and
    /// `close_settings` clears it on exit, and every caller below is reached through a
    /// `Mode::Settings` key/mouse route. `#[track_caller]` so a broken invariant blames the
    /// offending reducer arm, not this accessor.
    #[track_caller]
    pub(in crate::app) fn settings_mut(&mut self) -> &mut SettingsState {
        self.settings
            .as_deref_mut()
            .expect("settings draft present in Mode::Settings")
    }

    /// Open the settings screen, snapshotting the current persisted + live state into an
    /// editable draft.
    pub(in crate::app) fn open_settings(&mut self) {
        self.dropdowns.eq_open = false;
        self.dropdowns.streaming_open = false;
        self.dropdowns.search_source_open = false;
        let path_str = |p: &Option<std::path::PathBuf>| {
            p.as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        };
        let local_root = self.config.local.first_root();
        let draft = SettingsDraft {
            beginner_mode: self.config.beginner_mode,
            restart_beginner_tutorial: false,
            cookies_file: path_str(&self.config.cookies_file),
            download_dir: path_str(&self.config.download_dir),
            local_include_download_dir: self.config.local.include_download_dir(),
            local_music_root: local_root
                .map(|root| root.path.display().to_string())
                .unwrap_or_default(),
            local_music_root_recursive: local_root
                .map(crate::config::LocalRootConfig::recursive)
                .unwrap_or(true),
            search: self.config.effective_search(),
            mouse: self.config.effective_mouse(),
            album_art: self.config.effective_album_art(),
            album_art_quality: self.config.album_art_quality,
            autoplay_on_start: self.config.effective_autoplay_on_start(),
            enqueue_next: self.config.effective_enqueue_next(),
            speed: self.playback.speed,
            seek_seconds: self.audio.seek_seconds,
            local_crossfade: self.audio.local_crossfade,
            mouse_wheel_volume: self.config.effective_mouse_wheel_volume(),
            gapless: self.config.effective_gapless(),
            media_controls: self.config.effective_media_controls(),
            skip_non_music: self.config.streaming.effective_skip_non_music(),
            audio_backend: self.config.audio.backend,
            audio_mpv_output: self.config.audio.mpv.output.clone().unwrap_or_default(),
            audio_mpv_device: self.config.audio.mpv.device.clone().unwrap_or_default(),
            long_form_seek_optimization: self.config.audio.mpv.long_form_seek_optimization,
            audio_mpv_cache_forward: self.config.audio.mpv.cache_forward.clone(),
            audio_mpv_cache_back: self.config.audio.mpv.cache_back.clone(),
            autoplay_streaming: self.autoplay_streaming,
            streaming_mode: self.config.streaming.mode,
            eq_preset: self.audio.preset,
            eq_bands: self.audio.bands,
            normalize: self.audio.normalize,
            ai_enabled: self.config.effective_ai_enabled(),
            theme: self.theme.clone(),
            language: self.config.effective_language(),
            animations: self.config.animations,
        };
        self.settings = Some(Box::new(SettingsState {
            tab: SettingsTab::General,
            row: 0,
            draft,
            editing_text: false,
            text_cursor: TextCursor::default(),
            color_picker: None,
            keymap: self.keymap.clone(),
            mousemap: self.mousemap.clone(),
            capturing: None,
            personal_data_export: self.personal_export_status(),
        }));
        self.mode = Mode::Settings;
        self.overlays.pending_settings_confirm = None;
        self.status.text.clear();
        // Start every Settings session at the top; clear any offset left from a prior session.
        self.bridges.reset_settings_scroll();
        self.dirty = true;
    }

    pub(in crate::app) fn on_key_settings(&mut self, k: KeyEvent) -> Vec<Cmd> {
        // While editing a text field, keys feed the buffer until Enter/Esc commits it.
        if self.settings.as_ref().is_some_and(|s| s.editing_text) {
            return self.settings_edit_text(k);
        }
        let on_keys_tab = self
            .settings
            .as_ref()
            .is_some_and(|s| s.tab == SettingsTab::Keys);
        let on_sync_tab = self
            .settings
            .as_ref()
            .is_some_and(|s| matches!(s.tab, SettingsTab::Sync | SettingsTab::MusicServer));
        let on_mouse_binding = self.settings_current_mouse_binding().is_some();
        // A color row can now live anywhere (the Graphics tab), so the "reset color" key gates
        // on the focused field's type rather than a dedicated Colors tab.
        let on_color_field = self
            .settings
            .as_ref()
            .is_some_and(|s| matches!(s.current_field(), Some(Field::ThemeColor(_))));
        if on_color_field && k.code == KeyCode::Char(' ') && k.modifiers == KeyModifiers::NONE {
            self.settings_open_color_picker();
            return Vec::new();
        }
        // The editor must stay operable no matter how keys are remapped, so the literal
        // arrows / Enter / Esc / Backspace are always honored here, on top of the configured
        // ones. Tab switching deliberately comes only from the keymap's FocusNext/FocusPrev
        // bindings so Library and Settings secondary tabs stay tied to the same setting.
        let action = self
            .keymap
            .action(KeyContext::Settings, k.into())
            .or_else(|| Self::settings_safety_action(k));
        // Page and jump keys scroll the view itself (the field list's detail rows, the Sync
        // panes' text); ↑/↓ keep walking the selection.
        if !on_keys_tab
            && let Some(
                scroll @ (Action::PageUp | Action::PageDown | Action::JumpTop | Action::JumpBottom),
            ) = action
            && self.settings_scroll_view(scroll)
        {
            return Vec::new();
        }
        let acts_on_cursor = match action {
            Some(Action::Confirm) => !on_keys_tab,
            Some(Action::ChangeDecrease | Action::ChangeIncrease | Action::DeleteChar) => {
                !on_keys_tab && !on_sync_tab
            }
            _ => false,
        };
        if acts_on_cursor && self.settings_reveal_hidden_cursor() {
            return Vec::new();
        }
        if on_sync_tab && let Some(commands) = self.on_sync_settings_action(action) {
            return commands;
        }
        match action {
            // `q`/Esc commit the draft before leaving the screen. The action name stays
            // SettingsCancel for compatibility with existing keybinding ids.
            Some(Action::SettingsCancel | Action::Back) => self.close_settings(),
            Some(Action::FocusNext) => self.settings_switch_tab(true),
            Some(Action::FocusPrev) => self.settings_switch_tab(false),
            Some(Action::MoveUp) => {
                self.settings_move_row(-1);
                Vec::new()
            }
            Some(Action::MoveDown) => {
                self.settings_move_row(1);
                Vec::new()
            }
            Some(Action::ChangeDecrease) if on_mouse_binding => {
                self.settings_change_mouse_binding(-1);
                Vec::new()
            }
            Some(Action::ChangeIncrease) if on_mouse_binding => {
                self.settings_change_mouse_binding(1);
                Vec::new()
            }
            Some(Action::ChangeDecrease) if !on_keys_tab => self.settings_change(-1),
            Some(Action::ChangeIncrease) if !on_keys_tab => self.settings_change(1),
            Some(Action::Confirm) => {
                if on_mouse_binding {
                    self.settings_change_mouse_binding(1);
                    Vec::new()
                } else if on_keys_tab {
                    self.settings_begin_capture();
                    Vec::new()
                } else {
                    self.settings_activate()
                }
            }
            // Reset the highlighted binding to its default (Keys tab only).
            Some(Action::DeleteChar) if on_keys_tab => {
                self.settings_reset_binding();
                Vec::new()
            }
            // Reset the highlighted color override to the selected theme preset default.
            Some(Action::DeleteChar) if on_color_field => {
                self.settings_reset_color();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// The `(context, action)` the Keys-tab cursor is on, if the Keys tab is active.
    pub(in crate::app) fn settings_current_binding(&self) -> Option<(KeyContext, Action)> {
        let st = self.settings.as_ref()?;
        if st.tab != SettingsTab::Keys {
            return None;
        }
        crate::keymap::editable_entries().get(st.row).copied()
    }

    /// Enter key-capture mode for the highlighted binding (Keys tab). The next keypress
    /// becomes the new chord (handled in [`Self::settings_capture_key`]).
    pub(in crate::app) fn settings_begin_capture(&mut self) {
        if let Some(entry) = self.settings_current_binding()
            && let Some(st) = self.settings.as_mut()
        {
            st.capturing = Some(entry);
            self.status.text = "Press a key to bind (Esc to cancel)…".to_owned();
            self.dirty = true;
        }
    }

    /// Consume the captured keypress as the new chord for the binding being edited. Esc
    /// cancels; a conflict is rejected with a status message (the old binding is kept).
    pub(in crate::app) fn settings_capture_key(&mut self, k: KeyEvent) -> Vec<Cmd> {
        let Some((ctx, action)) = self.settings.as_mut().and_then(|s| s.capturing.take()) else {
            return Vec::new();
        };
        self.dirty = true;
        if k.code == KeyCode::Esc {
            self.status.text = "Rebinding cancelled".to_owned();
            return Vec::new();
        }
        let chord = Chord::from(k);
        let retro = false;
        let Some(st) = self.settings.as_mut() else {
            return Vec::new();
        };
        match st.keymap.rebind(ctx, action, chord) {
            Ok(()) => {
                let label = action.human_label();
                let chord = crate::keymap::format_chord_for_display(chord, retro);
                self.status.text = format!("Bound {label} to {chord}");
            }
            Err(conflict) => {
                // Surface the clash as a modal warning rather than a quiet status line, so
                // the rebind visibly fails instead of silently keeping the old key.
                self.status.text.clear();
                self.overlays.key_conflict = Some(conflict);
            }
        }
        Vec::new()
    }

    /// Reset the highlighted binding (Keys tab) to its built-in default.
    pub(in crate::app) fn settings_reset_binding(&mut self) {
        if self.settings_reset_mouse_binding() {
            return;
        }
        let Some((ctx, action)) = self.settings_current_binding() else {
            return;
        };
        if let Some(st) = self.settings.as_mut() {
            match st.keymap.reset(ctx, action) {
                Ok(()) => {
                    let label = action.human_label();
                    self.status.text = format!("Reset {label} to default");
                }
                Err(conflict) => {
                    // Same modal treatment as a manual rebind clash.
                    self.status.text.clear();
                    self.overlays.key_conflict = Some(conflict);
                }
            }
            self.dirty = true;
        }
    }

    pub(in crate::app) fn settings_reset_color(&mut self) {
        let Some(Field::ThemeColor(role)) = self.settings.as_ref().and_then(|s| s.current_field())
        else {
            return;
        };
        if let Some(st) = self.settings.as_mut() {
            st.draft.theme.reset_role(role);
            self.theme = st.draft.theme.normalized();
            let label = role.label();
            self.status.text = format!("Reset {label} color");
            self.dirty = true;
        }
    }

    pub(in crate::app) fn settings_switch_tab(&mut self, forward: bool) -> Vec<Cmd> {
        let Some(tab) = self.settings.as_ref().map(|st| st.tab.stepped(forward)) else {
            return Vec::new();
        };
        self.settings_select_tab(tab.index())
    }

    /// Change the focused field's value with ←/→. Audio fields apply to mpv immediately.
    pub(in crate::app) fn settings_change(&mut self, dir: i32) -> Vec<Cmd> {
        let Some(field) = self.settings.as_ref().and_then(|s| s.current_field()) else {
            return Vec::new();
        };
        self.dirty = true;
        match field {
            Field::BeginnerMode => {
                let s = self.settings_mut();
                let was_enabled = s.draft.beginner_mode;
                s.draft.beginner_mode = !was_enabled;
                if !was_enabled {
                    s.draft.restart_beginner_tutorial = true;
                }
                Vec::new()
            }
            Field::Mouse
            | Field::AlbumArt
            | Field::MediaControls
            | Field::SkipNonMusic
            | Field::LocalIncludeDownloadDir
            | Field::LocalMusicRootRecursive
            | Field::AutoplayOnStart
            | Field::EnqueueNext
            | Field::Gapless
            | Field::MouseWheelVolume
            | Field::AnimPauseUnfocused
            | Field::AiEnabled => {
                let s = self.settings_mut();
                let flag = draft_toggle_flag(field, &mut s.draft)
                    .expect("field listed in the toggle arm but missing from draft_toggle_flag");
                *flag = !*flag;
                Vec::new()
            }
            Field::StreamingSource => {
                let s = self.settings_mut();
                s.draft.search.streaming_source = s
                    .draft
                    .search
                    .cycled_streaming_source(s.draft.search.streaming_source, dir >= 0);
                self.status.text = format!(
                    "{}: {}",
                    Field::StreamingSource.label(),
                    s.draft
                        .search
                        .normalized_streaming_source(s.draft.search.streaming_source)
                        .label()
                );
                Vec::new()
            }
            Field::SearchYoutube | Field::SearchRadioBrowser => {
                let s = self.settings_mut();
                let source = search_source_for(field)
                    .expect("field listed in the search arm but missing from search_source_for");
                let next = !s.draft.search.is_enabled(source);
                s.draft.search.set_enabled(source, next);
                Vec::new()
            }
            Field::AutoplayStreaming => {
                // Local Deck is offline. The draft carries the saved normal-mode preference, so
                // leave it untouched and explain why this control is inactive in Local mode.
                if self.local_dedicated_mode {
                    self.status.text = "Autoplay stays off in Local Deck".to_owned();
                    self.dirty = true;
                    return Vec::new();
                }
                let current = self.settings_mut().draft.autoplay_streaming;
                let transition = PlaybackModeState::new(self.queue.repeat, current)
                    .transition(PlaybackModeAction::SetStreaming(!current));
                let Ok(transition) = transition else {
                    self.show_streaming_repeat_conflict();
                    return Vec::new();
                };
                let s = self.settings_mut();
                s.draft.autoplay_streaming = transition.state.autoplay_streaming;
                Vec::new()
            }
            Field::StreamingMode => {
                let s = self.settings_mut();
                let next = s.draft.streaming_mode.cycled(dir >= 0);
                s.draft.streaming_mode = next;
                self.status.text = format!("{}: {}", "Curating style", next.label());
                Vec::new()
            }
            Field::AlbumArtQuality => {
                let s = self.settings_mut();
                let next = s.draft.album_art_quality.cycled(dir >= 0);
                s.draft.album_art_quality = next;
                self.status.text = format!("{}: {}", "Album art quality", next.label());
                Vec::new()
            }
            Field::AudioBackend => {
                self.status.text = "Audio backend: mpv".to_owned();
                Vec::new()
            }
            Field::LongFormSeekOptimization => {
                let s = self.settings_mut();
                s.draft.long_form_seek_optimization =
                    s.draft.long_form_seek_optimization.cycled(dir >= 0);
                Vec::new()
            }
            Field::Language => Vec::new(),
            Field::Normalize => self.settings_preview_normalize(),
            Field::Speed => self.settings_preview_speed(dir),
            Field::SeekInterval => {
                let s = self.settings_mut();
                s.draft.seek_seconds = settings::clamp_seek_seconds(
                    s.draft.seek_seconds + f64::from(dir) * settings::SEEK_SECONDS_STEP,
                );
                // Stored only — affects the next seek key, nothing to push to mpv now.
                Vec::new()
            }
            Field::LocalCrossfade => {
                let s = self.settings_mut();
                s.draft.local_crossfade = s.draft.local_crossfade.nudge(dir.clamp(-1, 1) as i8);
                Vec::new()
            }
            Field::AnimFps => {
                let s = self.settings_mut();
                let next = (i32::from(s.draft.animations.fps)
                    + dir * i32::from(settings::ANIM_FPS_STEP))
                .clamp(
                    i32::from(crate::config::FPS_MIN),
                    i32::from(crate::config::FPS_MAX),
                );
                s.draft.animations.fps = next as u16;
                // Stored only — the main loop rebuilds the animation-tick interval from the saved
                // rate when Settings closes (it reads `config.animations.effective_fps()`).
                Vec::new()
            }
            Field::EqPreset => self.settings_preview_eq_preset(dir),
            Field::Band(i) => self.settings_preview_band(i, dir),
            Field::ThemePreset => {
                let s = self.settings_mut();
                let next = s.draft.theme.preset_enum().stepped(dir);
                s.draft.theme.set_preset(next);
                self.theme = s.draft.theme.normalized();
                self.status.text = format!("{}: {}", "Theme", next.label());
                Vec::new()
            }
            // Toggle the background between the preset's color and "no color" (transparent).
            // Mirrors the color editor's live-preview path so the change shows immediately.
            Field::BackgroundNone => {
                let s = self.settings_mut();
                if s.draft.theme.is_role_transparent(ThemeRole::Background) {
                    s.draft.theme.reset_role(ThemeRole::Background);
                } else {
                    let _ = s
                        .draft
                        .theme
                        .set_override(ThemeRole::Background, crate::theme::TRANSPARENT);
                }
                self.theme = s.draft.theme.normalized();
                Vec::new()
            }
            // Animation toggles: flip the mapped flag in the draft. The single `anim_flag`
            // mapping keeps these 41 flags (master + 40 effects) in lock-step across
            // display/toggle/persist; the UI
            // takes effect immediately because the player reads `config.animations` each frame
            // and the draft is what's live while the screen is open (committed on close).
            Field::AnimMaster
            | Field::AnimTitle
            | Field::AnimHeart
            | Field::AnimSeekbar
            | Field::AnimSpinner
            | Field::AnimEqBars
            | Field::AnimControls
            | Field::AnimBorder
            | Field::AnimTrackIntro
            | Field::AnimLyrics
            | Field::AnimToast
            | Field::AnimVolumeFlash
            | Field::AnimLikeBurst
            | Field::AnimSeekFlash
            | Field::AnimPauseFlash
            | Field::AnimErrorShake
            | Field::AnimSelection
            | Field::AnimStagger
            | Field::AnimCaret
            | Field::AnimTabs
            | Field::AnimPopupFade
            | Field::AnimActivity
            | Field::AnimAboutFx
            | Field::AnimTimeGlow
            | Field::AnimProgressSparkle
            | Field::AnimBorderChase
            | Field::AnimVisualizer => {
                let s = self.settings_mut();
                if let Some(flag) = field.anim_flag(&mut s.draft.animations) {
                    *flag = !*flag;
                }
                Vec::new()
            }
            Field::CookiesFile
            | Field::DownloadDir
            | Field::LocalMusicRoot
            | Field::AudioMpvOutput
            | Field::AudioMpvDevice
            | Field::AudioMpvCacheForward
            | Field::AudioMpvCacheBack
            | Field::ThemeColor(_)
            | Field::ExportPersonalData
            | Field::ResetKeybindings
            | Field::ResetAll
            | Field::About
            | Field::AudioOutput
            | Field::DjAiSignIn => Vec::new(),
        }
    }

    /// Enter (Enter key): start editing a text field, or flip a toggle.
    pub(in crate::app) fn settings_activate(&mut self) -> Vec<Cmd> {
        let Some(field) = self.settings.as_ref().and_then(|s| s.current_field()) else {
            return Vec::new();
        };
        match field.kind() {
            FieldKind::Text => {
                let st = self.settings_mut();
                if let Field::ThemeColor(role) = field {
                    st.draft.theme.ensure_override_for_edit(role);
                }
                st.text_cursor = Self::settings_text_buf(st)
                    .map_or_else(TextCursor::default, |buf| TextCursor::at_end(buf));
                st.editing_text = true;
                self.dirty = true;
                Vec::new()
            }
            FieldKind::Toggle => self.settings_change(1),
            FieldKind::Select if field == Field::LongFormSeekOptimization => {
                self.settings_change(1)
            }
            FieldKind::Button => match field {
                Field::AudioOutput => self.open_audio_output_picker(),
                Field::ExportPersonalData => self.start_personal_export_to_downloads(),
                Field::ResetKeybindings => {
                    self.settings_request_confirm(SettingsConfirm::ResetKeybindings);
                    Vec::new()
                }
                Field::ResetAll => {
                    self.settings_request_confirm(SettingsConfirm::ResetAll);
                    Vec::new()
                }
                Field::DjAiSignIn => self.settings_launch_djai_sign_in(),
                Field::About => {
                    self.overlays.about_visible = true;
                    self.dirty = true;
                    Vec::new()
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }
}
