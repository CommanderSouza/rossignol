
use super::*;

#[test]
fn parses_property_change() {
    let line = r#"{"event":"property-change","id":1,"name":"time-pos","data":12.5}"#;
    match parse_line(line) {
        Some(MpvIncoming::PropertyChange { id, name, value }) => {
            assert_eq!(id, Some(1));
            assert_eq!(name, "time-pos");
            assert_eq!(value.as_f64(), Some(12.5));
        }
        _ => panic!("expected property-change"),
    }
}

#[test]
fn parses_start_file() {
    assert!(matches!(
        parse_line(r#"{"event":"start-file","playlist_entry_id":17}"#),
        Some(MpvIncoming::StartFile {
            playlist_entry_id: Some(17)
        })
    ));
}

#[test]
fn parses_file_loaded() {
    assert!(matches!(
        parse_line(r#"{"event":"file-loaded","playlist_entry_id":17}"#),
        Some(MpvIncoming::FileLoaded {
            playlist_entry_id: Some(17)
        })
    ));
}

#[test]
fn parses_end_file() {
    let line = r#"{"event":"end-file","reason":"eof"}"#;
    match parse_line(line) {
        Some(MpvIncoming::EndFile {
            reason, file_error, ..
        }) => {
            assert_eq!(reason, "eof");
            assert!(file_error.is_none());
        }
        _ => panic!("expected end-file"),
    }
}

#[test]
fn parses_end_file_error_with_detail() {
    let line = r#"{"event":"end-file","reason":"error","file_error":"Failed to open"}"#;
    match parse_line(line) {
        Some(MpvIncoming::EndFile {
            reason, file_error, ..
        }) => {
            assert_eq!(reason, "error");
            assert_eq!(file_error.as_deref(), Some("Failed to open"));
        }
        _ => panic!("expected end-file"),
    }
}

#[test]
fn parses_explicit_idle_lifecycle_event() {
    assert!(matches!(
        parse_line(r#"{"event":"idle"}"#),
        Some(MpvIncoming::Idle)
    ));
}

#[test]
fn command_reply_parses() {
    let line = r#"{"error":"success","request_id":11}"#;
    match parse_line(line) {
        Some(MpvIncoming::CommandReply {
            request_id, error, ..
        }) => {
            assert_eq!(request_id, 11);
            assert_eq!(error, "success");
        }
        _ => panic!("expected command reply"),
    }
}

#[test]
fn command_reply_preserves_nested_cache_state_data() {
    let line = r#"{"error":"success","request_id":13,"data":{"raw-input-rate":42,"seekable-ranges":[{"start":0,"end":1},{"start":2,"end":3}]}}"#;
    match parse_line(line) {
        Some(MpvIncoming::CommandReply {
            request_id,
            data: Some(data),
            ..
        }) => {
            assert_eq!(request_id, 13);
            assert_eq!(data["raw-input-rate"], 42);
            assert_eq!(data["seekable-ranges"].as_array().map(Vec::len), Some(2));
        }
        _ => panic!("expected command reply with nested data"),
    }
}

#[test]
fn failed_command_reply_parses() {
    let line = r#"{"error":"invalid parameter","request_id":12}"#;
    match parse_line(line) {
        Some(MpvIncoming::CommandReply {
            request_id, error, ..
        }) => {
            assert_eq!(request_id, 12);
            assert_eq!(error, "invalid parameter");
        }
        _ => panic!("expected command reply"),
    }
}

#[test]
fn parses_playback_restart() {
    assert!(matches!(
        parse_line(r#"{"event":"playback-restart"}"#),
        Some(MpvIncoming::PlaybackRestart)
    ));
}

#[test]
fn blank_line_is_none() {
    assert!(parse_line("   ").is_none());
}

#[test]
fn builds_seek_absolute() {
    let s = cmd_seek_absolute(42.5, super::super::SeekPrecision::Exact, 12);
    let v: Value = serde_json::from_str(&s).unwrap();
    assert_eq!(v["command"][0], "seek");
    assert_eq!(v["command"][1], 42.5);
    assert_eq!(v["command"][2], "absolute");
    assert_eq!(v["request_id"], 12);
}

#[test]
fn interactive_seek_fails_closed_to_exact_until_accuracy_is_ship_eligible() {
    let s = cmd_seek_absolute(42.5, super::super::SeekPrecision::InteractiveFast, 13);
    let v: Value = serde_json::from_str(&s).unwrap();
    assert_eq!(v["command"], json!(["seek", 42.5, "absolute"]));
    assert_eq!(v["request_id"], 13);
}

#[test]
fn builds_set_property_string_and_number() {
    let af = cmd_set_property("af", &Value::from("dynaudnorm"), 20);
    let v: Value = serde_json::from_str(&af).unwrap();
    assert_eq!(v["command"][0], "set_property");
    assert_eq!(v["command"][1], "af");
    assert_eq!(v["command"][2], "dynaudnorm");
    assert_eq!(v["request_id"], 20);

    let speed = cmd_set_property("speed", &Value::from(1.25), 21);
    let v: Value = serde_json::from_str(&speed).unwrap();
    assert_eq!(v["command"][2], 1.25);
}

#[test]
fn builds_af_command() {
    let s = cmd_af_command("eq3", "gain", "5", 22);
    let v: Value = serde_json::from_str(&s).unwrap();
    assert_eq!(v["command"][0], "af-command");
    assert_eq!(v["command"][1], "eq3");
    assert_eq!(v["command"][2], "gain");
    assert_eq!(v["command"][3], "5");
    assert_eq!(v["request_id"], 22);
}

#[test]
fn builds_loadfile() {
    let s = cmd_loadfile("http://x/a.mp3", "replace", 11);
    let v: Value = serde_json::from_str(&s).unwrap();
    assert_eq!(v["command"][0], "loadfile");
    assert_eq!(v["command"][1], "http://x/a.mp3");
    assert_eq!(v["command"][2], "replace");
    assert_eq!(v["request_id"], 11);
}
