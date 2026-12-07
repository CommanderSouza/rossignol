
use super::*;

#[test]
fn filtered_search_classifier_only_accepts_the_known_missing_shelf_error() {
    assert!(filtered_search_missing_music_shelf(
        FILTERED_SEARCH_MISSING_MUSIC_SHELF
    ));
    assert!(!filtered_search_missing_music_shelf(
        "Expected /contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents to contain a /musicCardShelfRenderer/contents"
    ));
    assert!(!filtered_search_missing_music_shelf(
        "authenticated search failed: Expected /contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents to contain a /musicShelfRenderer/contents"
    ));
    assert!(!filtered_search_missing_music_shelf(
        "Web error <HTTP status client error (401 Unauthorized)> received."
    ));
}
