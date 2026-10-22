//! Single line text cut with an ellipsis to the width it is given.

use std::ops::Range;

use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        text::{Renderer as _, Wrapping},
        widget::{tree, Operation, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    widget::{text::Style, tooltip::Position},
    Event, Length, Pixels, Rectangle, Size, Vector,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    component::{
        text::{self, TextSpec},
        tooltip::{help_text, tooltip_custom},
    },
    theme::Theme,
    widget::{priority_row::ROUNDING, Element},
};

type Renderer = iced::Renderer;

const ELLIPSIS: &str = "…";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ellipsis {
    End,
    /// Keeps the head and the tail, for addresses and txids.
    Middle,
    // The variants below cut like `Middle` when the char does not appear exactly once, or when
    // what they keep whole does not fit.
    /// Cuts the middle of what precedes the char and keeps the rest whole, for emails.
    MiddleBefore(char),
    /// Keeps everything up to the char whole and cuts the middle of what follows.
    MiddleAfter(char),
    /// Cuts around the char, keeping at least this many characters on each side.
    MiddleAt(char, usize),
}

pub struct TruncatedText<'a, Message> {
    content: String,
    spec: TextSpec,
    style: Option<fn(&Theme) -> Style>,
    ellipsis: Ellipsis,
    tooltip: bool,
    /// Full content until layout rebuilds it with the cut content.
    shown: Element<'a, Message>,
}

#[derive(Debug, Default)]
struct State {
    cut: bool,
}

impl<'a, Message: 'a> TruncatedText<'a, Message> {
    pub fn new(content: impl Into<String>, spec: TextSpec) -> Self {
        let content = content.into();
        Self {
            shown: text::apply(&content, spec).wrapping(Wrapping::None).into(),
            content,
            spec,
            style: None,
            ellipsis: Ellipsis::End,
            tooltip: false,
        }
    }

    pub fn style(mut self, style: fn(&Theme) -> Style) -> Self {
        self.style = Some(style);
        self.shown = self.render(&self.content);
        self
    }

    pub fn middle(mut self) -> Self {
        self.ellipsis = Ellipsis::Middle;
        self
    }

    /// Cut the middle of what precedes `anchor`, like the local part of an email with `'@'`.
    pub fn middle_before(mut self, anchor: char) -> Self {
        self.ellipsis = Ellipsis::MiddleBefore(anchor);
        self
    }

    /// Cut the middle of what follows `anchor`, like the address of a URI with `':'`.
    pub fn middle_after(mut self, anchor: char) -> Self {
        self.ellipsis = Ellipsis::MiddleAfter(anchor);
        self
    }

    /// Cut around `anchor`, keeping at least `min_chunk` characters on each side.
    pub fn middle_at(mut self, anchor: char, min_chunk: usize) -> Self {
        self.ellipsis = Ellipsis::MiddleAt(anchor, min_chunk);
        self
    }

    /// Show the full text on hover when it was cut.
    pub fn tooltip(mut self) -> Self {
        self.tooltip = true;
        self.shown = self.render(&self.content);
        self
    }

    fn render(&self, shown: &str) -> Element<'a, Message> {
        let text = text::apply(shown, self.spec).wrapping(Wrapping::None);
        let text = match self.style {
            Some(style) => text.style(style),
            None => text,
        };
        if self.tooltip {
            tooltip_custom(help_text(&self.content), text, Position::Top).into()
        } else {
            text.into()
        }
    }
}

/// How many graphemes stay on each side of the ellipsis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Kept {
    head: usize,
    tail: usize,
}

impl Kept {
    fn middle(kept: usize) -> Self {
        Self {
            head: kept.div_ceil(2),
            tail: kept / 2,
        }
    }

    /// Removes evenly from the inner end of both sides, a side stops giving at `min_chunk`.
    fn around(sides: Kept, min_chunk: usize, kept: usize) -> Self {
        let removed = sides.head + sides.tail - kept;
        let head_spare = sides.head.saturating_sub(min_chunk);
        let tail_spare = sides.tail.saturating_sub(min_chunk);
        let from_tail = (removed / 2)
            .min(tail_spare)
            .max(removed.saturating_sub(head_spare));
        Self {
            head: sides.head - (removed - from_tail),
            tail: sides.tail - from_tail,
        }
    }
}

/// `content` cut to fit `max_width` with an ellipsis, `None` when it fits whole. Falls back to the
/// ellipsis alone when nothing else fits.
fn cut(
    content: &str,
    ellipsis: Ellipsis,
    max_width: f32,
    measure: impl Fn(&str) -> f32,
) -> Option<String> {
    let max_width = max_width + ROUNDING;
    if measure(content) <= max_width {
        return None;
    }
    let graphemes: Vec<&str> = content.graphemes(true).collect();
    let fits = |shown: &str| measure(shown) <= max_width;
    let shown = cut_at_anchor(&graphemes, ellipsis, fits)
        .or_else(|| {
            longest_fitting(
                &graphemes,
                1..graphemes.len(),
                fits,
                |kept| match ellipsis {
                    Ellipsis::End => Kept {
                        head: kept,
                        tail: 0,
                    },
                    _ => Kept::middle(kept),
                },
            )
        })
        .unwrap_or_else(|| ELLIPSIS.to_string());
    Some(shown)
}

/// `None` without a single anchor in `graphemes`, or when what must stay whole does not fit.
fn cut_at_anchor(
    graphemes: &[&str],
    ellipsis: Ellipsis,
    fits: impl Fn(&str) -> bool,
) -> Option<String> {
    let (Ellipsis::MiddleBefore(anchor)
    | Ellipsis::MiddleAfter(anchor)
    | Ellipsis::MiddleAt(anchor, _)) = ellipsis
    else {
        return None;
    };
    let head = single_position(graphemes, anchor)?;
    let tail = graphemes.len() - head - 1;
    match ellipsis {
        Ellipsis::End | Ellipsis::Middle => None,
        Ellipsis::MiddleBefore(_) => longest_fitting(graphemes, 1..head, fits, |kept| {
            let before = Kept::middle(kept);
            Kept {
                tail: before.tail + 1 + tail,
                ..before
            }
        }),
        Ellipsis::MiddleAfter(_) => longest_fitting(graphemes, 1..tail, fits, |kept| {
            let after = Kept::middle(kept);
            Kept {
                head: head + 1 + after.head,
                ..after
            }
        }),
        Ellipsis::MiddleAt(_, min_chunk) => {
            let least = head.min(min_chunk) + tail.min(min_chunk);
            longest_fitting(graphemes, least..head + tail + 1, fits, |kept| {
                Kept::around(Kept { head, tail }, min_chunk, kept)
            })
        }
    }
}

/// Position of `anchor`, `None` unless it appears exactly once.
fn single_position(graphemes: &[&str], anchor: char) -> Option<usize> {
    let mut positions = graphemes
        .iter()
        .enumerate()
        .filter(|(_, grapheme)| grapheme.chars().eq([anchor]))
        .map(|(i, _)| i);
    let position = positions.next()?;
    positions.next().is_none().then_some(position)
}

/// Longest cut that fits among the `counts` of graphemes to keep, `None` when none does.
fn longest_fitting(
    graphemes: &[&str],
    counts: Range<usize>,
    fits: impl Fn(&str) -> bool,
    split: impl Fn(usize) -> Kept,
) -> Option<String> {
    let shown = |count| ellipsize(graphemes, split(count));
    if counts.is_empty() || !fits(&shown(counts.start)) {
        return None;
    }
    let mut fitting = counts.start;
    let mut too_many = counts.end;
    while too_many - fitting > 1 {
        let count = (fitting + too_many) / 2;
        if fits(&shown(count)) {
            fitting = count;
        } else {
            too_many = count;
        }
    }
    Some(shown(fitting))
}

fn ellipsize(graphemes: &[&str], kept: Kept) -> String {
    let mut shown = graphemes[..kept.head].concat();
    shown.push_str(ELLIPSIS);
    shown.push_str(&graphemes[graphemes.len() - kept.tail..].concat());
    shown
}

impl<'a, Message: 'a> Widget<Message, Theme, Renderer> for TruncatedText<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.shown)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.shown));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = self
            .spec
            .size
            .map(Pixels::from)
            .unwrap_or_else(|| renderer.default_size());
        let cut = cut(&self.content, self.ellipsis, limits.max().width, |s| {
            text::width(s, self.spec.font, size)
        });
        tree.state.downcast_mut::<State>().cut = cut.is_some();
        self.shown = self.render(cut.as_deref().unwrap_or(&self.content));
        self.shown
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.shown.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.shown.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.shown.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.shown
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        if !tree.state.downcast_ref::<State>().cut {
            return None;
        }
        self.shown.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<TruncatedText<'a, Message>> for Element<'a, Message> {
    fn from(text: TruncatedText<'a, Message>) -> Self {
        Element::new(text)
    }
}

#[cfg(test)]
mod tests {
    use unicode_segmentation::UnicodeSegmentation;

    use crate::widget::truncated_text::{cut, Ellipsis};

    fn ten_per_grapheme(s: &str) -> f32 {
        s.graphemes(true).count() as f32 * 10.0
    }

    #[test]
    fn exact_fit_is_not_cut() {
        assert_eq!(cut("abcde", Ellipsis::End, 50.0, ten_per_grapheme), None);
    }

    #[test]
    fn rounding_error_is_not_cut() {
        assert_eq!(
            cut("abcde", Ellipsis::End, 49.999996, ten_per_grapheme),
            None
        );
    }

    #[test]
    fn end() {
        assert_eq!(
            cut("abcdefghij", Ellipsis::End, 50.0, ten_per_grapheme),
            Some("abcd…".to_string())
        );
    }

    #[test]
    fn middle() {
        assert_eq!(
            cut("abcdefghij", Ellipsis::Middle, 50.0, ten_per_grapheme),
            Some("ab…ij".to_string())
        );
        assert_eq!(
            cut("abcdefghij", Ellipsis::Middle, 60.0, ten_per_grapheme),
            Some("abc…ij".to_string())
        );
    }

    #[test]
    fn middle_before_keeps_the_rest_whole() {
        let before_at = Ellipsis::MiddleBefore('@');
        assert_eq!(
            cut("abcdefgh@xy.z", before_at, 100.0, ten_per_grapheme),
            Some("ab…gh@xy.z".to_string())
        );
        assert_eq!(
            cut("abcdefgh@xy.z", before_at, 70.0, ten_per_grapheme),
            Some("a…@xy.z".to_string())
        );
        assert_eq!(
            cut("abcdefgh@xy.z", before_at, 130.0, ten_per_grapheme),
            None
        );
    }

    #[test]
    fn middle_before_falls_back_to_middle() {
        let before_at = Ellipsis::MiddleBefore('@');
        // No room for the rest.
        assert_eq!(
            cut("abcdefgh@xy.z", before_at, 60.0, ten_per_grapheme),
            Some("abc….z".to_string())
        );
        // Nothing to cut before the char.
        assert_eq!(
            cut("@abcdefg", before_at, 50.0, ten_per_grapheme),
            Some("@a…fg".to_string())
        );
        // Char missing, then repeated.
        assert_eq!(
            cut("abcdefghij", before_at, 50.0, ten_per_grapheme),
            Some("ab…ij".to_string())
        );
        assert_eq!(
            cut("abcd@ef@gh", before_at, 50.0, ten_per_grapheme),
            Some("ab…gh".to_string())
        );
        assert_eq!(
            cut("abc@d", before_at, 0.0, ten_per_grapheme),
            Some("…".to_string())
        );
    }

    #[test]
    fn middle_after_keeps_the_start_whole() {
        let after_colon = Ellipsis::MiddleAfter(':');
        for (max_width, shown) in [
            (100.0, "xy:abc…fgh"),
            (50.0, "xy:a…"),
            // No room for the start.
            (40.0, "xy…h"),
            (0.0, "…"),
        ] {
            assert_eq!(
                cut("xy:abcdefgh", after_colon, max_width, ten_per_grapheme),
                Some(shown.to_string())
            );
        }
        assert_eq!(
            cut("xy:abcdefgh", after_colon, 110.0, ten_per_grapheme),
            None
        );
        // Nothing to cut after the char.
        assert_eq!(
            cut("abcdefg:", after_colon, 50.0, ten_per_grapheme),
            Some("ab…g:".to_string())
        );
    }

    #[test]
    fn middle_at_cuts_around_the_char() {
        let at = Ellipsis::MiddleAt('@', 2);
        for (max_width, shown) in [
            (120.0, "abcdefg…xy.z"),
            (100.0, "abcdef…y.z"),
            // The tail is down to its minimum, only the head gives way.
            (70.0, "abcd….z"),
            (50.0, "ab….z"),
            // No room for both chunks.
            (40.0, "ab…z"),
        ] {
            assert_eq!(
                cut("abcdefgh@xy.z", at, max_width, ten_per_grapheme),
                Some(shown.to_string())
            );
        }
        assert_eq!(cut("abcdefgh@xy.z", at, 130.0, ten_per_grapheme), None);
    }

    #[test]
    fn middle_at_keeps_a_side_shorter_than_the_chunk() {
        assert_eq!(
            cut(
                "a@bcdefgh",
                Ellipsis::MiddleAt('@', 3),
                50.0,
                ten_per_grapheme
            ),
            Some("a…fgh".to_string())
        );
    }

    #[test]
    fn multi_byte_graphemes() {
        assert_eq!(
            cut("ééééé", Ellipsis::End, 30.0, ten_per_grapheme),
            Some("éé…".to_string())
        );
        assert_eq!(
            cut("ééééé", Ellipsis::Middle, 40.0, ten_per_grapheme),
            Some("éé…é".to_string())
        );
    }

    #[test]
    fn combining_marks_kept_whole() {
        assert_eq!(
            cut(
                "e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}",
                Ellipsis::End,
                30.0,
                ten_per_grapheme
            ),
            Some("e\u{301}e\u{301}…".to_string())
        );
    }

    #[test]
    fn only_ellipsis_fits() {
        assert_eq!(
            cut("abc", Ellipsis::End, 10.0, ten_per_grapheme),
            Some("…".to_string())
        );
    }

    #[test]
    fn nothing_fits() {
        assert_eq!(
            cut("abc", Ellipsis::End, 0.0, ten_per_grapheme),
            Some("…".to_string())
        );
        assert_eq!(
            cut("abc", Ellipsis::Middle, 0.0, ten_per_grapheme),
            Some("…".to_string())
        );
    }
}
