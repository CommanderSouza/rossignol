use super::*;

pub(super) fn project_rows(
    tab: ListeningTab,
    projection: ListeningProjection,
) -> Vec<ListeningRow> {
    let mut rows: Vec<ListeningRow> = match tab {
        ListeningTab::Bookmarks => projection
            .bookmarks
            .into_values()
            .flatten()
            .map(ListeningRow::Bookmark)
            .chain(
                projection
                    .resumes
                    .into_values()
                    .filter(|resume| {
                        resume.candidates.len() > 1
                            || matches!(
                                resume.candidates.first(),
                                Some(ResumeCandidate::Position(_))
                            )
                    })
                    .flat_map(|resume| resume.candidates)
                    .map(ListeningRow::Resume),
            )
            .collect(),
        ListeningTab::Presets => projection
            .dj_presets
            .into_values()
            .flatten()
            .map(ListeningRow::Preset)
            .collect(),
    };
    rows.sort_by_key(ListeningRow::label);
    rows
}

impl ListeningRow {
    pub fn same_record(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bookmark(left), Self::Bookmark(right)) => left.bookmark_id == right.bookmark_id,
            (Self::Resume(left), Self::Resume(right)) => left.track().key == right.track().key,
            (Self::Preset(left), Self::Preset(right)) => left.preset_id == right.preset_id,
            _ => false,
        }
    }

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

    pub fn detail(&self, app: &App) -> String {
        let device_name = |id: &crate::personal_state::DeviceId| {
            app.personal_state
                .ledger
                .device_registry
                .get(id)
                .map(|device| device.name.clone())
                .unwrap_or_else(|| "Another device".to_owned())
        };
        match self {
            Self::Bookmark(bookmark) => bookmark.track.artist.clone(),
            Self::Resume(ResumeCandidate::Position(point)) => format!(
                "{} · {}",
                point.track.artist,
                device_name(&point.provenance.device_id)
            ),
            Self::Resume(ResumeCandidate::Clear(clear)) => device_name(&clear.provenance.device_id),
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

    pub fn full_detail(&self, app: &App) -> String {
        let mut lines = vec![self.label(), self.detail(app)];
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
