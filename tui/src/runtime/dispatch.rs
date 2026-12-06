//! Dispatch reducer commands to runtime-owned actors and background jobs.

use super::*;
use crate::app::FetchCmd;

mod data;
mod download;
mod local;
mod services;

impl RuntimeHandles {
    pub fn dispatch(&mut self, app: &mut App, cmd: Cmd) {
        self.background_tasks.reap_finished();
        if let Some(component) = read_only::durable_mutation_component(&cmd) {
            let reason = durable_mutation_rejection_reason(self.persistence_read_only.as_ref());
            if let Some(reason) = reason {
                for follow_up in read_only::reject_mutation(app, &cmd, component, &reason) {
                    self.dispatch(app, follow_up);
                }
                return;
            }
        }
        match cmd {
            Cmd::PlayerControl(PlayerControl::Restart { restore }) => {
                self.handle_player_transport_closed(app, restore);
            }
            Cmd::PlayerControl(PlayerControl::Intent(intent)) => {
                self.dispatch_player_intent(app, intent);
            }
            Cmd::Search(search_cmd) => self.dispatch_search(app, search_cmd),
            // Persist: hand the persistence actor an owned snapshot (or clear one). Cloning a
            // store is a couple ms of memcpy at worst; the fsync it replaces on this task was
            // 5-50ms. The marker variants clone the live snapshot from `app` here; `Config`
            // carries its own owned snapshot.
            Cmd::Persist(p) => {
                let result = persist_delivery::admit(&self.persist, app, p);
                report_actor_delivery(app, "persistence", result);
            }
            Cmd::Data(cmd) => self.dispatch_data(cmd),
            Cmd::Download(cmd) => self.dispatch_download(app, cmd),
            Cmd::Local(cmd) => self.dispatch_local(cmd),
            Cmd::Fetch(FetchCmd::Lyrics(request)) => {
                if !report_actor_delivery(app, "lyrics", self.lyrics_handle.fetch(request)) {
                    recover_actor_rejection(app, ActorRejectionRecovery::Lyrics);
                }
            }
            Cmd::Fetch(FetchCmd::SponsorBlock(request)) => {
                // A rejected fetch only means no segments for this track.
                let _ = report_actor_delivery(
                    app,
                    "sponsorblock",
                    self.sponsorblock_handle.fetch(request),
                );
            }
            Cmd::FetchArtwork { video_id, source } => {
                if !report_actor_delivery(
                    app,
                    "artwork",
                    self.artwork_handle.fetch(video_id, source),
                ) {
                    recover_actor_rejection(app, ActorRejectionRecovery::Artwork);
                }
            }
            Cmd::Resolve {
                video_id,
                watch_url,
            } => {
                let result = self.resolver_handle.resolve(video_id.clone(), watch_url);
                for follow_up in settle_resolver_admission(app, video_id, result) {
                    self.dispatch(app, follow_up);
                }
            }
            Cmd::ResolveForSelfHeal {
                video_id,
                watch_url,
            } => {
                let result = self
                    .resolver_handle
                    .resolve_for_self_heal(video_id.clone(), watch_url);
                for follow_up in settle_resolver_admission(app, video_id, result) {
                    self.dispatch(app, follow_up);
                }
            }
            Cmd::YtdlpSelfHeal { video_id, tools } => {
                // Off-loop: an update check downloads up to ~40 MiB. Progress rides the
                // same Tools status-line events as the maintainer; the verdict returns
                // as Msg::YtdlpHealResult for the reducer's retry-or-skip decision.
                let emitter = self.background_tasks.emitter(self.worker_tx.clone());
                self.background_tasks
                    .spawn_cancellable("ytdlp_self_heal", async move {
                        let progress_emitter = emitter.clone();
                        crate::tools::ytdlp::clear_probe_cache();
                        let outcome = crate::tools::ytdlp::rollback_or_check_and_update(
                            &tools,
                            &move |event| {
                                progress_emitter.emit(RuntimeEvent::Tools(event));
                            },
                            "playback self-heal",
                        )
                        .await;
                        let updated = matches!(
                            outcome,
                            crate::tools::ytdlp::UpdateOutcome::Installed { .. }
                        );
                        emitter
                            .emit_terminal(RuntimeEvent::App(Msg::YtdlpHealResult {
                                video_id,
                                updated,
                            }))
                            .await;
                    });
            }
            Cmd::AskAi { prompt, context } => self.handle_ai_ask(app, prompt, context),
            Cmd::ResolveTrack { seq, query, config } => {
                self.handle_track_resolve(app, seq, query, config);
            }
            Cmd::AiRerank {
                request_id,
                seed_video_id,
                prompt,
            } => self.handle_ai_rerank(app, request_id, seed_video_id, prompt),
            Cmd::SummarizeFeedback { digest } => self.handle_ai_feedback(app, digest),
            Cmd::StreamingFallback {
                request_id,
                seed,
                seed_video_id,
                exclude_ids,
                mode,
                config,
            } => self.handle_streaming_fallback(
                app,
                request_id,
                seed,
                seed_video_id,
                exclude_ids,
                mode,
                config,
            ),
            Cmd::StreamingPreflight {
                request_id,
                seed_video_id,
                picks,
                fallback,
                mode,
                config,
            } => self.handle_streaming_preflight(
                app,
                request_id,
                seed_video_id,
                picks,
                fallback,
                mode,
                config,
            ),
            Cmd::ReloadAi { assistant_enabled } => self.handle_ai_reload(app, assistant_enabled),
        }
    }
}
