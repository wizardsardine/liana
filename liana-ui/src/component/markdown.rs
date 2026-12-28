//! A view for the small subset of Markdown our release notes are written in: headings,
//! paragraphs, bullet lists, inline code and links. Anything else is displayed as written.

use iced::{
    widget::{rich_text, row, span, text::Span, Space},
    Font,
};

use crate::{
    component::text::{new, TextSpec},
    font,
    spacing::{HSpacing, VSpacing},
    theme,
    widget::*,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Code(String),
    Link { text: String, url: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A heading and its level, starting from 1.
    Heading(usize, Vec<Inline>),
    Paragraph(Vec<Inline>),
    /// A bullet list item and its nesting depth, starting from 0.
    Item(usize, Vec<Inline>),
}

/// A block being read: its text may span several lines.
enum Pending {
    Paragraph(String),
    Item(usize, String),
}

impl Pending {
    fn push_line(&mut self, line: &str) {
        let (Self::Paragraph(text) | Self::Item(_, text)) = self;
        text.push(' ');
        text.push_str(line);
    }

    fn into_block(self) -> Block {
        match self {
            Self::Paragraph(text) => Block::Paragraph(parse_inline(&text)),
            Self::Item(depth, text) => Block::Item(depth, parse_inline(&text)),
        }
    }
}

pub fn parse(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut pending: Option<Pending> = None;
    for line in source.lines() {
        let content = line.trim();
        if content.is_empty() {
            blocks.extend(pending.take().map(Pending::into_block));
            continue;
        }
        let level = content.chars().take_while(|c| *c == '#').count();
        if let Some(title) = content[level..].strip_prefix(' ').filter(|_| level > 0) {
            blocks.extend(pending.take().map(Pending::into_block));
            blocks.push(Block::Heading(level, parse_inline(title.trim())));
        } else if let Some(item) = content.strip_prefix("- ") {
            blocks.extend(pending.take().map(Pending::into_block));
            let indent = line.len() - line.trim_start().len();
            pending = Some(Pending::Item(indent / 2, item.trim().to_string()));
        } else if let Some(pending) = &mut pending {
            pending.push_line(content);
        } else {
            pending = Some(Pending::Paragraph(content.to_string()));
        }
    }
    blocks.extend(pending.map(Pending::into_block));
    blocks
}

/// The code span or link `text` starts with, and the length it takes.
fn parse_markup(text: &str) -> Option<(Inline, usize)> {
    if let Some(rest) = text.strip_prefix('`') {
        let end = rest.find('`').filter(|end| *end > 0)?;
        return Some((Inline::Code(rest[..end].to_string()), end + 2));
    }
    let rest = text.strip_prefix('[')?;
    let label_end = rest.find(']')?;
    let url = rest[label_end + 1..].strip_prefix('(')?;
    let url_end = url.find(')')?;
    // A link text is often a code span.
    let label = rest[..label_end].trim_matches('`');
    if label.is_empty() || url_end == 0 {
        return None;
    }
    Some((
        Inline::Link {
            text: label.to_string(),
            url: url[..url_end].to_string(),
        },
        label_end + url_end + 4,
    ))
}

fn parse_inline(text: &str) -> Vec<Inline> {
    let mut inlines = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some((inline, len)) = parse_markup(rest) {
            if !plain.is_empty() {
                inlines.push(Inline::Text(std::mem::take(&mut plain)));
            }
            inlines.push(inline);
            rest = &rest[len..];
        } else {
            plain.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    if !plain.is_empty() {
        inlines.push(Inline::Text(plain));
    }
    inlines
}

fn spans(inlines: &[Inline]) -> Vec<Span<'_, String, Font>> {
    inlines
        .iter()
        .map(|inline| match inline {
            Inline::Text(text) => span(text.as_str()),
            Inline::Code(code) => span(code.as_str()).font(font::MEDIUM),
            Inline::Link { text, url } => span(text.as_str()).underline(true).link(url.clone()),
        })
        .collect()
}

fn rich<'a, M: Clone + 'a>(
    inlines: &'a [Inline],
    spec: TextSpec,
    on_link: impl Fn(String) -> M + 'a,
) -> Element<'a, M> {
    let text = rich_text(spans(inlines))
        .font(spec.font)
        .on_link_click(on_link);
    match spec.size {
        Some(size) => text.size(size).into(),
        None => text.into(),
    }
}

/// Display the blocks. `on_link` gets the url of a clicked link.
pub fn view<'a, M: Clone + 'a>(
    blocks: &'a [Block],
    on_link: impl Fn(String) -> M + Clone + 'a,
) -> Element<'a, M> {
    blocks
        .iter()
        .fold(Column::new().spacing(VSpacing::S), |content, block| {
            let on_link = on_link.clone();
            match block {
                Block::Heading(level, inlines) => {
                    let spec = match level {
                        1 => new::D2_SPEC,
                        2 => new::D3_SPEC,
                        3 => new::D4_SPEC,
                        _ => new::B4_BOLD_SPEC,
                    };
                    content
                        .push(Space::with_height(VSpacing::S))
                        .push(rich(inlines, spec, on_link))
                }
                Block::Paragraph(inlines) => content.push(rich(inlines, new::B4_SPEC, on_link)),
                Block::Item(depth, inlines) => content.push(
                    row![
                        Space::with_width(HSpacing::L.pixels() * *depth as u32),
                        new::b4("•").style(theme::text::secondary),
                        rich(inlines, new::B4_SPEC, on_link),
                    ]
                    .spacing(HSpacing::M),
                ),
            }
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Inline {
        Inline::Text(text.to_string())
    }

    #[test]
    fn parse_blocks() {
        let source = "## 16.0\n\nThis release brings\nmany things.\n\n### Features\n\n- First item\n  on two lines.\n- Second item:\n    - nested\n#hashtag\n";
        assert_eq!(
            parse(source),
            vec![
                Block::Heading(2, vec![text("16.0")]),
                Block::Paragraph(vec![text("This release brings many things.")]),
                Block::Heading(3, vec![text("Features")]),
                Block::Item(0, vec![text("First item on two lines.")]),
                Block::Item(0, vec![text("Second item:")]),
                Block::Item(2, vec![text("nested #hashtag")]),
            ]
        );
    }

    #[test]
    fn parse_inlines() {
        assert_eq!(
            parse_inline(
                "Add `checkrbf`, see [`doc/API.md`](doc/API.md) and [this](https://a.b/c)."
            ),
            vec![
                text("Add "),
                Inline::Code("checkrbf".to_string()),
                text(", see "),
                Inline::Link {
                    text: "doc/API.md".to_string(),
                    url: "doc/API.md".to_string()
                },
                text(" and "),
                Inline::Link {
                    text: "this".to_string(),
                    url: "https://a.b/c".to_string()
                },
                text("."),
            ]
        );
        // What is not markup is kept as written.
        assert_eq!(
            parse_inline("a ` b [c] (d) [e]() é"),
            vec![text("a ` b [c] (d) [e]() é")]
        );
    }
}
