use super::*;

fn open_audio_output_picker(app: &mut App) {
    app.open_settings();
    let settings = app.settings.as_mut().expect("settings open");
    settings.tab = SettingsTab::Playback;
    settings.row = settings
        .fields()
        .iter()
        .position(|field| *field == Field::AudioOutput)
        .expect("audio output row");
    let _ = app.settings_activate();
    assert!(app.overlays.audio_output_picker.is_some());
}

fn device(name: &str, description: &str) -> crate::player::AudioDevice {
    crate::player::AudioDevice {
        name: name.to_owned(),
        description: description.to_owned(),
    }
}

#[test]
fn hotplug_reorder_preserves_cursor_by_device_id() {
    let mut app = App::new(100);
    app.audio_devices.devices = vec![device("wasapi/a", "A"), device("wasapi/b", "B")];
    open_audio_output_picker(&mut app);
    app.overlays.audio_output_picker.as_mut().unwrap().selected = 2;

    app.replace_audio_output_devices(vec![device("wasapi/b", "B"), device("wasapi/a", "A")]);
    let picker = app.overlays.audio_output_picker.as_ref().unwrap();
    assert!(matches!(
        app.audio_output_rows()[picker.selected].kind,
        AudioOutputRowKind::Device(ref name) if name == "wasapi/b"
    ));
}

#[test]
fn mouse_single_click_only_focuses_double_click_applies_and_outside_closes() {
    let mut app = App::new(100);
    app.audio_devices.loading = false;
    app.audio_devices.devices = vec![device("coreaudio/42", "Speakers")];
    open_audio_output_picker(&mut app);

    let commands = click_target(&mut app, MouseTarget::AudioOutputRow(1));
    assert!(commands.is_empty(), "single click must only focus");
    assert_eq!(
        app.overlays.audio_output_picker.as_ref().unwrap().selected,
        1
    );
    let commands = double_click_target(&mut app, MouseTarget::AudioOutputRow(1));
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, Cmd::PlayerControl(_))),
        "double click must request a correlated player selection"
    );

    let _ = render_app_buffer(&app, 80, 24);
    let commands = app.update(Msg::MouseClick {
        col: 0,
        row: 0,
        multi: false,
    });
    assert!(commands.is_empty());
    assert!(app.overlays.audio_output_picker.is_none());
}

#[test]
fn detected_selection_persists_only_after_correlated_success_without_position_change() {
    let mut app = App::new(100);
    app.config.audio.mpv.output = Some("coreaudio".to_owned());
    app.audio_devices.devices = vec![device("coreaudio/42", "Speakers")];
    open_audio_output_picker(&mut app);
    let epoch = app.playback.position_epoch;

    let mut commands = app.request_audio_output_selection(
        Some("coreaudio/42".to_owned()),
        AudioOutputSelectionSource::Detected,
    );
    assert_eq!(app.config.audio.mpv.device, None);
    assert!(app.audio_devices.pending.is_none());
    admit_player_transition(&mut app, &mut commands);
    let pending = app.audio_devices.pending.clone().expect("admitted request");
    assert!(app.overlays.audio_output_picker.as_ref().unwrap().applying);
    assert_eq!(app.config.audio.mpv.device, None);

    let commands =
        app.finish_audio_device_selection(pending.correlation_id, pending.target, Ok(()));
    assert_eq!(app.config.audio.mpv.device.as_deref(), Some("coreaudio/42"));
    assert!(app.config.audio.mpv.output.is_none());
    assert!(app.config.audio.mpv.device_is_detected());
    assert!(app.overlays.audio_output_picker.is_none());
    assert_eq!(app.playback.position_epoch, epoch);
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, Cmd::Persist(PersistCmd::Config(_))))
    );
}

#[test]
fn failed_selection_keeps_saved_and_draft_values_for_retry() {
    let mut app = App::new(100);
    app.config
        .audio
        .mpv
        .set_manual_device(Some("wasapi/old".to_owned()));
    open_audio_output_picker(&mut app);

    let mut commands = app.request_audio_output_selection(
        Some("wasapi/new".to_owned()),
        AudioOutputSelectionSource::Manual,
    );
    admit_player_transition(&mut app, &mut commands);
    let pending = app.audio_devices.pending.clone().expect("admitted request");
    let commands = app.finish_audio_device_selection(
        pending.correlation_id,
        pending.target,
        Err("device open failed".to_owned()),
    );

    assert!(commands.is_empty());
    assert_eq!(app.config.audio.mpv.device.as_deref(), Some("wasapi/old"));
    assert_eq!(
        app.settings.as_ref().unwrap().draft.audio_mpv_device,
        "wasapi/old"
    );
    let picker = app.overlays.audio_output_picker.as_ref().unwrap();
    assert!(!picker.applying);
    assert!(
        picker
            .error
            .as_deref()
            .is_some_and(|error| error.contains("device open failed"))
    );
}

#[test]
fn missing_detected_preference_falls_back_for_session_without_overwriting_config() {
    let mut app = App::new(100);
    app.config
        .audio
        .mpv
        .set_detected_device("pipewire/usb".to_owned());
    let mut commands = app.on_audio_device_list(vec![device("pipewire/builtin", "Built-in")]);
    assert_eq!(app.config.audio.mpv.device.as_deref(), Some("pipewire/usb"));
    admit_player_transition(&mut app, &mut commands);
    let pending = app
        .audio_devices
        .pending
        .clone()
        .expect("fallback admitted");
    assert_eq!(pending.source, AudioOutputSelectionSource::SessionFallback);

    let commands =
        app.finish_audio_device_selection(pending.correlation_id, pending.target, Ok(()));
    assert!(commands.is_empty(), "session fallback is not persisted");
    assert_eq!(app.config.audio.mpv.device.as_deref(), Some("pipewire/usb"));
    assert_eq!(
        app.audio_devices.session_fallback_for.as_deref(),
        Some("pipewire/usb")
    );

    let commands = app.on_audio_device_list(vec![device("pipewire/usb", "USB DAC")]);
    assert!(
        commands.is_empty(),
        "hotplug must not surprise-switch mid-session"
    );
}
