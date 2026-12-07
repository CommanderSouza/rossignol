//! Radio Browser station parsing.

use serde_json::Value;

use super::{PlayableRef, Song};
use crate::search_source::SearchSource;

fn collapse_whitespace(raw: &str) -> String {
    raw.split(|c: char| c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A station uuid that is safe to embed in a URL path and to key the catalog by.
pub fn is_valid_uuid(uuid: &str) -> bool {
    !uuid.is_empty()
        && uuid.len() <= 64
        && uuid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Community-supplied text reaches the panel and toasts directly, so it goes through the
/// same forbidden-character scrub as every other provider's metadata before whitespace is
/// collapsed and the length capped.
fn text_value(e: &Value, key: &str, max_chars: usize, fallback: Option<&str>) -> Option<String> {
    match e.get(key).and_then(Value::as_str) {
        Some(raw) => {
            let spaced = raw.replace(['\t', '\n', '\r'], " ");
            let scrubbed = super::sanitize_metadata_text(&spaced, max_chars);
            let collapsed = collapse_whitespace(&scrubbed);
            let text = collapsed.chars().take(max_chars).collect::<String>();
            if text.is_empty() {
                fallback.map(str::to_owned)
            } else {
                Some(text)
            }
        }
        None => fallback.map(str::to_owned),
    }
}

fn u64_value(e: &Value, key: &str) -> Option<u64> {
    match e.get(key) {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RadioStation {
    pub uuid: String,
    pub name: String,
    pub url: String,
    pub country: String,
    pub state: String,
    pub language: String,
    pub tags: String,
    pub codec: String,
    pub bitrate: u32,
    pub votes: u32,
    pub clicks: u32,
}

impl RadioStation {
    pub fn parse(e: &Value) -> Option<Self> {
        let uuid = e
            .get("stationuuid")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| is_valid_uuid(id))?
            .to_owned();
        let raw_url = e
            .get("url_resolved")
            .and_then(Value::as_str)
            .or_else(|| e.get("url").and_then(Value::as_str))?;
        if raw_url.chars().count() > 2048 {
            tracing::debug!(%uuid, "skipping radio station with oversized stream URL");
            return None;
        }
        let url = match super::validate_playable_url(SearchSource::RadioBrowser, raw_url) {
            Ok(url) => url,
            Err(error) => {
                tracing::debug!(%uuid, %error, "skipping radio station with invalid stream URL");
                return None;
            }
        };
        Some(Self {
            uuid,
            name: text_value(e, "name", 160, Some("Unknown station"))?,
            url,
            country: text_value(e, "country", 100, None).unwrap_or_default(),
            state: text_value(e, "state", 100, None).unwrap_or_default(),
            language: text_value(e, "language", 120, None).unwrap_or_default(),
            tags: text_value(e, "tags", 500, None).unwrap_or_default(),
            codec: text_value(e, "codec", 32, None).unwrap_or_default(),
            bitrate: u64_value(e, "bitrate").unwrap_or(0).min(u32::MAX as u64) as u32,
            votes: u64_value(e, "votes").unwrap_or(0).min(u32::MAX as u64) as u32,
            clicks: u64_value(e, "clickcount")
                .or_else(|| u64_value(e, "clicks"))
                .unwrap_or(0)
                .min(u32::MAX as u64) as u32,
        })
    }

    pub fn into_song(self) -> Song {
        let bitrate = if self.bitrate > 0 {
            format!("{}k", self.bitrate)
        } else {
            String::new()
        };
        let artist = [self.country.as_str(), self.codec.as_str(), bitrate.as_str()]
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" / ");
        Song::from_source(
            SearchSource::RadioBrowser,
            self.uuid,
            self.name,
            artist,
            String::new(),
            PlayableRef::RadioStream { url: self.url },
        )
    }
}

pub fn parse_radio_station(e: &Value) -> Option<Song> {
    RadioStation::parse(e).map(RadioStation::into_song)
}

#[cfg(test)]
mod tests;
