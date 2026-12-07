use super::*;

pub(super) fn project_rows(
    tab: ListeningTab,
    projection: ListeningProjection,
) -> Vec<ListeningRow> {
    let mut rows: Vec<ListeningRow> = match tab {
        ListeningTab::Bookmarks => projection
            .bookmarks
            .into_values()
            .map(ListeningRow::Bookmark)
            .chain(
                projection
                    .resumes
                    .into_values()
                    .filter(|resume| matches!(resume, ResumeCandidate::Position(_)))
                    .map(ListeningRow::Resume),
            )
            .collect(),
        ListeningTab::Presets => projection
            .dj_presets
            .into_values()
            .map(ListeningRow::Preset)
            .collect(),
    };
    rows.sort_by_key(ListeningRow::label);
    rows
}

impl ListeningRow {
    pub fn label(&self) -> String {
        match self {
            Self::Bookmark(bookmark) => format!(
                "{}  {} · {}",
                timestamp(bookmark.position_ms),
                bookmark.label,
                bookmark.track.title
            ),
            Self::Resume(ResumeCandidate::Position(point)) => format!(
                "{}  {} · {}",
                timestamp(point.position_ms),
                "Resume",
                point.track.title
            ),
            Self::Resume(ResumeCandidate::Clear(clear)) => {
                format!("{} · {}", "Start from beginning", clear.track.title)
            }
            Self::Preset(preset) => preset.name.clone(),
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Self::Bookmark(bookmark) => bookmark.track.artist.clone(),
            Self::Resume(ResumeCandidate::Position(point)) => point.track.artist.clone(),
            Self::Resume(ResumeCandidate::Clear(clear)) => clear.track.artist.clone(),
            Self::Preset(preset) => format!(
                "{} {} · {} {} · {} {}",
                "Seeds",
                preset.snapshot.seeds.len(),
                "Excluded tracks",
                preset.snapshot.banned_tracks.len(),
                "Excluded artists",
                preset.snapshot.banned_artists.len()
            ),
        }
    }

    pub fn full_detail(&self) -> String {
        let mut lines = vec![self.label(), self.detail()];
        if let Self::Preset(preset) = self {
            for seed in &preset.snapshot.seeds {
                lines.push(format!(
                    "{} {}",
                    match seed.polarity {
                        crate::streaming::SeedPolarity::MoreLike => "+",
                        crate::streaming::SeedPolarity::Exclude => "−",
                    },
                    seed.term.as_str()
                ));
            }
            for track in &preset.snapshot.banned_tracks {
                lines.push(format!(
                    "{}: {} [{}]",
                    "Excluded track",
                    track.label,
                    track.id.as_str()
                ));
            }
            for artist in &preset.snapshot.banned_artists {
                lines.push(format!("{}: {}", "Excluded artist", artist.display));
            }
        }
        lines.join("\n")
    }
}

pub fn timestamp(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}
