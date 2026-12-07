use std::collections::VecDeque;

use super::teardown::{OwnerTeardown, complete_owner_teardown};
use super::*;

#[derive(Default)]
struct RecordingTeardown {
    steps: Vec<&'static str>,
    background_outcomes: VecDeque<runtime::BackgroundShutdown>,
    terminal_background_error: Option<std::io::Error>,
}

impl OwnerTeardown for RecordingTeardown {
    fn retire_player(&mut self) {
        self.steps.push("player");
    }

    fn deactivate_media(&mut self) {
        self.steps.push("media");
    }

    fn close_ingress(&mut self) {
        self.steps.push("ingress");
    }

    async fn drain_owner_ingress(&mut self) {
        self.steps.push("ingress_drain");
    }

    async fn reap_player_startup(&mut self) {
        self.steps.push("startup");
    }

    async fn shutdown_terminal_background(&mut self) -> Option<std::io::Error> {
        self.steps.push("terminal_background");
        self.terminal_background_error.take()
    }

    async fn shutdown_resolver(&mut self) {
        self.steps.push("resolver");
    }

    async fn shutdown_runtime_background(&mut self) -> runtime::BackgroundShutdown {
        self.steps.push("runtime_background");
        self.background_outcomes
            .pop_front()
            .unwrap_or(runtime::BackgroundShutdown::Drained)
    }

    async fn shutdown_downloads(&mut self) {
        self.steps.push("downloads");
    }

    async fn finalize_runtime_background(&mut self) {
        self.steps.push("runtime_finalize");
    }

    async fn flush_persistence(&mut self) -> Result<()> {
        self.steps.push("persistence");
        Ok(())
    }
}

#[tokio::test]
async fn owner_draw_error_runs_the_full_barrier_before_returning_the_original_error() {
    let mut owner_error = None;
    let injected = std::io::Error::new(
        std::io::ErrorKind::BrokenPipe,
        "injected owner-loop draw failure",
    );

    assert!(capture_owner_io_result(Err::<bool, _>(injected), &mut owner_error).is_none());
    let mut teardown = RecordingTeardown::default();
    let returned = complete_owner_teardown(&mut teardown, owner_error)
        .await
        .expect_err("injected owner-loop error must be returned after teardown");

    assert_eq!(
        teardown.steps,
        [
            "player",
            "media",
            "ingress",
            "ingress_drain",
            "startup",
            "terminal_background",
            "resolver",
            "runtime_background",
            "downloads",
            "runtime_finalize",
            "persistence",
        ]
    );
    let returned_io = returned
        .downcast_ref::<std::io::Error>()
        .expect("the original I/O error type is preserved");
    assert_eq!(returned_io.kind(), std::io::ErrorKind::BrokenPipe);
    assert_eq!(returned_io.to_string(), "injected owner-loop draw failure");
}

#[tokio::test]
async fn background_timeout_is_reaped_again_before_persistence_flush() {
    let first = runtime::BackgroundShutdown::TimedOut {
        blocking_remaining: 1,
    };
    let mut teardown = RecordingTeardown {
        background_outcomes: VecDeque::from([first, runtime::BackgroundShutdown::Drained]),
        ..Default::default()
    };

    complete_owner_teardown(&mut teardown, None)
        .await
        .expect("the second wait drained the tracked blocking job");

    assert_eq!(
        teardown.steps,
        [
            "player",
            "media",
            "ingress",
            "ingress_drain",
            "startup",
            "terminal_background",
            "resolver",
            "runtime_background",
            "downloads",
            "runtime_background",
            "runtime_finalize",
            "persistence",
        ]
    );
}
