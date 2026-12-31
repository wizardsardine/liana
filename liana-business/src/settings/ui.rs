//! Business-specific settings UI implementation.

use std::sync::Arc;

use iced::{Subscription, Task};
use liana_gui::{
    app::{
        cache::Cache,
        menu::Menu,
        message::Message,
        settings::{
            fiat::PriceSetting, global::GlobalSettings, update_remote_settings, SettingsError,
            SettingsUI,
        },
        state::{
            export::ExportModal,
            settings::{
                devices::DevicesSettingsState, export_progress, wallet::RegisterWalletModal,
            },
            State,
        },
        view,
        wallet::{Wallet, WalletChange},
        Config,
    },
    daemon::{Daemon, DaemonBackend},
    dir::LianaDirectory,
    export::{ImportExportMessage, ImportExportType},
};
use liana_i18n as i18n;
use liana_ui::widget::{modal, Element};

use crate::settings::{
    message::{Msg, Section},
    views, BusinessSettings, BusinessWalletSettings,
};

/// Business-specific settings UI.
pub struct BusinessSettingsUI {
    pub(crate) data_dir: LianaDirectory,
    pub(crate) wallet: Arc<Wallet>,
    pub(crate) current_section: Option<Section>,
    fiat_setting: PriceSetting,
    #[allow(dead_code)]
    processing: bool,
    register_modal: Option<RegisterWalletModal<BusinessSettings>>,
    devices: Option<DevicesSettingsState<BusinessSettings>>,
    export_modal: Option<ExportModal>,
    pub(crate) encrypt_wallet_backup: bool,
}

fn wallet_fiat_setting_or_default(wallet: &Wallet) -> PriceSetting {
    wallet
        .fiat_price_setting
        .as_ref()
        .cloned()
        .unwrap_or_default()
}

impl SettingsUI<Msg> for BusinessSettingsUI {
    fn new(
        data_dir: LianaDirectory,
        wallet: Arc<Wallet>,
        _daemon: Arc<dyn Daemon + Sync + Send>,
        _daemon_backend: DaemonBackend,
        _internal_bitcoind: bool,
        _config: Arc<Config>,
    ) -> (Self, Task<Msg>) {
        let fiat_setting = wallet_fiat_setting_or_default(&wallet);
        let ui = Self {
            data_dir,
            wallet,
            current_section: None,
            fiat_setting,
            processing: false,
            register_modal: None,
            devices: None,
            export_modal: None,
            encrypt_wallet_backup: true,
        };
        (ui, Task::none())
    }

    fn update(
        &mut self,
        _daemon: Arc<dyn Daemon + Sync + Send>,
        _cache: &Cache,
        message: Msg,
    ) -> Task<Msg> {
        match message {
            Msg::Home => {
                self.current_section = None;
                Task::none()
            }
            Msg::SelectSection(section) => self.on_select_section(section),
            Msg::DevicesSection
            | Msg::RegisterWallet
            | Msg::CopyDescriptor
            | Msg::ExportEncryptedDescriptor
            | Msg::ExportWallet
            | Msg::EncryptWalletBackup(_)
            | Msg::FiatEnable(_)
            | Msg::FiatCurrencyEdited(_)
            | Msg::ShowBuySell(_)
            | Msg::LanguageEdited(_) => Task::none(), // Handled in State::update()
        }
    }

    fn view<'a>(&'a self, _cache: &'a Cache) -> Element<'a, Msg> {
        match self.current_section {
            None => views::list_view(),
            Some(Section::Wallet) => views::wallet_view(self),
            Some(Section::General) => {
                let bc = crate::settings::BackendCurrency::try_from(self.fiat_setting.currency)
                    .unwrap_or_default();
                views::general_view(self.fiat_setting.is_enabled, bc, !self.wallet.hide_buy_sell)
            }
            Some(Section::About) => views::about_view(),
        }
    }

    fn subscription(&self) -> Subscription<Msg> {
        Subscription::none()
    }

    fn stop(&mut self) {
        self.current_section = None;
        self.register_modal = None;
        self.devices = None;
        self.export_modal = None;
        self.encrypt_wallet_backup = true;
    }

    fn reload(&mut self, _daemon: Arc<dyn Daemon + Sync + Send>, wallet: Arc<Wallet>) -> Task<Msg> {
        self.current_section = None;
        self.fiat_setting = wallet_fiat_setting_or_default(&wallet);
        self.wallet = wallet;
        Task::none()
    }
}

async fn save_hide_buy_sell(
    daemon: Arc<dyn Daemon + Sync + Send>,
    wallet: Arc<Wallet>,
    hide_buy_sell: bool,
) -> Result<WalletChange, SettingsError> {
    let auth = wallet
        .remote_backend_auth
        .clone()
        .ok_or_else(|| SettingsError::Unexpected("Wallet without remote backend".to_string()))?;
    update_remote_settings(daemon.as_ref(), |mut settings: BusinessSettings| {
        match settings
            .wallets
            .iter_mut()
            .find(|w| w.is_backend_wallet(&auth.wallet_id))
        {
            Some(entry) => entry.hide_buy_sell = hide_buy_sell,
            None => settings.wallets.push(BusinessWalletSettings {
                name: wallet.name.clone(),
                alias: wallet.alias.clone(),
                descriptor_checksum: wallet.descriptor_checksum.clone(),
                pinned_at: wallet.pinned_at,
                keys: Vec::new(),
                hardware_wallets: Vec::new(),
                remote_backend_auth: Some(auth.clone()),
                fiat_price: None,
                hide_buy_sell,
            }),
        }
        settings
    })
    .await?;
    Ok(WalletChange::HideBuySell(hide_buy_sell))
}

// Update handlers
impl BusinessSettingsUI {
    fn on_select_section(&mut self, section: Section) -> Task<Msg> {
        self.current_section = Some(section);
        Task::none()
    }

    fn save_fiat_setting(&self, daemon: Arc<dyn Daemon + Sync + Send>) -> Task<Message> {
        let setting = self.fiat_setting.clone();

        // Convert PriceSetting to backend FiatCurrency
        let fiat_currency = if !setting.is_enabled {
            liana_gui::services::connect::client::backend::api::FiatCurrency::None
        } else {
            match crate::settings::BackendCurrency::try_from(setting.currency) {
                Ok(crate::settings::BackendCurrency::USD) => {
                    liana_gui::services::connect::client::backend::api::FiatCurrency::USD
                }
                Ok(crate::settings::BackendCurrency::EUR) => {
                    liana_gui::services::connect::client::backend::api::FiatCurrency::EUR
                }
                Err(_) => liana_gui::services::connect::client::backend::api::FiatCurrency::None,
            }
        };

        Task::perform(
            async move {
                // Update backend only (no local file for business)
                daemon
                    .update_wallet_settings(fiat_currency)
                    .await
                    .map_err(|e| SettingsError::Unexpected(e.to_string()))?;
                Ok::<_, SettingsError>(WalletChange::FiatPriceSetting(setting))
            },
            |res: Result<WalletChange, SettingsError>| {
                Message::WalletChanged(res.map_err(Into::into))
            },
        )
    }
}

/// State trait implementation for integration with liana-gui's App panel system.
impl State for BusinessSettingsUI {
    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        if let Some(devices) = &self.devices {
            return devices.view(cache);
        }
        let content = SettingsUI::view(self, cache).map(|msg| match msg {
            Msg::Home => view::Message::Menu(Menu::Settings),
            Msg::SelectSection(Section::Wallet) => {
                view::Message::Settings(view::SettingsMessage::EditWalletSettings)
            }
            Msg::SelectSection(Section::General) => {
                view::Message::Settings(view::SettingsMessage::GeneralSection)
            }
            Msg::SelectSection(Section::About) => {
                view::Message::Settings(view::SettingsMessage::AboutSection)
            }
            Msg::DevicesSection => view::Message::Settings(view::SettingsMessage::DevicesSection),
            Msg::RegisterWallet => view::Message::Settings(view::SettingsMessage::RegisterWallet),
            Msg::CopyDescriptor => {
                view::Message::Clipboard(self.wallet.main_descriptor.to_string())
            }
            Msg::ExportEncryptedDescriptor => {
                view::Message::Settings(view::SettingsMessage::ExportEncryptedDescriptor)
            }
            Msg::ExportWallet => view::Message::Settings(view::SettingsMessage::ExportWallet),
            Msg::EncryptWalletBackup(encrypt) => {
                view::Message::Settings(view::SettingsMessage::EncryptWalletBackup(encrypt))
            }
            Msg::FiatEnable(b) => {
                view::Message::Settings(view::SettingsMessage::Fiat(view::FiatMessage::Enable(b)))
            }
            Msg::FiatCurrencyEdited(c) => view::Message::Settings(view::SettingsMessage::Fiat(
                view::FiatMessage::CurrencyEdited(c.into()),
            )),
            Msg::ShowBuySell(shown) => {
                view::Message::Settings(view::SettingsMessage::ShowBuySell(shown))
            }
            Msg::LanguageEdited(locale) => {
                view::Message::Settings(view::SettingsMessage::LanguageEdited(locale))
            }
        });
        let dashboard = view::dashboard(&Menu::Settings, cache, None, content);

        if let Some(m) = &self.register_modal {
            modal::Modal::new(dashboard, m.view())
                .on_blur(Some(m.on_blur()))
                .into()
        } else if let Some(m) = &self.export_modal {
            m.view(dashboard)
        } else {
            dashboard
        }
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::Settings(view::SettingsMessage::DevicesSection)) => {
                self.devices = Some(
                    DevicesSettingsState::new(
                        self.data_dir.clone(),
                        self.wallet.clone(),
                        cache.network,
                    )
                    .with_backend_signers(),
                );
                Task::none()
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::ShowDevice(_)
                | view::SettingsMessage::RegisterDevice(_)
                | view::SettingsMessage::AddDevice
                | view::SettingsMessage::RemoveDevice(_)
                | view::SettingsMessage::CancelRemoveDevice
                | view::SettingsMessage::ConfirmRemoveDevice,
            )) => {
                if let Some(devices) = &mut self.devices {
                    devices.update(daemon, cache, message)
                } else {
                    Task::none()
                }
            }
            Message::View(view::Message::Settings(view::SettingsMessage::RegisterWallet)) => {
                self.register_modal = Some(
                    RegisterWalletModal::new(
                        self.data_dir.clone(),
                        self.wallet.clone(),
                        cache.network,
                    )
                    .with_backend_signers(),
                );
                Task::none()
            }
            Message::View(view::Message::Close) => {
                self.register_modal = None;
                if let Some(devices) = &mut self.devices {
                    devices.update(daemon, cache, message)
                } else {
                    Task::none()
                }
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::ExportEncryptedDescriptor,
            )) => {
                if self.register_modal.is_some() || self.export_modal.is_some() {
                    return Task::none();
                }
                let modal = ExportModal::new(
                    Some(daemon),
                    ImportExportType::ExportEncryptedDescriptor {
                        descriptor: Box::new(self.wallet.main_descriptor.clone()),
                        // no privacy mode in liana-business, the common paths are always stored
                        store_common_paths: true,
                    },
                );
                let launch = modal.launch(true);
                self.export_modal = Some(modal);
                launch
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ExportWallet)) => {
                if self.register_modal.is_some() || self.export_modal.is_some() {
                    return Task::none();
                }
                let modal = ExportModal::new(
                    Some(daemon),
                    ImportExportType::ExportProcessBackup {
                        datadir: cache.datadir_path.clone(),
                        network: cache.network,
                        wallet: self.wallet.clone(),
                        encrypt: self.encrypt_wallet_backup,
                    },
                );
                let launch = modal.launch(true);
                self.export_modal = Some(modal);
                launch
            }
            Message::View(view::Message::Settings(view::SettingsMessage::EncryptWalletBackup(
                encrypt,
            ))) => {
                self.encrypt_wallet_backup = encrypt;
                Task::none()
            }
            Message::View(view::Message::ImportExport(ImportExportMessage::Close)) => {
                self.export_modal = None;
                Task::none()
            }
            Message::View(view::Message::ImportExport(m))
            | Message::View(view::Message::Settings(view::SettingsMessage::ImportExport(m))) => {
                if let Some(modal) = &mut self.export_modal {
                    modal.update(m)
                } else {
                    Task::none()
                }
            }
            Message::WalletUpdated(ref res) => {
                if let Ok(wallet) = res {
                    self.fiat_setting = wallet_fiat_setting_or_default(wallet);
                    self.wallet = wallet.clone();
                }
                if let Some(modal) = &mut self.register_modal {
                    modal.update(daemon, cache, message)
                } else if let Some(devices) = &mut self.devices {
                    devices.update(daemon, cache, message)
                } else {
                    Task::none()
                }
            }
            Message::DevicesRecorded(ref wallet) => {
                self.wallet = wallet.clone();
                if let Some(modal) = &mut self.register_modal {
                    modal.update(daemon, cache, message)
                } else if let Some(devices) = &mut self.devices {
                    devices.update(daemon, cache, message)
                } else {
                    Task::none()
                }
            }
            Message::HardwareWallets(_)
            | Message::View(view::Message::SelectHardwareWallet(_))
            | Message::View(view::Message::Reload)
            | Message::View(view::Message::Airgap(_))
            | Message::View(view::Message::Settings(
                view::SettingsMessage::RegisterAirgappedSigner(_)
                | view::SettingsMessage::AddAirgappedSigner
                | view::SettingsMessage::ShowRegisterOptions(_),
            )) => {
                if let Some(modal) = &mut self.register_modal {
                    modal.update(daemon, cache, message)
                } else if let Some(devices) = &mut self.devices {
                    devices.update(daemon, cache, message)
                } else {
                    Task::none()
                }
            }
            Message::View(view::Message::Settings(view::SettingsMessage::Fiat(ref fiat_msg))) => {
                match fiat_msg {
                    view::FiatMessage::Enable(enabled) => {
                        self.fiat_setting.is_enabled = *enabled;
                        self.save_fiat_setting(daemon)
                    }
                    view::FiatMessage::CurrencyEdited(currency) => {
                        self.fiat_setting.currency = *currency;
                        self.save_fiat_setting(daemon)
                    }
                    _ => Task::none(),
                }
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ShowBuySell(shown))) => {
                let wallet = self.wallet.clone();
                Task::perform(
                    async move { save_hide_buy_sell(daemon, wallet, !shown).await },
                    |res: Result<WalletChange, SettingsError>| {
                        Message::WalletChanged(res.map_err(Into::into))
                    },
                )
            }
            Message::View(view::Message::Settings(view::SettingsMessage::LanguageEdited(
                locale,
            ))) => {
                i18n::set_locale(locale);
                let path = GlobalSettings::path(&self.data_dir);
                if let Err(e) = GlobalSettings::update_locale(&path, locale) {
                    tracing::error!("Failed to save language: {e}");
                }
                Task::none()
            }
            Message::View(view::Message::Settings(ref settings_msg)) => {
                let msg = match settings_msg {
                    view::SettingsMessage::EditWalletSettings => {
                        Some(Msg::SelectSection(Section::Wallet))
                    }
                    view::SettingsMessage::GeneralSection => {
                        Some(Msg::SelectSection(Section::General))
                    }
                    view::SettingsMessage::AboutSection => Some(Msg::SelectSection(Section::About)),
                    _ => None,
                };
                if let Some(m) = msg {
                    let _ = SettingsUI::update(self, daemon, cache, m);
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        if let Some(modal) = &self.register_modal {
            modal.subscription()
        } else if let Some(devices) = &self.devices {
            devices.subscription()
        } else if let Some(modal) = &self.export_modal {
            export_progress(modal)
        } else {
            Subscription::none()
        }
    }

    fn reload(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        wallet: Arc<Wallet>,
    ) -> Task<Message> {
        self.register_modal = None;
        self.devices = None;
        self.export_modal = None;
        let _ = SettingsUI::reload(self, daemon, wallet);
        Task::none()
    }
}
