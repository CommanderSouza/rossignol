use crate::tools::PlaybackFailureClass;

pub(in crate::app) fn skipped_status_for_failure(class: PlaybackFailureClass) -> String {
    match class {
        PlaybackFailureClass::Extraction => "⚠ Couldn't resolve the stream (yt-dlp may be outdated) — skipped"
        .to_owned(),
        PlaybackFailureClass::Http403 | PlaybackFailureClass::RateLimited => "⚠ YouTube rejected the stream — skipped; run `rossignol doctor --verbose` (a PO-token provider or fresh cookies often fixes this)"
        .to_owned(),
        PlaybackFailureClass::Network => "⚠ Network error while opening stream — skipped"
        .to_owned(),
        PlaybackFailureClass::Unknown => "⚠ Track unavailable — skipped to next"
        .to_owned(),
    }
}

pub(in crate::app) fn breaker_status_for_failure(class: PlaybackFailureClass) -> String {
    match class {
        PlaybackFailureClass::Extraction => "Several tracks failed — run `rossignol tools reset --playback`, `rossignol tools update`, then `rossignol doctor --verbose` if it continues."
        .to_owned(),
        PlaybackFailureClass::Http403 | PlaybackFailureClass::RateLimited => "Several tracks failed — YouTube is rejecting streams. Run `rossignol doctor --verbose`; check cookies, JS runtime, and PO-token provider setup."
        .to_owned(),
        PlaybackFailureClass::Network => "Several tracks failed — check your connection, then run `rossignol doctor --verbose` if it continues."
        .to_owned(),
        PlaybackFailureClass::Unknown => "Several tracks failed to play — stopped. Check your connection, or sign in (cookies) for gated tracks."
        .to_owned(),
    }
}

pub(in crate::app) fn playback_error_status_for_failure(
    class: PlaybackFailureClass,
    error: &str,
) -> String {
    match class {
        PlaybackFailureClass::Extraction => "Playback error: stream resolution failed; run `rossignol tools update`, then `rossignol doctor --verbose`"
        .to_owned(),
        PlaybackFailureClass::Http403 | PlaybackFailureClass::RateLimited => "Playback error: YouTube rejected the stream; run `rossignol doctor --verbose` — a PO-token provider or fresh cookies often fixes this"
        .to_owned(),
        PlaybackFailureClass::Network => "Playback error: network issue while opening stream"
        .to_owned(),
        PlaybackFailureClass::Unknown => format!(
            "{}: {error}",
            "Playback error"
        ),
    }
}
