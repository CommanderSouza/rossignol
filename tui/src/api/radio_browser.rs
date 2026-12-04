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

/// Normalize a station's two-letter country code for the listening passport.
pub fn normalize_country_code(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 2 && trimmed.chars().all(|c| c.is_ascii_alphabetic()) {
        trimmed.to_ascii_uppercase()
    } else {
        String::new()
    }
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
    pub country_code: String,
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
        let country_code = normalize_country_code(
            e.get("countrycode")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        Some(Self {
            uuid,
            name: text_value(e, "name", 160, Some("Unknown station"))?,
            url,
            country: text_value(e, "country", 100, None).unwrap_or_default(),
            country_code,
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
        let country_code = (!self.country_code.is_empty()).then_some(self.country_code.clone());
        let mut song = Song::from_source(
            SearchSource::RadioBrowser,
            self.uuid,
            self.name,
            artist,
            String::new(),
            PlayableRef::RadioStream { url: self.url },
        );
        song.radio_country_code = country_code;
        song
    }
}

pub fn parse_radio_station(e: &Value) -> Option<Song> {
    RadioStation::parse(e).map(RadioStation::into_song)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{
        "stationuuid": "11111111-2222-3333-4444-555555555555",
        "name": "  Night\tRadio  Live ",
        "url_resolved": "https://stream.example.org/live",
        "country": "South Korea",
        "countrycode": "kr",
        "state": "Seoul",
        "language": "korean",
        "tags": "kpop news",
        "codec": "MP3",
        "bitrate": "128",
        "votes": 12,
        "clickcount": 34
    }"#;

    #[test]
    fn parse_station_metadata() {
        let station = RadioStation::parse(&serde_json::from_str(FIXTURE).unwrap()).unwrap();
        assert_eq!(station.uuid, "11111111-2222-3333-4444-555555555555");
        assert_eq!(station.name, "Night Radio Live");
        assert_eq!(station.country_code, "KR");
        assert_eq!(station.bitrate, 128);
    }

    #[test]
    fn parse_requires_uuid_and_safe_url() {
        let mut v: Value = serde_json::from_str(FIXTURE).unwrap();
        v.as_object_mut().unwrap().remove("stationuuid");
        assert!(RadioStation::parse(&v).is_none());
        v.as_object_mut()
            .unwrap()
            .insert("stationuuid".into(), "u".into());
        v.as_object_mut()
            .unwrap()
            .insert("url_resolved".into(), "ftp://x".into());
        assert!(RadioStation::parse(&v).is_none());
    }

    #[test]
    fn parse_string_numbers_and_long_country_code() {
        let mut v: Value = serde_json::from_str(FIXTURE).unwrap();
        v.as_object_mut()
            .unwrap()
            .insert("countrycode".into(), "usa".into());
        let station = RadioStation::parse(&v).unwrap();
        assert_eq!(station.country_code, "");
        assert_eq!(station.bitrate, 128);
    }

    #[test]
    fn parse_rejects_oversized_url() {
        let long_url = format!("https://s.example.org/{}", "a".repeat(2100));
        let station = RadioStation::parse(&serde_json::json!({
            "stationuuid": "abc",
            "url": long_url,
        }));
        assert!(station.is_none());
    }

    #[test]
    fn into_song_matches_old_parser_shape() {
        let json: Value = serde_json::from_str(FIXTURE).unwrap();
        let song = RadioStation::parse(&json).unwrap().into_song();
        assert_eq!(song.video_id, "rad:11111111-2222-3333-4444-555555555555");
        assert_eq!(song.title, "Night Radio Live");
        assert_eq!(song.artist, "South Korea / MP3 / 128k");
        match song.playable {
            Some(PlayableRef::RadioStream { url }) => {
                assert_eq!(url, "https://stream.example.org/live")
            }
            other => panic!("unexpected playable: {other:?}"),
        }
    }

    #[test]
    fn parse_radio_station_equals_into_song() {
        let json: Value = serde_json::from_str(FIXTURE).unwrap();
        assert_eq!(
            parse_radio_station(&json),
            RadioStation::parse(&json).map(RadioStation::into_song)
        );
    }

}
