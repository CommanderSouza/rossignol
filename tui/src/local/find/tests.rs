use super::*;

fn track(path: &str, title: &str, artist: &[&str]) -> LocalTrack {
    let mut track = LocalTrack::untagged(PathBuf::from(path), 100, 10);
    track.title = title.to_owned();
    track.artist = artist.iter().map(|value| (*value).to_owned()).collect();
    track.duration_ms = Some(180_000);
    track
}

fn fixture() -> Vec<LocalTrack> {
    let mut exact = track(
        "/music/IU/Palette/01 Palette.flac",
        "Ｐａｌｅｔｔｅ",
        &["아이유"],
    );
    exact.album = Some("Palette".to_owned());
    exact.album_artist = Some("IU".to_owned());
    exact.genre = vec!["K-Pop".to_owned()];
    exact.year = Some(2017);
    exact.disc_no = Some(1);
    exact.track_no = Some(1);
    exact.format = Some(AudioFormat::Flac);
    exact.modified_at = 30;
    exact.embedded_art_key = Some("cover".to_owned());

    let mut prefix = track(
        "/music/IU/Palette/02 Palette Jam.mp3",
        "Palette Jam",
        &["IU"],
    );
    prefix.album = Some("Palette".to_owned());
    prefix.album_artist = Some("IU".to_owned());
    prefix.genre = vec!["Pop".to_owned()];
    prefix.year = Some(2018);
    prefix.disc_no = Some(1);
    prefix.track_no = Some(2);
    prefix.format = Some(AudioFormat::Mp3);
    prefix.modified_at = 20;
    prefix.linked_video_id = Some("yt-palette-jam".to_owned());

    let mut path = track(
        "/music/palette-archive/hidden.ogg",
        "Hidden Song",
        &["Other"],
    );
    path.album = Some("Archive".to_owned());
    path.year = Some(1999);
    path.format = Some(AudioFormat::Ogg);
    path.modified_at = 10;

    vec![exact, prefix, path]
}

fn search_tracks(corpus: &LocalFindCorpus, text: &str) -> LocalFindSnapshot {
    let query = LocalFindQuery::parse(text).expect("valid query");
    corpus.search(&query, LocalFindScope::Tracks, LocalFindSort::Relevance, 7)
}

#[test]
fn parser_normalizes_nfkc_quotes_and_ands_terms() {
    let query = LocalFindQuery::parse("Ｔ:\"Ｐａｌｅｔｔｅ Ｊａｍ\" ar:ＩＵ 좋은").unwrap();
    assert_eq!(
        query.terms,
        vec![
            LocalFindTerm {
                field: LocalFindField::Title,
                value: "palette jam".to_owned(),
            },
            LocalFindTerm {
                field: LocalFindField::TrackArtist,
                value: "iu".to_owned(),
            },
            LocalFindTerm {
                field: LocalFindField::Any,
                value: "좋은".to_owned(),
            },
        ]
    );
}

#[test]
fn parser_covers_every_structured_prefix() {
    let query = LocalFindQuery::parse(
        "t:x ar:y al:z aa:q g:pop path:/music fmt:flac year:1990..1999 is:lossless is:local-only missing:artist missing:album missing:cover sort:recent",
    )
    .unwrap();
    assert_eq!(query.terms.len(), 7);
    assert_eq!(
        query.years,
        vec![LocalFindYearRange {
            start: 1990,
            end: 1999
        }]
    );
    assert_eq!(
        query.predicates,
        vec![LocalFindIs::Lossless, LocalFindIs::LocalOnly]
    );
    assert_eq!(
        query.missing,
        vec![
            LocalFindMissing::Artist,
            LocalFindMissing::Album,
            LocalFindMissing::Cover
        ]
    );
    assert_eq!(query.sort_override, Some(LocalFindSort::Recent));
}

#[test]
fn unknown_prefix_is_literal_text() {
    let query = LocalFindQuery::parse("mood:blue").unwrap();
    assert_eq!(
        query.terms,
        vec![LocalFindTerm {
            field: LocalFindField::Any,
            value: "mood:blue".to_owned(),
        }]
    );
}

#[test]
fn typed_commands_are_closed_and_unknown_commands_never_execute() {
    for command in LocalFindCommand::ALL {
        let parsed = LocalFindQuery::parse(&format!("> {}", command.as_str())).unwrap();
        assert_eq!(parsed.command.unwrap().exact, Some(command));
    }
    let partial = LocalFindQuery::parse("> scan").unwrap().command.unwrap();
    assert_eq!(partial.exact, None);
    assert_eq!(partial.suggestions, vec![LocalFindCommand::ScanErrors]);
    let unknown = LocalFindQuery::parse("> rm -rf /")
        .unwrap()
        .command
        .unwrap();
    assert_eq!(unknown.exact, None);
    assert!(unknown.suggestions.is_empty());
}

#[test]
fn search_applies_and_field_year_boolean_missing_and_format_filters() {
    let mut tracks = fixture();
    tracks[0].artist.clear();
    let corpus = LocalFindCorpus::from_tracks(&tracks);
    let snapshot = search_tracks(
        &corpus,
        "t:palette al:palette fmt:flac year:2017 is:lossless is:local-only missing:artist",
    );
    assert_eq!(snapshot.total_hits, 1);
    assert_eq!(snapshot.groups[0].hits[0].label, "Ｐａｌｅｔｔｅ");
    assert_eq!(snapshot.generation, 7);
}

#[test]
fn relevance_is_exact_then_prefix_then_path_only() {
    let corpus = LocalFindCorpus::from_tracks(&fixture());
    let snapshot = search_tracks(&corpus, "palette");
    let labels: Vec<_> = snapshot.groups[0]
        .hits
        .iter()
        .map(|hit| hit.label.as_str())
        .collect();
    assert_eq!(labels, vec!["Ｐａｌｅｔｔｅ", "Palette Jam", "Hidden Song"]);
}

#[test]
fn stale_snapshot_is_rejected() {
    let tracks = fixture();
    let first = LocalFindCorpus::build(
        &tracks,
        &[],
        LocalFindCorpusRevision {
            index: 1,
            playlists: 0,
            downloads: 0,
            options: 0,
        },
        &LocalFindCorpusOptions::default(),
    );
    let second = LocalFindCorpus::build(
        &tracks,
        &[],
        LocalFindCorpusRevision {
            index: 2,
            playlists: 0,
            downloads: 0,
            options: 0,
        },
        &LocalFindCorpusOptions::default(),
    );
    let snapshot = first.search(
        &LocalFindQuery::parse("palette").unwrap(),
        LocalFindScope::Tracks,
        LocalFindSort::Relevance,
        3,
    );
    assert_eq!(second.mix_for_snapshot(&snapshot), None);
}

#[test]
fn playlist_resolution_uses_priority_and_rejects_ambiguity() {
    let mut tracks = fixture();
    tracks[0].linked_video_id = Some("stable-video".to_owned());
    tracks[0].isrc = Some("ISRC-ONE".to_owned());
    tracks[1].isrc = Some("ISRC-DUP".to_owned());
    tracks[2].isrc = Some("ISRC-DUP".to_owned());
    let playlist = LocalFindPlaylistInput {
        id: "mix".to_owned(),
        name: "Mix".to_owned(),
        entries: vec![
            LocalFindPlaylistEntryInput {
                readable_local_path: Some(tracks[1].path.clone()),
                stable_keys: vec!["stable-video".to_owned()],
                ..LocalFindPlaylistEntryInput::default()
            },
            LocalFindPlaylistEntryInput {
                stable_keys: vec!["stable-video".to_owned()],
                ..LocalFindPlaylistEntryInput::default()
            },
            LocalFindPlaylistEntryInput {
                isrc: Some("isrc-dup".to_owned()),
                ..LocalFindPlaylistEntryInput::default()
            },
            LocalFindPlaylistEntryInput {
                title: tracks[2].title.clone(),
                artists: tracks[2].artist.clone(),
                album: tracks[2].album.clone(),
                duration_ms: tracks[2].duration_ms,
                ..LocalFindPlaylistEntryInput::default()
            },
        ],
    };
    let projection = resolve_playlist_projection(&tracks, &playlist);
    assert!(matches!(
        projection.resolutions[0],
        LocalFindPlaylistEntryResolution::Resolved {
            matched_by: LocalFindPlaylistMatch::LocalPath,
            ..
        }
    ));
    assert!(matches!(
        projection.resolutions[1],
        LocalFindPlaylistEntryResolution::Resolved {
            matched_by: LocalFindPlaylistMatch::StableIdentity,
            ..
        }
    ));
    assert_eq!(
        projection.resolutions[2],
        LocalFindPlaylistEntryResolution::Ambiguous
    );
    assert!(matches!(
        projection.resolutions[3],
        LocalFindPlaylistEntryResolution::Resolved {
            matched_by: LocalFindPlaylistMatch::Metadata,
            ..
        }
    ));
}

#[test]
fn cancellable_search_retires_an_obsolete_worker_without_a_snapshot() {
    let corpus = LocalFindCorpus::from_tracks(&fixture());
    let query = LocalFindQuery::parse("palette").unwrap();
    let polls = std::cell::Cell::new(0_u8);

    let snapshot = corpus.search_cancellable(
        &query,
        LocalFindScope::All,
        LocalFindSort::Relevance,
        7,
        || {
            polls.set(polls.get().saturating_add(1));
            polls.get() >= 2
        },
    );

    assert!(snapshot.is_none());
    assert!(polls.get() >= 2);
}
