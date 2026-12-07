use super::*;

#[test]
fn a_missing_dir_below_a_file_is_not_writable() {
    let path = std::env::temp_dir().join(format!(
        "rossignol-doctor-file-anchor-{}",
        std::process::id()
    ));
    std::fs::write(&path, b"file").expect("write temp file");

    assert!(!dir_is_writable(&path.join("child")));

    let _ = std::fs::remove_file(path);
}

#[test]
fn privacy_path_redacts_home_prefix() {
    let Some(base) = directories::BaseDirs::new() else {
        return;
    };
    let path = base.home_dir().join(".config/rossignol/config.json");
    let display = privacy_path(&path);
    let home = base.home_dir().to_string_lossy();
    assert!(display.starts_with("~/"), "{display}");
    assert!(!display.contains(home.as_ref()));
}

#[test]
fn run_with_args_handles_help_terminal_json_and_bad_usage_without_full_doctor() {
    assert_eq!(run_with_args(&["--help".to_owned()]), 0);
    assert_eq!(
        run_with_args(&["privacy".to_owned(), "--help".to_owned()]),
        0
    );
    assert_eq!(
        run_with_args(&["terminal".to_owned(), "--help".to_owned()]),
        0
    );
    assert_eq!(
        run_with_args(&["terminal".to_owned(), "--json".to_owned()]),
        0
    );
    assert_eq!(run_with_args(&["--bogus".to_owned()]), 2);
}
