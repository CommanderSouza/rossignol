use super::*;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

fn request(video_id: &str, artist: &str, title: &str) -> LyricsRequest {
    LyricsRequest {
        video_id: video_id.to_owned(),
        title: title.to_owned(),
        artist: artist.to_owned(),
        album: None,
        duration_secs: None,
        local_path: None,
    }
}

#[tokio::test]
async fn reads_synced_lyrics_from_the_audio_files_sidecar() {
    let dir = tempfile::tempdir().unwrap();
    let mut request = request("local", "Artist", "Song");
    request.local_path = Some(dir.path().join("Song.flac"));
    std::fs::write(
        dir.path().join("Song.lrc"),
        "\u{feff}[00:01.50]Sidecar line",
    )
    .unwrap();
    let lines = read_local_lrc(&request).await.unwrap();
    assert_eq!(lines[0].text, "Sidecar line");
    assert_eq!(lines[0].time, 1.5);
}

fn item(
    track_name: &str,
    artist_name: &str,
    album_name: &str,
    duration: Option<f64>,
    lyric: &str,
) -> LrcItem {
    LrcItem {
        track_name: Some(track_name.to_owned()),
        artist_name: Some(artist_name.to_owned()),
        album_name: Some(album_name.to_owned()),
        duration,
        synced: Some(format!("[00:01.00]{lyric}")),
    }
}

struct TestHttpResponse {
    status: &'static str,
    body: String,
}

async fn local_http_server(
    responses: Vec<TestHttpResponse>,
) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let mut requests = Vec::with_capacity(responses.len());
        for response in responses {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request_bytes = Vec::new();
            let mut buffer = [0_u8; 1024];
            loop {
                let read = stream.read(&mut buffer).await.unwrap();
                if read == 0 {
                    break;
                }
                request_bytes.extend_from_slice(&buffer[..read]);
                if request_bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
                assert!(request_bytes.len() < 16 * 1024, "request headers too large");
            }
            let request = String::from_utf8(request_bytes).unwrap();
            requests.push(request.lines().next().unwrap_or_default().to_owned());
            let wire = format!(
                "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.status,
                response.body.len(),
                response.body
            );
            stream.write_all(wire.as_bytes()).await.unwrap();
        }
        requests
    });
    (format!("http://{address}"), server)
}

async fn finish_server(server: tokio::task::JoinHandle<Vec<String>>) -> Vec<String> {
    tokio::time::timeout(Duration::from_secs(2), server)
        .await
        .expect("test server should receive every expected request")
        .unwrap()
}

#[test]
fn parses_timestamps_and_sorts() {
    let raw = "[ti:Song]\n[00:12.50]first\n[00:05.00]earlier\n[01:00.00]later";
    let lines = parse_lrc(raw);
    // Metadata line dropped; the three timed lines sorted ascending.
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].text, "earlier");
    assert!((lines[0].time - 5.0).abs() < 1e-6);
    assert!((lines[1].time - 12.5).abs() < 1e-6);
    assert!((lines[2].time - 60.0).abs() < 1e-6);
}

#[test]
fn multiple_timestamps_per_line_expand() {
    let lines = parse_lrc("[00:01.00][00:10.00]repeat");
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| l.text == "repeat"));
}

#[test]
fn malformed_timestamps_are_dropped_not_treated_as_non_finite() {
    // "nan"/"inf" parse as f64; a non-finite time would break the sorted-vector invariant.
    assert_eq!(parse_timestamp("nan:00"), None);
    assert_eq!(parse_timestamp("00:inf"), None);
    assert_eq!(parse_timestamp("-1:00"), None); // negative minutes
    assert_eq!(parse_timestamp("00:75"), None); // seconds out of range
    // A well-formed tag still parses.
    assert!((parse_timestamp("01:30.5").unwrap() - 90.5).abs() < 1e-6);
    // A whole line carrying a bad stamp yields no timed line, without panicking.
    assert!(parse_lrc("[nan:00]lyric").is_empty());
}

#[test]
fn current_index_tracks_position() {
    let lines = parse_lrc("[00:00.00]a\n[00:05.00]b\n[00:10.00]c");
    assert_eq!(current_index(&lines, -1.0), None); // before first (can't happen, but safe)
    assert_eq!(current_index(&lines, 0.0), Some(0));
    assert_eq!(current_index(&lines, 4.9), Some(0));
    assert_eq!(current_index(&lines, 5.0), Some(1));
    assert_eq!(current_index(&lines, 9.9), Some(1));
    assert_eq!(current_index(&lines, 100.0), Some(2));
}

#[test]
fn lyric_delay_moves_in_exact_saturating_steps() {
    let mut delay = LyricDelay::ZERO;
    for _ in 0..10_000 {
        delay = delay.later();
    }
    assert_eq!(delay.steps(), 10_000);
    assert_eq!(delay.seconds(), 1_000.0);
    assert_eq!(LyricDelay::ZERO.earlier().steps(), -1);
    assert_eq!(LyricDelay::ZERO.later().steps(), 1);
    assert_eq!(LyricDelay::from_steps(i32::MAX).later().steps(), i32::MAX);
    assert_eq!(LyricDelay::from_steps(i32::MIN).earlier().steps(), i32::MIN);
}

#[test]
fn candidate_selection_rejects_versions_and_large_duration_drift_then_ranks() {
    let mut request = request("id", "Artist", "Song");
    request.album = Some("Album".to_owned());
    request.duration_secs = Some(200.0);
    let selected = select_candidate(
        &request,
        [
            item("Song", "Artist", "Album", Some(209.0), "too long"),
            item("Song (Live)", "Artist", "Album", Some(200.0), "live"),
            item("Song", "Artist", "Album", Some(204.0), "close"),
            item("Song", "Artist", "Album", Some(200.0), "best"),
        ],
    )
    .expect("an eligible synced candidate");
    assert_eq!(selected[0].text, "best");
}

#[tokio::test]
async fn lookup_falls_back_exact_then_fielded_then_clean_title() {
    let candidate = serde_json::json!({
        "trackName": "Song",
        "artistName": "Artist",
        "albumName": "Album",
        "duration": 200.0,
        "syncedLyrics": "[00:01.00]fallback"
    });
    let (base, server) = local_http_server(vec![
        TestHttpResponse {
            status: "404 Not Found",
            body: "{}".to_owned(),
        },
        TestHttpResponse {
            status: "200 OK",
            body: "[]".to_owned(),
        },
        TestHttpResponse {
            status: "200 OK",
            body: serde_json::to_string(&vec![candidate]).unwrap(),
        },
    ])
    .await;
    let request = LyricsRequest {
        video_id: "id".to_owned(),
        title: "Song (Official Video)".to_owned(),
        artist: "Artist - Topic".to_owned(),
        album: Some("Album".to_owned()),
        duration_secs: Some(200.0),
        local_path: None,
    };

    let lines = fetch_from_base(&reqwest::Client::new(), &base, &request)
        .await
        .unwrap();
    assert_eq!(lines[0].text, "fallback");
    let requests = finish_server(server).await;
    assert_eq!(requests.len(), 3);
    assert!(requests[0].starts_with("GET /api/get?"));
    let exact_target = requests[0].split_whitespace().nth(1).unwrap();
    let exact_url = reqwest::Url::parse(&format!("http://fixture{exact_target}")).unwrap();
    let exact_query: Vec<_> = exact_url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    assert_eq!(
        exact_query,
        [
            ("track_name".to_owned(), "Song (Official Video)".to_owned()),
            ("artist_name".to_owned(), "Artist - Topic".to_owned()),
            ("album_name".to_owned(), "Album".to_owned()),
            ("duration".to_owned(), "200".to_owned()),
        ],
        "exact query parameters must survive URL encoding in deterministic order"
    );
    assert!(requests[1].starts_with("GET /api/search?"));
    let fielded_target = requests[1].split_whitespace().nth(1).unwrap();
    let fielded_url = reqwest::Url::parse(&format!("http://fixture{fielded_target}")).unwrap();
    assert_eq!(
        fielded_url
            .query_pairs()
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect::<Vec<_>>(),
        [
            ("track_name".to_owned(), "song".to_owned()),
            ("artist_name".to_owned(), "artist".to_owned()),
        ],
        "fielded search uses conservative cleaned identities"
    );
    assert_eq!(requests[2], "GET /api/search?q=song HTTP/1.1");
}

#[tokio::test]
async fn lookup_distinguishes_resolved_miss_from_transient_failure() {
    let request = request("id", "Artist", "Song");
    let (base, server) = local_http_server(vec![
        TestHttpResponse {
            status: "200 OK",
            body: "[]".to_owned(),
        },
        TestHttpResponse {
            status: "200 OK",
            body: "[]".to_owned(),
        },
    ])
    .await;
    assert!(
        fetch_from_base(&reqwest::Client::new(), &base, &request)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(finish_server(server).await.len(), 2);

    let success = serde_json::json!({
        "trackName": "Song",
        "artistName": "Artist",
        "albumName": null,
        "duration": null,
        "syncedLyrics": "[00:01.00]recovered"
    });
    let (base, server) = local_http_server(vec![
        TestHttpResponse {
            status: "500 Internal Server Error",
            body: "{}".to_owned(),
        },
        TestHttpResponse {
            status: "200 OK",
            body: serde_json::to_string(&vec![success]).unwrap(),
        },
    ])
    .await;
    let recovered = fetch_from_base(&reqwest::Client::new(), &base, &request)
        .await
        .expect("a successful fallback supersedes an earlier transient stage");
    assert_eq!(recovered[0].text, "recovered");
    assert_eq!(finish_server(server).await.len(), 2);

    let (base, server) = local_http_server(vec![
        TestHttpResponse {
            status: "500 Internal Server Error",
            body: "{}".to_owned(),
        },
        TestHttpResponse {
            status: "200 OK",
            body: "[]".to_owned(),
        },
    ])
    .await;
    assert!(
        fetch_from_base(&reqwest::Client::new(), &base, &request)
            .await
            .is_err(),
        "a transient stage keeps the final result retryable when no fallback succeeds"
    );
    assert_eq!(finish_server(server).await.len(), 2);
}

#[test]
fn fetches_coalesce_to_one_latest_pending_command() {
    let (handle, mut wake_rx) = actor_channel();

    assert_eq!(
        handle.fetch(request("old", "old artist", "old title")),
        Ok(DeliveryReceipt::Enqueued)
    );
    let mut newest = request("new", "new artist", "new title");
    newest.album = Some("new album".to_owned());
    newest.duration_secs = Some(187.0);
    assert_eq!(
        handle.fetch(newest),
        Ok(DeliveryReceipt::Coalesced {
            replaced_existing: true,
            evicted_oldest: false,
        })
    );

    wake_rx.try_recv().expect("one wake is queued");
    assert!(wake_rx.try_recv().is_err(), "the wake queue stays bounded");
    let latest = handle
        .latest
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
        .expect("latest command is retained");
    let LyricsCmd::Fetch(request) = latest;
    assert_eq!(request.video_id, "new");
    assert_eq!(request.artist, "new artist");
    assert_eq!(request.title, "new title");
    assert_eq!(request.album.as_deref(), Some("new album"));
    assert_eq!(request.duration_secs, Some(187.0));
}

#[test]
fn cache_evicts_least_recently_used_at_entry_bound() {
    let mut cache = LyricsCache::default();
    let now = Instant::now();
    for i in 0..CACHE_MAX_ENTRIES {
        cache.insert_found(format!("track-{i}"), Arc::from([]));
    }
    assert_eq!(cache.entries.len(), CACHE_MAX_ENTRIES);

    // Keep the original oldest entry hot, making track-1 the eviction candidate.
    assert!(cache.get("track-0", now).is_some());
    cache.insert_found("newest".to_owned(), Arc::from([]));

    assert_eq!(cache.entries.len(), CACHE_MAX_ENTRIES);
    assert!(cache.entries.contains_key("track-0"));
    assert!(!cache.entries.contains_key("track-1"));
    assert!(cache.entries.contains_key("newest"));
}
