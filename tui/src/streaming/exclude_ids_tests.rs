
use super::*;
use crate::library::Library;
use crate::queue::Queue;
use std::collections::VecDeque;

fn song(id: &str) -> Song {
    Song::remote(id, format!("t-{id}"), "artist", "3:00")
}

#[test]
fn exclude_ids_covers_queue_seed_and_recent_history() {
    let mut queue = Queue::default();
    queue.set(vec![song("q1"), song("q2")], 0);
    let library = Library {
        favorites: vec![song("fav")],
        history: VecDeque::from(vec![song("h1"), song("h2")]),
        ..Library::default()
    };
    let ids = exclude_ids(&StreamingConfig::default(), &queue, &library, "seed");
    for expected in ["q1", "q2", "seed", "h1", "h2"] {
        assert!(
            ids.iter().any(|i| i == expected),
            "missing {expected}: {ids:?}"
        );
    }
    // The returned set is deduplicated.
    let mut unique = ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "ids must be unique");
}
