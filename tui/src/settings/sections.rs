//! The Settings page: one scrolling list of titled sections, each with its fields.

use super::Field;
use crate::eq;

/// The sections in display order. `SettingsState::row` indexes the flattened [`fields`].
pub fn sections() -> Vec<(&'static str, Vec<Field>)> {
    let mut playback = vec![
        Field::Speed,
        Field::SeekInterval,
        Field::Gapless,
        Field::AutoplayStreaming,
        Field::SkipNonMusic,
        Field::AudioOutput,
        Field::EqPreset,
    ];
    playback.extend((0..eq::BANDS).map(Field::Band));
    playback.push(Field::Normalize);
    vec![
        (
            "General",
            vec![
                Field::CookiesFile,
                Field::DownloadDir,
                Field::LocalIncludeDownloadDir,
                Field::LocalMusicRoot,
                Field::LocalMusicRootRecursive,
                Field::AutoplayOnStart,
                Field::EnqueueNext,
                Field::About,
            ],
        ),
        ("Playback", playback),
        (
            "DJAI",
            vec![Field::AiEnabled, Field::DjAiSignIn, Field::StreamingMode],
        ),
    ]
}

/// Every field in display order.
pub fn fields() -> Vec<Field> {
    sections()
        .into_iter()
        .flat_map(|(_, fields)| fields)
        .collect()
}
