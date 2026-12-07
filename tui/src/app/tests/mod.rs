//! Reducer/integration tests for `App`.
//! Domain tests live in small sibling modules; shared fixtures and command
//! assertions live in `support`.

use super::*;
use crossterm::event::{KeyEventKind, KeyEventState};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

mod support;
use support::*;
mod ab_loop;
mod ai;
mod artist_search;
mod audio_output;
mod audio_output_picker;
mod command_palette;
mod context_menu;
mod downloads;
mod keyboard;
mod keymap_conflicts;
mod library_core;
mod library_drag;
mod library_filter;
mod library_queue_actions;
mod local;
mod local_find;
mod lyrics_art_download;
mod lyrics_sync_controls;
mod mouse_player;
mod multi_select;
mod nav_mouse;
mod now_playing_overlay;
mod playback_auto_advance;
mod playback_settings;
mod player_controls;
mod player_intent_preflight;
mod playlist_search;
mod playlists;
mod queue_mutation_admission;
mod radio_mode;
mod radio_sync;
mod ratings_signals;
mod search_keys;
mod search_results;
mod selection_navigation;
mod settings_ui;
mod sleep_timer;
mod source_recovery;
mod sponsorblock;
mod startup_playback;
mod station_taste;
mod streaming_extend;
mod track_transitions;
mod transport_recovery;
