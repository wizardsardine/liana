mod bitcoind;
pub mod devices;
mod general;
pub mod wallet;

use std::convert::From;
use std::sync::Arc;

use iced::{Subscription, Task};

use liana_ui::{component::form, widget::Element};

use bitcoind::BitcoindSettingsState;
use devices::DevicesSettingsState;
use wallet::{save_privacy_mode, update_aliases, WalletSettingsState};

use crate::{
    app::{
        cache::Cache,
        error::Error,
        message::Message,
        settings::{LianaSettings, SettingsUI},
        state::State,
        view::{self},
        wallet::Wallet,
        Config,
    },
    daemon::{Daemon, DaemonBackend},
    dir::LianaDirectory,
    export::{ImportExportMessage, ImportExportType},
};

use super::export::ExportModal;

/// Liana-specific settings UI implementation.
///
/// This implements the `SettingsUI` trait for the standard Liana application,
/// providing settings panels for:
/// - General settings (fiat prices)
/// - Bitcoin node settings (bitcoind/electrum)
/// - Wallet settings (aliases, metadata)
/// - Import/Export operations
/// - Remote backend settings
/// - About section
pub struct LianaSettingsUI {
    data_dir: LianaDirectory,
    wallet: Arc<Wallet>,
    setting: Option<Box<dyn State>>,
    daemon_backend: DaemonBackend,
    internal_bitcoind: bool,
    config: Arc<Config>,
}

impl LianaSettingsUI {
    /// Create a new Liana settings UI.
    ///
    /// Note: This is the legacy constructor. Prefer using `SettingsUI::new()`
    /// for trait-based construction.
    pub fn new_legacy(
        data_dir: LianaDirectory,
        wallet: Arc<Wallet>,
        daemon_backend: DaemonBackend,
        internal_bitcoind: bool,
        config: Arc<Config>,
    ) -> Self {
        Self {
            data_dir,
            wallet,
            setting: None,
            daemon_backend,
            internal_bitcoind,
            config,
        }
    }
}

/// Backward compatibility type alias.
pub type SettingsState = LianaSettingsUI;

impl SettingsUI<Message> for LianaSettingsUI {
    fn new(
        data_dir: LianaDirectory,
        wallet: Arc<Wallet>,
        _daemon: Arc<dyn Daemon + Sync + Send>,
        daemon_backend: DaemonBackend,
        internal_bitcoind: bool,
        config: Arc<Config>,
    ) -> (Self, Task<Message>) {
        let ui = Self {
            data_dir,
            wallet,
            setting: None,
            daemon_backend,
            internal_bitcoind,
            config,
        };
        (ui, Task::none())
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match &message {
            Message::View(view::Message::Settings(view::SettingsMessage::GeneralSection)) => {
                self.setting = Some(general::GeneralSettingsState::new(self.wallet.clone()).into());
                let wallet = self.wallet.clone();
                self.setting
                    .as_mut()
                    .map(|s| s.reload(daemon, wallet))
                    .unwrap_or_else(Task::none)
            }
            Message::View(view::Message::Settings(view::SettingsMessage::EditBitcoindSettings)) => {
                self.setting = Some(
                    BitcoindSettingsState::new(
                        daemon.config().cloned(),
                        cache,
                        !daemon.backend().is_embedded(),
                        self.internal_bitcoind,
                    )
                    .into(),
                );
                let wallet = self.wallet.clone();
                self.setting
                    .as_mut()
                    .map(|s| s.reload(daemon, wallet))
                    .unwrap_or_else(Task::none)
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::EditRemoteBackendSettings,
            )) => {
                self.setting = Some(BackendSettingsState::new().into());
                Task::none()
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ImportExportSection)) => {
                self.setting = Some(ImportExportSettingsState::new(self.wallet.clone()).into());
                Task::none()
            }
            Message::View(view::Message::Settings(view::SettingsMessage::AboutSection)) => {
                self.setting = Some(AboutSettingsState::default().into());
                let wallet = self.wallet.clone();
                self.setting
                    .as_mut()
                    .map(|s| s.reload(daemon, wallet))
                    .unwrap_or_else(Task::none)
            }
            Message::View(view::Message::Settings(view::SettingsMessage::EditWalletSettings)) => {
                self.setting = Some(
                    WalletSettingsState::new(
                        self.data_dir.clone(),
                        self.wallet.clone(),
                        self.config.clone(),
                    )
                    .into(),
                );
                let wallet = self.wallet.clone();
                self.setting
                    .as_mut()
                    .map(|s| s.reload(daemon, wallet))
                    .unwrap_or_else(Task::none)
            }
            Message::View(view::Message::Settings(view::SettingsMessage::DevicesSection)) => {
                let devices = DevicesSettingsState::<LianaSettings>::new(
                    self.data_dir.clone(),
                    self.wallet.clone(),
                    cache.network,
                );
                self.setting = Some(
                    if daemon.backend().is_remote() {
                        devices.with_backend_signers()
                    } else {
                        devices
                    }
                    .into(),
                );
                Task::none()
            }
            Message::WalletUpdated(Ok(wallet)) | Message::DevicesRecorded(wallet) => {
                self.wallet = wallet.clone();
                self.setting
                    .as_mut()
                    .map(|s| s.update(daemon, cache, message))
                    .unwrap_or_else(Task::none)
            }
            _ => self
                .setting
                .as_mut()
                .map(|s| s.update(daemon, cache, message))
                .unwrap_or_else(Task::none),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        if let Some(setting) = &self.setting {
            setting.subscription()
        } else {
            Subscription::none()
        }
    }

    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, Message> {
        let content = if let Some(setting) = &self.setting {
            setting.view(cache)
        } else {
            view::settings::list(cache, self.daemon_backend == DaemonBackend::RemoteBackend)
        };
        content.map(Message::View)
    }

    fn reload(
        &mut self,
        _daemon: Arc<dyn Daemon + Sync + Send>,
        wallet: Arc<Wallet>,
    ) -> Task<Message> {
        self.setting = None;
        self.wallet = wallet;
        Task::none()
    }
}

// Keep the State trait implementation for backward compatibility with existing code
impl State for LianaSettingsUI {
    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        <Self as SettingsUI<Message>>::update(self, daemon, cache, message)
    }

    fn subscription(&self) -> Subscription<Message> {
        <Self as SettingsUI<Message>>::subscription(self)
    }

    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        // For the State trait, return view::Message directly (without mapping)
        if let Some(setting) = &self.setting {
            setting.view(cache)
        } else {
            view::settings::list(cache, self.daemon_backend == DaemonBackend::RemoteBackend)
        }
    }

    fn reload(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        wallet: Arc<Wallet>,
    ) -> Task<Message> {
        <Self as SettingsUI<Message>>::reload(self, daemon, wallet)
    }
}

impl From<LianaSettingsUI> for Box<dyn State> {
    fn from(s: LianaSettingsUI) -> Box<dyn State> {
        Box::new(s)
    }
}

pub struct ImportExportSettingsState {
    warning: Option<Error>,
    modal: Option<ExportModal>,
    wallet: Arc<Wallet>,
    encrypt_wallet_backup: bool,
}

impl ImportExportSettingsState {
    pub fn new(wallet: Arc<Wallet>) -> Self {
        Self {
            warning: None,
            modal: None,
            wallet,
            encrypt_wallet_backup: true,
        }
    }
}

macro_rules! launch {
    ($s:ident, $m: ident, $write:ident) => {
        let launch = $m.launch($write);
        $s.modal = Some($m);
        return launch
    };
}

/// The progress of an export modal opened from the settings.
pub fn export_progress(modal: &ExportModal) -> iced::Subscription<Message> {
    modal
        .subscription()
        .map(|sub| {
            sub.map(|m| {
                Message::View(view::Message::Settings(
                    view::SettingsMessage::ImportExport(ImportExportMessage::Progress(m)),
                ))
            })
        })
        .unwrap_or_else(iced::Subscription::none)
}

impl State for ImportExportSettingsState {
    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        let content = view::settings::import_export::import_export(
            cache,
            self.warning.as_ref(),
            self.wallet.encrypted_backup_privacy_mode,
            self.encrypt_wallet_backup,
        );
        if let Some(modal) = &self.modal {
            modal.view(content)
        } else {
            content
        }
    }

    fn subscription(&self) -> iced::Subscription<Message> {
        self.modal
            .as_ref()
            .map(export_progress)
            .unwrap_or_else(iced::Subscription::none)
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::WalletUpdated(res) => match res {
                Ok(wallet) => self.wallet = wallet,
                Err(e) => self.warning = Some(e),
            },
            Message::DevicesRecorded(wallet) => self.wallet = wallet,
            Message::View(view::Message::Settings(view::SettingsMessage::EncryptWalletBackup(
                encrypt,
            ))) => {
                self.encrypt_wallet_backup = encrypt;
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::EncryptedBackupPrivacyMode(privacy_mode),
            )) => {
                return Task::perform(
                    save_privacy_mode(
                        cache.datadir_path.clone(),
                        cache.network,
                        self.wallet.clone(),
                        privacy_mode,
                    ),
                    Message::WalletChanged,
                );
            }
            Message::View(view::Message::ImportExport(ImportExportMessage::Close)) => {
                self.modal = None;
            }
            Message::View(view::Message::ImportExport(m)) => {
                if let ImportExportMessage::UpdateAliases(aliases) = m {
                    return Task::perform(
                        update_aliases(
                            cache.datadir_path.clone(),
                            cache.network,
                            self.wallet.clone(),
                            None,
                            aliases.into_iter().map(|(fg, ks)| (fg, ks.name)).collect(),
                            daemon,
                        ),
                        Message::WalletChanged,
                    );
                } else if let Some(modal) = self.modal.as_mut() {
                    return modal.update(m);
                };
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ImportExport(m))) => {
                if let Some(modal) = self.modal.as_mut() {
                    return modal.update(m);
                };
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::ExportEncryptedDescriptor,
            )) => {
                if self.modal.is_none() {
                    let descriptor = Box::new(self.wallet.main_descriptor.clone());
                    let store_common_paths = !self.wallet.encrypted_backup_privacy_mode;
                    let modal = ExportModal::new(
                        Some(daemon),
                        ImportExportType::ExportEncryptedDescriptor {
                            descriptor,
                            store_common_paths,
                        },
                    );
                    launch!(self, modal, true);
                }
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::ExportPlaintextDescriptor,
            )) => {
                if self.modal.is_none() {
                    let modal = ExportModal::new(
                        Some(daemon),
                        ImportExportType::Descriptor(self.wallet.main_descriptor.clone()),
                    );
                    launch!(self, modal, true);
                }
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ExportTransactions)) => {
                if self.modal.is_none() {
                    let modal = ExportModal::new(Some(daemon), ImportExportType::Transactions);
                    launch!(self, modal, true);
                }
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ExportLabels)) => {
                if self.modal.is_none() {
                    let modal = ExportModal::new(Some(daemon), ImportExportType::ExportLabels);
                    launch!(self, modal, true);
                }
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ExportWallet)) => {
                if self.modal.is_none() {
                    let datadir = cache.datadir_path.clone();
                    let network = cache.network;
                    let wallet = self.wallet.clone();
                    let daemon = daemon.clone();
                    let modal = ExportModal::new(
                        Some(daemon),
                        ImportExportType::ExportProcessBackup {
                            datadir,
                            network,
                            wallet,
                            encrypt: self.encrypt_wallet_backup,
                        },
                    );
                    launch!(self, modal, true);
                }
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ImportWallet)) => {
                if self.modal.is_none() {
                    let modal = ExportModal::new(
                        Some(daemon),
                        ImportExportType::ImportBackup {
                            network_dir: cache.datadir_path.network_directory(cache.network),
                            wallet: self.wallet.clone(),
                            overwrite_labels: None,
                            overwrite_aliases: None,
                        },
                    );
                    launch!(self, modal, false);
                }
            }
            _ => {}
        }

        Task::none()
    }
}

impl From<ImportExportSettingsState> for Box<dyn State> {
    fn from(s: ImportExportSettingsState) -> Box<dyn State> {
        Box::new(s)
    }
}

#[derive(Default)]
pub struct AboutSettingsState {
    daemon_version: Option<String>,
    warning: Option<Error>,
}

impl State for AboutSettingsState {
    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        view::settings::about::about_section(
            cache,
            self.warning.as_ref(),
            self.daemon_version.as_ref(),
        )
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        _cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        if let Message::Info(res) = message {
            match res {
                Ok(info) => {
                    if daemon.backend() == DaemonBackend::RemoteBackend {
                        self.daemon_version = None;
                    } else {
                        self.daemon_version = Some(info.version)
                    }
                }
                Err(e) => self.warning = Some(e),
            }
        }

        Task::none()
    }

    fn reload(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        _wallet: Arc<Wallet>,
    ) -> Task<Message> {
        Task::perform(
            async move { daemon.get_info().await.map_err(|e| e.into()) },
            Message::Info,
        )
    }
}

impl From<AboutSettingsState> for Box<dyn State> {
    fn from(s: AboutSettingsState) -> Box<dyn State> {
        Box::new(s)
    }
}

#[derive(Default)]
pub struct BackendSettingsState {
    email_form: form::Value<String>,
    processing: bool,
    success: bool,
    warning: Option<Error>,
}

impl BackendSettingsState {
    pub fn new() -> Self {
        Self {
            email_form: form::Value::default(),
            processing: false,
            success: false,
            warning: None,
        }
    }
}

impl State for BackendSettingsState {
    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        view::settings::backend::remote_backend_section(
            cache,
            &self.email_form,
            self.processing,
            self.success,
            self.warning.as_ref(),
        )
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        _cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::Settings(
                view::SettingsMessage::RemoteBackendSettings(message),
            )) => match message {
                view::RemoteBackendSettingsMessage::SendInvitation => {
                    if !self.email_form.valid {
                        return Task::none();
                    }
                    let email = self.email_form.value.clone();
                    self.processing = true;
                    self.success = false;
                    self.warning = None;
                    Task::perform(
                        async move {
                            daemon.send_wallet_invitation(&email).await?;
                            Ok(())
                        },
                        Message::Updated,
                    )
                }
                view::RemoteBackendSettingsMessage::EditInvitationEmail(email) => {
                    if !self.processing {
                        self.email_form.valid = email_address::EmailAddress::parse_with_options(
                            &email,
                            email_address::Options::default().with_required_tld(),
                        )
                        .is_ok();
                        self.email_form.value = email;
                        self.success = false;
                    }
                    Task::none()
                }
            },
            Message::Updated(res) => {
                self.processing = false;
                match res {
                    Ok(()) => self.success = true,
                    Err(e) => {
                        self.success = false;
                        self.warning = Some(e);
                    }
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }
}

impl From<BackendSettingsState> for Box<dyn State> {
    fn from(s: BackendSettingsState) -> Box<dyn State> {
        Box::new(s)
    }
}
