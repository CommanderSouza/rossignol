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
        Cmd::PlayerControl(_)
        | Cmd::Search(_)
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
        _ => Vec::new(),
    };
    app.set_status_error(format!(
        "Read-only secondary: {component} change rejected — {reason}"
    ));
    follow_ups
}
