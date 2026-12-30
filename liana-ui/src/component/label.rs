use std::fmt::Display;

use iced::{
    widget::{column, row, Space},
    Alignment,
};
use liana::label::Label;
use liana_i18n::t;

use crate::{
    component::{
        text::TextSpec,
        tooltip::{help_text, tooltip_custom},
    },
    icon, p_row, theme,
    widget::{priority, Element, SpaceExt, TruncatedText},
};

use super::{
    button::{btn_cancel, btn_generate, btn_icon_edit, btn_save},
    form::{Form, Value},
    modal::modal_view,
};

/// Room for the shortest cut text.
pub const TEXT_MIN_WIDTH: u32 = 40;
/// Room for the shortest cut text and the inherited label icon.
pub const LABEL_MIN_WIDTH: u32 = TEXT_MIN_WIDTH + 40;
/// Room for the narrowest label and its edit button.
pub const EDITABLE_LABEL_MIN_WIDTH: u32 = LABEL_MIN_WIDTH + 50;

pub fn display_label<'a, M: 'a>(label: &Label, spec: TextSpec) -> Element<'a, M> {
    let (label, inherited_from) = match label {
        Label::Own(label) => (label.clone(), None),
        Label::Payment(label) => (label.clone(), Some(t!("label-inherited-payment"))),
        Label::Transaction(label) => (label.clone(), Some(t!("label-inherited-transaction"))),
        Label::Address(label) => (label.clone(), Some(t!("label-inherited-address"))),
        Label::Funding(label) => (label.clone(), Some(t!("label-inherited-funding"))),
        Label::None => (t!("common-no-label-parenthesized"), None),
    };
    let text = TruncatedText::new(label, spec)
        .style(theme::text::primary)
        .tooltip();
    let info = inherited_from.map(|help| {
        let icon = icon::tooltip_icon().style(theme::text::secondary);
        tooltip_custom(help_text(help), icon, iced::widget::tooltip::Position::Top)
    });
    p_row![priority::truncate(1, TEXT_MIN_WIDTH, text), info]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
}

pub fn editable_label<'a, M: 'a + Clone>(label: &Label, spec: TextSpec, msg: M) -> Element<'a, M> {
    let edit = btn_icon_edit(Some(msg));
    p_row![
        priority::truncate(1, LABEL_MIN_WIDTH, display_label(label, spec)),
        edit
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

pub const LABEL_MAX_LENGTH: usize = 80;

pub fn edit_label_modal<'a, M: 'a + Clone, C>(
    title: impl Display,
    descr: impl Display,
    value: &Value<String>,
    on_change: C,
    confirm: M,
    close: M,
    is_new: bool,
) -> Element<'a, M>
where
    C: 'static + Fn(String) -> M,
{
    // An empty label is not an error (no warning shown), but it cannot be saved,
    // so the confirm button stays disabled until a label is entered.
    let confirm = (value.valid && !value.value.is_empty()).then_some(confirm);
    let input = Form::new(descr, value, on_change).warning(t!("label-invalid-length"));
    let input = match &confirm {
        Some(c) => input.on_submit(c.clone()),
        None => input,
    };
    let cancel = if is_new {
        None
    } else {
        Some(btn_cancel(Some(close.clone())))
    };
    let ok = if is_new {
        btn_generate(confirm)
    } else {
        btn_save(confirm, true)
    };
    let btn_row = row![Space::fill_width(), cancel, ok].spacing(12);
    let content = column![input, btn_row].spacing(28);
    modal_view(
        Some(title),
        None,
        Some(close),
        super::modal::ModalWidth::M,
        content,
    )
}
