//! Local Deck formatting and row helper functions.

use super::App;
use super::local_import_helpers::*;
use super::types::ImportReviewAction;
use crate::api::Song;
use crate::transfer::session::{ImportSessionRow, ImportSessionRowStatus};

pub(in crate::app) fn push_local_scan_root(
    roots: &mut Vec<crate::local::LocalScanRoot>,
    root: crate::local::LocalScanRoot,
) {
    if let Some(existing) = roots.iter_mut().find(|existing| existing.path == root.path) {
        existing.recursive |= root.recursive;
        if existing.recursive {
            existing.max_depth = None;
        } else if existing.max_depth.is_none() {
            existing.max_depth = root.max_depth;
        } else if let Some(incoming) = root.max_depth {
            existing.max_depth = Some(existing.max_depth.unwrap_or(0).max(incoming));
        }
    } else {
        roots.push(root);
    }
}

pub(in crate::app) fn local_track_text(app: &App, track: &crate::local::LocalTrack) -> String {
    local_song_text(app, &track.to_song())
}

pub(in crate::app) fn local_song_text(app: &App, song: &Song) -> String {
    let title = app.display_title(song);
    let artist = app.display_artist(song);
    if song.duration.is_empty() {
        format!("{title} - {artist}")
    } else {
        format!("{title} - {artist}  ({})", song.duration)
    }
}

pub(in crate::app) fn local_import_session_text(session_id: &str, track_count: usize) -> String {
    if let Ok(session) = crate::transfer::session::ImportSession::load(session_id) {
        let ready_plan = crate::transfer::review_action::plan_ready_candidates(session_id).ok();
        let ready = ready_plan
            .as_ref()
            .map(|plan| plan.ready_count.to_string())
            .unwrap_or_else(|| "?".to_owned());
        let total = ready_plan
            .as_ref()
            .map_or(session.counts.total, |plan| plan.total_count);
        let review = ready_plan
            .as_ref()
            .map_or(session.counts.ambiguous, |plan| plan.review_left);
        let missing = ready_plan
            .as_ref()
            .map_or(session.counts.not_found, |plan| plan.missing_left);
        let local_files = session
            .rows
            .iter()
            .filter(|row| row.local_path.is_some())
            .count();
        let failed = session
            .rows
            .iter()
            .filter(|row| !row.errors.is_empty())
            .count();
        return format!(
            "{session_id}  (Ready {ready}/{total} · Local {local_files}/{total} · {failed} failed · {review} review · {missing} missing · {} pending)",
            session.counts.pending
        );
    }
    format!("{session_id}  ({track_count} {})", "tracks")
}

pub(in crate::app) fn push_import_session_summary_details(
    lines: &mut Vec<String>,
    session_id: &str,
) {
    let Ok(session) = crate::transfer::session::ImportSession::load(session_id) else {
        return;
    };
    let local_files = session
        .rows
        .iter()
        .filter(|row| row.local_path.is_some())
        .count();
    let failed = session
        .rows
        .iter()
        .filter(|row| !row.errors.is_empty())
        .count();
    push_detail_line(
        lines,
        "Rows",
        format!("{} {}", session.counts.total, "rows"),
    );
    let ready_plan = crate::transfer::review_action::plan_ready_candidates(session_id).ok();
    let ready = ready_plan
        .as_ref()
        .map(|plan| plan.ready_count.to_string())
        .unwrap_or_else(|| "?".to_owned());
    let total = ready_plan
        .as_ref()
        .map_or(session.counts.total, |plan| plan.total_count);
    push_detail_line(lines, "Ready", format!("{ready}/{total}"));
    push_detail_line(lines, "Local", format!("{local_files}/{total}"));
    push_detail_line(lines, "Failed", failed.to_string());
    push_detail_line(
        lines,
        "Review",
        ready_plan
            .as_ref()
            .map_or(session.counts.ambiguous, |plan| plan.review_left)
            .to_string(),
    );
    push_detail_line(
        lines,
        "Missing",
        ready_plan
            .as_ref()
            .map_or(session.counts.not_found, |plan| plan.missing_left)
            .to_string(),
    );
    push_detail_line(lines, "Pending", session.counts.pending.to_string());
    push_detail_line(lines, "Source", session.source.display());
    push_detail_line(lines, "Destination", session.destination.display());
}

pub(in crate::app) fn push_detail_line(
    lines: &mut Vec<String>,
    label: &str,
    value: impl AsRef<str>,
) {
    let value = value.as_ref().trim();
    if !value.is_empty() {
        lines.push(format!("{label}: {value}"));
    }
}

pub(in crate::app) fn format_album_year(album: Option<&str>, year: Option<i32>) -> Option<String> {
    match (album.map(str::trim).filter(|album| !album.is_empty()), year) {
        (Some(album), Some(year)) => Some(format!("{album} · {year}")),
        (Some(album), None) => Some(album.to_owned()),
        (None, Some(year)) => Some(year.to_string()),
        (None, None) => None,
    }
}

pub(in crate::app) fn format_disc_track(
    disc_no: Option<u32>,
    track_no: Option<u32>,
) -> Option<String> {
    match (disc_no, track_no) {
        (Some(disc), Some(track)) => Some(format!("disc {disc} · track {track}")),
        (Some(disc), None) => Some(format!("disc {disc}")),
        (None, Some(track)) => Some(format!("track {track}")),
        (None, None) => None,
    }
}

pub(in crate::app) fn format_audio_format(format: &crate::local::AudioFormat) -> String {
    match format {
        crate::local::AudioFormat::Aac => "AAC".to_owned(),
        crate::local::AudioFormat::Flac => "FLAC".to_owned(),
        crate::local::AudioFormat::M4a => "M4A".to_owned(),
        crate::local::AudioFormat::Mp3 => "MP3".to_owned(),
        crate::local::AudioFormat::Ogg => "OGG".to_owned(),
        crate::local::AudioFormat::Opus => "OPUS".to_owned(),
        crate::local::AudioFormat::Wav => "WAV".to_owned(),
        crate::local::AudioFormat::Wma => "WMA".to_owned(),
        crate::local::AudioFormat::Other(ext) => ext.to_ascii_uppercase(),
    }
}

pub(in crate::app) fn format_sample_rate(hz: u32) -> String {
    if hz >= 1000 {
        let whole = hz / 1000;
        let tenth = (hz % 1000) / 100;
        if tenth == 0 {
            format!("{whole} kHz")
        } else {
            format!("{whole}.{tenth} kHz")
        }
    } else {
        format!("{hz} Hz")
    }
}

pub(in crate::app) fn format_bitrate(value: u32) -> String {
    let kbps = if value >= 1000 { value / 1000 } else { value };
    format!("{kbps} kbps")
}

pub(in crate::app) fn format_embedded_cover_count(count: usize) -> String {
    if count == 0 {
        "no embedded cover".to_owned()
    } else if count == 1 {
        "1 track with embedded cover".to_owned()
    } else {
        format!("{count} {}", "tracks with embedded cover")
    }
}

pub(in crate::app) fn format_local_scan_progress(
    progress: &crate::local::LocalScanProgress,
) -> String {
    let mut text = format!(
        "{}: {} {}, {} {}, {} {}",
        "Scanning local music",
        progress.seen,
        "seen",
        progress.indexed,
        "indexed",
        progress.skipped,
        "skipped"
    );
    if progress.errors > 0 {
        text.push_str(&format!(", {} {}", progress.errors, "errors"));
    }
    if let Some(current) = &progress.current {
        text.push_str(" - ");
        text.push_str(&current.display().to_string());
    }
    text
}

pub(in crate::app) fn local_album_matches_filter(
    album: &crate::local::LocalAlbum,
    query: &str,
) -> bool {
    let year = album.year.map(|year| year.to_string()).unwrap_or_default();
    let track_count = album.track_count.to_string();
    crate::local::query::fields_match_query(
        [
            album.title.as_str(),
            album.album_artist.as_str(),
            year.as_str(),
            track_count.as_str(),
        ],
        query,
    )
}

pub(in crate::app) fn sort_local_tracks(tracks: &mut Vec<&crate::local::LocalTrack>) {
    tracks.sort_by(|a, b| {
        a.disc_no
            .cmp(&b.disc_no)
            .then_with(|| a.track_no.cmp(&b.track_no))
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.title.cmp(&b.title))
    });
}

pub(in crate::app) fn format_local_duration_ms(ms: u64) -> String {
    let total = ms / 1000;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

pub(in crate::app) fn push_import_session_row_metadata_details(
    lines: &mut Vec<String>,
    session_id: &str,
    source_order: u32,
    row: &ImportSessionRow,
) {
    push_detail_line(lines, "Import session", session_id);
    push_detail_line(lines, "Row", format!("#{source_order}"));
    push_detail_line(lines, "Status", import_session_row_status_label(row));
    if let Some(detail) = import_session_row_status_detail(row) {
        push_detail_line(lines, "Status detail", detail);
    }
    push_detail_line(lines, "Title", row.title.clone());
    push_detail_line(lines, "Artist", import_session_row_artist(row));
    if let Some(album) = row.album.clone() {
        push_detail_line(lines, "Album", album);
    }
    if !row.album_artists.is_empty() {
        push_detail_line(lines, "Album artist", row.album_artists.join(", "));
    }
    if let Some(release_date) = row.album_release_date.clone() {
        push_detail_line(lines, "Release date", release_date);
    }
    if let Some(number) = format_disc_track(row.disc_number, row.track_number) {
        push_detail_line(lines, "Track", number);
    }
    if let Some(duration) = row.duration_secs {
        push_detail_line(
            lines,
            "Duration",
            format_local_duration_ms(u64::from(duration) * 1000),
        );
    }
    if let Some(isrc) = row.isrc.clone() {
        push_detail_line(lines, "ISRC", isrc);
    }
    if let Some(explicit) = row.explicit {
        push_detail_line(lines, "Explicit", yes_no(explicit));
    }
    push_detail_line(lines, "Source", row.source_key.clone());
    if let Some(url) = row
        .source_url
        .as_deref()
        .filter(|url| *url != row.source_key)
    {
        push_detail_line(lines, "Source URL", url);
    }
    if let Some(display) = row.selected_display.clone() {
        push_detail_line(lines, "Selected", display);
    } else if let Some(key) = row.selected_key.clone() {
        push_detail_line(lines, "Selected", key);
    }
    if let Some(score) = import_session_row_selected_score(row) {
        push_detail_line(lines, "Score", format_score(score));
    }
    if matches!(&row.status, ImportSessionRowStatus::NotFound) && !row.search_queries.is_empty() {
        push_detail_line(lines, "Tried queries", row.search_queries.join(" | "));
    }
    if let Some(reason) = row.reject_reason.clone() {
        push_detail_line(lines, "Top rejection", reason);
    }
    push_detail_line(
        lines,
        "Decision",
        import_session_review_decision_label(row.review_decision.as_ref()),
    );
    push_detail_line(lines, "Download", import_session_download_label(row));
    for (index, candidate) in row.candidates.iter().take(5).enumerate() {
        let number = index + 1;
        push_detail_line(
            lines,
            &format!("Candidate {number}"),
            format_candidate(candidate),
        );
        if let Some(breakdown) = candidate.score_breakdown.as_ref() {
            push_detail_line(
                lines,
                &format!("Score detail {number}"),
                format_score_breakdown(breakdown),
            );
        }
    }
    if row.candidates.len() > 5 {
        push_detail_line(
            lines,
            "Candidates",
            format!("+{} more", row.candidates.len() - 5),
        );
    }
    if let Some(path) = row.local_path.clone() {
        push_detail_line(lines, "Path", path.display().to_string());
    }
}

pub(in crate::app) fn push_import_session_row_diagnostic_details(
    lines: &mut Vec<String>,
    row: &ImportSessionRow,
) {
    for warning in &row.warnings {
        push_detail_line(lines, "Warning", warning);
    }
    for error in &row.errors {
        push_detail_line(lines, "Error", error);
    }
}

pub(in crate::app) fn local_import_record_missing_text() -> &'static str {
    "No saved import record exists; imported songs were left unchanged."
}

pub(in crate::app) fn import_review_in_progress_text(session_id: &str) -> String {
    format!("{}: {session_id}", "Import review already in progress")
}

pub(in crate::app) fn import_review_progress_text(
    action: ImportReviewAction,
    source_order: u32,
) -> String {
    format!(
        "{} #{}...",
        import_review_action_progress_label(action),
        source_order
    )
}

pub(in crate::app) fn import_review_action_progress_label(
    action: ImportReviewAction,
) -> &'static str {
    match action {
        ImportReviewAction::AcceptFirst => "Accepting import row",
        ImportReviewAction::ChooseNext => "Selecting import candidate",
        ImportReviewAction::Reject => "Rejecting import row",
        ImportReviewAction::Skip => "Skipping import row",
    }
}

pub(in crate::app) fn local_ready_status_text(
    ready_count: u32,
    total_count: u32,
    local_count: u32,
) -> String {
    format!("Ready {ready_count}/{total_count} · Local {local_count}/{total_count}")
}

pub(in crate::app) fn import_review_success_text(
    action: ImportReviewAction,
    summary: &crate::transfer::review_action::ReviewActionSummary,
) -> String {
    match action {
        ImportReviewAction::AcceptFirst => match &summary.display {
            Some(display) => format!(
                "{} #{}: {display}",
                "Accepted import row", summary.source_order
            ),
            None => format!("{} #{}", "Accepted import row", summary.source_order),
        },
        ImportReviewAction::ChooseNext => match &summary.display {
            Some(display) => format!(
                "{} #{}: {display}",
                "Selected import candidate", summary.source_order
            ),
            None => format!("{} #{}", "Selected import candidate", summary.source_order),
        },
        ImportReviewAction::Reject => {
            format!("{} #{}", "Rejected import row", summary.source_order)
        }
        ImportReviewAction::Skip => format!("{} #{}", "Skipped import row", summary.source_order),
    }
}
