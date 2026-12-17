pub mod payment_details;

use iced::{
    widget::{column, row, Space},
    Alignment,
};
pub use payment_details::payment_details_view;

use liana::{miniscript::bitcoin, transaction::PaymentKind};
use liana_ui::{
    component::{
        button::btn_see_more,
        panels::home::{self, payment, SyncProgress, WalletOrigin},
        text::new,
    },
    spacing::{HSpacing, VSpacing},
    widget::{Column, Element, SpaceExt},
};

use crate::{
    app::{
        buy::{buy_url, BuyAction, HomeState},
        menu::{self, Menu},
        view::{coins, message::Message, FiatAmountConverter},
        wallet::SyncStatus,
    },
    daemon::model::Payment,
};

#[allow(clippy::too_many_arguments)]
pub fn home_view<'a>(
    balance: &'a bitcoin::Amount,
    unconfirmed_balance: &'a bitcoin::Amount,
    remaining_sequence: &Option<u32>,
    fiat_converter: Option<FiatAmountConverter>,
    expiring_coins: &[bitcoin::OutPoint],
    events: &'a [Payment],
    is_last_page: bool,
    processing: bool,
    sync_status: &SyncStatus,
    rescan_warning: Option<WalletOrigin>,
    show_buy_sell: bool,
    variant: liana_ui::Variant,
    version: &'static str,
) -> Element<'a, Message> {
    let funded = balance.to_sat() + unconfirmed_balance.to_sat() != 0;
    let state = home_state(sync_status, rescan_warning, funded, !events.is_empty());
    let open = |action| Message::OpenUrl(buy_url(action, state, variant, version));
    let buy_sell = (show_buy_sell && state != HomeState::Empty)
        .then(|| home::buy_sell(open(BuyAction::Buy), funded.then(|| open(BuyAction::Sell))));
    let fund_wallet = (show_buy_sell && state == HomeState::Empty)
        .then(|| home::fund_wallet(Message::Menu(Menu::Receive), open(BuyAction::Buy)));

    let fiat_unconfirmed = fiat_converter.map(|c| c.convert(*unconfirmed_balance));
    let sync = (!sync_status.is_synced()).then_some(match sync_status {
        SyncStatus::BlockchainSync(progress) => SyncProgress::Blockchain(*progress),
        SyncStatus::WalletFullScan => SyncProgress::FullScan,
        _ => SyncProgress::Transactions,
    });
    let unconfirmed = (unconfirmed_balance.to_sat() != 0 && sync_status.is_synced()).then(|| {
        home::unconfirmed_balance(
            unconfirmed_balance,
            fiat_unconfirmed.map(|fiat| fiat.to_display_string()),
        )
    });
    let balance = column![
        home::balance(
            balance,
            fiat_converter.map(|c| move |a| c.convert(a)),
            sync.is_some(),
        ),
        sync.map(home::syncing),
        unconfirmed
    ];
    let balance_row = row![balance, Space::fill_width(), buy_sell]
        .spacing(HSpacing::XL)
        .align_y(Alignment::Center);

    fn recovery_warning<'a>(expiring_coins: &[bitcoin::OutPoint]) -> Element<'a, Message> {
        home::recovery_warning(
            expiring_coins.len(),
            Message::Menu(Menu::RefreshCoins(expiring_coins.to_owned())),
        )
    }

    let expire_warning = if expiring_coins.is_empty() {
        remaining_sequence
            .map(|sequence| home::recovery_hint(coins::expire_message_units(sequence).join(", ")))
    } else {
        Some(recovery_warning(expiring_coins))
    };

    let rescan_warn = rescan_warning.map(|origin| {
        home::rescan_warning(
            origin,
            Message::Menu(Menu::SettingsPreSelected(menu::SettingsOption::Node)),
            Message::HideRescanWarning,
        )
    });

    let history = events.iter().fold(Column::new().spacing(14), |col, event| {
        if event.kind != PaymentKind::SendToSelf {
            col.push(payment::list_entry(
                &event.label(),
                event.time,
                event.kind,
                false,
                false,
                event.amount,
                None,
                Some(Message::SelectPayment(event.outpoint)),
            ))
        } else {
            col
        }
    });

    let see_more =
        (!is_last_page && !events.is_empty()).then(|| btn_see_more(processing, Message::Next));

    #[rustfmt::skip]
    let payment_list = column![
        new::d3(crate::t!("home-payment-history")),
        history,
        see_more
    ].spacing(14);

    column![
        column![new::d2(crate::t!("home-balance")), balance_row, fund_wallet].spacing(VSpacing::L),
        rescan_warn,
        expire_warning,
        payment_list
    ]
    .spacing(40)
    .into()
}

fn home_state(
    sync_status: &SyncStatus,
    rescan_warning: Option<WalletOrigin>,
    funded: bool,
    has_history: bool,
) -> HomeState {
    match (sync_status.is_synced(), rescan_warning, funded, has_history) {
        (false, _, _, _) => HomeState::Syncing,
        (true, Some(_), _, _) => HomeState::Restored,
        (true, None, true, _) => HomeState::Funded,
        (true, None, false, false) => HomeState::Empty,
        (true, None, false, true) => HomeState::Zero,
    }
}
