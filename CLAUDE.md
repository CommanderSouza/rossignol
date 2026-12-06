# Rossignol

A Linux-only terminal music player (Rust, ratatui). Fork of Yututui by Ochichan (MIT, notice kept in
`tui/LICENSE`); the project itself is GPL-3.0-or-later. Plays YouTube Music (yt-dlp + mpv), internet
radio (Radio Browser), an OpenSubsonic music server, and a local library; has lyrics, DJAI (Claude via
the `claude` CLI), autoplay, downloads, SponsorBlock and MPRIS. Desktop launcher: `rossignol -- <files>`.

## Layout

- `tui/` the crate (`rossignol` bin + lib, workspace member `tui/crates/yututui-core`, shared
  playback/sponsorblock/sleep-timer types). `tui/crates/{crossterm,ratatui-image}` are vendored forks:
  do not lint or edit them.
- `assets/` desktop entry template + icon; `packaging/arch/` PKGBUILD; `docs/screenshot.png`.
- `tui/docs/terminal-compatibility.md` terminal support matrix. `tui/tests/` integration tests.
- `tui/assets/clawd/build_mascot.py` generates `tui/src/ui/mascot/generated/clawd.rs` (DJAI mascot):
  `cd tui && python3 assets/clawd/build_mascot.py > src/ui/mascot/generated/clawd.rs`.

## Map of `tui/src`

- `main.rs`, `lib.rs` CLI entry and module list. `terminal_runtime/` startup + main loop
  (`runner.rs` wires the actors and the `App`); `tui.rs` + `tui/` terminal setup, keyboard protocol;
  `zoom.rs` text zoom (OSC 66 / DECDHL); `second_launch/` single-instance and file hand-off.
- `app/` the `App` state and reducers (Elm-style: `Msg` in, `Vec<Cmd>` out). `app/state.rs` and
  `app/types.rs` hold state and the `Msg`/`Cmd`/`Mode` types; `app/reducer.rs` is `App::update`;
  `keys.rs`, `mouse*.rs` input; per-area reducers (`player*.rs`, `library*.rs`, `search.rs`,
  `local*.rs`, `server*.rs`, `ai_reducer.rs`, `settings_reducer/`, `lyrics_control.rs`,
  `streaming_reducer.rs`, `media_reducer.rs`, `navigation.rs` for tab/music-source switching).
  Tests live in `app/tests/` (helpers in `support.rs`).
- `runtime/` + `runtime.rs` owner loop: runs `Cmd`s, talks to the actors, feeds results back
  as `Msg` (`runtime/dispatch.rs`). `daemon/` headless mode with its own engine (kept in lockstep
  with `App`, see `daemon/parity_tests.rs`); `remote/` control socket (`--remote`, `rossignol server ...` in `server_cli.rs`, `rossignol data ...` in `data_cli.rs`).
- `ui/` rendering: `ui/mod.rs` picks the screen, `ui/views/*` one file per screen (player, search,
  library, local, server_library, lyrics in `player_lyrics.rs`, ai, settings/, help, about),
  `ui/control_box/` transport bar and status line, `ui/layout.rs` size tiers, `ui/mascot/` Clawd,
  `theme.rs` Noctalia palette, `ui/anim/` animations.
- `player/` mpv control (spawn, IPC, guardian, cache, long-form seek); `queue/`, `queue.rs`.
- `api/` YouTube Music (`ytmusic/`) and Radio Browser (`radio_browser.rs`), `Song` model in
  `api/domain.rs`; `resolver.rs` stream URLs; `search_source.rs`; `station.rs`, `streaming/` local
  autoplay engine (Focused/Balanced/Discovery) and `why_djai.rs`.
- `open_subsonic/` OpenSubsonic client, proxy, publish, history; `scrobble/` is its play-report
  actor (not Last.fm); `local/` local library scan, index, find; `lyrics.rs` (sibling `.lrc`, then LRCLIB).
- `ai/` DJAI: spawns the `claude` CLI, tools, context. `media/` MPRIS (`mpris.rs`) and artwork.
- `download.rs`, `downloads.rs` yt-dlp + ffmpeg downloads into `~/Music/_downloads/`;
  `sponsorblock.rs`.
- `config.rs` + `config/` user config (serde, tolerant); `settings.rs` + `settings/` the Settings
  form fields and tabs; `keymap/` actions (`metadata.rs`), default chords (`defaults.rs`), parsing.
- Persistence: `persist.rs` + `persist/` journaled writes and recovery; `library.rs`, `playlists.rs`,
  `signals.rs`, `session.rs`, `personal_state/` (ledger with multi-device code, left as is),
  `data_export*`, `paths.rs` (config/data/cache dirs).
- `tools/` yt-dlp management (`rossignol tools ...`), `doctor/` diagnostics, `util/` helpers,
  `test_util/` test support.

## Build and test

Rust comes from mise, not pacman: if `cargo` is missing,
`PATH="$(dirname $(mise which cargo)):$PATH"`. Work from `tui/`.

- `cargo build --release --locked` (must stay warning-free)
- `cargo test --release --locked --lib` (about 10 s once built; all tests must pass)
- `cargo clippy --release --locked` (clean for our own code)
- Target one test: `cargo test --release --locked --lib <filter>`.
- Manual runs never touch the real profile. Use scratch dirs:
  `YTM_CONFIG_DIR=$d/c YTM_DATA_DIR=$d/d YTM_CACHE_DIR=$d/k XDG_RUNTIME_DIR=$d/r tui/target/release/rossignol`.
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

- Old config and state files must keep loading: serde ignores unknown fields (never add
  `deny_unknown_fields` to the config); removed settings just disappear on the next save.
- Keep on-disk and wire names even when they say yututui/ytt: `.ytt.json` download sidecars,
  `.ytt-tag-backup`, personal-data export kinds (`yututui_personal_data_export`, ...), digest salts,
  the `OperationOrigin::WebDav` serde tag, `StoreKind::RomanizedTitles`, all `YTM_*` / `YTM_TUI_*`
  env vars, `yututui-core` crate name.
- Keep Windows Terminal detection (`WT_SESSION`, Win32 input mode); it is used under WSL.
- Deleting a feature means deleting its code, settings, keymap actions, help text, docs and tests.
  No stubs, no `#[allow]`, no commented-out code.

## Conventions

- English only for code, comments, UI text and commits. No emojis in code or docs.
- Small logical commits with a message that says what and why; end with the `Co-Authored-By`
  trailer given by the session. Do not push unless asked. Credit upstream projects in the README
  `## Credits` section when borrowing from them.
- Tests use scratch folders and explicit paths, never real user data.
- Screenshots in the README come only from a demo-data run in a private headless session.
