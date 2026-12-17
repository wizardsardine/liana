use std::collections::HashSet;
use std::convert::From;
use std::marker::PhantomData;
use std::sync::Arc;

use iced::{Subscription, Task};

use liana::{
    descriptors::LianaDescriptor,
    miniscript::bitcoin::{bip32::Fingerprint, Network},
};

use liana_ui::{
    component::form,
    widget::{modal, Element},
};

use crate::{
    airgap::{
        device::{get_descriptor_keys, Answer, Registration, Signer},
        error::Error as AirgapError,
    },
    app::{
        cache::Cache,
        error::Error,
        message::Message,
        settings::{
            self, update_remote_settings, update_settings_file, LianaSettings, SettingsTrait,
        },
        state::{
            airgap::{AirgapModal, AirgapOutcome, Message as AirgapMessage},
            export::ExportModal,
            State,
        },
        view,
        wallet::{Wallet, WalletChange},
        Config,
    },
    daemon::{Daemon, DaemonBackend},
    device::{save_seen_device, Device},
    dir::LianaDirectory,
    export::{ImportExportMessage, ImportExportType},
    hw::{HardwareWallet, HardwareWalletConfig, HardwareWallets},
    services::connect::client::backend::WALLET_ALIAS_MAXIMUM_LENGTH,
};

#[allow(clippy::large_enum_variant)]
enum Modal {
    None,
    RegisterWallet(RegisterWalletModal),
    ImportExport(ExportModal),
}

impl Modal {
    fn is_none(&self) -> bool {
        matches!(self, Modal::None)
    }
}

pub struct WalletSettingsState {
    data_dir: LianaDirectory,
    warning: Option<Error>,
    descriptor: LianaDescriptor,
    keys_aliases: Vec<(Fingerprint, form::Value<String>)>,
    wallet: Arc<Wallet>,
    wallet_alias: form::Value<String>,
    modal: Modal,
    processing: bool,
    updated: bool,
    _config: Arc<Config>,
}

impl WalletSettingsState {
    pub fn new(data_dir: LianaDirectory, wallet: Arc<Wallet>, config: Arc<Config>) -> Self {
        WalletSettingsState {
            data_dir,
            descriptor: wallet.main_descriptor.clone(),
            keys_aliases: Self::keys_aliases(&wallet),
            wallet_alias: form::Value {
                value: wallet.alias.clone().unwrap_or_default(),
                warning: None,
                valid: true,
            },
            wallet,
            warning: None,
            modal: Modal::None,
            processing: false,
            updated: false,
            _config: config,
        }
    }

    fn keys_aliases(wallet: &Wallet) -> Vec<(Fingerprint, form::Value<String>)> {
        let mut keys_aliases: Vec<(Fingerprint, form::Value<String>)> = wallet
            .keys_aliases
            .clone()
            .into_iter()
            .map(|(fg, name)| {
                (
                    fg,
                    form::Value {
                        value: name,
                        warning: None,
                        valid: true,
                    },
                )
            })
            .collect();

        for fingerprint in wallet.descriptor_keys().into_iter() {
            if !wallet.keys_aliases.contains_key(&fingerprint) {
                keys_aliases.push((fingerprint, form::Value::default()));
            }
        }

        keys_aliases.sort_by(|(fg1, _), (fg2, _)| fg1.cmp(fg2));
        keys_aliases
    }
}

impl State for WalletSettingsState {
    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        let content = view::settings::wallet::wallet_settings(
            cache,
            self.warning.as_ref(),
            &self.descriptor,
            &self.wallet_alias,
            &self.keys_aliases,
            &self.wallet.provider_keys,
            self.wallet.encrypted_backup_privacy_mode,
            self.processing,
            self.updated,
        );

        match &self.modal {
            Modal::None => content,
            Modal::RegisterWallet(m) => modal::Modal::new(content, m.view())
                .on_blur(Some(m.on_blur()))
                .into(),
            Modal::ImportExport(m) => m.view(content),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        match &self.modal {
            Modal::None => Subscription::none(),
            Modal::RegisterWallet(modal) => modal.subscription(),
            Modal::ImportExport(modal) => super::export_progress(modal),
        }
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::WalletUpdated(res) => {
                self.processing = false;
                if let Ok(wallet) = &res {
                    self.keys_aliases = Self::keys_aliases(wallet);
                    self.wallet = wallet.clone();
                }
                if let Modal::RegisterWallet(modal) = &mut self.modal {
                    modal.update(daemon, cache, Message::WalletUpdated(res))
                } else {
                    match res {
                        Ok(_) => self.updated = true,
                        Err(e) => self.warning = Some(e),
                    };
                    Task::none()
                }
            }
            Message::DevicesRecorded(wallet) => {
                self.wallet = wallet.clone();
                if let Modal::RegisterWallet(modal) = &mut self.modal {
                    modal.update(daemon, cache, Message::DevicesRecorded(wallet))
                } else {
                    Task::none()
                }
            }
            Message::View(view::Message::Settings(view::SettingsMessage::WalletAliasEdited(
                alias,
            ))) => {
                self.wallet_alias.valid = alias.len() < WALLET_ALIAS_MAXIMUM_LENGTH;
                self.wallet_alias.value = alias;
                Task::none()
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::FingerprintAliasEdited(fg, value),
            )) => {
                if let Some((_, name)) = self
                    .keys_aliases
                    .iter_mut()
                    .find(|(fingerprint, _)| fg == *fingerprint)
                {
                    name.value = value;
                }
                Task::none()
            }
            Message::View(view::Message::Settings(view::SettingsMessage::Save)) => {
                self.modal = Modal::None;
                self.processing = true;
                self.updated = false;
                Task::perform(
                    update_aliases(
                        self.data_dir.clone(),
                        cache.network,
                        self.wallet.clone(),
                        match self
                            .wallet
                            .alias
                            .as_ref()
                            .map(|a| *a == self.wallet_alias.value)
                        {
                            Some(true) => None,
                            Some(false) => Some(self.wallet_alias.value.clone()),
                            None => {
                                if self.wallet_alias.value.is_empty() {
                                    None
                                } else {
                                    Some(self.wallet_alias.value.clone())
                                }
                            }
                        },
                        self.keys_aliases
                            .iter()
                            .map(|(fg, name)| (*fg, name.value.to_owned()))
                            .collect(),
                        daemon,
                    ),
                    Message::WalletChanged,
                )
            }
            Message::View(view::Message::Close) => {
                self.modal = Modal::None;
                Task::none()
            }
            Message::View(view::Message::Settings(view::SettingsMessage::RegisterWallet)) => {
                self.modal = Modal::RegisterWallet(RegisterWalletModal::new(
                    self.data_dir.clone(),
                    self.wallet.clone(),
                    cache.network,
                ));
                Task::none()
            }

            Message::View(view::Message::ImportExport(ImportExportMessage::UpdateAliases(
                aliases,
            ))) => {
                self.processing = true;
                self.updated = false;
                Task::perform(
                    update_aliases(
                        self.data_dir.clone(),
                        cache.network,
                        self.wallet.clone(),
                        None,
                        aliases.into_iter().map(|(fg, ks)| (fg, ks.name)).collect(),
                        daemon,
                    ),
                    Message::WalletChanged,
                )
            }
            Message::View(view::Message::ImportExport(ImportExportMessage::Close)) => {
                if let Modal::ImportExport(_) = &self.modal {
                    self.modal = Modal::None;
                }
                Task::none()
            }
            Message::View(view::Message::ImportExport(m)) => {
                if let Modal::ImportExport(modal) = &mut self.modal {
                    modal.update(m)
                } else {
                    Task::none()
                }
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ImportExport(m))) => {
                if let Modal::ImportExport(modal) = &mut self.modal {
                    modal.update(m)
                } else {
                    Task::none()
                }
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::EncryptedBackupPrivacyMode(privacy_mode),
            )) => Task::perform(
                save_privacy_mode(
                    self.data_dir.clone(),
                    cache.network,
                    self.wallet.clone(),
                    privacy_mode,
                ),
                Message::WalletChanged,
            ),
            Message::View(view::Message::Settings(
                view::SettingsMessage::ExportEncryptedDescriptor,
            )) => {
                if self.modal.is_none() {
                    let descriptor = self.wallet.main_descriptor.clone();
                    let modal = ExportModal::new(
                        Some(daemon),
                        ImportExportType::ExportEncryptedDescriptor {
                            descriptor: Box::new(descriptor),
                            store_common_paths: !self.wallet.encrypted_backup_privacy_mode,
                        },
                    );
                    let launch = modal.launch(true);
                    self.modal = Modal::ImportExport(modal);
                    return launch;
                }
                Task::none()
            }
            _ => match &mut self.modal {
                Modal::RegisterWallet(m) => m.update(daemon, cache, message),
                _ => Task::none(),
            },
        }
    }

    fn reload(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        wallet: Arc<Wallet>,
    ) -> Task<Message> {
        self.descriptor = wallet.main_descriptor.clone();
        self.keys_aliases = Self::keys_aliases(&wallet);
        self.wallet = wallet;
        Task::perform(
            async move { daemon.get_info().await.map_err(|e| e.into()) },
            Message::Info,
        )
    }
}

impl From<WalletSettingsState> for Box<dyn State> {
    fn from(s: WalletSettingsState) -> Box<dyn State> {
        Box::new(s)
    }
}

pub struct RegisterWalletModal<S = LianaSettings> {
    data_dir: LianaDirectory,
    wallet: Arc<Wallet>,
    warning: Option<Error>,
    chosen_hw: Option<usize>,
    hws: HardwareWallets,
    registered: HashSet<Fingerprint>,
    processing: bool,
    modal: Option<AirgapModal>,
    removing: Option<Fingerprint>,
    backend_signers: bool,
    settings: PhantomData<fn() -> S>,
}

pub enum DeviceStore {
    SettingsFile(LianaDirectory, Network),
    Backend(Arc<dyn Daemon + Sync + Send>),
}

impl<S: SettingsTrait> RegisterWalletModal<S> {
    pub fn new(data_dir: LianaDirectory, wallet: Arc<Wallet>, network: Network) -> Self {
        let mut registered = HashSet::new();
        for hw in &wallet.hardware_wallets {
            registered.insert(hw.fingerprint);
        }
        Self {
            data_dir: data_dir.clone(),
            warning: None,
            chosen_hw: None,
            hws: HardwareWallets::new(data_dir, network).with_wallet(wallet.clone()),
            wallet,
            processing: false,
            registered,
            modal: None,
            removing: None,
            backend_signers: false,
            settings: PhantomData,
        }
    }

    pub fn with_backend_signers(mut self) -> Self {
        self.backend_signers = true;
        self
    }

    fn signer_store(&self, daemon: Arc<dyn Daemon + Sync + Send>, network: Network) -> DeviceStore {
        if self.backend_signers {
            DeviceStore::Backend(daemon)
        } else {
            DeviceStore::SettingsFile(self.data_dir.clone(), network)
        }
    }
}

impl<S: SettingsTrait> RegisterWalletModal<S> {
    fn on_register_airgapped_signer(
        &mut self,
        fingerprint: Fingerprint,
        cache: &Cache,
    ) -> Task<Message> {
        let Some(signer) = self.wallet.airgapped_signer(fingerprint) else {
            log::warn!("no signing device {fingerprint} in this wallet");
            return Task::none();
        };
        match self
            .wallet
            .for_airgapped_signer(signer)
            .register()
            .and_then(|request| {
                AirgapModal::new(
                    Some(fingerprint),
                    crate::t!("airgap-register-title"),
                    request,
                    &cache.datadir_path,
                    cache.variant,
                )
            }) {
            Ok((modal, task)) => {
                self.warning = None;
                self.modal = Some(modal);
                task.map(view::Message::Airgap).map(Message::View)
            }
            Err(e) => {
                self.warning = Some(e.into());
                Task::none()
            }
        }
    }

    fn on_add_airgapped_signer(&mut self, cache: &Cache) -> Task<Message> {
        match AirgapModal::new(
            None,
            crate::t!("airgap-add-signer-title"),
            get_descriptor_keys(&self.wallet.main_descriptor),
            &cache.datadir_path,
            cache.variant,
        ) {
            Ok((modal, task)) => {
                self.warning = None;
                self.modal = Some(modal);
                task.map(view::Message::Airgap).map(Message::View)
            }
            Err(e) => {
                self.warning = Some(e.into());
                Task::none()
            }
        }
    }

    fn on_scanned_signer(
        &mut self,
        signer: Signer,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
    ) -> Task<Message> {
        if !signer.holds_keys_of(&self.wallet.main_descriptor) {
            self.warning = Some(AirgapError::NoWalletKey.into());
            return Task::none();
        }
        self.processing = true;
        Task::perform(
            record_airgapped_signer::<S>(
                self.signer_store(daemon, cache.network),
                signer,
                self.wallet.clone(),
            ),
            Message::WalletChanged,
        )
    }

    fn on_airgap(
        &mut self,
        action: AirgapMessage,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
    ) -> Task<Message> {
        let Some(modal) = self.modal.as_mut() else {
            return Task::none();
        };
        let task = modal
            .update(action)
            .map(view::Message::Airgap)
            .map(Message::View);
        match modal.outcome.take() {
            Some(AirgapOutcome::Answer(answer)) => {
                let fingerprint = modal.fingerprint;
                self.modal = None;
                match (fingerprint, *answer) {
                    (None, Answer::Xpubs(signer)) => {
                        Task::batch([task, self.on_scanned_signer(signer, daemon, cache)])
                    }
                    (Some(fingerprint), Answer::Registered(registration)) => {
                        self.processing = true;
                        Task::batch([
                            task,
                            Task::perform(
                                record_airgapped_registration::<S>(
                                    self.signer_store(daemon, cache.network),
                                    fingerprint,
                                    registration,
                                    self.wallet.clone(),
                                ),
                                Message::WalletChanged,
                            ),
                        ])
                    }
                    _ => task,
                }
            }
            Some(AirgapOutcome::Cancelled) => {
                self.modal = None;
                task
            }
            None => task,
        }
    }

    /// A click outside leaves a running QR exchange, not the modal.
    pub fn on_blur(&self) -> view::Message {
        if self.modal.is_some() {
            view::Message::Airgap(AirgapMessage::Cancel)
        } else {
            view::Message::Close
        }
    }

    pub fn view(&self) -> Element<'_, view::Message> {
        match &self.modal {
            Some(modal) => crate::view::airgap::modal(modal, view::Message::Airgap),
            None => match self.removing {
                Some(fingerprint) => view::settings::wallet::remove_qr_signer_modal(
                    self.warning.as_ref(),
                    fingerprint,
                ),
                None => view::settings::wallet::register_wallet_modal(
                    self.warning.as_ref(),
                    &self.hws.list,
                    &self.wallet,
                    self.processing,
                    self.chosen_hw,
                    &self.registered,
                ),
            },
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let hws = self.hws.refresh().map(Message::HardwareWallets);
        match &self.modal {
            Some(modal) => Subscription::batch([
                hws,
                modal
                    .subscription()
                    .map(view::Message::Airgap)
                    .map(Message::View),
            ]),
            None => hws,
        }
    }

    pub fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::Reload) => {
                self.chosen_hw = None;
                self.warning = None;
                Task::none()
            }
            Message::HardwareWallets(msg) => match self.hws.update(msg) {
                Ok(cmd) => cmd.map(Message::HardwareWallets),
                Err(e) => {
                    self.warning = Some(e.into());
                    Task::none()
                }
            },
            Message::WalletUpdated(res) => {
                self.processing = false;
                self.chosen_hw = None;
                match res {
                    Ok(wallet) => {
                        self.registered = wallet
                            .hardware_wallets
                            .iter()
                            .map(|hw| hw.fingerprint)
                            .collect();
                        self.wallet = wallet;
                    }
                    Err(e) => {
                        if !matches!(e, Error::HardwareWallet(async_hwi::Error::UserRefused)) {
                            self.warning = Some(e)
                        }
                    }
                }
                Task::none()
            }
            Message::DevicesRecorded(wallet) => {
                self.wallet = wallet;
                Task::none()
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::RegisterAirgappedSigner(fingerprint),
            )) => self.on_register_airgapped_signer(fingerprint, cache),
            Message::View(view::Message::Settings(view::SettingsMessage::AddAirgappedSigner)) => {
                self.on_add_airgapped_signer(cache)
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::RemoveAirgappedSigner(fingerprint),
            )) => {
                self.removing = Some(fingerprint);
                Task::none()
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::CancelRemoveAirgappedSigner,
            )) => {
                self.removing = None;
                Task::none()
            }
            Message::View(view::Message::Settings(
                view::SettingsMessage::ConfirmRemoveAirgappedSigner,
            )) => {
                let Some(fingerprint) = self.removing.take() else {
                    return Task::none();
                };
                self.processing = true;
                Task::perform(
                    remove_airgapped_signer::<S>(
                        self.signer_store(daemon, cache.network),
                        fingerprint,
                    ),
                    Message::WalletChanged,
                )
            }
            Message::View(view::Message::Airgap(action)) => self.on_airgap(action, daemon, cache),
            Message::View(view::Message::SelectHardwareWallet(i)) => {
                if let Some(HardwareWallet::Supported {
                    fingerprint,
                    device,
                    ..
                }) = self.hws.list.get(i)
                {
                    self.chosen_hw = Some(i);
                    self.processing = true;
                    Task::perform(
                        register_wallet(
                            self.data_dir.clone(),
                            cache.network,
                            device.clone(),
                            *fingerprint,
                            self.wallet.clone(),
                            daemon,
                        ),
                        Message::WalletChanged,
                    )
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }
}

pub async fn register_wallet(
    data_dir: LianaDirectory,
    network: Network,
    hw: std::sync::Arc<dyn async_hwi::HWI + Send + Sync>,
    fingerprint: Fingerprint,
    wallet: Arc<Wallet>,
    daemon: Arc<dyn Daemon + Sync + Send>,
) -> Result<WalletChange, Error> {
    let hmac = hw
        .register_wallet(
            wallet.descriptor_alias(),
            &wallet.main_descriptor.to_string(),
        )
        .await
        .map_err(Error::from)?;

    if let Some(hmac) = hmac {
        let kind = hw.device_kind().to_string();
        let hw_cfg = HardwareWalletConfig {
            kind: kind.clone(),
            token: hex::encode(hmac),
            fingerprint,
        };

        if daemon.backend() != DaemonBackend::RemoteBackend {
            let network_dir = data_dir.network_directory(network);
            let wallet_id = wallet.id();
            update_settings_file(&network_dir, |mut settings: LianaSettings| {
                if let Some(wallet_setting) = settings
                    .wallets
                    .iter_mut()
                    .find(|w| w.wallet_id() == wallet_id)
                {
                    if let Some(hw_config) = wallet_setting
                        .hardware_wallets
                        .iter_mut()
                        .find(|cfg| cfg.kind == kind && cfg.fingerprint == fingerprint)
                    {
                        *hw_config = hw_cfg.clone();
                    } else {
                        wallet_setting.hardware_wallets.push(hw_cfg.clone())
                    }
                }

                settings
            })
            .await?;
        }

        let change = WalletChange::HardwareWalletRegistered(Some(hw_cfg));
        let mut wallet = wallet.as_ref().clone();
        wallet.apply(change.clone());
        daemon
            .update_wallet_metadata(None, &wallet.keys_aliases, &wallet.hardware_wallets)
            .await?;
        return Ok(change);
    }

    Ok(WalletChange::HardwareWalletRegistered(None))
}

pub async fn save_privacy_mode(
    data_dir: LianaDirectory,
    network: Network,
    wallet: Arc<Wallet>,
    privacy_mode: bool,
) -> Result<WalletChange, Error> {
    let wallet_id = wallet.id();
    update_settings_file(
        &data_dir.network_directory(network),
        |mut settings: LianaSettings| {
            if let Some(wallet_setting) = settings
                .wallets
                .iter_mut()
                .find(|w| w.wallet_id() == wallet_id)
            {
                wallet_setting.encrypted_backup_privacy_mode = privacy_mode;
            }
            settings
        },
    )
    .await?;
    Ok(WalletChange::PrivacyMode(privacy_mode))
}

pub async fn update_aliases(
    data_dir: LianaDirectory,
    network: Network,
    wallet: Arc<Wallet>,
    wallet_alias: Option<String>,
    keys_aliases: Vec<(Fingerprint, String)>,
    daemon: Arc<dyn Daemon + Sync + Send>,
) -> Result<WalletChange, Error> {
    if let Some(wallet_alias) = wallet_alias.as_ref() {
        let network_dir = data_dir.network_directory(network);
        let wallet_id = wallet.id();
        update_settings_file(&network_dir, |mut settings: LianaSettings| {
            if let Some(wallet_setting) = settings
                .wallets
                .iter_mut()
                .find(|w| w.wallet_id() == wallet_id)
            {
                wallet_setting.alias = Some(wallet_alias.clone());
            }

            settings
        })
        .await?;
    }

    if daemon.backend() != DaemonBackend::RemoteBackend {
        let network_dir = data_dir.network_directory(network);
        let wallet_id = wallet.id();
        update_settings_file(&network_dir, |mut settings: LianaSettings| {
            if let Some(wallet_setting) = settings
                .wallets
                .iter_mut()
                .find(|w| w.wallet_id() == wallet_id)
            {
                wallet_setting.keys = keys_aliases
                    .iter()
                    .map(|(master_fingerprint, name)| settings::KeySetting {
                        master_fingerprint: *master_fingerprint,
                        name: name.clone(),
                        provider_key: wallet.provider_keys.contains(master_fingerprint),
                    })
                    .collect();
            }

            settings
        })
        .await?;
    }

    let keys_aliases = keys_aliases.into_iter().collect();
    daemon
        .update_wallet_metadata(
            wallet_alias.clone(),
            &keys_aliases,
            &wallet.hardware_wallets,
        )
        .await?;

    Ok(WalletChange::Aliases {
        wallet: wallet_alias,
        keys: keys_aliases,
    })
}

pub async fn record_airgapped_registration<S: SettingsTrait>(
    store: DeviceStore,
    fingerprint: Fingerprint,
    registration: Registration,
    wallet: Arc<Wallet>,
) -> Result<WalletChange, Error> {
    let registration = Registration {
        descriptor_checksum: Some(wallet.descriptor_checksum.clone()),
        ..registration
    };
    let mut saved = false;
    write_devices::<S>(store, |devices| {
        if let Some(airgapped) = devices
            .iter_mut()
            .find(|device| device.fingerprint == fingerprint)
            .and_then(|device| device.airgapped_mut())
        {
            airgapped.record(registration.clone());
            saved = true;
        }
    })
    .await?;
    if !saved {
        return Err(AirgapError::NotSaved(fingerprint).into());
    }
    Ok(WalletChange::DeviceRegistered(fingerprint, registration))
}

pub async fn record_airgapped_signer<S: SettingsTrait>(
    store: DeviceStore,
    signer: Signer,
    wallet: Arc<Wallet>,
) -> Result<WalletChange, Error> {
    let device = Device::from_signer(
        &signer,
        wallet.keys_aliases.get(&signer.fingerprint).cloned(),
    );
    write_devices::<S>(store, |devices| {
        save_seen_device(devices, device.clone());
    })
    .await?;
    Ok(WalletChange::DeviceSaved(device))
}

pub async fn remove_airgapped_signer<S: SettingsTrait>(
    store: DeviceStore,
    fingerprint: Fingerprint,
) -> Result<WalletChange, Error> {
    write_devices::<S>(store, |devices| {
        devices.retain(|device| device.fingerprint != fingerprint)
    })
    .await?;
    Ok(WalletChange::DeviceRemoved(fingerprint))
}

/// Records the devices just seen.
pub async fn record_devices<S: SettingsTrait>(
    store: DeviceStore,
    seen: Vec<Device>,
) -> Result<(), Error> {
    write_devices::<S>(store, |devices| {
        for device in seen {
            save_seen_device(devices, device);
        }
    })
    .await
}

async fn write_devices<S: SettingsTrait>(
    store: DeviceStore,
    update: impl FnOnce(&mut Vec<Device>),
) -> Result<(), Error> {
    let updater = |mut settings: S| {
        update(settings.devices_mut());
        settings
    };
    match store {
        DeviceStore::SettingsFile(data_dir, network) => {
            update_settings_file(&data_dir.network_directory(network), updater).await?
        }
        DeviceStore::Backend(daemon) => update_remote_settings(daemon.as_ref(), updater).await?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{str::FromStr, sync::Arc};

    use async_hwi::DeviceKind;
    use bip377::ll::response::Capabilities;
    use iced::futures::StreamExt;
    use iced_runtime::{task::into_stream, Action};
    use liana::{
        descriptors::LianaDescriptor,
        miniscript::bitcoin::{bip32::Fingerprint, Network},
        temp_dir::TempDir,
    };

    use crate::{
        airgap::device::Registration,
        app::{
            cache::Cache,
            message::Message,
            settings::{LianaSettings, SETTINGS_FILE_NAME},
            state::{
                settings::wallet::{
                    record_airgapped_registration, remove_airgapped_signer, DeviceStore, Modal,
                    RegisterWalletModal, WalletSettingsState,
                },
                State,
            },
            view,
            wallet::Wallet,
            Config,
        },
        daemon::client::Lianad,
        device::{Airgapped, Device, DeviceType},
        dir::LianaDirectory,
        utils::mock::Daemon,
    };

    const DESCRIPTOR: &str =
        include_str!("../../../../test_assets/airgap/multisig-testnet.descriptor");

    #[tokio::test]
    async fn removing_a_qr_signer_keeps_the_devices_recorded_meanwhile() {
        let tmp_dir = TempDir::new();
        let data_dir = LianaDirectory::new(tmp_dir.path().to_path_buf());
        let cache = Cache::default();
        let network_dir = data_dir.network_directory(cache.network);
        network_dir.init().unwrap();
        std::fs::write(
            network_dir.path().join(SETTINGS_FILE_NAME),
            serde_json::to_vec(&LianaSettings::default()).unwrap(),
        )
        .unwrap();

        let wallet = Wallet::new(LianaDescriptor::from_str(DESCRIPTOR.trim()).unwrap());
        let fingerprint = Fingerprint::from_str("9f141cf0").unwrap();
        let signer = Device {
            device_type: DeviceType::Airgapped(Airgapped {
                capabilities: Capabilities(Capabilities::BIP380_DESCRIPTORS),
                registrations: vec![Registration {
                    descriptor_checksum: Some(wallet.descriptor_checksum.clone()),
                    stored: Some(true),
                    proof: None,
                }],
            }),
            ..Device::from_usb(DeviceKind::Jade, fingerprint, None)
        };
        let wallet = wallet.with_devices(&[signer]);
        let mut modal = RegisterWalletModal::<LianaSettings>::new(
            data_dir,
            Arc::new(wallet.clone()),
            cache.network,
        );

        let mut recorded = wallet;
        let ledger = Device::from_usb(
            DeviceKind::Ledger,
            Fingerprint::from_str("daba2d5f").unwrap(),
            None,
        );
        assert!(recorded.record_seen_devices(std::slice::from_ref(&ledger)));
        let daemon = Arc::new(Lianad::new(Daemon::new(Vec::new()).run()));
        let _ = modal.update(
            daemon.clone(),
            &cache,
            Message::DevicesRecorded(Arc::new(recorded.clone())),
        );
        let _ = modal.update(
            daemon.clone(),
            &cache,
            Message::View(view::Message::Settings(
                view::SettingsMessage::RemoveAirgappedSigner(fingerprint),
            )),
        );
        let task = modal.update(
            daemon.clone(),
            &cache,
            Message::View(view::Message::Settings(
                view::SettingsMessage::ConfirmRemoveAirgappedSigner,
            )),
        );
        let mut stream = into_stream(task).unwrap();
        while let Some(action) = stream.next().await {
            if let Action::Output(Message::WalletChanged(res)) = action {
                let res = res.map(|change| {
                    recorded.apply(change);
                    Arc::new(recorded.clone())
                });
                let _ = modal.update(daemon.clone(), &cache, Message::WalletUpdated(res));
            }
        }

        assert!(modal.warning.is_none());
        assert!(modal.wallet.devices.contains(&ledger));
        assert!(modal.wallet.airgapped_signer(fingerprint).is_none());
    }

    #[test]
    fn the_register_modal_reopens_with_the_signer_added_from_it() {
        let tmp_dir = TempDir::new();
        let data_dir = LianaDirectory::new(tmp_dir.path().to_path_buf());
        let cache = Cache::default();
        let daemon = Arc::new(Lianad::new(Daemon::new(Vec::new()).run()));
        let wallet = Wallet::new(LianaDescriptor::from_str(DESCRIPTOR.trim()).unwrap());
        let fingerprint = Fingerprint::from_str("9f141cf0").unwrap();
        let added = wallet
            .clone()
            .with_devices(&[qr_device(fingerprint, &[&wallet.descriptor_checksum])]);
        let mut state =
            WalletSettingsState::new(data_dir, Arc::new(wallet), Arc::new(Config::new(false)));
        let register = || {
            Message::View(view::Message::Settings(
                view::SettingsMessage::RegisterWallet,
            ))
        };

        let _ = state.update(daemon.clone(), &cache, register());
        let _ = state.update(
            daemon.clone(),
            &cache,
            Message::WalletUpdated(Ok(Arc::new(added))),
        );
        assert!(state.wallet.airgapped_signer(fingerprint).is_some());
        let _ = state.update(daemon.clone(), &cache, Message::View(view::Message::Close));
        let _ = state.update(daemon, &cache, register());

        let Modal::RegisterWallet(modal) = &state.modal else {
            panic!("the register modal is not open");
        };
        assert!(modal.wallet.airgapped_signer(fingerprint).is_some());
    }

    fn qr_device(fingerprint: Fingerprint, checksums: &[&str]) -> Device {
        Device {
            device_type: DeviceType::Airgapped(Airgapped {
                capabilities: Capabilities(Capabilities::BIP380_DESCRIPTORS),
                registrations: checksums
                    .iter()
                    .map(|checksum| Registration {
                        descriptor_checksum: Some((*checksum).to_owned()),
                        stored: Some(true),
                        proof: None,
                    })
                    .collect(),
            }),
            ..Device::from_usb(DeviceKind::Jade, fingerprint, None)
        }
    }

    async fn forget(
        stored: Vec<Device>,
        wallet: Wallet,
        fingerprint: Fingerprint,
    ) -> (Wallet, Vec<Device>) {
        let tmp_dir = TempDir::new();
        let data_dir = LianaDirectory::new(tmp_dir.path().to_path_buf());
        let network = Network::Testnet;
        let network_dir = data_dir.network_directory(network);
        network_dir.init().unwrap();
        let path = network_dir.path().join(SETTINGS_FILE_NAME);
        let settings = LianaSettings {
            wallets: Vec::new(),
            devices: stored,
        };
        std::fs::write(&path, serde_json::to_vec(&settings).unwrap()).unwrap();
        let mut wallet = wallet;
        wallet.apply(
            remove_airgapped_signer::<LianaSettings>(
                DeviceStore::SettingsFile(data_dir, network),
                fingerprint,
            )
            .await
            .unwrap(),
        );
        let stored = std::fs::read(&path)
            .map(|content| {
                serde_json::from_slice::<LianaSettings>(&content)
                    .unwrap()
                    .devices
            })
            .unwrap_or_default();
        (wallet, stored)
    }

    #[tokio::test]
    async fn a_registration_keeps_the_devices_recorded_meanwhile() {
        let tmp_dir = TempDir::new();
        let data_dir = LianaDirectory::new(tmp_dir.path().to_path_buf());
        let network = Network::Testnet;
        let network_dir = data_dir.network_directory(network);
        network_dir.init().unwrap();
        let wallet = Wallet::new(LianaDescriptor::from_str(DESCRIPTOR.trim()).unwrap());
        let fingerprint = Fingerprint::from_str("9f141cf0").unwrap();
        let signer = qr_device(fingerprint, &[]);
        std::fs::write(
            network_dir.path().join(SETTINGS_FILE_NAME),
            serde_json::to_vec(&LianaSettings {
                wallets: Vec::new(),
                devices: vec![signer.clone()],
            })
            .unwrap(),
        )
        .unwrap();
        let wallet = wallet.with_devices(&[signer]);

        let task = record_airgapped_registration::<LianaSettings>(
            DeviceStore::SettingsFile(data_dir, network),
            fingerprint,
            Registration {
                descriptor_checksum: None,
                stored: Some(true),
                proof: None,
            },
            Arc::new(wallet.clone()),
        );
        let mut current = wallet;
        let ledger = Device::from_usb(
            DeviceKind::Ledger,
            Fingerprint::from_str("daba2d5f").unwrap(),
            None,
        );
        assert!(current.record_seen_devices(std::slice::from_ref(&ledger)));
        current.apply(task.await.unwrap());

        assert!(current.devices.contains(&ledger));
        assert!(current
            .airgapped_signer(fingerprint)
            .unwrap()
            .registration(&current.descriptor_checksum)
            .is_some());
    }

    #[tokio::test]
    async fn removing_a_device_forgets_it_on_every_wallet() {
        let wallet = Wallet::new(LianaDescriptor::from_str(DESCRIPTOR.trim()).unwrap());
        let fingerprint = Fingerprint::from_str("9f141cf0").unwrap();
        let device = qr_device(fingerprint, &[&wallet.descriptor_checksum, "another"]);
        let other = qr_device(Fingerprint::from_str("00000001").unwrap(), &["another"]);
        let wallet = wallet.with_devices(std::slice::from_ref(&device));

        let (wallet, stored) = forget(vec![device, other.clone()], wallet, fingerprint).await;
        assert!(wallet.devices.is_empty());
        assert_eq!(stored, vec![other]);
    }

    #[tokio::test]
    async fn removing_a_device_seen_over_usb_and_qr_forgets_its_record() {
        let wallet = Wallet::new(LianaDescriptor::from_str(DESCRIPTOR.trim()).unwrap());
        let fingerprint = Fingerprint::from_str("9f141cf0").unwrap();
        let mut devices = vec![Device::from_usb(DeviceKind::Jade, fingerprint, None)];
        crate::device::save_seen_device(
            &mut devices,
            qr_device(fingerprint, &[&wallet.descriptor_checksum]),
        );
        assert!(devices[0].airgapped().is_some());
        let wallet = wallet.with_devices(&devices);

        let (wallet, stored) = forget(devices, wallet, fingerprint).await;
        assert!(wallet.devices.is_empty());
        assert!(stored.is_empty());
    }
}
