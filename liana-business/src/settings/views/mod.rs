//! View functions for business settings UI.

use iced::{widget::column, Length};
use liana_gui::app::view::settings::wallet::display_policy;
use liana_i18n::{self as i18n, t, SupportedLocale};
use liana_ui::{
    component::{
        self, card,
        checkbox::{labelled_checkbox, toggler_button, TogglerSize},
        panels::setting::{
            descriptor_card, export_section_with_footer, header, setting_row, settings_section,
            version_card, ImportExportKind, SectionKind,
        },
        pick_list,
        text::new,
    },
    spacing::VSpacing,
    theme,
    widget::Element,
};

use crate::{
    settings::{
        message::{Msg, Section},
        ui::BusinessSettingsUI,
    },
    VERSION,
};

const SETTING_MSG: Msg = Msg::Home;

/// Settings section list view.
pub fn list_view() -> Element<'static, Msg> {
    let wallet = settings_section(SectionKind::Wallet, Msg::SelectSection(Section::Wallet));
    let general = settings_section(SectionKind::General, Msg::SelectSection(Section::General));
    let devices = settings_section(SectionKind::Devices, Msg::DevicesSection);
    let about = settings_section(SectionKind::About, Msg::SelectSection(Section::About));

    component::panels::setting::section_list(vec![general, wallet, devices, about])
}

/// Wallet settings section view.
pub fn wallet_view(state: &BusinessSettingsUI) -> Element<'_, Msg> {
    let header = header(Some(SETTING_MSG), Some(SectionKind::Wallet.title()), None);

    let descriptor_card = descriptor_card(
        state.wallet.main_descriptor.to_string(),
        Some(Msg::CopyDescriptor),
        None,
        Msg::ExportEncryptedDescriptor,
        Msg::RegisterWallet,
    );

    let policy_card = card::simple(display_policy(
        state.wallet.main_descriptor.policy(),
        &state.wallet.keys_aliases,
        &state.wallet.provider_keys,
    ))
    .width(Length::Fill);

    let encrypt = labelled_checkbox(
        new::caption(t!("settings-export-wallet-encrypt")),
        state.encrypt_wallet_backup,
        Msg::EncryptWalletBackup,
    );
    let export_wallet =
        export_section_with_footer(ImportExportKind::ExportWallet, Msg::ExportWallet, encrypt);

    column![header, descriptor_card, policy_card, export_wallet]
        .spacing(VSpacing::L)
        .width(Length::Fill)
        .into()
}

/// General settings section view with fiat price configuration.
pub fn general_view(
    fiat_enabled: bool,
    currency: crate::settings::BackendCurrency,
    show_buy_sell: bool,
) -> Element<'static, Msg> {
    let header = header(Some(SETTING_MSG), Some(SectionKind::General.title()), None);

    let language_picker = pick_list::pick_list(
        &SupportedLocale::ALL[..],
        Some(i18n::current_locale()),
        Msg::LanguageEdited,
    )
    .padding(pick_list::PICK_LIST_PADDING);
    let language = setting_row(t!("settings-language"), None, language_picker);
    let language_description =
        new::caption(t!("settings-language-description")).style(theme::text::secondary);
    let language_card = card::simple(column![language, language_description].spacing(VSpacing::S))
        .width(Length::Fill);

    let toggler = toggler_button(fiat_enabled, TogglerSize::Normal, Msg::FiatEnable);
    let fiat = setting_row(t!("settings-fiat-price"), None, toggler);

    let currency_picker = pick_list::pick_list(
        crate::settings::ALL_BACKEND_CURRENCIES,
        Some(currency),
        Msg::FiatCurrencyEdited,
    )
    .padding(pick_list::PICK_LIST_PADDING);
    let currency =
        fiat_enabled.then(|| setting_row(t!("settings-currency"), None, currency_picker));

    let fiat_card = card::simple(column![fiat, currency].spacing(VSpacing::L)).width(Length::Fill);

    let buy_sell_toggler = toggler_button(show_buy_sell, TogglerSize::Normal, Msg::ShowBuySell);
    let buy_sell_card = card::simple(setting_row(t!("settings-buy-sell"), None, buy_sell_toggler))
        .width(Length::Fill);

    column![header, language_card, fiat_card, buy_sell_card]
        .spacing(VSpacing::L)
        .width(Length::Fill)
        .into()
}

/// About section view.
pub fn about_view() -> Element<'static, Msg> {
    let header = header(Some(SETTING_MSG), Some(SectionKind::About.title()), None);

    let version_card = version_card(vec![format!("liana-business v{VERSION}")]);

    column![header, version_card]
        .spacing(VSpacing::L)
        .width(Length::Fill)
        .into()
}
