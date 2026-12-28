pub mod address;
pub mod amount;
pub mod badge;
pub mod button;
pub mod card;
pub mod checkbox;
pub mod collapse;
pub mod combobox;
pub mod form;
pub mod installer;
pub mod label;
pub mod list;
pub mod loading;
pub mod markdown;
pub mod modal;
pub mod notification;
pub mod panels;
pub mod pick_list;
pub mod pill;
pub mod qr;
pub mod scrollable;
pub mod spinner;
pub mod tab;
pub mod text;
pub mod timeline;
pub mod toast;
pub mod tooltip;

use bitcoin::Network;
use liana_i18n::t;
pub use tooltip::{tooltip, tooltip_custom};

use iced::{widget::row, Alignment, Length, Padding};

use crate::{icon, spacing::HSpacing, theme, widget::*};

use self::text::Text;

pub fn separation<'a, T: 'a>() -> Container<'a, T> {
    Container::new(Column::new().push(text::text(" ")))
        .style(theme::container::border)
        .height(Length::Fixed(1.0))
}

/// The network's name as a banner spells it. Mainnet carries no banner.
pub(crate) fn network_name(network: Network) -> &'static str {
    match network {
        Network::Signet => "SIGNET",
        Network::Testnet => "TESTNET",
        Network::Testnet4 => "TESTNET4",
        Network::Regtest => "REGTEST",
        Network::Bitcoin => unreachable!(),
        _ => "NON-MAINNET",
    }
}

pub fn network_banner<'a, T: 'a>(network: Network) -> Container<'a, T> {
    Container::new(
        Row::new()
            .push(super::icon::warning_icon())
            .push(text::text(t!("network-this-is-a")))
            .push(text::text(t!("network-wallet", network = network_name(network))).bold())
            .push(text::text(t!("network-coins-have")))
            .push(text::text(t!("network-no-value")).bold())
            .align_y(iced::Alignment::Center),
    )
    .padding(5)
    .center_x(Length::Fill)
    .style(theme::banner::network)
}

/// Warning that a node the user does not control can serve forged data.
pub fn third_party_node_warning<'a, M: 'a>() -> Element<'a, M> {
    row![
        icon::warning_icon().style(theme::text::warning),
        text::new::caption_semi(t!("node-third-party-warning-title")).style(theme::text::warning),
        text::new::caption(t!("node-third-party-warning-body")).style(theme::text::warning),
    ]
    .spacing(HSpacing::XS)
    .align_y(Alignment::Center)
    .into()
}

pub fn section<'a, T: 'a>(title: impl std::fmt::Display) -> Row<'a, T> {
    let title = card::section(text::new::d4(title))
        .padding(Padding {
            top: 10.0,
            right: 24.0,
            bottom: 10.0,
            left: 18.0,
        })
        .align_y(Alignment::Center);
    row![title, separator()]
        .align_y(Alignment::Center)
        .spacing(10)
        .width(Length::Fill)
}

pub fn separator<'a, T: 'a>() -> Element<'a, T> {
    iced::widget::rule::horizontal(4)
        .style(theme::rule::separator)
        .into()
}
