
use super::*;

#[test]
fn invalid_audio_still_returns_untagged_track_with_warning() {
    let path = PathBuf::from("/tmp/No Tags.mp3");
    let read = read_track(path.clone(), 99, 123);

    assert_eq!(read.track.path, path);
    assert_eq!(read.track.title, "No Tags");
    assert_eq!(read.track.file_size, 99);
    assert!(read.warning.is_some());
}

#[test]
fn split_people_handles_common_separators() {
    assert_eq!(
        split_people("A; B / C, D"),
        vec![
            "A".to_owned(),
            "B".to_owned(),
            "C".to_owned(),
            "D".to_owned()
        ]
    );
}
