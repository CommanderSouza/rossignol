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
