
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::api::Song;
use crate::streaming::{TasteEdit, TasteOutcome};

fn render_text(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|f| render(f, app, f.area())).unwrap();
    let buffer = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn card_lists_a_ban_and_the_live_term_field() {
    let mut app = App::new(50);
    let song = Song::remote("vid", "Night Drive", "Nova", "3:00");
    assert_eq!(
        app.streaming
            .taste
            .apply(TasteEdit::ban_track(&song).expect("id")),
        TasteOutcome::Applied
    );
    app.overlays.station_card = Some(crate::app::StationCard {
        input: "jazz".to_owned(),
        ..crate::app::StationCard::default()
    });

    let text = render_text(&app, 80, 24);
    assert!(text.contains("Station"), "{text}");
    assert!(text.contains("Night Drive"), "{text}");
    assert!(text.contains("jazz"), "{text}");
    assert!(text.contains("more like jazz"), "{text}");
}
