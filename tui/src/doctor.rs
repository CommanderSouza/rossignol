//! `rossignol doctor` — a one-shot environment diagnostic.
//!
//! Reports whether each external tool (`mpv`/`yt-dlp`/`ffmpeg`) is on `PATH`, whether the
//! download and data directories are writable, and on Linux whether the optional
//! open-in-browser / clipboard helpers exist — each with an OS- and language-appropriate
//! hint. Runs in the synchronous `main` path *before* any terminal setup, so it never touches
//! raw mode or the alternate screen. Returns a process exit code: non-zero if a
//! playback-critical tool or a required directory is unusable; zero otherwise (download-only
//! ffmpeg and the Linux helpers are warnings, not failures).

use crate::config;
use crate::deps::{self, Need};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

mod audio_report;
mod directory_probe;
mod potoken;
mod terminal;
use audio_report::{mpv_lifetime_report, run as run_audio};
#[cfg(test)]
use directory_probe::dir_is_writable;
use directory_probe::report_dir;

/// Run the diagnostic, printing a report, and return the process exit code.
pub fn run() -> i32 {
    run_inner(false)
}

pub fn run_with_args(args: &[String]) -> i32 {
    if matches!(args, [cmd, flag] if cmd == "terminal" && flag == "--json") {
        return terminal::run_json();
    }
    if matches!(args, [cmd, flag] if cmd == "terminal" && (flag == "--help" || flag == "-h")) {
        println!("Usage: rossignol doctor terminal --json");
        return 0;
    }
    if matches!(args, [cmd] if cmd == "privacy") {
        return run_privacy(false);
    }
    if matches!(args, [cmd, flag] if cmd == "privacy" && flag == "--cleanup") {
        return run_privacy(true);
    }
    if matches!(args, [cmd, flag] if cmd == "privacy" && (flag == "--help" || flag == "-h")) {
        println!("Usage: rossignol doctor privacy [--cleanup]");
        println!("       Report secret-bearing files and recovery backups");
        return 0;
    }
    if matches!(args, [cmd] if cmd == "audio") {
        return run_audio();
    }
    if matches!(args, [cmd, flag] if cmd == "audio" && (flag == "--help" || flag == "-h")) {
        println!("Usage: rossignol doctor audio");
        println!("       Report the mpv and yt-dlp setup and mpv settings");
        println!("       Note: mpv output/device/cache/extra_args apply on the next player launch");
        println!(
            "       Config escape hatch: audio.mpv.extra_args (no settings UI; config file only)"
        );
        return 0;
    }
    let verbose = match args {
        [] => false,
        [arg] if arg == "--verbose" || arg == "-v" => true,
        [arg] if arg == "--help" || arg == "-h" => {
            println!("Usage: rossignol doctor [--verbose]");
            println!("       rossignol doctor audio");
            println!("       rossignol doctor privacy [--cleanup]");
            println!("       rossignol doctor terminal --json");
            return 0;
        }
        _ => {
            eprintln!("usage: rossignol doctor [--verbose]");
            eprintln!("       rossignol doctor audio");
            eprintln!("       rossignol doctor privacy [--cleanup]");
            eprintln!("       rossignol doctor terminal --json");
            return 2;
        }
    };
    run_inner(verbose)
}

fn init_tools_sync() {
    // Probe yt-dlp exactly as the app does at startup (doctor runs in the synchronous main
    // path, so block on a throwaway current-thread runtime).
    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        rt.block_on(crate::tools::init());
    }
}

struct SecretFile {
    label: &'static str,
    note: &'static str,
    path: PathBuf,
    cleanup_managed_backups: bool,
}

fn run_privacy(cleanup: bool) -> i32 {
    let cfg = config::Config::load();
    let files = secret_files(&cfg);
    let mut ok = true;
    let mut removed_total = 0usize;

    if cleanup {
        for file in files.iter().filter(|file| file.cleanup_managed_backups) {
            match crate::util::safe_fs::enforce_secret_backup_retention(&file.path) {
                Ok(removed) => removed_total += removed,
                Err(e) => {
                    ok = false;
                    eprintln!(
                        "privacy backup cleanup failed for {}: {e}",
                        privacy_path(&file.path)
                    );
                }
            }
        }
    }

    println!("Privacy-sensitive files");
    if cleanup {
        println!("  cleanup: removed {removed_total} old secret recovery backups");
    }

    let mut over_retention = false;
    for file in &files {
        let exists = file.path.exists();
        println!(
            "  {} {} — {}",
            if exists { "✓" } else { "-" },
            file.label,
            privacy_path(&file.path)
        );
        println!("    {}", file.note);
        match crate::util::safe_fs::recovery_backups(&file.path) {
            Ok(backups) => {
                if file.cleanup_managed_backups
                    && backups.len() > crate::util::safe_fs::SECRET_BACKUP_RETENTION
                {
                    over_retention = true;
                }
                println!("    {}", backup_summary(&backups));
            }
            Err(e) => {
                ok = false;
                println!("    could not inspect backups: {e}");
            }
        }
    }

    if over_retention && !cleanup {
        println!(
            "Run `rossignol doctor privacy --cleanup` to keep only the newest {} secret recovery backups.",
            crate::util::safe_fs::SECRET_BACKUP_RETENTION
        );
    }

    if ok { 0 } else { 1 }
}

fn secret_files(cfg: &config::Config) -> Vec<SecretFile> {
    let mut files = Vec::new();
    if let Some(path) = config::config_path() {
        push_secret_file(
            &mut files,
            SecretFile {
                label: "config.json",
                note: "May contain YouTube cookies.",
                path,
                cleanup_managed_backups: true,
            },
        );
    }
    if let Some(path) = cfg.effective_cookies_file() {
        push_secret_file(
            &mut files,
            SecretFile {
                label: "cookies.txt",
                note: "Browser-exported cookies used for YouTube Music auth.",
                path,
                cleanup_managed_backups: false,
            },
        );
    }
    if let Some(data) = data_dir() {
        push_secret_file(
            &mut files,
            SecretFile {
                label: "cookies.external.txt",
                note: "Private imported cookies copy handed to mpv/yt-dlp.",
                path: data.join(config::EXTERNAL_COOKIES_COPY),
                cleanup_managed_backups: true,
            },
        );
    }
    files
}

fn push_secret_file(files: &mut Vec<SecretFile>, file: SecretFile) {
    if !files.iter().any(|existing| existing.path == file.path) {
        files.push(file);
    }
}

fn backup_summary(backups: &[crate::util::safe_fs::RecoveryBackup]) -> String {
    if backups.is_empty() {
        return "recovery backups: 0".to_owned();
    }
    let newest = backups
        .iter()
        .filter_map(|backup| backup.modified_unix)
        .max()
        .map(age_label)
        .unwrap_or_else(|| "unknown age".to_owned());
    let bytes: u64 = backups.iter().map(|backup| backup.len).sum();
    format!(
        "recovery backups: {}, {} bytes total, newest {}",
        backups.len(),
        bytes,
        newest
    )
}

fn age_label(modified_unix: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_secs())
        .unwrap_or(modified_unix);
    let secs = now.saturating_sub(modified_unix);
    if secs < 120 {
        "just now".to_owned()
    } else if secs < 7200 {
        format!("{} min ago", secs / 60)
    } else if secs < 172_800 {
        format!("{} h ago", secs / 3600)
    } else {
        format!("{} d ago", secs / 86_400)
    }
}

fn privacy_path(path: &Path) -> String {
    if let Some(base) = directories::BaseDirs::new()
        && let Ok(stripped) = path.strip_prefix(base.home_dir())
    {
        if stripped.as_os_str().is_empty() {
            return "~".to_owned();
        }
        return format!("~/{}", stripped.display());
    }
    path.display().to_string()
}

fn run_inner(verbose: bool) -> i32 {
    let cfg = config::Config::load();

    init_tools_sync();

    // `ok` flips to false only on a problem that actually stops the app working
    // (a Core tool missing, or a required directory not writable).
    let mut ok = true;

    println!("rossignol doctor — Rossignol {}", env!("CARGO_PKG_VERSION"));
    println!();

    // 1) External tools.
    println!("External tools");
    for &(bin, need) in deps::TOOLS {
        let role = tool_role(bin);
        match bin {
            "mpv" => {
                if deps::on_path(crate::tools::MPV_PROGRAM) {
                    match crate::player::mpv::ensure_lifeline_supported() {
                        Ok(()) => {
                            println!(
                                "  ✓ {bin:<8} ({role}) — {}",
                                mpv_lifetime_report(true, None)
                            );
                        }
                        Err(error) => {
                            println!("  ✗ {bin:<8} ({role}) — {error:#}");
                            ok = false;
                        }
                    }
                } else {
                    println!("  ✗ {bin:<8} ({role}) — {}", deps::install_hint(&[bin]));
                    ok = false;
                }
            }
            _ => {
                if deps::on_path(bin) {
                    println!("  ✓ {bin:<8} ({role})");
                } else {
                    // `install_hint` is OS- and language-aware and accepts any tool name.
                    println!("  ✗ {bin:<8} ({role}) — {}", deps::install_hint(&[bin]));
                    // A missing playback-critical tool makes the app unusable; ffmpeg
                    // only blocks downloads.
                    if need == Need::Core {
                        ok = false;
                    }
                }
            }
        }
    }
    println!();

    if verbose {
        print_ytdlp_verbose();
    }

    // 1c) Modern yt-dlp needs a supported JS runtime for YouTube nsig solving (deno is auto-used;
    // node/bun/quickjs are wired via --js-runtimes). Soft-warn if none is usable — playback still
    // partially works via the tv-client fallback, so this doesn't fail the doctor.
    let js = crate::tools::js_runtime_diagnostics();
    if let Some(probe) = js.iter().find(|probe| probe.supported) {
        let version = probe
            .version
            .as_ref()
            .map(|v| format!(" {v}"))
            .unwrap_or_default();
        let rt = probe.runtime;
        println!(
            "{}",
            if rt.flag_value().is_none() {
                format!("JS runtime: ✓ {}{} (auto-used)", rt.label(), version)
            } else {
                format!(
                    "JS runtime: ✓ {}{} (wired via --js-runtimes)",
                    rt.label(),
                    version
                )
            }
        );
    } else if let Some(probe) = js.first() {
        let version = probe
            .version
            .as_ref()
            .map(|v| format!(" {v}"))
            .unwrap_or_default();
        let reason = probe.reason.unwrap_or("unsupported version");
        println!(
            "JS runtime: ✗ {}{} unsupported — {reason}; install `deno`.",
            probe.runtime.label(),
            version
        );
    } else {
        println!("JS runtime: ✗ none — YouTube playback may degrade over time; install `deno`.");
    }
    println!();

    // 1d) YouTube bot-protection readiness (advisory; the 403/429 era). Read-only:
    // never downloads or runs a provider — it only reports what is already installed.
    print_potoken_readiness(&cfg);
    println!();

    // 2) Directories the app needs to write into.
    println!("Directories");
    ok &= report_dir("downloads", &cfg.effective_download_dir());
    if let Some(data) = data_dir() {
        ok &= report_dir("data", &data);
    }
    println!();

    // 3) Linux-only optional helpers (open-in-browser, clipboard). Informational: their
    //    absence degrades two niceties but never stops playback, so it doesn't fail `doctor`.
    println!("Linux helpers (optional)");
    let mark = |present: bool| if present { "✓" } else { "✗" };
    println!("  {} xdg-open", mark(deps::on_path("xdg-open")));
    let clip = ["wl-copy", "xclip", "xsel"]
        .into_iter()
        .find(|c| deps::on_path(c));
    let clip_label = "clipboard";
    match clip {
        Some(found) => println!("  ✓ {clip_label} ({found})"),
        None => println!("  ✗ {clip_label} (wl-copy/xclip/xsel)"),
    }
    if verbose {
        print_linux_browser_verbose();
    }
    println!();

    // Result line + exit code.
    if ok {
        println!("OK: all required tools and directories are ready.");
        0
    } else {
        println!("Problems found: install or fix the ✗ items above.");
        1
    }
}

fn print_linux_browser_verbose() {
    println!("  browser diagnostics:");
    print_path_probe("xdg-open");
    print_path_probe("xdg-settings");
    print_path_probe("xdg-mime");
    print_path_probe("gio");
    println!(
        "    xdg-settings default-web-browser: {}",
        command_stdout("xdg-settings", &["get", "default-web-browser"])
    );
    println!(
        "    xdg-mime http handler: {}",
        command_stdout("xdg-mime", &["query", "default", "x-scheme-handler/http"])
    );
    println!(
        "    xdg-mime https handler: {}",
        command_stdout("xdg-mime", &["query", "default", "x-scheme-handler/https"])
    );
    println!(
        "    gio http handler: {}",
        command_stdout("gio", &["mime", "x-scheme-handler/http"])
    );
    println!(
        "    gio https handler: {}",
        command_stdout("gio", &["mime", "x-scheme-handler/https"])
    );
    println!("    environment:");
    for key in [
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_CURRENT_DESKTOP",
        "DESKTOP_SESSION",
        "XDG_SESSION_TYPE",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_DATA_DIRS",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "BROWSER",
        "SNAP",
        "SNAP_NAME",
        "FLATPAK_ID",
        "WSL_DISTRO_NAME",
        "WSL_INTEROP",
    ] {
        println!("      {key}: {}", env_value(key));
    }
    println!(
        "    wsl detected: {}",
        if linux_wsl_detected() { "yes" } else { "no" }
    );
    println!(
        "    Rossignol DesktopOpen preserves: DISPLAY, WAYLAND_DISPLAY, XAUTHORITY, \
         XDG_RUNTIME_DIR, XDG_CONFIG_HOME, XDG_CACHE_HOME, XDG_DATA_HOME, \
         DBUS_SESSION_BUS_ADDRESS, XDG_DATA_DIRS, XDG_CURRENT_DESKTOP, \
         DESKTOP_SESSION, BROWSER"
    );
}

fn print_path_probe(bin: &str) {
    match deps::resolve_on_path(bin) {
        Some(path) => println!("    {bin}: {}", path.display()),
        None => println!("    {bin}: missing"),
    }
}

fn command_stdout(program: &str, args: &[&str]) -> String {
    if !deps::on_path(program) {
        return "missing".to_owned();
    }
    let mut cmd = crate::util::process::std_command(
        program,
        crate::util::process::ProcessProfile::DesktopOpen,
    );
    cmd.args(args);
    match crate::util::process::std_output_limited(
        cmd,
        crate::util::process::ProcessProfile::DesktopOpen,
        std::time::Duration::from_secs(2),
        4096,
    ) {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if text.is_empty() {
                "(empty)".to_owned()
            } else {
                text
            }
        }
        Ok(out) => format!("failed ({})", out.status),
        Err(e) => format!("error: {e}"),
    }
}

fn env_value(key: &str) -> String {
    std::env::var(key)
        .map(|v| {
            if v.is_empty() {
                "(empty)".to_owned()
            } else {
                v
            }
        })
        .unwrap_or_else(|_| "(unset)".to_owned())
}

fn linux_wsl_detected() -> bool {
    std::env::var_os("WSL_DISTRO_NAME").is_some()
        || std::env::var_os("WSL_INTEROP").is_some()
        || std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|s| s.to_ascii_lowercase().contains("microsoft"))
            .unwrap_or(false)
}

/// YouTube bot-protection readiness (advisory; the 403/429 era). Read-only: it never
/// downloads or runs a provider — it reports the plugin directories the selected yt-dlp
/// loads and the cookies file the app would actually use.
fn print_potoken_readiness(cfg: &config::Config) {
    println!("YouTube bot protection / sign-in readiness (advisory)");

    println!(
        "  {}",
        potoken::provider_line(&potoken::probe_plugin_dirs())
    );
    if let Some(note) = potoken::scope_note() {
        println!("    {note}");
    }

    // The cookies file the app resolves at startup (config path or the default location).
    let cookies = cfg
        .effective_cookies_file()
        .is_some_and(|path| path.is_file());
    println!(
        "  {}",
        match cookies {
            true => "✓ cookies file found — used for members-only and region-locked tracks",
            false => "— no cookies file — public tracks still play; gated tracks need one",
        }
    );
}

/// Every `yt-dlp` found on `PATH`, in lookup order, with its version.
fn print_ytdlp_verbose() {
    println!("yt-dlp details");
    let candidates = deps::resolve_all_on_path("yt-dlp");
    if candidates.is_empty() {
        println!("  PATH candidates: none");
    } else {
        println!("  PATH candidates:");
        for (idx, path) in candidates.iter().enumerate() {
            let version = version_sync(path).unwrap_or_else(|| "?".to_owned());
            println!("    {}. {} · {}", idx + 1, version, path.display());
        }
    }
    println!();
}

fn version_sync(path: &Path) -> Option<String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()
        .and_then(|rt| rt.block_on(crate::tools::probe_version(&path.to_string_lossy())))
}

/// A short description of what a tool is for.
fn tool_role(bin: &str) -> &'static str {
    match bin {
        "mpv" => "playback",
        "yt-dlp" => "search & streaming",
        "ffmpeg" => "downloads",
        _ => "external tool",
    }
}

/// The per-user data directory, resolved through the shared [`crate::paths::data_dir`].
fn data_dir() -> Option<PathBuf> {
    crate::paths::data_dir()
}

#[cfg(test)]
mod tests;
