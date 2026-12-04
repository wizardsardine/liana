use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bip377::ll::response::Capabilities;

use crate::{
    airgap::{self, device::Registration},
    app::{cache::FiatPrice, settings},
    daemon::DaemonBackend,
    device::{save_seen_device, Airgapped, Device},
    dir::LianaDirectory,
    hw::HardwareWalletConfig,
    node::NodeType,
    signer::Signer,
};

use liana::{
    descriptors::LianaDescriptor,
    miniscript::bitcoin::{
        self,
        bip32::{ChildNumber, Fingerprint},
        secp256k1, Address,
    },
    signer::HotSigner,
};

use super::settings::{fiat, WalletId, WalletSettings};

const DEFAULT_WALLET_NAME: &str = "Liana";

pub fn wallet_name(main_descriptor: &LianaDescriptor) -> String {
    let checksum = main_descriptor.checksum();
    format!(
        "{}{}{}",
        DEFAULT_WALLET_NAME,
        if checksum.is_empty() { "" } else { "-" },
        checksum
    )
}

#[derive(Debug, Clone)]
pub struct Wallet {
    pub name: String,
    pub alias: Option<String>,
    pub main_descriptor: LianaDescriptor,
    pub descriptor_checksum: String,
    pub pinned_at: Option<i64>,
    // TODO: We could replace these two fields with `keys: HashMap<Fingerprint, settings::KeySetting>`.
    pub keys_aliases: HashMap<Fingerprint, String>,
    pub provider_keys: HashSet<Fingerprint>,
    pub hardware_wallets: Vec<HardwareWalletConfig>,
    pub devices: Vec<Device>,
    pub signer: Option<Arc<Signer>>,
    pub fiat_price_setting: Option<fiat::PriceSetting>,
    pub encrypted_backup_privacy_mode: bool,
    pub hide_buy_sell: bool,
    pub remote_backend_auth: Option<settings::AuthConfig>,
}

impl Wallet {
    pub fn new(main_descriptor: LianaDescriptor) -> Self {
        Self {
            name: wallet_name(&main_descriptor),
            alias: None,
            descriptor_checksum: main_descriptor.checksum(),
            pinned_at: None,
            main_descriptor,
            keys_aliases: HashMap::new(),
            provider_keys: HashSet::new(),
            hardware_wallets: Vec::new(),
            devices: Vec::new(),
            signer: None,
            fiat_price_setting: None,
            encrypted_backup_privacy_mode: false,
            hide_buy_sell: false,
            remote_backend_auth: None,
        }
    }

    pub fn with_name(mut self, name: String) -> Self {
        self.name = name;
        self
    }

    pub fn with_alias(mut self, alias: Option<String>) -> Self {
        self.alias = alias;
        self
    }

    // To match with WalletSettings.wallet_id
    pub fn id(&self) -> WalletId {
        WalletId::new(self.descriptor_checksum.clone(), self.pinned_at)
    }

    pub fn with_pinned_at(mut self, pinned_at: Option<i64>) -> Self {
        self.pinned_at = pinned_at;
        self
    }

    pub fn with_key_aliases(mut self, aliases: HashMap<Fingerprint, String>) -> Self {
        self.keys_aliases = aliases;
        self
    }

    pub fn with_provider_keys(mut self, provider_keys: HashSet<Fingerprint>) -> Self {
        self.provider_keys = provider_keys;
        self
    }

    pub fn with_hardware_wallets(mut self, hardware_wallets: Vec<HardwareWalletConfig>) -> Self {
        self.hardware_wallets = hardware_wallets;
        self
    }

    pub fn with_devices(mut self, devices: &[Device]) -> Self {
        let keys = self.descriptor_keys();
        self.devices = devices
            .iter()
            .filter(|device| keys.contains(&device.fingerprint))
            .cloned()
            .collect();
        self
    }

    pub fn with_signer(mut self, signer: Signer) -> Self {
        self.signer = Some(Arc::new(signer));
        self
    }

    pub fn with_privacy_mode(mut self, privacy_mode: bool) -> Self {
        self.encrypted_backup_privacy_mode = privacy_mode;
        self
    }

    pub fn with_hide_buy_sell(mut self, hide_buy_sell: bool) -> Self {
        self.hide_buy_sell = hide_buy_sell;
        self
    }

    pub fn with_fiat_price_setting(
        mut self,
        fiat_price_setting: Option<fiat::PriceSetting>,
    ) -> Self {
        self.fiat_price_setting = fiat_price_setting;
        self
    }

    pub fn with_remote_backend_auth(mut self, auth_cfg: settings::AuthConfig) -> Self {
        self.remote_backend_auth = Some(auth_cfg);
        self
    }

    pub fn for_airgapped_signer(&self, airgapped: &Airgapped) -> airgap::device::RequestBuilder {
        airgap::device::RequestBuilder {
            alias: self.descriptor_alias().to_owned(),
            descriptor: self.main_descriptor.clone(),
            registration: airgapped
                .registration(&self.descriptor_checksum)
                .cloned()
                .unwrap_or_default(),
            capabilities: airgapped.capabilities,
        }
    }

    pub fn for_any_airgapped_signer(&self) -> airgap::device::RequestBuilder {
        airgap::device::RequestBuilder {
            alias: self.descriptor_alias().to_owned(),
            descriptor: self.main_descriptor.clone(),
            registration: Registration::default(),
            capabilities: Capabilities(Capabilities::BIP380_DESCRIPTORS),
        }
    }

    pub fn descriptor_alias(&self) -> &str {
        &self.name
    }

    /// Records the devices just seen that hold a key of the wallet, returns whether it changed.
    pub fn record_seen_devices(&mut self, seen: &[Device]) -> bool {
        let keys = self.descriptor_keys();
        let mut changed = false;
        for device in seen
            .iter()
            .filter(|device| keys.contains(&device.fingerprint))
        {
            changed |= save_seen_device(&mut self.devices, device.clone());
        }
        changed
    }

    pub fn airgapped_signer(&self, fingerprint: Fingerprint) -> Option<&Airgapped> {
        self.devices
            .iter()
            .find(|device| device.fingerprint == fingerprint)
            .and_then(|device| device.airgapped())
    }

    pub fn descriptor_keys(&self) -> HashSet<Fingerprint> {
        let info = self.main_descriptor.policy();
        let mut descriptor_keys = HashSet::new();
        for (fingerprint, _) in info.primary_path().thresh_origins().1.iter() {
            descriptor_keys.insert(*fingerprint);
        }
        for path in info.recovery_paths().values() {
            for (fingerprint, _) in path.thresh_origins().1.iter() {
                descriptor_keys.insert(*fingerprint);
            }
        }
        descriptor_keys
    }

    /// Whether `address` is the receive address of the descriptor at `index`.
    pub fn is_receive_address(
        &self,
        address: &Address,
        index: ChildNumber,
        network: bitcoin::Network,
    ) -> bool {
        if index.is_hardened() {
            return false;
        }
        let secp = secp256k1::Secp256k1::verification_only();
        self.main_descriptor
            .receive_descriptor()
            .derive(index, &secp)
            .address(network)
            == *address
    }

    pub fn load_from_settings(self, wallet_settings: WalletSettings) -> Result<Self, WalletError> {
        if wallet_settings.descriptor_checksum != self.descriptor_checksum {
            Err(WalletError::WrongWalletLoaded)
        } else {
            Ok(self
                .with_key_aliases(wallet_settings.keys_aliases())
                .with_provider_keys(wallet_settings.provider_keys())
                .with_alias(wallet_settings.alias)
                .with_name(wallet_settings.name)
                .with_pinned_at(wallet_settings.pinned_at)
                .with_hardware_wallets(wallet_settings.hardware_wallets)
                .with_fiat_price_setting(wallet_settings.fiat_price)
                .with_privacy_mode(wallet_settings.encrypted_backup_privacy_mode)
                .with_hide_buy_sell(wallet_settings.hide_buy_sell))
        }
    }

    pub fn load_hotsigners(
        self,
        datadir_path: &LianaDirectory,
        network: bitcoin::Network,
    ) -> Result<Self, WalletError> {
        let hot_signers = match HotSigner::from_datadir(datadir_path.path(), network) {
            Ok(signers) => signers,
            Err(e) => match e {
                liana::signer::SignerError::MnemonicStorage(e) => {
                    if e.kind() == std::io::ErrorKind::NotFound {
                        Vec::new()
                    } else {
                        return Err(WalletError::HotSigner(e.to_string()));
                    }
                }
                _ => return Err(WalletError::HotSigner(e.to_string())),
            },
        };

        let curve = bitcoin::secp256k1::Secp256k1::signing_only();
        let keys = self.descriptor_keys();
        if let Some(hot_signer) = hot_signers
            .into_iter()
            .find(|s| keys.contains(&s.fingerprint(&curve)))
        {
            Ok(self.with_signer(Signer::new(hot_signer)))
        } else {
            Ok(self)
        }
    }

    pub fn keys(&self) -> HashMap<Fingerprint, settings::KeySetting> {
        let mut map = HashMap::new();
        self.keys_aliases.iter().for_each(|(fg, alias)| {
            map.insert(
                *fg,
                settings::KeySetting {
                    name: alias.clone(),
                    master_fingerprint: *fg,
                    provider_key: self.provider_keys.contains(fg),
                },
            );
        });

        map
    }

    pub fn apply(&mut self, change: WalletChange) {
        match change {
            WalletChange::Aliases { wallet, keys } => {
                if wallet.is_some() {
                    self.alias = wallet;
                }
                self.keys_aliases = keys;
            }
            WalletChange::PrivacyMode(privacy_mode) => {
                self.encrypted_backup_privacy_mode = privacy_mode
            }
            WalletChange::HideBuySell(hide) => self.hide_buy_sell = hide,
            WalletChange::FiatPriceSetting(setting) => self.fiat_price_setting = Some(setting),
            WalletChange::HardwareWalletRegistered(Some(hw_cfg)) => {
                match self
                    .hardware_wallets
                    .iter_mut()
                    .find(|cfg| cfg.kind == hw_cfg.kind && cfg.fingerprint == hw_cfg.fingerprint)
                {
                    Some(cfg) => *cfg = hw_cfg,
                    None => self.hardware_wallets.push(hw_cfg),
                }
            }
            WalletChange::HardwareWalletRegistered(None) => {}
            WalletChange::DeviceSaved(device) => {
                save_seen_device(&mut self.devices, device);
            }
            WalletChange::DeviceRemoved(fingerprint) => self
                .devices
                .retain(|device| device.fingerprint != fingerprint),
            WalletChange::DeviceRegistered(fingerprint, registration) => {
                if let Some(airgapped) = self
                    .devices
                    .iter_mut()
                    .find(|device| device.fingerprint == fingerprint)
                    .and_then(|device| device.airgapped_mut())
                {
                    airgapped.record(registration);
                }
            }
        }
    }

    /// Whether the wallet's fiat price setting is enabled and matches
    /// the given fiat price's source and currency.
    pub fn fiat_price_is_relevant(&self, fiat_price: &FiatPrice) -> bool {
        self.fiat_price_setting.as_ref().is_some_and(|sett| {
            sett.is_enabled
                && sett.source == fiat_price.source()
                && sett.currency == fiat_price.currency()
        })
    }
}

/// A change a wallet task saved, applied to the current wallet once the task returns.
#[derive(Debug, Clone)]
pub enum WalletChange {
    /// The keys aliases, and the wallet alias when it changed.
    Aliases {
        wallet: Option<String>,
        keys: HashMap<Fingerprint, String>,
    },
    PrivacyMode(bool),
    HideBuySell(bool),
    FiatPriceSetting(fiat::PriceSetting),
    /// A USB device registered the wallet, with its config when it returned a token.
    HardwareWalletRegistered(Option<HardwareWalletConfig>),
    DeviceSaved(Device),
    DeviceRemoved(Fingerprint),
    DeviceRegistered(Fingerprint, Registration),
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum WalletError {
    WrongWalletLoaded,
    Settings(settings::SettingsError),
    HotSigner(String),
}

impl std::fmt::Display for WalletError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::WrongWalletLoaded => write!(f, "Wrong wallet was loaded"),
            Self::Settings(e) => write!(f, "Failed to load settings: {e}"),
            Self::HotSigner(e) => write!(f, "Failed to load hot signer: {e}"),
        }
    }
}

impl From<settings::SettingsError> for WalletError {
    fn from(error: settings::SettingsError) -> Self {
        WalletError::Settings(error)
    }
}

/// The sync status of a wallet with respect to the blockchain.
#[derive(Debug, Clone, PartialEq)]
pub enum SyncStatus {
    /// Wallet and blockchain are fully synced.
    Synced,
    /// Wallet is performing a full scan of the blockchain.
    WalletFullScan,
    /// Wallet is syncing with latest transactions.
    LatestWalletSync,
    /// Blockchain is syncing with given progress between 0.0 and 1.0.
    BlockchainSync(f64),
}

impl SyncStatus {
    pub fn is_synced(&self) -> bool {
        self == &SyncStatus::Synced
    }

    /// Whether the wallet itself, and not the blockchain, is syncing.
    pub fn wallet_is_syncing(&self) -> bool {
        self == &SyncStatus::WalletFullScan || self == &SyncStatus::LatestWalletSync
    }
}

/// Get the [`SyncStatus`].
///
/// The `last_poll_at_startup` is the timestamp of the last poll
/// of the blockchain when the application was first loaded, while
/// `last_poll` refers to the most recent poll.
///
/// `sync_progress` is the blockchain synchronization progress as
/// a number between `0.0` and `1.0`.
pub fn sync_status(
    daemon_backend: DaemonBackend,
    blockheight: i32,
    sync_progress: f64,
    last_poll: Option<u32>,
    last_poll_at_startup: Option<u32>,
) -> SyncStatus {
    if sync_progress < 1.0 {
        return SyncStatus::BlockchainSync(sync_progress);
    } else if blockheight <= 0 {
        // If blockheight <= 0, then this is a newly created wallet.
        // If user imported descriptor and is using a local bitcoind, a rescan
        // will need to be performed in order to see past transactions and so the
        // syncing status could be misleading as it could suggest the rescan is
        // being performed.
        // For external daemon or if we otherwise don't know the node type,
        // treat it the same as bitcoind to be sure we don't mislead the user.
        if daemon_backend == DaemonBackend::RemoteBackend
            || daemon_backend == DaemonBackend::EmbeddedLianad(Some(NodeType::Electrum))
        {
            return SyncStatus::WalletFullScan;
        }
    }
    // For an existing wallet with any local node type, if the first poll has
    // not completed, then the wallet has not yet caught up with the tip.
    // An existing wallet with remote backend remains synced so we can ignore it.
    // If external daemon, we cannot be sure it will return last poll as it
    // depends on the version, so assume it won't unless the last poll at
    // startup is set.
    // TODO: should we check the daemon version at GUI startup?
    else if last_poll <= last_poll_at_startup
        && (daemon_backend.is_embedded()
            || (daemon_backend == DaemonBackend::ExternalLianad && last_poll_at_startup.is_some()))
    {
        return SyncStatus::LatestWalletSync;
    }
    SyncStatus::Synced
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use async_hwi::DeviceKind;
    use bip377::{ll::response::Capabilities, request};
    use liana::{
        descriptors::LianaDescriptor,
        miniscript::bitcoin::{
            base64::{prelude::BASE64_STANDARD, Engine},
            bip32::{ChildNumber, Fingerprint},
            psbt::Psbt,
            secp256k1::Secp256k1,
            Network,
        },
    };

    use crate::{
        airgap::device::Registration,
        app::wallet::Wallet,
        device::{Airgapped, Device, DeviceType},
    };

    const DESCRIPTOR: &str = include_str!("../../test_assets/airgap/multisig-testnet.descriptor");

    fn wallet() -> Wallet {
        Wallet::new(LianaDescriptor::from_str(DESCRIPTOR.trim()).unwrap())
    }

    fn signer() -> Device {
        Device {
            fingerprint: Fingerprint::from_str("9f141cf0").unwrap(),
            alias: Some("Cold signer".to_owned()),
            vendor: "Test".to_owned(),
            model: "test signer".to_owned(),
            version: "1.0.0".to_owned(),
            device_type: DeviceType::Airgapped(Airgapped {
                capabilities: Capabilities(1),
                registrations: Vec::new(),
            }),
        }
    }

    fn airgapped(device: &Device) -> &Airgapped {
        device.airgapped().unwrap()
    }

    #[test]
    fn airgapped_signer_gets_the_usb_descriptor_alias() {
        let wallet = wallet();
        assert_eq!(wallet.descriptor_alias(), "Liana-u768v50p");
        assert_eq!(
            wallet.for_airgapped_signer(airgapped(&signer())).alias,
            wallet.descriptor_alias()
        );
    }

    #[test]
    fn a_wallet_keeps_its_own_devices_with_its_registration() {
        let wallet = wallet();
        let mut ours = signer();
        let qr = ours.airgapped_mut().unwrap();
        qr.record(Registration {
            descriptor_checksum: Some("another".to_owned()),
            stored: Some(true),
            proof: None,
        });
        qr.record(Registration {
            descriptor_checksum: Some(wallet.descriptor_checksum.clone()),
            stored: Some(false),
            proof: Some(vec![7; 32]),
        });
        let mut other = signer();
        other.fingerprint = Fingerprint::from_str("00000001").unwrap();

        let wallet = wallet.with_devices(&[ours, other]);
        assert_eq!(wallet.devices.len(), 1);
        let request = wallet.for_airgapped_signer(airgapped(&wallet.devices[0]));
        assert!(request
            .registration
            .is_for_descriptor(&wallet.descriptor_checksum));
        assert_eq!(request.registration.proof, Some(vec![7; 32]));
    }

    #[test]
    fn a_wallet_records_the_seen_devices_holding_its_keys() {
        let mut wallet = wallet().with_devices(&[signer()]);
        let ledger = Device::from_usb(
            DeviceKind::Ledger,
            Fingerprint::from_str("daba2d5f").unwrap(),
            None,
        );
        let stranger = Device::from_usb(
            DeviceKind::Ledger,
            Fingerprint::from_str("00000001").unwrap(),
            None,
        );

        assert!(wallet.record_seen_devices(&[ledger.clone(), stranger.clone()]));
        assert_eq!(wallet.devices, vec![signer(), ledger.clone()]);
        assert!(!wallet.record_seen_devices(&[ledger, stranger]));
        assert_eq!(wallet.devices.len(), 2);
    }

    #[test]
    fn a_device_not_saved_gets_the_descriptor_and_no_proof() {
        let wallet = wallet();
        let request = wallet.for_any_airgapped_signer();
        assert_eq!(request.alias, wallet.descriptor_alias());
        let descriptor = wallet.main_descriptor.descriptor();

        let psbt = Psbt::deserialize(
            &BASE64_STANDARD
                .decode(include_str!("../../test_assets/airgap/unsigned.psbt.base64").trim())
                .unwrap(),
        )
        .unwrap();
        let request::Body::Sign(sign) = request.sign(&psbt).unwrap() else {
            panic!("not a sign request");
        };
        assert!(matches!(
            &sign.descriptors[0].descriptor,
            Some(request::DescriptorBody::Bip380(d)) if d == descriptor
        ));
        assert_eq!(sign.descriptors[0].proof, None);

        let address = wallet
            .main_descriptor
            .receive_descriptor()
            .derive(
                ChildNumber::Normal { index: 3 },
                &Secp256k1::verification_only(),
            )
            .address(Network::Testnet);
        let request::Body::VerifyAddress(verify) = request
            .verify_address(&address, ChildNumber::Normal { index: 3 })
            .unwrap()
        else {
            panic!("not a verify address request");
        };
        assert!(matches!(
            &verify.descriptor,
            Some(request::DescriptorBody::Bip380(d)) if d == descriptor
        ));
        assert_eq!(verify.proof, None);
    }

    #[test]
    fn a_renamed_wallet_keeps_one_alias_for_both() {
        let wallet = wallet().with_name("Named by the backend".to_owned());
        assert_eq!(wallet.descriptor_alias(), "Named by the backend");
        assert_eq!(
            wallet.for_airgapped_signer(airgapped(&signer())).alias,
            wallet.descriptor_alias()
        );
    }
}
