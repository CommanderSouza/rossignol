# Rossignol

Rossignol is a small, independent native Wayland music player for the Noctalia
desktop. Its name is French for the nightingale. The icon pairs an indigo record
and lavender rim with a warm gold note, alongside Lucarne, Lueur, Veilleuse and Luciole.

![Rossignol](docs/screenshot.png)

Rossignol uses the pinned C++23 Noctalia UI toolkit from Luciole for rendering and
controls, GStreamer for playback and TagLib for tags. It uses Wayland, EGL/OpenGL ES
and GLib/GIO directly, without GTK or Qt. The Wayland and desktop-entry ID is
`local.rossignol.Player`.

## Build and run

On Arch or CachyOS, see the dependencies in [`packaging/arch/PKGBUILD`](packaging/arch/PKGBUILD).
Meson verifies the pinned Luciole source archive on first setup.

```sh
meson setup build
meson compile -C build
meson test -C build --print-errorlogs
./build/rossignol [FILE|FOLDER...]
```

Files and folders given on the command line are added to the playlist and the first
one starts playing. If Rossignol is already running, a new launch hands its files to
the open window instead of starting a second player.

To add music from the window, drag files or folders onto it (for example from
Luciole), or use the desktop FileChooser portal.
On Umbriel this can be [Luciole's chooser](https://docs.noctalia.dev/luciole/user/file-picker/).

## Playing

The left pane shows the album art, the track, a live spectrum, the seek bar and the
transport controls. Narrow windows stack it above the playlist. Album art comes from
the file's embedded front cover, or from `cover`, `folder` or `front` images next to it.

The playlist keeps every track you add. Double-click or press Enter to play a track,
Delete removes it, and Alt+↑/↓ moves it. **Filter** (Ctrl+F) narrows the list by
title, artist, album or file name. The main menu sorts by album, title or file name,
reverses the order, removes files that no longer exist and clears the playlist.

Tracks follow each other without gaps. **Shuffle** plays every track once in a random
order; **Repeat** cycles through off, playlist and track.

| Shortcut | Action |
| --- | --- |
| `Space`, `X` / `C` | Play / pause |
| `Z` / `B`, `Ctrl+←` / `Ctrl+→` | Previous / next track |
| `V` | Stop |
| `←` / `→`, `Shift+←` / `Shift+→` | Seek 5 s / 30 s |
| `+` / `−`, `Ctrl+↑` / `Ctrl+↓` | Volume |
| `M` | Mute |
| `S` / `R` | Shuffle / repeat |
| `↑` / `↓`, `Enter` | Select / play track |
| `Alt+↑` / `Alt+↓` | Move track |
| `Delete` | Remove track |
| `Ctrl+L` | Show the playing track |
| `Ctrl+F` | Filter |
| `Ctrl+O` / `Ctrl+Shift+O` | Add files / add folder |
| `F1` / `F10` / `F11` | Shortcuts / main menu / fullscreen |
| `Ctrl+W` or `Ctrl+Q` | Close the window |

The playlist, the current track and position, volume, shuffle, repeat and the
spectrum setting are kept in `$XDG_STATE_HOME/rossignol/session.json`
(`~/.local/state/rossignol/session.json` by default). Rossignol restores them paused.

## Media keys and the shell

Rossignol is an MPRIS player (`org.mpris.MediaPlayer2.rossignol`), so Noctalia's media
widget, media keys and `playerctl` control it and show the cover. Embedded covers are
copied to `$XDG_CACHE_HOME/rossignol/covers` for that and cleared on every start.

## Noctalia colors

To follow your desktop theme, enable **Luciole** under **Noctalia → Settings →
Templates**. Rossignol reads `$XDG_CONFIG_HOME/luciole/colors.toml`
(`~/.config/luciole/colors.toml` by default) and updates automatically. Without
that file it uses Luciole's built-in dark palette.

## Arch and CachyOS package

The native `rossignol` package installs the launcher, icon and the audio MIME types
for **Open With**. It does not change your default music player.

## Build the Arch/CachyOS package

From the project root, create the local source archive and run `makepkg`:

```sh
tar -czf packaging/arch/rossignol-0.1.0.tar.gz --transform='s,^,rossignol-0.1.0/,' \
  meson.build src assets subprojects/luciole.wrap subprojects/packagefiles tests LICENSE README.md
makepkg -D packaging/arch
```

The recipe takes Rossignol's source from this local archive and verifies the
downloaded Luciole toolkit against its pinned checksum.
