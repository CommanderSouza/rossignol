//! Best-effort "bring the running player's terminal to the front" ladder.
//!
//! Planning is pure ([`focus_plan`]) so unit tests pin the exact commands per OS without
//! spawning anything; [`run_ladder`] executes steps in order and stops at the first
//! success. Every step is a hint that may be stale (a recorded `$WINDOWID` can outlive
//! its window), so executors validate liveness where the platform allows and callers
//! always fall through to a notification when the ladder reports failure.
//!
//! Focus-stealing reality check: only the process the user just launched (us) holds a
//! focus grant, and even then Wayland compositors and the Windows foreground lock may
//! degrade activation to a taskbar/attention flash. That degraded outcome is accepted —
//! never fought with hacks.

use std::time::Duration;

use crate::remote::proto::HostTerminalHint;
use crate::util::process::{ProcessProfile, std_command};

/// How long a single ladder step may run. A hung `qdbus` must not stall the chooser.
const STEP_TIMEOUT: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusStep {
    /// Spawn `program args…`; exit status 0 counts as success.
    Exec {
        program: &'static str,
        args: Vec<String>,
    },
    /// Query `program args…`; success only if it exits 0 AND prints `expect_stdout`
    /// (trimmed). Used to detect "already visible" dropdown states without toggling.
    ExecExpect {
        program: &'static str,
        args: Vec<String>,
        expect_stdout: &'static str,
    },
}

/// Build the per-OS ladder. Pure: no environment reads, no process spawns.
pub fn focus_plan(hint: Option<&HostTerminalHint>, app_pid: Option<u32>) -> Vec<FocusStep> {
    let Some(hint) = hint else {
        let _ = app_pid;
        return Vec::new();
    };
    if hint.ssh == Some(true) {
        // The hosting terminal is on another machine; nothing local can focus it.
        return Vec::new();
    }
    platform_plan(hint, app_pid)
}

fn platform_plan(hint: &HostTerminalHint, _app_pid: Option<u32>) -> Vec<FocusStep> {
    let mut steps = Vec::new();
    if hint.konsole_dbus_service.as_deref() == Some("org.kde.yakuake") {
        // Yakuake only exposes a *toggle*. Probe visibility first: `true` means the
        // dropdown is already on screen — report success without hiding it. If the probe
        // itself fails (API drift), accept toggle semantics as documented best-effort.
        steps.push(FocusStep::ExecExpect {
            program: "qdbus",
            args: vec![
                "org.kde.yakuake".into(),
                "/yakuake/MainWindow_1".into(),
                "org.qtproject.Qt.QWidget.visible".into(),
            ],
            expect_stdout: "true",
        });
        steps.push(FocusStep::Exec {
            program: "qdbus",
            args: vec![
                "org.kde.yakuake".into(),
                "/yakuake/window".into(),
                "org.kde.yakuake.toggleWindowState".into(),
            ],
        });
    }
    if hint.guake_tab_uuid.is_some() {
        // `--show`, never toggle: repeated activations must not hide an open Guake.
        steps.push(FocusStep::Exec {
            program: "guake",
            args: vec!["--show".into()],
        });
    }
    if hint.x11 == Some(true)
        && let Some(windowid) = hint.windowid.as_deref()
    {
        steps.push(FocusStep::Exec {
            program: "wmctrl",
            args: vec!["-i".into(), "-a".into(), windowid.to_string()],
        });
        steps.push(FocusStep::Exec {
            program: "xdotool",
            args: vec!["windowactivate".into(), windowid.to_string()],
        });
    }
    // Wayland without a dropdown match: activation needs an xdg-activation token tied to
    // recent input in OUR window — which a bare launcher process cannot mint for another
    // surface. Fall through to the notification instead of fighting the compositor.
    steps
}

/// Execute steps in order; the first success wins.
pub fn run_ladder(steps: Vec<FocusStep>) -> bool {
    steps.into_iter().any(run_step)
}

fn run_step(step: FocusStep) -> bool {
    match step {
        FocusStep::Exec { program, args } => {
            run_bounded(program, &args).is_some_and(|(status_ok, _)| status_ok)
        }
        FocusStep::ExecExpect {
            program,
            args,
            expect_stdout,
        } => run_bounded(program, &args)
            .is_some_and(|(status_ok, stdout)| status_ok && stdout.trim() == expect_stdout),
    }
}

/// Spawn with null stdin, captured stdout, and a hard kill at [`STEP_TIMEOUT`].
fn run_bounded(program: &str, args: &[String]) -> Option<(bool, String)> {
    let mut child = std_command(program, ProcessProfile::DesktopOpen)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + STEP_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = String::new();
                if let Some(mut pipe) = child.stdout.take() {
                    use std::io::Read;
                    let _ = pipe.read_to_string(&mut stdout);
                }
                return Some((status.success(), stdout));
            }
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hint() -> HostTerminalHint {
        HostTerminalHint::default()
    }

    #[test]
    fn ssh_sessions_and_missing_hints_produce_an_empty_plan_on_unix() {
        let ssh = HostTerminalHint {
            ssh: Some(true),
            windowid: Some("0x1".into()),
            x11: Some(true),
            ..hint()
        };
        assert!(focus_plan(Some(&ssh), Some(1)).is_empty());
        assert!(focus_plan(None, Some(1)).is_empty());
    }

    #[test]
    fn yakuake_probe_precedes_toggle_and_windowid_steps() {
        let yakuake = HostTerminalHint {
            konsole_dbus_service: Some("org.kde.yakuake".into()),
            windowid: Some("0x2a".into()),
            x11: Some(true),
            ..hint()
        };
        let plan = focus_plan(Some(&yakuake), None);
        assert_eq!(plan.len(), 4);
        assert!(matches!(
            &plan[0],
            FocusStep::ExecExpect {
                program: "qdbus",
                expect_stdout: "true",
                ..
            }
        ));
        assert!(
            matches!(&plan[1], FocusStep::Exec { program: "qdbus", args }
            if args.iter().any(|a| a.contains("toggleWindowState")))
        );
        assert!(
            matches!(&plan[2], FocusStep::Exec { program: "wmctrl", args }
            if args == &vec!["-i".to_string(), "-a".to_string(), "0x2a".to_string()])
        );
        assert!(matches!(
            &plan[3],
            FocusStep::Exec {
                program: "xdotool",
                ..
            }
        ));
    }

    #[test]
    fn guake_uses_show_never_toggle_and_wayland_skips_x11_tools() {
        let guake_on_wayland = HostTerminalHint {
            guake_tab_uuid: Some("uuid".into()),
            windowid: Some("0x2a".into()),
            wayland: Some(true),
            ..hint()
        };
        let plan = focus_plan(Some(&guake_on_wayland), None);
        assert_eq!(
            plan,
            vec![FocusStep::Exec {
                program: "guake",
                args: vec!["--show".into()],
            }],
            "wayland without x11 must not plan wmctrl/xdotool; guake must use --show"
        );
    }

    #[test]
    fn plain_konsole_relies_on_windowid_not_bespoke_dbus() {
        let konsole = HostTerminalHint {
            konsole_dbus_service: Some("org.kde.konsole-1234".into()),
            windowid: Some("0x99".into()),
            x11: Some(true),
            ..hint()
        };
        let plan = focus_plan(Some(&konsole), None);
        assert!(
            plan.iter().all(|step| !matches!(
                step,
                FocusStep::Exec {
                    program: "qdbus",
                    ..
                }
            )),
            "only yakuake gets a qdbus step"
        );
        assert_eq!(plan.len(), 2);
    }
}
