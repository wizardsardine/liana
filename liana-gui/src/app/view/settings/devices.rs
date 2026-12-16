use iced::{
    widget::{column, row, Column, Space},
    Alignment, Length,
};

use liana::miniscript::bitcoin::bip32::Fingerprint;
use liana_ui::{
    component::{
        button, card,
        list::{self, DeviceStatus},
        modal,
        panels::setting::{header, setting_row, SectionKind},
        text::new,
    },
    spacing::{HSpacing, VSpacing},
    theme,
    widget::{Container, Element, SpaceExt},
};

use crate::{
    app::{
        error::Error,
        view::{
            message::{Message, SettingsMessage},
            settings::SETTING_MSG,
            warning::warn,
        },
        wallet::Wallet,
    },
    device::Device,
    hw::{HardwareWallet, UnsupportedReason},
    t,
};

/// The signing devices recorded for the wallet, each with a button to remove it.
pub fn devices_settings<'a>(
    warning: Option<&'a Error>,
    wallet: &'a Wallet,
    hws: &'a [HardwareWallet],
    processing: bool,
) -> Element<'a, Message> {
    let header = header(Some(SETTING_MSG), Some(SectionKind::Devices.title()), None);
    let warning = warning.map(|w| warn(Some(w)));

    // A locked device shows how to unlock it, it is recorded once unlocked.
    let has_locked = hws
        .iter()
        .any(|hw| matches!(hw, HardwareWallet::Locked { .. }));
    let locked = hws
        .iter()
        .filter(|hw| matches!(hw, HardwareWallet::Locked { .. }))
        .fold(Column::new().spacing(VSpacing::S), |col, hw| {
            col.push(list::with_delete_placeholder(
                crate::view::hw::unusable_device_entry(hw, button::EntryWidth::Deletable),
            ))
        });
    let keys = wallet.descriptor_keys();
    let entries = wallet.devices.iter().fold(locked, |col, device| {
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
        let show = related.then_some(Message::Settings(SettingsMessage::ShowDevice(fingerprint)));
        // A plugged device would be recorded again right away.
        let plugged = hws.iter().any(|hw| hw.fingerprint() == Some(fingerprint));
        let remove = (!processing).then_some(Message::Settings(SettingsMessage::RemoveDevice(
            fingerprint,
        )));
        let label = Some(device.label());
        col.push(if device.airgapped().is_some() {
            modal::deletable_airgapped_signer_entry(
                Some(format!("#{fingerprint}")),
                label,
                alias,
                status,
                show,
                remove,
            )
        } else {
            modal::deletable_device_entry(
                Some(format!("#{fingerprint}")),
                label,
                alias,
                status,
                show,
                !plugged,
                remove,
            )
        })
    });
    // A plugged device holding no key of the wallet is not recorded, but shown.
    let unrelated: Vec<_> = hws
        .iter()
        .filter_map(|hw| match hw {
            HardwareWallet::Unsupported {
                kind,
                reason: UnsupportedReason::NotPartOfWallet(fingerprint),
                ..
            } => Some((fingerprint, kind)),
            _ => None,
        })
        .collect();
    let no_device = !has_locked && wallet.devices.is_empty() && unrelated.is_empty();
    let entries = unrelated
        .into_iter()
        .fold(entries, |col, (fingerprint, kind)| {
            col.push(modal::deletable_device_entry(
                Some(format!("#{fingerprint}")),
                Some(kind),
                None::<String>,
                DeviceStatus::Unrelated,
                None,
                false,
                None,
            ))
        });
    let entries = (!no_device).then_some(entries);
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
        column![empty, entries, add]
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
    device: &'a Device,
    wallet: &'a Wallet,
    hws: &'a [HardwareWallet],
    processing: bool,
) -> Element<'a, Message> {
    let fingerprint = device.fingerprint;
    let alias = wallet
        .keys_aliases
        .get(&fingerprint)
        .or(device.alias.as_ref());
    let title = alias.cloned().unwrap_or_else(|| device.label().to_owned());
    let yes_no = |yes: bool| new::b4(if yes { t!("btn-yes") } else { t!("btn-no") });
    let connection = if device.airgapped().is_some() {
        t!("settings-device-qr")
    } else {
        t!("settings-device-usb")
    };
    let plugged = hws.iter().find(|hw| hw.fingerprint() == Some(fingerprint));
    let registered = match device.airgapped() {
        Some(airgapped) => airgapped
            .registration(&wallet.descriptor_checksum)
            .is_some(),
        None => {
            wallet
                .hardware_wallets
                .iter()
                .any(|hw| hw.fingerprint == fingerprint)
                || matches!(
                    plugged,
                    Some(HardwareWallet::Supported {
                        registered: Some(true),
                        ..
                    })
                )
        }
    };
    let model = (!device.model.is_empty())
        .then(|| setting_row(t!("settings-device-model"), None, new::b4(&device.model)));
    let version = (!device.version.is_empty()).then(|| {
        setting_row(
            t!("settings-device-version"),
            None,
            new::b4(&device.version),
        )
    });
    // A QR device registers over QR codes, a USB one once plugged.
    let register: Option<Element<'a, Message>> = if registered {
        None
    } else if processing && plugged.is_some() {
        Some(
            new::caption(t!("device-processing-check-device"))
                .style(theme::text::secondary)
                .into(),
        )
    } else if device.airgapped().is_some() || plugged.is_some() {
        let register = Message::Settings(SettingsMessage::RegisterDevice(fingerprint));
        Some(
            Container::new(
                button::btn_register_on_device(register.clone())
                    .on_press_maybe((!processing).then_some(register)),
            )
            .center_x(Length::Fill)
            .into(),
        )
    } else {
        Some(
            new::caption(t!("settings-device-plug-to-register"))
                .style(theme::text::secondary)
                .into(),
        )
    };
    let content = column![
        setting_row(
            t!("settings-device-fingerprint"),
            None,
            new::b4(format!("#{fingerprint}"))
        ),
        setting_row(t!("settings-device-vendor"), None, new::b4(&device.vendor)),
        model,
        version,
        setting_row(t!("settings-device-connection"), None, new::b4(connection)),
        setting_row(t!("settings-device-registered"), None, yes_no(registered)),
        register,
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
    modal::modal_view(None::<String>, None, None, modal::ModalWidth::M, confirm)
}
