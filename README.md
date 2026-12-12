# Rossignol

Rossignol is an audio-only terminal player in the Noctalia app family. It brings YouTube Music, internet radio, and your local files into one interface and one playback queue. It is based on [Yututui](https://github.com/Ochichan/Yututui). *Rossignol* is French for nightingale.

![Rossignol](docs/screenshot.png)

## Build and run

Install Rust, OpenSSL development headers, mpv, yt-dlp, and FFmpeg through your distro. Rossignol runs the `yt-dlp` and `mpv` found on `PATH`, so keep yt-dlp current with your package manager. The desktop launcher uses Kitty with the `local.rossignol.Player` app ID for its own app entry and dock icon.

```sh
cargo build --locked --release --manifest-path tui/Cargo.toml --bin rossignol
./tui/target/release/rossignol
```

- **Search:** Choose `YT` for regular YouTube, `YTM` for the YouTube Music catalog, or `RAD` for Radio Browser. In `YTM`, click the category chip or press `Ctrl+P` to cycle **Songs**, **Artists**, **Albums**, and **Playlists**. Songs returns catalog tracks without music-video results; search by track, artist, or album name. Press `Enter` on an album or playlist to replace the queue and start from the first track, or on an artist to browse their releases. Station likes and history are under **Collection**.
- **Local Library:** Opens on Tracks and refreshes its index automatically. Browse albums, artists, genres, folders and smart lists, or use Filters for collection-wide search. Press `F8` for scan errors. The defaults are `~/Music` for the library, `~/Music/_downloads/` for downloads, and `~/.config/rossignol/cookies.txt` for cookies (under `$XDG_CONFIG_HOME` if set). Explicit paths in Settings take precedence. `rossignol -- track.flac music-folder` opens audio files or recursively finds tracks in a folder in a separate player.
- **Opening files:** `rossignol -- track.flac folder/` plays the files or folders. If Rossignol is already running, they play there instead and the new launch exits. `--new-instance` starts a separate, read-only player.
- **Lyrics:** Open the tab after Now Playing or press `Shift+L` on the player. Rossignol checks for a sibling `.lrc` file first, then looks for synced lyrics on LRCLIB.

| Key | Action |
| --- | --- |
| `s` | Open search |
| `Tab` | Open the search source menu |
| `Ctrl+P` | Cycle YouTube Music search categories |
| `/` | Filter a list |
| `↑` / `↓`, `Enter` | Select and activate |
| `Space` | Play / pause on the player screen |
| `?` / `F1` | Help for the current screen |
| `F2` | About |
| `Ctrl+Q` | Quit |

Linux media keys can control `org.mpris.MediaPlayer2.rossignol`. Rossignol uses the **Noctalia** palette, drawn with the terminal's ANSI colors, and its animations are always on. Profile data is under `rossignol` in the XDG config, data, and cache directories. Local folders can be reindexed; the previous Wayland app's playlist and playback position are not imported.

## DJAI

Press `g` to open DJAI, a playback assistant that runs on your Claude subscription through [Claude Code](https://claude.com/claude-code). In **Settings → DJAI**, press Enter on **Sign in** to open `claude auth login` in a separate terminal; an existing Claude Code sign-in also works. Submitting a prompt sends it with relevant playback context; Claude Code owns authentication. Clawd, the Claude Code character, keeps you company on the DJAI screen: he dances while music plays and looks around while DJAI is thinking.

Enable **Settings → Playback → Autoplay** to keep listening after the queue runs out. Rossignol ranks related tracks locally; **Settings → DJAI → Curating style** controls how closely it follows the current track: Focused, Balanced, or Discovery.

Rossignol plays audio only, including tracks from YouTube Music.

## Arch package

```sh
tar -czf packaging/arch/rossignol-0.9.5.tar.gz \
  --transform='s,^,rossignol-0.9.5/,' --exclude=tui/target \
  tui assets/local.rossignol.Player.desktop.in assets/local.rossignol.Player.svg LICENSE README.md
PKGDEST="$PWD/dist" makepkg -D packaging/arch -Cf
```

## License

Rossignol is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License, version 3 or (at your option) any later version. See [LICENSE](LICENSE). The Yututui sources keep their MIT notice in [`tui/LICENSE`](tui/LICENSE), and the vendored crates keep theirs in `tui/crates/`. Code from other projects keeps its original license; see Credits.

## Credits

Thanks to these open source projects:

- [Yututui](https://github.com/Ochichan/Yututui) by Ochichan (MIT): Rossignol is a fork of it. The Rust sources were imported from [Yututui `3f7423e`](https://github.com/Ochichan/Yututui/tree/3f7423ed2c012cfa410c42a412e7d10e384d4a30). See the upstream [manual](https://github.com/Ochichan/Yututui/blob/3f7423ed2c012cfa410c42a412e7d10e384d4a30/MANUAL.md) for additional controls and features. Its MIT notice is in [`tui/LICENSE`](tui/LICENSE).
- [crossterm](https://github.com/crossterm-rs/crossterm) and [ratatui-image](https://github.com/ratatui/ratatui-image) (MIT): vendored in `tui/crates/`.
- [mpv](https://mpv.io) (GPL-2.0-or-later) and [yt-dlp](https://github.com/yt-dlp/yt-dlp) (Unlicense): playback and streaming.
- [LRCLIB](https://lrclib.net): the synced lyrics database. Noctalia's Lyrics plugin was the reference for the lyrics lookup order.
- [Radio Browser](https://www.radio-browser.info): the internet radio station directory.
