use std::time::{Duration, Instant};

pub struct StartupTrace {
    enabled: bool,
    start: Instant,
    events: Vec<(&'static str, Duration)>,
    flushed: usize,
    logging_ready: bool,
}

impl StartupTrace {
    pub fn from_env() -> Self {
        Self {
            enabled: std::env::var_os("ROSSIGNOL_STARTUP_TRACE").is_some(),
            start: Instant::now(),
            events: Vec::new(),
            flushed: 0,
            logging_ready: false,
        }
    }

    pub fn mark(&mut self, label: &'static str) {
        if !self.enabled {
            return;
        }
        self.events.push((label, self.start.elapsed()));
        self.flush();
    }

    pub(crate) fn enable_logging(&mut self) {
        self.logging_ready = true;
        self.flush();
    }

    fn flush(&mut self) {
        if !self.enabled || !self.logging_ready {
            return;
        }
        for (label, elapsed) in &self.events[self.flushed..] {
            tracing::info!(
                target: "rossignol::startup",
                label,
                elapsed_ms = elapsed.as_secs_f64() * 1000.0,
                "startup"
            );
        }
        self.flushed = self.events.len();
    }
}

#[cfg(test)]
mod tests;
