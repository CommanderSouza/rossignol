use anyhow::{Context, Result};
use futures::StreamExt;
use ytmapi_rs::YtMusic;
use ytmapi_rs::auth::AuthToken;
use ytmapi_rs::auth::noauth::NoAuthToken;
use ytmapi_rs::common::YoutubeID;
use ytmapi_rs::parse::{SearchResultSong, SearchResults};
use ytmapi_rs::query::SearchQuery;
use ytmapi_rs::query::search::{BasicSearch, FilteredSearch, SongsFilter};

use super::{SEARCH_RESULT_LIMIT, YtMusicApi, auth_search_degraded};
use crate::api::{PLAYLIST_ID_PREFIX, Song};
use crate::search_source::SearchKind;
use crate::util::sanitize;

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

pub(super) async fn search_catalog_songs<A: AuthToken>(
    client: &YtMusic<A>,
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

const AUTH_CATALOG_SEARCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(12);

pub(super) async fn search(api: &YtMusicApi, query: &str, kind: SearchKind) -> Result<Vec<Song>> {
    if let YtMusicApi::Browser(client) = api
        && !auth_search_degraded()
    {
        // Bounded like the old authenticated path, so a stalled signed-in request cannot hold
        // the API actor for the whole catalog timeout, and repeated failures open the breaker.
        match tokio::time::timeout(
            AUTH_CATALOG_SEARCH_TIMEOUT,
            search_category(client, query, kind),
        )
        .await
        {
            Ok(Ok(rows)) if !rows.is_empty() => {
                super::mark_auth_search_healthy();
                return Ok(rows);
            }
            // An empty signed-in result can be a changed response layout: retry anonymously.
            Ok(Ok(_)) => {}
            Ok(Err(error)) => {
                super::mark_auth_search_degraded();
                let error = sanitize::sanitize_error_text(format!("{error:#}"));
                tracing::warn!(?kind, %error, "authenticated YouTube Music search failed; trying anonymous");
            }
            Err(_) => {
                super::mark_auth_search_degraded();
                tracing::warn!(
                    ?kind,
                    "authenticated YouTube Music search timed out; trying anonymous"
                );
            }
        }
    }
    let client = anonymous_ytmusic_client().await?;
    search_category(client, query, kind).await
}

async fn search_category<A: AuthToken>(
    client: &YtMusic<A>,
    query: &str,
    kind: SearchKind,
) -> Result<Vec<Song>> {
    let result = match kind {
        SearchKind::Songs => return search_catalog_songs(client, query).await,
        SearchKind::Artists => client
            .search_artists(query)
            .await
            .map(|rows| rows.into_iter().map(super::artist::artist_row).collect()),
        SearchKind::Albums => client.search_albums(query).await.map(|rows| {
            rows.into_iter()
                .map(|row| album_row(row.album_id.get_raw(), row.title, row.artist, row.year))
                .collect()
        }),
        SearchKind::Playlists => client
            .search_playlists(query)
            .await
            .map(|rows| rows.into_iter().filter_map(super::playlist_row).collect()),
    };
    match result {
        Ok(rows) => Ok(rows),
        Err(error) if filtered_search_missing_music_shelf(&error.to_string()) => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn album_row(id: &str, title: String, artist: String, year: String) -> Song {
    Song::remote(format!("{PLAYLIST_ID_PREFIX}{id}"), title, artist, year)
}
