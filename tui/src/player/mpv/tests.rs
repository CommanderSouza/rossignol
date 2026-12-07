
use super::{shared_spawn_args, split_shell_like, structured_audio_args};
use crate::config::MpvAudioRuntimeConfig;
use std::path::Path;

#[test]
fn split_shell_like_matches_whitespace_for_simple_values() {
    assert_eq!(
        split_shell_like("--ao=null --volume=0"),
        ["--ao=null", "--volume=0"]
    );
    assert_eq!(split_shell_like("   a   b  "), ["a", "b"]);
    assert!(split_shell_like("").is_empty());
}

#[test]
fn split_shell_like_keeps_quoted_spaces_together() {
    assert_eq!(
        split_shell_like(r#"--ao-null-device="/My Music/x" --volume=0"#),
        ["--ao-null-device=/My Music/x", "--volume=0"]
    );
    assert_eq!(split_shell_like("--x='a b c'"), ["--x=a b c"]);
}

#[test]
fn structured_audio_args_prefer_device_and_enable_safe_fallback() {
    let audio = MpvAudioRuntimeConfig {
        output: Some("pipewire".to_owned()),
        device: Some("pipewire/42".to_owned()),
        cache_forward: "64MiB".to_owned(),
        cache_back: "16MiB".to_owned(),
        extra_args: vec!["--ao=null".to_owned()],
    };

    assert_eq!(
        structured_audio_args(&audio),
        [
            "--audio-fallback-to-null=yes",
            "--audio-device=pipewire/42",
            "--demuxer-max-bytes=64MiB",
            "--demuxer-max-back-bytes=16MiB",
        ]
    );
}

#[test]
fn structured_audio_args_include_output_only_without_device() {
    let audio = MpvAudioRuntimeConfig {
        output: Some("coreaudio".to_owned()),
        device: None,
        cache_forward: "32MiB".to_owned(),
        cache_back: "8MiB".to_owned(),
        extra_args: Vec::new(),
    };

    assert_eq!(
        structured_audio_args(&audio),
        [
            "--audio-fallback-to-null=yes",
            "--ao=coreaudio",
            "--demuxer-max-bytes=32MiB",
            "--demuxer-max-back-bytes=8MiB",
        ]
    );
}

#[test]
fn user_arguments_come_before_the_forced_audio_only_flags() {
    let audio = MpvAudioRuntimeConfig {
        output: None,
        device: None,
        cache_forward: "32MiB".to_owned(),
        cache_back: "8MiB".to_owned(),
        extra_args: vec!["--audio-client-name=rossignol".to_owned()],
    };
    let args = shared_spawn_args(
        "/tmp/primary.sock",
        Some(Path::new("/tmp/cookies.txt")),
        false,
        &audio,
        Some("--demuxer-lavf-o=timeout=10 --vid=auto --force-window=yes"),
    );

    assert!(args.contains(&"--audio-client-name=rossignol".to_owned()));
    assert!(args.contains(&"--demuxer-lavf-o=timeout=10".to_owned()));
    assert!(
        args.iter().position(|arg| arg == "--vid=auto").unwrap()
            < args.iter().position(|arg| arg == "--no-video").unwrap()
    );
    assert!(
        args.iter()
            .position(|arg| arg == "--force-window=yes")
            .unwrap()
            < args
                .iter()
                .position(|arg| arg == "--force-window=no")
                .unwrap()
    );
}
