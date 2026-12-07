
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
