use crate::app::{App, Cmd, DataCmd, DownloadCmd, Msg};

pub(super) fn durable_mutation_component(cmd: &Cmd) -> Option<&'static str> {
    match cmd {
        Cmd::Persist(_) => Some("persistence"),
        Cmd::Local(crate::app::LocalCmd::LoadIndex { .. }) => None,
        Cmd::Local(_) => Some("local index"),
        Cmd::FetchArtwork { .. } => Some("artwork cache"),
        Cmd::Download(
            DownloadCmd::Start(_) | DownloadCmd::SetDir(_) | DownloadCmd::Delete { .. },
        ) => Some("downloads"),
        Cmd::YtdlpSelfHeal { .. } => Some("managed yt-dlp"),
        Cmd::SummarizeFeedback { .. } | Cmd::AskAi { .. } | Cmd::AiRerank { .. } => {
            Some("AI usage")
        }
        Cmd::MusicServer(
            crate::app::MusicServerCommand::TestAndPrepare { .. }
            | crate::app::MusicServerCommand::Commit { .. }
            | crate::app::MusicServerCommand::DisableHistory { .. }
            | crate::app::MusicServerCommand::Remove { .. }
            | crate::app::MusicServerCommand::AbandonPlaylistCreate { .. }
            | crate::app::MusicServerCommand::PublishTrack { .. },
        ) => Some("music server settings"),
        Cmd::ServerLibrary(
            crate::app::ServerLibraryCommand::ApplyPlaylistPreview { .. }
            | crate::app::ServerLibraryCommand::CreateLinkedPlaylist { .. }
            | crate::app::ServerLibraryCommand::RecoverPlaylist { .. },
        ) => Some("music server playlist"),
        Cmd::PlayerControl(_)
        | Cmd::Search(_)
        | Cmd::MusicServer(crate::app::MusicServerCommand::Refresh { .. })
        | Cmd::ServerLibrary(
            crate::app::ServerLibraryCommand::LoadPage { .. }
            | crate::app::ServerLibraryCommand::LoadDetail { .. }
            | crate::app::ServerLibraryCommand::PreparePlaylist { .. },
        )
        | Cmd::Data(DataCmd::ScanDownloads(_) | DataCmd::PersonalDataExport(_))
        | Cmd::Download(DownloadCmd::Scan(_))
        | Cmd::Fetch(_)
        | Cmd::Resolve { .. }
        | Cmd::ResolveForSelfHeal { .. }
        | Cmd::ResolveTrack { .. }
        | Cmd::StreamingFallback { .. }
        | Cmd::StreamingPreflight { .. }
        | Cmd::ReloadAi { .. } => None,
    }
}

pub(super) fn reject_mutation(app: &mut App, cmd: &Cmd, component: &str, reason: &str) -> Vec<Cmd> {
    tracing::warn!(component, %reason, "durable mutation rejected in read-only process");
    let follow_ups = match cmd {
        Cmd::FetchArtwork { .. } => {
            app.art.loading = false;
            Vec::new()
        }
        Cmd::Download(DownloadCmd::Start(song)) => {
            app.update(Msg::Download(crate::app::DownloadMsg::Rejected {
                video_id: song.video_id.clone(),
                error: "read-only secondary cannot write downloads".to_owned(),
            }))
        }
        Cmd::AskAi { .. } | Cmd::AiRerank { .. } => {
            app.ai.thinking = false;
            Vec::new()
        }
        Cmd::SummarizeFeedback { .. } => {
            app.streaming.feedback_in_flight = false;
            Vec::new()
        }
        Cmd::MusicServer(_) => {
            app.server.settings.busy = None;
            app.server.settings.failure = Some(crate::app::MusicServerFailure::Storage);
            app.dirty = true;
            Vec::new()
        }
        Cmd::ServerLibrary(crate::app::ServerLibraryCommand::ApplyPlaylistPreview {
            generation,
            ..
        }) => app.update(Msg::Server(crate::app::ServerEvent::Library(
            crate::app::ServerLibraryEvent::PlaylistApplied {
                generation: *generation,
                result: Err(crate::app::ServerLibraryFailure::Unavailable),
            },
        ))),
        Cmd::ServerLibrary(crate::app::ServerLibraryCommand::CreateLinkedPlaylist {
            generation,
            snapshot,
        }) => app.update(Msg::Server(crate::app::ServerEvent::Library(
            crate::app::ServerLibraryEvent::PlaylistCreated {
                generation: *generation,
                local_playlist_id: snapshot.playlist_id.clone(),
                result: Err(crate::app::ServerLibraryFailure::Unavailable),
            },
        ))),
        Cmd::ServerLibrary(crate::app::ServerLibraryCommand::RecoverPlaylist {
            generation,
            action,
            ..
        }) => app.update(Msg::Server(crate::app::ServerEvent::Library(
            crate::app::ServerLibraryEvent::PlaylistRecovered {
                generation: *generation,
                action: *action,
                result: Err(crate::app::ServerLibraryFailure::Unavailable),
            },
        ))),
        _ => Vec::new(),
    };
    app.set_status_error(format!(
        "Read-only secondary: {component} change rejected — {reason}"
    ));
    follow_ups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishing_a_track_is_a_durable_mutation_a_secondary_must_refuse() {
        // A read-only secondary writing into the music folder would do it behind the primary's
        // back, with no lease serialising the two.
        let command = Cmd::MusicServer(crate::app::MusicServerCommand::PublishTrack {
            generation: 1,
            video_id: "abcdefghijk".to_owned(),
        });

        assert_eq!(
            durable_mutation_component(&command),
            Some("music server settings")
        );
    }

    #[test]
    fn read_only_secondary_rejects_secret_bearing_server_setup_before_network_work() {
        let setup = Cmd::MusicServer(crate::app::MusicServerCommand::TestAndPrepare {
            generation: 1,
            input: crate::app::MusicServerSetupInput {
                display_name: zeroize::Zeroizing::new("Server".to_owned()),
                origin: zeroize::Zeroizing::new("https://music.example.test".to_owned()),
                username: zeroize::Zeroizing::new(String::new()),
                secret: zeroize::Zeroizing::new("secret".to_owned()),
                credential_mode: crate::app::MusicServerCredentialMode::ApiKey,
                custom_ca_path: zeroize::Zeroizing::new(String::new()),
                allow_lan_http: false,
                identity_intent: crate::app::MusicServerIdentityIntent::Create,
            },
        });
        let refresh = Cmd::MusicServer(crate::app::MusicServerCommand::Refresh { generation: 2 });

        assert_eq!(
            durable_mutation_component(&setup),
            Some("music server settings")
        );
        assert_eq!(durable_mutation_component(&refresh), None);
    }

    #[test]
    fn read_only_secondary_settles_linked_playlist_create_without_actor_work() {
        let snapshot = crate::personal_state::PersonalPlaylistSnapshot {
            playlist_id: crate::personal_state::PlaylistId::new("local").unwrap(),
            name: "Local".to_owned(),
            entries: Vec::new(),
        };
        let mut app = App::new(50);
        app.server.library.playlist_create = Some(crate::app::ServerPlaylistCreateModal {
            generation: 7,
            snapshot: snapshot.clone(),
            stage: crate::app::ServerPlaylistCreateStage::Applying,
        });
        let command = Cmd::ServerLibrary(crate::app::ServerLibraryCommand::CreateLinkedPlaylist {
            generation: 7,
            snapshot,
        });

        assert_eq!(
            durable_mutation_component(&command),
            Some("music server playlist")
        );
        assert!(
            reject_mutation(
                &mut app,
                &command,
                "music server playlist",
                "test writer lease"
            )
            .is_empty()
        );
        assert!(app.server.library.playlist_create.is_none());
        assert_eq!(app.status.kind, crate::app::StatusKind::Error);
    }
}
