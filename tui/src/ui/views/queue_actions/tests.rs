
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::why_djai::WhyDjAiModel;

#[test]
fn provenance_adds_a_separate_action_without_stealing_delete_cells() {
    let mut app = App::new(50);
    app.why_djai.upsert(
        "track".to_owned(),
        WhyDjAiModel {
            slot: "Balanced".to_owned(),
            reasons: Vec::new(),
            confidence: None,
        },
    );
    let backend = TestBackend::new(14, 3);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| {
            render(frame, &app, Rect::new(2, 1, 10, 1), 3, "track", false);
        })
        .unwrap();

    assert_eq!(reserved_width(&app, "track"), 4);
    assert_eq!(app.hits.target_at(8, 1), Some(MouseTarget::QueueWhyDjAi(3)));
    assert_eq!(app.hits.target_at(9, 1), Some(MouseTarget::QueueWhyDjAi(3)));
    assert_eq!(app.hits.target_at(10, 1), Some(MouseTarget::QueueDel(3)));
    assert_eq!(app.hits.target_at(11, 1), Some(MouseTarget::QueueDel(3)));
}

#[test]
fn manual_rows_keep_only_the_delete_action() {
    let app = App::new(50);
    assert_eq!(reserved_width(&app, "manual"), 2);
}
