
use super::*;

fn header(value: &str) -> String {
    format!(
        "[debug] JS runtimes: deno-2.9.7\n[debug] Plugin directories: {value}\n\nUsage: yt-dlp [OPTIONS] URL [URL...]\n"
    )
}

#[test]
fn a_header_without_the_line_is_unknown() {
    assert_eq!(parse_plugin_dirs(""), PluginDirs::Unknown);
    assert_eq!(
        parse_plugin_dirs("[debug] JS runtimes: none\nUsage: yt-dlp"),
        PluginDirs::Unknown
    );
}

#[test]
fn none_and_disabled_are_distinct() {
    assert_eq!(parse_plugin_dirs(&header("none")), PluginDirs::None);
    assert_eq!(
        parse_plugin_dirs(&header("none (disabled)")),
        PluginDirs::Disabled
    );
}

#[test]
fn a_provider_directory_is_recognized_by_name() {
    let dir = "/home/u/.config/yt-dlp/plugins/bgutil-ytdlp-pot-provider/yt_dlp_plugins";
    assert_eq!(
        parse_plugin_dirs(&header(&format!("/opt/other/yt_dlp_plugins, {dir}"))),
        PluginDirs::Provider(dir.to_owned())
    );
    let zip = "/home/u/yt-dlp-plugins/yt-dlp-getpot-wpc.zip/yt_dlp_plugins";
    assert_eq!(
        parse_plugin_dirs(&header(zip)),
        PluginDirs::Provider(zip.to_owned())
    );
}

#[test]
fn unrelated_names_do_not_count_as_a_provider() {
    assert_eq!(
        parse_plugin_dirs(&header(
            "/home/u/.config/yt-dlp/plugins/spotify-helper/yt_dlp_plugins, /usr/lib/python3/site-packages/yt_dlp_plugins"
        )),
        PluginDirs::Other(2)
    );
}
