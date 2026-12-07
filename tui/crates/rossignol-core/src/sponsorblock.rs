//! Non-music segment skipping shared by both playback owners.
//!
//! The fetcher yields raw SponsorBlock `music_offtopic` ranges; [`sanitize`] turns them into a
//! sorted, non-overlapping list and [`SkipPolicy`] decides when a position report should trigger
//! a seek. Both owners feed it the same observations so they cannot disagree about when to skip.

/// A span of a track, in seconds, that the listener should not hear.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
}

/// Shortest segment worth a seek. Positions arrive about once per second, so anything shorter
/// would be over before the skip lands.
pub const MIN_SEGMENT_SECS: f64 = 2.0;
/// A segment covering this share of the track or more is a mislabeled track, not an interlude.
pub const MAX_COVERAGE: f64 = 0.9;
pub const MAX_SEGMENTS: usize = 50;
/// A skip is pointless when less than this remains in the segment.
const MIN_REMAINING_SECS: f64 = 0.5;
/// A segment ending this close to the end of the track seeks to `duration - TAIL_GUARD_SECS`
/// and lets the track finish through the normal end path.
const TAIL_GUARD_SECS: f64 = 1.0;
/// Run origin for a fresh load, so a segment starting at 0:00 counts as entered by playback.
const FRESH_ORIGIN: f64 = -1.0;
/// Largest forward step between two reports that still counts as uninterrupted playback.
/// Reports arrive once per media second, so one dropped report is the most this allows; a
/// larger step is a seek that landed.
const MAX_NATURAL_STEP_SECS: f64 = 2.0;
/// The first report of a fresh load may arrive a few seconds in.
const MAX_FRESH_START_SECS: f64 = 4.0;
/// Reports are whole media seconds and never go backwards in playback; this absorbs jitter.
const MAX_BACKWARD_JITTER_SECS: f64 = 0.5;

/// Whether `segment` lies inside a known track and covers less than [`MAX_COVERAGE`] of it.
/// An unknown length does not reject here; [`SkipPolicy::observe`] withholds the seek until
/// a positive duration can apply this rule.
fn fits_duration(segment: Segment, duration: Option<f64>) -> bool {
    let Some(duration) = duration.filter(|d| d.is_finite() && *d > 0.0) else {
        return true;
    };
    segment.start < duration && (segment.end - segment.start) < MAX_COVERAGE * duration
}

/// Validate, sort, merge and cap raw segments. `duration` filters only when it is known.
pub fn sanitize(raw: &[(f64, f64)], duration: Option<f64>) -> Vec<Segment> {
    let mut segments: Vec<Segment> = raw
        .iter()
        .filter(|(start, end)| start.is_finite() && end.is_finite() && end > start)
        .map(|&(start, end)| Segment {
            start: start.max(0.0),
            end,
        })
        .filter(|segment| segment.end - segment.start >= MIN_SEGMENT_SECS)
        .filter(|segment| fits_duration(*segment, duration))
        .collect();
    segments.sort_by(|a, b| a.start.total_cmp(&b.start));

    let mut merged: Vec<Segment> = Vec::with_capacity(segments.len());
    for segment in segments {
        match merged.last_mut() {
            Some(last) if segment.start <= last.end => last.end = last.end.max(segment.end),
            _ => merged.push(segment),
        }
    }
    merged.retain(|segment| fits_duration(*segment, duration));
    merged.truncate(MAX_SEGMENTS);
    merged
}

/// What an owner knows at one position report.
#[derive(Debug, Clone, Copy)]
pub struct Observation<'a> {
    pub position: f64,
    pub duration: Option<f64>,
    /// The owner's current `position_epoch`.
    pub epoch: u64,
    /// YouTube id of the loaded track, or `None` when the track is not eligible.
    pub track_id: Option<&'a str>,
    /// A listening seek is pending, a scrub drag is active, or a recovery is in progress.
    pub blocked: bool,
}

/// Skip decisions for the loaded track.
///
/// A segment is skipped only when uninterrupted playback carried the position into it: the
/// current run must have started before the segment. A seek, resume or recovery that lands
/// inside a segment starts a new run there, so the listener hears what they asked for.
#[derive(Debug, Default)]
pub struct SkipPolicy {
    segments: Option<(String, Vec<Segment>)>,
    /// Where the current uninterrupted run began. `None` until two consecutive reports confirm
    /// one, because the first report after a seek can predate the seek.
    run_origin: Option<f64>,
    last: Option<f64>,
    /// Target of a skip already sent. Blocks further decisions until the player catches up.
    pending_skip: Option<f64>,
    /// The skip's own seek has been admitted, so the next epoch increment is ours.
    own_bump_expected: bool,
    epoch: u64,
}

impl SkipPolicy {
    /// A track was loaded at `epoch` (the epoch after the load's own bump).
    pub fn on_load(&mut self, epoch: u64) {
        self.segments = None;
        self.run_origin = Some(FRESH_ORIGIN);
        self.last = Some(FRESH_ORIGIN);
        self.pending_skip = None;
        self.own_bump_expected = false;
        self.epoch = epoch;
    }

    pub fn set_segments(&mut self, youtube_id: String, segments: Vec<Segment>) {
        self.segments = Some((youtube_id, segments));
    }

    /// Sanitized segments currently loaded for `track_id`, or an empty slice.
    pub fn segments_for(&self, track_id: &str) -> &[Segment] {
        match self.segments.as_ref() {
            Some((id, segments)) if id == track_id => segments.as_slice(),
            _ => &[],
        }
    }

    /// The skip's seek was admitted. The one epoch increment that follows is its own, not a
    /// foreign discontinuity.
    pub fn skip_committed(&mut self) {
        self.own_bump_expected = true;
    }

    /// Drop a sent skip that the owner could not commit.
    pub fn skip_abandoned(&mut self) {
        self.pending_skip = None;
        self.own_bump_expected = false;
    }

    /// Returns the seek target when this report shows playback running into a segment.
    pub fn observe(&mut self, obs: Observation<'_>) -> Option<f64> {
        if obs.epoch != self.epoch {
            let own = std::mem::take(&mut self.own_bump_expected)
                && obs.epoch == self.epoch.wrapping_add(1);
            self.epoch = obs.epoch;
            if !own {
                self.run_origin = None;
                self.last = Some(obs.position);
                self.pending_skip = None;
                return None;
            }
        }
        if let Some(target) = self.pending_skip {
            self.last = Some(obs.position);
            if obs.position >= target - MIN_REMAINING_SECS {
                self.pending_skip = None;
                self.run_origin = Some(obs.position);
            }
            return None;
        }
        let last = self.last.replace(obs.position);
        let natural = match last {
            Some(last) if last == FRESH_ORIGIN => {
                (0.0..=MAX_FRESH_START_SECS).contains(&obs.position)
            }
            Some(last) => {
                (-MAX_BACKWARD_JITTER_SECS..=MAX_NATURAL_STEP_SECS).contains(&(obs.position - last))
            }
            None => false,
        };
        if !natural {
            self.run_origin = None;
            return None;
        }
        // The earlier report of the pair can predate a seek, so the run starts at the later
        // one. A fresh load keeps the origin it was given.
        self.run_origin.get_or_insert(obs.position);
        if obs.blocked {
            return None;
        }
        let origin = self.run_origin?;
        let track_id = obs.track_id?;
        let (stored_id, segments) = self.segments.as_ref()?;
        if stored_id != track_id {
            return None;
        }
        // `MAX_COVERAGE` needs a positive length. Until one is known, a fresh 0:00 report
        // must not seek a mislabeled full-track span to its far end; the next report decides.
        let duration = obs.duration.filter(|d| d.is_finite() && *d > 0.0)?;
        let segment = segments.iter().find(|segment| {
            fits_duration(**segment, Some(duration))
                && origin < segment.start
                && obs.position >= segment.start
                && obs.position < segment.end
                && segment.end - obs.position >= MIN_REMAINING_SECS
        })?;
        let target = if segment.end >= duration - TAIL_GUARD_SECS {
            duration - TAIL_GUARD_SECS
        } else {
            segment.end
        };
        if target <= obs.position {
            return None;
        }
        self.pending_skip = Some(target);
        Some(target)
    }
}

#[cfg(test)]
mod tests;
