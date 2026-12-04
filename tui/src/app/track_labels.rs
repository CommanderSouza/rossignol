use std::borrow::Cow;

use super::*;

impl App {
    pub fn display_title<'a>(&self, song: &'a Song) -> Cow<'a, str> {
        Cow::Borrowed(&song.title)
    }

    pub fn display_artist<'a>(&self, song: &'a Song) -> Cow<'a, str> {
        Cow::Borrowed(&song.artist)
    }

    pub fn display_song_label(&self, song: &Song) -> String {
        song_label(song)
    }
}
