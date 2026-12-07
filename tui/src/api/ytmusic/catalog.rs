use anyhow::{Context, Result};
use futures::StreamExt;
use ytmapi_rs::YtMusic;
use ytmapi_rs::auth::noauth::NoAuthToken;
use ytmapi_rs::auth::{AuthToken, BrowserToken};
use ytmapi_rs::common::YoutubeID;
use ytmapi_rs::parse::{SearchResultSong, SearchResults};
use ytmapi_rs::query::SearchQuery;
use ytmapi_rs::query::search::{BasicSearch, FilteredSearch, SongsFilter};

use super::SEARCH_RESULT_LIMIT;
use crate::api::Song;

/// ytmapi-rs 0.3.2 treats several legitimate empty filtered-search layouts as parser errors.
/// Keep this deliberately exact: unrelated parser, authentication, and transport errors must
/// still trip the appropriate provider breaker instead of being hidden by the broad fallback.
const FILTERED_SEARCH_MISSING_MUSIC_SHELF: &str = "Expected /contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents to contain a /musicShelfRenderer/contents";

fn filtered_search_missing_music_shelf(error: &str) -> bool {
    error == FILTERED_SEARCH_MISSING_MUSIC_SHELF
}

/// Reuse the anonymous handle: constructing it fetches YTM visitor configuration and the
/// underlying HTTP client owns a connection pool. Failed construction is deliberately not
/// cached, so a later call can recover.
static ANONYMOUS_ROSSIGNOL_CLIENT: tokio::sync::OnceCell<YtMusic<NoAuthToken>> =
    tokio::sync::OnceCell::const_new();

pub(super) async fn anonymous_ytmusic_client() -> Result<&'static YtMusic<NoAuthToken>> {
    ANONYMOUS_ROSSIGNOL_CLIENT
        .get_or_try_init(|| async {
            YtMusic::new_unauthenticated()
                .await
                .context("anonymous YouTube Music client init failed")
        })
        .await
}

async fn basic_search_first_page<A: AuthToken>(
    client: &YtMusic<A>,
    query: &str,
) -> Result<SearchResults> {
    let q: SearchQuery<BasicSearch> = query.into();
    Ok(client.query(q).await?)
}

fn song_from_catalog_search(row: SearchResultSong) -> Song {
    Song::from_search(
        row.video_id.get_raw(),
        row.title,
        row.artist,
        row.duration,
        row.album.map(|album| album.name),
    )
}

pub(super) async fn search_catalog_songs(
    client: &YtMusic<BrowserToken>,
    query: &str,
) -> Result<Vec<Song>> {
    let limit = SEARCH_RESULT_LIMIT;
    let q: SearchQuery<FilteredSearch<SongsFilter>> = query.into();
    let mut pages = std::pin::pin!(client.stream(&q));
    let mut songs = Vec::new();
    while songs.len() < limit
        && let Some(page) = pages.next().await
    {
        let page = match page {
            Ok(page) => page,
            Err(e) if songs.is_empty() && filtered_search_missing_music_shelf(&e.to_string()) => {
                tracing::debug!(
                    "YTM filtered song search omitted its music shelf; retrying as a basic search"
                );
                return Ok(basic_search_first_page(client, query)
                    .await?
                    .songs
                    .into_iter()
                    .take(limit)
                    .map(song_from_catalog_search)
                    .collect());
            }
            Err(e) if songs.is_empty() => return Err(e.into()),
            Err(_) => break,
        };
        for s in page {
            songs.push(song_from_catalog_search(s));
            if songs.len() >= limit {
                break;
            }
        }
    }
    Ok(songs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtered_search_classifier_only_accepts_the_known_missing_shelf_error() {
        assert!(filtered_search_missing_music_shelf(
            FILTERED_SEARCH_MISSING_MUSIC_SHELF
        ));
        assert!(!filtered_search_missing_music_shelf(
            "Expected /contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents to contain a /musicCardShelfRenderer/contents"
        ));
        assert!(!filtered_search_missing_music_shelf(
            "authenticated search failed: Expected /contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents to contain a /musicShelfRenderer/contents"
        ));
        assert!(!filtered_search_missing_music_shelf(
            "Web error <HTTP status client error (401 Unauthorized)> received."
        ));
    }
}
