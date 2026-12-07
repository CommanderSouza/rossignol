
use std::path::PathBuf;

use super::*;

#[test]
fn favorite_lookup_is_skipped_only_for_an_empty_closed_search() {
    let mut app = App::new(100);
    assert!(search_favorite_lookup(&app).is_none());

    app.search_filter.open = true;
    assert!(search_favorite_lookup(&app).is_some());

    app.search_filter.open = false;
    app.search
        .results
        .push(crate::api::Song::local_file(PathBuf::from("result.mp3")));
    assert!(search_favorite_lookup(&app).is_some());
}

#[test]
fn lazy_favorite_lookup_preserves_result_row_output() {
    let mut app = App::new(100);
    let favorite = crate::api::Song::remote("favorite", "Favorite", "Artist", "3:00");
    let other = crate::api::Song::remote("other", "Other", "Artist", "2:00");
    app.library_mut().toggle_favorite(&favorite);

    let lookup = app.favorite_lookup();
    for song in [&favorite, &other] {
        assert_eq!(
            result_row_cells(&app, song, None),
            result_row_cells(&app, song, Some(&lookup))
        );
    }
}
