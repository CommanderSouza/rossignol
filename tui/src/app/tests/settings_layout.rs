//! Settings layout regressions: nothing a focused row carries may become
//! unreachable at narrow or short sizes. Content taller than the screen must be reachable by
//! scrolling, so the helpers below walk every scroll offset and check each piece of text and
//! each action appears in some frame.

use super::*;

/// Every visible character in reading order, with whitespace, frame borders, and the list
/// scrollbar removed, so text that wrapped across rows reads as one run.
fn compact_text(buffer: &ratatui::buffer::Buffer) -> String {
    (0..buffer.area.height)
        .flat_map(|y| buffer_row(buffer, y).chars().collect::<Vec<_>>())
        .filter(|c| !c.is_whitespace() && !matches!(c, '│' | '█' | '┐' | '┘' | '─'))
        .collect()
}

fn compact(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// One rendered frame: its compact text and the mouse targets it published.
type Frame = (String, Vec<MouseTarget>);

fn frame(app: &App, width: u16, height: u16) -> Frame {
    let text = compact_text(&render_app_buffer(app, width, height));
    let targets = app
        .hits
        .regions()
        .iter()
        .map(|r| r.target.clone())
        .collect();
    (text, targets)
}

/// A position the Settings view reports between frames: scroll offset plus every selection
/// the input could move. Input that changes none of these has reached the end.
fn view_state(app: &App) -> (usize, usize) {
    (
        app.bridges.settings_scroll.offset(),
        app.settings.as_ref().map_or(0, |st| st.row),
    )
}

/// Render, then feed `input` repeatedly (rendering after each, as the real loop does) until
/// it stops changing the view, collecting every frame on the way.
fn frames_by_input(
    app: &mut App,
    width: u16,
    height: u16,
    mut input: impl FnMut(&mut App),
) -> Vec<Frame> {
    let mut frames = vec![frame(app, width, height)];
    for _ in 0..400 {
        let before = view_state(app);
        input(app);
        frames.push(frame(app, width, height));
        if view_state(app) == before {
            return frames;
        }
    }
    panic!("input never reached the end of the view");
}

fn press(code: KeyCode) -> impl FnMut(&mut App) {
    move |app: &mut App| {
        app.update(Msg::Key(key(code)));
    }
}

fn wheel(up: bool) -> impl FnMut(&mut App) {
    move |app: &mut App| {
        app.update(Msg::MouseScroll {
            up,
            col: 10,
            row: 6,
            ctrl: false,
        });
    }
}

/// Wheel all the way up, then all the way down, as a reader would.
fn frames_by_wheel(app: &mut App, width: u16, height: u16) -> Vec<Frame> {
    let mut frames = frames_by_input(app, width, height, wheel(true));
    frames.extend(frames_by_input(app, width, height, wheel(false)));
    frames
}

/// Assert every piece of `text` shows in some frame. Pieces are short enough that a wrap
/// boundary falls between two adjacent rows of one frame.
fn assert_reachable(frames: &[Frame], text: &str, context: &str) {
    let text: Vec<char> = compact(text).chars().collect();
    for piece in text.chunks(6) {
        let piece: String = piece.iter().collect();
        assert!(
            frames.iter().any(|(frame, _)| frame.contains(&piece)),
            "{context}: {piece:?} of {:?} never shown",
            text.iter().collect::<String>()
        );
    }
}

#[test]
fn narrow_djai_settings_show_the_sign_in_action_and_description() {
    let mut app = App::new(100);
    focus_settings_field(&mut app, SettingsTab::Ai, Field::DjAiSignIn);
    let text = compact_text(&render_app_buffer(&app, 40, 24));
    assert!(text.contains("Signin"));
    assert!(text.contains(&compact(Field::DjAiSignIn.description())));
}

#[test]
fn a_very_long_path_and_its_description_stay_reachable_at_narrow_sizes() {
    let path = format!(
        "/Users/someone/Music/Collections/Lossless/Archive/{}/Tail-Marker-End",
        "Very-Long-Folder-Name".repeat(12)
    );
    assert!(path.len() > 250);
    let mut app = App::new(100);
    focus_settings_field(&mut app, SettingsTab::General, Field::LocalMusicRoot);
    app.settings.as_mut().unwrap().draft.local_music_root = path.clone();
    for (width, height) in [(40, 24), (40, 16)] {
        for (how, frames) in [
            (
                "PageDown",
                frames_by_input(&mut app, width, height, press(KeyCode::PageDown)),
            ),
            ("wheel", frames_by_wheel(&mut app, width, height)),
        ] {
            let context = format!("{width}x{height} {how}");
            assert_reachable(&frames, &path, &context);
            assert_reachable(&frames, Field::LocalMusicRoot.description(), &context);
        }
        focus_settings_field(&mut app, SettingsTab::General, Field::LocalMusicRoot);
    }
}

#[test]
fn keyboard_focus_scrolls_the_detail_rows_into_view() {
    let mut app = App::new(100);
    // The last General field: its detail rows sit at the very end of the list.
    focus_settings_field(&mut app, SettingsTab::General, Field::ResetAll);
    let text = compact_text(&render_app_buffer(&app, 40, 24));
    assert!(
        text.contains(&compact(Field::ResetAll.description())),
        "{text}"
    );
}

#[test]
fn field_footer_names_the_scroll_keys() {
    let mut app = App::new(100);
    app.open_settings();
    // A field list that overflows names the page keys.
    focus_settings_field(&mut app, SettingsTab::General, Field::CookiesFile);
    let (text, _) = frame(&app, 100, 30);
    assert!(text.contains("PgUp/PgDnscroll"), "{text}");
}

#[test]
fn scrolled_off_cursor_is_revealed_before_any_action_and_targets_stay_aligned() {
    let mut app = App::new(100);
    focus_settings_field(
        &mut app,
        SettingsTab::General,
        Field::LocalMusicRootRecursive,
    );
    let row = app.settings.as_ref().unwrap().row;
    let before = app
        .settings
        .as_ref()
        .unwrap()
        .draft
        .local_music_root_recursive;
    let _ = frame(&app, 40, 16);
    // Scroll the toggle off screen, then press → : it must only come back into view.
    for _ in 0..3 {
        app.update(Msg::Key(key(KeyCode::PageDown)));
        let _ = frame(&app, 40, 16);
    }
    let (_, targets) = frame(&app, 40, 16);
    assert!(
        !targets.contains(&MouseTarget::SettingsChange { row, delta: 1 }),
        "the toggle should be off screen after PageDown"
    );
    app.update(Msg::Key(key(KeyCode::Right)));
    let (_, targets) = frame(&app, 40, 16);
    let st = app.settings.as_ref().unwrap();
    assert_eq!(st.row, row, "selection unchanged by scrolling");
    assert_eq!(
        st.draft.local_music_root_recursive, before,
        "hidden row not toggled"
    );
    assert!(targets.contains(&MouseTarget::SettingsChange { row, delta: 1 }));
    // Now visible, the same key acts on it.
    app.update(Msg::Key(key(KeyCode::Right)));
    assert_ne!(
        app.settings
            .as_ref()
            .unwrap()
            .draft
            .local_music_root_recursive,
        before
    );
}

#[test]
fn tab_switch_and_resize_after_scrolling_keep_the_view_sane() {
    let mut app = App::new(100);
    focus_settings_field(&mut app, SettingsTab::General, Field::CookiesFile);
    let _ = frame(&app, 40, 16);
    app.update(Msg::Key(key(KeyCode::PageDown)));
    app.update(Msg::Key(key(KeyCode::PageDown)));
    let _ = frame(&app, 40, 16);
    assert!(app.bridges.settings_scroll.offset() > 0);

    // A resize brings the scrolled-off cursor back.
    let (_, targets) = frame(&app, 60, 20);
    assert!(targets.contains(&MouseTarget::SettingsActivate(0)));

    // Switching tabs starts the next tab at its top, cursor visible.
    app.update(Msg::Key(key(KeyCode::PageDown)));
    app.update(Msg::Key(key(KeyCode::Tab)));
    let (text, targets) = frame(&app, 40, 16);
    assert_eq!(app.settings.as_ref().unwrap().tab, SettingsTab::Playback);
    assert!(text.contains("NowPlaying"), "{text}");
    assert!(targets.contains(&MouseTarget::SettingsChange { row: 0, delta: -1 }));
}

#[test]
fn help_key_opens_the_full_key_list_from_settings() {
    let mut app = App::new(100);
    app.open_settings();
    app.update(Msg::Key(key(KeyCode::Char('?'))));
    assert!(app.overlays.help_visible);
}

#[test]
fn narrow_footer_keeps_every_essential_hint() {
    let mut app = App::new(100);
    let tab = format!("Tab{}", compact("switch tab"));
    let quit = format!("q{}", compact("save + quit"));
    let edit = format!("Enter{}", "edit/toggle");
    let keys = format!("?{}", compact("all keys"));

    focus_settings_field(&mut app, SettingsTab::General, Field::Mouse);
    let mut cases: Vec<(&str, Vec<String>)> = vec![(
        "General",
        vec![edit.clone(), tab.clone(), quit.clone(), keys.clone()],
    )];
    let footer_of = |app: &App| {
        let buffer = render_app_buffer(app, 40, 24);
        // The footer is the last one or two rows above the bottom border; drop the frame
        // and collapse-toggle cells so a hint wrapped across the two rows reads as one run.
        compact(&format!(
            "{}{}",
            buffer_row(&buffer, 21),
            buffer_row(&buffer, 22)
        ))
        .chars()
        .filter(|c| !matches!(c, '│' | '▼' | '▲'))
        .collect::<String>()
    };
    // The export privacy warning is never cut short, even though it must wrap.
    focus_settings_field(&mut app, SettingsTab::General, Field::ExportPersonalData);
    let export = footer_of(&app);
    let warning = compact("unencrypted JSON · includes private listening history");
    assert!(export.contains(&warning), "{warning} in {export}");
    focus_settings_field(&mut app, SettingsTab::General, Field::Mouse);
    let general = footer_of(&app);
    for (name, needles) in cases.drain(..) {
        for needle in needles {
            assert!(general.contains(&needle), "{name}: {needle} in {general}");
        }
    }
}
