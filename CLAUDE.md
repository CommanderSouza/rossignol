# Rossignol

A Linux-only terminal music player (Rust, ratatui). Fork of Yututui by Ochichan (MIT, notice kept in
`tui/LICENSE`); the project itself is GPL-3.0-or-later. Plays YouTube Music (yt-dlp + mpv), internet
radio (Radio Browser), and a local library; has lyrics, DJAI (Claude via
the `claude` CLI), autoplay, downloads, SponsorBlock and MPRIS. Desktop launcher: `rossignol -- <files>`.

## Layout

- `tui/` the crate (`rossignol` bin + lib, workspace member `tui/crates/rossignol-core`, shared
  playback/sponsorblock/sleep-timer types). `tui/crates/{crossterm,ratatui-image}` are vendored forks:
  do not lint or edit them.
- `assets/` desktop entry template + icon; `packaging/arch/` PKGBUILD; `docs/screenshot.png`.
- `tui/docs/terminal-compatibility.md` terminal support matrix. `tui/tests/` integration tests.
- `tui/assets/clawd/build_mascot.py` generates `tui/src/ui/mascot/generated/clawd.rs` (DJAI mascot):
  `cd tui && python3 assets/clawd/build_mascot.py > src/ui/mascot/generated/clawd.rs`.

## Map of `tui/src`

- `main.rs`, `lib.rs` CLI entry and module list. `terminal_runtime/` startup + main loop
  (`runner.rs` wires the actors and the `App`); `tui.rs` + `tui/` terminal setup, keyboard protocol;
  `zoom.rs` text zoom (OSC 66 / DECDHL); `instance.rs` single-instance guard and file hand-off to the running player (a Unix socket carrying only paths).
- `app/` the `App` state and reducers (Elm-style: `Msg` in, `Vec<Cmd>` out). `app/state.rs` and
  `app/types.rs` hold state and the `Msg`/`Cmd`/`Mode` types; `app/reducer.rs` is `App::update`;
  `keys.rs`, `mouse*.rs` input; per-area reducers (`player*.rs`, `library*.rs`, `search.rs`,
  `local*.rs`, `ai_reducer.rs`, `settings_reducer/`, `lyrics_control.rs`,
  `streaming_reducer.rs`, `media_reducer.rs`, `navigation.rs` for tab/music-source switching).
  Reducer tests live in `app/tests/` (helpers in `support.rs`).
- `runtime/` + `runtime.rs` owner loop: runs `Cmd`s, talks to the actors, feeds results back
  as `Msg` (`runtime/dispatch.rs`).
- `ui/` rendering: `ui/mod.rs` picks the screen, `ui/views/*` one file per screen (player, search,
  library, local, lyrics in `player_lyrics.rs`, ai, settings/, help, about),
  `ui/control_box/` transport bar and status line, `ui/layout.rs` size tiers, `ui/mascot/` Clawd,
  `theme.rs` the fixed Noctalia palette (ANSI colors, no presets or overrides), `ui/anim/` animations
  (always on, fixed at 60 fps; no toggles, no config section).
- `player/` mpv control (spawn, IPC actor, guardian, recovery, audio output); `queue/`, `queue.rs`.
- `api/` YouTube Music (`ytmusic/`) and Radio Browser (`radio_browser.rs`), `Song` model in
  `api/domain.rs`; `resolver.rs` stream URLs; `search_source.rs`; `station.rs`, `streaming/` local
  autoplay engine (Focused/Balanced/Discovery) and `why_djai.rs`.
- `local/` local library scan, index, find; `lyrics.rs` (sibling `.lrc`, then LRCLIB).
- `ai/` DJAI: spawns the `claude` CLI, tools, context. `media/` MPRIS (`mpris.rs`) and artwork.
- `download.rs`, `downloads.rs` yt-dlp + ffmpeg downloads into `~/Music/_downloads/`;
  `sponsorblock.rs`.
- `config.rs` + `config/` user config (serde, tolerant); `settings.rs` + `settings/` the Settings
  form fields, laid out as the General, Playback and DJAI sections of one scrolling page (no
  tabs); `keymap/` actions (`metadata.rs`) and the fixed chord table (`defaults.rs`). Hotkeys and
  mouse gestures are not configurable: no rebinding UI, no `keybindings` config key.
- `ui/views/sidebar.rs` the numbered left-hand list shared by Collection (`library.rs`) and the
  Local Library (`local.rs`): 18 columns from 72 columns up, Tab swaps focus between sidebar and
  list, number keys and clicks pick an entry.
- Persistence: `persist.rs` + `persist/` journaled writes and recovery; `library.rs`, `playlists.rs`,
  `signals.rs`, `session.rs`, `personal_state/` (single-device ledger behind history, likes, playlists, bookmarks, resume points, DJ presets),
  `paths.rs` (config/data/cache dirs).
- `tools.rs` builds the system `yt-dlp` and `mpv` commands from `PATH` (JS runtime, cookies, failure
  classification, mpv ytdl options); `doctor/` diagnostics, `util/` helpers, `test_util/` test support.
- `listening/` and `app/listening_ui*`: bookmarks, resume points and DJ presets (Ctrl+B).

## Build and test

Rust comes from mise, not pacman: if `cargo` is missing,
`PATH="$(dirname $(mise which cargo)):$PATH"`. Work from `tui/`.

- `cargo build --release --locked` (must stay warning-free)
- `cargo test --release --locked --lib` (about 10 s once built; all tests must pass)
- `cargo clippy --release --locked --all-targets` (clean for our own code)
- Target one test: `cargo test --release --locked --lib <filter>`.
- Manual runs never touch the real profile. Use scratch dirs:
  `ROSSIGNOL_CONFIG_DIR=$d/c ROSSIGNOL_DATA_DIR=$d/d ROSSIGNOL_CACHE_DIR=$d/k XDG_RUNTIME_DIR=$d/r tui/target/release/rossignol`.
  Never run the installed `/usr/bin/rossignol` against `~/.config/rossignol`, `~/.local/share/rossignol`
  or `~/.cache/rossignol`.

## Packaging (Arch)

Rust is not a pacman package, so put mise's cargo on PATH first.
1. From the repo root: `git archive --prefix=rossignol-<ver>/ -o packaging/arch/rossignol-<ver>.tar.gz HEAD`
   (version from `packaging/arch/PKGBUILD` and `tui/Cargo.toml`; keep them equal).
2. `PKGDEST=<dir> makepkg -D packaging/arch -Cfd` (builds with `--frozen`, so `Cargo.lock` must be
   committed and current).
3. Install with the exact `sudo pacman -U <dir>/rossignol-<ver>-1-x86_64.pkg.tar.zst` (Ricardo runs it).
`packaging/arch/{src,pkg,*.tar.*}` are build leftovers and git-ignored.

## Compatibility rules

- No code exists only to read data written by removed features. serde ignores unknown fields
  (never add `deny_unknown_fields` to the config); removed settings disappear on the next save.
- Names are Rossignol's only: env vars are `ROSSIGNOL_*`, markers and sidecars are `.rossignol-*`
  and `.rossignol.json`, the crate is `rossignol-core`. The upstream name appears only in the README
  Credits, the About card ("Based on") and `LICENSE.yututui` in the package.
- One way to do each thing: a removed option leaves no setting, config key, UI row, help text,
  keymap action, test or code path behind (fixed behavior: hotkeys and right-click gestures, always-on mouse, album art at 768 px,
  OS media controls, wheel volume; no crossfade, no audio backend choice, no long-form seek cache).
- Keep Windows Terminal detection (`WT_SESSION`, Win32 input mode); it is used under WSL.
- Deleting a feature means deleting its code, settings, keymap actions, help text, docs and tests.
  No stubs, no `#[allow]`, no commented-out code.

## Conventions

- English only for code, comments, UI text and commits. No emojis in code or docs.
- Small logical commits with a message that says what and why; end with the `Co-Authored-By`
  trailer given by the session. Do not push unless asked. Credit upstream projects in the README
  `## Credits` section when borrowing from them.
- Tests use scratch folders and explicit paths, never real user data.
- Test files: a source file never holds its tests. `foo.rs` declares `#[cfg(test)] mod tests;` and the
  tests live in `foo/tests.rs` (for `mod.rs`, `lib.rs` and `main.rs` the file is `tests.rs` next to
  it); extra test modules are `foo/<name>.rs`. No `#[path]` attributes, tests keep private access as
  child modules. Integration tests are in `tui/tests/`.
- Tests cover behaviour, not layout: queue and playback control, saving and loading with crash
  safety, hotkeys, streaming picks, search, downloads, MPRIS, config, the
  single-instance hand-off. Do not add tests that pin rendered text, styling, widths or animation
  frames, tests of private helpers already covered by a behaviour test, or large table fixtures; one
  representative case per behaviour is enough. Remove test-only helpers when their last test goes.
- Screenshots in the README come only from a demo-data run in a private headless session.
