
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
fn remove_range_classifies_unchanged_repeat_wrap_and_full_delete() {
    let mut queue = Queue::default();
    queue.set(songs(4), 1);
    let (_, unchanged) = queue.prepare_remove_range(3, 3).expect("valid range");
    assert_eq!(unchanged.playback(), QueueRemovalPlayback::Unchanged);

    queue.repeat = Repeat::All;
    queue.goto(3);
    let (wrapped, wrap) = queue.prepare_remove_range(3, 3).expect("valid range");
    assert_eq!(wrap.playback(), QueueRemovalPlayback::LoadSelected);
    assert_eq!(
        wrapped.current().map(|song| song.video_id.as_str()),
        Some("0")
    );

    let (empty, full) = queue.prepare_remove_range(0, 99).expect("clamped range");
    assert_eq!(full.playback(), QueueRemovalPlayback::Stop);
    assert!(empty.is_empty());
    assert_eq!(full.popup_cursor(), 0);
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

#[test]
fn prepare_purge_classifies_unchanged_wrap_and_stop_like_range() {
    let mut queue = Queue::default();
    queue.set(songs(4), 1);
    assert!(queue.prepare_purge(|_| false).is_none());

    let (kept, unchanged) = queue
        .prepare_purge(|song| song.video_id == "3")
        .expect("later row matches");
    assert_eq!(unchanged.playback(), QueueRemovalPlayback::Unchanged);
    assert_eq!(kept.current().map(|song| song.video_id.as_str()), Some("1"));

    queue.repeat = Repeat::Off;
    queue.goto(3);
    let (stopped, stop) = queue
        .prepare_purge(|song| song.video_id == "3")
        .expect("current tail matches");
    assert_eq!(stop.playback(), QueueRemovalPlayback::Stop);
    assert_eq!(
        stopped
            .ordered_iter()
            .map(|song| song.video_id.as_str())
            .collect::<Vec<_>>(),
        vec!["0", "1", "2"]
    );

    queue.repeat = Repeat::All;
    let (wrapped, wrap) = queue
        .prepare_purge(|song| song.video_id == "3")
        .expect("current tail matches");
    assert_eq!(wrap.playback(), QueueRemovalPlayback::LoadSelected);
    assert_eq!(
        wrapped.current().map(|song| song.video_id.as_str()),
        Some("0")
    );

    let (empty, full) = queue.prepare_purge(|_| true).expect("every row matches");
    assert_eq!(full.playback(), QueueRemovalPlayback::Stop);
    assert!(empty.is_empty());
    assert_eq!(full.popup_cursor(), 0);
}

#[test]
fn prepare_purge_loads_the_first_survivor_after_a_gapped_current() {
    let mut queue = Queue::default();
    queue.set(songs(5), 2);
    let (plan, outcome) = queue
        .prepare_purge(|song| song.video_id == "0" || song.video_id == "2")
        .expect("gapped matches");
    assert_eq!(outcome.removed(), 2);
    assert_eq!(outcome.playback(), QueueRemovalPlayback::LoadSelected);
    assert_eq!(plan.current().map(|song| song.video_id.as_str()), Some("3"));
    let planned: Vec<&str> = plan
        .ordered_iter()
        .map(|song| song.video_id.as_str())
        .collect();
    assert_eq!(planned, vec!["1", "3", "4"]);
}

#[test]
fn snapshot_restore_preparation_is_pure_and_commit_bumps_once() {
    let mut queue = Queue::default();
    queue.set(songs(2), 0);
    queue.seed_rng(77);
    let before_ids = ordered_ids(&queue);
    let before_rev = queue.rev();
    let before_bumps = queue.revision_bumps;
    let plan = queue.prepare_snapshot_restore(QueueSnapshot {
        songs: songs(3),
        order: vec![0, 0, 2],
        cursor: 2,
        shuffle: true,
        repeat: Repeat::All,
    });

    assert_eq!(ordered_ids(&queue), before_ids);
    assert_eq!(queue.rev(), before_rev);
    assert_eq!(queue.revision_bumps, before_bumps);
    assert_eq!(plan.len(), 3);
    assert!(plan.shuffle());
    assert_eq!(plan.repeat(), Repeat::All);

    queue.commit_mutation(plan);
    assert_eq!(queue.len(), 3);
    assert_eq!(queue.revision_bumps, before_bumps + 1);
    let mut ids = ordered_ids(&queue);
    ids.sort();
    assert_eq!(ids, vec!["0", "1", "2"]);
}

#[test]
fn repeat_change_rejects_stale_removal_plan_without_overwriting_new_mode() {
    let mut queue = Queue::default();
    queue.set(songs(3), 2);
    let before_ids = ordered_ids(&queue);
    let (plan, outcome) = queue.prepare_remove_range(2, 2).expect("valid range");
    assert_eq!(outcome.playback(), QueueRemovalPlayback::Stop);

    queue.cycle_repeat();
    assert_eq!(queue.repeat, Repeat::All);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            queue.commit_mutation(plan);
        }))
        .is_err(),
        "plan prepared under Repeat::Off must become stale"
    );

    assert_eq!(queue.repeat, Repeat::All);
    assert_eq!(ordered_ids(&queue), before_ids);
}
