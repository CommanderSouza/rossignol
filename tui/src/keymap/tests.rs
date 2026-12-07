use super::*;
use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyModifiers};

fn plain(c: char) -> Chord {
    Chord::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn ctrl(c: char) -> Chord {
    Chord::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

#[test]
fn korean_2set_keys_normalize_to_qwerty() {
    assert_eq!(plain('ㅂ'), plain('q'));
    assert_eq!(
        Chord::new(KeyCode::Char('ㅂ'), KeyModifiers::CONTROL),
        ctrl('q')
    );
    assert_eq!(
        Chord::new(KeyCode::Char('ㅣ'), KeyModifiers::SHIFT),
        plain('L')
    );
}

#[test]
fn default_bindings_are_conflict_free() {
    // A duplicate (context, chord) would silently shadow one action on lookup, and a
    // duplicate (context, action) would drop the earlier chord when the labels are collected.
    let mut by_chord = HashMap::new();
    let mut by_action = HashMap::new();
    for (ctx, action, chord) in default_bindings() {
        assert!(
            by_chord.insert((ctx, chord), action).is_none(),
            "{ctx:?}: `{}` bound twice",
            format_chord(chord)
        );
        assert!(
            by_action.insert((ctx, action), chord).is_none(),
            "{ctx:?} {action:?} bound twice"
        );
    }
}

#[test]
fn fixed_bindings_dispatch_with_common_fallback() {
    let km = KeyMap::default();
    assert_eq!(
        km.action(KeyContext::Player, plain(' ')),
        Some(Action::TogglePause)
    );
    assert_eq!(
        km.action(KeyContext::Player, plain('s')),
        Some(Action::OpenSearch)
    );
    // `s` returns from the results list to the query box.
    assert_eq!(
        km.action(KeyContext::SearchResults, plain('s')),
        Some(Action::FocusInput)
    );
    // Common navigation falls through into a list context.
    assert_eq!(
        km.action(
            KeyContext::Library,
            Chord::new(KeyCode::Up, KeyModifiers::NONE)
        ),
        Some(Action::MoveUp)
    );
    // A local binding wins over Common, and `context_action` does not fall back.
    assert_eq!(
        km.action(KeyContext::Library, plain('D')),
        Some(Action::DownloadAll)
    );
    assert_eq!(km.context_action(KeyContext::Library, plain('z')), None);
    assert_eq!(km.global_action(ctrl('q')), Some(Action::Quit));
}

#[test]
fn help_opens_with_question_mark_and_f1() {
    let km = KeyMap::default();
    assert_eq!(km.global_action(plain('?')), Some(Action::ToggleHelp));
    assert_eq!(
        km.global_action(Chord::new(KeyCode::F(1), KeyModifiers::NONE)),
        Some(Action::ToggleHelp)
    );
}

#[test]
fn text_inputs_edit_text_and_select_all() {
    let km = KeyMap::default();
    assert_eq!(
        km.text_edit_action(Chord::new(KeyCode::Left, KeyModifiers::CONTROL)),
        Some(Action::MoveCursorWordLeft)
    );
    assert_eq!(km.text_edit_action(plain('q')), None);
    assert_eq!(
        km.action(KeyContext::SearchInput, ctrl('a')),
        Some(Action::SelectAll)
    );
    // Ctrl+A isn't a typed character, so it won't leak into the field as text.
    assert!(!ctrl('a').is_typeable());
}
