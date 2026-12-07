use super::*;

fn song(id: &str) -> Song {
    Song::remote(id, format!("title-{id}"), "a", "0:10")
}

fn songs(n: usize) -> Vec<Song> {
    (0..n).map(|i| song(&i.to_string())).collect()
}

fn id(q: &Queue) -> &str {
    q.current().unwrap().video_id.as_str()
}

fn rng_probe(q: &Queue) -> u64 {
    q.rng.clone().u64(..)
}

fn fingerprint(q: &Queue) -> (Vec<String>, Vec<usize>, usize, bool, Repeat, u64, u64) {
    (
        q.video_ids().map(str::to_owned).collect(),
        q.order.clone(),
        q.cursor,
        q.shuffle,
        q.repeat,
        q.rev,
        rng_probe(q),
    )
}

fn assert_queue_state_eq(actual: &Queue, expected: &Queue) {
    assert_eq!(
        actual.video_ids().collect::<Vec<_>>(),
        expected.video_ids().collect::<Vec<_>>()
    );
    assert_eq!(actual.order, expected.order);
    assert_eq!(actual.cursor, expected.cursor);
    assert_eq!(actual.shuffle, expected.shuffle);
    assert_eq!(actual.repeat, expected.repeat);
    assert_eq!(rng_probe(actual), rng_probe(expected));
}

#[test]
fn set_makes_start_current_and_advances_in_order() {
    let mut q = Queue::default();
    q.set(songs(5), 2);
    assert_eq!(id(&q), "2");
    assert_eq!(q.position(), (3, 5));
    assert_eq!(q.next(true).unwrap().video_id, "3");
    assert_eq!(q.next(true).unwrap().video_id, "4");
}

#[test]
fn replacement_commit_matches_eager_set_and_optional_shuffle_override() {
    for (initial_shuffle, shuffle_override) in [
        (false, None),
        (false, Some(false)),
        (false, Some(true)),
        (true, None),
        (true, Some(false)),
        (true, Some(true)),
    ] {
        let make_base = || {
            let mut q = Queue::default();
            q.set(songs(4), 1);
            q.seed_rng(41);
            q.set_shuffle(initial_shuffle);
            // Compare replacement RNG consumption from an identical known state.
            q.seed_rng(0xdecafbad);
            q.repeat = Repeat::One;
            q
        };
        let mut eager = make_base();
        let mut planned = make_base();
        let replacement = songs(8);
        let start = 5;

        eager.set(replacement.clone(), start);
        if let Some(shuffle) = shuffle_override {
            eager.set_shuffle(shuffle);
        }

        let plan = planned.prepare_replacement(QueueReplacementDraft::new(
            replacement,
            start,
            shuffle_override,
        ));
        assert_eq!(plan.current().unwrap().video_id, "5");
        if plan.shuffle() {
            assert_eq!(plan.cursor_pos(), 0);
            assert_eq!(plan.ordered_iter().next().unwrap().video_id, "5");
        } else {
            assert_eq!(plan.cursor_pos(), start);
        }
        let rev_before_commit = planned.rev();
        planned.commit_mutation(plan);

        assert_ne!(planned.rev(), rev_before_commit);
        assert_queue_state_eq(&planned, &eager);
    }
}

#[test]
fn stale_mutation_guard_rejects_before_mutating_queue_or_rng() {
    // Revision mismatch.
    let mut revision_stale = Queue::default();
    revision_stale.set(songs(3), 0);
    revision_stale.seed_rng(17);
    let plan =
        revision_stale.prepare_replacement(QueueReplacementDraft::new(songs(5), 2, Some(true)));
    revision_stale.extend(vec![song("late")]);
    let before_rejection = fingerprint(&revision_stale);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        revision_stale.commit_mutation(plan);
    }));
    assert!(result.is_err());
    assert_eq!(fingerprint(&revision_stale), before_rejection);

    // Cursor mismatch with an unchanged membership/order revision.
    let mut cursor_stale = Queue::default();
    cursor_stale.set(songs(3), 0);
    let plan = cursor_stale.prepare_replacement(QueueReplacementDraft::new(songs(5), 2, None));
    cursor_stale.goto(1);
    let before_rejection = fingerprint(&cursor_stale);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        cursor_stale.commit_mutation(plan);
    }));
    assert!(result.is_err());
    assert_eq!(fingerprint(&cursor_stale), before_rejection);

    // Current identity mismatch even if a future bug changes order without its revision.
    let mut current_stale = Queue::default();
    current_stale.set(songs(3), 0);
    let plan = current_stale.prepare_replacement(QueueReplacementDraft::new(songs(5), 2, None));
    current_stale.order.swap(0, 1);
    let before_rejection = fingerprint(&current_stale);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        current_stale.commit_mutation(plan);
    }));
    assert!(result.is_err());
    assert_eq!(fingerprint(&current_stale), before_rejection);
}

#[test]
fn repeat_off_stops_at_end() {
    let mut q = Queue::default();
    q.set(songs(2), 0);
    assert_eq!(id(&q), "0");
    assert_eq!(q.next(true).unwrap().video_id, "1");
    assert!(q.next(true).is_none()); // end, repeat off -> stop
}

#[test]
fn repeat_all_wraps_around() {
    let mut q = Queue::default();
    q.set(songs(2), 0);
    q.repeat = Repeat::All;
    assert_eq!(q.next(true).unwrap().video_id, "1");
    assert_eq!(q.next(true).unwrap().video_id, "0"); // wrapped
}

#[test]
fn repeat_one_replays_on_auto_but_not_on_manual() {
    let mut q = Queue::default();
    q.set(songs(3), 0);
    q.repeat = Repeat::One;
    assert_eq!(q.next(true).unwrap().video_id, "0"); // auto -> replay
    assert_eq!(q.next(false).unwrap().video_id, "1"); // manual -> advance
}

#[test]
fn prev_wraps_only_with_repeat_all() {
    let mut q = Queue::default();
    q.set(songs(3), 0);
    assert_eq!(id(&q), "0");
    assert_eq!(q.prev().unwrap().video_id, "0"); // off: stays
    q.repeat = Repeat::All;
    assert_eq!(q.prev().unwrap().video_id, "2"); // all: wraps to end
}

#[test]
fn shuffle_keeps_current_and_is_a_permutation() {
    let mut q = Queue::default();
    q.set(songs(10), 4);
    q.rng = fastrand::Rng::with_seed(12345);
    q.toggle_shuffle();
    // Current track is preserved across the shuffle.
    assert_eq!(id(&q), "4");
    // `order` is a valid permutation of 0..10.
    let mut seen = q.order.clone();
    seen.sort_unstable();
    assert_eq!(seen, (0..10).collect::<Vec<_>>());
    // Toggling back restores natural order with the cursor on the same track.
    q.toggle_shuffle();
    assert_eq!(id(&q), "4");
    assert_eq!(q.position(), (5, 10));
}

#[test]
fn set_truncates_to_cap() {
    let mut q = Queue::default();
    q.set(songs(MAX_QUEUE_LEN + 50), 0);
    assert_eq!(q.len(), MAX_QUEUE_LEN);
}

#[test]
fn extend_respects_the_cap_and_reports_real_count() {
    let mut q = Queue::default();
    q.set(songs(MAX_QUEUE_LEN - 2), 0);
    let added = q.extend(songs(10)); // only 2 slots free
    assert_eq!(added, 2);
    assert_eq!(q.len(), MAX_QUEUE_LEN);
    // Full queue: further extend adds nothing.
    assert_eq!(q.extend(songs(5)), 0);
    assert_eq!(q.len(), MAX_QUEUE_LEN);
}

#[test]
fn goto_jumps_cursor_and_clamps() {
    let mut q = Queue::default();
    assert!(q.goto(0).is_none()); // empty -> no-op
    q.set(songs(5), 0);
    assert_eq!(q.goto(3).unwrap().video_id, "3");
    assert_eq!(q.position(), (4, 5));
    assert_eq!(q.cursor_pos(), 3);
    // Out of range clamps to the last track.
    assert_eq!(q.goto(99).unwrap().video_id, "4");
    assert_eq!(q.cursor_pos(), 4);
}

#[test]
fn move_item_reorders_and_keeps_the_same_track_current() {
    let mut q = Queue::default();
    q.set(songs(5), 2); // current = "2"
    let rev = q.rev();

    // Move a track from after the cursor to before it: cursor shifts right.
    assert_eq!(q.move_item(4, 0), Some(()));
    assert_eq!(id(&q), "2");
    assert_eq!(q.position(), (4, 5)); // order: 4,0,1,2,3 — "2" now 4th
    assert_ne!(q.rev(), rev, "order change bumps the revision");

    // Move the current track itself.
    let rev = q.rev();
    assert_eq!(q.move_item(3, 0), Some(()));
    assert_eq!(id(&q), "2");
    assert_eq!(q.position(), (1, 5));
    assert_ne!(q.rev(), rev);

    // Move from before the cursor to after it: cursor shifts left.
    let rev = q.rev();
    assert_eq!(q.move_item(1, 4), Some(()));
    assert_eq!(id(&q), "2");
    assert_eq!(
        q.position(),
        (1, 5),
        "removing an earlier row and reinserting after keeps '2' current"
    );
    assert_ne!(q.rev(), rev);

    // No-op and out-of-range moves.
    let rev = q.rev();
    assert_eq!(q.move_item(2, 2), Some(()));
    assert_eq!(q.rev(), rev, "no-op move must not bump the revision");
    assert_eq!(q.move_item(9, 0), None);
    assert_eq!(q.move_item(0, 9), None);
    assert_eq!(q.rev(), rev);
}

#[test]
fn clear_upcoming_drops_everything_after_the_current_track() {
    let mut q = Queue::default();
    q.set(songs(5), 2); // current = "2"
    let rev = q.rev();
    assert_eq!(q.clear_upcoming(), 2); // "3", "4"
    assert_eq!(id(&q), "2");
    assert_eq!(q.position(), (3, 3));
    assert_ne!(q.rev(), rev);

    // Nothing upcoming: no removals, no revision bump.
    let rev = q.rev();
    assert_eq!(q.clear_upcoming(), 0);
    assert_eq!(q.rev(), rev);

    let mut empty = Queue::default();
    assert_eq!(empty.clear_upcoming(), 0);
}

#[test]
fn remove_current_makes_the_next_track_current() {
    let mut q = Queue::default();
    q.set(songs(5), 2); // current = "2"
    assert_eq!(q.remove_at(2), Some(true)); // removed the current track
    assert_eq!(id(&q), "3"); // the track that shifted into its slot
    assert_eq!(q.len(), 4);
}

#[test]
fn remove_under_shuffle_stays_a_permutation() {
    let mut q = Queue::default();
    q.set(songs(6), 0);
    q.rng = fastrand::Rng::with_seed(7);
    q.toggle_shuffle();
    q.remove_at(3);
    assert_eq!(q.len(), 5);
    let mut seen = q.order.clone();
    seen.sort_unstable();
    assert_eq!(seen, (0..5).collect::<Vec<_>>());
    // Every order entry still indexes a real song.
    assert!(q.order.iter().all(|&i| i < q.songs.len()));
}

#[test]
fn insert_next_many_places_tracks_after_current_without_jumping() {
    let mut q = Queue::default();
    q.set(songs(4), 1); // queue 0,1,2,3 — playing "1"
    let added = q.insert_next_many(vec![song("x"), song("y")]);
    assert_eq!(added, 2);
    assert_eq!(id(&q), "1");
    let ids: Vec<&str> = q.ordered().iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(ids, vec!["0", "1", "x", "y", "2", "3"]);
    assert_eq!(q.next(false).unwrap().video_id, "x");
}

#[test]
fn play_now_inserts_after_current_and_jumps_to_it() {
    let mut q = Queue::default();
    q.set(songs(4), 1); // queue 0,1,2,3 — playing "1"
    assert!(q.play_now(song("new")));
    // The inserted track is current…
    assert_eq!(id(&q), "new");
    assert_eq!(q.len(), 5);
    // …and the queue resumes with what *was* after the old current ("2", "3").
    assert_eq!(q.next(false).unwrap().video_id, "2");
    assert_eq!(q.next(false).unwrap().video_id, "3");
}

#[test]
fn rev_bumps_on_membership_and_order_changes_only() {
    let mut q = Queue::default();
    let mut last = q.rev();

    let mut expect_bump = |q: &Queue, what: &str| {
        assert!(q.rev() > last, "{what} must bump rev");
        last = q.rev();
    };

    q.set(songs(5), 0);
    expect_bump(&q, "set");
    q.extend(songs(2));
    expect_bump(&q, "extend");
    q.insert_next_many(vec![song("n")]);
    expect_bump(&q, "insert_next_many");
    q.play_now(song("p"));
    expect_bump(&q, "play_now");
    q.remove_at(0);
    expect_bump(&q, "remove_at");
    q.toggle_shuffle();
    expect_bump(&q, "toggle_shuffle");

    // Cursor moves and mode flags are NOT membership/order changes: the cursor rides
    // PlayerModel.queue_pos on the wire, so these must be invisible to rev.
    let frozen = q.rev();
    q.next(false);
    q.next(true);
    q.prev();
    q.goto(2);
    q.cycle_repeat();
    q.set_shuffle(q.shuffle); // no-op set
    assert_eq!(q.rev(), frozen, "cursor/mode changes must not bump rev");

    // No-op mutations don't bump either.
    let mut full = Queue::default();
    full.set(songs(MAX_QUEUE_LEN), 0);
    let at_cap = full.rev();
    assert_eq!(full.extend(songs(3)), 0);
    assert_eq!(full.rev(), at_cap, "capped extend added nothing");
    assert_eq!(full.remove_at(MAX_QUEUE_LEN + 5), None);
    assert_eq!(full.rev(), at_cap, "out-of-range remove changed nothing");
}

#[test]
fn restore_snapshot_rebuilds_a_corrupt_non_permutation_order() {
    // `order` has the right length and in-range indices but is NOT a permutation
    // (`[0, 0, 2]` — 0 duplicated, 1 missing). Length + upper-bound alone would accept it,
    // silently repeating one track and dropping another; restore must rebuild a clean order.
    let mut q = Queue::default();
    q.restore_snapshot(QueueSnapshot {
        songs: songs(3),
        order: vec![0, 0, 2],
        cursor: 0,
        shuffle: false,
        repeat: Repeat::Off,
    });
    let mut order = q.order.clone();
    order.sort_unstable();
    assert_eq!(order, vec![0, 1, 2], "rebuilt to a valid permutation");

    // A wrong-length order also rebuilds (the pre-existing guard, still intact).
    let mut q2 = Queue::default();
    q2.restore_snapshot(QueueSnapshot {
        songs: songs(3),
        order: vec![2, 1],
        cursor: 0,
        shuffle: false,
        repeat: Repeat::Off,
    });
    let mut order2 = q2.order.clone();
    order2.sort_unstable();
    assert_eq!(order2, vec![0, 1, 2]);
}
