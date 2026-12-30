mod copy_button;
mod cursor;
mod editor;
mod fit;
pub mod hover_tooltip;
mod menu;
pub mod menu_button;
pub mod modal;
pub mod priority;
mod priority_row;
pub mod text_input;
mod truncated_text;

use iced::Length;

use crate::theme::Theme;

pub type Renderer = iced::Renderer;
pub type Element<'a, Message> = iced::Element<'a, Message, Theme, Renderer>;
pub type Container<'a, Message> = iced::widget::Container<'a, Message, Theme, Renderer>;
pub type Column<'a, Message> = iced::widget::Column<'a, Message, Theme, Renderer>;
pub type Row<'a, Message> = iced::widget::Row<'a, Message, Theme, Renderer>;
pub type Stack<'a, Message> = iced::widget::Stack<'a, Message, Theme, Renderer>;
pub type Button<'a, Message> = iced::widget::Button<'a, Message, Theme, Renderer>;
pub type BistateButton<'a, Message> = copy_button::BistateButton<'a, Message, Theme, Renderer>;
pub type MenuButton<'a, Message> = menu_button::MenuButton<'a, Message, Theme, Renderer>;
pub type Fit<'a, Message> = fit::Fit<'a, Message>;
pub type PriorityRow<'a, Message> = priority_row::PriorityRow<'a, Message>;
pub type TruncatedText<'a, Message> = truncated_text::TruncatedText<'a, Message>;
pub type CheckBox<'a, Message> = iced::widget::Checkbox<'a, Message, Theme, Renderer>;
pub type Radio<'a, Message> = iced::widget::Radio<'a, Message, Theme, Renderer>;
pub type Text<'a> = iced::widget::Text<'a, Theme, Renderer>;
pub type Toggler<'a, Message> = iced::widget::Toggler<'a, Message, Theme, Renderer>;
pub type TextInput<'a, Message> = text_input::TextInput<'a, Message, Theme, Renderer>;
pub type Tooltip<'a> = iced::widget::Tooltip<'a, Theme, Renderer>;
pub type ProgressBar<'a> = iced::widget::ProgressBar<'a, Theme>;
pub type Slider<'a, T, Message> = iced::widget::Slider<'a, T, Message, Theme>;
pub type PickList<'a, T, L, V, Message> =
    iced::widget::PickList<'a, T, L, V, Message, Theme, Renderer>;
pub type Scrollable<'a, Message> = iced::widget::Scrollable<'a, Message, Theme, Renderer>;
pub type Svg<'a> = iced::widget::Svg<'a, Theme>;

/// Extension trait to restore `push_maybe` for `Column`, removed in iced 0.14.
pub trait ColumnExt<'a, Message> {
    fn push_maybe(self, child: Option<impl Into<Element<'a, Message>>>) -> Self;
}

impl<'a, Message> ColumnExt<'a, Message> for Column<'a, Message> {
    fn push_maybe(self, child: Option<impl Into<Element<'a, Message>>>) -> Self {
        if let Some(child) = child {
            self.push(child)
        } else {
            self
        }
    }
}

/// Extension trait to restore `with_width` and `with_height` for `Space`, removed in iced 0.14.
pub trait SpaceExt {
    fn with_width(width: impl Into<iced::Length>) -> iced::widget::Space;
    fn with_height(height: impl Into<iced::Length>) -> iced::widget::Space;
    fn fill_width() -> iced::widget::Space;
    fn fill_height() -> iced::widget::Space;
}

impl SpaceExt for iced::widget::Space {
    fn with_width(width: impl Into<iced::Length>) -> iced::widget::Space {
        iced::widget::Space::new().width(width)
    }
    fn with_height(height: impl Into<iced::Length>) -> iced::widget::Space {
        iced::widget::Space::new().height(height)
    }

    fn fill_width() -> iced::widget::Space {
        iced::widget::Space::new().width(Length::Fill)
    }

    fn fill_height() -> iced::widget::Space {
        iced::widget::Space::new().height(Length::Fill)
    }
}

/// Extension trait to restore `push_maybe` for `Row`, removed in iced 0.14.
pub trait RowExt<'a, Message> {
    fn push_maybe(self, child: Option<impl Into<Element<'a, Message>>>) -> Self;
}

impl<'a, Message> RowExt<'a, Message> for Row<'a, Message> {
    fn push_maybe(self, child: Option<impl Into<Element<'a, Message>>>) -> Self {
        if let Some(child) = child {
            self.push(child)
        } else {
            self
        }
    }
}
