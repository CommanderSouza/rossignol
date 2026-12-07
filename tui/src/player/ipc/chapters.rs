//! Chapter-list parsing: mpv's `chapter-list` property becomes bounded, ordered
//! [`Chapter`]s. Garbage never reaches the UI.

use crate::player::{Chapter, chapter_policy};

/// Parse mpv's `chapter-list` array into bounded, ordered [`Chapter`]s. Garbage never
/// reaches the UI: non-finite/negative times, non-object entries, and boundary noise
/// shorter than [`chapter_policy::MIN_CHAPTER_SECS`] are dropped, and the list is capped
/// at [`chapter_policy::MAX_CHAPTERS`].
pub(super) fn parse_chapter_list(value: &serde_json::Value) -> Vec<Chapter> {
    let Some(entries) = value.as_array() else {
        return Vec::new();
    };
    let mut out: Vec<Chapter> = entries
        .iter()
        .filter_map(|entry| {
            let title = entry.get("title")?.as_str().unwrap_or_default();
            let start = entry.get("time")?.as_f64()?;
            (start.is_finite() && start >= 0.0).then_some(Chapter {
                title: title.to_owned(),
                start_secs: start,
            })
        })
        .collect();
    // Sort by start time (mpv lists them in order, but a hostile/mangled file may not) and
    // drop boundaries that sit closer than the noise floor to the previous one.
    out.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
    out.dedup_by(|a, b| (a.start_secs - b.start_secs).abs() < chapter_policy::MIN_CHAPTER_SECS);
    out.truncate(chapter_policy::MAX_CHAPTERS);
    out
}

#[cfg(test)]
mod chapter_tests;
