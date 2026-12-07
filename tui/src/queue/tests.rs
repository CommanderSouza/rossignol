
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
fn repeat_is_on_is_true_for_every_mode_but_off() {
    assert!(!Repeat::Off.is_on());
    assert!(Repeat::All.is_on());
    assert!(Repeat::One.is_on());
}

#[test]
fn empty_queue_navigation_is_noop() {
    let mut q = Queue::default();
    assert!(q.current().is_none());
    assert!(q.next(true).is_none());
    assert!(q.next(false).is_none());
    assert!(q.prev().is_none());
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
fn replacement_preparation_does_not_mutate_live_state_revision_or_rng() {
    let mut q = Queue::default();
    q.set(songs(4), 2);
    q.repeat = Repeat::All;
    q.seed_rng(0x5eed);
    let before = fingerprint(&q);

    let plan = q.prepare_replacement(QueueReplacementDraft::new(songs(7), 3, Some(true)));

    assert_eq!(fingerprint(&q), before);
    assert_eq!(plan.len(), 7);
    assert_eq!(plan.cursor_pos(), 0, "shuffle makes selected track first");
    assert_eq!(plan.current().unwrap().video_id, "3");
    assert_eq!(plan.ordered_iter().next().unwrap().video_id, "3");
    assert_eq!(plan.repeat(), Repeat::All);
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
fn replacement_plan_caps_clamps_and_handles_empty_input() {
    let mut q = Queue::default();
    let plan = q.prepare_replacement(QueueReplacementDraft::new(
        songs(MAX_QUEUE_LEN + 50),
        usize::MAX,
        None,
    ));
    assert_eq!(plan.len(), MAX_QUEUE_LEN);
    assert_eq!(plan.cursor_pos(), MAX_QUEUE_LEN - 1);
    assert_eq!(
        plan.current().unwrap().video_id,
        (MAX_QUEUE_LEN - 1).to_string()
    );
    assert_eq!(plan.ordered_iter().count(), MAX_QUEUE_LEN);
    q.commit_mutation(plan);
    assert_eq!(q.len(), MAX_QUEUE_LEN);
    assert_eq!(q.cursor_pos(), MAX_QUEUE_LEN - 1);
    assert_eq!(id(&q), (MAX_QUEUE_LEN - 1).to_string());

    let plan = q.prepare_replacement(QueueReplacementDraft::new(
        Vec::new(),
        usize::MAX,
        Some(true),
    ));
    assert!(plan.is_empty());
    assert_eq!(plan.cursor_pos(), 0);
    assert!(plan.current().is_none());
    assert_eq!(plan.ordered_iter().count(), 0);
    q.commit_mutation(plan);
    assert!(q.is_empty());
    assert_eq!(q.cursor_pos(), 0);
    assert!(q.current().is_none());
    assert!(q.shuffle);
}

#[test]
fn play_now_preparation_is_pure_matches_eager_and_commits_one_revision() {
    let make_base = || {
        let mut q = Queue::default();
        q.set(songs(MAX_QUEUE_LEN - 1), 17);
        q.seed_rng(0x51de);
        q.set_shuffle(true);
        q.repeat = Repeat::All;
        q.seed_rng(0x51de_0001);
        q
    };
    let mut planned = make_base();
    let mut eager = make_base();
    let before = fingerprint(&planned);
    let revision_bumps = planned.revision_bumps;
    let requested = vec![song("new-0"), song("new-1"), song("new-2")];

    let (plan, outcome) = planned.prepare_play_now_many(requested.clone());

    assert_eq!(fingerprint(&planned), before);
    assert_eq!(planned.revision_bumps, revision_bumps);
    assert_eq!(outcome.requested(), 3);
    assert_eq!(outcome.added(), 1, "the queue had only one free slot");
    assert_eq!(outcome.selected_cursor(), Some(plan.cursor_pos()));
    assert_eq!(plan.current().unwrap().video_id, "new-0");

    assert_eq!(eager.play_now_many(requested), 1);
    planned.commit_mutation(plan);

    assert_queue_state_eq(&planned, &eager);
    assert_eq!(planned.revision_bumps, revision_bumps + 1);
    assert_eq!(rng_probe(&planned), rng_probe(&eager));
}

#[test]
fn idle_enqueue_preparation_preserves_live_rng_and_matches_shuffled_eager_sequence() {
    let make_base = || {
        let mut q = Queue::default();
        q.set(songs(5), 2);
        q.seed_rng(0x1d1e);
        q.set_shuffle(true);
        q.repeat = Repeat::One;
        q.seed_rng(0x1d1e_0001);
        q
    };
    let mut planned = make_base();
    let mut eager = make_base();
    let before = fingerprint(&planned);
    let revision_bumps = planned.revision_bumps;
    let appended = vec![song("new-0"), song("new-1"), song("new-2"), song("new-3")];

    let (plan, outcome) = planned.prepare_idle_enqueue(appended.clone());

    assert_eq!(fingerprint(&planned), before);
    assert_eq!(planned.revision_bumps, revision_bumps);
    assert_eq!(outcome.requested(), appended.len());
    assert_eq!(outcome.added(), appended.len());
    assert_eq!(outcome.selected_cursor(), Some(5));
    assert_eq!(plan.cursor_pos(), 5);

    assert_eq!(eager.extend(appended), 4);
    eager.goto(5);
    planned.commit_mutation(plan);

    assert_queue_state_eq(&planned, &eager);
    assert_eq!(planned.revision_bumps, revision_bumps + 1);
    assert_eq!(
        planned.current().unwrap().video_id,
        eager.current().unwrap().video_id
    );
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
fn single_track_repeat_all_replays() {
    let mut q = Queue::default();
    q.set(songs(1), 0);
    q.repeat = Repeat::All;
    assert_eq!(q.next(true).unwrap().video_id, "0");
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
fn peek_next_does_not_move_cursor() {
    let mut q = Queue::default();
    q.set(songs(3), 0);
    assert_eq!(q.peek_next().unwrap().video_id, "1");
    assert_eq!(id(&q), "0"); // cursor unchanged
    // At the end, repeat-off yields nothing; repeat-all wraps.
    q.set(songs(3), 2);
    assert!(q.peek_next().is_none());
    q.repeat = Repeat::All;
    assert_eq!(q.peek_next().unwrap().video_id, "0");
}

#[test]
fn set_truncates_to_cap() {
    let mut q = Queue::default();
    q.set(songs(MAX_QUEUE_LEN + 50), 0);
    assert_eq!(q.len(), MAX_QUEUE_LEN);
}

#[test]
fn restore_snapshot_enforces_the_cap() {
    // A corrupt/tampered session snapshot with more than MAX_QUEUE_LEN songs must be trimmed on
    // restore, matching the cap every other mutation applies (set/extend/insert) — so a
    // hostile session cache can't inject an unbounded queue.
    let over = MAX_QUEUE_LEN + 50;
    let snapshot = QueueSnapshot {
        songs: songs(over),
        order: (0..over).collect(),
        cursor: over - 1,
        shuffle: false,
        repeat: Repeat::Off,
    };
    let mut q = Queue::default();
    q.restore_snapshot(snapshot);
    assert_eq!(
        q.len(),
        MAX_QUEUE_LEN,
        "restore must enforce the MAX_QUEUE_LEN cap"
    );
    // A clean play order was rebuilt for the trimmed songs; the cursor stays in-bounds.
    assert!(q.current().is_some());
}

#[test]
fn remaining_counts_tracks_after_cursor() {
    let mut q = Queue::default();
    assert_eq!(q.remaining(), 0); // empty
    q.set(songs(5), 0);
    assert_eq!(q.remaining(), 4);
    q.next(false);
    assert_eq!(q.remaining(), 3);
    q.set(songs(5), 4); // cursor at the end
    assert_eq!(q.remaining(), 0);
}

#[test]
fn extend_appends_and_reports_actual_count() {
    let mut q = Queue::default();
    q.set(songs(3), 0);
    let added = q.extend(songs(2));
    assert_eq!(added, 2);
    assert_eq!(q.len(), 5);
    // The appended tracks are reachable in play order after the originals.
    assert_eq!(q.remaining(), 4);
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
fn extend_into_empty_makes_first_track_current() {
    let mut q = Queue::default();
    assert_eq!(q.extend(songs(3)), 3);
    assert_eq!(id(&q), "0");
    assert_eq!(q.position(), (1, 3));
}

#[test]
fn upcoming_lists_tracks_after_cursor() {
    let mut q = Queue::default();
    assert!(q.upcoming(5).is_empty()); // empty
    q.set(songs(5), 1); // current = id1
    let up: Vec<&str> = q.upcoming(2).iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(up, vec!["2", "3"]);
    assert_eq!(q.upcoming(99).len(), 3); // capped by what's left, not n
}

#[test]
fn ordered_lists_the_play_sequence() {
    let mut q = Queue::default();
    assert!(q.ordered().is_empty());
    q.set(songs(3), 0);
    let ids: Vec<&str> = q.ordered().iter().map(|s| s.video_id.as_str()).collect();
    assert_eq!(ids, vec!["0", "1", "2"]);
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
fn remove_before_cursor_keeps_current() {
    let mut q = Queue::default();
    q.set(songs(5), 2); // current = "2"
    assert_eq!(q.remove_at(0), Some(false)); // removed "0", not the current track
    assert_eq!(id(&q), "2");
    assert_eq!(q.position(), (2, 4)); // now 2nd of 4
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
fn remove_after_cursor_keeps_current() {
    let mut q = Queue::default();
    q.set(songs(5), 2);
    assert_eq!(q.remove_at(4), Some(false));
    assert_eq!(id(&q), "2");
    assert_eq!(q.len(), 4);
}

#[test]
fn remove_last_remaining_track_empties_the_queue() {
    let mut q = Queue::default();
    q.set(songs(1), 0);
    assert_eq!(q.remove_at(0), Some(true));
    assert!(q.is_empty());
    assert!(q.current().is_none());
}

#[test]
fn remove_out_of_range_is_none() {
    let mut q = Queue::default();
    q.set(songs(2), 0);
    assert_eq!(q.remove_at(5), None);
    assert_eq!(q.len(), 2);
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
fn extend_under_shuffle_stays_a_permutation() {
    let mut q = Queue::default();
    q.set(songs(4), 0);
    q.rng = fastrand::Rng::with_seed(42);
    q.toggle_shuffle();
    q.extend(songs(3));
    assert_eq!(q.len(), 7);
    let mut seen = q.order.clone();
    seen.sort_unstable();
    assert_eq!(seen, (0..7).collect::<Vec<_>>());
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
fn insert_next_many_into_empty_makes_first_track_current() {
    let mut q = Queue::default();
    let added = q.insert_next_many(vec![song("solo")]);
    assert_eq!(added, 1);
    assert_eq!(id(&q), "solo");
    assert_eq!(q.position(), (1, 1));
}

#[test]
fn insert_next_many_under_shuffle_stays_a_permutation_and_next() {
    let mut q = Queue::default();
    q.set(songs(5), 2);
    q.rng = fastrand::Rng::with_seed(99);
    q.toggle_shuffle();
    let current = id(&q).to_owned();
    let at = q.cursor_pos();
    q.insert_next_many(vec![song("z")]);
    assert_eq!(id(&q), current);
    assert_eq!(q.ordered()[at + 1].video_id, "z");
    let mut seen = q.order.clone();
    seen.sort_unstable();
    assert_eq!(seen, (0..6).collect::<Vec<_>>());
    assert!(q.order.iter().all(|&i| i < q.songs.len()));
}

#[test]
fn play_now_into_empty_queue_makes_the_track_current() {
    let mut q = Queue::default();
    assert!(q.play_now(song("solo")));
    assert_eq!(id(&q), "solo");
    assert_eq!(q.position(), (1, 1));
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
fn play_now_preserves_the_existing_queue() {
    let mut q = Queue::default();
    q.set(songs(3), 0);
    q.play_now(song("x"));
    // Every original track is still present; only one was added.
    assert_eq!(q.len(), 4);
    for orig in ["0", "1", "2"] {
        assert!(q.video_ids().any(|v| v == orig), "kept {orig}");
    }
}

#[test]
fn play_now_respects_the_cap() {
    let mut q = Queue::default();
    q.set(songs(MAX_QUEUE_LEN), 0);
    assert!(!q.play_now(song("overflow"))); // full → rejected
    assert_eq!(q.len(), MAX_QUEUE_LEN);
}

#[test]
fn play_now_under_shuffle_stays_a_permutation_and_is_current() {
    let mut q = Queue::default();
    q.set(songs(5), 2);
    q.rng = fastrand::Rng::with_seed(99);
    q.toggle_shuffle();
    assert!(q.play_now(song("z")));
    assert_eq!(id(&q), "z");
    let mut seen = q.order.clone();
    seen.sort_unstable();
    assert_eq!(seen, (0..6).collect::<Vec<_>>());
    assert!(q.order.iter().all(|&i| i < q.songs.len()));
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
fn rev_is_owner_global_so_queue_swaps_never_collide() {
    // The radio-mode scenario: stash queue A, live on queue B,
    // mutate both the same number of times, swap back. A per-queue counter would
    // repeat an already-seen rev; the process-global source cannot.
    let mut seen = std::collections::HashSet::new();

    let mut q = Queue::default();
    q.set(songs(3), 0);
    assert!(seen.insert(q.rev()), "fresh rev per mutation");
    let stash_a = q.snapshot();

    // Swap to queue B and mutate it.
    q.restore_snapshot(QueueSnapshot::default());
    assert!(seen.insert(q.rev()), "swap to B is observable");
    q.set(songs(2), 0);
    assert!(seen.insert(q.rev()));

    // Swap back to A: contents equal the stash, but the rev must be brand new —
    // an observer comparing revs sees the swap even though A itself never changed.
    q.restore_snapshot(stash_a);
    assert!(seen.insert(q.rev()), "swap back to A must mint a fresh rev");

    // And two live queues never share a rev.
    let other = Queue::default();
    assert!(seen.insert(other.rev()), "revs are process-global");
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
