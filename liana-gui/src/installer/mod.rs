mod context;
mod decrypt;
mod descriptor;
mod message;
pub(crate) mod step;
mod view;

pub use context::{CompileInputs, Context, RemoteBackend};

pub use descriptor::Key;
use iced::{clipboard, Subscription, Task};
use liana::{
    descriptors::{LianaDescriptor, LianaPolicy},
    miniscript::bitcoin::{self, Network},
};
use liana_ui::{component::panels::home::WalletOrigin, widget::Element};
use lianad::config::{BitcoinBackend, BitcoindConfig, BitcoindRpcAuth, Config};
use std::{collections::HashMap, fmt::Debug, ops::Deref};
use tokio::runtime::Handle;
use tracing::{error, info, warn};

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::{
    airgap,
    app::{
        config as gui_config,
        settings::{
            self, update_remote_settings, update_settings_file, AuthConfig, LianaSettings,
            SettingsError, WalletId, WalletSettings,
        },
        state::settings::wallet::{record_devices, DeviceStore},
        wallet::wallet_name,
    },
    backup::bip139::Bip139Backup,
    daemon::{Daemon, DaemonError},
    delete,
    device::{save_device, save_seen_device, Device},
    dir::LianaDirectory,
    hw::{HardwareWalletConfig, HardwareWalletMessage, HardwareWallets},
    node::bitcoind::Bitcoind,
    services::connect::client::{
        auth::AuthError,
        backend::{
            api::payload::{Provider, ProviderKey},
            BackendClient, BackendWalletClient,
        },
        cache::update_connect_cache,
        BackendType,
    },
    signer::Signer,
    t,
};

pub use descriptor::{KeySource, KeySourceKind, PathKind, PathSequence};
pub use message::Message;
use step::{
    BackupDescriptor, BackupMnemonic, ChooseBackend, ChooseDescriptorTemplate, DefineDescriptor,
    DefineNode, DescriptorTemplateDescription, Final, ImportDescriptor, ImportRemoteWallet,
    InternalBitcoindStep, RecoverMnemonic, RegisterDescriptor, RemoteBackendLogin,
    SelectBitcoindTypeStep, ShareXpubs, WalletAlias,
};

#[derive(Debug, Clone)]
pub enum UserFlow {
    CreateWallet,
    AddWallet,
    ShareXpubs,
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum NextState {
    LoginLianaLite {
        datadir: LianaDirectory,
        network: Network,
        directory_wallet_id: settings::WalletId,
        auth_cfg: settings::AuthConfig,
    },
    /// Direct transition to App for liana-business, skipping Login and Loader.
    /// User is already authenticated in the BusinessInstaller with tokens cached.
    RunLianaBusiness {
        datadir: LianaDirectory,
        network: Network,
        /// The Connect wallet ID (UUID)
        wallet_id: String,
        /// Stable Liana-Connect user identifier (JWT `sub`). `None` for legacy
        /// installer paths; cache lookup falls back to email and backfills.
        user_id: Option<String>,
        /// User's email for token lookup and re-auth
        email: String,
    },
    Loader {
        datadir: LianaDirectory,
        network: bitcoin::Network,
        internal_bitcoind: Option<Bitcoind>,
        backup: Option<Bip139Backup>,
        wallet_origin: Option<WalletOrigin>,
        wallet_settings: WalletSettings,
    },
    Launcher {
        network: Network,
        datadir: LianaDirectory,
    },
}

/// Trait defining the interface for installer implementations.
pub trait Installer<'a, Message>
where
    Message: Clone + Send + 'static,
{
    fn new(
        destination_path: LianaDirectory,
        network: bitcoin::Network,
        remote_backend: Option<BackendClient>,
        user_flow: UserFlow,
    ) -> (Box<Self>, Task<Message>);

    fn update(&mut self, message: Message) -> Task<Message>;

    fn subscription(&self) -> Subscription<Message> {
        Subscription::none()
    }

    fn view(&self) -> Element<'_, Message>;

    fn stop(&mut self);

    fn datadir(&self) -> &LianaDirectory;

    fn network(&self) -> bitcoin::Network;

    fn exit_maybe(&mut self, msg: &Message) -> Option<NextState>;

    /// Whether to skip the Launcher and start directly with Installer.
    /// Default: false (show Launcher first).
    /// Override to return `true` for installers that handle auth internally.
    fn skip_launcher() -> bool {
        false
    }

    /// The backend type for this installer, used to determine user-agent
    /// and API endpoints. Default: LianaConnect.
    fn backend_type() -> BackendType {
        BackendType::LianaConnect
    }

    /// Called when a RunLianaBusiness connection fails.
    /// Should store the error to display in a banner.
    /// Default: no-op
    fn set_connection_error(&mut self, _error: String, _email: String) {}
}

pub struct LianaInstaller {
    network: bitcoin::Network,
    datadir: LianaDirectory,

    current: usize,
    steps: Vec<Box<dyn step::Step>>,
    hws: HardwareWallets,
    signer: Arc<Mutex<Signer>>,

    /// Context is data passed through each step.
    context: Context,
}

impl LianaInstaller {
    fn previous(&mut self) -> Task<Message> {
        self.hws.reset_watch_list();
        let network = self.network;
        if self.current > 0 {
            self.current -= 1;
        } else {
            return Task::perform(async move { network }, Message::BackToLauncher);
        }
        // skip the previous step according to the current context.
        while self
            .steps
            .get(self.current)
            .expect("There is always a step")
            .skip(&self.context)
        {
            if self.current > 0 {
                self.current -= 1;
            } else {
                return Task::perform(async move { network }, Message::BackToLauncher);
            }
        }

        if let Some(step) = self.steps.get(self.current) {
            step.revert(&mut self.context)
        }
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        self.steps
            .get(self.current)
            .expect("There is always a step")
            .subscription(&self.hws)
    }

    pub fn stop(&mut self) {
        // Use current step's `stop()` method for any changes not yet written to context.
        self.steps
            .get_mut(self.current)
            .expect("There is always a step")
            .stop();
        // Now use context to determine what to stop.
        if let Some(bitcoind) = self.context.internal_bitcoind.take() {
            bitcoind.stop();
        }
    }

    fn skip_steps(&mut self) {
        while self
            .steps
            .get(self.current)
            .expect("There is always a step")
            .skip(&self.context)
        {
            if self.current < self.steps.len() - 1 {
                self.current += 1;
            }
        }
    }

    fn next(&mut self) -> Task<Message> {
        self.hws.reset_watch_list();
        let current_step = self
            .steps
            .get_mut(self.current)
            .expect("There is always a step");
        if current_step.apply(&mut self.context) {
            if self.current < self.steps.len() - 1 {
                self.current += 1;
            } else {
                // The step is already the last current step.
                // No need to reload the current step.
                return Task::none();
            }
            // skip the step according to the current context.
            self.skip_steps();

            // calculate new current_step.
            let current_step = self
                .steps
                .get_mut(self.current)
                .expect("There is always a step");
            current_step.load_context(&self.context);
            return current_step.load();
        }
        Task::none()
    }

    /// Records the devices seen in the settings file of the network, if there is one already.
    fn record_devices(&self, seen: Vec<Device>) -> Task<Message> {
        if seen.is_empty() {
            return Task::none();
        }
        let datadir = self.datadir.clone();
        let network = self.network;
        Task::future(async move {
            let network_dir = datadir.network_directory(network);
            let existing =
                tokio::task::spawn_blocking(move || LianaSettings::from_file(&network_dir)).await;
            let mut devices = match existing {
                Ok(Ok(settings)) => settings.devices,
                Ok(Err(SettingsError::NotFound)) => return,
                Ok(Err(e)) => {
                    warn!("Failed to read the settings to record the signing devices: {e}");
                    return;
                }
                Err(e) => {
                    warn!("Failed to read the settings to record the signing devices: {e}");
                    return;
                }
            };
            let mut changed = false;
            for device in &seen {
                changed |= save_seen_device(&mut devices, device.clone());
            }
            if !changed {
                return;
            }
            let store = DeviceStore::SettingsFile(datadir, network);
            if let Err(e) = record_devices::<LianaSettings>(store, seen).await {
                warn!("Failed to record the signing devices: {e}");
            }
        })
        .discard()
    }

    fn update_internal(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::HardwareWallets(msg) => {
                let update = matches!(&msg, &HardwareWalletMessage::List(_));
                let record = self.record_devices(msg.seen_devices());
                match self.hws.update(msg) {
                    Ok(cmd) => {
                        let task_1 = Task::batch([record, cmd.map(Message::HardwareWallets)]);
                        let mut task_2 = Task::none();
                        if update {
                            task_2 = self
                                .steps
                                .get_mut(self.current)
                                .expect("There is always a step")
                                .update(
                                    &mut self.hws,
                                    // We notify downstream that the list have been updated
                                    Message::HardwareWalletUpdate,
                                );
                        }
                        Task::batch(vec![task_1, task_2])
                    }
                    Err(e) => {
                        error!("{}", e);
                        Task::none()
                    }
                }
            }
            Message::Clipboard(s) => clipboard::write(s),
            Message::OpenUrl(url) => {
                if let Err(e) = open::that_detached(&url) {
                    tracing::error!("Error opening '{}': {}", url, e);
                }
                Task::none()
            }
            Message::Next => {
                let task = self.next();
                if let Some(inputs) = self.context.pending_compile.take() {
                    let CompileInputs {
                        primary,
                        recovery,
                        use_taproot,
                    } = inputs;
                    let compile = Task::perform(
                        async move {
                            let policy = if use_taproot {
                                LianaPolicy::new(primary, recovery)
                            } else {
                                LianaPolicy::new_legacy(primary, recovery)
                            }
                            .map_err(|e| e.to_string())?;
                            Ok(Box::new(LianaDescriptor::new(policy)))
                        },
                        |res| Message::DefineDescriptor(message::DefineDescriptor::Compiled(res)),
                    );
                    return Task::batch([task, compile]);
                }
                task
            }
            Message::Previous => self.previous(),
            Message::LanguageEdited(locale) => {
                liana_i18n::set_locale(locale);
                let path = settings::global::GlobalSettings::path(&self.datadir);
                if let Err(e) = settings::global::GlobalSettings::update_locale(&path, locale) {
                    tracing::error!("Failed to save language: {e}");
                }
                Task::none()
            }
            Message::Install => {
                let _cmd = self
                    .steps
                    .get_mut(self.current)
                    .expect("There is always a step")
                    .update(&mut self.hws, message);
                let wallet_id = WalletId::generate(
                    self.context
                        .descriptor
                        .as_ref()
                        .expect("Must be a descriptor at this point"),
                );
                let context = self.context.clone();
                let signer = self.signer.clone();
                match &self.context.remote_backend {
                    RemoteBackend::WithoutWallet(backend) => Task::perform(
                        with_wallet_id(
                            wallet_id.clone(),
                            create_remote_wallet(context, wallet_id, signer, backend.clone()),
                        ),
                        |(id, res)| Message::Installed(id, res),
                    ),
                    RemoteBackend::WithWallet(backend) => Task::perform(
                        with_wallet_id(
                            wallet_id.clone(),
                            import_remote_wallet(context, wallet_id, backend.clone()),
                        ),
                        |(id, res)| Message::Installed(id, res),
                    ),
                    RemoteBackend::None => Task::perform(
                        with_wallet_id(
                            wallet_id.clone(),
                            install_local_wallet(context, wallet_id, signer),
                        ),
                        |(id, res)| Message::Installed(id, res),
                    ),
                    RemoteBackend::Undefined => unreachable!("Must be defined at this point"),
                }
            }
            Message::Installed(wallet_id, Err(e)) => {
                let network_directory = self
                    .context
                    .liana_directory
                    .network_directory(self.context.bitcoin_config.network);
                // In case of failure during install, block the thread to
                // deleted the data_dir/network directory in order to start clean again.
                warn!("Installation failed. Cleaning up the network directory.");
                if let Err(e) = Handle::current().block_on(delete::delete_failed_install(
                    self.context.bitcoin_config.network,
                    &network_directory,
                    &wallet_id,
                    <Self as Installer<Message>>::backend_type(),
                )) {
                    error!(
                        "Failed to completely clean the network directory (path: '{}'): {}",
                        network_directory.path().to_string_lossy(),
                        e
                    );
                } else {
                    warn!(
                        "Successfully cleaned network directory at '{}'.",
                        network_directory.path().to_string_lossy()
                    );
                };
                self.steps
                    .get_mut(self.current)
                    .expect("There is always a step")
                    .update(&mut self.hws, Message::Installed(wallet_id, Err(e)))
            }
            _ => self
                .steps
                .get_mut(self.current)
                .expect("There is always a step")
                .update(&mut self.hws, message),
        }
    }

    /// Some steps are skipped because of contextual choice of the user, this
    /// code is giving a correct progress summary to the user.
    fn progress(&self) -> (usize, usize) {
        let mut current = self.current;
        let mut total = 0;
        for (i, step) in self.steps.iter().enumerate() {
            if step.skip(&self.context) {
                if i < self.current {
                    current -= 1;
                }
            } else {
                total += 1
            }
        }
        (current, total - 1)
    }

    pub fn view(&self) -> Element<'_, Message> {
        self.steps
            .get(self.current)
            .expect("There is always a step")
            .view(
                &self.hws,
                self.progress(),
                self.network,
                self.context.remote_backend.user_email(),
            )
    }
}

impl Installer<'_, Message> for LianaInstaller {
    fn new(
        destination_path: LianaDirectory,
        network: bitcoin::Network,
        remote_backend: Option<BackendClient>,
        user_flow: UserFlow,
    ) -> (Box<LianaInstaller>, Task<Message>) {
        let signer = Arc::new(Mutex::new(Signer::generate(network).unwrap()));
        let context = Context::new(
            network,
            destination_path.clone(),
            remote_backend.map(RemoteBackend::WithoutWallet).unwrap_or(
                if matches!(network, Network::Bitcoin | Network::Signet) {
                    RemoteBackend::Undefined
                } else {
                    // The step for choosing the backend will be skipped.
                    RemoteBackend::None
                },
            ),
        );
        let mut installer = LianaInstaller {
            network,
            datadir: destination_path.clone(),
            current: 0,
            hws: HardwareWallets::new(destination_path.clone(), network),
            steps: match user_flow {
                UserFlow::CreateWallet => vec![
                    ChooseDescriptorTemplate::default().into(),
                    DescriptorTemplateDescription::default().into(),
                    DefineDescriptor::new(network, signer.clone()).into(),
                    BackupMnemonic::new(signer.clone()).into(),
                    BackupDescriptor::default().into(),
                    RegisterDescriptor::new_create_wallet().into(),
                    ChooseBackend::new(network).into(),
                    RemoteBackendLogin::new(network, destination_path.network_directory(network))
                        .into(),
                    SelectBitcoindTypeStep::new().into(),
                    InternalBitcoindStep::new(&context.liana_directory).into(),
                    DefineNode::default().into(),
                    WalletAlias::default().into(),
                    Final::new().into(),
                ],
                UserFlow::ShareXpubs => vec![ShareXpubs::new(network, signer.clone()).into()],
                UserFlow::AddWallet => vec![
                    ChooseBackend::new(network).into(),
                    RemoteBackendLogin::new(network, destination_path.network_directory(network))
                        .into(),
                    ImportRemoteWallet::new(network, destination_path.clone()).into(),
                    ImportDescriptor::new(network, destination_path.clone()).into(),
                    RecoverMnemonic::default().into(),
                    RegisterDescriptor::new_import_wallet().into(),
                    SelectBitcoindTypeStep::new().into(),
                    InternalBitcoindStep::new(&context.liana_directory).into(),
                    DefineNode::default().into(),
                    WalletAlias::default().into(),
                    Final::new().into(),
                ],
            },
            context,
            signer,
        };
        // skip the step according to the current context.
        installer.skip_steps();

        let current_step = installer
            .steps
            .get_mut(installer.current)
            .expect("There is always a step");
        current_step.load_context(&installer.context);
        let command = current_step.load();
        (Box::new(installer), command)
    }
    fn update(&mut self, message: Message) -> Task<Message> {
        self.update_internal(message)
    }

    fn subscription(&self) -> Subscription<Message> {
        <LianaInstaller>::subscription(self)
    }

    fn view(&self) -> Element<'_, Message> {
        <LianaInstaller>::view(self)
    }

    fn stop(&mut self) {
        <LianaInstaller>::stop(self)
    }

    fn datadir(&self) -> &LianaDirectory {
        &self.datadir
    }

    fn network(&self) -> bitcoin::Network {
        self.network
    }

    fn exit_maybe(&mut self, msg: &Message) -> Option<NextState> {
        if let Message::Exit(settings, internal_bitcoind) = msg {
            let wallet_id = settings.wallet_id();
            if let Some(auth_cfg) = &settings.remote_backend_auth {
                Some(NextState::LoginLianaLite {
                    datadir: self.datadir.clone(),
                    network: self.network,
                    directory_wallet_id: wallet_id,
                    auth_cfg: auth_cfg.clone(),
                })
            } else {
                Some(NextState::Loader {
                    datadir: self.datadir.clone(),
                    network: self.network,
                    internal_bitcoind: internal_bitcoind.clone(),
                    backup: self.context.backup.take(),
                    wallet_origin: self.context.wallet_origin.take(),
                    wallet_settings: (**settings).clone(),
                })
            }
        } else if let Message::BackToLauncher(network) = msg {
            Some(NextState::Launcher {
                network: *network,
                datadir: self.datadir.clone(),
            })
        } else {
            None
        }
    }
}

pub fn daemon_check(cfg: lianad::config::Config) -> Result<(), Error> {
    // Start Daemon to check correctness of installation
    match lianad::DaemonHandle::start_default(cfg, false) {
        Ok(daemon) => daemon
            .stop()
            .map_err(|e| Error::Unexpected(t!("installer-stop-daemon-failed", error = e))),
        Err(e) => Err(Error::Unexpected(t!(
            "installer-start-daemon-failed",
            error = e
        ))),
    }
}

async fn with_wallet_id<F>(wallet_id: WalletId, res: F) -> (WalletId, Result<WalletSettings, Error>)
where
    F: std::future::Future<Output = Result<WalletSettings, Error>>,
{
    (wallet_id, res.await)
}

pub async fn install_local_wallet(
    ctx: Context,
    wallet_id: WalletId,
    signer: Arc<Mutex<Signer>>,
) -> Result<WalletSettings, Error> {
    let network_datadir = ctx
        .liana_directory
        .network_directory(ctx.bitcoin_config.network);
    network_datadir
        .init()
        .map_err(|e| Error::Unexpected(t!("installer-create-datadir-path-failed", error = e)))?;

    let descriptor = ctx
        .descriptor
        .as_ref()
        .expect("Context must have a descriptor at this point");

    let mut hardware_wallets: Vec<HardwareWalletConfig> = ctx
        .hws
        .iter()
        .filter_map(|(kind, fingerprint, token)| {
            token
                .as_ref()
                .map(|token| HardwareWalletConfig::new(kind, *fingerprint, token))
        })
        .collect();
    let mut airgapped_signers = ctx.airgapped_devices();
    if let Some(backup) = &ctx.backup {
        for account in &backup.accounts {
            for restored in backup.airgapped_devices(account) {
                save_device(&mut airgapped_signers, restored);
            }
            for restored in backup.hardware_wallets(account) {
                if !hardware_wallets.iter().any(|known| {
                    known.kind == restored.kind && known.fingerprint == restored.fingerprint
                }) {
                    hardware_wallets.push(restored);
                }
            }
        }
    }

    let preferences = ctx
        .backup
        .as_ref()
        .map(|backup| backup.preferences())
        .unwrap_or_default();
    let wallet_settings = WalletSettings {
        name: wallet_name(descriptor),
        alias: Some(ctx.wallet_alias.clone()),
        pinned_at: wallet_id.timestamp,
        descriptor_checksum: wallet_id.descriptor_checksum.clone(),
        keys: ctx.keys.values().cloned().collect(),
        hardware_wallets,
        remote_backend_auth: None,
        start_internal_bitcoind: Some(ctx.internal_bitcoind.is_some()),
        fiat_price: preferences.fiat_price,
        encrypted_backup_privacy_mode: preferences
            .encrypted_backup_privacy_mode
            .unwrap_or(ctx.encrypted_backup_privacy_mode),
        hide_buy_sell: false,
    };

    let cfg: lianad::config::Config = extract_daemon_config(&ctx, &wallet_settings)?;

    daemon_check(cfg.clone())?;

    info!("daemon checked");

    // Step needed because of ValueAfterTable error in the toml serialize implementation.
    let daemon_config = toml::Value::try_from(&cfg).map_err(|e| {
        Error::Unexpected(t!("installer-serialize-daemon-config-failed", error = e))
    })?;

    // create lianad configuration file
    create_and_write_file(
        &network_datadir
            .lianad_data_directory(&wallet_settings.wallet_id())
            .path()
            .join("daemon.toml"),
        daemon_config.to_string().as_bytes(),
    )?;

    info!("Daemon configuration file created");

    if cfg
        .main_descriptor
        .to_string()
        .contains(&signer.lock().unwrap().fingerprint().to_string())
    {
        signer
            .lock()
            .unwrap()
            .store(
                &ctx.liana_directory,
                cfg.bitcoin_config.network,
                &wallet_id.descriptor_checksum,
                wallet_id
                    .timestamp
                    .expect("Every new wallet have now a timestamp"),
            )
            .map_err(|e| Error::Unexpected(t!("installer-store-mnemonic-failed", error = e)))?;

        info!("Hot signer mnemonic stored");
    }

    if let Some(signer) = &ctx.recovered_signer {
        signer
            .store(
                &ctx.liana_directory,
                cfg.bitcoin_config.network,
                &wallet_id.descriptor_checksum,
                wallet_id
                    .timestamp
                    .expect("Every new wallet have now a timestamp"),
            )
            .map_err(|e| Error::Unexpected(t!("installer-store-mnemonic-failed", error = e)))?;

        info!("Recovered signer mnemonic stored");
    }

    // create liana GUI configuration file
    let gui_config_path = network_datadir
        .path()
        .join(gui_config::DEFAULT_FILE_NAME)
        .to_path_buf();
    if !gui_config_path.exists() {
        create_and_write_file(
            &gui_config_path,
            toml::to_string(&gui_config::Config::new(
                // Installer started a bitcoind, it is expected that gui will start it on startup
                ctx.internal_bitcoind.is_some(),
            ))
            .map_err(|e| Error::Unexpected(t!("installer-serialize-gui-config-failed", error = e)))?
            .as_bytes(),
        )?;
        info!("Gui configuration file created");
    }

    // create liana GUI settings file
    update_settings_file(&network_datadir, |mut settings: LianaSettings| {
        settings.wallets.push(wallet_settings.clone());
        for device in airgapped_signers {
            save_seen_device(&mut settings.devices, device);
        }
        settings
    })
    .await
    .map_err(|e| Error::Unexpected(e.to_string()))?;

    info!("Settings file created");

    Ok(wallet_settings)
}

pub async fn create_remote_wallet(
    ctx: Context,
    wallet_id: WalletId,
    signer: Arc<Mutex<Signer>>,
    remote_backend: BackendClient,
) -> Result<WalletSettings, Error> {
    let network_datadir = ctx.liana_directory.network_directory(ctx.network);
    network_datadir
        .init()
        .map_err(|e| Error::Unexpected(t!("installer-create-datadir-path-failed", error = e)))?;

    let descriptor = ctx
        .descriptor
        .as_ref()
        .expect("There must be a descriptor at this point");

    if descriptor
        .to_string()
        .contains(&signer.lock().unwrap().fingerprint().to_string())
    {
        signer
            .lock()
            .unwrap()
            .store(
                &ctx.liana_directory,
                ctx.network,
                &wallet_id.descriptor_checksum,
                wallet_id
                    .timestamp
                    .expect("Every new wallet have now a timestamp"),
            )
            .map_err(|e| Error::Unexpected(t!("installer-store-mnemonic-failed", error = e)))?;

        info!("Hot signer mnemonic stored");
    }

    if let Some(signer) = &ctx.recovered_signer {
        signer
            .store(
                &ctx.liana_directory,
                ctx.network,
                &wallet_id.descriptor_checksum,
                wallet_id
                    .timestamp
                    .expect("Every new wallet have now a timestamp"),
            )
            .map_err(|e| Error::Unexpected(t!("installer-store-mnemonic-failed", error = e)))?;

        info!("Recovered signer mnemonic stored");
    }

    // create liana GUI configuration file
    let gui_config_path = network_datadir
        .path()
        .join(gui_config::DEFAULT_FILE_NAME)
        .to_path_buf();
    if !gui_config_path.exists() {
        create_and_write_file(
            &gui_config_path,
            toml::to_string(&gui_config::Config::new(false))
                .map_err(|e| {
                    Error::Unexpected(t!("installer-serialize-gui-config-failed", error = e))
                })?
                .as_bytes(),
        )?;
        info!("Gui configuration file created");
    }

    let pks: Vec<_> = ctx
        .provider_keys
        .iter()
        .map(|(fingerprint, pk)| ProviderKey {
            fingerprint: fingerprint.to_string(),
            uuid: pk.uuid.clone(),
            token: pk.token.clone(),
            provider: Provider {
                uuid: pk.provider.uuid.clone(),
                name: pk.provider.name.clone(),
            },
        })
        .collect();
    let wallet = remote_backend
        .create_wallet(&wallet_name(descriptor), descriptor, &pks)
        .await
        .map_err(|e| Error::Unexpected(e.to_string()))?;

    let hws: Vec<HardwareWalletConfig> = ctx
        .hws
        .iter()
        .filter_map(|(kind, fingerprint, token)| {
            token
                .as_ref()
                .map(|token| HardwareWalletConfig::new(kind, *fingerprint, token))
        })
        .collect();
    let descriptor_str = descriptor.to_string();
    let aliases = ctx
        .keys
        .values()
        .filter_map(|k| {
            if descriptor_str.contains(&k.master_fingerprint.to_string()) {
                Some((k.master_fingerprint, k.name.to_string()))
            } else {
                None
            }
        })
        .collect();
    remote_backend
        .update_wallet_metadata(&wallet.id, Some(ctx.wallet_alias.clone()), &aliases, &hws)
        .await
        .map_err(|e| Error::Unexpected(e.to_string()))?;

    let remote_backend = remote_backend.connect_wallet(wallet).0;

    // create liana GUI settings file
    // if the wallet is using the remote backend, then the hardware wallet settings and
    // keys will be stored on the remote backend side and not in the settings file.
    let wallet_settings = WalletSettings {
        name: wallet_name(descriptor),
        alias: Some(ctx.wallet_alias.clone()),
        descriptor_checksum: wallet_id.descriptor_checksum,
        pinned_at: wallet_id.timestamp,
        keys: Vec::new(),
        hardware_wallets: Vec::new(),
        remote_backend_auth: Some(AuthConfig::new(
            remote_backend.user_id().to_string(),
            remote_backend.user_email().to_string(),
            remote_backend.wallet_id(),
        )),
        start_internal_bitcoind: None,
        fiat_price: None,
        encrypted_backup_privacy_mode: ctx.encrypted_backup_privacy_mode,
        hide_buy_sell: false,
    };
    update_settings_file(&network_datadir, |mut settings: LianaSettings| {
        settings.wallets.push(wallet_settings.clone());
        settings
    })
    .await
    .map_err(|e| Error::Unexpected(e.to_string()))?;

    info!("Settings file created");

    store_remote_devices(&remote_backend, ctx.airgapped_devices()).await;

    let backend = remote_backend.inner_client();
    if let Err(e) = update_connect_cache(
        &network_datadir,
        backend.auth.read().await.deref(),
        backend.auth_client(),
        false,
        Some(remote_backend.user_id()),
    )
    .await
    {
        // this error is not critical, the liana-connect backend stored the wallet
        // and user can reauthenticate.
        tracing::error!("Failed to update Liana-Connect cache: {}", e);
    } else {
        info!("Liana-Connect cache updated");
    };

    Ok(wallet_settings)
}

pub async fn import_remote_wallet(
    ctx: Context,
    wallet_id: WalletId,
    backend: BackendWalletClient,
) -> Result<WalletSettings, Error> {
    tracing::info!("Importing wallet from remote backend");

    if let Some(signer) = &ctx.recovered_signer {
        signer
            .store(
                &ctx.liana_directory,
                ctx.network,
                &wallet_id.descriptor_checksum,
                wallet_id
                    .timestamp
                    .expect("Every new wallet have now a timestamp"),
            )
            .map_err(|e| Error::Unexpected(t!("installer-store-mnemonic-failed", error = e)))?;

        info!("Recovered signer mnemonic stored");
    }

    let network_datadir = ctx.liana_directory.network_directory(ctx.network);
    network_datadir
        .init()
        .map_err(|e| Error::Unexpected(t!("installer-create-datadir-path-failed", error = e)))?;

    backend
        .update_wallet_metadata(Some(ctx.wallet_alias.clone()), &HashMap::new(), &[])
        .await?;

    // create liana GUI settings file
    // if the wallet is using the remote backend, then the hardware wallet settings and
    // keys will be stored on the remote backend side and not in the settings file.
    let wallet_settings = WalletSettings {
        name: wallet_name(
            ctx.descriptor
                .as_ref()
                .expect("Context must have a descriptor at this point"),
        ),
        alias: Some(ctx.wallet_alias.clone()),
        descriptor_checksum: wallet_id.descriptor_checksum,
        pinned_at: wallet_id.timestamp,
        keys: Vec::new(),
        hardware_wallets: Vec::new(),
        remote_backend_auth: Some(AuthConfig::new(
            backend.user_id().to_string(),
            backend.user_email().to_string(),
            backend.wallet_id(),
        )),
        start_internal_bitcoind: None,
        fiat_price: None,
        encrypted_backup_privacy_mode: ctx.encrypted_backup_privacy_mode,
        hide_buy_sell: false,
    };
    update_settings_file(&network_datadir, |mut settings: LianaSettings| {
        settings.wallets.push(wallet_settings.clone());
        settings
    })
    .await
    .map_err(|e| Error::Unexpected(e.to_string()))?;

    info!("Settings file created");

    store_remote_devices(&backend, ctx.airgapped_devices()).await;

    // create liana GUI configuration file
    let gui_config_path = network_datadir
        .path()
        .join(gui_config::DEFAULT_FILE_NAME)
        .to_path_buf();
    if !gui_config_path.exists() {
        create_and_write_file(
            &gui_config_path,
            toml::to_string(&gui_config::Config::new(false))
                .map_err(|e| {
                    Error::Unexpected(t!("installer-serialize-gui-config-failed", error = e))
                })?
                .as_bytes(),
        )?;
        info!("Gui configuration file created");
    }

    let backend = backend.inner_client();
    if let Err(e) = update_connect_cache(
        &network_datadir,
        backend.auth.read().await.deref(),
        backend.auth_client(),
        false,
        Some(backend.user_id()),
    )
    .await
    {
        // this error is not critical, the liana-connect backend stored the wallet
        // and user can reauthenticate.
        tracing::error!("Failed to update Liana-Connect cache: {}", e);
    } else {
        info!("Liana-Connect cache updated");
    };

    Ok(wallet_settings)
}

async fn store_remote_devices(daemon: &(dyn Daemon + Sync + Send), devices: Vec<Device>) {
    if devices.is_empty() {
        return;
    }
    if let Err(e) = update_remote_settings::<LianaSettings, _>(daemon, |mut settings| {
        for device in devices {
            save_seen_device(&mut settings.devices, device);
        }
        settings
    })
    .await
    {
        error!("Failed to store signing devices on remote backend: {e}");
    }
}

pub fn create_and_write_file(path: &Path, data: &[u8]) -> Result<(), Error> {
    let mut file =
        std::fs::File::create(path).map_err(|e| Error::CannotCreateFile(e.to_string()))?;
    file.write_all(data)
        .map_err(|e| Error::CannotWriteToFile(e.to_string()))?;
    Ok(())
}

pub fn extract_daemon_config(ctx: &Context, settings: &WalletSettings) -> Result<Config, Error> {
    let data_directory = ctx
        .liana_directory
        .network_directory(ctx.bitcoin_config.network)
        .lianad_data_directory(&settings.wallet_id());
    data_directory
        .init()
        .map_err(|e| Error::CannotCreateDatadir(e.to_string()))?;

    let data_directory = data_directory
        .path()
        .to_path_buf()
        .canonicalize()
        .map_err(|e| Error::Unexpected(t!("installer-canonicalize-datadir-failed", error = e)))?;
    let bitcoin_backend = if let Some(BitcoinBackend::Bitcoind(BitcoindConfig {
        rpc_auth: BitcoindRpcAuth::CookieFile(cookie_path),
        addr,
    })) = &ctx.bitcoin_backend
    {
        // The cookie path must exist for this canonicalization to succeed, which means bitcoind must be running.
        // We already checked in the installer that bitcoind is running.
        let cookie_path = cookie_path.canonicalize().map_err(|e| {
            Error::Unexpected(t!("installer-canonicalize-cookie-failed", error = e))
        })?;
        Some(BitcoinBackend::Bitcoind(BitcoindConfig {
            rpc_auth: BitcoindRpcAuth::CookieFile(cookie_path),
            addr: *addr,
        }))
    } else {
        ctx.bitcoin_backend.clone()
    };
    Ok(Config::new(
        ctx.bitcoin_config.clone(),
        bitcoin_backend,
        log::LevelFilter::Info,
        ctx.descriptor
            .clone()
            .expect("Context must have a descriptor at this point"),
        lianad::datadir::DataDirectory::new(data_directory),
    ))
}

#[derive(Debug, Clone)]
pub enum Error {
    Auth(AuthError),
    // DaemonError does not implement Clone.
    // TODO: maybe Arc is overkill
    Backend(Arc<DaemonError>),
    Services(liana_connect::keys::Error),
    Settings(SettingsError),
    Bitcoind(String),
    Electrum(String),
    CannotCreateDatadir(String),
    CannotCreateFile(String),
    CannotWriteToFile(String),
    CannotGetAvailablePort(String),
    Unexpected(String),
    HardwareWallet(async_hwi::Error),
    Airgap(airgap::error::Error),
    Backup(bip138::Error),
}

impl From<jsonrpc::simple_http::Error> for Error {
    fn from(error: jsonrpc::simple_http::Error) -> Self {
        Error::Bitcoind(error.to_string())
    }
}

impl From<jsonrpc::Error> for Error {
    fn from(error: jsonrpc::Error) -> Self {
        Error::Bitcoind(error.to_string())
    }
}

impl From<async_hwi::Error> for Error {
    fn from(error: async_hwi::Error) -> Self {
        Error::HardwareWallet(error)
    }
}

impl From<airgap::error::Error> for Error {
    fn from(error: airgap::error::Error) -> Self {
        Error::Airgap(error)
    }
}

impl From<DaemonError> for Error {
    fn from(value: DaemonError) -> Self {
        Self::Backend(Arc::new(value))
    }
}

impl From<AuthError> for Error {
    fn from(value: AuthError) -> Self {
        Self::Auth(value)
    }
}

impl From<SettingsError> for Error {
    fn from(value: SettingsError) -> Self {
        Self::Settings(value)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Auth(e) => write!(f, "Authentication error: {e}"),
            Self::Backend(e) => write!(f, "Remote backend error: {e}"),
            Self::Services(e) => write!(f, "Services error: {e}"),
            Self::Settings(e) => write!(f, "Settings file error: {e}"),
            Self::Bitcoind(e) => write!(f, "Failed to ping bitcoind: {e}"),
            Self::Electrum(e) => write!(f, "Failed to ping Electrum: {e}"),
            Self::CannotCreateDatadir(e) => write!(f, "Failed to create datadir: {e}"),
            Self::CannotGetAvailablePort(e) => write!(f, "Failed to get available port: {e}"),
            Self::CannotWriteToFile(e) => write!(f, "Failed to write to file: {e}"),
            Self::CannotCreateFile(e) => write!(f, "Failed to create file: {e}"),
            Self::Unexpected(e) => write!(f, "Unexpected: {e}"),
            Self::HardwareWallet(e) => write!(f, "Hardware Wallet: {e}"),
            Self::Airgap(e) => write!(f, "Signing device: {e}"),
            Self::Backup(e) => write!(f, "Backup: {e:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use async_hwi::DeviceKind;
    use iced::futures::StreamExt;
    use iced_runtime::task::into_stream;
    use liana::{
        miniscript::bitcoin::{bip32::Fingerprint, Network},
        temp_dir::TempDir,
    };

    use crate::{
        app::settings::{LianaSettings, SETTINGS_FILE_NAME},
        device::Device,
        dir::LianaDirectory,
        installer::{Installer, LianaInstaller, UserFlow},
    };

    #[tokio::test]
    async fn the_installer_records_the_seen_devices_in_an_existing_settings_file() {
        let tmp_dir = TempDir::new();
        let data_dir = LianaDirectory::new(tmp_dir.path().to_path_buf());
        let network_dir = data_dir.network_directory(Network::Signet);
        network_dir.init().unwrap();
        let (installer, _) =
            LianaInstaller::new(data_dir, Network::Signet, None, UserFlow::ShareXpubs);
        let ledger = Device::from_usb(
            DeviceKind::Ledger,
            Fingerprint::from_str("daba2d5f").unwrap(),
            None,
        );
        let settings_file = network_dir.path().join(SETTINGS_FILE_NAME);

        let record = |devices: Vec<Device>| async {
            if let Some(mut stream) = into_stream(installer.record_devices(devices)) {
                while stream.next().await.is_some() {}
            }
        };

        record(vec![ledger.clone()]).await;
        assert!(!settings_file.exists());

        std::fs::write(
            &settings_file,
            serde_json::to_vec(&LianaSettings::default()).unwrap(),
        )
        .unwrap();
        record(vec![ledger.clone()]).await;
        let settings = LianaSettings::from_file(&network_dir).unwrap();
        assert_eq!(settings.devices, vec![ledger.clone()]);

        record(vec![ledger.clone()]).await;
        let settings = LianaSettings::from_file(&network_dir).unwrap();
        assert_eq!(settings.devices, vec![ledger]);
    }
}
