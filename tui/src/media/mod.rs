//! OS media-session integration (Linux MPRIS).
//!
//! This is the platform-independent layer. The core (the TUI reducer) stays the single source of truth: it builds a [`MediaSnapshot`] after projected
//! state changes and hands it to [`MediaSession::publish`], which diffs against the last
//! published snapshot and forwards only the changed facets to the platform backend. Ordinary
//! playback progress uses [`MediaSession::rebase_position`] so platform clocks retain the exact
//! pre-optimization correction cadence without rebuilding metadata-bearing snapshots.
//! Inbound OS events (media keys, widget buttons, scrubber drags, AirPods gestures)
//! arrive as [`MediaCommand`]s through the sink given at construction and flow through
//! the normal reducer/engine paths — the backend never mutates state optimistically.
//!
//! Backend init failure (no session bus, WinRT unavailable, …) is non-fatal: the app
//! keeps running with media controls disabled and one warning line in the log.

pub mod artwork;

mod delivery;

mod mpris;

use mpris as platform_backend;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::queue::Repeat;
use crate::util::delivery::{CallbackCancellation, DeliveryResult};

/// A control command originating from the OS media session, normalized across
/// platforms. Applied through the same reducer/engine paths a keypress
/// uses, so it works regardless of the TUI's input mode.
// Each backend constructs its own subset (e.g. only MPRIS emits SetVolume/OpenUri,
// only macOS emits Like/Dislike), so per-platform builds see "unused" variants.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub enum MediaCommand {
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Previous,
    /// Relative seek in seconds (negative = backward).
    SeekBy(f64),
    /// Absolute seek to a position in seconds (scrubber drag / `SetPosition`).
    SeekTo(f64),
    SetShuffle(bool),
    SetRepeat(Repeat),
    /// App volume, `0.0..=1.0` (Linux MPRIS `Volume` writes only).
    SetVolume(f64),
    /// Playback-rate change (MPRIS `Rate` writes). `0.0` means pause per the MPRIS spec.
    SetRate(f64),
    /// Open a YouTube / YouTube Music URL (MPRIS `OpenUri`).
    OpenUri(String),
    /// Toggle the current track's like (favorite) state (macOS `likeCommand`).
    Like,
    /// Toggle the current track's dislike state (macOS `dislikeCommand`).
    Dislike,
    /// Quit the player (MPRIS `Quit`).
    Quit,
}

/// The coarse transport state reported to the OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaPlaybackStatus {
    Playing,
    Paused,
    Stopped,
}

/// Which transport actions are currently possible; drives button enablement
/// (SMTC `Is*Enabled`, MPRIS `Can*`, macOS `isEnabled`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MediaCaps {
    pub can_next: bool,
    pub can_previous: bool,
    pub can_seek: bool,
    pub can_play: bool,
    pub can_pause: bool,
}

/// The current track's metadata, as shown by OS media surfaces.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaTrack {
    /// Stable per-track key (the queue `video_id`; also keys the artwork cache).
    pub key: String,
    pub title: String,
    /// Display artist; empty when unknown (adapters omit the field then).
    pub artist: String,
    /// Album name when the catalog knows it (`xesam:album`).
    pub album: Option<String>,
    /// Track length in seconds; `None` for live streams (radio).
    pub duration: Option<f64>,
    pub is_live: bool,
    /// Shareable `https://` URL (`xesam:url`), when the track has a YouTube origin.
    pub url: Option<String>,
    /// Remote artwork URL fallback (MPRIS clients accept `https://` art URLs).
    pub art_remote_url: Option<String>,
    /// Cache-resolved local artwork file, once the async fetch has landed.
    pub art_file: Option<PathBuf>,
    /// Where the artwork cache should fetch this track's art from.
    pub art_query: Option<artwork::ArtQuery>,
    /// Current like/dislike state (drives macOS feedback-command `isActive`).
    pub liked: bool,
    pub disliked: bool,
}

/// A point-in-time copy of everything the OS media session cares about.
#[derive(Debug, Clone)]
pub struct MediaSnapshot {
    /// `None` = idle (empty queue): metadata cleared, status `Stopped`.
    pub track: Option<MediaTrack>,
    pub status: MediaPlaybackStatus,
    /// Playback position in seconds, valid as of `captured_at`.
    pub position: f64,
    /// When `position` was sampled; backends interpolate `position +
    /// elapsed × rate` while `status == Playing` (the spec's position clock).
    pub captured_at: Instant,
    /// Playback speed multiplier (mpv `speed`; interpolation + MPRIS `Rate`).
    pub rate: f64,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// App volume `0.0..=1.0` (MPRIS `Volume`).
    pub volume: f64,
    pub caps: MediaCaps,
    /// Bumped by the core on every position discontinuity (seek, track (re)start),
    /// so backends know to re-announce the position (`Seeked` signal, timeline
    /// reset, `ElapsedPlaybackTime` update) — per the spec, playback progress
    /// itself never triggers an update.
    pub position_epoch: u64,
}

impl MediaSnapshot {
    fn track_key(&self) -> Option<&str> {
        self.track.as_ref().map(|track| track.key.as_str())
    }

    /// An idle snapshot (empty queue, nothing loaded). Seeds the Linux/Windows
    /// backends' local state, so it reads as dead code on macOS builds.
    #[allow(dead_code)]
    pub fn idle() -> Self {
        Self {
            track: None,
            status: MediaPlaybackStatus::Stopped,
            position: 0.0,
            captured_at: Instant::now(),
            rate: 1.0,
            shuffle: false,
            repeat: Repeat::Off,
            volume: 1.0,
            caps: MediaCaps::default(),
            position_epoch: 0,
        }
    }

    /// The interpolated position "now": frozen while paused/stopped, advancing at
    /// `rate` while playing, clamped to the track length when known.
    pub fn position_now(&self) -> f64 {
        let mut pos = self.position;
        if self.status == MediaPlaybackStatus::Playing {
            pos += self.captured_at.elapsed().as_secs_f64() * self.rate;
        }
        if let Some(len) = self.track.as_ref().and_then(|t| t.duration) {
            pos = pos.min(len);
        }
        pos.max(0.0)
    }

    /// Copy the core-authored discontinuity token into a backend's retained
    /// position clock. This never advances the epoch; App bump helpers
    /// remain the only writers that create a new discontinuity.
    pub(super) fn copy_delivery_clock_from_core(&mut self, core_position_epoch: u64) {
        self.position_epoch = core_position_epoch;
    }
}

/// Which facets of the snapshot changed since the last publish. Backends apply only
/// what changed (diff-based: no `PropertiesChanged` spam, no `Update()` churn).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MediaChanges {
    /// Track identity or its displayed metadata changed → full metadata rebuild.
    pub track: bool,
    /// Artwork became available / changed for the *same* track → art-only refresh.
    pub artwork: bool,
    pub status: bool,
    /// Position discontinuity (seek / track restart) → re-announce position.
    pub position: bool,
    /// Shuffle / repeat / rate / volume changed.
    pub options: bool,
    pub caps: bool,
    /// Like/dislike state changed (macOS feedback-button highlight).
    pub feedback: bool,
}

impl MediaChanges {
    fn all() -> Self {
        Self {
            track: true,
            artwork: true,
            status: true,
            position: true,
            options: true,
            caps: true,
            feedback: true,
        }
    }

    /// Preserve every changed facet when several snapshots collapse into one
    /// platform update. The newest snapshot supplies values; this union says which
    /// values must be re-announced so an intermediate edge is never forgotten.
    #[allow(dead_code)] // used by Linux MPRIS and Windows SMTC, not the macOS build
    pub(crate) fn merge(&mut self, newer: Self) {
        self.track |= newer.track;
        self.artwork |= newer.artwork;
        self.status |= newer.status;
        self.position |= newer.position;
        self.options |= newer.options;
        self.caps |= newer.caps;
        self.feedback |= newer.feedback;
    }
}

/// Compute which facets differ between two snapshots. Position *values* are
/// deliberately ignored — only an epoch bump (a discontinuity) counts, so ordinary
/// playback progress never causes an OS update.
pub fn diff(old: &MediaSnapshot, new: &MediaSnapshot) -> MediaChanges {
    let track = match (&old.track, &new.track) {
        (None, None) => false,
        (Some(a), Some(b)) => {
            a.key != b.key
                || a.title != b.title
                || a.artist != b.artist
                || a.album != b.album
                || a.duration != b.duration
                || a.is_live != b.is_live
                || a.url != b.url
        }
        _ => true,
    };
    let artwork = track
        || match (&old.track, &new.track) {
            (Some(a), Some(b)) => a.art_file != b.art_file || a.art_remote_url != b.art_remote_url,
            _ => false,
        };
    let feedback = match (&old.track, &new.track) {
        (Some(a), Some(b)) => a.liked != b.liked || a.disliked != b.disliked,
        (None, None) => false,
        _ => true,
    };
    MediaChanges {
        track,
        artwork,
        status: old.status != new.status,
        position: old.position_epoch != new.position_epoch || old.track_key() != new.track_key(),
        options: old.shuffle != new.shuffle
            || old.repeat != new.repeat
            || (old.rate - new.rate).abs() > 1e-3
            || (old.volume - new.volume).abs() > 5e-3,
        caps: old.caps != new.caps,
        feedback,
    }
}

/// Shared type for the command sink handed to backends.
pub type CommandSink = Arc<dyn Fn(MediaCommand) -> DeliveryResult + Send + Sync>;
type CancellableCommandSink =
    Arc<dyn Fn(MediaCommand, &CallbackCancellation) -> DeliveryResult + Send + Sync>;

/// Extract a YouTube video id from a watch/share URL for MPRIS `OpenUri` and the search-box
/// paste shortcut. Recognizes `…/watch?v=…`, `youtu.be/…`, `…/shorts/…`, `…/embed/…`,
/// `…/live/…`, and `youtube-nocookie.com/embed/…`. Host is matched case-insensitively with a
/// trailing dot stripped. A `watch?v=X&list=Y` link resolves to the *video* X (a pasted watch
/// link means that track, not the playlist it was opened from).
pub fn parse_youtube_video_id(uri: &str) -> Option<String> {
    let uri = uri.trim();
    // Scheme is case-insensitive (RFC 3986).
    let rest = strip_prefix_ci(uri, "https://").or_else(|| strip_prefix_ci(uri, "http://"))?;
    let id = if let Some(after_host) = rest.strip_prefix("youtu.be/") {
        after_host
    } else {
        let (host, path) = rest.split_once('/')?;
        // Normalize the host: strip a trailing dot (`youtube.com.`) and lowercase it.
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        match host.as_str() {
            "music.youtube.com" | "www.youtube.com" | "youtube.com" | "m.youtube.com" => {
                if let Some(query) = path.strip_prefix("watch?") {
                    query
                        .split('&')
                        .find_map(|param| param.strip_prefix("v="))?
                } else {
                    path.strip_prefix("shorts/")
                        .or_else(|| path.strip_prefix("embed/"))
                        .or_else(|| path.strip_prefix("live/"))?
                }
            }
            // Privacy-enhanced player only carries ids via /embed/.
            "www.youtube-nocookie.com" | "youtube-nocookie.com" => path.strip_prefix("embed/")?,
            _ => return None,
        }
    };
    // YouTube ids are 11 chars today; accept a small range to stay future-proof while rejecting
    // obviously-truncated fragments. `leading_id` also rejects a concatenated second-URL paste.
    leading_id(id, 8, 16)
}

/// Case-insensitive `strip_prefix`, char-boundary-safe (`prefix` is ASCII here).
fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

/// Take the leading id-charset run off `raw`, requiring it to end at a real URL
/// boundary (`?`, `&`, `#`, `/`, or the end of the string). A run stopped by anything
/// else — e.g. the `:` of a second URL pasted right behind the first — is a mangled
/// paste, not an id.
fn leading_id(raw: &str, min: usize, max: usize) -> Option<String> {
    let end = raw
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '-' || *c == '_'))
        .map_or(raw.len(), |(i, _)| i);
    let (id, rest) = raw.split_at(end);
    if !matches!(rest.chars().next(), None | Some('?' | '&' | '#' | '/')) {
        return None;
    }
    (id.len() >= min && id.len() <= max).then(|| id.to_owned())
}

/// Extract a YouTube playlist id from a playlist URL
/// (`{music,www,m,}.youtube.com/playlist?list=…`). Watch URLs carrying a `list=` param
/// are deliberately *not* matched — a pasted watch link means that video, not the
/// playlist it was opened from.
pub fn parse_youtube_playlist_id(uri: &str) -> Option<String> {
    let uri = uri.trim();
    let rest = uri
        .strip_prefix("https://")
        .or_else(|| uri.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/')?;
    if !matches!(
        host,
        "music.youtube.com" | "www.youtube.com" | "youtube.com" | "m.youtube.com"
    ) {
        return None;
    }
    let id = path
        .strip_prefix("playlist?")?
        .split('&')
        .find_map(|param| param.strip_prefix("list="))?;
    // Playlist ids vary by kind ("PL…" 34, "OLAK5uy_…" 41, mixes longer); bound loosely.
    leading_id(id, 8, 64)
}

/// The facade owned by the run loop. Construction never fails: a
/// backend that can't initialize just leaves the session inert (A-2 in the spec).
const BACKEND_RETRY_DELAY: Duration = Duration::from_millis(250);
const MEDIA_DURATION_UPDATE_INTERVAL: Duration = Duration::from_secs(15);

pub struct MediaSession {
    /// Backend init failed (no session bus, WinRT unavailable, …), or the session was retired
    /// at shutdown. Latched so the one warning isn't retried/re-logged on every message.
    failed: bool,
    /// Whether the session has claimed the OS media surface yet. On macOS/Windows we
    /// wait for the first *playing* snapshot so merely launching the app never steals
    /// the system Now Playing slot from another player; MPRIS registers eagerly so
    /// desktop widgets can offer "resume" right away.
    activated: bool,
    backend: Option<platform_backend::Backend>,
    last: Option<MediaSnapshot>,
    cmd_sink: CancellableCommandSink,
    callback_cancellation: CallbackCancellation,
    /// A prior Windows initialization worker timed out and is still retiring. Retry at a bounded
    /// cadence without latching a permanent failure or spawning a concurrent SMTC worker.
    backend_retry_after: Option<Instant>,
    /// Last accepted length change and the deadline for any coalesced correction.
    duration_changed_at: Option<Instant>,
    duration_publish_at: Option<Instant>,
    artwork: artwork::ArtworkCache,
    /// Last artwork key requested, so a track change requests its art exactly once.
    art_requested: Option<String>,
}

impl MediaSession {
    pub fn new(
        cmd_sink: impl Fn(MediaCommand) -> DeliveryResult + Send + Sync + 'static,
        art_sink: impl Fn(artwork::MediaArtworkReady) + Send + Sync + 'static,
    ) -> Self {
        Self::new_cancellable(move |command, _cancellation| cmd_sink(command), art_sink)
    }

    /// Construct a media session whose platform callback can release bounded backpressure when
    /// that backend generation is retired. Kept crate-private so the public constructor retains
    /// its existing source-compatible callback contract.
    pub(crate) fn new_cancellable(
        cmd_sink: impl Fn(MediaCommand, &CallbackCancellation) -> DeliveryResult + Send + Sync + 'static,
        art_sink: impl Fn(artwork::MediaArtworkReady) + Send + Sync + 'static,
    ) -> Self {
        let cmd_sink: CancellableCommandSink = Arc::new(cmd_sink);
        Self {
            failed: false,
            activated: false,
            backend: None,
            last: None,
            cmd_sink,
            callback_cancellation: CallbackCancellation::new(),
            backend_retry_after: None,
            duration_changed_at: None,
            duration_publish_at: None,
            artwork: artwork::ArtworkCache::spawn(art_sink),
            art_requested: None,
        }
    }

    /// Tear the OS session down for good at shutdown. A callback retaining an exact command is
    /// released before the platform backend joins its producer thread; the application-wide owner
    /// ingress intentionally stays open. Later publishes are inert.
    pub fn retire(&mut self) {
        self.failed = true;
        self.activated = false;
        self.last = None;
        self.backend_retry_after = None;
        self.duration_changed_at = None;
        self.duration_publish_at = None;
        self.callback_cancellation.cancel();
        self.backend = None; // Drop tears down the platform session.
    }

    /// Whether a delayed duration update or platform retry is ready to publish.
    pub(crate) fn publish_due(&self) -> bool {
        self.publish_deadline()
            .is_some_and(|deadline| Instant::now() >= deadline)
    }

    pub(crate) fn publish_deadline(&self) -> Option<Instant> {
        if !self.failed {
            self.backend_retry_after.or(self.duration_publish_at)
        } else {
            None
        }
    }

    /// Publish the core's current state. Diffs against the previous snapshot and
    /// forwards only the changed facets; a no-change publish costs one comparison.
    pub fn publish(&mut self, mut snapshot: MediaSnapshot) {
        // The artwork cache is owner state, not platform-session state: its resolved
        // file is also read by the player view, so art must resolve ahead of every platform gate
        // below — a disabled/failed/backing-off/not-yet-activated session
        // (paused-at-rest restore) still wants the current track's art. The
        // request is per-track deduplicated, so running it first costs nothing extra
        // on the platform path.
        self.request_artwork(&snapshot);
        if self.failed {
            return;
        }
        if let Some(retry_after) = self.backend_retry_after {
            if Instant::now() < retry_after {
                return;
            }
            self.backend_retry_after = None;
        }

        // Hold back until the first actually-playing snapshot on platforms where a
        // single Now Playing slot exists (macOS) or a blank session would show (SMTC).
        if !self.activated {
            if snapshot.status != MediaPlaybackStatus::Playing && !platform_backend::EAGER {
                return;
            }
            self.activated = true;
            if self.backend.is_none() {
                let cmd_sink = Arc::clone(&self.cmd_sink);
                let cancellation = self.callback_cancellation.clone();
                let backend_sink: CommandSink =
                    Arc::new(move |command| cmd_sink(command, &cancellation));
                match platform_backend::Backend::new(backend_sink) {
                    Ok(backend) => {
                        self.backend_retry_after = None;
                        self.backend = Some(backend);
                    }
                    Err(e) => {
                        if retryable_backend_init_error(&e) {
                            self.defer_backend_init_retry();
                            tracing::debug!(
                                error = %e,
                                retry_ms = BACKEND_RETRY_DELAY.as_millis(),
                                "media backend is still retiring; initialization will retry"
                            );
                            return;
                        }
                        // A timed-out platform constructor may still be retiring off-thread.
                        // Fence any late callback before allowing a future off→on retry.
                        self.callback_cancellation.cancel();
                        tracing::warn!(error = %e, "media controls disabled: platform session init failed");
                        self.failed = true;
                        return;
                    }
                }
            }
        }

        let now = Instant::now();
        self.coalesce_duration(&mut snapshot, now);
        let changes = match &self.last {
            Some(last) => diff(last, &snapshot),
            None => MediaChanges::all(),
        };
        if let Some(backend) = self.backend.as_mut() {
            // Always hand the backend the fresh snapshot (it re-bases its position
            // clock from it), but only make OS calls for the changed facets.
            match backend.apply(&snapshot, changes) {
                Ok(receipt) => {
                    tracing::trace!(?receipt, "media snapshot accepted");
                    self.backend_retry_after = None;
                    self.remember_published(snapshot, now);
                }
                Err(error) => {
                    tracing::warn!(%error, "media snapshot was not accepted");
                    if error == crate::util::delivery::DeliveryError::Closed {
                        self.callback_cancellation.cancel();
                        self.backend = None;
                        self.failed = true;
                    } else {
                        self.arm_backend_retry();
                    }
                }
            }
        } else {
            self.remember_published(snapshot, now);
        }
    }

    /// mpv can revise a stream's estimated duration on every read. Keep the last
    /// advertised length during the interval, while forwarding other updates normally.
    fn coalesce_duration(&mut self, snapshot: &mut MediaSnapshot, now: Instant) {
        self.duration_publish_at = None;
        let Some(previous) = self.last.as_ref().and_then(|last| last.track.as_ref()) else {
            return;
        };
        let Some(track) = snapshot
            .track
            .as_mut()
            .filter(|track| track.key == previous.key)
        else {
            return;
        };
        if track.duration == previous.duration {
            return;
        }
        if matches!((previous.duration, track.duration), (Some(a), Some(b)) if (a - b).abs() < 1.0)
        {
            track.duration = previous.duration;
        } else if let Some(changed_at) = self.duration_changed_at {
            let deadline = changed_at + MEDIA_DURATION_UPDATE_INTERVAL;
            if now < deadline {
                track.duration = previous.duration;
                self.duration_publish_at = Some(deadline);
            }
        }
    }

    fn remember_published(&mut self, snapshot: MediaSnapshot, now: Instant) {
        let duration = snapshot.track.as_ref().and_then(|track| track.duration);
        if self.last.as_ref().and_then(MediaSnapshot::track_key) != snapshot.track_key() {
            self.duration_changed_at = duration.map(|_| now);
        } else if self
            .last
            .as_ref()
            .and_then(|last| last.track.as_ref())
            .and_then(|track| track.duration)
            != duration
        {
            self.duration_changed_at = Some(now);
        }
        self.last = Some(snapshot);
    }

    fn arm_backend_retry(&mut self) {
        self.backend_retry_after = Some(Instant::now() + BACKEND_RETRY_DELAY);
    }

    fn defer_backend_init_retry(&mut self) {
        self.activated = false;
        self.arm_backend_retry();
    }

    /// Rebase only the scalar playback clock after a `time-pos` update.
    ///
    /// Every progress sample must still reach the platform backend even when no snapshot facet
    /// changed: Linux and Windows interpolate their own clocks and use these calls to correct
    /// them. Reusing the retained metadata keeps that cadence while a progress turn neither
    /// rebuilds nor clones track strings, paths, artwork, or capabilities.
    /// Returns `true` only when the platform has not activated yet and the caller must publish one
    /// full current snapshot. This preserves lazy first-play activation on macOS/Windows.
    pub fn rebase_position(&mut self, position: f64, captured_at: Instant) -> bool {
        if self.failed {
            return false;
        }
        if !self.activated {
            return true;
        }
        let Some(snapshot) = self.last.as_mut() else {
            return true;
        };
        snapshot.position = position;
        snapshot.captured_at = captured_at;
        if let Some(backend) = self.backend.as_mut() {
            match backend.apply(snapshot, MediaChanges::default()) {
                Ok(receipt) => tracing::trace!(?receipt, "media position rebase accepted"),
                Err(crate::util::delivery::DeliveryError::Closed) => {
                    self.callback_cancellation.cancel();
                    self.backend = None;
                    self.failed = true;
                }
                Err(error) => {
                    tracing::trace!(%error, "media position rebase was not accepted");
                }
            }
        }
        false
    }

    /// Kick the async artwork fetch when a new track appears; the result comes back
    /// through the core (as a message) and lands in a later snapshot's `art_file`.
    fn request_artwork(&mut self, snapshot: &MediaSnapshot) {
        let Some(track) = &snapshot.track else {
            self.art_requested = None;
            return;
        };
        if track.art_file.is_some() || self.art_requested.as_deref() == Some(track.key.as_str()) {
            return;
        }
        if let Some(query) = &track.art_query {
            match self.artwork.request(track.key.clone(), query.clone()) {
                Ok(receipt) => {
                    tracing::trace!(?receipt, key = %track.key, "media artwork request accepted");
                    self.art_requested = Some(track.key.clone());
                }
                Err(error) => {
                    // Leave `art_requested` untouched so the next publish retries.
                    tracing::warn!(%error, key = %track.key, "media artwork request was not accepted");
                }
            }
        }
    }
}

fn retryable_backend_init_error(error: &anyhow::Error) -> bool {
    let _ = error;
    false
}

impl Drop for MediaSession {
    fn drop(&mut self) {
        // Rust drops fields after `Drop::drop`; take the backend explicitly so cancellation is
        // always visible before a platform destructor performs a synchronous worker join.
        self.callback_cancellation.cancel();
        self.backend.take();
    }
}

#[cfg(test)]
mod tests;
