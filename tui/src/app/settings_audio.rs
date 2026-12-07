//! Admission-atomic audio previews and Settings saves.
//!
//! Settings audio controls are audible previews, but their draft projection is valid only after
//! the corresponding mpv command enters the player lane. Saving follows the same rule for the
//! complete speed/filter batch: the screen stays open and config stays untouched on rejection.

use super::*;

#[derive(Clone, Copy, PartialEq)]
struct SettingsAudioSnapshot {
    speed: f64,
    seek_seconds: f64,
    preset: EqPreset,
    bands: [f64; eq::BANDS],
    normalize: bool,
}

impl SettingsAudioSnapshot {
    fn from_draft(draft: &SettingsDraft) -> Self {
        Self {
            speed: draft.speed,
            seek_seconds: draft.seek_seconds,
            preset: draft.eq_preset,
            bands: draft.eq_bands,
            normalize: draft.normalize,
        }
    }

    fn from_live(app: &App) -> Self {
        Self {
            speed: app.playback.speed,
            seek_seconds: app.audio.seek_seconds,
            preset: app.audio.preset,
            bands: app.audio.bands,
            normalize: app.audio.normalize,
        }
    }

    fn apply_to(self, draft: &mut SettingsDraft) {
        draft.speed = self.speed;
        draft.seek_seconds = self.seek_seconds;
        draft.eq_preset = self.preset;
        draft.eq_bands = self.bands;
        draft.normalize = self.normalize;
    }

    fn filter(self) -> String {
        eq::build_af_string(&self.bands, self.normalize).unwrap_or_default()
    }
}

#[derive(Clone)]
pub struct SettingsAudioPreviewPlan {
    expected_draft: SettingsAudioSnapshot,
    expected_live: SettingsAudioSnapshot,
    next: SettingsAudioSnapshot,
}

#[derive(Clone)]
pub struct SettingsSavePlan {
    expected_draft: SettingsAudioSnapshot,
    expected_live: SettingsAudioSnapshot,
    expected_settings: Vec<u8>,
    settings: Box<SettingsState>,
    exit: SettingsSaveExit,
}

#[derive(Clone, Copy)]
enum SettingsSaveExit {
    Close,
    Home,
    Navigate(Mode),
    MusicSource(MusicSource),
    Lyrics,
    Quit,
}

impl App {
    pub(in crate::app) fn settings_preview_normalize(&self) -> Vec<Cmd> {
        let Some(expected) = self.settings_audio_draft() else {
            return Vec::new();
        };
        let next = SettingsAudioSnapshot {
            normalize: !expected.normalize,
            ..expected
        };
        self.settings_audio_intent(
            "settings_normalize_preview",
            PlayerCmd::SetAudioFilter(next.filter()),
            expected,
            next,
        )
    }

    pub(in crate::app) fn settings_preview_speed(&self, dir: i32) -> Vec<Cmd> {
        let Some(expected) = self.settings_audio_draft() else {
            return Vec::new();
        };
        let speed = settings::clamp_speed(expected.speed + f64::from(dir) * settings::SPEED_STEP);
        let next = SettingsAudioSnapshot { speed, ..expected };
        self.settings_audio_intent(
            "settings_speed_preview",
            PlayerCmd::SetProperty {
                name: "speed".to_owned(),
                value: serde_json::Value::from(speed),
            },
            expected,
            next,
        )
    }

    pub(in crate::app) fn settings_preview_eq_preset(&self, dir: i32) -> Vec<Cmd> {
        let Some(expected) = self.settings_audio_draft() else {
            return Vec::new();
        };
        let preset = if expected.preset == EqPreset::Custom {
            EqPreset::Flat
        } else {
            let current = EqPreset::CYCLE
                .iter()
                .position(|preset| *preset == expected.preset)
                .unwrap_or(0);
            let count = EqPreset::CYCLE.len();
            let next = if dir >= 0 {
                (current + 1) % count
            } else {
                (current + count - 1) % count
            };
            EqPreset::CYCLE[next]
        };
        let next = SettingsAudioSnapshot {
            preset,
            bands: preset.gains(),
            ..expected
        };
        self.settings_audio_intent(
            "settings_eq_preset_preview",
            PlayerCmd::SetAudioFilter(next.filter()),
            expected,
            next,
        )
    }

    /// Adjust one EQ band. A labeled chain can use mpv's glitch-free `af-command`; crossing
    /// between a flat and active chain must rebuild the complete filter string.
    pub(in crate::app) fn settings_preview_band(&self, index: usize, dir: i32) -> Vec<Cmd> {
        let Some(expected) = self.settings_audio_draft() else {
            return Vec::new();
        };
        let Some(current_gain) = expected.bands.get(index).copied() else {
            return Vec::new();
        };
        let was_active = expected.bands.iter().any(|gain| gain.abs() > f64::EPSILON);
        let gain = settings::clamp_band(current_gain + f64::from(dir) * settings::BAND_GAIN_STEP);
        let mut bands = expected.bands;
        bands[index] = gain;
        let next = SettingsAudioSnapshot {
            preset: EqPreset::Custom,
            bands,
            ..expected
        };
        let now_active = bands.iter().any(|gain| gain.abs() > f64::EPSILON);
        let command = if was_active && now_active {
            PlayerCmd::AfCommand {
                label: eq::band_label(index),
                param: "gain".to_owned(),
                value: format!("{gain}"),
            }
        } else {
            PlayerCmd::SetAudioFilter(next.filter())
        };
        self.settings_audio_intent("settings_eq_band_preview", command, expected, next)
    }

    /// Prepare one indivisible save transaction. The accepted commit owns all visible/config
    /// changes and follow-up effects; rejection therefore leaves the Settings session intact.
    pub(in crate::app) fn close_settings(&mut self) -> Vec<Cmd> {
        self.prepare_settings_save(SettingsSaveExit::Close)
    }

    pub(in crate::app) fn close_settings_for_home(&mut self) -> Vec<Cmd> {
        self.prepare_settings_save(SettingsSaveExit::Home)
    }

    pub(in crate::app) fn close_settings_for_navigation(&mut self, mode: Mode) -> Vec<Cmd> {
        self.prepare_settings_save(SettingsSaveExit::Navigate(mode))
    }

    pub(in crate::app) fn close_settings_for_source(&mut self, source: MusicSource) -> Vec<Cmd> {
        self.prepare_settings_save(SettingsSaveExit::MusicSource(source))
    }

    pub(in crate::app) fn close_settings_for_lyrics(&mut self) -> Vec<Cmd> {
        self.prepare_settings_save(SettingsSaveExit::Lyrics)
    }

    pub(in crate::app) fn close_settings_for_quit(&mut self) -> Vec<Cmd> {
        self.prepare_settings_save(SettingsSaveExit::Quit)
    }

    fn prepare_settings_save(&mut self, exit: SettingsSaveExit) -> Vec<Cmd> {
        let Some(current) = self.settings.as_deref() else {
            self.mode = Mode::Player;
            self.dirty = true;
            return self.settings_save_exit(exit);
        };
        // The player batch exists so committed audio settings never diverge from live
        // playback. With no usable mpv there is no live player to diverge from and the
        // admission would never resolve, trapping every exit on the Settings screen.
        if self.playback_tool_missing() {
            let mut follow_ups = self.apply_settings_save(current.clone());
            follow_ups.extend(self.settings_save_exit(exit));
            return follow_ups;
        }
        let draft = SettingsAudioSnapshot::from_draft(&current.draft);
        let plan = SettingsSavePlan {
            expected_draft: draft,
            expected_live: SettingsAudioSnapshot::from_live(self),
            expected_settings: settings_projection(&self.config, current),
            settings: Box::new(current.clone()),
            exit,
        };
        let commands = vec![
            PlayerCmd::SetProperty {
                name: "speed".to_owned(),
                value: serde_json::Value::from(draft.speed),
            },
            PlayerCmd::SetAudioFilter(draft.filter()),
        ];
        vec![Cmd::PlayerControl(PlayerControl::Intent(Box::new(
            PlayerIntent::batch(
                "settings_save",
                commands,
                PlayerCommit::SettingsSave(Box::new(plan)),
            ),
        )))]
    }

    fn settings_save_exit(&mut self, exit: SettingsSaveExit) -> Vec<Cmd> {
        match exit {
            SettingsSaveExit::Close => Vec::new(),
            SettingsSaveExit::Home => self.go_home(),
            SettingsSaveExit::Navigate(mode) => self.navigate_to(mode),
            SettingsSaveExit::MusicSource(source) => self.open_music_source(source),
            SettingsSaveExit::Lyrics => self.open_lyrics_tab(),
            SettingsSaveExit::Quit => self.quit_app(),
        }
    }

    /// The admission gate's premise (a live player) only holds when mpv can spawn at all.
    /// `runtime_tool_checks` keeps unit tests independent of the developer machine's PATH.
    fn playback_tool_missing(&self) -> bool {
        self.runtime_tool_checks && crate::deps::missing().contains(&"mpv")
    }

    pub(in crate::app) fn commit_settings_audio_preview(
        &mut self,
        plan: SettingsAudioPreviewPlan,
    ) -> Vec<Cmd> {
        if !self.settings_audio_preview_is_current(&plan) {
            tracing::warn!("ignored stale Settings audio preview commit");
            return Vec::new();
        }
        if let Some(current) = self.settings.as_deref_mut() {
            plan.next.apply_to(&mut current.draft);
        }
        self.dirty = true;
        Vec::new()
    }

    pub(in crate::app) fn commit_settings_save_plan(&mut self, plan: SettingsSavePlan) -> Vec<Cmd> {
        if !self.settings_save_is_current(&plan) {
            tracing::warn!("ignored stale Settings save commit");
            return Vec::new();
        }
        let mut follow_ups = self.apply_settings_save(*plan.settings);
        follow_ups.extend(self.settings_save_exit(plan.exit));
        follow_ups
    }

    pub(in crate::app) fn settings_audio_preview_is_current(
        &self,
        plan: &SettingsAudioPreviewPlan,
    ) -> bool {
        self.settings_audio_plan_is_current(plan.expected_draft, plan.expected_live)
    }

    pub(in crate::app) fn settings_save_is_current(&self, plan: &SettingsSavePlan) -> bool {
        self.mode == Mode::Settings
            && self.settings.as_deref().is_some_and(|current| {
                SettingsAudioSnapshot::from_draft(&current.draft) == plan.expected_draft
                    && SettingsAudioSnapshot::from_live(self) == plan.expected_live
                    && settings_projection(&self.config, current) == plan.expected_settings
            })
    }

    fn settings_audio_intent(
        &self,
        label: &'static str,
        command: PlayerCmd,
        expected_draft: SettingsAudioSnapshot,
        next: SettingsAudioSnapshot,
    ) -> Vec<Cmd> {
        vec![Cmd::PlayerControl(PlayerControl::Intent(Box::new(
            PlayerIntent::one(
                label,
                command,
                PlayerCommit::SettingsAudioPreview(Box::new(SettingsAudioPreviewPlan {
                    expected_draft,
                    expected_live: SettingsAudioSnapshot::from_live(self),
                    next,
                })),
            ),
        )))]
    }

    fn settings_audio_draft(&self) -> Option<SettingsAudioSnapshot> {
        self.settings
            .as_deref()
            .map(|state| SettingsAudioSnapshot::from_draft(&state.draft))
    }

    fn settings_audio_plan_is_current(
        &self,
        expected_draft: SettingsAudioSnapshot,
        expected_live: SettingsAudioSnapshot,
    ) -> bool {
        self.mode == Mode::Settings
            && self.settings_audio_draft() == Some(expected_draft)
            && SettingsAudioSnapshot::from_live(self) == expected_live
    }
}

fn settings_projection(config: &Config, state: &SettingsState) -> Vec<u8> {
    let mut projected = config.clone();
    state.draft.apply_to(&mut projected);
    projected.keybindings = state.keymap.to_overrides();
    projected.mouse_bindings = state.mousemap.to_overrides();
    serde_json::to_vec(&projected).expect("Settings config projection must serialize")
}

#[cfg(test)]
mod tests;
