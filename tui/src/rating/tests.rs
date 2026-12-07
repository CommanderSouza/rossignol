use super::*;

fn song() -> Song {
    Song::remote("track", "Track", "Artist", "3:00")
}

#[test]
fn full_cycle_returns_to_neutral_and_affinity_baseline() {
    let song = song();
    let artist = crate::signals::normalize_artist(&song.artist);
    let mut library = Library::default();
    let mut signals = Signals::default();

    assert_eq!(
        cycle(&mut library, &mut signals, &song, 1).after,
        Rating::Liked
    );
    assert_eq!(
        cycle(&mut library, &mut signals, &song, 2).after,
        Rating::Disliked
    );
    assert_eq!(
        cycle(&mut library, &mut signals, &song, 3).after,
        Rating::Neutral
    );
    assert!(!library.is_favorite(&song.video_id));
    assert!(!signals.is_disliked(&song.video_id));
    assert!(signals.artist_weight(&artist).abs() < f32::EPSILON);
}

#[test]
fn liked_toggle_repairs_dislike_and_radio_stays_out_of_signals() {
    let song = song();
    let mut library = Library::default();
    let mut signals = Signals::default();
    set(&mut library, &mut signals, &song, Rating::Disliked, 1);
    assert_eq!(
        toggle_liked(&mut library, &mut signals, &song, 2).after,
        Rating::Liked
    );
    assert!(!signals.is_disliked(&song.video_id));

    let mut station = Song::remote("station", "Station", "Radio", "");
    station.playable = Some(crate::api::PlayableRef::RadioStream {
        url: "https://radio.example/station.mp3".to_owned(),
    });
    assert_eq!(
        cycle(&mut library, &mut signals, &station, 3).after,
        Rating::Liked
    );
    assert_eq!(
        cycle(&mut library, &mut signals, &station, 4).after,
        Rating::Neutral
    );
    assert!(!signals.is_disliked(&station.video_id));
}
