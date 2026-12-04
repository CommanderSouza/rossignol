use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

use crate::app::{
    App, BeginnerStep, LibraryTab, Mode, MouseTarget, OnboardingAction, ToolSetupContext,
};
use crate::keymap::{Action, KeyContext};
use crate::settings::{Field, SettingsTab};
use crate::theme::ThemeRole as R;
use crate::ui::buttons::{self, Seg};

struct CoachCopy {
    heading: String,
    body: String,
    primary: String,
}

pub fn render_beginner_coach(frame: &mut Frame, app: &App, area: Rect) {
    if !app.beginner_coach_visible() || area.is_empty() {
        return;
    }
    let mini = crate::ui::layout::tier(area) == crate::ui::layout::UiTier::Mini;
    let confirming = app.onboarding.skip_confirmation();
    if area.width < 8 || area.height < 4 {
        app.register_mouse_button(area, MouseTarget::Onboarding(OnboardingAction::Noop));
        frame.render_widget(
            Paragraph::new("Beginner Mode · resize")
                .style(app.theme.style(R::Accent).add_modifier(Modifier::BOLD)),
            area,
        );
        return;
    }

    let copy = coach_copy(app, mini, confirming);
    let max_width = area.width.saturating_sub(2).clamp(6, 68);
    let body_width = max_width.saturating_sub(4).max(1) as usize;
    let mut body = crate::ui::text::wrap_to_width(&copy.body, body_width);
    let max_height = area.height.saturating_sub(2).max(3);
    let height = u16::try_from(body.len())
        .unwrap_or(u16::MAX)
        .saturating_add(7)
        .min(max_height);
    let body_rows = usize::from(height.saturating_sub(7));
    let body_truncated = body.len() > body_rows.max(1);
    body.truncate(body_rows.max(1));
    if body_truncated && let Some(last) = body.last_mut() {
        *last = with_ellipsis(last, body_width);
    }
    let anchor = (!mini && !confirming)
        .then(|| coach_anchor(app))
        .flatten()
        .and_then(|target| app.hits.rect_of_target(target));
    let popup = place_coach(area, anchor, max_width, height);

    // Skip confirmation is the one modal coach state: seal the whole frame. Otherwise only the
    // card body blocks clicks and the instructed surface remains interactive around it.
    app.register_mouse_button(
        if confirming { area } else { popup },
        MouseTarget::Onboarding(OnboardingAction::Noop),
    );
    if confirming {
        crate::ui::render_modal_background(frame, app, popup);
    } else {
        crate::ui::render_popup_background(frame, app, popup);
    }
    let title = if confirming {
        " Skip Beginner Mode? ".to_owned()
    } else {
        format!(
            " {} · {} {}/{} ",
            "Beginner Mode",
            "Step",
            app.onboarding.step().number(),
            BeginnerStep::COUNT
        )
    };
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(crate::ui::confirm_border_style(app))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.is_empty() {
        return;
    }

    let heading = Rect {
        height: 1.min(inner.height),
        ..inner
    };
    frame.render_widget(
        Paragraph::new(copy.heading).style(app.theme.style(R::Accent).add_modifier(Modifier::BOLD)),
        heading,
    );
    let body_area = Rect {
        y: inner.y.saturating_add(2),
        height: u16::try_from(body.len())
            .unwrap_or(u16::MAX)
            .min(inner.height.saturating_sub(4)),
        ..inner
    };
    let lines: Vec<Line<'_>> = body.into_iter().map(Line::from).collect();
    frame.render_widget(Paragraph::new(lines), body_area);

    let focused = app.onboarding.guide_focused_for(mini);
    let hint = if confirming {
        "Esc cancel · ←/→ · Enter"
    } else if mini && focused {
        "Esc: app · Enter: Skip"
    } else if mini {
        "F6: Skip · resize to resume"
    } else if app.onboarding.language_choices() {
        // Language-step preview: the hint follows the highlighted option, not the process
        // language (which stays untouched until the user confirms).
        if focused {
            "F6/Esc: app · ←/→ choose · Enter"
        } else {
            "Use the app normally · F6 guide controls"
        }
    } else if focused {
        "F6/Esc: app · ←/→ choose · Enter"
    } else {
        "Use the app normally · F6 guide controls"
    };
    let hint_area = Rect {
        y: inner.bottom().saturating_sub(2),
        height: 1.min(inner.height),
        ..inner
    };
    frame.render_widget(
        Paragraph::new(with_ellipsis(hint, hint_area.width as usize))
            .alignment(Alignment::Center)
            .style(app.theme.style(R::TextMuted)),
        hint_area,
    );
    render_coach_buttons(frame, app, inner, &copy.primary, mini, confirming);
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

fn coach_copy(app: &App, mini: bool, confirming: bool) -> CoachCopy {
    if confirming {
        return CoachCopy {
            heading: "You can restart it from Settings.".to_owned(),
            body: "Skipping turns Beginner Mode off and resets this tour to Welcome.".to_owned(),
            primary: String::new(),
        };
    }
    if mini {
        return CoachCopy {
            heading: "Make the terminal a little bigger".to_owned(),
            body: format!(
                "{} · {} 32×14 · {} {}/{}",
                "The tour is paused",
                "minimum",
                "Step",
                app.onboarding.step().number(),
                BeginnerStep::COUNT
            ),
            primary: String::new(),
        };
    }

    let key = |context, action| {
        app.keymap
            .label_for_display(context, action, false)
    };
    let reached = app.onboarding.target_reached();
    match app.onboarding.step() {
        BeginnerStep::Language => {
            if !app.onboarding.language_choices() {
                return CoachCopy {
                    heading: "Language".to_owned(),
                    body: "Rossignol uses English.".to_owned(),
                    primary: "Continue".to_owned(),
                };
            }
            // Card-local preview: the card renders in the HIGHLIGHTED language so each option
            // presents itself in itself. The process-wide language is untouched until Enter.
            CoachCopy {
                heading: "Choose your language"
                .to_owned(),
                body: "The tour and the whole app will use this language. You can change it anytime in Settings."
                .to_owned(),
                primary: String::new(),
            }
        }
        BeginnerStep::Welcome => CoachCopy {
            heading: "Welcome to Rossignol"
            .to_owned(),
            body: "Take a short, safe tour of every screen. Your place is saved, and the tour never requires playback, downloads, sign-in, or a network search."
            .to_owned(),
            primary: "Start tour".to_owned(),
        },
        BeginnerStep::NavigationHelp => CoachCopy {
            heading: "Navigation and Help".to_owned(),
            body: format!(
                "{} {}. {}",
                "The top row switches between Player, Search, Library, Settings, and DJAI. Open the complete live key guide with",
                key(KeyContext::Global, Action::ToggleHelp),
                "Mouse controls work too."
            ),
            primary: "Open Help".to_owned(),
        },
        BeginnerStep::Search => CoachCopy {
            heading: "Find music safely".to_owned(),
            body: if reached {
                "Choose a source, type in the query box, and inspect results or filters. Enter submits; double-click plays; right-click opens safe row actions. You do not need to search now."
                .to_owned()
            } else {
                open_with_hint(
                    "Open Search with",
                    &key(KeyContext::Player, Action::OpenSearch),
                )
            },
            primary: continue_or_open(reached, "Open Search"),
        },
        BeginnerStep::Player => CoachCopy {
            heading: "Player controls".to_owned(),
            body: if reached {
                "Transport, seek, Volume, Queue, Rating, Shuffle, Repeat, and Equalizer live here. Beginner Mode spells each control and state out. Autoplay and Repeat cannot be enabled together."
                .to_owned()
            } else {
                format!(
                    "{} {}.",
                    "Return to Player/Home with",
                    key(KeyContext::Global, Action::Home)
                )
            },
            primary: continue_or_open(reached, "Open Player"),
        },
        BeginnerStep::Library => CoachCopy {
            heading: "Your Library".to_owned(),
            body: if reached {
                "Browse All, Favorites, History, Downloads, and Playlists. Single-click selects; double-click activates; right-click opens the row menu. Nothing needs to be downloaded now."
                .to_owned()
            } else {
                open_with_hint(
                    "Open Library with",
                    &key(KeyContext::Player, Action::OpenLibrary),
                )
            },
            primary: continue_or_open(reached, "Open Library"),
        },
        BeginnerStep::DjAi => CoachCopy {
            heading: "Meet DJAI".to_owned(),
            body: if reached {
                "DJAI can chat about music and help curate autoplay when an API key is configured. It is optional; Radio and Local Deck are optional advanced modes too."
                .to_owned()
            } else {
                let context = match app.mode {
                    Mode::Player => Some(KeyContext::Player),
                    Mode::Library
                        if app.effective_library_tab() == LibraryTab::Playlists =>
                    {
                        Some(KeyContext::Playlists)
                    }
                    Mode::Library => Some(KeyContext::Library),
                    _ => None,
                };
                context.map_or_else(
                    || {
                        "Use the top navigation or the guide action below."
                        .to_owned()
                    },
                    |context| {
                        open_with_hint(
                            "Open DJAI with",
                            &key(context, Action::OpenAi),
                        )
                    },
                )
            },
            primary: continue_or_open(reached, "Open DJAI"),
        },
        BeginnerStep::Settings => settings_copy(app, &key),
        BeginnerStep::Finish => finish_copy(app, &key),
    }
}

/// Primary button for a screen step: advance once the screen has been visited, otherwise
/// offer to open it.
fn continue_or_open(reached: bool, open: &str) -> String {
    if reached {
        "Continue".to_owned()
    } else {
        open.to_owned()
    }
}

/// "Open <screen> with <key> or the top navigation." for a step whose screen is not open yet.
fn open_with_hint(lead: &str, key: &str) -> String {
    format!("{lead} {key} {}", "or the top navigation.")
}

fn settings_copy(app: &App, key: &impl Fn(KeyContext, Action) -> String) -> CoachCopy {
    let tab = app.settings.as_ref().map(|settings| settings.tab);
    let visited = app.onboarding.settings_tab_visited();
    let (body, primary) = match tab {
        None => (
            "Choose Settings in the top navigation, or use the guide action below.".to_owned(),
            "Open Settings".to_owned(),
        ),
        Some(SettingsTab::General) if !visited => (
            format!(
                "{} {}.",
                "Explore General, Playback, Hotkeys, Graphics, DJAI, and Accounts. Switch to any other tab with",
                key(KeyContext::Settings, Action::FocusNext)
            ),
            "Try another tab".to_owned(),
        ),
        Some(SettingsTab::General) => (
            format!(
                "{} {}.",
                "Great. Arrows change values and Enter activates. Save and close Settings with",
                key(KeyContext::Settings, Action::SettingsCancel)
            ),
            "Continue".to_owned(),
        ),
        Some(_) if visited => (
            "Each tab groups related options. Return to General to finish the tour.".to_owned(),
            "Back to General".to_owned(),
        ),
        Some(_) => (
            "You switched a settings tab. Return to General when you are ready.".to_owned(),
            "Back to General".to_owned(),
        ),
    };
    CoachCopy {
        heading: "Settings tour".to_owned(),
        body,
        primary,
    }
}

fn finish_copy(app: &App, key: &impl Fn(KeyContext, Action) -> String) -> CoachCopy {
    let in_settings = app.mode == Mode::Settings;
    let enabled = app.beginner_mode();
    let (body, primary) = if !in_settings {
        (
            "Open Settings one last time. The Beginner Mode row is at the top of General."
                .to_owned(),
            "Open Beginner Mode".to_owned(),
        )
    } else if enabled {
        (
            "Turn Beginner Mode Off yourself. This keeps completion intentional; you can enable it again whenever you want."
            .to_owned(),
            "Turn off Beginner Mode"
            .to_owned(),
        )
    } else {
        (
            format!(
                "{} {}.",
                "All set. Save and close Settings with",
                key(KeyContext::Settings, Action::SettingsCancel)
            ),
            "Save and finish".to_owned(),
        )
    };
    CoachCopy {
        heading: "Finish Beginner Mode".to_owned(),
        body,
        primary,
    }
}

fn coach_anchor(app: &App) -> Option<MouseTarget> {
    let reached = app.onboarding.target_reached();
    match app.onboarding.step() {
        BeginnerStep::Language => None,
        BeginnerStep::Welcome => None,
        BeginnerStep::NavigationHelp => Some(MouseTarget::Global(Action::ToggleHelp)),
        BeginnerStep::Search => Some(if reached {
            MouseTarget::SearchInput
        } else {
            MouseTarget::Nav(Mode::Search)
        }),
        BeginnerStep::Player => Some(if reached {
            MouseTarget::VolumeArea
        } else {
            MouseTarget::Nav(Mode::Player)
        }),
        BeginnerStep::Library => Some(if reached {
            MouseTarget::LibraryTab(app.effective_library_tab())
        } else {
            MouseTarget::Nav(Mode::Library)
        }),
        BeginnerStep::DjAi => Some(if reached {
            MouseTarget::AiInput
        } else {
            MouseTarget::Nav(Mode::Ai)
        }),
        BeginnerStep::Settings => match app.settings.as_ref().map(|settings| settings.tab) {
            None => Some(MouseTarget::Nav(Mode::Settings)),
            Some(SettingsTab::General) if !app.onboarding.settings_tab_visited() => {
                Some(MouseTarget::SettingsTab(SettingsTab::Playback.index()))
            }
            _ => Some(MouseTarget::SettingsTab(SettingsTab::General.index())),
        },
        BeginnerStep::Finish => {
            let row = app.settings.as_ref().and_then(|settings| {
                settings
                    .fields()
                    .iter()
                    .position(|field| *field == Field::BeginnerMode)
            });
            row.map_or(Some(MouseTarget::Nav(Mode::Settings)), |row| {
                Some(MouseTarget::SettingsChange { row, delta: 1 })
            })
        }
    }
}

fn render_coach_buttons(
    frame: &mut Frame,
    app: &App,
    inner: Rect,
    primary: &str,
    mini: bool,
    confirming: bool,
) {
    let selected = app.onboarding.selected_action();
    let focused = app.onboarding.guide_focused_for(mini);
    let language_row = !confirming && !mini && app.onboarding.language_choices();
    // The 4-button language row is wider than the standard 3-button row (≈46 cols with the
    // Japanese Skip label), so it compacts earlier than the 44-col default.
    let compact = inner.width < if language_row { 48 } else { 44 };
    let mut owned: Vec<(OnboardingAction, String)> = if confirming {
        vec![
            (OnboardingAction::CancelSkip, "Cancel".to_owned()),
            (OnboardingAction::ConfirmSkip, "Skip tour".to_owned()),
        ]
    } else if mini {
        vec![(OnboardingAction::Skip, "Skip".to_owned())]
    } else if language_row {
        // One button per language, each labeled in itself (never translated); Skip follows
        // the previewed language so the whole card reads consistently.
        let mut row: Vec<(OnboardingAction, String)> = crate::i18n::Language::CYCLE
            .iter()
            .map(|lang| {
                let label = if compact && *lang == crate::i18n::Language::English {
                    "EN".to_owned()
                } else {
                    lang.native_name().to_owned()
                };
                (OnboardingAction::ChooseLanguage(*lang), label)
            })
            .collect();
        row.push((
            OnboardingAction::Skip,
            if compact {
                "Skip".to_owned()
            } else {
                "Skip".to_owned()
            },
        ));
        row
    } else if app.onboarding.step() == BeginnerStep::Language {
        // Retro variant: the first step has nothing before it, so no Back — just
        // [Continue] [Skip], matching the keyboard action map (count 2, primary at 0).
        vec![
            (OnboardingAction::Primary, primary.to_owned()),
            (OnboardingAction::Skip, "Skip".to_owned()),
        ]
    } else {
        vec![
            (OnboardingAction::Back, "Back".to_owned()),
            (OnboardingAction::Primary, primary.to_owned()),
            (OnboardingAction::Skip, "Skip".to_owned()),
        ]
    };
    if compact
        && let Some((_, label)) = owned
            .iter_mut()
            .find(|(action, _)| *action == OnboardingAction::Primary)
    {
        *label = compact_primary_label(app).to_owned();
    }
    for (action, label) in &mut owned {
        let marker = ('›', '‹');
        let action_selected = focused && (selected == *action || (mini && !confirming));
        if action_selected {
            *label = if compact {
                format!("{}{label}{}", marker.0, marker.1)
            } else {
                format!("{} {label} {}", marker.0, marker.1)
            };
        } else if !compact {
            *label = format!("  {label}  ");
        }
    }
    let mut segments = Vec::with_capacity(owned.len().saturating_mul(2));
    for (index, (action, label)) in owned.iter().enumerate() {
        if index > 0 {
            segments.push(Seg::label(" "));
        }
        segments.push(Seg::button(MouseTarget::Onboarding(*action), label));
    }
    let row = Rect {
        y: inner.bottom().saturating_sub(1),
        height: 1.min(inner.height),
        ..inner
    };
    buttons::render_segments(
        frame,
        app,
        row,
        &segments,
        crate::ui::confirm_button_style(app),
        crate::ui::confirm_gap_style(app),
        Alignment::Center,
    );
}

fn compact_primary_label(app: &App) -> &'static str {
    let next = "Next";
    match app.onboarding.step() {
        // Only the retro variant renders a Primary button on this step.
        BeginnerStep::Language => "Continue",
        BeginnerStep::Welcome => "Start",
        BeginnerStep::NavigationHelp => "Help",
        BeginnerStep::Search => {
            if app.onboarding.target_reached() {
                next
            } else {
                "Search"
            }
        }
        BeginnerStep::Player => {
            if app.onboarding.target_reached() {
                next
            } else {
                "Player"
            }
        }
        BeginnerStep::Library => {
            if app.onboarding.target_reached() {
                next
            } else {
                "Library"
            }
        }
        BeginnerStep::DjAi => {
            if app.onboarding.target_reached() {
                next
            } else {
                "DJAI"
            }
        }
        BeginnerStep::Settings => {
            let tab = app.settings.as_ref().map(|settings| settings.tab);
            if app.mode != Mode::Settings {
                "Settings"
            } else if !app.onboarding.settings_tab_visited() {
                "Try tab"
            } else if tab != Some(SettingsTab::General) {
                "General"
            } else {
                next
            }
        }
        BeginnerStep::Finish => {
            if app.mode != Mode::Settings {
                "Settings"
            } else if app.beginner_mode() {
                "Turn off"
            } else {
                "Save"
            }
        }
    }
}

fn with_ellipsis(text: &str, width: usize) -> String {
    if buttons::text_width(text) <= u16::try_from(width).unwrap_or(u16::MAX) {
        return text.to_owned();
    }
    let mut truncated = crate::ui::text::truncate_to_width(text, width.saturating_sub(1));
    truncated.push('…');
    truncated
}

fn place_coach(area: Rect, anchor: Option<Rect>, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    let max_y = area.bottom().saturating_sub(height);
    let x = area.x.saturating_add(area.width.saturating_sub(width) / 2);
    let top = Rect::new(x, area.y.saturating_add(1).min(max_y), width, height);
    let bottom = Rect::new(
        x,
        area.bottom()
            .saturating_sub(height)
            .saturating_sub(1)
            .max(area.y),
        width,
        height,
    );
    let Some(anchor) = anchor else {
        return bottom;
    };
    let exclusion = coach_anchor_exclusion(anchor, area);
    let bottom_overlap = rect_overlap_area(bottom, exclusion);
    if bottom_overlap == 0 {
        return bottom;
    }
    let top_overlap = rect_overlap_area(top, exclusion);
    if top_overlap < bottom_overlap {
        top
    } else {
        bottom
    }
}

fn coach_anchor_exclusion(anchor: Rect, area: Rect) -> Rect {
    let anchor = anchor.intersection(area);
    if anchor.is_empty() {
        return anchor;
    }
    let left = anchor.x.saturating_sub(1).max(area.x);
    let top = anchor.y.saturating_sub(1).max(area.y);
    let right = anchor.right().saturating_add(1).min(area.right());
    let bottom = anchor.bottom().saturating_add(1).min(area.bottom());
    Rect::new(
        left,
        top,
        right.saturating_sub(left),
        bottom.saturating_sub(top),
    )
}

fn rect_overlap_area(a: Rect, b: Rect) -> u32 {
    let overlap = a.intersection(b);
    u32::from(overlap.width) * u32::from(overlap.height)
}

pub fn render_tool_setup(frame: &mut Frame, app: &App, area: Rect) {
    let Some(prompt) = app.tool_setup.as_ref() else {
        return;
    };
    if area.is_empty() {
        return;
    }
    if area.width < 32 || area.height < 7 {
        frame.render_widget(
            Paragraph::new("Playback tools required · R check · G guide · Esc later")
                .style(app.theme.style(R::Accent).add_modifier(Modifier::BOLD))
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }

    let width = area.width.saturating_sub(4).min(76);
    let height = area.height.saturating_sub(2).min(12);
    let popup = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    crate::ui::render_modal_background(frame, app, popup);
    let title = match prompt.context {
        ToolSetupContext::Startup => " Playback tools required ",
        ToolSetupContext::Downloads => " Download tool required ",
    };
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(crate::ui::confirm_border_style(app))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.is_empty() {
        return;
    }

    let missing = prompt.missing.join(", ");
    let reason = match prompt.context {
        ToolSetupContext::Startup => "Rossignol needs these tools to search and play music.",
        ToolSetupContext::Downloads => "Install these tools to finish the queued download.",
    };
    let command = prompt
        .command
        .as_deref()
        .unwrap_or("Use the setup guide for this system.");
    let body = vec![
        Line::from(reason),
        Line::from(vec![
            Span::styled(format!("{}: ", "Missing"), app.theme.style(R::TextMuted)),
            Span::styled(missing, app.theme.style(R::Accent)),
        ]),
        Line::from(""),
        Line::styled(command, app.theme.style(R::TextPrimary)),
    ];
    frame.render_widget(
        Paragraph::new(body).wrap(Wrap { trim: true }),
        Rect {
            height: inner.height.saturating_sub(2),
            ..inner
        },
    );

    let copy = " Copy command (C) ";
    let guide = " Setup guide (G) ";
    let retry = " Check again (R) ";
    let later = if prompt.context == ToolSetupContext::Downloads {
        " Cancel (Esc) "
    } else {
        " Later (Esc) "
    };
    let mut segments = Vec::with_capacity(7);
    if prompt.command.is_some() {
        segments.push(Seg::button(MouseTarget::ToolSetupCopy, copy));
        segments.push(Seg::label(" "));
    }
    segments.push(Seg::button(MouseTarget::ToolSetupGuide, guide));
    segments.push(Seg::label(" "));
    segments.push(Seg::button(MouseTarget::ToolSetupRetry, retry));
    segments.push(Seg::label(" "));
    segments.push(Seg::button(MouseTarget::ToolSetupLater, later));
    let button_row = Rect {
        y: inner.bottom().saturating_sub(2),
        height: 2.min(inner.height),
        ..inner
    };
    buttons::render_segments_with_hit_height(
        frame,
        app,
        button_row,
        &segments,
        (
            crate::ui::confirm_button_style(app),
            crate::ui::confirm_gap_style(app),
        ),
        Alignment::Center,
        2,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    fn beginner_app_on(step: BeginnerStep, mode: Mode) -> App {
        let mut app = App::new(50);
        app.mode = mode;
        app.config.beginner_mode = true;
        app.config.beginner_tutorial.next_step = step.id().to_owned();
        app.prepare_beginner_onboarding(true);
        app
    }

    fn render_coach_rect(app: &App, width: u16, height: u16) -> Rect {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::render(frame, app))
            .unwrap();
        app.hits
            .rect_of_target(MouseTarget::Onboarding(OnboardingAction::Noop))
            .expect("rendered Beginner coach")
    }

    #[test]
    fn coach_uses_the_centered_bottom_lane_for_an_upper_anchor() {
        let area = Rect::new(4, 2, 100, 40);
        let anchor = Rect::new(40, 5, 12, 1);
        assert_eq!(
            place_coach(area, Some(anchor), 30, 10),
            Rect::new(39, 31, 30, 10)
        );
    }

    #[test]
    fn coach_uses_the_centered_top_lane_for_a_lower_anchor() {
        let area = Rect::new(0, 0, 80, 30);
        let anchor = Rect::new(35, 26, 10, 1);
        assert_eq!(
            place_coach(area, Some(anchor), 30, 10),
            Rect::new(25, 1, 30, 10)
        );
    }

    #[test]
    fn coach_does_not_follow_anchors_horizontally() {
        let area = Rect::new(0, 0, 100, 30);
        let left = place_coach(area, Some(Rect::new(2, 2, 8, 1)), 30, 10);
        let right = place_coach(area, Some(Rect::new(90, 2, 8, 1)), 30, 10);
        assert_eq!(left, Rect::new(35, 19, 30, 10));
        assert_eq!(right, left);
    }

    #[test]
    fn coach_chooses_the_smaller_overlap_when_both_lanes_are_constrained() {
        let area = Rect::new(0, 0, 40, 12);
        let anchor = Rect::new(5, 9, 30, 1);
        assert_eq!(
            place_coach(area, Some(anchor), 30, 8),
            Rect::new(5, 1, 30, 8)
        );
    }

    #[test]
    fn coach_anchor_exclusion_keeps_a_one_cell_gap() {
        let area = Rect::new(0, 0, 80, 30);
        let anchor = Rect::new(25, 19, 30, 1);
        let popup = place_coach(area, Some(anchor), 30, 10);
        let exclusion = coach_anchor_exclusion(anchor, area);
        assert!(popup.intersection(exclusion).is_empty());
        assert_eq!(popup, Rect::new(25, 1, 30, 10));
    }

    #[test]
    fn rendered_steps_stay_centered_and_use_only_the_two_coach_lanes() {
        let _guard = crate::i18n::lock_for_test();
        crate::i18n::set_language(crate::i18n::Language::English);
        let cases = [
            (
                BeginnerStep::Player,
                Mode::Player,
                MouseTarget::VolumeArea,
                true,
            ),
            (
                BeginnerStep::Search,
                Mode::Search,
                MouseTarget::SearchInput,
                false,
            ),
            (
                BeginnerStep::Library,
                Mode::Library,
                MouseTarget::LibraryTab(LibraryTab::All),
                false,
            ),
            (BeginnerStep::DjAi, Mode::Ai, MouseTarget::AiInput, true),
        ];

        for (step, mode, target, top_lane) in cases {
            let app = beginner_app_on(step, mode);
            let popup = render_coach_rect(&app, 80, 24);
            let anchor = app.hits.rect_of_target(target).expect("coach anchor");

            assert_eq!(popup.x, (80 - popup.width) / 2, "{step:?}");
            if top_lane {
                assert_eq!(popup.y, 1, "{step:?}");
            } else {
                assert_eq!(popup.bottom(), 23, "{step:?}");
            }
            assert!(
                popup
                    .intersection(coach_anchor_exclusion(anchor, Rect::new(0, 0, 80, 24)))
                    .is_empty(),
                "{step:?} coach covered its anchor: popup={popup:?} anchor={anchor:?}"
            );
        }
    }

    #[test]
    fn coach_fallback_is_clamped_inside_offset_area() {
        let area = Rect::new(7, 11, 20, 8);
        let popup = place_coach(area, None, 60, 30);
        assert_eq!(popup, Rect::new(7, 11, 20, 8));
        assert!(popup.left() >= area.left() && popup.right() <= area.right());
        assert!(popup.top() >= area.top() && popup.bottom() <= area.bottom());
    }

    #[test]
    fn coach_copy_uses_the_live_remapped_key_label() {
        let _guard = crate::i18n::lock_for_test();
        crate::i18n::set_language(crate::i18n::Language::English);
        let mut app = App::new(50);
        app.config.beginner_mode = true;
        app.config.beginner_tutorial.next_step = BeginnerStep::Search.id().to_owned();
        app.keymap
            .rebind(
                KeyContext::Player,
                Action::OpenSearch,
                crate::keymap::parse_chord("f8").unwrap(),
            )
            .unwrap();
        app.prepare_beginner_onboarding(true);

        let copy = coach_copy(&app, false, false);
        assert!(copy.body.contains("F8"), "got {:?}", copy.body);
    }

    #[test]
    fn resumed_dj_step_uses_the_current_player_binding() {
        let _guard = crate::i18n::lock_for_test();
        crate::i18n::set_language(crate::i18n::Language::English);
        let mut app = App::new(50);
        app.config.beginner_mode = true;
        app.config.beginner_tutorial.next_step = BeginnerStep::DjAi.id().to_owned();
        app.keymap
            .rebind(
                KeyContext::Player,
                Action::OpenAi,
                crate::keymap::parse_chord("f8").unwrap(),
            )
            .unwrap();
        app.keymap
            .rebind(
                KeyContext::Library,
                Action::OpenAi,
                crate::keymap::parse_chord("f9").unwrap(),
            )
            .unwrap();
        app.prepare_beginner_onboarding(true);

        let copy = coach_copy(&app, false, false);
        assert!(copy.body.contains("F8"), "got {:?}", copy.body);
        assert!(!copy.body.contains("F9"), "got {:?}", copy.body);
    }

    #[test]
    fn clipped_coach_copy_marks_the_omission() {
        let clipped = with_ellipsis("resize the terminal to continue", 12);
        assert!(clipped.ends_with('…'));
        assert!(buttons::text_width(&clipped) <= 12);
    }

    /// The buffer's text with all spaces removed: wide (CJK) graphemes occupy a symbol cell
    /// plus a blank continuation cell, so plain concatenation interleaves spaces into CJK
    /// runs ("한 국 어"). Space-stripping makes `contains` assertions grapheme-exact instead.
    fn buffer_text_compact(terminal: &Terminal<TestBackend>) -> String {
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
            .replace(' ', "")
    }

    #[test]
    fn language_card_lists_native_names_and_marks_the_active_language() {
        let _guard = crate::i18n::lock_for_test();
        crate::i18n::set_language(crate::i18n::Language::English);
        let app = beginner_app_on(BeginnerStep::Language, Mode::Player);

        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::render(frame, &app))
            .unwrap();
        let text = buffer_text_compact(&terminal);
        assert!(text.contains("Chooseyourlanguage"), "heading: {text}");
        // Every language names itself, regardless of the previewed language.
        assert!(text.contains("한국어") && text.contains("日本語"));
        // The active language is the pre-highlighted primary (step-aware, not index 1).
        assert!(text.contains("›English‹"), "marker: {text}");
        for lang in crate::i18n::Language::CYCLE {
            assert!(
                app.hits
                    .rect_of_target(MouseTarget::Onboarding(OnboardingAction::ChooseLanguage(
                        lang
                    )))
                    .is_some(),
                "missing hit target for {lang:?}"
            );
        }
        assert!(
            app.hits
                .rect_of_target(MouseTarget::Onboarding(OnboardingAction::Skip))
                .is_some()
        );
    }

    #[test]
    fn language_card_entry_previews_the_active_language_card_locally() {
        let _guard = crate::i18n::lock_for_test();
        crate::i18n::set_language(crate::i18n::Language::Japanese);
        let app = beginner_app_on(BeginnerStep::Language, Mode::Player);

        let copy = coach_copy(&app, false, false);
        assert_eq!(copy.heading, "言語を選択してください");
        assert!(copy.body.contains("設定でいつでも変更できます"));
        // The preview came from the highlighted option (= active language on entry), and the
        // process-wide language is what it was — the card never writes it.
        assert_eq!(crate::i18n::current(), crate::i18n::Language::Japanese);
    }

    #[test]
    fn narrow_language_card_compacts_the_row_and_keeps_every_hit_target() {
        let _guard = crate::i18n::lock_for_test();
        crate::i18n::set_language(crate::i18n::Language::Japanese);
        let app = beginner_app_on(BeginnerStep::Language, Mode::Player);

        let backend = TestBackend::new(48, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::render(frame, &app))
            .unwrap();
        let popup = app
            .hits
            .rect_of_target(MouseTarget::Onboarding(OnboardingAction::Noop))
            .expect("rendered Beginner coach");
        let text = buffer_text_compact(&terminal);
        // Compact path: English shortens to EN, Skip stays ASCII.
        assert!(text.contains("EN"), "compact English label: {text}");
        assert!(text.contains("Skip"), "compact Skip label: {text}");
        for lang in crate::i18n::Language::CYCLE {
            let target = app
                .hits
                .rect_of_target(MouseTarget::Onboarding(OnboardingAction::ChooseLanguage(
                    lang,
                )))
                .unwrap_or_else(|| panic!("missing narrow hit target for {lang:?}"));
            assert!(
                target.right() <= popup.right() && target.left() >= popup.left(),
                "{lang:?} button overflows the card: {target:?} vs {popup:?}"
            );
        }
        let skip = app
            .hits
            .rect_of_target(MouseTarget::Onboarding(OnboardingAction::Skip))
            .expect("Skip must stay reachable at narrow widths");
        assert!(skip.right() <= popup.right());
    }


}
