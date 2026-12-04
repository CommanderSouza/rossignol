use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ratatui_image::thread::ResizeRequest;
use tokio::time::MissedTickBehavior;

use crate::app::{self, App, Cmd, Msg};
use crate::runtime::RuntimeEvent;
use crate::{
    ai, api, artwork, deps, download, event, library, logging, lyrics, media, notify, persist,
    player, remote, resolver, runtime, scrobble, tools, tui, zoom,
};

use super::art::log_art_picker;
use super::persistence_shutdown::flush_owner_persistence;
use super::persistent_startup::{PersistentStartupState, TerminalStartupState};
use super::startup::StartupTrace;

mod buffered_events;
mod perf_stats;
mod player_startup;
mod recorder_status;
mod runtime_paths;
mod teardown;
#[cfg(test)]
mod teardown_tests;
mod terminal_events;
mod terminal_output;
use buffered_events::BufferedWorkerEvents;
use perf_stats::PerfStats;
use player_startup::spawn_audio_player;
#[cfg(test)]
use player_startup::spawn_player_startup;
use recorder_status::recorder_capacity_blocked_status;
use runtime_paths::{TerminalRuntimePaths, resolve as terminal_runtime_paths};
use teardown::{LiveOwnerTeardown, complete_owner_teardown};
use terminal_events::TerminalEventWorker;
#[cfg(test)]
use terminal_output::finish_draw_cycle;
use terminal_output::{draw_app_frame, draw_full_app_frame};

/// The animation tick period for a given frame rate. `fps` is expected pre-clamped (via
/// [`crate::config::AnimationsConfig::effective_fps`]); the `.max(1)` is a divide-by-zero guard only.
fn anim_tick_period(fps: u16) -> Duration {
    Duration::from_millis((1000 / u64::from(fps.max(1))).max(1))
}

/// Build the animation tick for `fps`. The first tick is scheduled one full period out (via
/// `interval_at`) instead of firing immediately, so rebuilding the interval when the rate changes
/// in Settings doesn't emit a spurious extra frame on the very next loop iteration. `Skip` drops
/// missed frames so a busy moment can't back up a redraw backlog.
fn anim_interval(fps: u16) -> tokio::time::Interval {
    let period = anim_tick_period(fps);
    anim_interval_at(tokio::time::Instant::now() + period, fps)
}

fn anim_interval_at(first_tick: tokio::time::Instant, fps: u16) -> tokio::time::Interval {
    let mut tick = tokio::time::interval_at(first_tick, anim_tick_period(fps));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    tick
}

fn owner_exit_requested(app: &App, shutdown: &player::lifetime::ShutdownLatch) -> bool {
    app.should_quit || shutdown.is_triggered()
}

/// The walkthrough changes persisted config on every transition, so a writer lease alone is not
/// sufficient: platforms without a resolvable config destination must keep it dormant too.
#[cfg(test)]
fn beginner_profile_persistable(
    persistence_read_only: bool,
    config_destination_available: bool,
) -> bool {
    !persistence_read_only && config_destination_available
}

/// Rebuild the long-lived interval only when the configured logical FPS changes. Animation
/// activation and draw-cadence changes deliberately do not call this path, preserving the
/// existing timer grid and reducer draw credit across a guarded (inactive) period.
fn sync_animation_interval(
    app: &mut App,
    anim_fps: &mut u16,
    anim_tick: &mut tokio::time::Interval,
) -> bool {
    let new_fps = app.animation_tick_fps();
    if new_fps == *anim_fps {
        return false;
    }
    *anim_fps = new_fps;
    app.reset_animation_cadence();
    *anim_tick = anim_interval(new_fps);
    true
}

const IME_SCRUB_PERIOD: Duration = Duration::from_millis(80);

/// Low-rate repaint clock for terminal-owned IME preedit text. The select branch is guarded
/// while an application text field is active and parks entirely once the event-armed burst
/// ([`app::IME_SCRUB_BURST_TICKS`] × 80 ms) runs out: preedit ghosts are created by terminal
/// activity, and every received terminal event re-arms the burst. Accepted trade-off (approved
/// in the CPU-plan UI/UX ledger): a terminal that repaints preedit without emitting any event
/// keeps its ghost until the next event, in exchange for zero periodic wakeups on an idle
/// screen — previously this clock woke the process ~12.5×/s forever.
fn ime_scrub_interval() -> tokio::time::Interval {
    let mut interval = tokio::time::interval(IME_SCRUB_PERIOD);
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    interval
}

/// Cap on immediately-ready local input events drained in a single owner turn before drawing.
/// Keeps key-repeat scrolling, wheel bursts, and pointer drags responsive without starving
/// redraws or worker messages.
const MAX_COALESCED_LOCAL_INPUTS: usize = 16;

fn is_coalesceable_local_msg(msg: &Msg) -> bool {
    match msg {
        Msg::MouseMove { .. } | Msg::MouseDrag { .. } | Msg::MouseScroll { ctrl: false, .. } => {
            true
        }
        Msg::Key(key) => {
            key.modifiers.is_empty()
                && matches!(
                    key.code,
                    crossterm::event::KeyCode::Up
                        | crossterm::event::KeyCode::Down
                        | crossterm::event::KeyCode::PageUp
                        | crossterm::event::KeyCode::PageDown
                )
        }
        _ => false,
    }
}

fn drain_coalesced_local_inputs(
    first: &Msg,
    try_next: &mut impl FnMut() -> Option<crossterm::event::Event>,
    translator: &mut event::Translator,
    scale: (u8, u8),
    app: &mut App,
    deferred_local_msg: &mut Option<Msg>,
) -> Vec<Msg> {
    if !is_coalesceable_local_msg(first) || deferred_local_msg.is_some() {
        return Vec::new();
    }
    let mut batch = Vec::new();
    for _ in 0..MAX_COALESCED_LOCAL_INPUTS {
        let Some(ev) = try_next() else {
            break;
        };
        app.arm_ime_scrub_burst();
        let Some(next_msg) = translator.translate_with_keymap(ev, scale.0, scale.1, &app.keymap)
        else {
            continue;
        };
        if is_coalesceable_local_msg(&next_msg) {
            batch.push(next_msg);
        } else {
            *deferred_local_msg = Some(next_msg);
            break;
        }
    }
    batch
}

/// Take only an immediately-adjacent time/cache pair. Both messages still pass through
/// `App::update` in their original order; sharing the post-update draw/observer work is safe while
/// skipping over any intervening message would not be.
fn take_adjacent_player_progress_pair(
    first: &Msg,
    pending: &mut BufferedWorkerEvents,
    mut player_is_current: impl FnMut(&crate::player::PlayerEvent) -> bool,
) -> Option<Msg> {
    let first_is_time = matches!(first, Msg::Player(app::PlayerMsg::TimePos(_)));
    let first_is_cache = matches!(first, Msg::Player(app::PlayerMsg::CacheTime(_)));
    if !first_is_time && !first_is_cache {
        return None;
    }

    let next = pending.pop_current(&mut player_is_current)?;
    let complementary = match &next {
        RuntimeEvent::Player(event) => {
            matches!(event.unscoped(), crate::player::PlayerEvent::CacheTime(_)) && first_is_time
                || matches!(event.unscoped(), crate::player::PlayerEvent::TimePos(_))
                    && first_is_cache
        }
        RuntimeEvent::App(Msg::Player(app::PlayerMsg::CacheTime(_))) => first_is_time,
        RuntimeEvent::App(Msg::Player(app::PlayerMsg::TimePos(_))) => first_is_cache,
        _ => false,
    };
    if complementary {
        Some(next.into())
    } else {
        pending.push_front(next);
        None
    }
}

/// Post-reducer observer work for one owner-loop turn. Progress is deliberately separate: mpv's
/// high-rate clocks still feed the 1 Hz scrobbler, but elapsed time is not an OS/remote change and
/// must not trigger media fingerprints, `CoreView`, topic hashes, models, or serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ObserverPlan {
    project_state: bool,
    drive_scrobble_heartbeat: bool,
}

impl ObserverPlan {
    const INERT: Self = Self {
        project_state: false,
        drive_scrobble_heartbeat: false,
    };
    const PROGRESS: Self = Self {
        project_state: false,
        drive_scrobble_heartbeat: true,
    };
    const PROJECTED: Self = Self {
        project_state: true,
        drive_scrobble_heartbeat: true,
    };

    fn for_messages(first: &Msg, paired: Option<&Msg>) -> Self {
        let progress = |msg: &Msg| {
            matches!(
                msg,
                Msg::Player(app::PlayerMsg::TimePos(_)) | Msg::Player(app::PlayerMsg::CacheTime(_))
            )
        };
        if progress(first) && paired.is_none_or(progress) {
            Self::PROGRESS
        } else if paired.is_none()
            && matches!(first, Msg::AnimTick | Msg::StatusTick | Msg::LyricsTick)
        {
            Self::INERT
        } else {
            Self::PROJECTED
        }
    }
}

fn ime_scrub_state_requires_full_draw(
    reducer_turn_unrendered: bool,
    dirty: bool,
    clear_before_draw_pending: bool,
    radio_stream_active: bool,
) -> bool {
    reducer_turn_unrendered || dirty || clear_before_draw_pending || radio_stream_active
}

fn ime_scrub_requires_full_draw(app: &App, reducer_turn_unrendered: bool) -> bool {
    // Animation ticks own animation redraw cadence. The IME clock may scrub the current terminal
    // buffer between them, but must not turn its independent 80 ms period into extra full frames.
    ime_scrub_state_requires_full_draw(
        reducer_turn_unrendered,
        app.dirty,
        app.clear_before_draw_pending(),
        // Live-radio rendering reads `cache_time_at.elapsed()` for its stale-edge verdict, even
        // when the stream was started outside dedicated Radio mode.
        app.current_is_radio_stream(),
    ) || !app.ime_scrub_local_projection_fresh()
}

/// Remember reducer turns whose state has not reached a successful full draw yet. Animation ticks
/// are the exception: their draw credit deliberately leaves some ticks unrendered, and `dirty`
/// already sends due ticks through [`draw_full_app_frame`]. Preserve an older pending turn, but do
/// not let a skipped animation tick make the independent IME scrub clock bypass that cadence.
fn arm_unrendered_reducer_turn(reducer_turn_unrendered: &mut bool, msg: &Msg) {
    if !matches!(msg, Msg::AnimTick) {
        *reducer_turn_unrendered = true;
    }
}

#[cfg(windows)]
fn is_transient_terminal_draw_error(error: &std::io::Error) -> bool {
    // Windows Terminal can briefly reject console writes while its taskbar/window state is
    // changing. Treat only these known Win32 console transition errors as recoverable.
    matches!(error.raw_os_error(), Some(6 | 87 | 995))
}

#[cfg(not(windows))]
fn is_transient_terminal_draw_error(_: &std::io::Error) -> bool {
    false
}

/// Preserve the first fatal owner-loop I/O error so resource teardown can run before it is
/// returned to the terminal owner. Callers leave the owner loop immediately on `None`.
fn capture_owner_io_result<T>(
    result: std::io::Result<T>,
    owner_error: &mut Option<anyhow::Error>,
) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            debug_assert!(owner_error.is_none(), "owner loop keeps the first error");
            if owner_error.is_none() {
                *owner_error = Some(error.into());
            }
            None
        }
    }
}

struct TerminalBackgroundTasks {
    terminal_events: TerminalEventWorker,
    art_resize: crate::util::background_task::BackgroundTask,
    ytdlp_maintainer: crate::util::background_task::BackgroundTask,
}

impl TerminalBackgroundTasks {
    async fn shutdown(&mut self) -> Option<std::io::Error> {
        let (terminal_error, _, _) = tokio::join!(
            self.terminal_events.shutdown(),
            self.art_resize.shutdown(),
            self.ytdlp_maintainer.shutdown(),
        );
        terminal_error
    }
}

async fn finish_interrupted_startup(
    app: &App,
    persist: &persist::PersistHandle,
    terminal_error: Option<std::io::Error>,
) -> Result<()> {
    match (terminal_error, flush_owner_persistence(app, persist).await) {
        (None, Ok(())) => Ok(()),
        (None, Err(persistence_error)) => Err(persistence_error),
        (Some(terminal_error), Ok(())) => Err(terminal_error.into()),
        (Some(terminal_error), Err(persistence_error)) => Err(anyhow::Error::from(terminal_error)
            .context(format!(
                "persistence shutdown also failed: {persistence_error:#}"
            ))),
    }
}

pub async fn run(
    terminal: &mut tui::AppTerminal,
    startup_state: TerminalStartupState,
    art_picker: Option<ratatui_image::picker::Picker>,
    remote: Option<remote::RemoteServer>,
    mut startup: StartupTrace,
    zoom: zoom::ZoomHandle,
) -> Result<()> {
    let TerminalStartupState {
        config: mut cfg,
        persistent,
        persistence_access,
        keyboard_input_mode,
        shutdown,
        files,
    } = startup_state;
    cfg.beginner_mode = false;
    if shutdown.is_triggered() {
        return Ok(());
    }
    let persistence_read_only = persistence_access.is_read_only();
    // Resolve every runtime store through the same override-aware roots covered by the writer
    // lease. Observational (`--new-instance`) owners retain read access but receive no mutation
    // destinations at all.
    let TerminalRuntimePaths {
        data_dir,
        writable_data_dir: player_registry_dir,
        writable_cache_dir,
        recorder_temp_dir,
    } = terminal_runtime_paths(persistence_read_only);
    let _log_guard = writable_cache_dir.as_deref().and_then(|dir| {
        std::fs::create_dir_all(dir).ok()?;
        logging::init(dir)
    });
    startup.mark("logging_init_called");
    startup.enable_logging();
    if let Some(dir) = &player_registry_dir {
        let _ = std::fs::create_dir_all(dir);
        // Reap any mpv leaked by a prior run that died uncatchably (SIGKILL/power loss).
        player::lifetime::reap_orphans(dir);
    }
    startup.mark("dirs_ready");

    // Detect the terminal's desktop-notification support once (env-only). Used by the
    // `Cmd::DesktopNotify` arm in the loop below to pick OSC vs. the native fallback.
    let notifier = notify::Notifier::detect();

    // Wrap the terminal-restoring panic hook so a panic also kills mpv (matters under
    // `panic = "abort"`, where Drop never runs). Install after `tui::init`.
    player::lifetime::install_panic_hook();
    // Config is loaded in `async_main` (so mouse capture can reflect it) and passed in.
    let cookie = cfg.effective_cookie();
    // Only hand mpv/yt-dlp a cookies file that actually exists: a configured/default
    // path that has not been exported yet would make yt-dlp error and break anonymous
    // playback.
    let (cookies_file, cookies_warning) =
        cfg.cookies_file_for_external_tools_with_warning(data_dir.as_deref());
    let player_runtime = cfg.player_runtime(cookies_file.clone());
    let download_runtime = cfg.download_runtime(cookies_file.clone());
    let ai_runtime = cfg.ai_runtime();
    startup.mark("cookies_resolved");

    let mut app = App::new(player_runtime.volume);
    app.terminal_keyboard_mode = keyboard_input_mode;
    if player_runtime.cookies_file.is_some() {
        app.arm_cookie_check();
    }
    if let Some(warning) = cookies_warning {
        app.status.text = warning;
    }
    // Radio recorder: point it at its temp dir. The dir wipe (only explicitly-saved files
    // persist across runs) and the `stream-record` capability probe are deferred to just
    // after `tools::init` below — off the pre-first-frame path. Neither is read by the first
    // render (`recorder.supported` is only consulted when the user opens/uses the recorder),
    // and the probe is an `mpv --version` fork/exec (~40-60ms) that must run *after*
    // `tools::init` sets `mpv_program()`, so it probes the selected mpv, not the fallback.
    if let Some(temp_dir) = recorder_temp_dir.as_ref() {
        app.recorder.temp_dir = temp_dir.clone();
    }
    // Zoom wiring before `apply_config`, which restores the persisted scale (the handle
    // carries the probed mode, so an unsupported terminal never sees a scale above 1).
    app.zoom = zoom.clone();
    // Hand over the terminal image picker (present only when album art is enabled).
    app.art.picker = art_picker;
    log_art_picker(app.art.picker.as_ref());
    let PersistentStartupState {
        personal_state,
        personal_state_device_id,
        library,
        session_cache,
        signals,
        download_store,
        playlists: loaded_playlists,
        playlist_repair,
        station,
    } = persistent;
    app.personal_state.replace_ledger(personal_state);
    app.personal_state.device_id = personal_state_device_id;
    app.library = Arc::new(library);
    app.signals = Arc::new(signals);
    app.download_store = download_store;
    // Load local playlists (the DJAI playlist tools read/write these). Hand-edited or old
    // files are count-repaired on load; persist the repaired snapshot so startup does not keep
    // redoing the same repair every run.
    app.playlists = Arc::new(loaded_playlists);
    if playlist_repair.changed() {
        tracing::warn!(?playlist_repair, "playlists file was repaired on load");
        if playlist_repair.truncated() && app.status.text.is_empty() {
            app.status.kind = app::StatusKind::Info;
            app.status.text = format!(
                "{} ({} {}, {} {})",
                "Saved playlists repaired",
                playlist_repair.playlists_removed,
                "lists removed",
                playlist_repair.songs_removed,
                "tracks removed"
            );
        }
    }
    // Load the active natural-language station profile (explore level + avoided artists), if any.
    app.station = station;
    app.apply_station_profile();
    // Load Latin-script display overlays for CJK titles. Source metadata stays in the library.

    if let Some(reason) = persistence_access.read_only_reason() {
        tracing::warn!(%reason, "secondary player is running with read-only persistence");
        app.status.kind = app::StatusKind::Error;
        app.status.text = format!("Secondary instance — changes are not saved: {reason}");
        // Keep the first-frame warning persistent rather than arming the ordinary toast expiry.
        app.dirty = true;
    }

    // Start persistence only after the binary-level typed preflight accepted every startup load.
    // No actor or direct writer can run with a stale read-only fallback snapshot.
    let persist = persist::spawn();
    persist::install_panic_flush(persist.pending());
    // Push persisted playback/EQ settings (preset, bands, normalize, speed, autoplay).
    app.apply_config(&cfg);
    if files.is_empty() {
        app.restore_last_session_from_cache(&session_cache);
    }
    startup.mark("app_state_loaded");

    if shutdown.is_triggered() {
        return finish_interrupted_startup(&app, &persist, None).await;
    }
    let mut perf = PerfStats::from_env();
    if let Err(error) = draw_app_frame(terminal, &mut app, &mut perf, None) {
        // A draw failure during an already-requested shutdown is not the owner error.
        let error = (!shutdown.is_triggered()).then_some(error);
        return finish_interrupted_startup(&app, &persist, error).await;
    }
    startup.mark("first_draw");
    if shutdown.is_triggered() {
        return finish_interrupted_startup(&app, &persist, None).await;
    }
    if std::env::var_os("YTM_EXIT_AFTER_FIRST_DRAW").is_some() {
        startup.mark("exit_after_first_draw");
        flush_owner_persistence(&app, &persist).await?;
        return Ok(());
    }

    // Establish exclusive input ownership and prove that the interactive terminal client is
    // still present before any mpv process (including capability probes) may be spawned. Terminal
    // liveness has its own out-of-band latch so a full worker queue can never delay teardown.
    let (mut events, mut terminal_event_worker, terminal_output) =
        match terminal_events::start(shutdown.clone()) {
            Ok(source) => source,
            Err(error) => {
                let error = (!shutdown.was_triggered_by_signal()).then_some(error);
                return finish_interrupted_startup(&app, &persist, error).await;
            }
        };
    startup.mark("terminal_liveness_ready");

    if shutdown.is_triggered() {
        let terminal_error = terminal_event_worker
            .shutdown()
            .await
            .or_else(|| events.take_failure());
        return finish_interrupted_startup(&app, &persist, terminal_error).await;
    }

    // Build the owner lane after terminal readiness. The process-signal owner and this latch were
    // installed before any raw-mode startup work and remain owned by main through final restore.
    let (worker_tx, mut worker_rx) = runtime::channel(crate::util::backpressure::OWNER_EVENT_QUEUE);
    persist.set_event_sink(runtime::sink(worker_tx.clone(), RuntimeEvent::Persist));

    // Resolve which yt-dlp (managed vs system vs override) and mpv this process runs, overlapping
    // the download directory scan with tool selection after first draw so large download folders
    // never delay the initial paint.
    let download_dir = download_runtime.dir.clone();
    let (_, scanned_downloads) = tokio::join!(
        tools::init(&cfg.tools),
        tokio::task::spawn_blocking(move || library::scan_downloads(&download_dir)),
    );
    if let Ok(scanned) = scanned_downloads {
        let scan_truncated = scanned.truncated;
        let scan_limit = scanned.limit;
        app.library_ui.downloaded_rev = app.library_ui.downloaded_rev.wrapping_add(1);
        app.library_ui.downloaded = app.enrich_downloads(scanned.songs);
        if scan_truncated && !persistence_read_only && app.status.text.is_empty() {
            app.status.text = format!(
                "{} {scan_limit} {}",
                "Showing first", "download files; more are hidden"
            );
            app.dirty = true;
        }
    }
    startup.mark("tools_selected");
    if shutdown.is_triggered() {
        // The terminal watchdog or an OS signal may win while tool discovery is awaiting. Close
        // the terminal worker and return before the first mpv capability probe is admitted.
        player::lifetime::kill_mpv_now();
        let terminal_error = terminal_event_worker
            .shutdown()
            .await
            .or_else(|| events.take_failure());
        return finish_interrupted_startup(&app, &persist, terminal_error).await;
    }

    // Probe after `tools::init` so it hits the selected mpv. Warm both optional flag probes off
    // the async worker; warm starts hit the disk probe cache with zero subprocess spawns.
    app.recorder.supported = tokio::task::spawn_blocking(move || {
        let supported = !persistence_read_only && player::mpv::stream_record_supported();
        let _ = player::mpv::media_controls_flag_supported();
        supported
    })
    .await
    .unwrap_or(false);

    // Preflight the external tools. If mpv/yt-dlp are missing, show an install hint up
    // front rather than surfacing an opaque spawn failure later.
    let mut missing = deps::missing();
    app.enable_runtime_tool_checks();
    if !missing.is_empty() {
        tracing::warn!(missing = ?missing, "required external tools not found on PATH");
        // A missing yt-dlp is about to be fetched by the maintainer spawned below -
        // its "Downloading yt-dlp..." status supersedes the install nag. mpv stays a
        // hard nag; there is no managed download for it.
        if !persistence_read_only
            && cfg.tools.managed_enabled()
            && tools::ytdlp::asset_name().is_some()
        {
            missing.retain(|bin| *bin != "yt-dlp");
        }
    }
    if !missing.is_empty() {
        app.show_tool_setup(app::ToolSetupContext::Startup, missing);
    }
    startup.mark("deps_checked");

    // Latest-only in behavior: the bounded inbox caps memory and the drain loop below
    // skips to the newest request whenever multiple resizes are already waiting.
    let (art_resize_tx, mut art_resize_rx) = crate::util::backpressure::bounded_channel::<
        ResizeRequest,
    >(crate::util::backpressure::ART_RESIZE_QUEUE);
    app.set_art_resize_tx(art_resize_tx);
    let art_resize_msg_tx = worker_tx.clone();
    let art_resize_task =
        crate::util::background_task::BackgroundTask::spawn("artwork resize worker", async move {
            while let Some(mut request) = art_resize_rx.recv().await {
                while let Ok(newer) = art_resize_rx.try_recv() {
                    request = newer;
                }
                match crate::util::blocking::spawn_cpu(move || request.resize_encode()).await {
                    Ok(Ok(response)) => {
                        runtime::emit_callback_observed(
                            &art_resize_msg_tx,
                            RuntimeEvent::ArtworkResized(response),
                        );
                    }
                    Ok(Err(e)) => tracing::warn!(error = ?e, "artwork resize failed"),
                    Err(e) => tracing::warn!(error = ?e, "artwork resize task failed"),
                }
            }
        });

    // Keep the managed yt-dlp present and fresh in the background (the fix for
    // distro-frozen yt-dlp breaking playback). Never blocks startup or playback;
    // download progress and outcomes surface on the status line via Msg::Tools.
    let ytdlp_maintainer = if persistence_read_only {
        crate::util::background_task::BackgroundTask::disabled(
            "managed yt-dlp maintainer (read-only)",
        )
    } else {
        tools::ytdlp::spawn_maintainer(
            cfg.tools.clone(),
            runtime::sink(worker_tx.clone(), RuntimeEvent::Tools),
        )
    };

    let mut terminal_background = TerminalBackgroundTasks {
        terminal_events: terminal_event_worker,
        art_resize: art_resize_task,
        ytdlp_maintainer,
    };

    if shutdown.is_triggered() {
        // Capability probes and dependency preflight are bounded, but shutdown may arrive during
        // either. Re-check after all background ownership has been assembled and immediately
        // before creating the long-lived player startup task.
        player::lifetime::kill_mpv_now();
        let terminal_error = terminal_background
            .shutdown()
            .await
            .or_else(|| events.take_failure());
        return finish_interrupted_startup(&app, &persist, terminal_error).await;
    }

    // The remote-control accept loop is started - and the instance descriptor published - just
    // before the reducer loop below (see `remote.map(..server.start..)`), NOT here. Publishing
    // only once the app can actually service commands avoids a cold-start race where `ytt -r`
    // found a live descriptor but nothing was accepting/answering yet. The socket itself is
    // already bound (in `bind_or_detect`), so the single-instance guard is in force from launch.

    let open_subsonic_routes = crate::playback_target::PlaybackRouteProviderSlot::default();
    let mut player_startup = spawn_audio_player(
        worker_tx.clone(),
        player_registry_dir.clone(),
        &player_runtime,
        shutdown.clone(),
        open_subsonic_routes.handle(),
    );
    let mut player_ready_pending = true;
    startup.mark("mpv_spawned");

    // Spawn the API actor. Cookie auth runs inside the actor so first render and player setup
    // don't wait on the network; commands sent before it settles stay queued in the channel.
    let api_handle = api::spawn(cookie, runtime::sink(worker_tx.clone(), RuntimeEvent::Api));
    startup.mark("api_spawned");

    // Lyrics actor: fetches synced lyrics from lrclib on demand, cached per track.
    let lyrics_handle = lyrics::spawn(runtime::sink(worker_tx.clone(), RuntimeEvent::Lyrics));

    // SponsorBlock actor: idle unless `streaming.skip_non_music` makes the reducer emit a fetch.
    let sponsorblock_handle =
        crate::sponsorblock::spawn(runtime::sink(worker_tx.clone(), |event| {
            RuntimeEvent::App(Msg::Player(app::PlayerMsg::SponsorBlock(event)))
        }));

    // Artwork actor: fetches + decodes album art / thumbnails on demand (only used when
    // album art is enabled; the reducer simply never emits a fetch otherwise).
    let artwork_handle = artwork::spawn(runtime::sink(worker_tx.clone(), RuntimeEvent::Artwork));

    // Download actor: yt-dlp best-audio + tags + cover art, capped concurrency.
    let download_tx = worker_tx.clone();
    let download_handle = download::spawn(
        move |event| runtime::emit(&download_tx, RuntimeEvent::Download(event)),
        download_runtime.dir.clone(),
        download_runtime.cookies_file.clone(),
        download_runtime.max_concurrent,
    );

    // Resolver actor: pre-resolves the next track's stream URL for instant skip.
    let resolver_handle = resolver::spawn(
        runtime::sink(worker_tx.clone(), RuntimeEvent::Resolver),
        player_runtime.cookies_file.clone(),
    );

    let ai_handle = ai::spawn(
        ai_runtime.model,
        ai_runtime.assistant_enabled,
        runtime::sink(worker_tx.clone(), RuntimeEvent::Ai),
    );
    app.ai.available = ai_runtime.assistant_enabled && ai_handle.is_some();

    // Scrobble actor (Last.fm / ListenBrainz): fed playback snapshots from the loop below,
    // delivers via a durable queue. Idles when no account is connected.
    let scrobble_handle = scrobble::spawn(
        cfg.scrobble_settings(),
        runtime::sink(worker_tx.clone(), RuntimeEvent::Scrobble),
    );

    let mut handles = runtime::RuntimeHandles::new(
        worker_tx.clone(),
        api_handle,
        lyrics_handle,
        sponsorblock_handle,
        artwork_handle,
        download_handle,
        resolver_handle,
        ai_handle,
        scrobble_handle,
        persist.clone(),
        open_subsonic_routes.clone(),
    );
    if data_dir.is_some() {
        for command in app.request_music_server_status() {
            handles.dispatch(&mut app, command);
        }
    }
    let network_changes = crate::sync::NetworkChangeWatch::start();

    let automatic_sync_active = !persistence_read_only
        && app.personal_state.device_id.is_some()
        && crate::sync::SyncPaths::current()
            .ok()
            .and_then(|paths| crate::sync::service::read_status(&paths).ok())
            .is_some_and(|status| status.configured);
    if automatic_sync_active {
        for command in app.enable_automatic_sync() {
            handles.dispatch(&mut app, command);
        }
    }

    // An explicit Save is journaled in the stable recorder cache before its copy worker is
    // admitted. Recover those intents off the owner task and wait for the tracked job before
    // deleting ordinary incomplete/Decide temps or admitting any live recorder command. The
    // journal retains its originally accepted destination even if configuration changed.
    if recorder_temp_dir.is_some() {
        let report = handles
            .recover_recordings(app.recorder.temp_dir.clone(), cfg.effective_recording_dir())
            .await;
        app.recorder.capacity_blocked = report.capacity_blocked();
        if report.capacity_blocked() {
            app.status.kind = app::StatusKind::Error;
            app.status.text = recorder_capacity_blocked_status(&report);
            app.recorder.health_warning = Some(app.status.text.clone());
            app.recorder.health_sticky = true;
            app.dirty = true;
        } else if !report.warnings.is_empty() {
            tracing::warn!(
                recovered = report.recovered,
                pending = report.pending,
                warnings = ?report.warnings,
                "recording crash recovery completed with warnings"
            );
            app.status.kind = app::StatusKind::Error;
            app.status.text = format!(
                "Recording recovery: {} recovered, {} pending — {}",
                report.recovered, report.pending, report.warnings[0]
            );
            app.recorder.health_warning = Some(app.status.text.clone());
            app.recorder.health_sticky = true;
            app.dirty = true;
        } else if report.recovered > 0 {
            app.status.kind = app::StatusKind::Info;
            app.status.text = format!("Recovered {} interrupted recording saves", report.recovered);
            app.dirty = true;
        }
    }
    startup.mark("recorder_ready");

    // Opt-in autoplay-on-launch: every actor handle now exists, so reduce and dispatch this
    // owner-local startup action directly. Sending it through the bounded worker ingress before
    // the owner loop starts could reject the action behind an early burst of actor callbacks.
    if !files.is_empty() {
        for cmd in app.open_local_files(files) {
            handles.dispatch(&mut app, cmd);
        }
    } else if cfg.effective_autoplay_on_start() {
        for cmd in app.update(Msg::Autoplay) {
            handles.dispatch(&mut app, cmd);
        }
    }

    // OS media session (macOS Now Playing / Windows SMTC / Linux MPRIS): commands from
    // media keys and OS widgets come back through the normal message pump as
    // `Msg::Media`; artwork-cache results as `Msg::MediaArtworkReady`. Non-fatal when
    // the platform session can't initialize.
    let media_cmd_tx = worker_tx.clone();
    let media_art_tx = worker_tx.clone();
    let mut media = media::MediaSession::new_cancellable(
        cfg.effective_media_controls(),
        move |cmd, callback_cancellation| {
            let event = RuntimeEvent::App(Msg::Media(cmd));
            #[cfg(windows)]
            {
                // SMTC invokes this on its dedicated worker and has no busy return surface.
                // Retain the exact user command until admission, but let backend-generation
                // cancellation release it before a live Settings disable joins the worker.
                runtime::ingress::emit_callback_result_until(
                    &media_cmd_tx,
                    event,
                    callback_cancellation,
                )
            }
            #[cfg(not(windows))]
            {
                if callback_cancellation.is_cancelled() {
                    return Err(crate::util::delivery::DeliveryError::Closed);
                }
                // MPRIS returns the error to D-Bus; macOS translates it to CommandFailed and is
                // pumped by the owner thread, where blocking would self-deadlock.
                runtime::emit(&media_cmd_tx, event)
            }
        },
        move |ready| {
            runtime::emit_callback_observed(
                &media_art_tx,
                RuntimeEvent::App(Msg::MediaArtworkReady(ready)),
            );
        },
    );
    media.publish(app.media_snapshot());
    // macOS delivers remote-command callbacks through the main run loop, which a TUI
    // never spins on its own - pump it briefly on a short interval while the session
    // is live (no-op elsewhere; the `if` guard keeps the timer parked).
    let mut media_pump = tokio::time::interval(Duration::from_millis(100));
    media_pump.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let mut translator = event::Translator::default();
    let mut ime_scrub = ime_scrub_interval();

    // 1 Hz while a radio recording is in progress; parked otherwise (like the other guarded
    // ticks). Drives the max-duration force-split.
    let mut recording_tick = tokio::time::interval(Duration::from_secs(1));
    recording_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    // 1 Hz while a sleep timer is armed; parked otherwise. Drives the countdown, fade steps,
    // and the fire path.
    let mut sleep_tick = tokio::time::interval(Duration::from_secs(1));
    sleep_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    // A saturated scrobble lane can reject the final pause/stop after playback heartbeats cease.
    // Keep one parked retry clock so the current terminal snapshot is retried without requiring
    // another player event; the handle disables the guard immediately after admission.
    let mut scrobble_retry_tick = tokio::time::interval(Duration::from_millis(250));
    scrobble_retry_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    // Drives the optional player-view animations at the configured frame rate - but only ticks
    // while `app.animation_active()` holds (player view, master + an effect enabled, a track
    // playing, focused unless the user opted out of focus-pausing). With every animation toggle
    // off (the default) the guard is false and this timer never wakes, so the loop pays nothing
    // for animation support.
    // `Skip` drops missed frames so a busy moment can't build up a backlog of redraws. The period
    // is rebuilt below whenever the user changes the rate in Settings.
    let mut anim_fps = app.animation_tick_fps();
    let mut anim_tick = anim_interval(anim_fps);
    let mut spectrum = None;
    let mut spectrum_attempted = false;
    // Every actor is up and the reducer loop is one statement away from draining `worker_rx`:
    // now start the control server and publish the instance descriptor. Doing it here (rather
    // than during setup) means a `ytt -r` that discovers the descriptor is guaranteed something
    // is accepting and the reducer will answer promptly. `_remote_guard` lives to end of `run`;
    // its owned shutdown removes the descriptor/socket and joins the accept tree. `None` =>
    // remote control unavailable this run; the app still works as a normal player.
    let (mut publisher, mut remote_guard) = match remote {
        Some(server) => {
            let (guard, hub) = server.start(runtime::remote_sink(worker_tx.clone()));
            // The v8 publisher shares the server's session hub; it runs on this loop
            // (the owner lane) right next to the media/scrobble post-turn observers.
            (Some(remote::publish::Publisher::new(hub)), Some(guard))
        }
        None => (None, None),
    };

    let mut pending_worker_events = BufferedWorkerEvents::default();
    let mut pending_shutdown_events: VecDeque<RuntimeEvent> = VecDeque::new();
    let mut deferred_local_msg: Option<Msg> = None;
    let mut owner_error = None;
    // Startup mutates App after the first paint. Until a later successful full render proves the
    // terminal matches all reducer-owned state, the IME clock must take the normal draw path.
    let mut reducer_turn_unrendered = true;

    enum OwnerTurnInput {
        Local(Msg),
        NetworkReconnect,
        BufferedWorker(RuntimeEvent),
        Worker(RuntimeEvent),
    }

    // Draw the full frame; a terminal write failure records the first owner error and leaves
    // the loop so teardown can restore the terminal.
    macro_rules! draw_or_break {
        ($label:lifetime) => {
            if capture_owner_io_result(
                terminal_output.run_io(|deadline| {
                    draw_full_app_frame(
                        terminal,
                        &mut app,
                        &mut perf,
                        &mut reducer_turn_unrendered,
                        deadline,
                    )
                }),
                &mut owner_error,
            )
            .is_none()
            {
                break $label;
            }
        };
    }

    'owner: while !app.should_quit {
        if shutdown.is_triggered() {
            handles.begin_player_shutdown(&mut app);
            break;
        }
        if super::spectrum::active(&app) {
            if !spectrum_attempted {
                spectrum_attempted = true;
                match super::spectrum::Spectrum::start() {
                    Ok(reader) => spectrum = Some(reader),
                    Err(error) => tracing::warn!(%error, "could not start the audio spectrum"),
                }
            }
        } else {
            spectrum = None;
            spectrum_attempted = false;
            if app.bridges.spectrum.take().is_some() {
                app.dirty = true;
            }
        }
        if app.dirty {
            draw_or_break!('owner);
            perf.maybe_log(&app);
            if app.dirty {
                continue;
            }
        }

        // Mostly blocks until input or a worker message arrives. Outside text-entry fields,
        // a low-rate redraw scrubs IME preedit text that some terminals paint without
        // sending an input event to the app.
        let waiting_for_connectivity = app.automatic_sync_waiting_for_connectivity();
        if !waiting_for_connectivity && let Some(network_changes) = network_changes.as_ref() {
            network_changes.park();
        }
        let input = if let Some(pending) =
            pending_worker_events.pop_current(|event| handles.player_event_is_current(event))
        {
            // Once a keyed wake has been accepted, finish that bounded owner batch before a
            // newer input mutation. Otherwise a terminal event buffered before `Next` could be
            // reduced against the track selected by `Next` and double-advance the queue.
            OwnerTurnInput::BufferedWorker(pending)
        } else if let Some(local) = deferred_local_msg.take() {
            OwnerTurnInput::Local(local)
        } else {
            let now = Instant::now();
            let status_deadline = app.status_tick_deadline_at(now);
            let lyrics_deadline = app.next_lyrics_deadline_at(now);
            tokio::select! {
                biased;
                _ = shutdown.wait() => {
                    handles.begin_player_shutdown(&mut app);
                    break 'owner;
                },
                _ = crate::sync::NetworkChangeWatch::changed_or_pending(
                    network_changes.as_ref()
                ), if waiting_for_connectivity => OwnerTurnInput::NetworkReconnect,
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(
                    media.publish_deadline().unwrap_or_else(Instant::now)
                )), if media.publish_deadline().is_some() => {
                    media.publish(app.media_snapshot());
                    continue;
                },
                maybe = events.recv() => match maybe {
                    // The translator maps physical mouse cells onto the zoom backend's
                    // virtual grid, so hit-testing (and double-click identity) stay correct
                    // while the UI is scaled.
                    Some(ev) => {
                        // Terminal activity is what creates terminal-owned preedit ghosts, so
                        // every received event — even one that translates to no message (focus,
                        // key release) — re-arms the bounded IME scrub burst.
                        app.arm_ime_scrub_burst();
                        let (cs, rs) = zoom.mouse_scale();
                        match translator.translate_with_keymap(ev, cs, rs, &app.keymap) {
                            Some(m) => OwnerTurnInput::Local(m),
                            None => continue,
                        }
                    }
                    None => {
                        let error = events.take_failure().unwrap_or_else(|| {
                            std::io::Error::new(
                                std::io::ErrorKind::BrokenPipe,
                                "terminal input worker stopped unexpectedly",
                            )
                        });
                        if owner_error.is_none() {
                            owner_error = Some(error.into());
                        }
                        shutdown.trigger();
                        player::lifetime::kill_mpv_now();
                        handles.begin_player_shutdown(&mut app);
                        break 'owner;
                    }
                },
                Some(event) = worker_rx.recv() => {
                    if let RuntimeEvent::Player(player_event) = &event
                        && !handles.player_event_is_current(player_event)
                    {
                        continue;
                    }
                    if event.is_telemetry_wake() {
                        pending_worker_events.extend(worker_tx.drain_coalesced());
                        continue;
                    } else {
                        OwnerTurnInput::Worker(event)
                    }
                },
                result = player_startup.recv(), if player_ready_pending => {
                    if shutdown.is_triggered() {
                        handles.begin_player_shutdown(&mut app);
                        break 'owner;
                    }
                    player_ready_pending = false;
                    let result = result.unwrap_or_else(|_| {
                        Err("player startup task stopped before reporting readiness".to_owned())
                    });
                    player_startup.join_finished().await;
                    if shutdown.is_triggered() {
                        // A signal can race the tiny send/join boundary on the multi-thread
                        // runtime. Drop a successful result here instead of installing a fresh
                        // process after the shutdown latch has won.
                        handles.begin_player_shutdown(&mut app);
                        drop(result);
                        break 'owner;
                    }
                    handles.handle_player_ready(result, &mut app);
                    reducer_turn_unrendered = true;
                    if app.dirty {
                        draw_or_break!('owner);
                        perf.maybe_log(&app);
                    }
                    continue;
                },
                _ = ime_scrub.tick(), if app.should_scrub_ime_preedit() => {
                    app.consume_ime_scrub_tick();
                    let fast_succeeded = if ime_scrub_requires_full_draw(
                        &app,
                        reducer_turn_unrendered,
                    ) {
                        false
                    } else {
                        match terminal_output.run_io(|deadline| {
                            tui::scrub_ime_preedit_until(
                                terminal,
                                app.synchronized_draw_active(),
                                deadline,
                            )
                        }) {
                            Ok(tui::ImeScrubResult::Fast) => {
                                perf.record_ime_fast_scrub();
                                true
                            }
                            Ok(tui::ImeScrubResult::Resized) => false,
                            Err(error) => {
                                tracing::warn!(
                                    error = %error,
                                    "IME terminal scrub failed; retrying with a full draw"
                                );
                                false
                            }
                        }
                    };
                    if !fast_succeeded {
                        draw_or_break!('owner);
                    }
                    perf.maybe_log(&app);
                    continue;
                },
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(
                    app.automatic_sync_deadline().unwrap_or_else(Instant::now)
                )), if app.automatic_sync_deadline().is_some() => OwnerTurnInput::Local(Msg::AutomaticSyncTick),
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(
                    status_deadline.unwrap_or(now)
                )), if status_deadline.is_some() => OwnerTurnInput::Local(Msg::StatusTick),
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(
                    lyrics_deadline.unwrap_or(now)
                )), if lyrics_deadline.is_some() => OwnerTurnInput::Local(Msg::LyricsTick),
                _ = anim_tick.tick(), if app.animation_active() => OwnerTurnInput::Local(Msg::AnimTick),
                frame = async { spectrum.as_mut().expect("enabled spectrum").next_frame().await }, if spectrum.is_some() => {
                    match frame {
                        Ok(Some(frame)) => {
                            if app.bridges.spectrum != Some(frame) {
                                app.bridges.spectrum = Some(frame);
                                app.dirty = true;
                            }
                        }
                        _ => {
                            spectrum = None;
                            app.bridges.spectrum = None;
                            app.dirty = true;
                        }
                    }
                    continue;
                },
                _ = recording_tick.tick(), if app.recorder_active() => OwnerTurnInput::Local(Msg::RecordingTick),
                _ = sleep_tick.tick(), if app.sleep_timer_active() => OwnerTurnInput::Local(Msg::SleepTick),
                _ = scrobble_retry_tick.tick(), if handles.scrobble_retry_needed() => {
                    let snapshot = app.media_snapshot();
                    if let Err(error) = handles.scrobble_observe(&snapshot) {
                        tracing::debug!(%error, "scrobble terminal snapshot remains pending");
                    }
                    continue;
                },
                _ = media_pump.tick(), if media.wants_pump() => {
                    media.pump();
                    continue;
                },
            }
        };

        // The latch wins even if a queued TransportClosed or compatibility Signal event was
        // selected in the same scheduler turn.
        if shutdown.is_triggered() {
            match input {
                OwnerTurnInput::BufferedWorker(event) => pending_worker_events.push_front(event),
                OwnerTurnInput::Worker(event) => pending_shutdown_events.push_back(event),
                OwnerTurnInput::Local(_) | OwnerTurnInput::NetworkReconnect => {}
            }
            handles.begin_player_shutdown(&mut app);
            break;
        }

        let msg = match input {
            OwnerTurnInput::Local(msg) => msg,
            OwnerTurnInput::NetworkReconnect => {
                for command in app.note_webdav_connectivity() {
                    handles.dispatch(&mut app, command);
                }
                continue;
            }
            // Owner lane: session subscribe ops run here, between reducer
            // turns, and never become a Msg. Keeping it as RuntimeEvent through the shutdown
            // latch check preserves the correlated request if shutdown wins this turn.
            OwnerTurnInput::Worker(RuntimeEvent::Remote(
                remote::server::RemoteEvent::SessionSubscribe {
                    session,
                    frame_id,
                    page_id,
                    topics,
                    settlement,
                },
            )) => {
                if let Some(publisher) = publisher.as_mut() {
                    publisher.handle_tracked_subscribe(
                        &app.core_view(),
                        &session,
                        page_id.as_deref(),
                        frame_id,
                        &topics,
                        settlement,
                    );
                }
                continue;
            }
            OwnerTurnInput::BufferedWorker(RuntimeEvent::OpenSubsonicReloaded {
                generation,
                result,
            })
            | OwnerTurnInput::Worker(RuntimeEvent::OpenSubsonicReloaded { generation, result }) => {
                handles.install_open_subsonic_runtime(generation, result);
                handles.maintain_open_subsonic_bridge(&app);
                continue;
            }
            OwnerTurnInput::BufferedWorker(RuntimeEvent::OpenSubsonicBridge(import))
            | OwnerTurnInput::Worker(RuntimeEvent::OpenSubsonicBridge(import)) => {
                handles.apply_open_subsonic_bridge_import(&mut app, import);
                handles.maintain_open_subsonic_bridge(&app);
                continue;
            }
            OwnerTurnInput::BufferedWorker(RuntimeEvent::Scrobble(
                crate::scrobble::ScrobbleEvent::OpenSubsonic {
                    event_id,
                    kind,
                    track,
                    confirmation,
                },
            ))
            | OwnerTurnInput::Worker(RuntimeEvent::Scrobble(
                crate::scrobble::ScrobbleEvent::OpenSubsonic {
                    event_id,
                    kind,
                    track,
                    confirmation,
                },
            )) => {
                handles.queue_open_subsonic_scrobble(event_id, kind, track, confirmation);
                continue;
            }
            OwnerTurnInput::BufferedWorker(mut event) | OwnerTurnInput::Worker(mut event) => {
                if let RuntimeEvent::Player(player_event) = &mut event {
                    handles.reconcile_cache_safety_event(player_event);
                }
                if let RuntimeEvent::Persist(
                    crate::persist::PersistEvent::PersonalStateCommitted { state_identity, .. },
                ) = &event
                {
                    handles.note_open_subsonic_personal_state_commit(&app, state_identity);
                }
                event.into()
            }
        };

        let paired_progress =
            take_adjacent_player_progress_pair(&msg, &mut pending_worker_events, |event| {
                handles.player_event_is_current(event)
            });
        let coalesced_local = drain_coalesced_local_inputs(
            &msg,
            &mut || events.try_recv().ok(),
            &mut translator,
            zoom.mouse_scale(),
            &mut app,
            &mut deferred_local_msg,
        );
        let observer_plan = ObserverPlan::for_messages(&msg, paired_progress.as_ref());

        let resized_artwork = matches!(&msg, Msg::ArtworkResized(_))
            || matches!(&paired_progress, Some(Msg::ArtworkResized(_)));
        // Progress updates only interpolation/live-sync clocks. Neither clock is a projected
        // facet: OS media and remote clients interpolate elapsed independently, while seeks bump
        // `position_epoch` through a different message. Skip both hashes on this high-rate path.
        let media_before = observer_plan.project_state.then(|| app.media_fingerprint());
        arm_unrendered_reducer_turn(&mut reducer_turn_unrendered, &msg);
        for msg in std::iter::once(msg)
            .chain(paired_progress)
            .chain(coalesced_local)
        {
            if shutdown.is_triggered() {
                handles.begin_player_shutdown(&mut app);
                break 'owner;
            }
            let cmds = app.update(msg);
            if owner_exit_requested(&app, &shutdown) {
                // Quit has no follow-up effects. Retire transport before commands from the same
                // reducer turn can enter background actors.
                handles.begin_player_shutdown(&mut app);
                break 'owner;
            }
            for cmd in cmds {
                if shutdown.is_triggered() {
                    handles.begin_player_shutdown(&mut app);
                    break 'owner;
                }
                // Desktop notifications are handled here (not in `RuntimeHandles`) because the
                // OSC path writes to the terminal's stdout, which this scope owns; do it between
                // frames (before the draw below) so it never interleaves with a partial frame.
                if let Cmd::DesktopNotify { title, body } = cmd {
                    if capture_owner_io_result(
                        terminal_output.run_io_for(
                            crate::terminal_policy::NOTIFICATION_OUTPUT_TIMEOUT,
                            |deadline| notifier.emit_until(&title, &body, deadline),
                        ),
                        &mut owner_error,
                    )
                    .is_none()
                    {
                        handles.begin_player_shutdown(&mut app);
                        break 'owner;
                    }
                    continue;
                }
                handles.dispatch(&mut app, cmd);
            }
        }
        if owner_exit_requested(&app, &shutdown) {
            // A normal Quit or a signal can share a reducer turn with a queued TransportClosed.
            // Revoke the replacement before the sole runner spawn point below; relying on the
            // next `while` condition would leave this turn able to recreate mpv during teardown.
            handles.begin_player_shutdown(&mut app);
            break;
        }
        if handles.take_player_restart_request() {
            // The terminal event is the old actor's final emission. Reap the completed readiness
            // producer before starting the only successor, so no startup task is ever detached.
            player_startup.cancel_and_join().await;
            // The startup snapshot predates any crossfade toggle, and SetOverlap is only sent on
            // a toggle, so the successor must be seeded from the live setting.
            let mut respawn_runtime = player_runtime.clone();
            respawn_runtime.overlap_enabled = !app.audio.local_crossfade.is_off();
            player_startup = spawn_audio_player(
                worker_tx.clone(),
                player_registry_dir.clone(),
                &respawn_runtime,
                shutdown.clone(),
                open_subsonic_routes.handle(),
            );
            player_ready_pending = true;
        }
        handles.maintain_open_subsonic_bridge(&app);
        if resized_artwork {
            perf.record_art_resize();
        }

        // The frame rate may have changed in Settings (committed to `config.animations` on close).
        // Rebuild the tick so the new rate applies without a relaunch - only when it actually
        // changed, so the common path costs one `u16` compare. Kept before the draw so the new
        // cadence is in force for this iteration.
        let _fps_changed = sync_animation_interval(&mut app, &mut anim_fps, &mut anim_tick);

        // Draw first, so the keypress lands on screen with the least latency. Everything below
        // is pure output bookkeeping - it reads post-update state but feeds no rendering - so
        // running it *after* the frame lags the OS/remote surfaces by well under one frame while
        // leaving the resting on-screen output identical.
        if app.dirty {
            draw_or_break!('owner);
        }

        // Only a turn that can mutate projected state may toggle/rebuild OS metadata. Progress
        // still checks the independent heartbeat gate below, so scrobbling remains ~1 Hz even
        // when media controls are disabled or no remote topic is subscribed.
        // Reconcile the live setting on every owner turn. The common progress path is a borrowed
        // boolean comparison, while a re-enable must force one full current snapshot.
        let media_enabled = app.config.effective_media_controls();
        let media_enabled_changed = media.set_enabled(media_enabled);
        let media_enable_publish_due = media_enabled_changed && media_enabled;
        let media_changed = media_before.is_some_and(|before| before != app.media_fingerprint());
        let scrobble_due = observer_plan.drive_scrobble_heartbeat
            && app.media_scrobble_heartbeat_active()
            && handles.scrobble_heartbeat_due();
        let publish_due = media_changed || media_enable_publish_due || media.publish_due();
        if scrobble_due || publish_due {
            let snapshot = app.media_snapshot();
            if (media_changed || scrobble_due)
                && let Err(error) = handles.scrobble_observe(&snapshot)
            {
                let message = if error == crate::util::delivery::DeliveryError::Busy {
                    "Scrobble delivery is busy; retrying the current playback state.".to_owned()
                } else {
                    format!("Scrobble delivery unavailable: {}.", error.reason())
                };
                app.set_status_error(message);
            }
            if publish_due {
                media.publish(snapshot);
            }
        }
        // Remote elapsed remains outside the player fingerprint. Observation is gated on
        // `should_observe` rather than on the fingerprint so late subscriptions and follow-up
        // snapshot ordering stay byte-for-byte stable; unchanged turns perform only borrowed
        // comparisons and never build owned models.
        if observer_plan != ObserverPlan::INERT
            && let Some(publisher) = publisher.as_mut()
            && publisher.should_observe(media_changed || media_enabled_changed)
        {
            publisher.observe(&app.core_view());
        }
        perf.maybe_log(&app);
    }

    // Stop terminal probing and input delivery at the owner-loop boundary, not several actor
    // joins later. Otherwise a clean quit leaves an unconsumed event queue and live heartbeats
    // which can manufacture a terminal failure while orderly teardown is already in progress.
    shutdown.trigger();

    // A terminal failure is stored before its out-of-band latch is triggered. Preserve that cause
    // even when the biased shutdown branch won the select turn and no channel item was consumed.
    owner_error = teardown::prefer_terminal_failure(owner_error, events.take_failure());

    // Every loop exit, including a fatal draw error, reaches the same ownership barrier before
    // any result is returned. The remote publisher is notified before slower actor/persistence
    // work so clients can begin reconnect/daemon handling promptly.
    let mut teardown = LiveOwnerTeardown {
        app: &mut app,
        handles: &mut handles,
        player_startup: &mut player_startup,
        terminal_background: &mut terminal_background,
        media: &mut media,
        publisher: publisher.as_ref(),
        remote_guard: remote_guard.as_mut(),
        persist: &persist,
        pending_worker_events: &mut pending_worker_events,
        pending_shutdown_events: &mut pending_shutdown_events,
        worker_rx: &mut worker_rx,
    };
    complete_owner_teardown(&mut teardown, owner_error).await
}

#[cfg(test)]
mod tests;
