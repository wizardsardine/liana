use std::collections::{HashMap, HashSet};

use iced::{
    widget::{column, row, Space},
    Alignment, Length,
};

use liana::miniscript::bitcoin::{
    bip32::{ChildNumber, Fingerprint},
    Address,
};

use liana_ui::{
    component::{
        button::btn_show_qr_section,
        checkbox::{toggler_button, TogglerSize},
        form, label,
        list::DeviceStatus,
        modal::{self, modal_no_devices_placeholder, optional_section},
        panels::receive,
        text::{new::caption, text},
    },
    spacing::{HSpacing, VSpacing},
    widget::*,
};

use crate::{
    app::{
        error::Error,
        view::{
            hw,
            message::{AddressQrSource, LabelMessage, Message, NewAddressMessage},
            warning::warn,
        },
    },
    device::Device,
    hw::HardwareWallet,
    t,
    view::airgap,
};

#[allow(clippy::too_many_arguments)]
pub fn verify_address_modal<'a>(
    warning: Option<&Error>,
    hws: &'a [HardwareWallet],
    devices: Vec<&'a Device>,
    keys_aliases: &'a HashMap<Fingerprint, String>,
    chosen_hws: &HashSet<Fingerprint>,
    verified: &HashSet<Fingerprint>,
    address: &Address,
    derivation_index: ChildNumber,
    qr_section_open: bool,
) -> Element<'a, Message> {
    let device_rows: Element<'a, Message> = if hws.is_empty() && devices.is_empty() {
        row![
            Space::fill_width(),
            modal_no_devices_placeholder(),
            Space::fill_width()
        ]
        .into()
    } else {
        let mut rows = Column::new().spacing(VSpacing::S);
        for (i, hw) in hws.iter().enumerate() {
            rows = rows.push(hw::hw_list_view_verify_address(
                i,
                hw,
                if let HardwareWallet::Supported { fingerprint, .. } = hw {
                    chosen_hws.contains(fingerprint)
                } else {
                    false
                },
            ));
        }
        for device in devices {
            let fingerprint = device.fingerprint;
            let status = if verified.contains(&fingerprint) {
                DeviceStatus::Selected
            } else {
                DeviceStatus::None
            };
            rows = rows.push(modal::airgapped_signer_entry(
                Some(format!("#{fingerprint}")),
                Some(device.label()),
                keys_aliases.get(&fingerprint).or(device.alias.as_ref()),
                status,
                Some(Message::VerifyOnDevice(fingerprint)),
            ));
        }
        rows.into()
    };

    let options = optional_section(
        qr_section_open,
        t!("common-other-options"),
        || Message::ShowQrOptSection(true),
        || Message::ShowQrOptSection(false),
    );
    let show_qr = qr_section_open.then(|| {
        btn_show_qr_section(
            Some(t!("receive-specter-diy-tooltip")),
            Some(Message::ShowAddressQrCode(AddressQrSource::WithIndex(
                address.clone(),
                derivation_index,
            ))),
        )
    });
    let entries = column![device_rows, options, show_qr].spacing(VSpacing::S);

    let warning = warning.map(|w| warn(Some(w)));
    let header = receive::modal::verify_address_modal(
        address,
        &derivation_index,
        Message::Clipboard(address.to_string()),
    );
    let prompt = text(t!("receive-select-device")).width(Length::Fill);
    let content = column![warning, header, prompt, entries]
        .spacing(VSpacing::L)
        .width(Length::Fill);
    modal::modal_view(
        Some(t!("receive-verify-address")),
        None,
        Some(Message::Close),
        modal::ModalWidth::XXL,
        content,
    )
}

/// Switches the check on a device between the Specter DIY address QR code and a BIP-0377
/// request.
pub fn address_qr_toggle<'a>(address_qr: bool) -> Element<'a, Message> {
    let specter = caption(t!("receive-verify-specter-diy"));
    let toggler = toggler_button(!address_qr, TogglerSize::Normal, |bip377| {
        Message::ToggleAddressQr(!bip377)
    });
    let bip377 = caption(t!("receive-verify-bip377"));
    let toggle = row![specter, toggler, bip377]
        .spacing(HSpacing::M)
        .align_y(Alignment::Center);
    Container::new(toggle).center_x(Length::Fill).into()
}

/// The address QR code with its index, for the devices that read it.
pub fn address_qr_check_modal<'a>(
    uri: &str,
    address: &'a str,
    settings_expanded: bool,
) -> Element<'a, Message> {
    let qr = receive::modal::qr_display(uri, address);
    let settings_toggle =
        airgap::settings_toggle(settings_expanded, Message::ToggleAddressQrSettings);
    let settings = settings_expanded.then(|| address_qr_toggle(true));
    let content = column![qr, settings_toggle, settings]
        .spacing(VSpacing::L)
        .align_x(Alignment::Center)
        .width(Length::Fill);
    modal::modal_view(
        Some(t!("airgap-verify-address-title")),
        None,
        Some(Message::CloseDeviceCheck),
        modal::ModalWidth::XL,
        content,
    )
}

pub fn qr_modal<'a>(uri: &str, address: &'a str) -> Element<'a, Message> {
    let content = receive::modal::qr_display(uri, address);
    modal::modal_view(
        Some(t!("common-address")),
        None,
        Some(Message::Close),
        modal::ModalWidth::L,
        content,
    )
}

pub fn edit_label_modal<'a>(address: &str, value: &'a form::Value<String>) -> Element<'a, Message> {
    let addr = address.to_string();
    let on_change = {
        let addr = addr.clone();
        move |s| Message::Label(vec![addr.clone()], LabelMessage::Edited(s))
    };
    let confirm = Message::Label(vec![addr.clone()], LabelMessage::Confirm);
    let cancel = Message::Label(vec![addr], LabelMessage::Cancel);
    label::edit_label_modal(
        t!("label-edit"),
        t!("receive-address-label-placeholder"),
        value,
        on_change,
        confirm,
        cancel,
        false,
    )
}

pub fn new_address_label_modal<'a>(value: &'a form::Value<String>) -> Element<'a, Message> {
    label::edit_label_modal(
        t!("label-label"),
        t!("receive-address-label-placeholder"),
        value,
        |s| Message::NewAddress(NewAddressMessage::LabelEdited(s)),
        Message::NewAddress(NewAddressMessage::Confirm),
        Message::NewAddress(NewAddressMessage::Close),
        true,
    )
}

pub fn new_address_show_modal<'a>(address: &Address) -> Element<'a, Message> {
    receive::modal::show_address_modal(
        address,
        Message::NewAddress(NewAddressMessage::Close),
        Message::NewAddress(NewAddressMessage::Verify),
        Message::NewAddress(NewAddressMessage::ShowQr),
        Message::Clipboard(address.to_string()),
    )
}

pub fn new_address_processing_modal<'a>() -> Element<'a, Message> {
    modal::modal_view(
        Some(t!("receive-generating-address-title")),
        None,
        None,
        modal::ModalWidth::M,
        Container::new(text(t!("receive-generating-address"))).center_x(Length::Fill),
    )
}
