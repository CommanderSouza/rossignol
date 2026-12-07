
use super::*;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

#[test]
fn setup_card_is_keyboard_modal_and_can_be_deferred() {
    let mut app = App::new(50);
    app.show_tool_setup(ToolSetupContext::Startup, vec!["mpv"]);
    let cmds = app.on_key_tool_setup(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(cmds.is_empty());
    assert!(app.tool_setup.is_none());
}

#[test]
fn setup_card_renders_buttons_and_survives_tiny_frames() {
    let mut app = App::new(50);
    app.show_tool_setup(ToolSetupContext::Startup, vec!["mpv", "yt-dlp"]);
    let backend = TestBackend::new(100, 24);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| crate::ui::render(frame, &app))
        .unwrap();
    assert!(
        app.hits
            .regions()
            .iter()
            .any(|region| region.target == MouseTarget::ToolSetupRetry)
    );
    let backend = TestBackend::new(20, 4);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| crate::ui::render(frame, &app))
        .unwrap();
}
