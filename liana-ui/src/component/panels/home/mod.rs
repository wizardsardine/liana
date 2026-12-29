pub mod payment;

use std::time::Duration;

use bitcoin::Amount;
use iced::{
    widget::{column, row, Space},
    Alignment, Length,
};
use liana_i18n::t;

use crate::{
    component::{
        amount::{
            amount_with_fiat, amount_with_font, amount_with_font_blink, hidden_amount_with_fiat,
            hidden_amount_with_font, hidden_amount_with_font_blink, AmountSize, Currency,
            FiatAmount,
        },
        button::{
            btn_buy, btn_dismiss, btn_go_to_rescan, btn_hide_amounts_with_tooltip,
            btn_reset_timelock, btn_secondary, btn_sell, BtnWidth,
        },
        card::{self, warning},
        spinner,
        text::{
            new::{self, D2_SPEC},
            text, TextSpec,
        },
    },
    icon,
    spacing::{HSpacing, VSpacing},
    theme,
    widget::{Button, Container, Element, SpaceExt},
};

/// Which import brought an existing wallet in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalletOrigin {
    Backup,
    Descriptor,
}

/// Card prompting a rescan after importing an existing wallet.
pub fn rescan_warning<'a, M: Clone + 'static>(
    origin: WalletOrigin,
    go_to_rescan: M,
    dismiss: M,
) -> Element<'a, M> {
    let warning = match origin {
        WalletOrigin::Backup => t!("home-rescan-warning-backup"),
        WalletOrigin::Descriptor => t!("home-rescan-warning-descriptor"),
    };
    let icon = icon::warning_fill_icon().size(icon::ICON_SIZE_M as u32);
    let msg = row![
        Space::with_width(10),
        icon,
        Space::with_width(15),
        new::h3(warning),
    ]
    .align_y(Alignment::Center);

    let buttons = row![
        Space::fill_width(),
        btn_go_to_rescan(Some(go_to_rescan)),
        btn_dismiss(Some(dismiss)),
    ]
    .spacing(5);

    card::soft_warning(column![msg, buttons].spacing(10)).into()
}

pub fn buy_sell<'a, M: Clone + 'a>(on_buy: M, on_sell: Option<M>) -> Element<'a, M> {
    row![btn_buy(on_buy, false, true), btn_sell(on_sell)]
        .spacing(HSpacing::M)
        .align_y(Alignment::Center)
        .into()
}

pub fn fund_wallet<'a, M: Clone + 'a>(on_receive: M, on_buy: M) -> Element<'a, M> {
    let message = column![
        new::h3_semi(t!("home-fund-wallet-title")),
        new::caption(t!("home-fund-wallet-description")).style(theme::text::secondary),
    ]
    .spacing(VSpacing::S)
    .width(Length::Fill);
    let receive = btn_secondary(
        Some(icon::receive_icon()),
        t!("menu-receive"),
        BtnWidth::Auto,
        Some(on_receive),
    );
    let buttons = row![receive, btn_buy(on_buy, true, false)].spacing(HSpacing::M);

    card::simple(
        row![message, buttons]
            .spacing(HSpacing::XL)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .into()
}

/// Unconfirmed balance line: `+ <amount> unconfirmed`, with optional fiat value.
pub fn unconfirmed_balance<'a, M: 'a>(
    amount: &'a bitcoin::Amount,
    fiat: Option<String>,
) -> Element<'a, M> {
    let fiat = fiat.map(|fiat| {
        row![
            Space::with_width(10), // total spacing = 20 including row spacing
            new::h3(fiat).style(|t| theme::amount::zeroes(t, false))
        ]
        .align_y(Alignment::Center)
    });

    row![
        new::h3("+").style(|t| theme::amount::sats(t, false)),
        amount_with_font(amount, new::H3_SPEC),
        new::h3(t!("pill-unconfirmed")).style(|t| theme::amount::sats(t, false)),
        fiat
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .wrap()
    .into()
}

/// Progress shown while the wallet is not yet synced.
pub enum SyncProgress {
    Blockchain(f64),
    FullScan,
    Transactions,
}

/// Wallet balance amount, with optional fiat value. While `syncing` the amount
/// blinks (the fiat value is hidden); pair it with [`syncing`] for the progress
/// line.
pub fn balance<'a, M: Clone + 'a, F: Fn(Amount) -> FiatAmount>(
    amount: &'a bitcoin::Amount,
    to_fiat: Option<F>,
    syncing: bool,
) -> Element<'a, M> {
    const BALANCE_FONT: TextSpec = D2_SPEC;
    if syncing {
        let blinking = spinner::Carousel::new(
            Duration::from_millis(1000),
            vec![
                amount_with_font(amount, BALANCE_FONT),
                amount_with_font_blink(amount, BALANCE_FONT),
            ],
        );
        row![blinking].wrap().into()
    } else {
        amount_with_fiat(amount, to_fiat, AmountSize::L)
    }
}

/// Similar to [`balance`], but the BTC (and the fiat `currency` value if it is
/// [`Some`]) are masked by dots. Both blink while `syncing`.
pub fn hidden_balance<'a, M: Clone + 'a>(
    currency: Option<Currency>,
    syncing: bool,
) -> Element<'a, M> {
    const HIDDEN_FONT: TextSpec = D2_SPEC;
    if syncing {
        let blinking = spinner::Carousel::new(
            Duration::from_millis(1000),
            vec![
                hidden_amount_with_font(HIDDEN_FONT),
                hidden_amount_with_font_blink(HIDDEN_FONT),
            ],
        );
        row![blinking].wrap().into()
    } else {
        hidden_amount_with_fiat(currency, AmountSize::L)
    }
}

/// Hide or show [`balance`] with an eye toggle beside it. Clicking changes the
/// icons between an eye symbol and slashed eye symbol; hovering shows what
/// clicking it will do (show or hide balances, UTXOs, etc...).
pub fn balance_with_toggle<'a, M: Clone + 'a>(
    balance: Element<'a, M>,
    hidden: bool,
    toggle: M,
) -> Element<'a, M> {
    row![
        Button::new(balance)
            .padding(0)
            .style(theme::button::transparent)
            .on_press(toggle.clone()),
        btn_hide_amounts_with_tooltip(hidden, toggle),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

/// Sync-progress line shown below the balance while the wallet catches up.
pub fn syncing<'a, M: Clone + 'a>(progress: SyncProgress) -> Element<'a, M> {
    let label = match progress {
        SyncProgress::Blockchain(progress) => {
            t!(
                "home-syncing-blockchain",
                progress = format!("{:.2}", 100.0 * progress)
            )
        }
        SyncProgress::FullScan => t!("home-syncing"),
        SyncProgress::Transactions => t!("home-checking-transactions"),
    };

    row![
        new::h3(label).style(|t| theme::amount::sats(t, false)),
        spinner::typing_text_carousel("...", true, Duration::from_millis(2000), |content| text(
            content
        )
        .style(|t| theme::amount::sats(t, false)),),
    ]
    .align_y(Alignment::End)
    .into()
}

/// Hint showing the time left before the first recovery path becomes available.
pub fn recovery_hint<'a, M: Clone + 'a>(units_left: String) -> Element<'a, M> {
    let icon = icon::tooltip_icon().size(icon::ICON_SIZE_M as u32);
    let content = row![
        new::h3(t!("home-recovery-left", units = units_left)).width(Length::Fill),
        icon,
    ]
    .spacing(15)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    Container::new(content)
        .padding(card::CardPadding::Soft)
        .style(theme::card::info)
        .into()
}

/// Warning that a recovery path is or will soon be available, with a button
/// to reset the timelock for the affected coins.
pub fn recovery_warning<'a, M: Clone + 'static>(coin_count: usize, reset: M) -> Element<'a, M> {
    let content = row![
        Space::with_width(10),
        icon::warning_fill_icon().size(icon::ICON_SIZE_M as u32),
        Space::with_width(15),
        new::h3(t!("home-recovery-warning", count = coin_count)).width(Length::Fill),
        btn_reset_timelock(Some(reset.clone()), true),
    ]
    .align_y(Alignment::Center);
    warning(content)
}
