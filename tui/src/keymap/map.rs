use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyModifiers};

use super::{Action, Chord, KeyContext, default_bindings, format_chord};

/// The resolved keybindings: chord → action (for dispatch) and action → chord (for
/// rendering hints), both keyed by context.
#[derive(Debug, Clone)]
pub struct KeyMap {
    bindings: HashMap<(KeyContext, Chord), Action>,
    labels: HashMap<(KeyContext, Action), Chord>,
}

impl Default for KeyMap {
    fn default() -> Self {
        Self::build()
    }
}

impl KeyMap {
    /// Build from a context/action → chord table, deriving the reverse lookup.
    fn from_labels(labels: HashMap<(KeyContext, Action), Chord>) -> Self {
        let mut bindings = HashMap::with_capacity(labels.len());
        for (&(ctx, action), &chord) in &labels {
            bindings.insert((ctx, chord), action);
        }
        // Besides `?`, offer the family help key.
        let help = (KeyContext::Global, Action::ToggleHelp);
        let f1 = Chord::new(KeyCode::F(1), KeyModifiers::NONE);
        if labels.get(&help) == Some(&Chord::new(KeyCode::Char('?'), KeyModifiers::NONE))
            && !bindings.keys().any(|(_, chord)| *chord == f1)
        {
            bindings.insert((KeyContext::Global, f1), Action::ToggleHelp);
        }
        KeyMap { bindings, labels }
    }

    fn build() -> Self {
        let mut labels: HashMap<(KeyContext, Action), Chord> = default_bindings()
            .into_iter()
            .map(|(c, a, ch)| ((c, a), ch))
            .collect();
        // The Player search key also focuses the query box from results, as an unlisted
        // binding. The advertised binding is SearchInput/SearchResults FocusPrev (Shift+Tab).
        if let Some(&chord) = labels.get(&(KeyContext::Player, Action::OpenSearch)) {
            labels.insert((KeyContext::SearchResults, Action::FocusInput), chord);
        }
        Self::from_labels(labels)
    }

    /// Resolve the action bound to `chord` in `ctx`, falling back to the shared `Common`
    /// navigation bindings. Used by the per-screen key handlers.
    pub fn action(&self, ctx: KeyContext, chord: Chord) -> Option<Action> {
        self.bindings
            .get(&(ctx, chord))
            .or_else(|| self.bindings.get(&(KeyContext::Common, chord)))
            .copied()
    }

    /// Resolve only bindings declared directly on `ctx`, without the shared `Common`
    /// fallback. Text/list hybrids use this when a context-specific key intentionally
    /// shadows a common navigation key.
    pub fn context_action(&self, ctx: KeyContext, chord: Chord) -> Option<Action> {
        self.bindings.get(&(ctx, chord)).copied()
    }

    /// Resolve a `Global` action (help, streaming), independent of the active screen.
    pub fn global_action(&self, chord: Chord) -> Option<Action> {
        self.bindings.get(&(KeyContext::Global, chord)).copied()
    }

    /// Resolve the shared text-editing command before a focused editor considers typed input.
    /// Text fields capture their keyboard while active, so this deliberately bypasses a
    /// screen-specific binding that would otherwise shadow the Common editing action.
    pub fn text_edit_action(&self, chord: Chord) -> Option<Action> {
        self.bindings
            .get(&(KeyContext::Common, chord))
            .copied()
            .filter(|action| {
                matches!(
                    action,
                    Action::DeleteChar
                        | Action::DeleteWord
                        | Action::MoveCursorLeft
                        | Action::MoveCursorRight
                        | Action::MoveCursorWordLeft
                        | Action::MoveCursorWordRight
                )
            })
    }

    /// The chord bound to `action` in `ctx`, formatted for the current display mode.
    pub fn label_for_display(&self, ctx: KeyContext, action: Action) -> String {
        let chord = self
            .labels
            .get(&(ctx, action))
            .or_else(|| self.labels.get(&(KeyContext::Common, action)))
            .or_else(|| self.labels.get(&(KeyContext::Global, action)))
            .copied();
        chord.map_or_else(|| "?".to_owned(), format_chord)
    }

    /// The chord bound to `(ctx, action)`, if any.
    pub fn chord(&self, ctx: KeyContext, action: Action) -> Option<Chord> {
        self.labels.get(&(ctx, action)).copied()
    }
}
