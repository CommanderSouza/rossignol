//! Session-only per-track WhyDjAi provenance for the native App owner.
//!
//! Producer paths normalize untrusted model metadata here, then commit it only after the
//! corresponding queue mutation is accepted. Rendering and input use the narrow accessors below
//! instead of reaching into the ledger directly.

use super::*;
use crate::why_djai::WhyDjAiModel;

pub(crate) const DJAI_SLOT: &str = "dj_ai";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WhyDjAiPick {
    pub(crate) video_id: String,
    pub(crate) model: WhyDjAiModel,
}

impl WhyDjAiPick {
    pub(crate) fn new(video_id: impl Into<String>, model: WhyDjAiModel) -> Self {
        Self {
            video_id: video_id.into(),
            model,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PendingWhyDjAiBatch {
    pub(crate) request_id: u64,
    pub(crate) seed_video_id: String,
    pub(crate) mode: StreamingMode,
    pub(crate) detailed: Vec<WhyDjAiPick>,
}

#[derive(Debug, Clone)]
pub(crate) enum WhyDjAiCommit {
    Clear,
    Forget(Vec<String>),
    Replace(Vec<WhyDjAiPick>),
    Upsert(Vec<WhyDjAiPick>),
}

pub(crate) fn streaming_origin_model(mode: StreamingMode) -> WhyDjAiModel {
    WhyDjAiModel {
        slot: match mode {
            StreamingMode::Focused => "Focused",
            StreamingMode::Balanced => "Balanced",
            StreamingMode::Discovery => "Discovery",
        }
        .to_owned(),
        reasons: Vec::new(),
        confidence: None,
    }
}

pub(crate) fn dj_ai_origin_model() -> WhyDjAiModel {
    WhyDjAiModel {
        slot: DJAI_SLOT.to_owned(),
        reasons: Vec::new(),
        confidence: None,
    }
}

pub(crate) fn model_from_ai_pick(pick: &AiPick, confidence: Option<f32>) -> WhyDjAiModel {
    let slot = pick
        .role
        .as_deref()
        .filter(|role| is_known_role(role))
        .unwrap_or(DJAI_SLOT)
        .to_owned();
    let mut reasons = Vec::with_capacity(pick.reasons.len().min(7));
    for reason in &pick.reasons {
        if is_known_reason(reason) && !reasons.contains(reason) {
            reasons.push(reason.clone());
        }
    }
    let confidence = confidence
        .filter(|value| value.is_finite())
        .and_then(|value| serde_json::Number::from_f64(f64::from(value.clamp(0.0, 1.0))));
    WhyDjAiModel {
        slot,
        reasons,
        confidence,
    }
}

fn is_known_role(role: &str) -> bool {
    matches!(
        role,
        "core" | "bridge" | "adjacent" | "discovery" | "stabilizer" | "recovery"
    )
}

fn is_known_reason(reason: &str) -> bool {
    matches!(reason, "co" | "tr" | "u" | "nov" | "cont" | "comp" | "m")
}

pub(crate) fn models_for_songs(
    songs: &[Song],
    detailed: &[WhyDjAiPick],
    default: &WhyDjAiModel,
) -> Vec<WhyDjAiPick> {
    songs
        .iter()
        .map(|song| {
            let model = detailed
                .iter()
                .rev()
                .find(|pick| pick.video_id == song.video_id)
                .map_or_else(|| default.clone(), |pick| pick.model.clone());
            WhyDjAiPick::new(song.video_id.clone(), model)
        })
        .collect()
}

impl App {
    pub(crate) fn why_djai_for(&self, video_id: &str) -> Option<&WhyDjAiModel> {
        self.why_djai.get(video_id)
    }

    pub(crate) fn why_djai_target_song(&self) -> Option<(&Song, &WhyDjAiModel)> {
        let video_id = self.overlays.why_djai_video_id.as_deref()?;
        if self.overlays.why_djai_queue_revision != Some(self.queue.rev()) {
            return None;
        }
        let queue_index = self.overlays.why_djai_queue_index?;
        let song = self
            .queue
            .song_at_cursor(queue_index)
            .filter(|song| song.video_id == video_id)?;
        Some((song, self.why_djai.get(video_id)?))
    }

    pub(in crate::app) fn open_why_djai_at(&mut self, queue_index: usize) {
        let Some(video_id) = self
            .queue
            .song_at_cursor(queue_index)
            .map(|song| song.video_id.clone())
        else {
            self.status.kind = StatusKind::Info;
            self.status.text = crate::i18n::why_djai::no_provenance().to_owned();
            self.dirty = true;
            return;
        };
        if self.why_djai.contains(&video_id) {
            self.cancel_seekbar_scrub();
            self.interaction.drag_selection = None;
            self.interaction.drag_scrollbar = None;
            self.interaction.ai_transcript_drag = None;
            self.overlays.why_djai_video_id = Some(video_id);
            self.overlays.why_djai_queue_index = Some(queue_index);
            self.overlays.why_djai_queue_revision = Some(self.queue.rev());
        } else {
            self.status.kind = StatusKind::Info;
            self.status.text = crate::i18n::why_djai::no_provenance().to_owned();
        }
        self.dirty = true;
    }

    pub(in crate::app) fn open_selected_why_djai(&mut self) {
        let queue_index = if self.queue_popup.open {
            Some(self.queue_popup.cursor)
        } else if self.queue.current().is_some() {
            Some(self.queue.cursor_pos())
        } else {
            None
        };
        if let Some(queue_index) = queue_index {
            self.open_why_djai_at(queue_index);
        } else {
            self.status.kind = StatusKind::Info;
            self.status.text = crate::i18n::why_djai::no_provenance().to_owned();
            self.dirty = true;
        }
    }

    pub(in crate::app) fn close_why_djai(&mut self) {
        self.overlays.why_djai_queue_index = None;
        self.overlays.why_djai_queue_revision = None;
        if self.overlays.why_djai_video_id.take().is_some() {
            self.dirty = true;
        }
    }

    pub(in crate::app) fn upsert_why_djai_picks(&mut self, picks: &[WhyDjAiPick]) {
        if self.why_djai.upsert_many(
            picks
                .iter()
                .map(|pick| (pick.video_id.clone(), pick.model.clone())),
        ) {
            self.dirty = true;
        }
    }

    pub(in crate::app) fn forget_why_djai_ids<'a>(
        &mut self,
        video_ids: impl IntoIterator<Item = &'a str>,
    ) {
        if self.why_djai.forget_many(video_ids) {
            self.dirty = true;
        }
    }

    pub(in crate::app) fn clear_why_djai(&mut self) {
        if self.why_djai.clear() {
            self.dirty = true;
        }
        self.close_why_djai();
    }

    pub(in crate::app) fn replace_why_djai_picks(&mut self, picks: &[WhyDjAiPick]) {
        let live: Vec<(String, WhyDjAiModel)> = self
            .queue
            .ordered_iter()
            .filter_map(|song| {
                picks
                    .iter()
                    .rev()
                    .find(|pick| pick.video_id == song.video_id)
                    .map(|pick| (song.video_id.clone(), pick.model.clone()))
            })
            .collect();
        if self.why_djai.replace(live) {
            self.dirty = true;
        }
        self.close_why_djai();
    }

    pub(in crate::app) fn reconcile_why_djai(&mut self) {
        let changed = self.why_djai.retain_video_ids(
            self.queue.rev(),
            self.queue.ordered_iter().map(|song| song.video_id.as_str()),
        );
        let target_is_live = self
            .overlays
            .why_djai_video_id
            .as_deref()
            .is_none_or(|video_id| {
                self.overlays.why_djai_queue_revision == Some(self.queue.rev())
                    && self.overlays.why_djai_queue_index.is_some_and(|index| {
                        self.queue
                            .song_at_cursor(index)
                            .is_some_and(|song| song.video_id == video_id)
                    })
                    && self.why_djai.contains(video_id)
            });
        if !target_is_live {
            self.overlays.why_djai_video_id = None;
            self.overlays.why_djai_queue_index = None;
            self.overlays.why_djai_queue_revision = None;
        }
        if changed || !target_is_live {
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests;
