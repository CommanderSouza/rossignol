
use super::*;
use std::io::Write;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

struct StalledWriter {
    entered: mpsc::SyncSender<()>,
    released: Arc<(Mutex<bool>, Condvar)>,
}

impl Write for StalledWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = self.entered.try_send(());
        let (lock, ready) = &*self.released;
        let mut released = lock.lock().unwrap();
        while !*released {
            released = ready.wait(released).unwrap();
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn stalled_writer_drops_after_bounded_queue_without_blocking_producer() {
    let (entered_tx, entered_rx) = mpsc::sync_channel(1);
    let released = Arc::new((Mutex::new(false), Condvar::new()));
    let (mut writer, guard) = non_blocking_writer(StalledWriter {
        entered: entered_tx,
        released: Arc::clone(&released),
    });
    let dropped = writer.error_counter();

    // Let the worker consume one line and stall inside the sink. The producer can then fill
    // the exact bounded channel and cross the limit without ever waiting on that sink.
    writer.write_all(b"worker-stalls-here\n").unwrap();
    entered_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("logging worker entered the stalled sink");
    for _ in 0..=BUFFERED_LINES_LIMIT {
        writer.write_all(b"queued\n").unwrap();
    }
    assert_eq!(dropped.dropped_lines(), 1);

    let (lock, ready) = &*released;
    *lock.lock().unwrap() = true;
    ready.notify_all();
    drop(guard);
}
