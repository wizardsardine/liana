use std::sync::Arc;

use iced::Task;
use liana::miniscript::bitcoin::Network;
use liana_ui::widget::Element;

use crate::{
    app::{
        cache::Cache,
        error::Error,
        message::{FiatMessage, Message},
        settings::{
            fiat::PriceSetting, global::GlobalSettings, update_remote_settings,
            update_settings_file, LianaSettings, LianaWalletSettings,
        },
        state::State,
        view,
        wallet::{Wallet, WalletChange},
    },
    daemon::Daemon,
    dir::LianaDirectory,
    services::fiat::Currency,
};

async fn update_price_setting(
    data_dir: LianaDirectory,
    network: Network,
    wallet: Arc<Wallet>,
    new_price_setting: PriceSetting,
) -> Result<WalletChange, Error> {
    let network_dir = data_dir.network_directory(network);
    let wallet_id = wallet.id();
    update_settings_file(&network_dir, |mut settings: LianaSettings| {
        if let Some(wallet_setting) = settings
            .wallets
            .iter_mut()
            .find(|w| w.wallet_id() == wallet_id)
        {
            wallet_setting.fiat_price = Some(new_price_setting.clone());
        }
        settings
    })
    .await?;
    Ok(WalletChange::FiatPriceSetting(new_price_setting))
}

async fn save_hide_buy_sell(
    daemon: Arc<dyn Daemon + Sync + Send>,
    data_dir: LianaDirectory,
    network: Network,
    wallet: Arc<Wallet>,
    hide_buy_sell: bool,
) -> Result<WalletChange, Error> {
    match &wallet.remote_backend_auth {
        Some(auth) => {
            update_remote_settings(daemon.as_ref(), |mut settings: LianaSettings| {
                match settings
                    .wallets
                    .iter_mut()
                    .find(|w| w.is_backend_wallet(&auth.wallet_id))
                {
                    Some(entry) => entry.hide_buy_sell = hide_buy_sell,
                    None => settings.wallets.push(LianaWalletSettings {
                        name: wallet.name.clone(),
                        alias: wallet.alias.clone(),
                        descriptor_checksum: wallet.descriptor_checksum.clone(),
                        pinned_at: wallet.pinned_at,
                        keys: Vec::new(),
                        hardware_wallets: Vec::new(),
                        remote_backend_auth: Some(auth.clone()),
                        start_internal_bitcoind: None,
                        fiat_price: None,
                        encrypted_backup_privacy_mode: false,
                        hide_buy_sell,
                    }),
                }
                settings
            })
            .await?
        }
        None => {
            let wallet_id = wallet.id();
            update_settings_file(
                &data_dir.network_directory(network),
                |mut settings: LianaSettings| {
                    if let Some(wallet_setting) = settings
                        .wallets
                        .iter_mut()
                        .find(|w| w.wallet_id() == wallet_id)
                    {
                        wallet_setting.hide_buy_sell = hide_buy_sell;
                    }
                    settings
                },
            )
            .await?
        }
    }
    Ok(WalletChange::HideBuySell(hide_buy_sell))
}

// Returns the wallet's fiat `PriceSetting` or the default value if not set.
fn wallet_price_setting_or_default(wallet: &Wallet) -> PriceSetting {
    wallet
        .fiat_price_setting
        .as_ref()
        .cloned()
        .unwrap_or_default()
}

pub struct GeneralSettingsState {
    wallet: Arc<Wallet>,
    new_price_setting: PriceSetting,
    currencies: Vec<Currency>,
    error: Option<Error>,
}

impl From<GeneralSettingsState> for Box<dyn State> {
    fn from(s: GeneralSettingsState) -> Box<dyn State> {
        Box::new(s)
    }
}

impl GeneralSettingsState {
    pub fn new(wallet: Arc<Wallet>) -> Self {
        let new_price_setting = wallet_price_setting_or_default(&wallet);
        Self {
            wallet,
            new_price_setting,
            currencies: Vec::new(),
            error: None,
        }
    }
}

impl State for GeneralSettingsState {
    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        view::settings::general::general_section(
            cache,
            &self.new_price_setting,
            &self.currencies,
            !self.wallet.hide_buy_sell,
            self.error.as_ref(),
        )
    }
    fn reload(
        &mut self,
        _daemon: Arc<dyn Daemon + Sync + Send>,
        wallet: Arc<Wallet>,
    ) -> iced::Task<Message> {
        self.new_price_setting = wallet_price_setting_or_default(&wallet);
        self.wallet = wallet;
        if self.new_price_setting.is_enabled {
            let source = self.new_price_setting.source;
            return Task::perform(async move { source }, |source| {
                FiatMessage::ListCurrencies(source).into()
            });
        } else if self.wallet.fiat_price_setting.is_none() {
            // If the wallet does not have a fiat price setting, save the default (disabled) setting
            // to indicate that the user has seen the setting option.
            tracing::info!(
                "Fiat price setting is missing for wallet '{}'. Saving default setting.",
                self.wallet.id()
            );
            return Task::perform(async move {}, |_| FiatMessage::SaveChanges.into());
        }
        Task::none()
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::WalletUpdated(res) => {
                match res {
                    Ok(wallet) => {
                        self.error = None;
                        self.new_price_setting = wallet_price_setting_or_default(&wallet); // no change expected since wallet was updated with new price setting
                        self.wallet = wallet;
                    }
                    Err(e) => {
                        self.error = Some(e);
                    }
                }
                Task::none()
            }
            Message::DevicesRecorded(wallet) => {
                self.wallet = wallet;
                Task::none()
            }
            Message::Fiat(FiatMessage::SaveChanges) => {
                if self.error.is_none()
                    && Some(&self.new_price_setting) != self.wallet.fiat_price_setting.as_ref()
                {
                    tracing::info!(
                        "Saving fiat price setting for wallet '{}': {:?}",
                        self.wallet.id(),
                        self.new_price_setting
                    );
                    let wallet = self.wallet.clone();
                    let price_setting = self.new_price_setting.clone();
                    let network = cache.network;
                    let datadir_path = cache.datadir_path.clone();
                    return Task::perform(
                        async move {
                            update_price_setting(datadir_path, network, wallet, price_setting).await
                        },
                        Message::WalletChanged,
                    );
                }
                Task::none()
            }
            Message::Fiat(FiatMessage::ValidateCurrencySetting) => {
                self.error = None;
                // If the currently selected currency is not in the list of available currencies,
                // set it to the default currency if eligible or otherwise the first available currency.
                if !self.currencies.contains(&self.new_price_setting.currency) {
                    if self.currencies.contains(&Currency::default()) {
                        self.new_price_setting.currency = Currency::default();
                    } else if let Some(curr) = self.currencies.first() {
                        self.new_price_setting.currency = *curr;
                    } else {
                        self.error = Some(Error::NoAvailableCurrencies);
                        return Task::none();
                    }
                }
                Task::perform(async move {}, |_| FiatMessage::SaveChanges.into())
            }
            Message::Fiat(FiatMessage::ListCurrenciesResult(source, res)) => {
                if self.new_price_setting.source != source {
                    // Ignore results for a source that is no longer selected.
                    return Task::none();
                }
                match res {
                    Ok(list) => {
                        self.error = None;
                        self.currencies = list.currencies;
                        return Task::perform(async move {}, |_| {
                            FiatMessage::ValidateCurrencySetting.into()
                        });
                    }
                    Err(e) => {
                        self.error = Some(e.into());
                    }
                }
                Task::none()
            }
            Message::View(view::Message::Settings(view::SettingsMessage::Fiat(msg))) => {
                match msg {
                    view::FiatMessage::Enable(is_enabled) => {
                        self.new_price_setting.is_enabled = is_enabled;
                        if self.new_price_setting.is_enabled {
                            let source = self.new_price_setting.source;
                            return Task::perform(async move { source }, |source| {
                                FiatMessage::ListCurrencies(source).into()
                            });
                        } else {
                            return Task::perform(async move {}, |_| {
                                FiatMessage::SaveChanges.into()
                            });
                        }
                    }
                    view::FiatMessage::SourceEdited(source) => {
                        self.new_price_setting.source = source;
                        if self.new_price_setting.is_enabled {
                            let source = self.new_price_setting.source;
                            return Task::perform(async move { source }, |source| {
                                FiatMessage::ListCurrencies(source).into()
                            });
                        }
                    }
                    view::FiatMessage::CurrencyEdited(currency) => {
                        self.new_price_setting.currency = currency;
                        return Task::perform(async move {}, |_| {
                            FiatMessage::ValidateCurrencySetting.into()
                        });
                    }
                }
                Task::none()
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ShowBuySell(shown))) => {
                let wallet = self.wallet.clone();
                let network = cache.network;
                let datadir_path = cache.datadir_path.clone();
                Task::perform(
                    async move {
                        save_hide_buy_sell(daemon, datadir_path, network, wallet, !shown).await
                    },
                    Message::WalletChanged,
                )
            }
            Message::View(view::Message::Settings(view::SettingsMessage::LanguageEdited(
                locale,
            ))) => {
                liana_i18n::set_locale(locale);
                let path = GlobalSettings::path(&cache.datadir_path);
                if let Err(e) = GlobalSettings::update_locale(&path, locale) {
                    self.error = Some(Error::SaveLanguage(e));
                } else {
                    self.error = None;
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }
}
