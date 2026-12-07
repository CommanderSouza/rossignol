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
fn builds_seek_absolute() {
    let s = cmd_seek_absolute(42.5, super::super::SeekPrecision::Exact, 12);
    let v: Value = serde_json::from_str(&s).unwrap();
    assert_eq!(v["command"][0], "seek");
    assert_eq!(v["command"][1], 42.5);
    assert_eq!(v["command"][2], "absolute");
    assert_eq!(v["request_id"], 12);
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
fn builds_loadfile() {
    let s = cmd_loadfile("http://x/a.mp3", "replace", 11);
    let v: Value = serde_json::from_str(&s).unwrap();
    assert_eq!(v["command"][0], "loadfile");
    assert_eq!(v["command"][1], "http://x/a.mp3");
    assert_eq!(v["command"][2], "replace");
    assert_eq!(v["request_id"], 11);
}
