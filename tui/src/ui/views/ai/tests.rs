
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::Color;

use super::*;
use crate::app::{AiMessage, AiMsg, Msg};

#[test]
fn wraps_on_words_when_possible() {
    assert_eq!(
        wrap_text_cells("alpha beta gamma", 10),
        vec!["alpha beta".to_owned(), "gamma".to_owned()]
    );
}

#[test]
fn splits_words_that_exceed_the_width() {
    let lines = wrap_text_cells("abcdefgh", 3);
    assert_eq!(lines, vec!["abc", "def", "gh"]);
    assert!(
        lines
            .iter()
            .all(|line| UnicodeWidthStr::width(line.as_str()) <= 3)
    );
}

#[test]
fn empty_state_renders_generated_dj_ai_asset() {
    let app = App::new(100);
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).unwrap();

    terminal
        .draw(|frame| render(frame, &app, frame.area()))
        .unwrap();

    let text = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert!(text.contains("DJAI"));
    assert!(text.contains("Hi! What would you like to listen to?"));
    assert!(!text.contains("press ,"));
}

#[test]
fn unchanged_transcript_reuses_wrapped_and_copy_storage() {
    let mut app = App::new(100);
    app.ai.messages.push(AiMessage {
        role: AiRole::Ai,
        text: "**cached** transcript line with enough words to wrap".to_owned(),
    });

    let (first_lines, first_copy) = cached_transcript_lines(&app, 18);
    let (same_lines, same_copy) = cached_transcript_lines(&app, 18);
    assert!(Arc::ptr_eq(&first_lines, &same_lines));
    assert!(Arc::ptr_eq(&first_copy, &same_copy));

    app.ai.messages[0].text.push('!');
    let (changed_lines, changed_copy) = cached_transcript_lines(&app, 18);
    assert!(!Arc::ptr_eq(&first_lines, &changed_lines));
    assert!(!Arc::ptr_eq(&first_copy, &changed_copy));
}

#[test]
fn copy_bridge_shares_every_transcript_line_payload_arc() {
    let mut app = App::new(100);
    app.ai.messages.push(AiMessage {
        role: AiRole::Ai,
        text: "**shared** UTF-8 줄 with enough words to wrap".to_owned(),
    });

    let (lines, copy_lines) = cached_transcript_lines(&app, 16);
    assert_eq!(lines.len(), copy_lines.len());
    for (line, copy) in lines.iter().zip(copy_lines.iter()) {
        assert!(Arc::ptr_eq(&line.text, copy));
    }
}

#[test]
fn reducer_append_advances_revision_and_rebuilds_cached_transcript() {
    let mut app = App::new(100);
    let before_revision = app.ai.transcript_revision;
    let _ = app.update(Msg::Ai(AiMsg::Chat("first reply".to_owned())));
    assert_eq!(app.ai.transcript_revision, before_revision.wrapping_add(1));
    let (first_lines, first_copy) = cached_transcript_lines(&app, 18);

    let _ = app.update(Msg::Ai(AiMsg::Chat("second reply".to_owned())));
    let (changed_lines, changed_copy) = cached_transcript_lines(&app, 18);
    assert!(!Arc::ptr_eq(&first_lines, &changed_lines));
    assert!(!Arc::ptr_eq(&first_copy, &changed_copy));
}

#[test]
fn transcript_cache_invalidates_for_presentation_and_app_identity() {
    let mut app = App::new(100);
    app.ai.messages.push(AiMessage {
        role: AiRole::Ai,
        text: "one transcript owned by one app".to_owned(),
    });
    let (first_lines, _) = cached_transcript_lines(&app, 18);

    let (different_width, _) = cached_transcript_lines(&app, 19);
    assert!(!Arc::ptr_eq(&first_lines, &different_width));

    app.ai.thinking = true;
    let (with_thinking, _) = cached_transcript_lines(&app, 19);
    assert!(!Arc::ptr_eq(&different_width, &with_thinking));

    let other_app = App::new(100);
    let (other_owner, _) = cached_transcript_lines(&other_app, 19);
    assert!(!Arc::ptr_eq(&with_thinking, &other_owner));
}

fn plain_text(chars: &[(char, Style)]) -> String {
    chars.iter().map(|(c, _)| c).collect()
}

#[test]
fn markdown_strips_markers_and_styles_runs() {
    let base = Style::default();
    let accent = Style::default().fg(Color::Cyan);
    let bold = base.add_modifier(Modifier::BOLD);
    let out = markdown_styled_chars("a **bold** and `code` end", base, accent);
    assert_eq!(plain_text(&out), "a bold and code end");
    let style_of = |needle: char| out.iter().find(|(c, _)| *c == needle).unwrap().1;
    assert_eq!(style_of('b'), bold);
    assert_eq!(style_of('o'), bold);
    assert_eq!(style_of('c'), accent);
    assert_eq!(style_of('a'), base);
}

#[test]
fn markdown_leaves_unclosed_markers_literal() {
    let base = Style::default();
    let accent = Style::default().fg(Color::Cyan);
    // This exact shape must never be eaten.
    let out = markdown_styled_chars("*ハロー、プラネット。", base, accent);
    assert_eq!(plain_text(&out), "*ハロー、プラネット。");
    let out = markdown_styled_chars("a ** b and `tick", base, accent);
    assert_eq!(plain_text(&out), "a ** b and `tick");
    // Empty markers stay literal too.
    let out = markdown_styled_chars("**** and ``", base, accent);
    assert_eq!(plain_text(&out), "**** and ``");
}

#[test]
fn markdown_renders_bullets_and_headings() {
    let base = Style::default();
    let accent = Style::default().fg(Color::Cyan);
    let out = markdown_styled_chars("## Head\n- item one\n* item two\n#tag", base, accent);
    assert_eq!(plain_text(&out), "Head\n• item one\n• item two\n#tag");
    // Heading text is bold; the bullet dot carries the accent.
    assert_eq!(
        out.iter().find(|(c, _)| *c == 'H').unwrap().1,
        base.add_modifier(Modifier::BOLD)
    );
    assert_eq!(out.iter().find(|(c, _)| *c == '•').unwrap().1, accent);
}

#[test]
fn transcript_chips_roles_separates_messages_and_strips_markdown() {
    let mut app = App::new(100);
    app.ai.messages.push(AiMessage {
        role: AiRole::User,
        text: "who sings this?".to_owned(),
    });
    app.ai.messages.push(AiMessage {
        role: AiRole::Ai,
        text: "It's **YOASOBI**.".to_owned(),
    });
    let lines = build_transcript_lines(&app, 60);

    // Message, blank separator, message.
    assert_eq!(lines.len(), 3);
    assert!(lines[1].text.is_empty() && lines[1].styles.is_empty());

    // The role tag renders as a reversed chip; its text stays in the copy line.
    assert_eq!(lines[0].text.as_ref(), "you who sings this?");
    let first_range = &lines[0].styles[0];
    assert_eq!(&lines[0].text[first_range.start..first_range.end], "you");
    assert!(first_range.style.add_modifier.contains(Modifier::REVERSED));

    // Markdown markers are stripped from both the render and the drag-copy text.
    assert_eq!(lines[2].text.as_ref(), "DJAI It's YOASOBI.");
    assert!(lines[2].styles.iter().any(|range| {
        lines[2].text[range.start..range.end].contains("YOASOBI")
            && range.style.add_modifier.contains(Modifier::BOLD)
    }));
    // Byte ranges are contiguous, valid UTF-8 slices, and cover the one text payload.
    for line in &lines {
        let mut next = 0;
        let joined: String = line
            .styles
            .iter()
            .map(|range| {
                assert_eq!(range.start, next);
                next = range.end;
                &line.text[range.start..range.end]
            })
            .collect();
        assert_eq!(next, line.text.len());
        assert_eq!(joined, line.text.as_ref());
    }
}

#[test]
fn transcript_styled_wrap_keeps_hanging_indent() {
    let mut app = App::new(100);
    app.ai.messages.push(AiMessage {
        role: AiRole::Ai,
        text: "**alpha beta** gamma".to_owned(),
    });
    // Width 15 = 5 ("DJAI " chip+pad) + 10 body cells: the bold pair fills line one,
    // and the continuation hang-indents under the body, not under the chip.
    let lines = build_transcript_lines(&app, 15);
    assert_eq!(lines[0].text.as_ref(), "DJAI alpha beta");
    assert_eq!(lines[1].text.as_ref(), "     gamma");
}
