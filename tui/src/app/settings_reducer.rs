//! Settings-screen reducer arms: draft navigation, per-field value cycling, and save/cancel.
use super::*;

mod commit;
mod navigation;
mod persist_text;

fn draft_toggle_flag(field: Field, draft: &mut SettingsDraft) -> Option<&mut bool> {
    Some(match field {
        Field::SkipNonMusic => &mut draft.skip_non_music,
        Field::LocalIncludeDownloadDir => &mut draft.local_include_download_dir,
        Field::LocalMusicRootRecursive => &mut draft.local_music_root_recursive,
        Field::AutoplayOnStart => &mut draft.autoplay_on_start,
        Field::EnqueueNext => &mut draft.enqueue_next,
        Field::Gapless => &mut draft.gapless,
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
            autoplay_on_start: self.config.effective_autoplay_on_start(),
            enqueue_next: self.config.effective_enqueue_next(),
            speed: self.playback.speed,
            seek_seconds: self.audio.seek_seconds,
            gapless: self.config.effective_gapless(),
            skip_non_music: self.config.streaming.effective_skip_non_music(),
            audio_mpv_output: self.config.audio.mpv.output.clone().unwrap_or_default(),
            audio_mpv_device: self.config.audio.mpv.device.clone().unwrap_or_default(),
            audio_mpv_cache_forward: self.config.audio.mpv.cache_forward.clone(),
            audio_mpv_cache_back: self.config.audio.mpv.cache_back.clone(),
            autoplay_streaming: self.autoplay_streaming,
            streaming_mode: self.config.streaming.mode,
            eq_preset: self.audio.preset,
            eq_bands: self.audio.bands,
            normalize: self.audio.normalize,
            ai_enabled: self.config.effective_ai_enabled(),
        };
        self.settings = Some(Box::new(SettingsState {
            tab: SettingsTab::General,
            row: 0,
            draft,
            editing_text: false,
            text_cursor: TextCursor::default(),
        }));
        self.mode = Mode::Settings;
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
        // The literal arrows / Enter / Esc / Backspace are always honored, on top of the
        // fixed Settings bindings.
        let action = self
            .keymap
            .action(KeyContext::Settings, k.into())
            .or_else(|| Self::settings_safety_action(k));
        // Page and jump keys scroll the view itself (the field list's detail rows); ↑/↓ keep walking the selection.
        if let Some(
            scroll @ (Action::PageUp | Action::PageDown | Action::JumpTop | Action::JumpBottom),
        ) = action
            && self.settings_scroll_view(scroll)
        {
            return Vec::new();
        }
        if matches!(
            action,
            Some(Action::Confirm | Action::ChangeDecrease | Action::ChangeIncrease)
        ) && self.settings_reveal_hidden_cursor()
        {
            return Vec::new();
        }
        match action {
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
            Some(Action::ChangeDecrease) => self.settings_change(-1),
            Some(Action::ChangeIncrease) => self.settings_change(1),
            Some(Action::Confirm) => self.settings_activate(),
            _ => Vec::new(),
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
            Field::SkipNonMusic
            | Field::LocalIncludeDownloadDir
            | Field::LocalMusicRootRecursive
            | Field::AutoplayOnStart
            | Field::EnqueueNext
            | Field::Gapless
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
            Field::EqPreset => self.settings_preview_eq_preset(dir),
            Field::Band(i) => self.settings_preview_band(i, dir),
            Field::CookiesFile
            | Field::DownloadDir
            | Field::LocalMusicRoot
            | Field::AudioMpvOutput
            | Field::AudioMpvDevice
            | Field::AudioMpvCacheForward
            | Field::AudioMpvCacheBack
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
                st.text_cursor = Self::settings_text_buf(st)
                    .map_or_else(TextCursor::default, |buf| TextCursor::at_end(buf));
                st.editing_text = true;
                self.dirty = true;
                Vec::new()
            }
            FieldKind::Toggle => self.settings_change(1),
            FieldKind::Button => match field {
                Field::AudioOutput => self.open_audio_output_picker(),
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
