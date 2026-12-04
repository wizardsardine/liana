//! Business-specific settings implementation.
//!
//! This module provides settings types for liana-business that implement
//! the generic Settings traits from liana-gui.
//!
//! Note: Unlike liana-gui, business settings are managed by the backend server.
//! The file-based methods exist for trait compatibility but settings should be
//! fetched from and saved to the backend via the connect client.

pub mod message;
pub mod ui;
pub mod views;

pub use message::{Msg, Section};
pub use ui::BusinessSettingsUI;

use liana::miniscript::bitcoin;
use liana::miniscript::bitcoin::bip32::Fingerprint;
use liana_gui::{
    app::{
        self,
        cache::{Cache, DaemonCache},
        settings::{
            fiat, AuthConfig, KeySetting, SettingsError, SettingsTrait, WalletId,
            WalletSettingsTrait, SETTINGS_FILE_NAME,
        },
        wallet::Wallet as AppWallet,
    },
    daemon::model::ListCoinsResult,
    device::Device,
    dir::{LianaDirectory, NetworkDirectory},
    hw::HardwareWalletConfig,
    services::connect::client::backend::{api, BackendWalletClient},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Instant;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
};

/// Currencies supported by the business backend.
///
/// The backend `GET /v1/network` endpoint returns rates keyed as `"BTC{currency}"`.
/// Currently only EUR and USD are provided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackendCurrency {
    #[default]
    USD,
    EUR,
}

pub const ALL_BACKEND_CURRENCIES: &[BackendCurrency] =
    &[BackendCurrency::USD, BackendCurrency::EUR];

impl std::fmt::Display for BackendCurrency {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::USD => write!(f, "USD"),
            Self::EUR => write!(f, "EUR"),
        }
    }
}

impl From<BackendCurrency> for liana_gui::services::fiat::Currency {
    fn from(bc: BackendCurrency) -> Self {
        match bc {
            BackendCurrency::USD => Self::USD,
            BackendCurrency::EUR => Self::EUR,
        }
    }
}

impl TryFrom<liana_gui::services::fiat::Currency> for BackendCurrency {
    type Error = ();
    fn try_from(c: liana_gui::services::fiat::Currency) -> Result<Self, ()> {
        match c {
            liana_gui::services::fiat::Currency::USD => Ok(Self::USD),
            liana_gui::services::fiat::Currency::EUR => Ok(Self::EUR),
            _ => Err(()),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct BusinessSettings {
    #[serde(default)]
    pub wallets: Vec<BusinessWalletSettings>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<Device>,
}

impl BusinessSettings {
    pub fn from_file(network_dir: &NetworkDirectory) -> Result<BusinessSettings, SettingsError> {
        let mut path = network_dir.path().to_path_buf();
        path.push(SETTINGS_FILE_NAME);

        std::fs::read(path)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => SettingsError::NotFound,
                _ => SettingsError::ReadingFile(format!("Reading settings file: {e}")),
            })
            .and_then(|file_content| {
                serde_json::from_slice::<BusinessSettings>(&file_content)
                    .map_err(|e| SettingsError::ReadingFile(format!("Parsing settings file: {e}")))
            })
    }
}

impl SettingsTrait for BusinessSettings {
    type Wallet = BusinessWalletSettings;
    type Message = Msg;
    type UI = BusinessSettingsUI;

    fn from_file(network_dir: &NetworkDirectory) -> Result<Self, SettingsError> {
        BusinessSettings::from_file(network_dir)
    }

    fn wallets(&self) -> &[Self::Wallet] {
        &self.wallets
    }

    fn wallets_mut(&mut self) -> &mut Vec<Self::Wallet> {
        &mut self.wallets
    }

    fn devices(&self) -> &[Device] {
        &self.devices
    }

    fn devices_mut(&mut self) -> &mut Vec<Device> {
        &mut self.devices
    }

    fn create_app_for_remote_backend(
        _wallet_id: WalletId,
        remote_backend: BackendWalletClient,
        wallet: api::Wallet,
        coins: ListCoinsResult,
        user_settings: api::UserSettings,
        remote_settings: Option<serde_json::Value>,
        liana_dir: LianaDirectory,
        network: bitcoin::Network,
        config: app::Config,
    ) -> Option<Result<(app::App<Self>, iced::Task<app::message::Message>), SettingsError>> {
        Some((|| {
            let hws: Vec<HardwareWalletConfig> = wallet
                .metadata
                .ledger_hmacs
                .into_iter()
                .map(|lh| HardwareWalletConfig {
                    kind: async_hwi::DeviceKind::Ledger.to_string(),
                    fingerprint: lh.fingerprint,
                    token: lh.hmac,
                })
                .collect();

            let remote_settings: Option<BusinessSettings> = remote_settings
                .map(serde_json::from_value::<BusinessSettings>)
                .transpose()
                .unwrap_or_else(|e| {
                    tracing::warn!("Ignoring the stored settings: {e}");
                    None
                });
            let hide_buy_sell = remote_settings.as_ref().is_some_and(|settings| {
                settings
                    .wallets
                    .iter()
                    .any(|w| w.is_backend_wallet(&remote_backend.wallet_id()) && w.hide_buy_sell)
            });
            let devices: Vec<Device> = remote_settings
                .map(|settings| settings.devices)
                .unwrap_or_default();

            let aliases: HashMap<Fingerprint, String> = wallet
                .metadata
                .fingerprint_aliases
                .into_iter()
                .filter_map(|a| {
                    if a.user_id == remote_backend.user_id() {
                        Some((a.fingerprint, a.alias))
                    } else {
                        None
                    }
                })
                .collect();

            let provider_keys: HashSet<_> = wallet
                .metadata
                .provider_keys
                .into_iter()
                .map(|pk| pk.fingerprint)
                .collect();

            let auth_cfg = AuthConfig {
                user_id: Some(remote_backend.user_id().to_string()),
                email: remote_backend.user_email().to_string(),
                wallet_id: remote_backend.wallet_id(),
                refresh_token: None,
            };

            // Convert backend FiatCurrency to fiat::PriceSetting
            let fiat_price_setting = match user_settings.fiat_currency {
                api::FiatCurrency::None => None,
                api::FiatCurrency::USD => Some(fiat::PriceSetting {
                    source: liana_gui::services::fiat::PriceSource::Wizardsardine,
                    currency: liana_gui::services::fiat::Currency::USD,
                    is_enabled: true,
                }),
                api::FiatCurrency::EUR => Some(fiat::PriceSetting {
                    source: liana_gui::services::fiat::PriceSource::Wizardsardine,
                    currency: liana_gui::services::fiat::Currency::EUR,
                    is_enabled: true,
                }),
            };

            let app_wallet = Arc::new(
                AppWallet::new(wallet.descriptor)
                    .with_name(wallet.name)
                    .with_alias(wallet.metadata.wallet_alias)
                    .with_key_aliases(aliases)
                    .with_provider_keys(provider_keys)
                    .with_hardware_wallets(hws)
                    .with_devices(&devices)
                    .with_remote_backend_auth(auth_cfg)
                    .with_fiat_price_setting(fiat_price_setting)
                    .with_hide_buy_sell(hide_buy_sell)
                    .load_hotsigners(&liana_dir, network)
                    .map_err(|e| SettingsError::Unexpected(e.to_string()))?,
            );

            #[cfg(feature = "debugger")]
            liana_gui::debug::set_variant(liana_ui::Variant::LianaBusiness);

            let cache = Cache {
                variant: liana_ui::Variant::LianaBusiness,
                version: crate::VERSION,
                network,
                datadir_path: liana_dir.clone(),
                last_poll_at_startup: None,
                daemon_cache: DaemonCache {
                    coins: coins.coins,
                    rescan_progress: None,
                    sync_progress: 1.0,
                    blockheight: wallet.tip_height.unwrap_or(0),
                    last_poll_timestamp: None,
                    last_tick: Instant::now(),
                },
                fiat_price: None,
                feerate_estimate: None,
                pane_size: Cell::new(iced::window::Settings::default().size),
            };

            let (app, task) = app::App::new(
                cache,
                app_wallet,
                config,
                Arc::new(remote_backend),
                liana_dir,
                None,
                None,
            );
            Ok((app.with_backend_devices(), task))
        })())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BusinessWalletSettings {
    pub name: String,
    pub alias: Option<String>,
    pub descriptor_checksum: String,
    pub pinned_at: Option<i64>,
    #[serde(default)]
    pub keys: Vec<KeySetting>,
    #[serde(default)]
    pub hardware_wallets: Vec<HardwareWalletConfig>,
    pub remote_backend_auth: Option<AuthConfig>,
    #[serde(default)]
    pub fiat_price: Option<fiat::PriceSetting>,
    #[serde(default)]
    pub hide_buy_sell: bool,
}

impl BusinessWalletSettings {
    pub fn is_backend_wallet(&self, wallet_id: &str) -> bool {
        self.remote_backend_auth
            .as_ref()
            .is_some_and(|auth| auth.wallet_id == wallet_id)
    }

    pub fn from_file<F>(
        network_dir: &NetworkDirectory,
        selecter: F,
    ) -> Result<Option<Self>, SettingsError>
    where
        F: FnMut(&BusinessWalletSettings) -> bool,
    {
        BusinessSettings::from_file(network_dir)
            .map(|cache| cache.wallets.into_iter().find(selecter))
    }

    pub fn keys_aliases(&self) -> HashMap<Fingerprint, String> {
        let mut map = HashMap::new();
        for key in self.keys.iter().filter(|k| !k.name.is_empty()) {
            map.insert(key.master_fingerprint, key.name.clone());
        }
        map
    }

    pub fn provider_keys(&self) -> HashSet<Fingerprint> {
        self.keys
            .iter()
            .filter(|key| key.provider_key)
            .map(|key| key.master_fingerprint)
            .collect()
    }

    pub fn wallet_id(&self) -> WalletId {
        WalletId::new(self.descriptor_checksum.clone(), self.pinned_at)
    }
}

impl WalletSettingsTrait for BusinessWalletSettings {
    fn name(&self) -> &str {
        &self.name
    }

    fn alias(&self) -> Option<&str> {
        self.alias.as_deref()
    }

    fn descriptor_checksum(&self) -> &str {
        &self.descriptor_checksum
    }

    fn pinned_at(&self) -> Option<i64> {
        self.pinned_at
    }

    fn wallet_id(&self) -> WalletId {
        BusinessWalletSettings::wallet_id(self)
    }

    fn keys(&self) -> &[KeySetting] {
        &self.keys
    }

    fn hardware_wallets(&self) -> &[HardwareWalletConfig] {
        &self.hardware_wallets
    }

    fn remote_backend_auth(&self) -> Option<&AuthConfig> {
        self.remote_backend_auth.as_ref()
    }

    fn fiat_price(&self) -> Option<&fiat::PriceSetting> {
        self.fiat_price.as_ref()
    }

    fn keys_aliases(&self) -> HashMap<Fingerprint, String> {
        BusinessWalletSettings::keys_aliases(self)
    }

    fn provider_keys(&self) -> HashSet<Fingerprint> {
        BusinessWalletSettings::provider_keys(self)
    }
}

#[cfg(test)]
mod tests {
    use liana_gui::app::settings::AuthConfig;
    use serde_json::json;

    use crate::settings::{BusinessSettings, BusinessWalletSettings};

    fn payload(hide_buy_sell: Option<bool>) -> serde_json::Value {
        let mut wallet = json!({
            "name": "Treasury",
            "alias": null,
            "descriptor_checksum": "abcdefgh",
            "pinned_at": null,
            "keys": [],
            "hardware_wallets": [],
            "remote_backend_auth": {
                "email": "user@example.com",
                "wallet_id": "wallet-1",
                "user_id": "user-1",
                "refresh_token": null
            },
            "fiat_price": null
        });
        if let Some(hide) = hide_buy_sell {
            wallet["hide_buy_sell"] = json!(hide);
        }
        json!({ "wallets": [wallet] })
    }

    #[test]
    fn parse_payload_without_hide_buy_sell() {
        let settings: BusinessSettings = serde_json::from_value(payload(None)).unwrap();
        assert!(!settings.wallets[0].hide_buy_sell);
    }

    #[test]
    fn parse_payload_with_hide_buy_sell() {
        let settings: BusinessSettings = serde_json::from_value(payload(Some(true))).unwrap();
        assert!(settings.wallets[0].hide_buy_sell);
        assert!(settings.wallets[0].is_backend_wallet("wallet-1"));
        assert!(!settings.wallets[0].is_backend_wallet("wallet-2"));
    }

    #[test]
    fn serialize_payload() {
        let settings = BusinessSettings {
            wallets: vec![BusinessWalletSettings {
                name: "Treasury".to_string(),
                alias: None,
                descriptor_checksum: "abcdefgh".to_string(),
                pinned_at: None,
                keys: Vec::new(),
                hardware_wallets: Vec::new(),
                remote_backend_auth: Some(AuthConfig::new(
                    "user-1".to_string(),
                    "user@example.com".to_string(),
                    "wallet-1".to_string(),
                )),
                fiat_price: None,
                hide_buy_sell: true,
            }],
            devices: Vec::new(),
        };
        let value = serde_json::to_value(&settings).unwrap();
        assert_eq!(value, payload(Some(true)));

        let parsed: BusinessSettings = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&parsed).unwrap(), value);
    }
}
