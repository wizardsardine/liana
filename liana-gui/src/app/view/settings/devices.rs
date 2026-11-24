use iced::{
    widget::{column, row, Column, Space},
    Alignment, Length,
};

use liana::miniscript::bitcoin::bip32::Fingerprint;
use liana_ui::{
    component::{
        button, card,
        list::DeviceStatus,
        modal,
        panels::setting::{header, setting_row, SectionKind},
        text::new,
    },
    spacing::{HSpacing, VSpacing},
    theme,
    widget::{Element, SpaceExt},
};

use crate::{
    airgap::device::AirgappedDevice,
    app::{
        error::Error,
        view::{
            message::{Message, SettingsMessage},
            settings::{wallet::REGISTER_DEVICE_CARD_WIDTH, SETTING_MSG},
            warning::warn,
        },
        wallet::Wallet,
    },
    t,
};

/// The signing devices recorded for the wallet, each with a button to remove it.
pub fn devices_settings<'a>(
    warning: Option<&'a Error>,
    wallet: &'a Wallet,
    processing: bool,
) -> Element<'a, Message> {
    let header = header(Some(SETTING_MSG), Some(SectionKind::Devices.title()), None);
    let warning = warning.map(|w| warn(Some(w)));

    let keys = wallet.descriptor_keys();
    let entries =
        wallet
            .airgapped_signers
            .iter()
            .fold(Column::new().spacing(VSpacing::S), |col, device| {
                let fingerprint = device.fingerprint;
                let alias = wallet
                    .keys_aliases
                    .get(&fingerprint)
                    .or(device.alias.as_ref());
                // A device holding no key of the wallet has nothing to show.
                let related = keys.contains(&fingerprint);
                let status = if related {
                    DeviceStatus::None
                } else {
                    DeviceStatus::Unrelated
                };
                col.push(modal::deletable_airgapped_signer_entry(
                    Some(format!("#{fingerprint}")),
                    Some(&device.model),
                    alias,
                    status,
                    related.then_some(Message::Settings(SettingsMessage::ShowDevice(fingerprint))),
                    (!processing).then_some(Message::Settings(SettingsMessage::RemoveDevice(
                        fingerprint,
                    ))),
                ))
            });
    let no_device = wallet.airgapped_signers.is_empty();
    let empty =
        no_device.then(|| new::caption(t!("settings-devices-empty")).style(theme::text::secondary));
    // As wide as the entries, without their remove button.
    let add = button::btn_add_qr_signer(
        (!processing).then_some(Message::Settings(SettingsMessage::AddDevice)),
    )
    .width(if no_device {
        button::EntryWidth::Standard
    } else {
        button::EntryWidth::Deletable
    });
    let devices = card::simple(
        column![empty, entries.push(add)]
            .spacing(VSpacing::S)
            .align_x(Alignment::Center)
            .width(Length::Fill),
    )
    .width(Length::Fill);

    column![header, warning, devices]
        .spacing(VSpacing::L)
        .width(Length::Fill)
        .into()
}

/// What the wallet knows about a device.
pub fn device_details_modal<'a>(
    device: &'a AirgappedDevice,
    wallet: &'a Wallet,
) -> Element<'a, Message> {
    let fingerprint = device.fingerprint;
    let alias = wallet
        .keys_aliases
        .get(&fingerprint)
        .or(device.alias.as_ref());
    let title = alias.cloned().unwrap_or_else(|| device.model.clone());
    let yes_no = |yes: bool| new::b4(if yes { t!("btn-yes") } else { t!("btn-no") });
    let registered = device.registration(&wallet.descriptor_checksum).is_some();
    let model = (!device.model.is_empty())
        .then(|| setting_row(t!("settings-device-model"), None, new::b4(&device.model)));
    let content = column![
        setting_row(
            t!("settings-device-fingerprint"),
            None,
            new::b4(format!("#{fingerprint}"))
        ),
        setting_row(t!("settings-device-vendor"), None, new::b4(&device.vendor)),
        model,
        setting_row(t!("settings-device-registered"), None, yes_no(registered)),
    ]
    .spacing(VSpacing::M)
    .width(Length::Fill);
    modal::modal_view(
        Some(title),
        None,
        Some(Message::Close),
        modal::ModalWidth::M,
        content,
    )
}

pub fn remove_device_modal<'a>(fingerprint: Fingerprint) -> Element<'a, Message> {
    let question = new::b4(t!(
        "settings-remove-device",
        fingerprint = fingerprint.to_string()
    ));
    let buttons = row![
        Space::fill_width(),
        button::btn_no(Some(Message::Settings(SettingsMessage::CancelRemoveDevice))),
        button::btn_yes(Some(Message::Settings(
            SettingsMessage::ConfirmRemoveDevice
        ))),
    ]
    .spacing(HSpacing::M);
    let confirm = column![question, buttons].spacing(VSpacing::M);
    card::simple(confirm)
        .width(REGISTER_DEVICE_CARD_WIDTH)
        .into()
}
