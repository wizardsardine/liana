use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{tree, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    Event, Length, Rectangle, Size,
};

use crate::{theme, widget::Element as LianaElement};

#[derive(Debug, Clone, Copy, Default)]
struct HideableState {
    hidden: bool,
}

impl HideableState {
    fn toggle(&mut self) {
        self.hidden = !self.hidden;
    }

    fn index(&self) -> usize {
        usize::from(self.hidden)
    }
}

pub struct Hideable<'a, Message> {
    children: [LianaElement<'a, Message>; 2],
}

pub fn hideable<'a, Message: 'a>(
    content: impl Into<LianaElement<'a, Message>>,
    placeholder: impl Into<LianaElement<'a, Message>>,
) -> Hideable<'a, Message> {
    Hideable::new(content, placeholder)
}

impl<'a, Message: 'a> Hideable<'a, Message> {
    pub fn new(
        content: impl Into<LianaElement<'a, Message>>,
        placeholder: impl Into<LianaElement<'a, Message>>,
    ) -> Self {
        Self {
            children: [content.into(), placeholder.into()],
        }
    }
}

impl<'a, Message: 'a> Widget<Message, theme::Theme, iced::Renderer> for Hideable<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<HideableState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(HideableState::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let i = tree.state.downcast_ref::<HideableState>().index();
        self.children[i]
            .as_widget_mut()
            .layout(&mut tree.children[i], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            if cursor.is_over(layout.bounds()) {
                let state = tree.state.downcast_mut::<HideableState>();
                state.toggle();
                shell.invalidate_layout();
                shell.request_redraw();
                shell.capture_event();
                return;
            }
        }
        let i = tree.state.downcast_ref::<HideableState>().index();
        self.children[i].as_widget_mut().update(
            &mut tree.children[i],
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
        renderer: &mut iced::Renderer,
        theme: &theme::Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let i = tree.state.downcast_ref::<HideableState>().index();
        self.children[i].as_widget().draw(
            &tree.children[i],
            renderer,
            theme,
            defaults,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

impl<'a, Message: 'a> From<Hideable<'a, Message>> for LianaElement<'a, Message> {
    fn from(hideable: Hideable<'a, Message>) -> Self {
        LianaElement::new(hideable)
    }
}
