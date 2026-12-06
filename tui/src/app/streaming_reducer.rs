//! Autoplay/streaming reducer methods.

use super::*;

/// A streaming/autoplay pipeline message: a prefetched/resolved direct URL, related-track
/// candidates, the metadata-preflighted picks, a fallback failure, and the DJAI reranker's
/// chosen picks. Bucketed under [`Msg::Streaming`] to keep the flat `Msg` lean. Constructed in
/// `runtime.rs` from the leaf `ApiEvent`/`ResolverEvent`/`AiEvent`; never imported by a leaf
/// actor (see `scripts/check-architecture.sh`).
pub enum StreamingMsg {
    /// A track's direct stream URL was prefetched (for instant skip).
    Resolved {
        video_id: String,
        stream_url: String,
        /// True only for a forced resolve started after the self-heal tool update.
        /// An older ordinary prefetch for the same track must never consume the heal latch.
        self_heal: bool,
    },
    /// Related tracks returned by the non-DJAI streaming fallback, each tagged with the source it
    /// came from (real YTM watch-playlist vs anonymous yt-dlp search) so the local engine can
    /// weight provenance and prefer the better source on dedup.
    Results {
        request_id: u64,
        seed_video_id: String,
        candidates: Vec<(Song, CandidateSource)>,
    },
    /// Final streaming picks after the API actor has run any needed metadata preflight. This is the
    /// last gate before enqueueing; it can drop risky public-YouTube candidates and top up from
    /// fallback picks.
    Preflighted {
        request_id: u64,
        seed_video_id: String,
        songs: Vec<Song>,
    },
    /// A final metadata-preflight request could not be admitted to the API actor. Kept separate
    /// from pool-fetch errors so only the exact pending generation can be settled.
    PreflightError {
        request_id: u64,
        seed_video_id: String,
        error: String,
    },
    /// The non-DJAI streaming fallback failed to fetch related tracks.
    Error {
        request_id: u64,
        seed_video_id: String,
        error: String,
    },
    /// The DJAI reranker's chosen picks (best-first), or empty on any failure. Each pick is an
    /// opaque pack `cid`; the reducer resolves cids→tracks via the stashed `cid_map`, validates
    /// against the shortlist, and tops up from the local pick.
    AiPicks {
        request_id: u64,
        seed_video_id: String,
        picks: Vec<AiPick>,
        /// The model's self-reported confidence in [0,1], if it returned one.
        conf: Option<f32>,
    },
    /// yt-dlp reported the configured YouTube cookies as expired or rotated while resolving.
    CookiesRejected,
}

impl From<StreamingMsg> for Msg {
    fn from(msg: StreamingMsg) -> Self {
        Msg::Streaming(msg)
    }
}

impl App {
    /// Handle the DJAI reranker's chosen streaming picks: resolve cids, validate
    /// against the shortlist, cache the ordering, and enqueue. Extracted verbatim from
    /// the `StreamingMsg::AiPicks` dispatch arm.
    pub(in crate::app) fn on_streaming_ai_picks(
        &mut self,
        request_id: u64,
        seed_video_id: String,
        picks: Vec<AiPick>,
        conf: Option<f32>,
    ) -> Vec<Cmd> {
        // Only consume `pending_rerank` when this result is for it (a stale/duplicate
        // message for some other seed leaves the current rerank untouched). When it does
        // match but the seed is no longer queued (the user skipped/cleared mid-think),
        // the chain still drops the stale rerank without enqueuing.
        let ours = self
            .streaming
            .pending_rerank
            .as_ref()
            .is_some_and(|p| p.request_id == request_id && p.seed_video_id == seed_video_id);
        if !ours {
            return Vec::new();
        }
        self.ai.thinking = false;
        self.dirty = true;
        if let Some(pending) = self.streaming.pending_rerank.take()
            && self.streaming_active()
            && self.streaming_seed_is_current(&seed_video_id)
        {
            if let Some(conf) = conf {
                tracing::debug!(
                    conf,
                    picks = picks.len(),
                    "streaming DJAI rerank confidence"
                );
            }
            // Resolve the model's opaque cids back to real tracks once, keeping its order. A cid
            // that is not in the pack is dropped here; the resolved pick metadata travels with
            // the id until the final queue-admission boundary.
            let mut resolved_ids = HashSet::new();
            let resolved: Vec<(String, AiPick)> = picks
                .iter()
                .filter_map(|p| {
                    let vid = pending
                        .cid_map
                        .iter()
                        .find(|m| m.cid == p.cid)?
                        .video_id
                        .clone();
                    (resolved_ids.insert(vid.clone())
                        && pending.shortlist.iter().any(|s| s.video_id == vid))
                    .then(|| (vid, p.clone()))
                })
                .collect();
            let ids: Vec<String> = resolved.iter().map(|(vid, _)| vid.clone()).collect();
            let roles: Vec<Option<String>> =
                resolved.iter().map(|(_, pick)| pick.role.clone()).collect();
            let recipe_ok =
                streaming::ai_roles_match_recipe(&roles, pending.mode, &self.config.streaming);
            let normalized_conf = conf
                .filter(|value| value.is_finite())
                .map(|value| value.clamp(0.0, 1.0));
            let effective_conf = if recipe_ok {
                normalized_conf
            } else {
                Some(normalized_conf.unwrap_or(0.35).min(0.40))
            };
            let ai_slots =
                streaming::ai_slots_for_confidence(self.config.streaming.ai.picks, effective_conf);
            let detailed: Vec<why_djai::WhyDjAiPick> = resolved
                .iter()
                .take(ai_slots)
                .map(|(video_id, pick)| {
                    why_djai::WhyDjAiPick::new(
                        video_id.clone(),
                        why_djai::model_from_ai_pick(pick, effective_conf),
                    )
                })
                .collect();
            let picks = streaming::merge_ai_picks_with_confidence(
                &ids,
                &pending.shortlist,
                &pending.local_pick,
                self.config.streaming.ai.picks,
                effective_conf,
            );
            // Cache the validated ordering so a rapid identical refill replays it without a
            // second call. Skip empty results (a failed rerank) so the next refill retries.
            if !ids.is_empty() && recipe_ok && effective_conf.unwrap_or(0.0) >= 0.45 {
                self.ai_cache_store(pending.cache_key, detailed.clone());
            }
            return self.extend_sanitized_streaming_with_details(
                request_id,
                &seed_video_id,
                picks,
                &pending.local_pick,
                detailed,
            );
        }
        self.cancel_pending_streaming_recommendation();
        Vec::new()
    }

    /// When autoplay is enabled and the queue runs low, fetch candidates for local scoring.
    pub(in crate::app) fn maybe_autoplay_extend(&mut self) -> Vec<Cmd> {
        self.autoplay_extend(false)
    }

    pub(in crate::app) fn force_autoplay_extend(&mut self) -> Vec<Cmd> {
        self.autoplay_extend_seeded(true, None)
    }

    pub(in crate::app) fn force_autoplay_extend_from(&mut self, seed: &Song) -> Vec<Cmd> {
        self.autoplay_extend_seeded(true, Some(seed))
    }

    fn autoplay_extend(&mut self, force: bool) -> Vec<Cmd> {
        self.autoplay_extend_seeded(force, None)
    }

    fn autoplay_extend_seeded(&mut self, force: bool, seed: Option<&Song>) -> Vec<Cmd> {
        // Queue mutations can call this again in the same owner turn, before the top-level
        // reducer's post-dispatch reconciliation. Retire that stale generation first so it does
        // not block the replacement request. A canceled in-flight request also gets this one
        // chance to bypass its own cooldown; the ordinary queue-length gate still applies.
        let replaced_stale_refill = self.reconcile_pending_streaming_recommendation();
        // `streaming_active()` (not the raw preference) so a top-up never fires in dedicated
        // Radio/Local Deck mode or while a live station plays; the shared planner's station
        // guard stays as a defensive backstop.
        // One refill in flight at a time: the pool fetch (`streaming.pending`) or, when the DJAI
        // reranks the fetched pool, that rerank call (`ai_thinking`).
        let refill_pending = self.streaming.pending
            || self.streaming.pending_rerank.is_some()
            || self.streaming.pending_why_djai.is_some()
            || self.streaming.pending_queue_revision.is_some();
        let Some(refill) = streaming::plan_autoplay_refill(
            self.streaming_active(),
            refill_pending,
            force,
            self.queue.remaining(),
            if replaced_stale_refill {
                None
            } else {
                self.streaming.last_extend.map(|t| t.elapsed())
            },
            seed.or_else(|| self.queue.current()),
        ) else {
            return Vec::new();
        };
        let exclude_ids = self.streaming_exclude_ids(&refill.seed_video_id);
        self.streaming.next_request_id = self.streaming.next_request_id.wrapping_add(1).max(1);
        let request_id = self.streaming.next_request_id;
        self.streaming.last_extend = Some(Instant::now());
        self.streaming.pending = true;
        self.streaming.pending_pool_request_id = Some(request_id);
        self.streaming.pending_queue_revision = Some(self.queue.rev());
        self.streaming.pending_detached_seed = seed
            .filter(|song| !self.queue.contains_video_id(&song.video_id))
            .map(|song| song.video_id.clone());
        self.status.text = "Autoplay: finding related tracks".to_owned();
        self.dirty = true;
        vec![Cmd::StreamingFallback {
            request_id,
            seed: refill.seed,
            seed_video_id: refill.seed_video_id,
            exclude_ids,
            mode: self.config.streaming.mode,
            config: self.config.effective_search(),
        }]
    }

    /// Store a resolved DJAI rerank ordering, pruning expired entries first so the map stays tiny.
    pub(in crate::app) fn ai_cache_store(&mut self, key: u64, picks: Vec<why_djai::WhyDjAiPick>) {
        self.streaming
            .ai_cache
            .retain(|_, (_, at)| at.elapsed() < AI_CACHE_TTL);
        self.streaming.ai_cache.insert(key, (picks, Instant::now()));
    }

    /// How many of the most recent session outcomes were skips, counting back from the newest
    /// until the first non-skip. `0` means the last track played through (the user is content).
    pub(in crate::app) fn streaming_skip_streak(&self) -> usize {
        self.streaming
            .session_events
            .iter()
            .rev()
            .take_while(|e| matches!(e.outcome, Outcome::Skip | Outcome::QuickSkip))
            .count()
    }

    pub(in crate::app) fn extend_queue_from_streaming(&mut self, songs: Vec<Song>) -> Vec<Cmd> {
        let origin = why_djai::streaming_origin_model(self.config.streaming.mode);
        let models = why_djai::models_for_songs(&songs, &[], &origin);
        self.extend_queue_with_why_djai(songs, models, true)
    }

    pub(in crate::app) fn extend_queue_from_dj_ai(&mut self, songs: Vec<Song>) -> Vec<Cmd> {
        if songs.is_empty() {
            return Vec::new();
        }
        let origin = why_djai::dj_ai_origin_model();
        let models = why_djai::models_for_songs(&songs, &[], &origin);
        self.extend_queue_with_why_djai(songs, models, false)
    }

    pub(in crate::app) fn extend_queue_with_preflight_why_djai(
        &mut self,
        songs: Vec<Song>,
        models: Vec<why_djai::WhyDjAiPick>,
    ) -> Vec<Cmd> {
        self.extend_queue_with_why_djai(songs, models, true)
    }

    fn extend_queue_with_why_djai(
        &mut self,
        songs: Vec<Song>,
        models: Vec<why_djai::WhyDjAiPick>,
        streaming_refill: bool,
    ) -> Vec<Cmd> {
        let requested = songs.len();
        let was_idle = self.prefetch.loaded_video_id.is_none();
        let (added, mut idle_plan) = if was_idle {
            let (plan, outcome) = self.queue.prepare_idle_enqueue(songs);
            debug_assert_eq!(outcome.requested(), requested);
            (outcome.added(), Some(plan))
        } else {
            (self.queue.extend(songs), None)
        };
        if added == 0 {
            return if streaming_refill {
                self.cancel_pending_streaming_recommendation();
                self.note_streaming_failure("Autoplay found no new tracks".to_owned())
            } else {
                self.status.kind = StatusKind::Error;
                self.status.text = "Queue is full".to_owned();
                self.dirty = true;
                Vec::new()
            };
        }
        let accepted_models: Vec<why_djai::WhyDjAiPick> = models.into_iter().take(added).collect();
        if let Some(plan) = idle_plan.take() {
            return self.load_prepared_recommendation_queue_mutation(
                plan,
                accepted_models,
                added,
                streaming_refill,
            );
        }
        self.commit_recommendation_queue_success(added, streaming_refill);
        self.upsert_why_djai_picks(&accepted_models);
        // Still playing: pre-resolve the now-known next track's stream so the EOF→next hop is
        // instant (mirrors load_song's peek-next prefetch).
        let mut cmds = Vec::new();
        if self.prefetch.enabled()
            && let Some(next) = self.queue.peek_next()
            && let Some(watch_url) = next.prefetch_target()
        {
            let video_id = next.video_id.clone();
            if !self.prefetch.resolved.contains_fresh(&video_id) {
                cmds.push(Cmd::Resolve {
                    video_id,
                    watch_url,
                });
            }
        }
        cmds
    }

    /// Project a successful recommendation append. Idle refills call this only from their
    /// admitted player transition; direct appends call it immediately after the queue mutation.
    pub(in crate::app) fn commit_recommendation_queue_success(
        &mut self,
        added: usize,
        streaming_refill: bool,
    ) {
        if streaming_refill {
            self.streaming.consecutive_failures = 0;
        }
        self.status.text = format!("Queued {added} track(s)");
        self.status.kind = StatusKind::Info;
        self.dirty = true;
    }

    /// Invalidate every async stage of the current autoplay refill. The actors may still deliver
    /// their already-admitted work, but the generation checks at each reducer boundary will drop
    /// those responses without consuming a newer same-seed request.
    pub(in crate::app) fn cancel_pending_streaming_recommendation(&mut self) {
        self.streaming.pending = false;
        self.streaming.pending_pool_request_id = None;
        self.streaming.pending_queue_revision = None;
        self.streaming.pending_detached_seed = None;
        let canceled_rerank = self.streaming.pending_rerank.take().is_some();
        self.streaming.pending_why_djai = None;
        if canceled_rerank {
            self.ai.thinking = false;
        }
    }

    pub(in crate::app) fn streaming_seed_is_current(&self, seed_video_id: &str) -> bool {
        self.queue.contains_video_id(seed_video_id)
            || self.streaming.pending_detached_seed.as_deref() == Some(seed_video_id)
    }

    /// Cancel an autoplay chain whose exact queue snapshot no longer exists. Returns whether a
    /// request was retired so a same-turn replacement can ignore only that request's cooldown.
    pub(in crate::app) fn reconcile_pending_streaming_recommendation(&mut self) -> bool {
        let stale = self
            .streaming
            .pending_queue_revision
            .is_some_and(|revision| revision != self.queue.rev());
        if stale {
            self.cancel_pending_streaming_recommendation();
        }
        stale
    }

    /// Set autoplay-streaming, resetting the failure circuit-breaker whenever it is (re)enabled
    /// so a stale count left over from a previous auto-disable can't immediately trip it off
    /// again. This is shared by the key toggle, remote control, and DJAI,
    /// mirroring the daemon's `set_streaming`.
    pub(in crate::app) fn set_autoplay_streaming(&mut self, on: bool) {
        self.autoplay_streaming = on;
        if on {
            self.streaming.consecutive_failures = 0;
        } else {
            self.cancel_pending_streaming_recommendation();
        }
    }

    pub(in crate::app) fn note_streaming_failure(&mut self, status: String) -> Vec<Cmd> {
        let mut disabled = false;
        if self.autoplay_streaming {
            self.streaming.consecutive_failures =
                self.streaming.consecutive_failures.saturating_add(1);
            if self.streaming.consecutive_failures >= AUTOPLAY_MAX_FAILURES {
                self.autoplay_streaming = false;
                disabled = true;
                self.cancel_pending_streaming_recommendation();
                self.status.text = "Autoplay stopped (no related tracks found)".to_owned();
            } else {
                self.status.text = status;
            }
        }
        self.dirty = true;
        if disabled {
            vec![self.save_playback_modes_cmd()]
        } else {
            Vec::new()
        }
    }

    pub(crate) fn streaming_exclude_ids(&self, seed_video_id: &str) -> Vec<String> {
        // Shared with the headless daemon engine — one implementation, so the two owners
        // can never drift on which already-heard/queued tracks a top-up excludes.
        let mut ids: HashSet<String> = crate::streaming::exclude_ids(
            &self.config.streaming,
            &self.queue,
            &self.library,
            seed_video_id,
        )
        .into_iter()
        .collect();
        ids.extend(self.streaming.taste.banned_track_ids().map(str::to_owned));
        ids.into_iter().collect()
    }

    /// Rank a raw candidate pool (from the anonymous related-tracks search) through the local
    /// streaming engine, returning the final picks. The engine applies hard filters (already-heard,
    /// disliked, banned, bad-duration), a normalized additive base score, MMR diversity,
    /// artist/album cooldown, and softmax sampling — a dramatic upgrade over the old
    /// dedup-and-take. The deduped exclusion set is folded in via [`Self::build_station_state`].
    pub(in crate::app) fn plan_local_streaming(
        &mut self,
        seed_video_id: &str,
        mut candidates: Vec<(Song, CandidateSource)>,
    ) -> Vec<Song> {
        let st = self.build_station_state(seed_video_id);
        self.ensure_cooc_cache();
        let cooc = &self
            .streaming
            .cooc_cache
            .as_ref()
            .expect("cooc cache populated")
            .1;
        self.augment_streaming_candidates(seed_video_id, &mut candidates);
        let pool = streaming::pool_from_tagged(candidates);
        self.log_streaming_gate(&st, &pool);
        streaming::plan_local(
            pool,
            &st,
            &self.signals,
            cooc,
            &self.config.streaming,
            STREAMING_FALLBACK_COUNT,
            signals::unix_now(),
        )
    }

    pub(in crate::app) fn extend_sanitized_streaming(
        &mut self,
        request_id: u64,
        seed_video_id: &str,
        songs: Vec<Song>,
        fallback: &[Song],
    ) -> Vec<Cmd> {
        self.extend_sanitized_streaming_with_details(
            request_id,
            seed_video_id,
            songs,
            fallback,
            Vec::new(),
        )
    }

    pub(in crate::app) fn extend_sanitized_streaming_with_details(
        &mut self,
        request_id: u64,
        seed_video_id: &str,
        songs: Vec<Song>,
        fallback: &[Song],
        detailed: Vec<why_djai::WhyDjAiPick>,
    ) -> Vec<Cmd> {
        let sanitized = streaming::sanitize_final_picks(
            songs,
            fallback,
            self.config.streaming.mode,
            &self.config.streaming,
            &self.streaming.taste,
        );
        if !sanitized.is_empty()
            && streaming::final_preflight_needed(
                &sanitized,
                fallback,
                self.config.streaming.mode,
                &self.config.streaming,
            )
        {
            self.streaming.pending_why_djai = Some(why_djai::PendingWhyDjAiBatch {
                request_id,
                seed_video_id: seed_video_id.to_owned(),
                mode: self.config.streaming.mode,
                detailed,
            });
            self.streaming.pending = true;
            self.status.kind = StatusKind::Info;
            self.status.text = "Autoplay: checking tracks".to_owned();
            self.dirty = true;
            return vec![Cmd::StreamingPreflight {
                request_id,
                seed_video_id: seed_video_id.to_owned(),
                picks: sanitized,
                fallback: fallback.to_vec(),
                mode: self.config.streaming.mode,
                config: self.config.streaming.clone(),
            }];
        }
        self.streaming.pending_why_djai = None;
        if detailed.is_empty() {
            return self.extend_queue_from_streaming(sanitized);
        }
        let origin = why_djai::streaming_origin_model(self.config.streaming.mode);
        let models = why_djai::models_for_songs(&sanitized, &detailed, &origin);
        self.extend_queue_with_why_djai(sanitized, models, true)
    }

    fn augment_streaming_candidates(
        &self,
        seed_video_id: &str,
        candidates: &mut Vec<(Song, CandidateSource)>,
    ) {
        let mode = self.config.streaming.mode;
        let profile = mode.profile(&self.config.streaming);
        let seed_artist = self.streaming_seed_artist_key(seed_video_id);
        let mut seen: HashSet<String> = candidates
            .iter()
            .map(|(song, _)| song.video_id.clone())
            .collect();
        seen.extend(
            self.queue
                .ordered_iter()
                .filter(|song| !song.is_radio_station())
                .map(|song| song.video_id.clone()),
        );
        seen.insert(seed_video_id.to_owned());

        let (liked_cap, history_cap) = match mode {
            StreamingMode::Focused => (14, 8),
            StreamingMode::Balanced => (10, 14),
            StreamingMode::Discovery => (6, 24),
        };

        let mut favorites: Vec<Song> = self
            .library
            .favorites
            .iter()
            .filter(|song| !song.is_radio_station())
            .cloned()
            .collect();
        favorites.sort_by(|a, b| {
            local_neighbor_score(b, &seed_artist, &self.signals).total_cmp(&local_neighbor_score(
                a,
                &seed_artist,
                &self.signals,
            ))
        });
        for song in favorites.into_iter().take(liked_cap) {
            if seen.insert(song.video_id.clone()) {
                candidates.push((song, CandidateSource::LikedNeighbor));
            }
        }

        let mut added_history = 0usize;
        for song in self
            .library
            .history
            .iter()
            .filter(|song| !song.is_radio_station())
            .skip(profile.history_block_horizon)
        {
            if added_history >= history_cap {
                break;
            }
            if seen.insert(song.video_id.clone()) {
                candidates.push((song.clone(), CandidateSource::HistoryCooc));
                added_history += 1;
            }
        }
    }

    fn ensure_cooc_cache(&mut self) {
        let generation = self.signals.play_log_generation();
        let fresh = self
            .streaming
            .cooc_cache
            .as_ref()
            .is_some_and(|(cached_generation, _)| *cached_generation == generation);
        if !fresh {
            self.streaming.cooc_cache = Some((
                generation,
                Cooc::build(self.signals.play_log(), &self.config.streaming.cooc),
            ));
        }
    }

    /// Emit a one-line `tracing` summary (plus per-drop `debug` lines) explaining what the
    /// MusicGate did to the freshly-fetched streaming pool — the low-friction "why did streaming
    /// pick these?" view. Lands in `rossignol.log` at the default `info` level; per-candidate
    /// detail needs `RUST_LOG=debug`. Purely observational — it never changes what is enqueued.
    pub(in crate::app) fn log_streaming_gate(
        &self,
        st: &StationState,
        pool: &[streaming::Candidate],
    ) {
        if !self.config.streaming.gate.enabled || pool.is_empty() {
            return;
        }
        if !tracing::enabled!(tracing::Level::INFO) && !tracing::enabled!(tracing::Level::DEBUG) {
            return;
        }
        let verdicts: Vec<streaming::GateVerdict> =
            streaming::classify_pool(pool, st, &self.signals, &self.config.streaming);
        let kept = verdicts.iter().filter(|v| v.kept).count();
        let dropped = verdicts.len() - kept;
        if dropped == 0 {
            tracing::info!(
                pool = verdicts.len(),
                kept,
                "streaming gate: every candidate passed"
            );
            return;
        }
        let mut reasons: std::collections::BTreeMap<&str, u32> = std::collections::BTreeMap::new();
        for v in verdicts.iter().filter(|v| !v.kept) {
            *reasons.entry(v.reason).or_default() += 1;
        }
        let summary = reasons
            .iter()
            .map(|(r, n)| format!("{r}×{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        tracing::info!(pool = verdicts.len(), kept, dropped, %summary, "streaming gate filtered the pool");
        if tracing::enabled!(tracing::Level::DEBUG) {
            for v in verdicts.iter().filter(|v| !v.kept) {
                tracing::debug!(
                    reason = v.reason,
                    source = ?v.source,
                    id = %v.video_id,
                    title = %v.title,
                    "streaming gate drop"
                );
            }
        }
    }

    /// Snapshot the current playback context into a [`StationState`] the pure engine ranks
    /// against: the seed, recently-heard tracks/artists (already-played filtering + cooldown),
    /// and favorite artists (a seed-affinity boost). Dislikes are read straight from `signals`.
    pub(in crate::app) fn build_station_state(&self, seed_video_id: &str) -> StationState {
        let profile = self.config.streaming.mode.profile(&self.config.streaming);
        // Single-sourced with the daemon engine so the two owners can't drift.
        let (recent_track_ids, recent_artist_keys) =
            crate::streaming::station_recent_context(&self.queue, &self.library, &profile);

        let favorite_artist_keys: HashSet<String> = self
            .library
            .favorites
            .iter()
            .filter(|s| !s.is_radio_station())
            .map(|s| signals::normalize_artist(&s.artist))
            .collect();
        let session_artist_bias = self.session_artist_bias();
        let skip_streak = self.streaming_skip_streak();
        let temporary_novelty_boost =
            if self.config.streaming.mode == StreamingMode::Focused && skip_streak >= 2 {
                0.12
            } else {
                0.0
            };
        let temporary_familiarity_boost =
            if self.config.streaming.mode == StreamingMode::Discovery && skip_streak >= 2 {
                0.20
            } else {
                0.0
            };

        let taste = crate::streaming::project_taste(
            &self.streaming.taste,
            &self.station.avoid_artist_keys(),
        );

        StationState {
            mode: self.config.streaming.mode,
            seed_video_id: seed_video_id.to_owned(),
            seed_artist_key: self.streaming_seed_artist_key(seed_video_id),
            recent_track_ids,
            recent_artist_keys,
            banned_track_ids: taste.banned_track_ids,
            banned_artist_keys: taste.banned_artist_keys,
            seed_bias: taste.seed_bias,
            favorite_artist_keys,
            session_artist_bias,
            temporary_novelty_boost,
            temporary_familiarity_boost,
        }
    }

    fn session_artist_bias(&self) -> HashMap<String, f32> {
        let mut out: HashMap<String, f32> = HashMap::new();
        for event in self.streaming.session_events.iter().rev().take(8) {
            let delta = match event.outcome {
                Outcome::FullPlay => 0.05,
                Outcome::Like => crate::rating::SessionRatingSignal::Like.affinity_delta(),
                Outcome::Skip => -0.10,
                Outcome::QuickSkip => -0.20,
                Outcome::Dislike => crate::rating::SessionRatingSignal::Dislike.affinity_delta(),
            };
            let entry = out.entry(event.artist_key.clone()).or_insert(0.0);
            *entry = (*entry + delta).clamp(-0.50, 0.35);
        }
        out
    }

    #[cfg(test)]
    pub(crate) fn recommendation_station_state_for_test(
        &self,
        seed_video_id: &str,
    ) -> StationState {
        self.build_station_state(seed_video_id)
    }

    /// Sync the active station profile's adventurousness onto the live engine mode. The avoid
    /// list is read live in [`App::build_station_state`], so only the mode needs applying here
    /// (called at startup after the persisted profile loads).
    pub fn apply_station_profile(&mut self) {
        if let Some(profile) = &self.station.active {
            self.config.streaming.mode = profile.explore.to_mode();
        }
    }

    /// The normalized artist key of the streaming seed (usually the current track), for the
    /// seed-artist affinity boost. Falls back to a history lookup, then empty.
    pub(in crate::app) fn streaming_seed_artist_key(&self, seed_video_id: &str) -> String {
        if let Some(cur) = self.queue.current()
            && cur.video_id == seed_video_id
            && !cur.is_radio_station()
        {
            return signals::normalize_artist(&cur.artist);
        }
        self.library
            .history
            .iter()
            .filter(|s| !s.is_radio_station())
            .find(|s| s.video_id == seed_video_id)
            .map(|s| signals::normalize_artist(&s.artist))
            .unwrap_or_default()
    }
}

fn local_neighbor_score(song: &Song, seed_artist_key: &str, sig: &Signals) -> f32 {
    let artist_key = signals::normalize_artist(&song.artist);
    let seed_bonus = if artist_key == seed_artist_key {
        1.0
    } else {
        0.0
    };
    seed_bonus + sig.artist_weight(&artist_key)
}
