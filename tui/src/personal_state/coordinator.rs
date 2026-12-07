use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::runtime_stores::{
    RuntimePlaylist, RuntimePlaylistEntry, RuntimeProjection, rating_from_runtime, stable_hash,
};
use super::{
    CausalStamp, Dot, EngagementKind, Operation, OperationEnvelope, PersonalStateError,
    PersonalStateV2, PlaylistEntryId, PlaylistId, PortableTrack, PortableTrackKey, project,
};

/// Convert mutations visible in the four runtime projections into causal operations.
pub(crate) fn reconcile_runtime(
    state: &PersonalStateV2,
    library: &crate::library::Library,
    playlists: &crate::playlists::Playlists,
    signals: &crate::signals::Signals,
    station: &crate::station::StationStore,
) -> Result<PersonalStateV2, PersonalStateError> {
    state.validate()?;
    let mut candidate = state.clone();
    let base = project(state)?.runtime;
    let current = RuntimeProjection::from_runtime(library, playlists, signals, station);
    let mut appender = OperationAppender::new(&mut candidate);

    reconcile_ratings(&base, &current, &mut appender)?;
    reconcile_radio(&base, &current, &mut appender)?;
    reconcile_engagement(&base, &current, &mut appender)?;
    reconcile_playlists(&base.playlists, &current.playlists, &mut appender)?;
    reconcile_station(&base, &current, &mut appender)?;

    candidate.normalize()?;
    Ok(candidate)
}

/// Build the ledger for a device whose runtime stores already hold data, by recording that
/// data as operations on a fresh ledger.
pub(crate) fn state_from_runtime(
    library: &crate::library::Library,
    playlists: &crate::playlists::Playlists,
    signals: &crate::signals::Signals,
    station: &crate::station::StationStore,
) -> Result<PersonalStateV2, PersonalStateError> {
    reconcile_runtime(
        &PersonalStateV2::default(),
        library,
        playlists,
        signals,
        station,
    )
}

/// Append one local operation.
pub(crate) fn append_local_operation(
    state: &PersonalStateV2,
    operation: Operation,
    recorded_at_unix: i64,
) -> Result<PersonalStateV2, PersonalStateError> {
    state.validate()?;
    let mut candidate = state.clone();
    OperationAppender::new(&mut candidate).append(operation, recorded_at_unix)?;
    candidate.normalize()?;
    Ok(candidate)
}

struct OperationAppender<'a> {
    state: &'a mut PersonalStateV2,
}

impl<'a> OperationAppender<'a> {
    fn new(state: &'a mut PersonalStateV2) -> Self {
        Self { state }
    }

    fn next_sequence(&self) -> Result<u64, PersonalStateError> {
        self.state
            .version_vector
            .observed(&self.state.device_id)
            .checked_add(1)
            .ok_or(PersonalStateError::InvalidOperation(
                "local operation sequence exhausted",
            ))
    }

    fn append(
        &mut self,
        operation: Operation,
        recorded_at_unix: i64,
    ) -> Result<Dot, PersonalStateError> {
        // A different durable state must never reuse the terminal revision. The transaction
        // coordinator advances this revision when it publishes the candidate; rejecting here
        // keeps a MAX-valued ledger immutable instead of manufacturing same-revision content.
        let _ = self.state.next_revision()?;
        let sequence = self.next_sequence()?;
        let device = self.state.device_id.clone();
        let dot = Dot {
            device_id: device.clone(),
            sequence,
        };
        let envelope = OperationEnvelope {
            operation_id: format!("{}:{sequence}", device.as_str()),
            stamp: CausalStamp {
                dot: dot.clone(),
                observed: self.state.version_vector.clone(),
                recorded_at_unix,
            },
            operation,
        };
        self.state.version_vector.observe(&dot);
        self.state.operations.push(envelope);
        self.state.projection_fingerprint = None;
        Ok(dot)
    }

    fn event(
        &mut self,
        track: PortableTrack,
        engagement: EngagementKind,
        completion: f32,
        recorded_at_unix: i64,
    ) -> Result<(), PersonalStateError> {
        let total_duration_ms = track
            .duration_secs
            .map(|seconds| u64::from(seconds).saturating_mul(1_000));
        let played_duration_ms = total_duration_ms
            .map(|total| (total as f64 * f64::from(completion.clamp(0.0, 1.0))).round() as u64);
        let sequence = self.next_sequence()?;
        let event_id = format!("event-{}-{sequence}", self.state.device_id.as_str());
        let artist_key = crate::signals::normalize_artist(&track.artist);
        self.append(
            Operation::RecordEngagement {
                event_id,
                track,
                engagement,
                played_duration_ms,
                total_duration_ms,
                artist_key,
            },
            recorded_at_unix,
        )?;
        Ok(())
    }
}

fn reconcile_ratings(
    base: &RuntimeProjection,
    current: &RuntimeProjection,
    appender: &mut OperationAppender<'_>,
) -> Result<(), PersonalStateError> {
    let base_ratings = rating_from_runtime(&base.favorites, &base.signals);
    let current_ratings = rating_from_runtime(&current.favorites, &current.signals);
    let keys = base_ratings
        .keys()
        .chain(current_ratings.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    for key in keys {
        let before = base_ratings
            .get(&key)
            .map(|(_, rating)| *rating)
            .unwrap_or_default();
        let after = current_ratings
            .get(&key)
            .map(|(_, rating)| *rating)
            .unwrap_or_default();
        if before == after {
            continue;
        }
        let track = match (current_ratings.get(&key), base_ratings.get(&key)) {
            (Some((current, _)), base_rating) => {
                let existing = base_rating
                    .map(|(track, _)| track)
                    .or_else(|| base.signals.tracks.get(&key).map(|signal| &signal.track));
                existing.map_or_else(
                    || current.clone(),
                    |existing| enrich_portable_track(current.clone(), existing),
                )
            }
            (None, Some((base, _))) => base.clone(),
            (None, None) => unreachable!("union key has a track"),
        };
        appender.append(
            Operation::SetRating {
                track,
                rating: after,
            },
            crate::signals::unix_now(),
        )?;
    }
    Ok(())
}

/// Preserve portable metadata that the signal store cannot represent.
///
/// A disliked track may no longer occur in favorites, history, or playlists. In that case the
/// runtime-to-v2 adapter can recover its exact key from `Signals`, but only has empty fallback
/// metadata. Reconciliation must not let that lossy projection erase metadata already carried by
/// the winning v2 rating operation, since the artist is also the stable input to affinity
/// projection.
fn enrich_portable_track(mut current: PortableTrack, existing: &PortableTrack) -> PortableTrack {
    debug_assert_eq!(current.key, existing.key);
    if current.title.is_empty() {
        current.title.clone_from(&existing.title);
    }
    if current.artist.is_empty() {
        current.artist.clone_from(&existing.artist);
    }
    if current.album.is_none() {
        current.album.clone_from(&existing.album);
    }
    if current.duration_secs.is_none() {
        current.duration_secs = existing.duration_secs;
    }
    if current.isrc.is_none() {
        current.isrc.clone_from(&existing.isrc);
    }
    current
}

fn reconcile_radio(
    base: &RuntimeProjection,
    current: &RuntimeProjection,
    appender: &mut OperationAppender<'_>,
) -> Result<(), PersonalStateError> {
    let base = base
        .radio_favorites
        .iter()
        .map(|track| (track.key.clone(), track))
        .collect::<BTreeMap<_, _>>();
    let current = current
        .radio_favorites
        .iter()
        .map(|track| (track.key.clone(), track))
        .collect::<BTreeMap<_, _>>();
    let keys = base
        .keys()
        .chain(current.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    for key in keys {
        let before = base.contains_key(&key);
        let after = current.contains_key(&key);
        if before == after {
            continue;
        }
        let station = (*current
            .get(&key)
            .or_else(|| base.get(&key))
            .expect("union key has a station"))
        .clone();
        appender.append(
            Operation::SetRadioFavorite {
                station,
                favorite: after,
            },
            crate::signals::unix_now(),
        )?;
    }
    Ok(())
}

fn reconcile_engagement(
    base: &RuntimeProjection,
    current: &RuntimeProjection,
    appender: &mut OperationAppender<'_>,
) -> Result<(), PersonalStateError> {
    let keys = base
        .signals
        .tracks
        .keys()
        .chain(current.signals.tracks.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut emitted_plays = HashSet::<PortableTrackKey>::new();
    for key in keys {
        // Both keys project to the same runtime signal ID, with the local placeholder
        // winning if both exist. Do not emit its old play count as a fresh catalog play.
        let before = super::runtime_stores::local_placeholder_id(&key)
            .and_then(|id| {
                base.signals
                    .tracks
                    .get(&PortableTrackKey::LocalPlaceholder {
                        portable_placeholder_id: id.to_owned(),
                    })
            })
            .or_else(|| base.signals.tracks.get(&key));
        let Some(after) = current.signals.tracks.get(&key) else {
            continue;
        };
        let before_play = before.map_or(0, |signal| signal.play_count);
        let before_completion = before.map_or(0, |signal| signal.completed_count);
        let before_skip = before.map_or(0, |signal| signal.skip_count);
        let recorded_at = if after.last_played_at == 0 {
            crate::signals::unix_now()
        } else {
            after.last_played_at
        };

        for _ in 0..after.play_count.saturating_sub(before_play) {
            appender.event(after.track.clone(), EngagementKind::Play, 0.0, recorded_at)?;
            emitted_plays.insert(key.clone());
        }
        for _ in 0..after.completed_count.saturating_sub(before_completion) {
            appender.event(
                after.track.clone(),
                EngagementKind::Completion,
                after.last_completion.max(0.90),
                recorded_at,
            )?;
        }
        for _ in 0..after.skip_count.saturating_sub(before_skip) {
            appender.event(
                after.track.clone(),
                EngagementKind::QuickSkip,
                after.last_completion,
                recorded_at,
            )?;
        }
    }

    if current.history.first().map(|track| &track.key)
        != base.history.first().map(|track| &track.key)
        && let Some(track) = current.history.first()
        && !emitted_plays.contains(&track.key)
    {
        appender.event(
            track.clone(),
            EngagementKind::Play,
            0.0,
            crate::signals::unix_now(),
        )?;
    }
    Ok(())
}

fn reconcile_playlists(
    base: &[RuntimePlaylist],
    current: &[RuntimePlaylist],
    appender: &mut OperationAppender<'_>,
) -> Result<(), PersonalStateError> {
    let base_by_slug = base
        .iter()
        .map(|playlist| (playlist.slug.clone(), playlist))
        .collect::<BTreeMap<_, _>>();
    let current_by_slug = current
        .iter()
        .map(|playlist| (playlist.slug.clone(), playlist))
        .collect::<BTreeMap<_, _>>();

    for (slug, playlist) in &base_by_slug {
        if !current_by_slug.contains_key(slug) {
            appender.append(
                Operation::DeletePlaylist {
                    playlist_id: playlist.playlist_id.clone(),
                    deleted: true,
                },
                crate::signals::unix_now(),
            )?;
        }
    }

    for (slug, current_playlist) in current_by_slug {
        let base_playlist = base_by_slug.get(&slug).copied();
        let playlist_id = base_playlist
            .map(|playlist| playlist.playlist_id.clone())
            .unwrap_or_else(|| current_playlist.playlist_id.clone());
        if base_playlist.is_none_or(|playlist| playlist.name != current_playlist.name) {
            appender.append(
                Operation::UpsertPlaylist {
                    playlist_id: playlist_id.clone(),
                    name: current_playlist.name.clone(),
                },
                crate::signals::unix_now(),
            )?;
        }
        reconcile_playlist_entries(
            &playlist_id,
            base_playlist
                .map(|playlist| playlist.entries.as_slice())
                .unwrap_or(&[]),
            &current_playlist.entries,
            appender,
        )?;
    }
    Ok(())
}

fn reconcile_playlist_entries(
    playlist_id: &PlaylistId,
    base: &[RuntimePlaylistEntry],
    current: &[RuntimePlaylistEntry],
    appender: &mut OperationAppender<'_>,
) -> Result<(), PersonalStateError> {
    let mut used = HashSet::<PlaylistEntryId>::new();
    let mut resolved = Vec::<(PlaylistEntryId, &PortableTrack)>::new();
    for (index, current_entry) in current.iter().enumerate() {
        let entry_id = base
            .iter()
            .find(|entry| {
                entry.track.key == current_entry.track.key && !used.contains(&entry.entry_id)
            })
            .map(|entry| entry.entry_id.clone())
            .unwrap_or_else(|| {
                PlaylistEntryId(format!(
                    "entry-{}",
                    stable_hash(&format!(
                        "{}\u{0}{index}\u{0}{:?}",
                        playlist_id.as_str(),
                        current_entry.track.key
                    ))
                ))
            });
        used.insert(entry_id.clone());
        resolved.push((entry_id, &current_entry.track));
    }

    for entry in base {
        if !used.contains(&entry.entry_id) {
            appender.append(
                Operation::RemovePlaylistEntry {
                    playlist_id: playlist_id.clone(),
                    entry_id: entry.entry_id.clone(),
                    removed: true,
                },
                crate::signals::unix_now(),
            )?;
        }
    }

    let base_positions = base
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            (
                entry.entry_id.clone(),
                index
                    .checked_sub(1)
                    .map(|previous| base[previous].entry_id.clone()),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let base_ids = base
        .iter()
        .map(|entry| entry.entry_id.clone())
        .collect::<HashSet<_>>();
    let mut previous = None;
    for (entry_id, track) in resolved {
        if !base_ids.contains(&entry_id) {
            appender.append(
                Operation::UpsertPlaylistEntry {
                    playlist_id: playlist_id.clone(),
                    entry_id: entry_id.clone(),
                    track: track.clone(),
                    after_entry_id: previous.clone(),
                },
                crate::signals::unix_now(),
            )?;
        } else if base_positions.get(&entry_id) != Some(&previous) {
            appender.append(
                Operation::MovePlaylistEntry {
                    playlist_id: playlist_id.clone(),
                    entry_id: entry_id.clone(),
                    after_entry_id: previous.clone(),
                },
                crate::signals::unix_now(),
            )?;
        }
        previous = Some(entry_id);
    }
    Ok(())
}

fn reconcile_station(
    base: &RuntimeProjection,
    current: &RuntimeProjection,
    appender: &mut OperationAppender<'_>,
) -> Result<(), PersonalStateError> {
    if base.station.query != current.station.query
        || base.station.explore != current.station.explore
    {
        appender.append(
            Operation::SetStationProfile {
                query: current.station.query.clone(),
                explore: current.station.explore,
            },
            crate::signals::unix_now(),
        )?;
    }
    let base_avoid = base
        .station
        .avoid_artist_keys
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    let current_avoid = current
        .station
        .avoid_artist_keys
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    for artist_key in base_avoid.union(&current_avoid) {
        let before = base_avoid.contains(artist_key);
        let after = current_avoid.contains(artist_key);
        if before != after {
            appender.append(
                Operation::SetAvoidArtist {
                    artist_key: artist_key.clone(),
                    avoid: after,
                },
                crate::signals::unix_now(),
            )?;
        }
    }
    Ok(())
}
