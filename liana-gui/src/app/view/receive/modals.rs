use std::collections::{HashMap, HashSet};

use iced::{
    widget::{row, Space},
    Length,
};

use liana::miniscript::bitcoin::{
    bip32::{ChildNumber, Fingerprint},
    Address,
};

use liana_ui::{
    component::{
        button::btn_show_qr_section,
        form, label,
        list::DeviceStatus,
        modal::{self, modal_no_devices_placeholder, optional_section},
        panels::receive,
        text::text,
    },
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
};

#[allow(clippy::too_many_arguments)]
pub fn verify_address_modal<'a>(
    warning: Option<&Error>,
    hws: &'a [HardwareWallet],
    devices: &'a [Device],
    keys_aliases: &'a HashMap<Fingerprint, String>,
    chosen_hws: &HashSet<Fingerprint>,
    verified: &HashSet<Fingerprint>,
    address: &Address,
    derivation_index: ChildNumber,
    qr_section_open: bool,
) -> Element<'a, Message> {
    let airgapped_signers: Vec<&Device> = devices
        .iter()
        .filter(|device| device.airgapped().is_some())
        .collect();
    let mut devices = Column::new().spacing(10);
    if hws.is_empty() && airgapped_signers.is_empty() {
        devices = devices.push(row![
            Space::fill_width(),
            modal_no_devices_placeholder(),
            Space::fill_width()
        ]);
    } else {
        for (i, hw) in hws.iter().enumerate() {
            devices = devices.push(hw::hw_list_view_verify_address(
                i,
                hw,
                if let HardwareWallet::Supported { fingerprint, .. } = hw {
                    chosen_hws.contains(fingerprint)
                } else {
                    false
                },
            ));
        }
    }
    for signer in airgapped_signers {
        let fingerprint = signer.fingerprint;
        let status = if verified.contains(&fingerprint) {
            DeviceStatus::Selected
        } else {
            DeviceStatus::None
        };
        devices = devices.push(modal::airgapped_signer_entry(
            Some(format!("#{fingerprint}")),
            Some(&signer.model),
            keys_aliases.get(&fingerprint).or(signer.alias.as_ref()),
            status,
            Some(Message::VerifyAirgappedSigner(fingerprint)),
        ));
    }

    devices = devices.push(optional_section(
        qr_section_open,
        t!("common-other-options"),
        || Message::ShowQrOptSection(true),
        || Message::ShowQrOptSection(false),
    ));
    if qr_section_open {
        devices = devices.push(btn_show_qr_section(
            Some(t!("receive-specter-diy-tooltip")),
            Some(Message::ShowAddressQrCode(AddressQrSource::WithIndex(
                address.clone(),
                derivation_index,
            ))),
        ));
    }

    let content = Column::new()
        .push_maybe(warning.map(|w| warn(Some(w))))
        .push(receive::modal::verify_address_modal(
            address,
            &derivation_index,
            Message::Clipboard(address.to_string()),
        ))
        .push(text(t!("receive-select-device")).width(Length::Fill))
        .push(devices)
        .spacing(20)
        .width(Length::Fill);
    modal::modal_view(
        Some(t!("receive-verify-address")),
        None,
        Some(Message::Close),
        modal::ModalWidth::XXL,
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
