use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use super::compaction::retained_engagement_operation_ids;
use super::runtime_stores::{
    AVOID_ARTISTS_MAX, ENGAGEMENT_EVENTS_MAX, FAVORITES_MAX, HISTORY_MAX, PLAYLIST_ENTRIES_MAX,
    PLAYLISTS_MAX, RADIO_MAX, RuntimePlayEvent, RuntimePlaylist, RuntimePlaylistEntry,
    RuntimeProjection, RuntimeSignals, RuntimeStation, RuntimeTrackSignal, SIGNAL_TRACKS_MAX,
    sha256_hex,
};
use super::{
    CausalStamp, EngagementKind, Operation, OperationEnvelope, PersonalStateError, PersonalStateV2,
    PlaylistEntryId, PlaylistId, PortableTrack, PortableTrackKey, Rating, VersionVector,
};

const ARTIST_WEIGHT_MIN: f32 = -2.0;
const ARTIST_WEIGHT_MAX: f32 = 2.0;

#[derive(Debug, Clone, PartialEq)]
pub struct PersonalProjection {
    pub runtime: RuntimeProjection,
    pub version_vector: VersionVector,
    pub revision: u64,
    pub fingerprint: String,
    pub repaired_playlist_cycles: usize,
}

impl PersonalProjection {
    pub fn into_runtime(
        self,
    ) -> (
        crate::library::Library,
        crate::playlists::Playlists,
        crate::signals::Signals,
        crate::station::StationStore,
    ) {
        self.runtime.into_runtime()
    }
}

#[derive(Clone)]
struct Register<T> {
    stamp: CausalStamp,
    operation_id: String,
    value: T,
}

impl<T> Register<T> {
    fn new(envelope: &OperationEnvelope, value: T) -> Self {
        Self {
            stamp: envelope.stamp.clone(),
            operation_id: envelope.operation_id.clone(),
            value,
        }
    }

    fn accepts(&self, envelope: &OperationEnvelope) -> bool {
        stamp_order(
            &envelope.stamp,
            &envelope.operation_id,
            &self.stamp,
            &self.operation_id,
        )
        .is_gt()
    }

    fn update(&mut self, envelope: &OperationEnvelope, value: T) {
        if self.accepts(envelope) {
            *self = Self::new(envelope, value);
        }
    }

    fn merge(&mut self, candidate: Self) {
        if stamp_order(
            &candidate.stamp,
            &candidate.operation_id,
            &self.stamp,
            &self.operation_id,
        )
        .is_gt()
        {
            *self = candidate;
        }
    }
}

#[derive(Clone)]
struct PlaylistRegisters {
    slug: String,
    name: Register<String>,
    deleted: Register<bool>,
    entries: BTreeMap<PlaylistEntryId, EntryRegisters>,
}

#[derive(Clone)]
struct EntryRegisters {
    track: Register<PortableTrack>,
    removed: Register<bool>,
    position: Register<Option<PlaylistEntryId>>,
}

#[derive(Clone, Default)]
struct PendingEntryRegisters {
    removed: Option<Register<bool>>,
    position: Option<Register<Option<PlaylistEntryId>>>,
}

#[derive(Clone)]
struct EngagementEvent {
    envelope: OperationEnvelope,
    event_id: String,
    track: PortableTrack,
    engagement: EngagementKind,
    played_duration_ms: Option<u64>,
    total_duration_ms: Option<u64>,
    artist_key: String,
}

pub fn project(state: &PersonalStateV2) -> Result<PersonalProjection, PersonalStateError> {
    project_at(state, crate::signals::unix_now())
}

pub(crate) fn project_at(
    state: &PersonalStateV2,
    now_unix: i64,
) -> Result<PersonalProjection, PersonalStateError> {
    state.validate()?;

    let mut runtime = empty_runtime();

    let mut ratings = BTreeMap::<PortableTrackKey, Register<(PortableTrack, Rating)>>::new();
    let mut radio = BTreeMap::<PortableTrackKey, Register<(PortableTrack, bool)>>::new();
    let mut playlists = BTreeMap::<PlaylistId, PlaylistRegisters>::new();
    let mut pending_playlist_entries =
        BTreeMap::<(PlaylistId, PlaylistEntryId), PendingEntryRegisters>::new();
    let mut station_profile = None::<Register<(Option<String>, crate::station::Explore)>>;
    let mut avoided = BTreeMap::<String, Register<bool>>::new();
    let mut events = BTreeMap::<String, EngagementEvent>::new();
    let mut forgotten_history = BTreeMap::<PortableTrackKey, Register<()>>::new();
    let mut bindings = BTreeMap::<PortableTrackKey, Register<PortableTrackKey>>::new();

    for envelope in &state.operations {
        match &envelope.operation {
            Operation::SetRating { track, rating } => {
                update_register(
                    &mut ratings,
                    track.key.clone(),
                    envelope,
                    (track.clone(), *rating),
                );
            }
            Operation::RecordEngagement {
                event_id,
                track,
                engagement,
                played_duration_ms,
                total_duration_ms,
                artist_key,
            } => {
                let candidate = EngagementEvent {
                    envelope: envelope.clone(),
                    event_id: event_id.clone(),
                    track: track.clone(),
                    engagement: *engagement,
                    played_duration_ms: *played_duration_ms,
                    total_duration_ms: *total_duration_ms,
                    artist_key: artist_key.clone(),
                };
                match events.get(event_id) {
                    Some(current)
                        if stamp_order(
                            &candidate.envelope.stamp,
                            &candidate.envelope.operation_id,
                            &current.envelope.stamp,
                            &current.envelope.operation_id,
                        )
                        .is_gt() =>
                    {
                        events.insert(event_id.clone(), candidate);
                    }
                    None => {
                        events.insert(event_id.clone(), candidate);
                    }
                    _ => {}
                }
            }
            Operation::SetRadioFavorite { station, favorite } => {
                update_register(
                    &mut radio,
                    station.key.clone(),
                    envelope,
                    (station.clone(), *favorite),
                );
            }
            Operation::UpsertPlaylist { playlist_id, name } => {
                let playlist = playlists
                    .entry(playlist_id.clone())
                    .or_insert_with(|| empty_playlist(envelope, playlist_id, name));
                playlist.name.update(envelope, name.clone());
                playlist.deleted.update(envelope, false);
            }
            Operation::DeletePlaylist {
                playlist_id,
                deleted,
            } => {
                let playlist = playlists
                    .entry(playlist_id.clone())
                    .or_insert_with(|| empty_playlist(envelope, playlist_id, "Playlist"));
                playlist.deleted.update(envelope, *deleted);
            }
            Operation::UpsertPlaylistEntry {
                playlist_id,
                entry_id,
                track,
                after_entry_id,
            } => {
                let pending =
                    pending_playlist_entries.remove(&(playlist_id.clone(), entry_id.clone()));
                let playlist = playlists
                    .entry(playlist_id.clone())
                    .or_insert_with(|| empty_playlist(envelope, playlist_id, "Playlist"));
                playlist.deleted.update(envelope, false);
                let entry =
                    playlist
                        .entries
                        .entry(entry_id.clone())
                        .or_insert_with(|| EntryRegisters {
                            track: Register::new(envelope, track.clone()),
                            removed: Register::new(envelope, false),
                            position: Register::new(envelope, after_entry_id.clone()),
                        });
                entry.track.update(envelope, track.clone());
                entry.removed.update(envelope, false);
                entry.position.update(envelope, after_entry_id.clone());
                if let Some(pending) = pending {
                    if let Some(removed) = pending.removed {
                        entry.removed.merge(removed);
                    }
                    if let Some(position) = pending.position {
                        entry.position.merge(position);
                    }
                }
            }
            Operation::MovePlaylistEntry {
                playlist_id,
                entry_id,
                after_entry_id,
            } => {
                if let Some(entry) = playlists
                    .get_mut(playlist_id)
                    .and_then(|playlist| playlist.entries.get_mut(entry_id))
                {
                    entry.position.update(envelope, after_entry_id.clone());
                } else {
                    let pending = pending_playlist_entries
                        .entry((playlist_id.clone(), entry_id.clone()))
                        .or_default();
                    update_optional_register(
                        &mut pending.position,
                        envelope,
                        after_entry_id.clone(),
                    );
                }
            }
            Operation::RemovePlaylistEntry {
                playlist_id,
                entry_id,
                removed,
            } => {
                if let Some(entry) = playlists
                    .get_mut(playlist_id)
                    .and_then(|playlist| playlist.entries.get_mut(entry_id))
                {
                    entry.removed.update(envelope, *removed);
                } else {
                    let pending = pending_playlist_entries
                        .entry((playlist_id.clone(), entry_id.clone()))
                        .or_default();
                    update_optional_register(&mut pending.removed, envelope, *removed);
                }
            }
            Operation::SetStationProfile { query, explore } => {
                update_optional_register(&mut station_profile, envelope, (query.clone(), *explore));
            }
            Operation::SetAvoidArtist { artist_key, avoid } => {
                update_register(&mut avoided, artist_key.clone(), envelope, *avoid);
            }
            Operation::ForgetHistory { tracks } => {
                for track in tracks {
                    update_register(&mut forgotten_history, track.clone(), envelope, ());
                }
            }
            Operation::BindTrack {
                placeholder,
                target,
            } => {
                update_register(&mut bindings, placeholder.clone(), envelope, target.clone());
            }
            Operation::Listening { .. } => {}
        }
    }

    apply_track_bindings(&mut ratings, &mut radio, &bindings);
    runtime.favorites = projected_favorites(&ratings, Rating::Liked);
    apply_disliked_projection(&mut runtime.signals, &ratings);
    runtime.radio_favorites = projected_radio(&radio);

    let retained_operation_ids = retained_engagement_operation_ids(&state.operations, now_unix);
    let retained_events = retained_events(events.into_values(), &retained_operation_ids);
    apply_engagement_projection(&mut runtime, &retained_events, &forgotten_history);
    apply_rating_affinity(&mut runtime.signals, &ratings);

    let (projected_playlists, repaired_playlist_cycles) = project_playlists(playlists);
    runtime.playlists = projected_playlists;
    runtime.station = RuntimeStation {
        query: station_profile
            .as_ref()
            .and_then(|register| register.value.0.clone()),
        explore: station_profile
            .as_ref()
            .map(|register| register.value.1)
            .unwrap_or_default(),
        avoid_artist_keys: avoided
            .into_iter()
            .filter_map(|(artist, register)| register.value.then_some(artist))
            .take(AVOID_ARTISTS_MAX)
            .collect(),
    };
    enforce_projection_caps(&mut runtime);

    let fingerprint = projection_fingerprint(&runtime)?;
    Ok(PersonalProjection {
        runtime,
        version_vector: state.version_vector.clone(),
        revision: state.revision,
        fingerprint,
        repaired_playlist_cycles,
    })
}

pub(crate) fn runtime_fingerprint(
    library: &crate::library::Library,
    playlists: &crate::playlists::Playlists,
    signals: &crate::signals::Signals,
    station: &crate::station::StationStore,
) -> Result<String, PersonalStateError> {
    projection_fingerprint(&RuntimeProjection::from_runtime(
        library, playlists, signals, station,
    ))
}

fn update_register<K: Ord, T>(
    registers: &mut BTreeMap<K, Register<T>>,
    key: K,
    envelope: &OperationEnvelope,
    value: T,
) {
    match registers.get_mut(&key) {
        Some(register) => register.update(envelope, value),
        None => {
            registers.insert(key, Register::new(envelope, value));
        }
    }
}

fn update_optional_register<T>(
    register: &mut Option<Register<T>>,
    envelope: &OperationEnvelope,
    value: T,
) {
    match register {
        Some(register) => register.update(envelope, value),
        None => *register = Some(Register::new(envelope, value)),
    }
}

pub(crate) fn stamp_order(
    candidate: &CausalStamp,
    candidate_id: &str,
    current: &CausalStamp,
    current_id: &str,
) -> Ordering {
    if candidate.happens_after(current) {
        Ordering::Greater
    } else if current.happens_after(candidate) {
        Ordering::Less
    } else {
        candidate
            .dot
            .cmp(&current.dot)
            .then(candidate_id.cmp(current_id))
    }
}

fn projected_favorites(
    ratings: &BTreeMap<PortableTrackKey, Register<(PortableTrack, Rating)>>,
    expected: Rating,
) -> Vec<PortableTrack> {
    let mut values = ratings
        .values()
        .filter(|register| register.value.1 == expected)
        .collect::<Vec<_>>();
    values.sort_by(|left, right| {
        right
            .stamp
            .dot
            .cmp(&left.stamp.dot)
            .then(left.value.0.key.cmp(&right.value.0.key))
    });
    values
        .into_iter()
        .take(FAVORITES_MAX)
        .map(|register| register.value.0.clone())
        .collect()
}

fn projected_radio(
    radio: &BTreeMap<PortableTrackKey, Register<(PortableTrack, bool)>>,
) -> Vec<PortableTrack> {
    let mut values = radio
        .values()
        .filter(|register| register.value.1)
        .collect::<Vec<_>>();
    values.sort_by(|left, right| {
        right
            .stamp
            .dot
            .cmp(&left.stamp.dot)
            .then(left.value.0.key.cmp(&right.value.0.key))
    });
    values
        .into_iter()
        .take(RADIO_MAX)
        .map(|register| register.value.0.clone())
        .collect()
}

fn retained_events(
    events: impl IntoIterator<Item = EngagementEvent>,
    retained_operation_ids: &[String],
) -> Vec<EngagementEvent> {
    let mut events = events
        .into_iter()
        .map(|event| (event.envelope.operation_id.clone(), event))
        .collect::<HashMap<_, _>>();
    retained_operation_ids
        .iter()
        .filter_map(|operation_id| events.remove(operation_id))
        .collect()
}

fn apply_engagement_projection(
    runtime: &mut RuntimeProjection,
    events: &[EngagementEvent],
    forgotten_history: &BTreeMap<PortableTrackKey, Register<()>>,
) {
    let mut history_order = std::mem::take(&mut runtime.history);
    history_order.retain(|track| !forgotten_history.contains_key(&track.key));
    let mut known_play_events = runtime
        .signals
        .play_log
        .iter()
        .map(|event| event.event_id.clone())
        .collect::<HashSet<_>>();
    for event in events {
        let completion = completion_fraction(event.played_duration_ms, event.total_duration_ms);
        let signal = runtime
            .signals
            .tracks
            .entry(event.track.key.clone())
            .or_insert_with(|| RuntimeTrackSignal {
                track: event.track.clone(),
                play_count: 0,
                completed_count: 0,
                skip_count: 0,
                last_played_at: 0,
                last_completion: 0.0,
                disliked: false,
            });
        signal.track = event.track.clone();
        signal.last_played_at = signal
            .last_played_at
            .max(event.envelope.stamp.recorded_at_unix);
        signal.last_completion = completion;
        match event.engagement {
            EngagementKind::QuickSkip => {
                signal.skip_count = signal.skip_count.saturating_add(1);
                bump_artist(
                    &mut runtime.signals.artist_affinity,
                    &event.artist_key,
                    skip_delta(completion),
                );
            }
            EngagementKind::Completion => {
                signal.completed_count = signal.completed_count.saturating_add(1);
                bump_artist(
                    &mut runtime.signals.artist_affinity,
                    &event.artist_key,
                    0.05,
                );
            }
            EngagementKind::Play => {
                signal.play_count = signal.play_count.saturating_add(1);
            }
        }
        if event.engagement == EngagementKind::Play
            && known_play_events.insert(event.event_id.clone())
        {
            runtime.signals.play_log.push(RuntimePlayEvent {
                event_id: event.event_id.clone(),
                track: event.track.clone(),
                played_at: event.envelope.stamp.recorded_at_unix,
            });
        }
        if event.engagement == EngagementKind::Play
            && forgotten_history
                .get(&event.track.key)
                .is_none_or(|forgotten| forgotten.accepts(&event.envelope))
        {
            history_order.retain(|track| track.key != event.track.key);
            history_order.insert(0, event.track.clone());
        }
    }
    history_order.truncate(HISTORY_MAX);
    runtime.history = history_order;
}

fn apply_disliked_projection(
    signals: &mut RuntimeSignals,
    ratings: &BTreeMap<PortableTrackKey, Register<(PortableTrack, Rating)>>,
) {
    for signal in signals.tracks.values_mut() {
        signal.disliked = false;
    }
    for (key, register) in ratings {
        let signal = signals
            .tracks
            .entry(key.clone())
            .or_insert_with(|| RuntimeTrackSignal {
                track: register.value.0.clone(),
                play_count: 0,
                completed_count: 0,
                skip_count: 0,
                last_played_at: register.stamp.recorded_at_unix,
                last_completion: 0.0,
                disliked: false,
            });
        signal.track = register.value.0.clone();
        signal.disliked = register.value.1 == Rating::Disliked;
    }
}

fn apply_rating_affinity(
    signals: &mut RuntimeSignals,
    ratings: &BTreeMap<PortableTrackKey, Register<(PortableTrack, Rating)>>,
) {
    for register in ratings.values() {
        let (track, rating) = &register.value;
        let artist_key = crate::signals::normalize_artist(&track.artist);
        bump_artist(
            &mut signals.artist_affinity,
            &artist_key,
            rating_affinity(*rating),
        );
    }
}

fn rating_affinity(rating: Rating) -> f32 {
    match rating {
        Rating::Neutral => 0.0,
        Rating::Liked => 0.30,
        Rating::Disliked => -0.60,
    }
}

fn completion_fraction(played_ms: Option<u64>, total_ms: Option<u64>) -> f32 {
    match (played_ms, total_ms) {
        (Some(played), Some(total)) if total > 0 => {
            (played as f64 / total as f64).clamp(0.0, 1.0) as f32
        }
        _ => 0.0,
    }
}

fn skip_delta(completion: f32) -> f32 {
    if completion < 0.10 {
        -0.30
    } else if completion < 0.40 {
        -0.15
    } else if completion < 0.75 {
        -0.05
    } else {
        0.0
    }
}

fn bump_artist(weights: &mut BTreeMap<String, f32>, artist_key: &str, delta: f32) {
    if artist_key.is_empty() || delta == 0.0 {
        return;
    }
    let next = (weights.get(artist_key).copied().unwrap_or(0.0) + delta)
        .clamp(ARTIST_WEIGHT_MIN, ARTIST_WEIGHT_MAX);
    if next == 0.0 {
        weights.remove(artist_key);
    } else {
        weights.insert(artist_key.to_owned(), next);
    }
}

fn empty_playlist(
    envelope: &OperationEnvelope,
    playlist_id: &PlaylistId,
    name: &str,
) -> PlaylistRegisters {
    PlaylistRegisters {
        slug: format!(
            "playlist-{}",
            super::runtime_stores::stable_hash(playlist_id.as_str())
        ),
        name: Register::new(envelope, name.to_owned()),
        deleted: Register::new(envelope, false),
        entries: BTreeMap::new(),
    }
}

fn project_playlists(
    playlists: BTreeMap<PlaylistId, PlaylistRegisters>,
) -> (Vec<RuntimePlaylist>, usize) {
    let mut repaired = 0;
    let mut result = Vec::new();
    for (playlist_id, playlist) in playlists {
        if playlist.deleted.value {
            continue;
        }
        let mut live = playlist
            .entries
            .into_iter()
            .filter(|(_, entry)| !entry.removed.value)
            .collect::<BTreeMap<_, _>>();
        repaired += repair_cycles(&mut live);
        let ordered = order_entries(&live);
        result.push(RuntimePlaylist {
            playlist_id,
            slug: playlist.slug,
            name: playlist.name.value,
            entries: ordered
                .into_iter()
                .take(PLAYLIST_ENTRIES_MAX)
                .filter_map(|entry_id| {
                    live.remove(&entry_id).map(|entry| RuntimePlaylistEntry {
                        entry_id,
                        track: entry.track.value,
                    })
                })
                .collect(),
        });
    }
    result.sort_by(|left, right| left.playlist_id.cmp(&right.playlist_id));
    result.truncate(PLAYLISTS_MAX);
    (result, repaired)
}

fn repair_cycles(entries: &mut BTreeMap<PlaylistEntryId, EntryRegisters>) -> usize {
    let mut repaired = 0;
    while let Some(cycle) = find_cycle(entries) {
        let root = cycle
            .into_iter()
            .min_by(|left, right| {
                let left = &entries[left].position;
                let right = &entries[right].position;
                stamp_order(
                    &left.stamp,
                    &left.operation_id,
                    &right.stamp,
                    &right.operation_id,
                )
            })
            .expect("a detected cycle is non-empty");
        entries
            .get_mut(&root)
            .expect("cycle entry remains present")
            .position
            .value = None;
        repaired += 1;
    }
    repaired
}

fn find_cycle(entries: &BTreeMap<PlaylistEntryId, EntryRegisters>) -> Option<Vec<PlaylistEntryId>> {
    for start in entries.keys() {
        let mut positions = HashMap::<PlaylistEntryId, usize>::new();
        let mut path = Vec::new();
        let mut cursor = Some(start.clone());
        while let Some(entry_id) = cursor {
            let Some(entry) = entries.get(&entry_id) else {
                break;
            };
            if let Some(index) = positions.get(&entry_id).copied() {
                return Some(path[index..].to_vec());
            }
            positions.insert(entry_id.clone(), path.len());
            path.push(entry_id);
            cursor = entry.position.value.clone();
        }
    }
    None
}

fn order_entries(entries: &BTreeMap<PlaylistEntryId, EntryRegisters>) -> Vec<PlaylistEntryId> {
    let mut children = BTreeMap::<Option<PlaylistEntryId>, Vec<PlaylistEntryId>>::new();
    for (entry_id, entry) in entries {
        let parent = entry
            .position
            .value
            .as_ref()
            .filter(|parent| entries.contains_key(*parent))
            .cloned();
        children.entry(parent).or_default().push(entry_id.clone());
    }
    for siblings in children.values_mut() {
        siblings.sort();
    }
    let mut ordered = Vec::with_capacity(entries.len());
    let mut visited = HashSet::new();
    append_children(None, &children, &mut visited, &mut ordered);
    for entry_id in entries.keys() {
        if visited.insert(entry_id.clone()) {
            ordered.push(entry_id.clone());
            append_children(
                Some(entry_id.clone()),
                &children,
                &mut visited,
                &mut ordered,
            );
        }
    }
    ordered
}

fn append_children(
    parent: Option<PlaylistEntryId>,
    children: &BTreeMap<Option<PlaylistEntryId>, Vec<PlaylistEntryId>>,
    visited: &mut HashSet<PlaylistEntryId>,
    ordered: &mut Vec<PlaylistEntryId>,
) {
    let Some(siblings) = children.get(&parent) else {
        return;
    };
    for entry_id in siblings {
        if visited.insert(entry_id.clone()) {
            ordered.push(entry_id.clone());
            append_children(Some(entry_id.clone()), children, visited, ordered);
        }
    }
}

fn apply_track_bindings(
    ratings: &mut BTreeMap<PortableTrackKey, Register<(PortableTrack, Rating)>>,
    radio: &mut BTreeMap<PortableTrackKey, Register<(PortableTrack, bool)>>,
    bindings: &BTreeMap<PortableTrackKey, Register<PortableTrackKey>>,
) {
    for (placeholder, binding) in bindings {
        if let Some(mut register) = ratings.remove(placeholder) {
            register.value.0.key = binding.value.clone();
            ratings
                .entry(binding.value.clone())
                .and_modify(|current| {
                    if stamp_order(
                        &register.stamp,
                        &register.operation_id,
                        &current.stamp,
                        &current.operation_id,
                    )
                    .is_gt()
                    {
                        *current = register.clone();
                    }
                })
                .or_insert(register);
        }
        if let Some(mut register) = radio.remove(placeholder) {
            register.value.0.key = binding.value.clone();
            radio
                .entry(binding.value.clone())
                .and_modify(|current| {
                    if stamp_order(
                        &register.stamp,
                        &register.operation_id,
                        &current.stamp,
                        &current.operation_id,
                    )
                    .is_gt()
                    {
                        *current = register.clone();
                    }
                })
                .or_insert(register);
        }
    }
}

fn enforce_projection_caps(runtime: &mut RuntimeProjection) {
    runtime.favorites.truncate(FAVORITES_MAX);
    runtime.history.truncate(HISTORY_MAX);
    runtime.radio_favorites.truncate(RADIO_MAX);
    runtime.radio_history.truncate(RADIO_MAX);
    runtime
        .signals
        .artist_affinity
        .retain(|_, weight| *weight != 0.0);
    runtime.playlists.truncate(PLAYLISTS_MAX);
    for playlist in &mut runtime.playlists {
        playlist.entries.truncate(PLAYLIST_ENTRIES_MAX);
    }
    runtime.signals.play_log.sort_by(|left, right| {
        left.played_at
            .cmp(&right.played_at)
            .then(left.event_id.cmp(&right.event_id))
    });
    if runtime.signals.play_log.len() > ENGAGEMENT_EVENTS_MAX {
        let remove = runtime.signals.play_log.len() - ENGAGEMENT_EVENTS_MAX;
        runtime.signals.play_log.drain(..remove);
    }
    if runtime.signals.tracks.len() > SIGNAL_TRACKS_MAX {
        // Eviction order: never-disliked tracks first, oldest play first among them. A dislike is
        // a deliberate signal the station must keep honouring, so disliked entries outlive stale
        // neutral plays.
        let mut eviction = runtime
            .signals
            .tracks
            .iter()
            .map(|(key, signal)| (signal.disliked, signal.last_played_at, key.clone()))
            .collect::<Vec<_>>();
        eviction.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then(left.1.cmp(&right.1))
                .then(left.2.cmp(&right.2))
        });
        for (_, _, key) in eviction
            .into_iter()
            .take(runtime.signals.tracks.len() - SIGNAL_TRACKS_MAX)
        {
            runtime.signals.tracks.remove(&key);
        }
    }
}

fn projection_fingerprint(projection: &RuntimeProjection) -> Result<String, PersonalStateError> {
    // Fingerprint the exact sanitized shape that can round-trip through the four runtime runtime
    // stores. The ledger intentionally retains more raw events and stable playlist IDs than those
    // projections, so hashing the richer in-memory form would report a false mismatch on restart.
    let (library, playlists, signals, station) = projection.clone().into_runtime();
    let runtime = RuntimeProjection::from_runtime(&library, &playlists, &signals, &station);
    Ok(sha256_hex(&serde_json::to_vec(&runtime)?))
}

fn empty_runtime() -> RuntimeProjection {
    RuntimeProjection {
        favorites: Vec::new(),
        history: Vec::new(),
        radio_favorites: Vec::new(),
        radio_history: Vec::new(),
        playlists: Vec::new(),
        signals: RuntimeSignals::default(),
        station: RuntimeStation::default(),
    }
}
