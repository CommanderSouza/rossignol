
use std::time::{Duration, Instant};

use super::*;

#[test]
fn status_tick_deadline_parks_when_idle_and_picks_earliest_deadline() {
    let t0 = Instant::now();
    let mut app = App::new(100);
    assert_eq!(app.status_tick_deadline_at(t0), None);

    app.status.set_at = Some(t0);
    assert_eq!(
        app.status_tick_deadline_at(t0),
        Some(t0 + STATUS_TTL + Duration::from_millis(1))
    );

    let earlier_osd = t0 + Duration::from_secs(1);
    app.lyrics.delay_osd_until = Some(earlier_osd);
    assert_eq!(
        app.status_tick_deadline_at(t0),
        Some(earlier_osd + Duration::from_millis(1))
    );

    app.status.set_at = None;
    app.lyrics.delay_osd_until = None;
    assert_eq!(app.status_tick_deadline_at(t0), None);
}
