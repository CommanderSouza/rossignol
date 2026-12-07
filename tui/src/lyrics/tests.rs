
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
fn lyric_delay_active_position_uses_display_sign() {
    let lines = parse_lrc("[00:00.00]a\n[00:05.00]b");
    let later = LyricDelay::from_steps(1);
    let earlier = LyricDelay::from_steps(-1);

    assert_eq!(later.active_position(5.0), 4.9);
    assert_eq!(current_index_with_delay(&lines, 5.0, later), Some(0));
    assert_eq!(earlier.active_position(5.0), 5.1);
    assert_eq!(current_index_with_delay(&lines, 5.0, earlier), Some(1));
}

#[test]
fn lyric_delay_seek_position_uses_opposite_sign_and_clamps() {
    let later = LyricDelay::from_steps(2);
    let earlier = LyricDelay::from_steps(-2);

    assert_eq!(later.seek_position(5.0, 10.0), Some(5.2));
    assert_eq!(earlier.seek_position(5.0, 10.0), Some(4.8));
    assert_eq!(earlier.seek_position(0.1, 10.0), Some(0.0));
    assert_eq!(later.seek_position(9.9, 10.0), Some(10.0));
    assert_eq!(later.seek_position(f64::NAN, 10.0), None);
    assert_eq!(later.seek_position(5.0, f64::INFINITY), None);
    assert_eq!(later.seek_position(5.0, -1.0), None);
}

#[test]
fn lyric_delay_display_is_exact_to_one_tenth() {
    assert_eq!(LyricDelay::ZERO.to_string(), "0.0s");
    assert_eq!(LyricDelay::from_steps(1).to_string(), "+0.1s");
    assert_eq!(LyricDelay::from_steps(-1).to_string(), "-0.1s");
    assert_eq!(LyricDelay::from_steps(123).to_string(), "+12.3s");
    assert_eq!(
        LyricDelay::from_steps(i32::MIN).to_string(),
        "-214748364.8s"
    );
}

#[test]
fn empty_is_handled() {
    assert!(parse_lrc("").is_empty());
    assert_eq!(current_index(&[], 5.0), None);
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

#[test]
fn candidate_selection_is_stable_for_equal_api_results() {
    let request = request("id", "Artist", "Song");
    let selected = select_candidate(
        &request,
        [
            item("Song", "Artist", "", None, "first"),
            item("Song", "Artist", "", None, "second"),
        ],
    )
    .unwrap();
    assert_eq!(selected[0].text, "first");
}

#[test]
fn title_credit_and_uploader_suffixes_recover_clean_identity() {
    let request = request("id", "BjörkVEVO", "Björk - Jóga (Official Video)");
    let selected = select_candidate(
        &request,
        [item("Jóga", "Björk", "Homogenic", Some(307.0), "found")],
    )
    .unwrap();
    assert_eq!(selected[0].text, "found");
}

#[test]
fn candidate_thresholds_fail_closed_for_weak_titles_and_missing_artists() {
    let mut exact_metadata = request("id", "Artist", "abcdef");
    exact_metadata.album = Some("Album".to_owned());
    exact_metadata.duration_secs = Some(180.0);
    assert!(
        candidate_rank(
            &exact_metadata,
            &item("abcxef", "Artist", "Album", Some(180.0), "weak"),
            0,
        )
        .is_none(),
        "strong auxiliary metadata must not rescue title similarity below 0.86"
    );

    let mut request = request("id", "Artist", "My Song");
    request.duration_secs = Some(180.0);
    assert!(
        candidate_rank(
            &request,
            &item("My Songs", "", "", Some(180.0), "missing artist"),
            0,
        )
        .is_none(),
        "missing candidate artist uses the stricter title-only threshold"
    );
    assert!(
        candidate_rank(
            &request,
            &item("My Songs", "Artist", "", Some(180.0), "known artist"),
            0,
        )
        .is_some(),
        "the same close title is eligible when its artist identity is known"
    );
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
fn fetch_reports_closed_actor_and_discards_unconsumable_command() {
    let (handle, wake_rx) = actor_channel();
    drop(wake_rx);

    assert_eq!(
        handle.fetch(request("video", "artist", "title")),
        Err(DeliveryError::Closed)
    );
    assert!(
        handle
            .latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_none()
    );
}

fn retained_lines(text_capacity: usize) -> Arc<[LyricLine]> {
    let mut text = String::with_capacity(text_capacity);
    text.push('x');
    vec![LyricLine { time: 0.0, text }].into()
}

#[test]
fn cache_hits_share_the_same_lyric_payload() {
    let mut cache = LyricsCache::default();
    let lines = retained_lines(128);
    cache.insert_found("track".to_owned(), Arc::clone(&lines));

    let hit = cache.get("track", Instant::now()).unwrap();
    assert!(Arc::ptr_eq(&lines, &hit));
    assert_eq!(cache.payload_bytes, lyrics_payload_bytes(&lines));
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

#[test]
fn negative_cache_hits_are_touched_for_lru_eviction() {
    let mut cache = LyricsCache::default();
    let now = Instant::now();
    cache.insert_failed("failed".to_owned(), now);
    for i in 0..CACHE_MAX_ENTRIES - 1 {
        cache.insert_found(format!("track-{i}"), Arc::from([]));
    }

    assert!(cache.get("failed", now).is_some());
    cache.insert_found("newest".to_owned(), Arc::from([]));

    assert!(cache.entries.contains_key("failed"));
    assert!(!cache.entries.contains_key("track-0"));
    assert!(cache.entries.contains_key("newest"));
}

#[test]
fn cache_evicts_by_retained_payload_bytes() {
    let mut cache = LyricsCache::default();
    let each = CACHE_MAX_PAYLOAD_BYTES / 2 + 1024;
    let first = retained_lines(each);
    let second = retained_lines(each);

    cache.insert_found("first".to_owned(), first);
    cache.insert_found("second".to_owned(), Arc::clone(&second));

    assert!(!cache.entries.contains_key("first"));
    assert!(cache.entries.contains_key("second"));
    assert_eq!(cache.payload_bytes, lyrics_payload_bytes(&second));
    assert!(cache.payload_bytes <= CACHE_MAX_PAYLOAD_BYTES);
}

#[test]
fn replacement_updates_payload_accounting() {
    let mut cache = LyricsCache::default();
    cache.insert_found("track".to_owned(), retained_lines(128));
    let replacement = retained_lines(4096);
    cache.insert_found("track".to_owned(), Arc::clone(&replacement));

    assert_eq!(cache.entries.len(), 1);
    assert_eq!(cache.payload_bytes, lyrics_payload_bytes(&replacement));
}

#[test]
fn empty_and_negative_entries_count_but_not_toward_payload() {
    let mut cache = LyricsCache::default();
    let now = Instant::now();
    cache.insert_found("empty".to_owned(), Arc::from([]));
    cache.insert_failed("failed".to_owned(), now);

    assert_eq!(cache.entries.len(), 2);
    assert_eq!(cache.payload_bytes, 0);
    assert!(cache.get("empty", now).unwrap().is_empty());
    assert!(cache.get("failed", now).unwrap().is_empty());
}

#[test]
fn transient_failure_expires_after_existing_ttl() {
    let mut cache = LyricsCache::default();
    let at = Instant::now();
    cache.insert_failed("failed".to_owned(), at);

    assert!(
        cache
            .get("failed", at + NEGATIVE_TTL - Duration::from_millis(1))
            .is_some()
    );
    assert!(cache.get("failed", at + NEGATIVE_TTL).is_none());
    assert!(!cache.entries.contains_key("failed"));
}

#[test]
fn oversized_payload_is_delivered_by_caller_but_not_retained() {
    let mut cache = LyricsCache::default();
    let oversized = retained_lines(CACHE_MAX_PAYLOAD_BYTES);
    assert!(lyrics_payload_bytes(&oversized) > CACHE_MAX_PAYLOAD_BYTES);

    cache.insert_found("huge".to_owned(), Arc::clone(&oversized));

    assert!(!oversized.is_empty());
    assert!(cache.entries.is_empty());
    assert_eq!(cache.payload_bytes, 0);
}
