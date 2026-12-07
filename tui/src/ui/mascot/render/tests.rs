
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::app::App;
use crate::ui::mascot::asset::MascotFrame;

static TEST_FRAMES: [MascotFrame; 3] = [
    MascotFrame {
        hold: 1,
        lines: &["."],
        style: MascotStyle::Accent,
    },
    MascotFrame {
        hold: 2,
        lines: &["+"],
        style: MascotStyle::Accent,
    },
    MascotFrame {
        hold: 1,
        lines: &["#"],
        style: MascotStyle::Accent,
    },
];

static LOOPED: MascotAsset = MascotAsset {
    name: "test_looped",
    width: 1,
    height: 1,
    fps: 3,
    looped: true,
    frames: &TEST_FRAMES,
};

static ONCE: MascotAsset = MascotAsset {
    name: "test_once",
    width: 1,
    height: 1,
    fps: 3,
    looped: false,
    frames: &TEST_FRAMES,
};

#[test]
fn frame_index_respects_hold() {
    assert_eq!(frame_index_for_tick(0, 3, &LOOPED), 0);
    assert_eq!(frame_index_for_tick(1, 3, &LOOPED), 1);
    assert_eq!(frame_index_for_tick(2, 3, &LOOPED), 1);
    assert_eq!(frame_index_for_tick(3, 3, &LOOPED), 2);
    assert_eq!(frame_index_for_tick(4, 3, &LOOPED), 0);
}

#[test]
fn frame_index_respects_30fps_app_tick_for_3fps_assets() {
    assert_eq!(frame_index_for_tick(0, 30, &LOOPED), 0);
    assert_eq!(frame_index_for_tick(9, 30, &LOOPED), 0);
    assert_eq!(frame_index_for_tick(10, 30, &LOOPED), 1);
    assert_eq!(frame_index_for_tick(29, 30, &LOOPED), 1);
    assert_eq!(frame_index_for_tick(30, 30, &LOOPED), 2);
    assert_eq!(frame_index_for_tick(40, 30, &LOOPED), 0);
}

#[test]
fn frame_index_respects_looped_false() {
    assert_eq!(frame_index_for_tick(99, 3, &ONCE), 2);
}

static MARGIN_FRAMES: [MascotFrame; 1] = [MascotFrame {
    hold: 1,
    lines: &["    ", " ab ", "    "],
    style: MascotStyle::Accent,
}];

static MARGIN: MascotAsset = MascotAsset {
    name: "test_margin",
    width: 4,
    height: 3,
    fps: 3,
    looped: true,
    frames: &MARGIN_FRAMES,
};

#[test]
fn blank_margins_leave_underlying_cells_alone() {
    let mut app = App::new(100);
    let backend = TestBackend::new(4, 3);
    let mut terminal = Terminal::new(backend).unwrap();
    let area = Rect {
        x: 0,
        y: 0,
        width: 4,
        height: 3,
    };
    terminal
        .draw(|frame| {
            let buf = frame.buffer_mut();
            for y in 0..3 {
                for x in 0..4 {
                    buf[(x, y)].set_symbol("z");
                }
            }
            assert!(render(frame, &app, area, &MARGIN).is_some());
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    let row = |y: u16| -> String { (0..4).map(|x| buffer[(x, y)].symbol()).collect() };
    assert_eq!(row(0), "zzzz", "all-blank rows must not paint");
    assert_eq!(row(1), "zabz", "only the inked span paints");
    assert_eq!(row(2), "zzzz");
    app.dirty = false;
}

#[test]
fn rect_outside_the_frame_is_refused() {
    let mut app = App::new(100);
    let backend = TestBackend::new(4, 3);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| {
            let area = Rect {
                x: 0,
                y: 2,
                width: 4,
                height: 3,
            };
            assert_eq!(render(frame, &app, area, &MARGIN), None);
        })
        .unwrap();
    app.dirty = false;
}

#[test]
fn small_area_does_not_render_or_panic() {
    let mut app = App::new(100);
    let backend = TestBackend::new(2, 2);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| {
            let area = Rect {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            };
            assert_eq!(render(frame, &app, area, &LOOPED), None);
        })
        .unwrap();
    app.dirty = false;
}
