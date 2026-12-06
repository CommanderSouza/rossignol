use rossignol::{
    cli_capability::{OneShotCommand, collect_lossy_cli_args, interactive_persistence_capability},
    doctor, instance, local, persist, player,
    terminal_runtime::{self, StartupTrace},
    tools, tui, zoom,
};

use anyhow::{Context, Result};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The owner loop already gives tracked blocking work 3.5 seconds to finish. This small outer
/// grace only prevents a timed-out `spawn_blocking` closure from making `Runtime::drop` wait
/// without a bound; normal shutdown should have no work left by the time it starts.
const RUNTIME_SHUTDOWN_GRACE: Duration = Duration::from_millis(500);

fn merge_terminal_restore(
    runtime_result: Result<()>,
    restore_result: std::io::Result<()>,
) -> Result<()> {
    match (runtime_result, restore_result) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(runtime_error), Ok(())) => Err(runtime_error),
        (Ok(()), Err(restore_error)) => Err(restore_error.into()),
        (Err(runtime_error), Err(restore_error)) => Err(runtime_error.context(format!(
            "bounded terminal restore also failed: {restore_error}"
        ))),
    }
}

fn initialize_cli_persistence(command: OneShotCommand, args: &[String]) -> bool {
    let capability = command.persistence_capability(args);
    if !capability.requires_persistence() {
        return true;
    }
    let initialized = if capability.allows_writes() {
        persist::initialize_persistence_writer(false)
    } else {
        persist::initialize_persistence_reader()
    };
    match initialized {
        Ok(_) => {
            if capability.allows_writes()
                && let Err(error) = persist::preflight_all_startup_stores()
            {
                eprintln!("rossignol {}: {error}", command.label());
                return false;
            }
            true
        }
        Err(error) => {
            eprintln!("rossignol {}: {error}", command.label());
            false
        }
    }
}

fn initialize_interactive_persistence(
    read_only: bool,
) -> std::io::Result<persist::PersistenceAccess> {
    let capability = interactive_persistence_capability(read_only);
    debug_assert!(capability.requires_persistence());
    if capability.allows_writes() {
        persist::initialize_persistence_writer(false)
    } else {
        // `--new-instance` (and the chooser's read-only path) is an explicit observational
        // secondary, even when no primary happens to be alive. Never opportunistically promote
        // it to the shared-root writer: doing so makes the same command mutate or migrate
        // state depending on startup timing.
        persist::initialize_persistence_reader()
    }
}

mod data_cli;

fn main() -> Result<()> {
    run()
}

fn run() -> Result<()> {
    // The private mpv guardian must run before process identity, persistence, a Tokio runtime,
    // or terminal setup. Its only authority comes from the one-shot protocol on inherited
    // stdio; it is intentionally absent from help and is never a user-facing subcommand.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("__mpv-guardian")) {
        std::process::exit(player::guardian::run_cli());
    }

    // `rossignol --new-instance` deliberately launches a second, independent player even when one
    // is already running (bypassing the single-instance guard); threaded into `async_main`.
    let mut new_instance = false;
    let mut files: Vec<PathBuf> = Vec::new();
    if let Some(arg) = std::env::args_os().nth(1) {
        match arg.to_string_lossy().as_ref() {
            "--version" | "-V" => {
                let (bin, version) = ("rossignol", env!("CARGO_PKG_VERSION"));
                println!("{bin} {version}");
                return Ok(());
            }
            "--help" | "-h" => {
                let (bin, version) = ("rossignol", env!("CARGO_PKG_VERSION"));
                println!("{bin} {version}");
                println!();
                println!("Usage: {bin} [OPTIONS] [--] [AUDIO_FILE|FOLDER ...]");
                println!("       {bin} data <cmd>       Export portable personal data");
                println!("       {bin} doctor [-v]      Check your environment and exit");
                println!("       {bin} doctor audio [-v]");
                println!("       {bin} doctor privacy [--cleanup]");
                println!("       {bin} doctor terminal --json");
                println!("                             Report terminal capability hints");
                println!(
                    "       {bin} tools <cmd>      Manage the app-managed yt-dlp (status, update)"
                );
                println!();
                println!("Play YouTube Music, internet radio, and local audio.");
                println!();
                println!("Options:");
                println!(
                    "      --new-instance       Start a second player even if one is already running"
                );
                println!("  -V, --version            Print version and exit");
                println!("  -h, --help               Print this help and exit");
                return Ok(());
            }
            // Portable settings/library export and import. This one-shot path never initializes
            // the TUI.
            "data" => {
                let rest = collect_lossy_cli_args(std::env::args_os().skip(2));
                std::process::exit(data_cli::run(&rest));
            }
            "--new-instance" => {
                new_instance = true;
                let mut remaining = std::env::args_os().skip(2).peekable();
                if remaining.peek().is_some_and(|option| option == "--") {
                    remaining.next();
                }
                files.extend(remaining.map(PathBuf::from));
            }
            // One-shot environment diagnostic; never touches the terminal. Exits with its
            // own status code (non-zero if a required tool or directory is unusable).
            "doctor" => {
                let rest = collect_lossy_cli_args(std::env::args_os().skip(2));
                if !initialize_cli_persistence(OneShotCommand::Doctor, &rest) {
                    std::process::exit(1);
                }
                std::process::exit(doctor::run_with_args(&rest));
            }
            // Managed yt-dlp maintenance (status / forced update) - same one-shot,
            // no-terminal shape as `doctor`.
            "tools" => {
                let rest = collect_lossy_cli_args(std::env::args_os().skip(2));
                if !initialize_cli_persistence(OneShotCommand::Tools, &rest) {
                    std::process::exit(1);
                }
                std::process::exit(tools::cli::run(&rest));
            }
            "--" => files.extend(std::env::args_os().skip(2).map(PathBuf::from)),
            option if option.starts_with('-') => anyhow::bail!("Unknown option: {option}"),
            _ => files.extend(std::env::args_os().skip(1).map(PathBuf::from)),
        }
    }
    let mut startup = StartupTrace::from_env();
    startup.mark("args_parsed");

    // Custom runtime: 2 workers + 512 KB stacks keeps stack RSS ~1.5 MB (vs ~4.5 MB
    // at the 2 MB default). The render loop runs on the main task; actors run on the
    // worker threads so a blocked IPC read never stalls rendering.
    // Debug builds get the tokio default instead: the unoptimized poll frames of the
    // anonymous yt-dlp search chain overflow 512 KiB and abort the worker (SIGABRT),
    // while optimized frames fit comfortably.
    let worker_stack = if cfg!(debug_assertions) {
        2 * 1024 * 1024
    } else {
        512 * 1024
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(worker_stack)
        .enable_all()
        .build()?;
    startup.mark("runtime_built");
    let result = rt.block_on(async_main(new_instance, startup, files));
    rt.shutdown_timeout(RUNTIME_SHUTDOWN_GRACE);
    result
}

/// A second launch: queue its files in the running player, or say that one is running.
async fn hand_off_to_running_player(files: Vec<PathBuf>) -> Result<()> {
    if files.is_empty() {
        eprintln!(
            "rossignol is already running.\n  Start a second, read-only player with `rossignol --new-instance`."
        );
        return Ok(());
    }
    let files = local::inputs::canonicalize_inputs(files)?;
    instance::hand_off(&files)
        .await
        .context("Could not hand the files to the running player")
}

async fn async_main(
    new_instance: bool,
    mut startup: StartupTrace,
    files: Vec<PathBuf>,
) -> Result<()> {
    // Register termination streams before any pre-TUI chooser or capability probe can enter raw
    // mode. Main retains this same owner through final terminal restoration so a first signal
    // cannot be forgotten by re-registering or by stopping escalation early in teardown.
    let terminal_signals = terminal_runtime::InteractiveSignals::install()?;

    // Single-instance guard. Done BEFORE the terminal is touched so a second launch prints on
    // a clean screen and, critically, before any config loader can migrate or repair state.
    // `--new-instance` skips the guard and runs as a read-only observer beside the player.
    let socket = match instance::claim(new_instance).await {
        instance::Claim::AlreadyRunning => {
            let outcome = hand_off_to_running_player(files).await;
            terminal_signals.shutdown().await;
            return outcome;
        }
        instance::Claim::Primary(socket) => Some(socket),
        instance::Claim::Unavailable => None,
    };
    if terminal_signals.shutdown_requested() {
        terminal_signals.shutdown().await;
        return Ok(());
    }
    let songs = if files.is_empty() {
        Vec::new()
    } else {
        tokio::task::spawn_blocking(move || local::inputs::read_inputs(files)).await??
    };
    startup.mark("instance_claimed");

    // The primary owner must hold one process-wide writer lease before Config::load can migrate
    // anything. A deliberate secondary player remains available, but only as strict read-only;
    // normal owners and mutating CLI paths fail rather than accepting state a newer epoch discards.
    let persistence_access = initialize_interactive_persistence(new_instance)?;
    let (cfg, persistent_state) = persist::load_verified_startup_state()?;
    startup.mark("config_loaded");
    let mouse = cfg.effective_mouse();
    terminal_signals.set_mouse(mouse);
    if terminal_signals.shutdown_requested() {
        terminal_signals.shutdown().await;
        return Ok(());
    }
    // Validate stdin/stdout identity before a probe can raw-mode one TTY and write queries to
    // another. This is read-only and opens no shared/blocking descriptor.
    tui::preflight_interactive_terminal()?;
    // Probe the terminal for its graphics protocol + font size, and do it BEFORE `tui::init`
    // so the 1x1 probe image and its cursor-position reports never land on the app's alternate
    // screen. The probe is fully synchronous (see `ratatui_image::picker`): it raw-modes the
    // tty, queries, and restores the previous mode before returning. The whole synchronous
    // transaction runs on a bounded worker; timeout/shutdown restores the pre-probe termios and
    // fails startup instead of letting `tui::init` race a detached raw-mode owner. Ordinary
    // unsupported/absent capabilities still fall back to halfblocks.
    //
    // Unconditional (not gated on `album_art`): the About card's embedded icon needs the
    // detected protocol to render at full resolution even when album art is off, and the probe
    // can't be deferred to when About opens (mid-run it would fight the event loop for the
    // terminal's query replies). Album art itself stays independently gated on
    // `effective_album_art()` - see `App::art_active` / `App::artwork_source` - so a present
    // picker never turns the feature on; it only means "a protocol is known." Repeat probes on
    // terminals without native graphics are cheap: `build_art_picker` short-circuits via the
    // 24h halfblocks cache.
    let terminal_negotiation_deadline = Instant::now() + terminal_runtime::STARTUP_OUTPUT_TIMEOUT;
    let art_picker = match terminal_runtime::build_art_picker_with_access_until_bounded(
        &persistence_access,
        terminal_negotiation_deadline,
        terminal_signals.shutdown_latch(),
        terminal_signals.query_cancellation(),
    )
    .await
    {
        Ok(picker) => Some(picker),
        Err(_) if terminal_signals.shutdown_requested() => {
            terminal_signals.shutdown().await;
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    startup.mark("art_picker_ready");
    if terminal_signals.shutdown_requested() {
        terminal_signals.shutdown().await;
        return Ok(());
    }
    // The player runs at the terminal's normal cell size.
    let zoom = zoom::ZoomHandle::default();
    let (mut terminal, keyboard_input_mode) =
        match tui::init_until(mouse, zoom.clone(), terminal_negotiation_deadline) {
            Ok(initialized) => initialized,
            Err(_) if terminal_signals.shutdown_requested() => {
                terminal_signals.shutdown().await;
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
    startup.mark("terminal_ready");
    zoom.set_mode(zoom::ZoomMode::None);
    if terminal_signals.shutdown_requested() {
        drop(terminal);
        let restored = tui::restore(mouse);
        terminal_signals.shutdown().await;
        return restored.map_err(Into::into);
    }
    let runtime_shutdown = terminal_signals.shutdown_latch();
    let result = terminal_runtime::run(
        &mut terminal,
        terminal_runtime::TerminalStartupState::new(
            cfg,
            persistent_state,
            persistence_access,
            keyboard_input_mode,
            runtime_shutdown,
        )
        .with_files(songs),
        art_picker,
        socket,
        startup,
        zoom,
    )
    .await;
    // Successful draws flush at ratatui's normal frame boundary. AppTerminal arms its per-instance
    // drop fence here, so any failed-frame remainder and Ratatui's destructor-time cursor write are
    // discarded before the bounded restore becomes the sole physical terminal-output owner.
    drop(terminal);
    let restored = tui::restore(mouse);
    terminal_signals.shutdown().await;
    merge_terminal_restore(result, restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rossignol::cli_capability::CliPersistenceCapability;

    #[test]
    fn explicit_new_instance_is_always_an_observational_reader() {
        assert_eq!(
            interactive_persistence_capability(true),
            CliPersistenceCapability::ReadOnly
        );
    }

    #[test]
    fn ordinary_interactive_owner_requests_the_writer_capability() {
        assert_eq!(
            interactive_persistence_capability(false),
            CliPersistenceCapability::Writer
        );
    }

    #[test]
    fn terminal_restore_failure_is_returned_without_hiding_a_runtime_failure() {
        let restore_only = merge_terminal_restore(
            Ok(()),
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "normal terminal restore timed out at leave-alt",
            )),
        )
        .unwrap_err();
        assert!(restore_only.to_string().contains("leave-alt"));

        let combined = merge_terminal_restore(
            Err(anyhow::anyhow!("primary terminal liveness failure")),
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "restore phase timed out",
            )),
        )
        .unwrap_err();
        assert_eq!(
            combined.to_string(),
            "bounded terminal restore also failed: restore phase timed out"
        );
        assert!(format!("{combined:#}").contains("primary terminal liveness failure"));
    }
}
