# Rossignol

Rossignol is an audio-only terminal player in the Noctalia app family. It brings YouTube Music, internet radio, a music server, and your local files into one interface and one playback queue. It is based on [Yututui](https://github.com/Ochichan/Yututui). *Rossignol* is French for nightingale.

![Rossignol](docs/screenshot.png)

## Build and run

Install Rust, OpenSSL development headers, mpv, yt-dlp, FFmpeg, and Cava through your distro. The desktop launcher uses Kitty with the `local.rossignol.Player` app ID for its own app entry and dock icon.

```sh
cargo build --locked --release --manifest-path tui/Cargo.toml --bin rossignol
./tui/target/release/rossignol
```

- **Search:** Use the source dropdown (`YT` or `RAD`) to switch between YouTube Music and the Radio Browser directory. Station likes and history are under **Collection**.
- **Music Server:** Configure an OpenSubsonic-compatible server in **Settings → Music Server**. The main tab appears once a server is saved. Jellyfin requires a Subsonic-compatible bridge.
- **Local Library:** Opens on Tracks and refreshes its index automatically. Browse albums, artists, genres, folders and smart lists, or use Filters for collection-wide search. Press `F8` for scan errors. The defaults are `~/Music` for the library, `~/Music/_downloads/` for downloads, and `~/.config/rossignol/cookies.txt` for cookies (under `$XDG_CONFIG_HOME` if set). Explicit paths in Settings take precedence. `rossignol -- track.flac music-folder` opens audio files or recursively finds tracks in a folder in a separate player.
- **Lyrics:** Open the tab after Now Playing or press `Shift+L` on the player. Rossignol checks for a sibling `.lrc` file first, then looks for synced lyrics on LRCLIB.
- **Audio spectrum:** Turn it on in **Settings → Graphics → Audio spectrum**. Cava reads the default desktop playback monitor while Now Playing is visible and a track is playing. The spectrum can include audio from other apps using the same output.

| Key | Action |
| --- | --- |
| `s` | Open search |
| `/` | Filter a list |
| `↑` / `↓`, `Enter` | Select and activate |
| `Space` | Play / pause on the player screen |
| `?` / `F1` | Help for the current screen |
| `F2` | About |
| `Ctrl+Q` | Quit |

Linux media keys can control `org.mpris.MediaPlayer2.rossignol`. New profiles start with the **Noctalia** theme, which uses the terminal's ANSI colors. Profile data is under `rossignol` in the XDG config, data, and cache directories. Local folders can be reindexed; the previous Wayland app's playlist and playback position are not imported.

## DJAI

Press `g` to open DJAI, a playback assistant that runs on your Claude subscription through [Claude Code](https://claude.com/claude-code). In **Settings → DJAI**, press Enter on **Sign in** to open `claude auth login` in a separate terminal; an existing Claude Code sign-in also works. Submitting a prompt sends it with relevant playback context; Claude Code owns authentication. Clawd, the Claude Code character, keeps you company on the DJAI screen: he dances while music plays and looks around while DJAI is thinking.

Enable **Settings → Playback → Autoplay** to keep listening after the queue runs out. Rossignol ranks related tracks locally; **Settings → DJAI → Curating style** controls how closely it follows the current track: Focused, Balanced, or Discovery.

Rossignol plays audio only, including tracks from YouTube Music.

## Sync

**Sync** is optional encrypted WebDAV sync for personal data such as playlists, ratings, radio favorites, bookmarks, and resume points. **Personal state** configures the sync store and lets you run sync; **Devices & recovery** pairs or revokes devices and manages recovery. Audio files and Music Server setup are separate.

## Arch package

```sh
tar -czf packaging/arch/rossignol-0.7.1.tar.gz \
  --transform='s,^,rossignol-0.7.1/,' --exclude=tui/target \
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
- [Cava](https://github.com/karlstav/cava) (MIT): the audio spectrum.
- [LRCLIB](https://lrclib.net): the synced lyrics database. Noctalia's Lyrics plugin was the reference for the lyrics lookup order.
- [Radio Browser](https://www.radio-browser.info): the internet radio station directory.
