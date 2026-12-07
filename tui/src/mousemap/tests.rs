
use super::*;
use crate::config::Config;

#[test]
fn defaults_cover_every_context_and_gesture() {
    let map = MouseMap::default();
    for context in MouseContext::ALL {
        assert_eq!(
            map.action(context, MouseGesture::RightClick),
            MouseAction::ContextMenu
        );
        assert_eq!(
            map.action(context, MouseGesture::RightDoubleClick),
            MouseAction::Activate
        );
    }
    assert!(map.to_overrides().is_empty());
    assert!(
        !allowed_actions(MouseContext::Queue, MouseGesture::RightClick)
            .contains(&MouseAction::Enqueue)
    );
    assert!(
        !allowed_actions(MouseContext::Search, MouseGesture::RightDoubleClick)
            .contains(&MouseAction::ContextMenu)
    );
}

#[test]
fn override_round_trip_stores_only_deviations() {
    let mut map = MouseMap::default();
    map.set(
        MouseContext::Search,
        MouseGesture::RightDoubleClick,
        MouseAction::Enqueue,
    )
    .unwrap();
    map.set(
        MouseContext::Library,
        MouseGesture::RightClick,
        MouseAction::Activate,
    )
    .unwrap();

    let overrides = map.to_overrides();
    assert_eq!(overrides.len(), 3);
    assert_eq!(
        overrides
            .get("search.right_double_click")
            .map(String::as_str),
        Some("enqueue")
    );
    assert_eq!(
        overrides.get("library.right_click").map(String::as_str),
        Some("activate")
    );
    assert_eq!(
        overrides
            .get("library.right_double_click")
            .map(String::as_str),
        Some("disabled")
    );
    assert_eq!(MouseMap::from_overrides(&overrides), map);
}

#[test]
fn malformed_unknown_and_disallowed_overrides_are_ignored() {
    let overrides = BTreeMap::from([
        ("broken".to_owned(), "activate".to_owned()),
        ("unknown.right_click".to_owned(), "disabled".to_owned()),
        ("search.unknown".to_owned(), "disabled".to_owned()),
        ("search.right_click".to_owned(), "unknown".to_owned()),
        ("queue.right_double_click".to_owned(), "enqueue".to_owned()),
        (
            "local.right_double_click".to_owned(),
            "context_menu".to_owned(),
        ),
    ]);
    assert_eq!(MouseMap::from_overrides(&overrides), MouseMap::default());
}

#[test]
fn direct_right_click_disables_and_blocks_double_click() {
    let mut map = MouseMap::default();
    map.set(
        MouseContext::Library,
        MouseGesture::RightClick,
        MouseAction::Enqueue,
    )
    .unwrap();
    assert_eq!(
        map.action(MouseContext::Library, MouseGesture::RightDoubleClick),
        MouseAction::Disabled
    );

    assert_eq!(
        map.set(
            MouseContext::Library,
            MouseGesture::RightDoubleClick,
            MouseAction::Activate,
        ),
        Err(MouseBindingError::DirectRightClickConflict {
            context: MouseContext::Library,
            right_click: MouseAction::Enqueue,
        })
    );
    map.set(
        MouseContext::Library,
        MouseGesture::RightClick,
        MouseAction::ContextMenu,
    )
    .unwrap();
    map.reset_binding(MouseContext::Library, MouseGesture::RightDoubleClick)
        .unwrap();
    assert_eq!(
        map.action(MouseContext::Library, MouseGesture::RightDoubleClick),
        MouseAction::Activate
    );

    assert!(matches!(
        map.set(
            MouseContext::Queue,
            MouseGesture::RightClick,
            MouseAction::Enqueue,
        ),
        Err(MouseBindingError::ActionNotAllowed { .. })
    ));
}

#[test]
fn config_defaults_and_json_round_trip_preserve_overrides() {
    let old: Config = serde_json::from_str("{}").unwrap();
    assert!(old.mouse_bindings.is_empty());
    assert_eq!(MouseMap::from_config(&old), MouseMap::default());

    let mut map = MouseMap::default();
    map.set(
        MouseContext::Search,
        MouseGesture::RightDoubleClick,
        MouseAction::Disabled,
    )
    .unwrap();
    let config = Config {
        mouse_bindings: map.to_overrides(),
        ..Config::default()
    };
    let json = serde_json::to_string(&config).unwrap();
    let restored: Config = serde_json::from_str(&json).unwrap();
    assert_eq!(MouseMap::from_config(&restored), map);
}
