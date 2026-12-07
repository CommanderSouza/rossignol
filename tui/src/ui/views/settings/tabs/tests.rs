
use super::*;

#[test]
fn wide_range_shows_every_tab() {
    assert_eq!(
        visible_range(SettingsTab::Ai.index(), 200),
        0..SettingsTab::ALL.len()
    );
}
