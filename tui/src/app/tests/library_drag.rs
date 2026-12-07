use super::*;

#[test]
fn library_mouse_drag_selects_range_then_delete_removes_it() {
    let mut app = App::new(100);
    app.library_mut()
        .toggle_favorite(&Song::remote("a", "ta", "x", "0:10"));
    app.library_mut()
        .toggle_favorite(&Song::remote("b", "tb", "x", "0:10"));
    app.library_mut()
        .toggle_favorite(&Song::remote("c", "tc", "x", "0:10")); // [c, b, a]
    app.mode = Mode::Library;
    app.library_ui.tab = LibraryTab::Favorites;

    // Render so the per-row hit rects are published.
    let backend = TestBackend::new(80, 20);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|f| crate::ui::render(f, &app)).unwrap();
    let row_rect = |i: usize| {
        app.hits
            .regions()
            .iter()
            .find(|b| b.target == MouseTarget::ListRow(i))
            .map(|b| b.rect)
            .expect("a rendered library row rect")
    };
    let r0 = row_rect(0);
    let r2 = row_rect(2);

    // Click row 0 (anchors the range), then drag onto row 2 (extends it).
    app.update(Msg::MouseClick {
        col: r0.x,
        row: r0.y,
        multi: false,
    });
    assert_eq!((app.library_ui.selected, app.library_ui.anchor), (0, 0));
    app.update(Msg::MouseDrag {
        col: r2.x,
        row: r2.y,
    });
    assert_eq!((app.library_ui.selected, app.library_ui.anchor), (2, 0));

    // Delete removes the whole selected 0..=2 range.
    app.update(Msg::Key(key(KeyCode::Delete)));
    assert!(app.library.favorites.is_empty());
}
