//! Message types for business settings UI.

use super::BackendCurrency;
use liana_i18n::SupportedLocale;

/// Settings section for navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Wallet,
    General,
    About,
}

/// Message type for business settings UI.
#[derive(Debug, Clone)]
pub enum Msg {
    /// Navigate back to settings home.
    Home,

    /// Navigate to a section.
    SelectSection(Section),

    /// Open the signing devices section.
    DevicesSection,

    /// Register wallet on selected device.
    RegisterWallet,

    CopyDescriptor,

    ExportEncryptedDescriptor,

    ExportWallet,

    /// Encrypt the wallet backup with BIP-138.
    EncryptWalletBackup(bool),

    /// Toggle fiat price display.
    FiatEnable(bool),

    /// Change fiat currency.
    FiatCurrencyEdited(BackendCurrency),

    ShowBuySell(bool),

    /// Change application language.
    LanguageEdited(SupportedLocale),
}
