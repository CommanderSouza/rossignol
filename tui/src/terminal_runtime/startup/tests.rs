
use super::*;

#[test]
fn startup_trace_buffers_until_logging_is_ready() {
    let mut disabled = StartupTrace {
        enabled: false,
        start: Instant::now(),
        events: Vec::new(),
        flushed: 0,
        logging_ready: false,
    };
    disabled.mark("ignored");
    assert!(disabled.events.is_empty());
    assert_eq!(disabled.flushed, 0);

    let mut enabled = StartupTrace {
        enabled: true,
        start: Instant::now(),
        events: Vec::new(),
        flushed: 0,
        logging_ready: false,
    };
    enabled.mark("config_loaded");
    enabled.mark("runtime_built");
    assert_eq!(enabled.events.len(), 2);
    assert_eq!(enabled.flushed, 0, "not flushed before logging is ready");

    enabled.enable_logging();
    assert_eq!(enabled.flushed, 2);
    enabled.mark("first_draw");
    assert_eq!(enabled.flushed, 3);
}
