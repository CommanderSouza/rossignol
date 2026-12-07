use ratatui::style::Color;

use super::*;

#[test]
fn wraps_on_words_when_possible() {
    assert_eq!(
        wrap_text_cells("alpha beta gamma", 10),
        vec!["alpha beta".to_owned(), "gamma".to_owned()]
    );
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
