use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::widgets::{Paragraph, Wrap};

use super::support::{FORM_WIDTH, actions, centered, finish, render_field, shell, wrapped_height};
use crate::app::{App, MouseTarget, SyncConnectionField, SyncConnectionForm, SyncRecoveryForm};
use crate::theme::ThemeRole as R;

const CONNECTION_HEIGHT: u16 = 23;
const RECOVERY_HEIGHT: u16 = 15;

pub(super) fn render_connection(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    form: &SyncConnectionForm,
    join: bool,
    confirming: bool,
) {
    let popup = centered(area, FORM_WIDTH, CONNECTION_HEIGHT);
    let title = if join {
        " Join personal sync "
    } else {
        " Set up personal sync "
    };
    let inner = shell(frame, app, popup, title, R::BorderPrimary);
    let show_description = inner.height >= 18;
    let show_hint = inner.height >= 16;
    let description = if join {
        "Enter the same storage login and the one-time code."
    } else {
        "Your listening data is encrypted before it leaves this device."
    };
    let prompt = confirming.then(|| {
        if join {
            "Connect with these details? You will review the merge before saving."
        } else {
            "The recovery kit must be saved to finish setup."
        }
    });
    let description_height =
        u16::from(show_description).saturating_mul(wrapped_height(description, inner.width, 3));
    let prompt_height = prompt.map_or(0, |copy| wrapped_height(copy, inner.width, 3));
    let rows = Layout::vertical([
        Constraint::Length(description_height),
        Constraint::Length(prompt_height),
        Constraint::Min(1),
        Constraint::Length(u16::from(show_hint)),
        Constraint::Length(1),
    ])
    .split(inner);

    if show_description {
        frame.render_widget(
            Paragraph::new(description)
                .wrap(Wrap { trim: true })
                .style(crate::ui::popup_style(app, R::TextMuted)),
            rows[0],
        );
    }
    if let Some(prompt) = prompt {
        frame.render_widget(
            Paragraph::new(prompt)
                .wrap(Wrap { trim: true })
                .style(crate::ui::popup_style(app, R::Warning)),
            rows[1],
        );
    }

    render_connection_fields(frame, app, rows[2], form, join, confirming);
    if show_hint {
        let hint = if form.current_field(join).is_secret()
            && form.current_secret_is_revealed(join)
            && !confirming
        {
            "Ctrl+R hide · Enter continue · Esc cancel"
        } else if form.current_field(join).is_secret() && !confirming {
            "Ctrl+R show · Enter continue · Esc cancel"
        } else {
            "↑/↓ field · Enter continue · Esc cancel"
        };
        frame.render_widget(
            Paragraph::new(hint)
                .alignment(Alignment::Center)
                .style(crate::ui::popup_style(app, R::TextMuted)),
            rows[3],
        );
    }
    let reveal =
        form.current_field(join)
            .is_secret()
            .then_some(if form.current_secret_is_revealed(join) {
                " Hide "
            } else {
                " Show "
            });
    let primary = if join {
        " Join "
    } else if confirming {
        " Confirm "
    } else {
        " Continue "
    };
    actions(
        frame,
        app,
        rows[4],
        reveal,
        primary,
        Some(if confirming { " Back " } else { " Cancel " }),
    );
    finish(frame, app, popup);
}

fn render_connection_fields(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    form: &SyncConnectionForm,
    join: bool,
    confirming: bool,
) {
    let fields = form.fields(join);
    if area.height == 0 || fields.is_empty() {
        return;
    }
    let show_all = area.height as usize >= fields.len();
    let visible: Vec<(usize, SyncConnectionField)> = if show_all {
        fields.iter().copied().enumerate().collect()
    } else {
        let index = form.field.min(fields.len() - 1);
        vec![(index, fields[index])]
    };
    let row_height = if show_all && area.height as usize >= fields.len().saturating_mul(2) {
        2
    } else {
        1
    };
    for (visible_index, (field_index, field)) in visible.iter().copied().enumerate() {
        let y = area
            .y
            .saturating_add((visible_index as u16).saturating_mul(row_height));
        if y >= area.bottom() {
            break;
        }
        let rect = Rect {
            x: area.x,
            y,
            width: area.width,
            height: row_height.min(area.bottom().saturating_sub(y)),
        };
        app.register_mouse_button(rect, MouseTarget::SyncWizardField(field_index));
        let selected = form.field == field_index;
        let editor = (selected && !confirming).then(|| {
            (
                form.current_value(join),
                form.cursor.byte_index(form.current_value(join)),
                field.is_secret() && !form.current_secret_is_revealed(join),
            )
        });
        render_field(
            frame,
            app,
            rect,
            field_label(field),
            &form.display_value(field),
            selected,
            editor,
        );
    }
}

pub(super) fn render_recovery(frame: &mut Frame, app: &App, area: Rect, form: &SyncRecoveryForm) {
    let popup = centered(area, FORM_WIDTH, RECOVERY_HEIGHT);
    let inner = shell(frame, app, popup, " Save recovery kit ", R::BorderPrimary);
    let description = "Copy the existing kit to a safe folder. The sync password is not included.";
    let confirm_copy = "Confirm that the destination is private and safe.";
    let rows = Layout::vertical([
        Constraint::Length(wrapped_height(description, inner.width, 3)),
        Constraint::Min(4),
        Constraint::Length(u16::from(form.confirm).saturating_mul(wrapped_height(
            confirm_copy,
            inner.width,
            2,
        ))),
        Constraint::Length(1),
    ])
    .split(inner);
    frame.render_widget(
        Paragraph::new(description)
            .wrap(Wrap { trim: true })
            .style(crate::ui::popup_style(app, R::TextPrimary)),
        rows[0],
    );
    let field_height = (rows[1].height / 2).max(1);
    for (index, (label, value)) in [
        ("Current kit", form.source.as_str()),
        ("Save in", form.destination.as_str()),
    ]
    .into_iter()
    .enumerate()
    {
        let y = rows[1]
            .y
            .saturating_add((index as u16).saturating_mul(field_height));
        if y >= rows[1].bottom() {
            break;
        }
        let rect = Rect {
            x: rows[1].x,
            y,
            width: rows[1].width,
            height: field_height.min(rows[1].bottom().saturating_sub(y)),
        };
        app.register_mouse_button(rect, MouseTarget::SyncWizardField(index));
        let selected = form.field == index;
        let editor =
            (selected && !form.confirm).then(|| (value, form.cursor.byte_index(value), false));
        render_field(frame, app, rect, label, value, selected, editor);
    }
    if form.confirm {
        frame.render_widget(
            Paragraph::new(confirm_copy)
                .wrap(Wrap { trim: true })
                .style(crate::ui::popup_style(app, R::Warning)),
            rows[2],
        );
    }
    actions(
        frame,
        app,
        rows[3],
        None,
        " Save ",
        Some(if form.confirm { " Back " } else { " Cancel " }),
    );
    finish(frame, app, popup);
}

fn field_label(field: SyncConnectionField) -> &'static str {
    match field {
        SyncConnectionField::Endpoint => "Sync address",
        SyncConnectionField::Username => "Username",
        SyncConnectionField::Secret => "Password or access token",
        SyncConnectionField::DeviceName => "Device name",
        SyncConnectionField::CustomCa => "CA certificate (optional)",
        SyncConnectionField::RecoveryFile => "Recovery kit file",
        SyncConnectionField::PairingCode => "One-time code",
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::super::render_sync_wizard;
    use crate::app::{App, SyncConnectionForm, SyncWizard};

    fn draw(app: &App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| render_sync_wizard(frame, app, frame.area()))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn join_form_masks_password_and_pairing_code_by_default() {
        let mut form = SyncConnectionForm::join();
        *form.current_value_mut(true) = "https://sync.example.invalid/dav".to_owned();
        form.select_field(true, 1);
        *form.current_value_mut(true) = "listener".to_owned();
        form.select_field(true, 1);
        *form.current_value_mut(true) = "password-sentinel".to_owned();
        form.select_field(true, 1);
        *form.current_value_mut(true) = "Laptop".to_owned();
        form.select_field(true, 1);
        *form.current_value_mut(true) = "/private/custom-ca.pem".to_owned();
        form.select_field(true, 1);
        *form.current_value_mut(true) = "PAIRING-CODE-SENTINEL".to_owned();

        let mut app = App::new(100);
        app.personal_state.sync_ui.wizard = Some(SyncWizard::Join {
            form,
            confirm: false,
        });
        let text = draw(&app, 80, 30);

        assert!(text.contains("sync.example.invalid"));
        assert!(text.contains('•'));
        assert!(!text.contains("password-sentinel"));
        assert!(!text.contains("PAIRING-CODE-SENTINEL"));
    }

    #[test]
    fn thirty_by_thirty_keeps_title_current_field_and_buttons_visible() {
        let mut form = SyncConnectionForm::join();
        form.select_field(true, 2);
        *form.current_value_mut(true) = "hidden".to_owned();
        let mut app = App::new(100);
        app.personal_state.sync_ui.wizard = Some(SyncWizard::Join {
            form,
            confirm: false,
        });

        let text = draw(&app, 30, 30);
        assert!(text.contains("Join personal sync"));
        assert!(text.contains("Password or access"));
        assert!(text.contains("Join"));
        assert!(text.contains("Cancel"));
        assert!(!text.contains("hidden"));
    }

    #[test]
    fn thirty_column_setup_keeps_the_complete_encryption_notice_in_every_language() {
        let _guard = crate::i18n::lock_for_test();
        for (language, final_phrase) in [
            (crate::i18n::Language::English, "this device"),
            (crate::i18n::Language::Korean, "암호화됩니다"),
            (crate::i18n::Language::Japanese, "暗号化されます"),
        ] {
            crate::i18n::set_language(language);
            let mut app = App::new(100);
            app.personal_state.sync_ui.wizard = Some(SyncWizard::Setup {
                form: SyncConnectionForm::setup(),
                confirm: false,
            });
            let text = draw(&app, 30, 30);
            let compact = text
                .chars()
                .filter(|ch| !ch.is_whitespace())
                .collect::<String>();
            let expected = final_phrase
                .chars()
                .filter(|ch| !ch.is_whitespace())
                .collect::<String>();
            assert!(compact.contains(&expected), "{language:?}: {text}");
        }
    }

    #[test]
    fn long_selected_value_scrolls_to_the_text_cursor() {
        let mut form = SyncConnectionForm::join();
        *form.current_value_mut(true) =
            "https://sync.example.invalid/very/long/path/TAIL-END".to_owned();
        form.cursor = crate::util::text_edit::TextCursor::at_end(form.current_value(true));
        let mut app = App::new(100);
        app.personal_state.sync_ui.wizard = Some(SyncWizard::Join {
            form,
            confirm: false,
        });

        let text = draw(&app, 30, 30);
        assert!(text.contains("TAIL-END"), "{text}");
        assert!(!text.contains("sync.example.invalid"), "{text}");
    }
}
