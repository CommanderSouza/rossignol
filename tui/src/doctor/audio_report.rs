//! mpv and yt-dlp diagnostics for `rossignol doctor audio`.

use crate::config;

pub(super) fn run() -> i32 {
    let cfg = config::Config::load();
    super::init_tools_sync();

    let status = crate::player::status::runtime_status(&cfg);
    let ok = status.mpv_lifetime_supported && status.ytdlp_path.is_some();

    println!("Audio");
    println!(
        "  mpv: {}",
        if status.mpv_available {
            match status.mpv_version.as_deref() {
                Some(version) => format!("{version} · {}", status.mpv_program),
                None => status.mpv_program.clone(),
            }
        } else {
            format!("missing · {}", status.mpv_program)
        }
    );
    println!(
        "  mpv lifetime protection: {}",
        mpv_lifetime_report(
            status.mpv_lifetime_supported,
            status.mpv_lifetime_error.as_deref(),
        )
    );
    match &status.ytdlp_path {
        Some(path) => println!("  yt-dlp: {}", path.display()),
        None => println!("  yt-dlp: missing"),
    }
    println!("  output: {}", status.output.as_deref().unwrap_or("auto"));
    println!("  device: {}", status.device.as_deref().unwrap_or("auto"));
    println!(
        "  cache: {} forward, {} back",
        status.cache_forward, status.cache_back
    );
    println!("  gapless: {}", enabled_label(status.gapless));
    println!(
        "  media controls: {}",
        if status.media_controls_disabled_by_rossignol {
            "mpv disabled; Rossignol owns OS session"
        } else {
            "mpv flag unsupported; Rossignol OS session still configured separately"
        }
    );
    println!(
        "  extra mpv args: {} · config `audio.mpv.extra_args` (next launch)",
        if status.extra_args_count == 0 {
            "none".to_owned()
        } else {
            status.extra_args_count.to_string()
        }
    );
    if ok { 0 } else { 1 }
}

pub(super) fn mpv_lifetime_report(supported: bool, error: Option<&str>) -> String {
    if supported {
        "ready · heartbeat guardian + inherited IPC lease (mpv 0.33+)".to_owned()
    } else {
        let reason = error.unwrap_or("mpv lifetime protection unavailable");
        format!("unavailable · {reason}")
    }
}

fn enabled_label(value: bool) -> &'static str {
    if value { "enabled" } else { "disabled" }
}

#[cfg(test)]
mod tests {
    use super::mpv_lifetime_report;

    #[test]
    fn mpv_lifetime_report_distinguishes_ready_and_unusable() {
        let ready = mpv_lifetime_report(true, None);
        assert!(ready.contains("inherited IPC lease (mpv 0.33+)"));
        assert_eq!(
            mpv_lifetime_report(false, Some("probe rejected")),
            "unavailable · probe rejected"
        );
    }
}
