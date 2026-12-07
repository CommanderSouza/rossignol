
use super::*;
use crate::api::ytmusic::{
    AUTH_SEARCH_TEST_LOCK, auth_search_degraded, mark_auth_search_degraded,
    mark_auth_search_healthy,
};

fn public_result() -> Song {
    Song::remote("aaa111bbb22", "Public result", "Artist", "3:00")
}

#[tokio::test]
async fn empty_and_stalled_authenticated_search_use_public_fallback() {
    let _guard = AUTH_SEARCH_TEST_LOCK.lock().await;
    mark_auth_search_healthy();
    mark_auth_search_degraded();

    let empty = authenticated_youtube_search_with_timeout(
        std::future::ready(Ok(Vec::new())),
        std::future::ready(Ok(vec![public_result()])),
        Duration::from_millis(50),
    )
    .await
    .expect("empty authenticated search should use public fallback");
    assert_eq!(empty[0].0.video_id, "aaa111bbb22");
    assert_eq!(empty[0].1, YoutubeSearchKind::YoutubeVideoSearch);

    let stalled = authenticated_youtube_search_with_timeout(
        std::future::pending::<Result<Vec<Song>>>(),
        std::future::ready(Ok(vec![public_result()])),
        Duration::from_millis(10),
    )
    .await
    .expect("stalled authenticated search should time out into public fallback");
    assert_eq!(stalled[0].0.video_id, "aaa111bbb22");
    assert_eq!(stalled[0].1, YoutubeSearchKind::YoutubeVideoSearch);
    assert!(
        !auth_search_degraded(),
        "the empty success must reset the prior failure before the timeout"
    );

    mark_auth_search_healthy();
}
