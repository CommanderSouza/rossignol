
use super::*;
use crate::media::{MediaCaps, MediaTrack};
use crate::util::delivery::DeliveryReceipt;

#[test]
fn track_id_escapes_per_spec() {
    // Plain alphanumerics pass through; `-`(0x2D) and `_`(0x5F) escape.
    assert_eq!(
        track_id_path("dQw4w9WgXcQ"),
        "/org/mpris/MediaPlayer2/ytmtui/track/dQw4w9WgXcQ"
    );
    assert_eq!(
        track_id_path("a-b_c"),
        "/org/mpris/MediaPlayer2/ytmtui/track/a_2Db_5Fc"
    );
}

#[test]
fn track_id_round_trips() {
    for key in ["dQw4w9WgXcQ", "a-b_c", "local:/tmp/음악.m4a", ""] {
        let path = track_id_path(key);
        // The escaped form is a valid D-Bus object path.
        assert!(TrackId::try_from(path.clone()).is_ok(), "{path}");
        if !key.is_empty() {
            assert_eq!(track_key_from_path(&path).as_deref(), Some(key));
        }
    }
}

#[test]
fn command_rejection_is_returned_to_dbus_callers() {
    let player = Player {
        sink: Arc::new(|_| Err(DeliveryError::Busy)),
        state: Arc::new(Mutex::new(MediaSnapshot::idle())),
    };

    assert!(matches!(
        player.send_fdo(MediaCommand::Play),
        Err(fdo::Error::Failed(message)) if message.contains("busy")
    ));
    assert!(matches!(
        player.send_zbus(MediaCommand::Pause),
        Err(zbus::Error::Failure(message)) if message.contains("busy")
    ));
}

#[tokio::test]
async fn writable_playback_options_read_and_forward_exact_values() {
    let mut snapshot = MediaSnapshot::idle();
    snapshot.shuffle = true;
    snapshot.repeat = Repeat::All;
    snapshot.volume = 0.37;

    let commands = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&commands);
    let player = Player {
        sink: Arc::new(move |command| {
            captured.lock().unwrap().push(command);
            Ok(DeliveryReceipt::Enqueued)
        }),
        state: Arc::new(Mutex::new(snapshot)),
    };

    assert!(
        mpris_server::PlayerInterface::shuffle(&player)
            .await
            .unwrap()
    );
    assert_eq!(
        mpris_server::PlayerInterface::loop_status(&player)
            .await
            .unwrap(),
        LoopStatus::Playlist
    );
    assert_eq!(
        mpris_server::PlayerInterface::volume(&player)
            .await
            .unwrap(),
        0.37
    );

    for (repeat, expected) in [
        (Repeat::Off, LoopStatus::None),
        (Repeat::One, LoopStatus::Track),
        (Repeat::All, LoopStatus::Playlist),
    ] {
        player.state.lock().unwrap().repeat = repeat;
        assert_eq!(
            mpris_server::PlayerInterface::loop_status(&player)
                .await
                .unwrap(),
            expected
        );
    }

    mpris_server::PlayerInterface::set_shuffle(&player, false)
        .await
        .unwrap();
    for loop_status in [LoopStatus::None, LoopStatus::Track, LoopStatus::Playlist] {
        mpris_server::PlayerInterface::set_loop_status(&player, loop_status)
            .await
            .unwrap();
    }
    for volume in [-0.5, 0.0, 0.37, 1.0, 1.5] {
        mpris_server::PlayerInterface::set_volume(&player, volume)
            .await
            .unwrap();
    }

    assert_eq!(
        *commands.lock().unwrap(),
        vec![
            MediaCommand::SetShuffle(false),
            MediaCommand::SetRepeat(Repeat::Off),
            MediaCommand::SetRepeat(Repeat::One),
            MediaCommand::SetRepeat(Repeat::All),
            MediaCommand::SetVolume(-0.5),
            MediaCommand::SetVolume(0.0),
            MediaCommand::SetVolume(0.37),
            MediaCommand::SetVolume(1.0),
            MediaCommand::SetVolume(1.5),
        ]
    );
}

#[test]
fn option_changes_emit_exact_mpris_properties() {
    let mut snapshot = MediaSnapshot::idle();
    snapshot.rate = 1.25;
    snapshot.volume = 0.75;
    snapshot.shuffle = true;
    snapshot.repeat = Repeat::One;

    assert_eq!(
        changed_properties(
            &snapshot,
            MediaChanges {
                options: true,
                ..MediaChanges::default()
            }
        ),
        vec![
            Property::Rate(1.25),
            Property::Volume(0.75),
            Property::Shuffle(true),
            Property::LoopStatus(LoopStatus::Track),
        ]
    );
}

#[test]
fn coalesced_facets_map_to_all_external_mpris_properties() {
    let mut snapshot = MediaSnapshot::idle();
    snapshot.track = Some(MediaTrack {
        key: "track-key".to_owned(),
        title: "Title".to_owned(),
        artist: "Artist".to_owned(),
        album: Some("Album".to_owned()),
        duration: Some(180.0),
        is_live: false,
        url: Some("https://music.youtube.com/watch?v=track-key".to_owned()),
        art_remote_url: None,
        art_file: None,
        art_query: None,
        liked: false,
        disliked: false,
    });
    snapshot.status = MediaPlaybackStatus::Playing;
    snapshot.rate = 1.25;
    snapshot.volume = 0.75;
    snapshot.shuffle = true;
    snapshot.repeat = Repeat::All;
    snapshot.caps = MediaCaps {
        can_next: true,
        can_previous: true,
        can_seek: true,
        can_play: true,
        can_pause: true,
    };

    let properties = changed_properties(
        &snapshot,
        MediaChanges {
            track: true,
            status: true,
            options: true,
            caps: true,
            ..MediaChanges::default()
        },
    );

    assert_eq!(properties.len(), 11);
    assert!(
        properties
            .iter()
            .any(|p| matches!(p, Property::Metadata(_)))
    );
    assert!(
        properties
            .iter()
            .any(|p| matches!(p, Property::PlaybackStatus(_)))
    );
    assert!(properties.iter().any(|p| matches!(p, Property::Rate(_))));
    assert!(properties.iter().any(|p| matches!(p, Property::Volume(_))));
    assert!(properties.iter().any(|p| matches!(p, Property::Shuffle(_))));
    assert!(
        properties
            .iter()
            .any(|p| matches!(p, Property::LoopStatus(_)))
    );
    assert!(
        properties
            .iter()
            .any(|p| matches!(p, Property::CanGoNext(_)))
    );
    assert!(
        properties
            .iter()
            .any(|p| matches!(p, Property::CanGoPrevious(_)))
    );
    assert!(properties.iter().any(|p| matches!(p, Property::CanPlay(_))));
    assert!(
        properties
            .iter()
            .any(|p| matches!(p, Property::CanPause(_)))
    );
    assert!(properties.iter().any(|p| matches!(p, Property::CanSeek(_))));
}
