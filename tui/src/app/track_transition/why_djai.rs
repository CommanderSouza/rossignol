//! Queue-admission projections for per-track recommendation provenance.

use super::*;

#[derive(Clone, Copy)]
pub(in crate::app) struct RecommendationQueuedCommit {
    pub(in crate::app) added: usize,
    pub(in crate::app) streaming_refill: bool,
}

impl App {
    /// Load a caller-prepared queue mutation as one admission transaction. Play-now and idle
    /// enqueue use this after inspecting their typed capacity outcome; screen selection,
    /// provenance, and caller-owned romanization remain deferred with the queue and player load.
    pub(in crate::app) fn load_prepared_queue_mutation(
        &mut self,
        mutation: QueueMutationPlan,
        requested_songs: Vec<Song>,
        accepted_manual_count: usize,
    ) -> Vec<Cmd> {
        let manual_video_ids = requested_songs
            .iter()
            .take(accepted_manual_count)
            .map(|song| song.video_id.clone())
            .collect();
        self.prepare_queue_mutation_track_transition(
            mutation,
            TrackPostCommit {
                player_mode: true,
                why_djai: Some(crate::app::why_djai::WhyDjAiCommit::Forget(
                    manual_video_ids,
                )),
                ..TrackPostCommit::default()
            },
            None,
        )
    }

    /// Admission-atomic idle enqueue for autoplay and DJAI. A rejected player intent changes
    /// neither queue/provenance nor the success toast and streaming circuit-breaker projection.
    pub(in crate::app) fn load_prepared_recommendation_queue_mutation(
        &mut self,
        mutation: QueueMutationPlan,
        why_djai: Vec<crate::app::why_djai::WhyDjAiPick>,
        added: usize,
        streaming_refill: bool,
    ) -> Vec<Cmd> {
        self.prepare_queue_mutation_track_transition(
            mutation,
            TrackPostCommit {
                why_djai: Some(crate::app::why_djai::WhyDjAiCommit::Upsert(why_djai)),
                recommendation_queued: Some(RecommendationQueuedCommit {
                    added,
                    streaming_refill,
                }),
                ..TrackPostCommit::default()
            },
            None,
        )
    }

    pub(super) fn commit_why_djai_post_commit(&mut self, post_commit: &mut TrackPostCommit) {
        if let Some(commit) = post_commit.why_djai.take() {
            match commit {
                crate::app::why_djai::WhyDjAiCommit::Clear => self.clear_why_djai(),
                crate::app::why_djai::WhyDjAiCommit::Forget(video_ids) => {
                    self.forget_why_djai_ids(video_ids.iter().map(String::as_str));
                }
                crate::app::why_djai::WhyDjAiCommit::Replace(picks) => {
                    self.replace_why_djai_picks(&picks);
                }
                crate::app::why_djai::WhyDjAiCommit::Upsert(picks) => {
                    self.upsert_why_djai_picks(&picks);
                }
            }
        }
        if let Some(commit) = post_commit.recommendation_queued.take() {
            self.commit_recommendation_queue_success(commit.added, commit.streaming_refill);
        }
    }
}
