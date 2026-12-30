use std::fmt::Display;

use iced::{
    alignment::{Horizontal, Vertical},
    widget::{
        button::{Status, Style},
        column, row, Space,
    },
    Length, Padding,
};

use iced::widget::Container;

use bitcoin::{
    bip32::{ChildNumber, Fingerprint},
    Network,
};
use liana_i18n::t;

use crate::{
    color,
    component::{
        badge::{self, Tile},
        button,
        form::{self, Value},
        label::TEXT_MIN_WIDTH,
        list::{self, DeviceStatus},
        pick_list,
        text::new::{b1_bold, b4_medium, b5_bold, b5_medium, caption, small_caption, B1_BOLD_SPEC},
        tooltip,
    },
    icon, p_row,
    theme::{self, Theme},
};

use crate::{
    spacing::{HSpacing, VSpacing},
    widget::{
        priority, Button, CheckBox, Column, ColumnExt, Element, PickList, SpaceExt, TruncatedText,
    },
};

pub const BTN_W: u32 = list::STANDARD_ENTRY_WIDTH as u32;
pub const V_SPACING: VSpacing = VSpacing::S;
pub const H_SPACING: HSpacing = HSpacing::S;
pub const MODAL_PADDING: f32 = 20.0;
const MODAL_SPACING: VSpacing = VSpacing::M;
const TOKEN_PLACEHOLDER: &str = "aaaa-bbbb-cccc";
const MNEMONIC_PLACEHOLDER: &str = "code code code code code code code code code code code brave";

/// Modal width presets.
#[derive(Debug, Clone, Copy)]
pub enum ModalWidth {
    S = 400,
    M = 550,
    L = 650,
    XL = 720,
    XXL = 800,
}

impl From<ModalWidth> for Length {
    fn from(val: ModalWidth) -> Self {
        Length::Fixed(val as u16 as f32)
    }
}

/// Keep backward compat for code referencing MODAL_WIDTH.
pub const MODAL_WIDTH: u16 = ModalWidth::L as u16;

/// Type alias for the container style function used by modal views.
pub type ContainerStyle = fn(&Theme) -> iced::widget::container::Style;

/// Standard modal wrapper: card theme + header + content with consistent
/// padding, spacing, and width.
pub fn modal_view<'a, M: 'a + Clone, C>(
    title: Option<impl Display>,
    back_message: Option<M>,
    close_message: Option<M>,
    width: ModalWidth,
    content: C,
) -> Element<'a, M>
where
    C: Into<Element<'a, M>>,
{
    modal_view_with_theme(
        title,
        back_message,
        close_message,
        width,
        content,
        theme::card::modal,
    )
}

/// Like [`modal_view`] with a title cut to the modal width, for a title holding a user chosen name.
pub fn modal_view_truncated<'a, M: 'a + Clone>(
    title: String,
    back_message: Option<M>,
    close_message: Option<M>,
    width: ModalWidth,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    let title = TruncatedText::new(title, B1_BOLD_SPEC).tooltip();
    let back = back_message.map(button::btn_modal_previous);
    let close = close_message.map(|m| button::btn_modal_close(Some(m)));
    let header = p_row![
        back,
        priority::truncate(1, TEXT_MIN_WIDTH, title),
        Space::fill_width(),
        close
    ]
    .align_y(Vertical::Center);
    modal_card(header, width, content, theme::card::modal)
}

/// Like [`modal_view`] but accepts a custom container style.
pub fn modal_view_with_theme<'a, M: 'a + Clone, C>(
    title: Option<impl Display>,
    back_message: Option<M>,
    close_message: Option<M>,
    width: ModalWidth,
    content: C,
    style: ContainerStyle,
) -> Element<'a, M>
where
    C: Into<Element<'a, M>>,
{
    modal_card(
        header(title, back_message, close_message),
        width,
        content,
        style,
    )
}

fn modal_card<'a, M: 'a>(
    header: impl Into<Element<'a, M>>,
    width: ModalWidth,
    content: impl Into<Element<'a, M>>,
    style: ContainerStyle,
) -> Element<'a, M> {
    let col = column![header.into(), content.into()]
        .spacing(MODAL_SPACING)
        .padding(MODAL_PADDING)
        .width(width as u32);

    let padding = Padding {
        top: 0.0,
        right: MODAL_PADDING,
        bottom: MODAL_PADDING,
        left: MODAL_PADDING,
    };
    Container::new(col).padding(padding).style(style).into()
}

pub fn widget_style(theme: &Theme, status: Status) -> Style {
    theme::button::secondary(theme, status)
}

pub fn header<'a, M: 'a + Clone>(
    label: Option<impl Display>,
    back_message: Option<M>,
    close_message: Option<M>,
) -> Element<'a, M> {
    let back = back_message.map(button::btn_modal_previous);
    let title = label.map(b1_bold);
    let close = close_message.map(|m| button::btn_modal_close(Some(m)));
    row![back, title, Space::with_width(Length::Fill), close]
        .align_y(Vertical::Center)
        .into()
}

pub fn optional_section<'a, Message, Collapse, Fold>(
    collapsed: bool,
    title: String,
    collapse: Collapse,
    fold: Fold,
) -> Element<'a, Message>
where
    Collapse: 'static + Fn() -> Message,
    Fold: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    let icon = if collapsed {
        icon::collapsed_icon().style(theme::text::secondary)
    } else {
        icon::collapse_icon().style(theme::text::secondary)
    };

    let msg = if !collapsed { collapse() } else { fold() };

    let row = row![b5_bold(&title), icon]
        .align_y(Vertical::Center)
        .spacing(H_SPACING);

    button::btn_optional_section(row, msg).into()
}

/// Outer shell for a collapsible key/signer entry, routed through selectable
/// list entries.
pub fn collapsible_button<'a, Message, Closed, Expanded, Collapse>(
    collapsed: bool,
    closed_content: Closed,
    expanded_content: Expanded,
    collapse_message: Collapse,
) -> Element<'a, Message>
where
    Closed: Into<Element<'a, Message>>,
    Expanded: Into<Element<'a, Message>>,
    Collapse: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    if collapsed {
        button::list_entry_with_state(
            expanded_content,
            None,
            button::EntryWidth::Fill,
            true,
            false,
            None,
        )
    } else {
        button::list_entry(
            closed_content,
            None,
            button::EntryWidth::Fill,
            Some(collapse_message()),
        )
    }
}

/// The note under the label of a row importing an xpub: with taproot selected,
/// the xpub has to come from a device able to sign taproot, listed behind the
/// link.
fn taproot_xpub_note<'a, Message: Clone + 'static>(link_message: Message) -> Element<'a, Message> {
    row![
        small_caption(t!("installer-xpub-taproot-note")).style(theme::text::secondary),
        button::subtle_link_small(t!("installer-xpub-taproot-note-device"), Some(link_message)),
    ]
    .spacing(HSpacing::XS)
    .align_y(Vertical::Center)
    .into()
}

#[allow(clippy::too_many_arguments)]
fn collapsible_input_button<'a, Message, Paste, Collapse, Input>(
    collapsed: bool,
    tile: Tile,
    label: String,
    input_placeholder: String,
    input_value: &Value<String>,
    note: Option<Element<'a, Message>>,
    input_message: Option<Input>,
    paste_message: Option<Paste>,
    collapse_message: Collapse,
) -> Element<'a, Message>
where
    Input: 'static + Fn(String) -> Message,
    Paste: 'static + Fn() -> Message,
    Collapse: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    let form = if let Some(input_message) = input_message {
        form::Form::new(&input_placeholder, input_value, input_message)
    } else {
        form::Form::new_disabled(&input_placeholder, input_value)
    }
    .padding(10);
    let paste = paste_message.map(|m| button::btn_paste_icon(Some(m())));

    if collapsed {
        let line = row![form, paste].spacing(H_SPACING);
        let col = Column::new()
            .push(row![
                caption(label).style(theme::text::primary),
                Space::fill_width()
            ])
            .push_maybe(note)
            .push(line)
            .width(Length::Fill);
        let content = row![badge::tile(tile), col]
            .align_y(Vertical::Center)
            .spacing(list::ENTRY_H_SPACING)
            .width(Length::Fill);
        button::list_entry_with_state(content, None, button::EntryWidth::Fill, true, false, None)
    } else {
        let designation = Column::new().push(caption(label)).push_maybe(note);
        let content = row![badge::tile(tile), designation]
            .spacing(list::ENTRY_H_SPACING)
            .align_y(Vertical::Center)
            .width(Length::Fill);
        button::list_entry(
            content,
            None,
            button::EntryWidth::Fill,
            Some(collapse_message()),
        )
    }
}

/// Like [`collapsible_input_button`] but the form is gated behind a
/// disclaimer checkbox: the expanded button shows the checkbox first
/// (`!ack`), then swaps to the form once the user toggles it on (`ack`).
#[allow(clippy::too_many_arguments)]
fn acked_input_button<'a, Message, Ack, Input, Paste, Collapse>(
    collapsed: bool,
    ack: bool,
    tile: Tile,
    label: impl Into<String>,
    disclaimer: impl Into<String>,
    input_placeholder: impl Into<String>,
    input_value: &Value<String>,
    ack_message: Ack,
    input_message: Input,
    paste_message: Paste,
    collapse_message: Collapse,
) -> Element<'a, Message>
where
    Ack: 'static + Fn(bool) -> Message,
    Input: 'static + Fn(String) -> Message,
    Paste: 'static + Fn() -> Message,
    Collapse: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    let label = label.into();
    let disclaimer = disclaimer.into();
    let input_placeholder = input_placeholder.into();
    let form = if ack {
        form::Form::new(&input_placeholder, input_value, input_message)
    } else {
        form::Form::new_disabled(&input_placeholder, input_value)
    }
    .padding(10);
    let paste = Button::new(icon::paste_icon().color(color::BLACK)).on_press(paste_message());

    let expanded = {
        let line = row![form, paste].spacing(H_SPACING);
        let check_box = CheckBox::new(ack).label(disclaimer).on_toggle(ack_message);
        let label = row![
            caption(label.clone()).color(color::WHITE),
            Space::fill_width()
        ];
        let content = if ack {
            Container::new(column![label, line])
        } else {
            Container::new(check_box)
        };
        row![badge::tile(tile), content]
            .align_y(Vertical::Center)
            .spacing(list::ENTRY_H_SPACING)
    };
    let closed = row![badge::tile(tile), caption(label)]
        .spacing(list::ENTRY_H_SPACING)
        .align_y(Vertical::Center);
    collapsible_button(collapsed, closed, expanded, collapse_message)
}

/// Where the key behind a select-key-source row comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySourceKind {
    Device,
    Airgapped,
    HotKey,
    Imported,
    Token,
}

impl From<KeySourceKind> for Tile {
    fn from(kind: KeySourceKind) -> Self {
        match kind {
            KeySourceKind::Device => Tile::Device,
            KeySourceKind::Airgapped => Tile::Qr,
            KeySourceKind::HotKey => Tile::KeyHot,
            KeySourceKind::Imported => Tile::KeyImported,
            KeySourceKind::Token => Tile::KeyService,
        }
    }
}

pub fn key_entry<'a, M: 'a + Clone>(
    kind: KeySourceKind,
    name: String,
    fingerprint: Option<String>,
    tooltip_str: Option<impl Into<String>>,
    error: Option<String>,
    mut message: Option<String>,
    on_press: Option<M>,
) -> Element<'a, M> {
    if error.is_some() {
        message = None;
    }
    let message = message.map(caption);
    let error = error.map(|e| caption(e).color(color::ORANGE));
    let tt = tooltip_str.map(|s| tooltip(s.into()));

    let designation = column![
        b5_bold(name),
        caption(fingerprint.unwrap_or(" - ".to_string()))
    ]
    .align_x(Horizontal::Left)
    .width(list::KEY_ALIAS_WIDTH);
    let row = row![
        badge::tile(kind.into()),
        designation,
        message,
        error,
        Space::fill_width(),
        tt
    ]
    .align_y(Vertical::Center)
    .spacing(list::ENTRY_H_SPACING)
    .width(Length::Fill);
    button::list_entry(row, None, button::EntryWidth::Standard, on_press)
}

/// Liana derives its keys at `48'/coin'/account'/2'`, from account 0 up to this one excluded.
pub const LIANA_ACCOUNTS: u32 = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub index: ChildNumber,
    pub fingerprint: Fingerprint,
}

impl Account {
    pub fn new(index: ChildNumber, fingerprint: Fingerprint) -> Self {
        Self { index, fingerprint }
    }
}

impl Display for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let index = self.index.to_string().replace('\'', "");
        write!(f, "{}", t!("business-account-number", index = index))
    }
}

/// Physical device rows get the device tile, the hot signer row gets a key tile.
fn device_tile(is_device: bool) -> Tile {
    if is_device {
        Tile::Device
    } else {
        Tile::KeyInternal
    }
}

fn device_designation<'a, M: 'a>(
    kind: Option<impl Display + 'a>,
    alias: Option<impl Display + 'a>,
    fingerprint: Option<impl Display + 'a>,
) -> Column<'a, M> {
    let fg = b5_medium(
        fingerprint
            .map(|fg| fg.to_string())
            .unwrap_or_else(|| " - ".to_string()),
    );
    let fg_row = if let Some(kind) = kind {
        row![b5_bold(kind), fg].spacing(5)
    } else {
        row![fg]
    };
    if let Some(alias) = alias {
        column![b4_medium(alias), fg_row]
    } else {
        column![fg_row]
    }
    .align_x(Horizontal::Left)
    .width(list::KEY_ALIAS_WIDTH)
}

pub fn device_entry<'a, M, F, K, A>(
    fingerprint: Option<F>,
    kind: Option<K>,
    alias: Option<A>,
    status: DeviceStatus,
    on_press: Option<M>,
) -> Element<'a, M>
where
    M: 'static + Clone,
    F: Display + 'a,
    K: Display + 'a,
    A: Display + 'a,
{
    signer_entry(
        device_tile(kind.is_some()),
        fingerprint,
        kind,
        alias,
        status,
        button::EntryWidth::Standard,
        on_press,
    )
}

pub fn airgapped_signer_entry<'a, M, F, K, A>(
    fingerprint: Option<F>,
    model: Option<K>,
    alias: Option<A>,
    status: DeviceStatus,
    on_press: Option<M>,
) -> Element<'a, M>
where
    M: 'static + Clone,
    F: Display + 'a,
    K: Display + 'a,
    A: Display + 'a,
{
    signer_entry(
        Tile::Qr,
        fingerprint,
        model,
        alias,
        status,
        button::EntryWidth::Standard,
        on_press,
    )
}

/// A device entry with a remove button, or room for it, as wide as a standard entry.
pub fn deletable_device_entry<'a, M, F, K, A>(
    fingerprint: Option<F>,
    kind: Option<K>,
    alias: Option<A>,
    status: DeviceStatus,
    on_press: Option<M>,
    removable: bool,
    on_delete: Option<M>,
) -> Element<'a, M>
where
    M: 'static + Clone,
    F: Display + 'a,
    K: Display + 'a,
    A: Display + 'a,
{
    let entry = signer_entry(
        device_tile(kind.is_some()),
        fingerprint,
        kind,
        alias,
        status,
        button::EntryWidth::Deletable,
        on_press,
    );
    if removable {
        list::with_delete_button(entry, on_delete)
    } else {
        list::with_delete_placeholder(entry)
    }
}

/// An air-gapped signer entry with a remove button, as wide as a standard entry.
pub fn deletable_airgapped_signer_entry<'a, M, F, K, A>(
    fingerprint: Option<F>,
    model: Option<K>,
    alias: Option<A>,
    status: DeviceStatus,
    on_press: Option<M>,
    on_delete: Option<M>,
) -> Element<'a, M>
where
    M: 'static + Clone,
    F: Display + 'a,
    K: Display + 'a,
    A: Display + 'a,
{
    let entry = signer_entry(
        Tile::Qr,
        fingerprint,
        model,
        alias,
        status,
        button::EntryWidth::Deletable,
        on_press,
    );
    list::with_delete_button(entry, on_delete)
}

pub fn add_qr_signer_entry<'a, Message, M>(on_press: Option<M>) -> Element<'a, Message>
where
    M: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    button_entry(
        Tile::Qr,
        t!("settings-add-qr-signer"),
        None::<String>,
        None,
        None,
        on_press,
    )
}

pub fn sign_qr_entry<'a, Message, M>(on_press: Option<M>) -> Element<'a, Message>
where
    M: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    button_entry(
        Tile::Qr,
        t!("psbt-sign-qr"),
        None::<String>,
        None,
        None,
        on_press,
    )
}

fn signer_entry<'a, M, F, K, A>(
    tile: Tile,
    fingerprint: Option<F>,
    kind: Option<K>,
    alias: Option<A>,
    status: DeviceStatus,
    width: button::EntryWidth,
    on_press: Option<M>,
) -> Element<'a, M>
where
    M: 'static + Clone,
    F: Display + 'a,
    K: Display + 'a,
    A: Display + 'a,
{
    let designation = device_designation(kind, alias, fingerprint);
    let trailing = Option::<Element<'a, M>>::from(status).map(|status| {
        Container::new(status)
            .width(Length::Fill)
            .align_x(Horizontal::Right)
    });
    let row = row![badge::tile(tile), designation, trailing]
        .align_y(Vertical::Center)
        .spacing(list::ENTRY_H_SPACING)
        .width(Length::Fill);
    button::list_entry(row, None, width, on_press)
}

/// Derivation-account picker: a dropdown over the Liana accounts for the given device.
pub fn account_pick_list<'a, Message: Clone + 'a>(
    fingerprint: Fingerprint,
    selected: Option<ChildNumber>,
    on_select: impl Fn(Account) -> Message + 'a,
) -> PickList<'a, Account, Vec<Account>, Account, Message> {
    let accounts: Vec<Account> = (0..LIANA_ACCOUNTS)
        .map(|i| {
            Account::new(
                ChildNumber::from_hardened_idx(i).expect("hardcoded"),
                fingerprint,
            )
        })
        .collect();
    let selected = Account::new(
        selected.unwrap_or(ChildNumber::from_hardened_idx(0).expect("hardcoded")),
        fingerprint,
    );
    pick_list::pick_list(accounts, Some(selected), on_select)
}

pub fn account_device_entry<'a, M, K, A>(
    fingerprint: Fingerprint,
    kind: Option<K>,
    alias: Option<A>,
    selected: Option<ChildNumber>,
    on_press: Option<M>,
) -> Element<'a, M>
where
    M: 'static + Clone + From<(Fingerprint, ChildNumber)>,
    K: Display + 'a,
    A: Display + 'a,
{
    let picker = account_pick_list(fingerprint, selected, |a: Account| {
        (a.fingerprint, a.index).into()
    });
    let tile = device_tile(kind.is_some());
    let designation = device_designation(kind, alias, Some(format!("#{fingerprint}")));
    let row = row![badge::tile(tile), designation, Space::fill_width(), picker]
        .align_y(Vertical::Center)
        .spacing(list::ENTRY_H_SPACING)
        .width(Length::Fill);
    button::list_entry(row, None, button::EntryWidth::Fill, on_press)
}

/// Row entry for an expected key in a registration-style flow.
pub fn registration_key_entry<'a, Message, M>(
    fingerprint: String,
    kind: Option<String>,
    alias: Option<String>,
    entry_status: list::EntryRegisterStatus,
    status: Option<String>,
    on_press: Option<M>,
) -> Element<'a, Message>
where
    M: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    let msg = on_press.map(|f| f());
    let title = alias.unwrap_or_else(|| kind.unwrap_or_else(|| fingerprint.clone()));
    let status: Option<Element<'a, Message>> = status.map(|status| b5_medium(status).into());
    let title = b5_medium(title);
    let fingerprint = caption(fingerprint).style(theme::text::secondary);
    let body = column![title, fingerprint, status]
        .spacing(2)
        .width(Length::Fill);

    list::entry_register(entry_status, body, None, msg.is_some(), msg)
}

#[allow(clippy::too_many_arguments)]
fn button_entry<'a, Message, M>(
    tile: Tile,
    label: impl Into<String>,
    tooltip_str: Option<impl Into<String>>,
    error: Option<String>,
    note: Option<Element<'a, Message>>,
    on_press: Option<M>,
) -> Element<'a, Message>
where
    M: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    let error = error.map(|e| row![caption(e).color(color::ORANGE), Space::fill_width()]);

    let tt = tooltip_str.map(|s| tooltip(s.into()));

    let designation = Column::new().push(caption(label.into())).push_maybe(note);

    let row = row![badge::tile(tile), designation, Space::fill_width(), tt]
        .spacing(list::ENTRY_H_SPACING)
        .align_y(Vertical::Center);

    let col = column![row, error].width(Length::Fill);

    let msg = on_press.map(|f| f());
    button::list_entry(col, None, button::EntryWidth::Fill, msg)
}

pub fn import_xpub_qr_entry<'a, Message, M>(
    error: Option<String>,
    on_press: Option<M>,
) -> Element<'a, Message>
where
    M: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    button_entry(
        Tile::Qr,
        t!("device-import-xpub-qr"),
        None::<String>,
        error,
        None,
        on_press,
    )
}

/// Entry loading an extended public key from a file. `taproot_note` carries the
/// message opening the list of taproot-compatible devices, and is set only when
/// the descriptor being built is a taproot one.
pub fn import_xpub_entry<'a, Message, M>(
    error: Option<String>,
    taproot_note: Option<Message>,
    on_press: Option<M>,
) -> Element<'a, Message>
where
    M: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    button_entry(
        Tile::Import,
        t!("business-import-xpub-file"),
        None::<String>,
        error,
        taproot_note.map(taproot_xpub_note),
        on_press,
    )
}

/// Entry generating a key stored on this computer.
pub fn generate_hot_key_entry<'a, Message, M>(on_press: Option<M>) -> Element<'a, Message>
where
    M: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    button_entry(
        Tile::KeyHot,
        t!("device-generate-hot-key"),
        Some(t!("device-hot-key-test-only")),
        None,
        None,
        on_press,
    )
}

/// Entry generating a new seed phrase, with the backup warning inline.
pub fn generate_mnemonic_entry<'a, Message, M>(on_press: Option<M>) -> Element<'a, Message>
where
    M: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    let warning =
        small_caption(t!("installer-backup-mnemonic-warning")).style(theme::text::warning);
    button_entry(
        Tile::KeyHot,
        t!("installer-generate-mnemonic"),
        None::<String>,
        None,
        Some(warning.into()),
        on_press,
    )
}

/// Collapsible entry pasting an extended public key. `taproot_note` carries the
/// message opening the list of taproot-compatible devices, and is set only when
/// the descriptor being built is a taproot one.
#[allow(clippy::too_many_arguments)]
pub fn paste_xpub_entry<'a, Message, Paste, Collapse, Input>(
    collapsed: bool,
    network: Network,
    input_value: &Value<String>,
    taproot_note: Option<Message>,
    input_message: Option<Input>,
    paste_message: Option<Paste>,
    collapse_message: Collapse,
) -> Element<'a, Message>
where
    Input: 'static + Fn(String) -> Message,
    Paste: 'static + Fn() -> Message,
    Collapse: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    collapsible_input_button(
        collapsed,
        Tile::Paste,
        t!("decrypt-paste-xpub"),
        example_xpub(network),
        input_value,
        taproot_note.map(taproot_xpub_note),
        input_message,
        paste_message,
        collapse_message,
    )
}

/// Collapsible entry entering a Safety Net token.
pub fn safety_net_token_entry<'a, Message, Paste, Collapse, Input>(
    collapsed: bool,
    input_value: &Value<String>,
    input_message: Option<Input>,
    paste_message: Option<Paste>,
    collapse_message: Collapse,
) -> Element<'a, Message>
where
    Input: 'static + Fn(String) -> Message,
    Paste: 'static + Fn() -> Message,
    Collapse: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    token_entry(
        t!("device-enter-safety-net-token"),
        collapsed,
        input_value,
        input_message,
        paste_message,
        collapse_message,
    )
}

/// Collapsible entry entering a Cosigner token.
pub fn cosigner_token_entry<'a, Message, Paste, Collapse, Input>(
    collapsed: bool,
    input_value: &Value<String>,
    input_message: Option<Input>,
    paste_message: Option<Paste>,
    collapse_message: Collapse,
) -> Element<'a, Message>
where
    Input: 'static + Fn(String) -> Message,
    Paste: 'static + Fn() -> Message,
    Collapse: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    token_entry(
        t!("device-enter-cosigner-token"),
        collapsed,
        input_value,
        input_message,
        paste_message,
        collapse_message,
    )
}

fn token_entry<'a, Message, Paste, Collapse, Input>(
    label: impl Into<String>,
    collapsed: bool,
    input_value: &Value<String>,
    input_message: Option<Input>,
    paste_message: Option<Paste>,
    collapse_message: Collapse,
) -> Element<'a, Message>
where
    Input: 'static + Fn(String) -> Message,
    Paste: 'static + Fn() -> Message,
    Collapse: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    collapsible_input_button(
        collapsed,
        Tile::EnterToken,
        label.into(),
        TOKEN_PLACEHOLDER.to_string(),
        input_value,
        None,
        input_message,
        paste_message,
        collapse_message,
    )
}

/// Collapsible entry typing a mnemonic, gated behind a disclaimer checkbox.
#[allow(clippy::too_many_arguments)]
pub fn enter_mnemonic_entry<'a, Message, Ack, Input, Paste, Collapse>(
    collapsed: bool,
    ack: bool,
    input_value: &Value<String>,
    ack_message: Ack,
    input_message: Input,
    paste_message: Paste,
    collapse_message: Collapse,
) -> Element<'a, Message>
where
    Ack: 'static + Fn(bool) -> Message,
    Input: 'static + Fn(String) -> Message,
    Paste: 'static + Fn() -> Message,
    Collapse: 'static + Fn() -> Message,
    Message: Clone + 'static,
{
    Container::new(acked_input_button(
        collapsed,
        ack,
        Tile::Mnemonic,
        t!("decrypt-enter-mnemonic-unsafe"),
        t!("decrypt-enter-mnemonic-warning"),
        MNEMONIC_PLACEHOLDER,
        input_value,
        ack_message,
        input_message,
        paste_message,
        collapse_message,
    ))
    .width(button::EntryWidth::Standard)
    .into()
}

fn example_xpub(network: Network) -> String {
    format!("[aabbccdd/42'/0']{}pub6DAkq8LWw91WGgUGnkR5Sbzjev5JCsXaTVZQ9MwsPV4BkNFKygtJ8GHodfDVx1udR723nT7JASqGPpKvz7zQ25pUTW6zVEBdiWoaC4aUqik",
        if network == Network::Bitcoin { "x" } else { "t" }
    )
}

pub fn modal_no_devices_placeholder<'a, M: 'a>() -> Element<'a, M> {
    column![
        icon::usb_icon().size(100),
        caption(t!("business-no-hardware-wallets")),
    ]
    .align_x(Horizontal::Center)
    .spacing(20)
    .into()
}
