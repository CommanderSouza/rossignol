
use super::*;

fn row(label: &str, selectable: bool) -> AudioOutputRow {
    AudioOutputRow {
        label: label.to_owned(),
        kind: AudioOutputRowKind::Manual,
        selectable,
    }
}

#[test]
fn selection_skips_unavailable_saved_row() {
    let rows = [
        row("auto", true),
        row("missing", false),
        row("manual", true),
    ];
    assert_eq!(stepped_selectable_row(&rows, 0, 1), 2);
    assert_eq!(stepped_selectable_row(&rows, 2, -1), 0);
}

#[test]
fn correlation_ids_start_at_one_and_never_emit_zero() {
    let mut runtime = AudioDeviceRuntime::default();
    assert_eq!(runtime.allocate_correlation_id(), 1);
    runtime.next_correlation_id = u64::MAX;
    assert_eq!(runtime.allocate_correlation_id(), u64::MAX);
    assert_eq!(runtime.allocate_correlation_id(), 1);
}

#[test]
fn display_sanitizer_drops_terminal_and_bidi_controls() {
    assert_eq!(
        sanitize_display_text("  USB\u{1b}[31m\u{202e} speaker\n"),
        "USB [31m speaker"
    );
    assert!(!safe_manual_char('\u{202e}'));
    assert!(safe_manual_char('가'));
}
