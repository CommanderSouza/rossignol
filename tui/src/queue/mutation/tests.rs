use super::*;

fn songs(n: usize) -> Vec<Song> {
    (0..n)
        .map(|i| Song::remote(i.to_string(), format!("title-{i}"), "artist", "3:00"))
        .collect()
}

fn ordered_ids(queue: &Queue) -> Vec<String> {
    queue
        .ordered()
        .into_iter()
        .map(|song| song.video_id.clone())
        .collect()
}

#[test]
fn remove_range_is_pure_and_commits_multiple_rows_with_one_revision() {
    let mut queue = Queue::default();
    queue.set(songs(6), 2);
    let before_ids = ordered_ids(&queue);
    let before_rev = queue.rev();
    let before_bumps = queue.revision_bumps;

    let (plan, outcome) = queue.prepare_remove_range(1, 3).expect("valid range");

    assert_eq!(ordered_ids(&queue), before_ids);
    assert_eq!(queue.rev(), before_rev);
    assert_eq!(queue.revision_bumps, before_bumps);
    assert_eq!(outcome.removed(), 3);
    assert_eq!(outcome.popup_cursor(), 1);
    assert_eq!(outcome.playback(), QueueRemovalPlayback::LoadSelected);
    assert_eq!(plan.current().map(|song| song.video_id.as_str()), Some("4"));

    queue.commit_mutation(plan);
    assert_eq!(ordered_ids(&queue), vec!["0", "4", "5"]);
    assert_eq!(
        queue.current().map(|song| song.video_id.as_str()),
        Some("4")
    );
    assert_eq!(queue.revision_bumps, before_bumps + 1);
}

#[test]
fn prepare_purge_drops_noncontiguous_matches_and_is_pure() {
    let mut queue = Queue::default();
    queue.set(songs(6), 0);
    let before_ids = ordered_ids(&queue);
    let before_rev = queue.rev();
    let before_bumps = queue.revision_bumps;

    let (plan, outcome) = queue
        .prepare_purge(|song| {
            song.video_id
                .parse::<usize>()
                .expect("fixture id")
                .is_multiple_of(2)
        })
        .expect("even ids match");

    assert_eq!(ordered_ids(&queue), before_ids);
    assert_eq!(queue.rev(), before_rev);
    assert_eq!(queue.revision_bumps, before_bumps);
    assert_eq!(outcome.removed(), 3);
    assert_eq!(outcome.playback(), QueueRemovalPlayback::LoadSelected);
    assert_eq!(plan.current().map(|song| song.video_id.as_str()), Some("1"));
    let planned: Vec<&str> = plan
        .ordered_iter()
        .map(|song| song.video_id.as_str())
        .collect();
    assert_eq!(planned, vec!["1", "3", "5"]);

    queue.commit_mutation(plan);
    assert_eq!(ordered_ids(&queue), vec!["1", "3", "5"]);
    assert_eq!(
        queue.current().map(|song| song.video_id.as_str()),
        Some("1")
    );
    assert_eq!(queue.revision_bumps, before_bumps + 1);
}
