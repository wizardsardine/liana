use std::{
    collections::HashMap,
    str::FromStr,
    sync::{Arc, Mutex},
};

use async_hwi::{DeviceKind, Version};
use iced::{
    alignment::{Horizontal, Vertical},
    clipboard,
    widget::{column, container, row, Column, Row, Space},
    Alignment, Length, Subscription, Task,
};
use liana::miniscript::{
    bitcoin::{
        bip32::{ChildNumber, DerivationPath, Fingerprint, Xpub},
        Network,
    },
    descriptor::{DerivPaths, DescriptorMultiXKey, DescriptorPublicKey, DescriptorXKey, Wildcard},
};

use liana_ui::{
    color,
    component::{
        button, card, form,
        modal::{self, modal_no_devices_placeholder, KeySourceKind},
        pick_list, scrollable,
        text::{p1_bold, p1_regular},
        tooltip,
    },
    spacing::VSpacing,
    theme,
    widget::{text_input, ColumnExt, Container, Element, RowExt, SpaceExt},
};

use crate::{
    airgap::{
        device::{get_keys, Answer, Signer as AirgapSigner},
        error::Error as AirgapError,
    },
    app::{
        settings::ProviderKey,
        state::{
            airgap::{AirgapModal, AirgapOutcome, Message as AirgapMessage},
            export::ExportModal,
        },
    },
    device::Device,
    dir::LianaDirectory,
    export::{ImportExportMessage, ImportExportType},
    hw::{HardwareWallet, HardwareWallets, UnsupportedReason},
    installer::{
        descriptor::{Key, KeySource},
        message::{self, Message},
        Error, PathKind,
    },
    services::connect::client::BackendType,
    signer::Signer,
    utils::derivation_path,
};
use liana_connect::keys::{self, api::KeyKind};

const MAX_ALIAS_LEN: usize = 24;
pub const ALIAS_INPUT_ID: &str = "key_alias";

pub fn new_multixkey_from_xpub(
    xpub: DescriptorXKey<Xpub>,
    derivation_index: usize,
) -> DescriptorMultiXKey<Xpub> {
    DescriptorMultiXKey {
        origin: xpub.origin,
        xkey: xpub.xkey,
        derivation_paths: DerivPaths::new(vec![
            DerivationPath::from_str(&format!("m/{}", 2 * derivation_index)).unwrap(),
            DerivationPath::from_str(&format!("m/{}", 2 * derivation_index + 1)).unwrap(),
        ])
        .unwrap(),
        wildcard: Wildcard::Unhardened,
    }
}

fn xpub_with_origin(
    fingerprint: Fingerprint,
    path: &DerivationPath,
    xpub: &Xpub,
) -> DescriptorPublicKey {
    DescriptorPublicKey::XPub(DescriptorXKey {
        origin: Some((fingerprint, path.clone())),
        derivation_path: DerivationPath::master(),
        wildcard: Wildcard::None,
        xkey: *xpub,
    })
}

pub fn check_key_network(key: &DescriptorPublicKey, network: Network) -> bool {
    match key {
        DescriptorPublicKey::XPub(key) => {
            if network == Network::Bitcoin {
                key.xkey.network == Network::Bitcoin.into()
            } else {
                key.xkey.network == Network::Testnet.into()
            }
        }
        DescriptorPublicKey::MultiXPub(key) => {
            if network == Network::Bitcoin {
                key.xkey.network == Network::Bitcoin.into()
            } else {
                key.xkey.network == Network::Testnet.into()
            }
        }
        _ => true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Select,
    Details,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Focus {
    None,
    Key(Fingerprint),
    Device(Fingerprint),
    EnterXpub,
    LoadXpubFromFile,
    ScanAirgapped,
    GenerateHotKey,
    EnterSafetyNetToken,
    EnterCosignerToken,
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum SelectKeySourceMessage {
    SelectDevice(Fingerprint),
    FetchFromDevice(Fingerprint, ChildNumber),
    SelectKey(Fingerprint),
    SelectLoadXpub,
    SelectScanAirgapped,
    Airgap(AirgapMessage),
    SelectEnterXpub,
    PasteXpub,
    Xpub(String),
    SelectGenerateHotKey,
    FetchFromHotSigner(ChildNumber),
    SelectEnterSafetyNetToken,
    SelectEnterCosignerToken,
    PasteToken,
    Token(String),
    Previous,
    Next,
    Alias(String),
    LoadKey(Result<Key, Error>),
    ProviderKey(Result<Key, Error>),
    ImportExport(ImportExportMessage),
    Account(ChildNumber),
    Collapse(bool),
    Retry,
    None,
}

/// This struct represent metadata about a spending path, including whether it's
/// a primary path or a timelocked recovery path, keys used
/// in this path, if safety-net feature is allowed for this path.
pub struct PathData {
    /// Coordinate of the key to edit/insert
    pub coordinates: Vec<(usize, usize)>,
    /// List of keys already used in this path
    pub keys: Vec<Fingerprint>,
    /// Whether safety-net or cosigner features are enabled for this path
    pub token_kind: Vec<KeyKind>,
}

pub enum HwState {
    Supported,
    Locked { pairing_code: Option<String> },
    Unsupported(UnsupportedReason),
}

#[derive(Debug, Clone)]
pub enum SelectedKey {
    None,
    Existing(Fingerprint),
    New(Box<Key>),
}

impl SelectedKey {
    pub fn fingerprint(&self) -> Option<Fingerprint> {
        match self {
            SelectedKey::None => None,
            SelectedKey::Existing(fg) => Some(*fg),
            SelectedKey::New(key) => Some(key.fingerprint),
        }
    }
}

#[allow(clippy::large_enum_variant)]
pub enum SelectKeySourceModal {
    Export(ExportModal),
    Airgap(AirgapModal),
    None,
}

pub struct SelectKeySource {
    // state
    network: Network,
    liana_directory: LianaDirectory,
    /// List of keys already in use, including metadata about spending
    /// path they are used in.
    keys: HashMap<Fingerprint, (Vec<(usize, usize)>, Key)>,
    /// Accounts that are used for deriving keys
    accounts: HashMap<Fingerprint, ChildNumber>,
    /// Informations about the actual spending path.
    actual_path: PathData,
    hot_signer: Arc<Mutex<Signer>>,
    /// Whether the descriptor being built is a taproot one.
    use_taproot: bool,
    /// The currently selected key.
    selected_key: SelectedKey,
    step: Step,
    focus: Focus,
    modal: SelectKeySourceModal,
    airgapped_signer: Option<AirgapSigner>,
    processing: bool,
    error: Option<String>,
    details_error: Option<String>,
    import_xpub_error: Option<String>,

    // fields
    form_alias: form::Value<String>,
    form_xpub: form::Value<String>,
    form_safety_net_token: form::Value<String>,
    form_cosigner_token: form::Value<String>,
    form_account: Option<ChildNumber>,

    options_collapsed: bool,
}

impl SelectKeySource {
    pub fn new(
        network: Network,
        actual_path: PathData,
        keys: HashMap<Fingerprint, (Vec<(usize, usize)>, Key)>,
        accounts: HashMap<Fingerprint, ChildNumber>,
        hot_signer: Arc<Mutex<Signer>>,
        use_taproot: bool,
        liana_directory: LianaDirectory,
    ) -> Self {
        Self {
            network,
            liana_directory,
            keys,
            accounts,
            actual_path,
            hot_signer,
            use_taproot,
            selected_key: SelectedKey::None,
            step: Step::Select,
            focus: Focus::None,
            modal: SelectKeySourceModal::None,
            airgapped_signer: None,
            processing: false,
            error: None,
            details_error: None,
            import_xpub_error: None,
            form_alias: Default::default(),
            form_xpub: Default::default(),
            form_safety_net_token: Default::default(),
            form_cosigner_token: Default::default(),
            form_account: None,
            options_collapsed: false,
        }
    }
    fn already_used_keys(
        &self,
    ) -> Vec<(
        KeySource,
        String, /* alias */
        Fingerprint,
        bool, /* available */
    )> {
        self.keys
            .iter()
            .map(|(fg, (_, key))| {
                let source = key.source.clone();
                let alias = key.name.clone();
                let mut available = true;
                if self.actual_path.keys.iter().any(|key_fg| key_fg == fg) {
                    available = false;
                }
                if let KeySource::Token(kind, _) = key.source {
                    if !self.actual_path.token_kind.contains(&kind) {
                        available = false;
                    }
                }
                (source, alias, *fg, available)
            })
            .collect()
    }
    fn detected_hws(
        &self,
        hws: &HardwareWallets,
    ) -> Vec<(String /* alias */, Option<Fingerprint>, HwState)> {
        hws.list
            .iter()
            .filter_map(|hw| {
                let registered = if let Some(fg) = hw.fingerprint() {
                    self.keys.contains_key(&fg)
                } else {
                    false
                };
                if !registered {
                    let mut out = match hw {
                        HardwareWallet::Unsupported {
                            kind,
                            version,
                            reason,
                            ..
                        } => match version {
                            Some(v) => (
                                format!("{kind} {v}"),
                                None,
                                HwState::Unsupported(reason.clone()),
                            ),
                            None => (kind.to_string(), None, HwState::Unsupported(reason.clone())),
                        },
                        HardwareWallet::Locked {
                            kind, pairing_code, ..
                        } => (
                            kind.to_string(),
                            None,
                            HwState::Locked {
                                pairing_code: pairing_code.clone(),
                            },
                        ),
                        HardwareWallet::Supported {
                            kind,
                            fingerprint,
                            version,
                            ..
                        } => match version {
                            Some(v) => (
                                format!("{kind} {v}"),
                                Some(*fingerprint),
                                HwState::Supported,
                            ),
                            None => (kind.to_string(), Some(*fingerprint), HwState::Supported),
                        },
                    };

                    // Capitalize first letter
                    let alias = &mut out.0;
                    if let Some(first) = alias.get_mut(0..1) {
                        first.make_ascii_uppercase();
                    }

                    Some(out)
                } else {
                    None
                }
            })
            .collect()
    }
    pub fn route(msg: SelectKeySourceMessage) -> Message {
        Message::SelectKeySource(msg)
    }
    fn fetch_xpub(
        hw: std::sync::Arc<dyn async_hwi::HWI + Send + Sync>,
        device_version: Option<Version>,
        device_kind: DeviceKind,
        fingerprint: Fingerprint,
        network: Network,
        account: ChildNumber,
    ) -> Task<Message> {
        Task::perform(
            async move {
                (
                    device_version,
                    device_kind,
                    fingerprint,
                    network,
                    get_extended_pubkey(hw, fingerprint, network, account).await,
                )
            },
            move |(device_version, device_kind, fingerprint, network, res)| {
                let r = match res {
                    Err(e) => Err(e),
                    Ok(key) => {
                        if check_key_network(&key, network) {
                            Ok(Key {
                                source: KeySource::Device(device_kind, device_version),
                                fingerprint,
                                name: "".to_string(),
                                key,
                                account: Some(account),
                            })
                        } else {
                            Err(Error::Unexpected("installer-key-wrong-network".to_string()))
                        }
                    }
                };
                Self::route(SelectKeySourceMessage::LoadKey(r))
            },
        )
    }
    fn on_select_device(&mut self, fingerprint: Fingerprint) -> Task<Message> {
        self.focus = Focus::Device(fingerprint);
        let _ = self.on_next();
        self.processing = true;
        Task::batch([
            self.focus_alias(),
            Task::done(Self::route(SelectKeySourceMessage::Account(
                ChildNumber::from_hardened_idx(0).expect("hardcoded"),
            ))),
        ])
    }
    fn on_fetch_from_device(
        &mut self,
        fingerprint: Fingerprint,
        account: ChildNumber,
        hws: &mut HardwareWallets,
    ) -> Task<Message> {
        let hw_list = &hws.list;
        let mut i = None;
        for (i_hw, hw) in hw_list.iter().enumerate() {
            if hw.fingerprint() == Some(fingerprint) {
                i = Some(i_hw);
            }
        }
        let i = match i {
            None => {
                tracing::error!("SelectKeySource::on_select_device(): device with fingerprint {fingerprint} not found.");
                return Task::none();
            }
            Some(i) => i,
        };
        if let Some(HardwareWallet::Supported {
            device,
            fingerprint,
            kind,
            version,
            ..
        }) = hw_list.get(i)
        {
            self.processing = true;
            let device_version = version.clone();
            if self.accounts.contains_key(fingerprint) {
                // FIXME: here we're gonna overwrite an actual selected account, we should only
                // allow this if the key is only present in the current account.
            }
            let fingerprint = *fingerprint;
            let device_kind = *kind;
            let device_cloned = device.clone();
            let network = self.network;
            return Self::fetch_xpub(
                device_cloned,
                device_version,
                device_kind,
                fingerprint,
                network,
                account,
            );
        }
        Task::none()
    }
    fn fetch_provider(&mut self, token: String) -> Task<Message> {
        self.processing = true;
        let ua = BackendType::LianaConnect.user_agent();
        let url = (self.network != Network::Bitcoin)
            .then_some(std::env::var("LIANA_KEYS_SIGNET_API_URL").ok())
            .flatten();
        let client = keys::Client::new_with_optional_url(url.as_deref(), &ua);
        Task::perform(
            async move { (token.clone(), client.get_key_by_token(token).await) },
            |(token, res)| {
                Self::route(SelectKeySourceMessage::ProviderKey(match res {
                    Err(e) => Err(Error::Services(e)),
                    Ok(ref key) => Ok(Key {
                        source: KeySource::Token(
                            key.kind,
                            ProviderKey {
                                uuid: key.uuid.clone(),
                                token,
                                provider: key.provider.clone().into(),
                            },
                        ),
                        fingerprint: key.xpub.master_fingerprint(),
                        name: format!("{} - {}", key.provider.name.clone(), key.kind),
                        key: key.xpub.clone(),
                        account: None,
                    }),
                }))
            },
        )
    }
    fn on_select_key(&mut self, fingerprint: Fingerprint) -> Task<Message> {
        self.focus = Focus::Key(fingerprint);
        self.selected_key = SelectedKey::Existing(fingerprint);
        self.on_next()
    }
    fn on_select_load_xpub(&mut self) -> Task<Message> {
        self.focus = Focus::LoadXpubFromFile;
        self.import_xpub_error = None;
        if matches!(self.modal, SelectKeySourceModal::None) {
            let modal = ExportModal::new(None, ImportExportType::ImportXpub(self.network));
            let launch = modal.launch(false);
            self.modal = SelectKeySourceModal::Export(modal);
            return launch;
        }
        Task::none()
    }
    fn on_select_scan_airgapped(&mut self) -> Task<Message> {
        self.focus = Focus::ScanAirgapped;
        self.error = None;
        if matches!(self.modal, SelectKeySourceModal::None) {
            match AirgapModal::new(
                None,
                crate::t!("device-import-xpub-qr"),
                get_keys(self.network),
                &self.liana_directory,
                liana_ui::Variant::Liana,
            ) {
                Ok((modal, task)) => {
                    self.modal = SelectKeySourceModal::Airgap(modal);
                    return task.map(|action| Self::route(SelectKeySourceMessage::Airgap(action)));
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        Task::none()
    }

    fn on_airgap(&mut self, action: AirgapMessage) -> Task<Message> {
        let SelectKeySourceModal::Airgap(modal) = &mut self.modal else {
            return Task::none();
        };
        let task = modal
            .update(action)
            .map(|action| Self::route(SelectKeySourceMessage::Airgap(action)));
        match modal.outcome.take() {
            Some(AirgapOutcome::Answer(answer)) => {
                self.modal = SelectKeySourceModal::None;
                match *answer {
                    Answer::Xpubs(signer) => Task::batch([task, self.on_airgapped_signer(signer)]),
                    _ => task,
                }
            }
            Some(AirgapOutcome::Cancelled) => {
                self.modal = SelectKeySourceModal::None;
                if self.focus == Focus::ScanAirgapped {
                    self.focus = Focus::None;
                }
                task
            }
            None => task,
        }
    }

    fn on_airgapped_signer(&mut self, signer: AirgapSigner) -> Task<Message> {
        if signer.keys.iter().any(|(path, xpub)| {
            !check_key_network(
                &xpub_with_origin(signer.fingerprint, path, xpub),
                self.network,
            )
        }) {
            self.error = Some(AirgapError::WrongNetwork.to_string());
            return Task::none();
        }
        if let Some((_, key)) = self.keys.get(&signer.fingerprint) {
            if !matches!(key.source, KeySource::Airgapped(..)) {
                self.error = Some(crate::t!(
                    "installer-airgapped-key-added-another-way",
                    name = key.name
                ));
                return Task::none();
            }
            self.selected_key = SelectedKey::Existing(signer.fingerprint);
            self.airgapped_signer = None;
            return self.on_next();
        }
        self.form_alias.value = format!("{} {}", signer.vendor, signer.model);
        self.form_alias.valid = true;
        let account = self
            .form_account
            .unwrap_or(ChildNumber::from_hardened_idx(0).expect("hardcoded"));
        self.airgapped_signer = Some(signer);
        if !self.select_airgapped_account(account) && !self.select_first_airgapped_account() {
            self.airgapped_signer = None;
            self.error = Some(crate::t!("installer-xpub-wrong-derivation-path"));
            return Task::none();
        }
        self.on_next()
    }

    fn select_first_airgapped_account(&mut self) -> bool {
        (0..modal::LIANA_ACCOUNTS)
            .map(|i| ChildNumber::from_hardened_idx(i).expect("hardcoded"))
            .any(|account| self.select_airgapped_account(account))
    }

    fn select_airgapped_account(&mut self, account: ChildNumber) -> bool {
        let Some(signer) = self.airgapped_signer.as_ref() else {
            log::warn!("account {account} picked with no scanned signing device");
            return false;
        };
        let path = derivation_path(self.network, account);
        let Some((_, xpub)) = signer.keys.iter().find(|(candidate, _)| *candidate == path) else {
            log::warn!("account {account} is not among the scanned signing device's keys");
            return false;
        };
        self.form_account = Some(account);
        self.details_error = None;
        let record = Device::from_signer(signer, Some(self.form_alias.value.clone()));
        self.selected_key = SelectedKey::New(Box::new(Key {
            source: KeySource::Airgapped(record),
            name: self.form_alias.value.clone(),
            fingerprint: signer.fingerprint,
            key: xpub_with_origin(signer.fingerprint, &path, xpub),
            account: Some(account),
        }));
        true
    }

    fn on_select_enter_xpub(&mut self) -> Task<Message> {
        self.focus = Focus::EnterXpub;
        Task::none()
    }
    fn on_select_generate_hot_key(&mut self) -> Task<Message> {
        self.focus = Focus::GenerateHotKey;
        let _ = self.on_next();
        self.processing = true;
        Task::batch([
            self.focus_alias(),
            Task::done(Self::route(SelectKeySourceMessage::Account(
                ChildNumber::from_hardened_idx(0).expect("hardcoded"),
            ))),
        ])
    }
    fn on_fetch_from_hotsigner(&mut self, account: ChildNumber) -> Task<Message> {
        self.processing = false;
        let fingerprint = self.hot_signer.lock().unwrap().fingerprint();

        if self.keys.contains_key(&fingerprint) {
            self.selected_key = SelectedKey::Existing(fingerprint);
            return Task::none();
        }

        self.form_alias.value = crate::t!("installer-hot-signer");
        self.form_alias.valid = true;

        let derivation_path = derivation_path(self.network, account);
        let key_str = format!(
            "[{}/{}]{}",
            fingerprint,
            derivation_path.to_string().trim_start_matches("m/"),
            self.hot_signer
                .lock()
                .expect("poisoned")
                .get_extended_pubkey(&derivation_path)
        );

        let key = DescriptorPublicKey::from_str(&key_str).expect("always ok");
        let key = Key {
            source: KeySource::HotSigner,
            name: self.form_alias.value.clone(),
            fingerprint,
            key,
            account: Some(account),
        };
        self.selected_key = SelectedKey::New(Box::new(key));
        Task::none()
    }
    fn on_select_enter_safety_net_token(&mut self) -> Task<Message> {
        self.focus = Focus::EnterSafetyNetToken;
        Task::none()
    }
    fn on_select_enter_cosigner_token(&mut self) -> Task<Message> {
        self.focus = Focus::EnterCosignerToken;
        Task::none()
    }
    fn on_provider_key(&mut self, key: Result<Key, Error>) -> Task<Message> {
        self.processing = false;
        let (warning, valid) = match self.focus {
            Focus::EnterSafetyNetToken => (
                &mut self.form_safety_net_token.warning,
                &mut self.form_safety_net_token.valid,
            ),
            Focus::EnterCosignerToken => (
                &mut self.form_cosigner_token.warning,
                &mut self.form_cosigner_token.valid,
            ),
            _ => return Task::none(),
        };
        match key {
            Ok(k) => {
                // If it is a provider key that has just been fetched, do some additional sanity checks.
                if let Some(key_kind) = k.source.provider_key_kind() {
                    // We don't need to check key's status as redeemed keys are not returned.
                    *warning = if !check_key_network(&k.key, self.network) {
                        Some(crate::t!("installer-key-wrong-network"))
                    } else if !self.actual_path.token_kind.contains(&key_kind) {
                        let warn = match key_kind {
                            KeyKind::SafetyNet => {
                                crate::t!("installer-safety-net-token-disallowed")
                            }
                            KeyKind::Cosigner => crate::t!("installer-cosigner-token-disallowed"),
                        };
                        Some(warn)
                    }
                    // Note that this checks all keys regardless of whether they are currently being used in a path.
                    else if self.keys.contains_key(&k.fingerprint) {
                        Some(crate::t!("installer-key-already-in-wallet"))
                    } else {
                        None
                    };
                    *valid = warning.is_none();
                    if *valid {
                        self.selected_key = SelectedKey::New(Box::new(k.clone()));
                        self.form_alias.value = k.name;
                        let _ = self.on_next();
                    }
                }
            }
            Err(e) => {
                self.error = Some(e.to_string());
            }
        }
        self.focus_alias()
    }
    fn on_load_key(&mut self, key: Result<Key, Error>) -> Task<Message> {
        self.processing = false;
        match key {
            Ok(mut key) => {
                key.account = self.accounts.get(&key.fingerprint).copied();
                self.selected_key = SelectedKey::New(Box::new(key));
                self.details_error = None;
            }
            Err(e) => {
                self.details_error = match e {
                    Error::Unexpected(u) => match u {
                        u if u == "installer-key-wrong-network" => {
                            Some(crate::t!("installer-key-fetch-wrong-network"))
                        }
                        u => Some(u),
                    },
                    Error::HardwareWallet(eh) => match eh {
                        // error returned by ledger on wrong network
                        async_hwi::Error::Device(d)
                            if d == "Device {\n    command: 0,\n    status: NotSupported,\n}" =>
                        {
                            Some(crate::t!("installer-key-fetch-wrong-network"))
                        }
                        _ => Some(eh.to_string()),
                    },
                    _ => None,
                };
            }
        }
        Task::none()
    }
    fn on_update_xpub(&mut self, xpub: String) -> Task<Message> {
        self.form_xpub.warning = None;
        self.selected_key = SelectedKey::None;
        self.form_xpub.value = xpub.clone();
        if let Ok(DescriptorPublicKey::XPub(key)) = DescriptorPublicKey::from_str(&xpub) {
            if !key.derivation_path.is_master() {
                self.form_xpub.valid = false;
                self.form_xpub.warning = Some(crate::t!("installer-xpub-wrong-derivation-path"));
            } else if let Some((fingerprint, _)) = key.origin {
                self.form_xpub.valid = if self.network == Network::Bitcoin {
                    key.xkey.network == Network::Bitcoin.into()
                } else {
                    key.xkey.network == Network::Testnet.into()
                };
                if !self.form_xpub.valid {
                    self.form_xpub.warning = Some(crate::t!("installer-xpub-wrong-network"));
                    self.form_xpub.valid = false;
                }
                if self.keys.contains_key(&fingerprint) {
                    self.form_xpub.warning = Some(crate::t!("installer-key-already-used"));
                    self.form_xpub.valid = false;
                }

                if self.form_xpub.valid {
                    return self.xpub_valid(fingerprint, key);
                }
            } else {
                self.form_xpub.valid = false;
                self.form_xpub.warning = Some(crate::t!("installer-xpub-origin-missing"));
            }
        } else {
            self.form_xpub.valid = xpub.is_empty();
            if !self.form_xpub.valid {
                self.form_xpub.warning = Some(crate::t!("installer-xpub-invalid"));
            }
        }
        Task::none()
    }
    fn on_import_xpub(&mut self, xpub: String) -> Task<Message> {
        if let Ok(DescriptorPublicKey::XPub(key)) = DescriptorPublicKey::from_str(&xpub) {
            if let Some((fingerprint, _)) = key.origin {
                if self.keys.contains_key(&fingerprint) {
                    self.import_xpub_error = Some(crate::t!("installer-imported-key-already-used"));
                    self.focus = Focus::None;
                } else {
                    return self.xpub_valid(fingerprint, key);
                }
            }
        }
        Task::none()
    }
    fn xpub_valid(&mut self, fingerprint: Fingerprint, key: DescriptorXKey<Xpub>) -> Task<Message> {
        let key = Key {
            source: KeySource::Manual,
            fingerprint,
            name: "".to_string(),
            key: DescriptorPublicKey::XPub(key),
            account: None,
        };
        if self.keys.contains_key(&fingerprint) {
            self.selected_key = SelectedKey::Existing(fingerprint);
        } else {
            self.selected_key = SelectedKey::New(Box::new(key));
        }
        self.form_alias.value = "".to_string();
        self.form_alias.valid = true;
        let _ = self.on_next();
        self.focus_alias()
    }
    fn on_paste_xpub(&mut self) -> Task<Message> {
        clipboard::read().map(|t| {
            Self::route(match t {
                Some(xpub) => SelectKeySourceMessage::Xpub(xpub),
                None => SelectKeySourceMessage::None,
            })
        })
    }
    fn on_update_token(&mut self, token: String) -> Task<Message> {
        let token = token.trim().to_string();
        self.selected_key = SelectedKey::None;
        let value = {
            let (value, valid, warning) = match self.focus {
                Focus::EnterSafetyNetToken => (
                    &mut self.form_safety_net_token.value,
                    &mut self.form_safety_net_token.valid,
                    &mut self.form_safety_net_token.warning,
                ),
                Focus::EnterCosignerToken => (
                    &mut self.form_cosigner_token.value,
                    &mut self.form_cosigner_token.valid,
                    &mut self.form_cosigner_token.warning,
                ),
                _ => {
                    log::error!(
                        "SelectKeySource.on_update_token() call with focus on {:?}",
                        self.focus
                    );
                    return Task::none();
                }
            };
            *value = token.clone();

            if keys::token::Token::from_str(&token).is_ok() {
                // We check if the token has already been fetched and saved regardless of its kind
                *warning = if self
                    .keys
                    .iter()
                    .any(|(_, (_, k))| k.source.token() == Some(&token))
                {
                    Some(crate::t!("installer-duplicate-token"))
                } else {
                    None
                };
                *valid = token.is_empty() || warning.is_none();
                if !*valid {
                    return Task::none();
                }
            } else {
                *valid = value.is_empty();
                *warning = if !*valid {
                    Some(crate::t!("installer-invalid-token"))
                } else {
                    None
                };
                return Task::none();
            }
            value.clone()
        };
        self.fetch_provider(value)
    }
    fn on_paste_token(&mut self) -> Task<Message> {
        clipboard::read().map(|t| {
            Self::route(match t {
                Some(token) => SelectKeySourceMessage::Token(token),
                None => SelectKeySourceMessage::None,
            })
        })
    }
    fn on_update_alias(&mut self, alias: String) -> Task<Message> {
        // We do not allow editing of existing key
        if let SelectedKey::Existing(_) = self.selected_key {
            tracing::error!(
                "SelectKeySource::on_update_alias(): alias of existing key cannot be edited"
            );
            return Task::none();
        }
        self.form_alias.warning = None;
        self.form_alias.valid = true;

        if let Some(fg) = match &self.selected_key {
            SelectedKey::None => None,
            SelectedKey::Existing(fg) => Some(*fg),
            SelectedKey::New(k) => Some(k.fingerprint),
        } {
            if alias_already_exists(&alias, fg, &self.keys) {
                self.form_alias.warning = Some(crate::t!("installer-key-alias-already-used"));
                self.form_alias.valid = false;
            }
        }

        if alias.chars().count() <= MAX_ALIAS_LEN {
            self.form_alias.value = alias;
        }
        Task::none()
    }
    fn on_account(&mut self, index: ChildNumber) -> Task<Message> {
        match self.focus {
            Focus::Device(fg) => {
                self.form_account = Some(index);
                Task::done(Self::route(SelectKeySourceMessage::FetchFromDevice(
                    fg, index,
                )))
            }
            Focus::GenerateHotKey => {
                self.form_account = Some(index);
                self.on_fetch_from_hotsigner(index)
            }
            Focus::ScanAirgapped => {
                if !self.select_airgapped_account(index) {
                    self.details_error = Some(crate::t!("installer-xpub-wrong-derivation-path"));
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }
    fn on_next(&mut self) -> Task<Message> {
        if !self.processing {
            match self.step {
                Step::Select => {
                    if let SelectedKey::Existing(_) = &self.selected_key {
                        return Task::done(Message::DefineDescriptor(
                            message::DefineDescriptor::KeysEdited(
                                self.actual_path.coordinates.clone(),
                                self.selected_key.clone(),
                            ),
                        ));
                    } else {
                        self.step = Step::Details;
                    }
                }
                Step::Details => {
                    if !self.form_alias.value.is_empty() {
                        if let SelectedKey::New(k) = &mut self.selected_key {
                            k.name = self.form_alias.value.clone();
                        }
                        return Task::done(Message::DefineDescriptor(
                            message::DefineDescriptor::KeysEdited(
                                self.actual_path.coordinates.clone(),
                                self.selected_key.clone(),
                            ),
                        ));
                    }
                }
            }
        }
        Task::none()
    }
    /// Focus the alias input if the modal is on the details step.
    fn focus_alias(&self) -> Task<Message> {
        if self.step == Step::Details {
            text_input::focus(ALIAS_INPUT_ID)
        } else {
            Task::none()
        }
    }
    fn on_previous(&mut self) -> Task<Message> {
        if self.step == Step::Details {
            self.step = Step::Select;
            self.focus = Focus::None;
            self.airgapped_signer = None;
            self.selected_key = SelectedKey::None;
            self.form_account = None;
            self.details_error = None;

            self.form_safety_net_token.value = "".to_string();
            self.form_safety_net_token.valid = true;
            self.form_safety_net_token.warning = None;

            self.form_xpub.value = "".to_string();
            self.form_xpub.valid = true;
            self.form_xpub.warning = None;
        }
        Task::none()
    }
    fn on_import_message(&mut self, msg: ImportExportMessage) -> Task<Message> {
        match msg {
            ImportExportMessage::Close => {
                if matches!(self.modal, SelectKeySourceModal::Export(_)) {
                    self.modal = SelectKeySourceModal::None;
                }
            }
            ImportExportMessage::Xpub(xpub_str) => {
                if matches!(self.modal, SelectKeySourceModal::Export(_)) {
                    self.modal = SelectKeySourceModal::None;
                    return Task::perform(async move { xpub_str }, |xpub_str| {
                        Self::route(SelectKeySourceMessage::Xpub(xpub_str))
                    });
                }
            }
            m => {
                if let SelectKeySourceModal::Export(modal) = &mut self.modal {
                    return modal.update(m);
                }
            }
        }
        Task::none()
    }
    fn on_collapse(&mut self, collapse: bool) -> Task<Message> {
        self.options_collapsed = collapse;
        Task::none()
    }
    fn on_retry(&mut self) -> Task<Message> {
        self.details_error = None;
        let account = self
            .form_account
            .unwrap_or(ChildNumber::from_hardened_idx(0).expect("hardcoded"));
        match self.focus {
            Focus::Device(fg) => Task::done(Self::route(SelectKeySourceMessage::FetchFromDevice(
                fg, account,
            ))),
            Focus::GenerateHotKey => Task::done(Self::route(
                SelectKeySourceMessage::FetchFromHotSigner(account),
            )),
            _ => Task::none(),
        }
    }
    fn main_view(
        &self,
        hws: Vec<(String /* alias */, Option<Fingerprint>, HwState)>,
    ) -> Element<'_, Message> {
        let only_safety_net = self.actual_path.token_kind.contains(&KeyKind::SafetyNet)
            && self.actual_path.token_kind.len() == 1;

        let no_devices = (hws.is_empty() && self.keys.is_empty() && !only_safety_net)
            .then_some(self.view_no_devices());

        let devices = ((!hws.is_empty() || !self.keys.is_empty()) && !only_safety_net)
            .then_some(self.view_signing_devices(&hws));

        let keys = (!self.keys.is_empty() && !only_safety_net).then_some(self.view_keys());

        let scrollable_content = column![no_devices, devices, keys, self.view_other_options()]
            .spacing(10)
            .align_x(Horizontal::Center)
            .width(modal::BTN_W);
        let scrollable = liana_ui::component::scrollable::vertical_thin(scrollable_content);

        liana_ui::component::modal::modal_view(
            Some(crate::t!("installer-select-key-source")),
            None,
            Some(Message::Close),
            modal::ModalWidth::XL,
            scrollable,
        )
    }
    fn details_view(&self) -> Element<'_, Message> {
        let apply = match (
            &self.selected_key,
            !self.processing && self.form_alias.valid && !self.form_alias.value.is_empty(),
        ) {
            (SelectedKey::None, _) => None,
            (_, true) => Some(Self::route(SelectKeySourceMessage::Next)),
            _ => None,
        };
        let fingerprint = match self.focus {
            Focus::Key(fg) | Focus::Device(fg) => fg,
            Focus::GenerateHotKey => self.hot_signer.lock().expect("poisoned").fingerprint(),
            _ => match &self.selected_key {
                SelectedKey::Existing(fg) => *fg,
                SelectedKey::New(key) => key.fingerprint,
                SelectedKey::None => unreachable!(),
            },
        };
        let header = modal::header(
            None::<String>,
            Some(Self::route(SelectKeySourceMessage::Previous)),
            Some(Message::Close),
        );

        let accounts: Vec<_> = (0..modal::LIANA_ACCOUNTS)
            .map(|i| {
                modal::Account::new(
                    ChildNumber::from_hardened_idx(i).expect("hardcoded"),
                    fingerprint,
                )
            })
            .collect();
        let child = self
            .form_account
            .unwrap_or(ChildNumber::Hardened { index: 0 });
        let account = modal::Account::new(child, fingerprint);

        let pick_enabled =
            !self.processing && matches!(self.focus, Focus::Device(_) | Focus::ScanAirgapped);

        let pick_account: Container<_> = if pick_enabled {
            container(pick_list::pick_list(
                accounts,
                Some(account.clone()),
                move |a| Self::route(SelectKeySourceMessage::Account(a.index)),
            ))
        } else {
            container(p1_regular(account.to_string()))
        };
        let edit_account = matches!(self.focus, Focus::Device(_) | Focus::ScanAirgapped);

        let pick_account = edit_account.then_some(pick_account);

        let xpub = (self.focus == Focus::ScanAirgapped)
            .then(|| match &self.selected_key {
                SelectedKey::New(key) => Some(key.key.to_string()),
                _ => None,
            })
            .flatten();

        details_view(
            header,
            pick_account,
            xpub,
            &self.form_alias,
            self.details_error.clone(),
            |s| Self::route(SelectKeySourceMessage::Alias(s)),
            apply,
            Some(Self::route(SelectKeySourceMessage::Retry)),
            None,
        )
    }
    fn view_no_devices(&self) -> Element<'_, Message> {
        modal_no_devices_placeholder()
    }
    fn view_signing_devices(
        &self,
        hws: &[(String /* alias */, Option<Fingerprint>, HwState)],
    ) -> Element<'_, Message> {
        let mut col = column![p1_bold(crate::t!("installer-detected-hardware"))]
            .spacing(5)
            .align_x(Alignment::Center)
            .width(modal::BTN_W);
        for hw in hws {
            col = col.push(self.widget_signing_device(hw));
        }
        if hws.is_empty() {
            col = col.push(modal_no_devices_placeholder());
        }
        col.into()
    }
    fn view_keys(&self) -> Element<'_, Message> {
        let keys = self.already_used_keys();
        let mut col = column![p1_bold(crate::t!("installer-already-used-sources"))].spacing(5);
        for key in keys {
            col = col.push(self.widget_key(key));
        }
        col.into()
    }
    fn safety_net_enabled(&self) -> bool {
        self.actual_path.token_kind.contains(&KeyKind::SafetyNet)
    }
    fn cosigner_enabled(&self) -> bool {
        self.actual_path.token_kind.contains(&KeyKind::Cosigner)
    }
    fn view_other_options(&self) -> Element<'_, Message> {
        let import_xpub_error = self.import_xpub_error.clone();
        let taproot_note = self
            .use_taproot
            .then(|| Message::OpenUrl(crate::help::TAPROOT_COMPATIBLE_DEVICES_URL.to_string()));
        let safety_net_token = self.safety_net_enabled().then(|| {
            modal::safety_net_token_entry(
                self.focus == Focus::EnterSafetyNetToken,
                &self.form_safety_net_token,
                Some(|token| Self::route(SelectKeySourceMessage::Token(token))),
                Some(|| Self::route(SelectKeySourceMessage::PasteToken)),
                || Self::route(SelectKeySourceMessage::SelectEnterSafetyNetToken),
            )
        });

        let cosigner_token = self.cosigner_enabled().then(|| {
            modal::cosigner_token_entry(
                self.focus == Focus::EnterCosignerToken,
                &self.form_cosigner_token,
                Some(|token| Self::route(SelectKeySourceMessage::Token(token))),
                Some(|| Self::route(SelectKeySourceMessage::PasteToken)),
                || Self::route(SelectKeySourceMessage::SelectEnterCosignerToken),
            )
        });

        let paste_xpub = safety_net_token.is_none().then(|| {
            modal::paste_xpub_entry(
                self.focus == Focus::EnterXpub,
                self.network,
                &self.form_xpub,
                taproot_note.clone(),
                Some(|xpub| Self::route(SelectKeySourceMessage::Xpub(xpub))),
                Some(|| Self::route(SelectKeySourceMessage::PasteXpub)),
                || Self::route(SelectKeySourceMessage::SelectEnterXpub),
            )
        });

        let collapsed = self.options_collapsed || safety_net_token.is_some();

        let option_section = modal::optional_section(
            collapsed,
            crate::t!("common-other-options"),
            || Self::route(SelectKeySourceMessage::Collapse(true)),
            || Self::route(SelectKeySourceMessage::Collapse(false)),
        );

        let hot_signer_fg = self.hot_signer.lock().expect("poisoned").fingerprint();
        let hot_signer = (!self.keys.contains_key(&hot_signer_fg) && safety_net_token.is_none())
            .then(|| {
                modal::generate_hot_key_entry(Some(|| {
                    Self::route(SelectKeySourceMessage::SelectGenerateHotKey)
                }))
            });

        let load_key = safety_net_token.is_none().then(|| {
            modal::import_xpub_entry(
                import_xpub_error,
                taproot_note,
                Some(|| Self::route(SelectKeySourceMessage::SelectLoadXpub)),
            )
        });

        let import_xpub_qr = safety_net_token.is_none().then(|| {
            modal::import_xpub_qr_entry(
                None,
                Some(|| Self::route(SelectKeySourceMessage::SelectScanAirgapped)),
            )
        });

        column![
            option_section,
            import_xpub_qr.filter(|_| collapsed),
            load_key.filter(|_| collapsed),
            paste_xpub.filter(|_| collapsed),
            hot_signer.filter(|_| collapsed),
            cosigner_token.filter(|_| collapsed),
            safety_net_token.filter(|_| collapsed),
        ]
        .spacing(modal::V_SPACING)
        .width(modal::BTN_W)
        .into()
    }
    fn widget_signing_device(
        &self,
        device: &(String /* alias */, Option<Fingerprint>, HwState),
    ) -> Element<'_, Message> {
        let alias = device.0.clone();
        let fg = device.1;
        let state = &device.2;
        let mut enabled = true;
        let message = match state {
            HwState::Locked { pairing_code } => Some(match pairing_code {
                Some(code) => crate::t!("decrypt-pairing-code", code = code),
                None => crate::t!("device-unlock"),
            }),
            HwState::Unsupported(ur) => {
                enabled = false;
                match ur {
                    UnsupportedReason::Version {
                        minimal_supported_version,
                    } => {
                        enabled = true;
                        Some(crate::t!(
                            "device-version-unsupported",
                            version = minimal_supported_version
                        ))
                    }
                    UnsupportedReason::Method(m) => {
                        Some(crate::t!("installer-device-method-unsupported", method = m))
                    }
                    UnsupportedReason::NotPartOfWallet(_) => None, // unreachable
                    UnsupportedReason::WrongNetwork => {
                        Some(crate::t!("installer-device-wrong-network"))
                    }
                    UnsupportedReason::AppIsNotOpen => Some(crate::t!("device-open-app")),
                }
            }
            HwState::Supported => None,
        };
        enabled = enabled && fg.is_some();

        let mut msg = None;
        if enabled {
            if let Some(fg) = fg {
                msg = Some(Self::route(SelectKeySourceMessage::SelectDevice(fg)));
            }
        }
        let fingerprint = fg.map(|fg| format!("#{fg}"));
        modal::key_entry(
            KeySourceKind::Device,
            alias,
            fingerprint,
            None::<String>,
            None,
            message,
            msg,
        )
    }
    fn widget_key(
        &self,
        key: (
            KeySource,
            String, /* alias */
            Fingerprint,
            bool, /* available */
        ),
    ) -> Element<'_, Message> {
        let (source, alias, fg, available) = key;
        let kind = match source {
            KeySource::Device(..) => KeySourceKind::Device,
            KeySource::Airgapped(..) => KeySourceKind::Airgapped,
            KeySource::HotSigner => KeySourceKind::HotKey,
            KeySource::Manual => KeySourceKind::Imported,
            KeySource::Token(..) => KeySourceKind::Token,
        };
        let message = if let KeySource::Token(kind, _) = source {
            if !self.actual_path.token_kind.contains(&kind) {
                Some(crate::t!("installer-token-type-disallowed"))
            } else {
                None
            }
        } else {
            (!available).then_some(crate::t!("installer-key-already-used-in-path"))
        };
        let fg_str = format!("#{fg}");
        let on_press = message
            .is_none()
            .then_some(Self::route(SelectKeySourceMessage::SelectKey(fg)));
        modal::key_entry(
            kind,
            alias,
            Some(fg_str),
            None::<String>,
            None,
            message,
            on_press,
        )
    }
}

impl super::DescriptorEditModal for SelectKeySource {
    fn processing(&self) -> bool {
        self.processing
    }
    fn update(&mut self, hws: &mut HardwareWallets, message: Message) -> Task<Message> {
        // step back if selected device disconnected
        if self.step == Step::Details {
            if let Focus::Device(fg) = self.focus {
                if !hws.list.iter().any(|d| d.fingerprint() == Some(fg)) {
                    self.step = Step::Select;
                    self.focus = Focus::None;
                    self.selected_key = SelectedKey::None;
                }
            }
        }
        match message {
            Message::ImportExport(ImportExportMessage::Close) => {
                self.modal = SelectKeySourceModal::None;
                if self.step == Step::Select {
                    self.focus = Focus::None;
                }
                Task::none()
            }
            Message::ImportExport(ImportExportMessage::Xpub(xpub)) => {
                self.modal = SelectKeySourceModal::None;
                self.on_import_xpub(xpub)
            }
            Message::ImportExport(iem) => {
                if let SelectKeySourceModal::Export(modal) = &mut self.modal {
                    modal.update(iem)
                } else {
                    Task::none()
                }
            }
            Message::SelectKeySource(sksm) => match sksm {
                SelectKeySourceMessage::SelectDevice(fingerprint) => {
                    self.on_select_device(fingerprint)
                }
                SelectKeySourceMessage::FetchFromDevice(fingerprint, account) => {
                    self.on_fetch_from_device(fingerprint, account, hws)
                }
                SelectKeySourceMessage::SelectKey(fingerprint) => self.on_select_key(fingerprint),
                SelectKeySourceMessage::SelectLoadXpub => self.on_select_load_xpub(),
                SelectKeySourceMessage::SelectScanAirgapped => self.on_select_scan_airgapped(),
                SelectKeySourceMessage::Airgap(action) => self.on_airgap(action),
                SelectKeySourceMessage::LoadKey(key) => self.on_load_key(key),
                SelectKeySourceMessage::SelectEnterXpub => self.on_select_enter_xpub(),
                SelectKeySourceMessage::PasteXpub => self.on_paste_xpub(),
                SelectKeySourceMessage::Xpub(xpub) => self.on_update_xpub(xpub),
                SelectKeySourceMessage::SelectGenerateHotKey => self.on_select_generate_hot_key(),
                SelectKeySourceMessage::FetchFromHotSigner(account) => {
                    self.on_fetch_from_hotsigner(account)
                }
                SelectKeySourceMessage::SelectEnterCosignerToken => {
                    self.on_select_enter_cosigner_token()
                }
                SelectKeySourceMessage::SelectEnterSafetyNetToken => {
                    self.on_select_enter_safety_net_token()
                }
                SelectKeySourceMessage::PasteToken => self.on_paste_token(),
                SelectKeySourceMessage::Token(token) => self.on_update_token(token),
                SelectKeySourceMessage::Next => {
                    let next = self.on_next();
                    Task::batch([next, self.focus_alias()])
                }
                SelectKeySourceMessage::Previous => self.on_previous(),
                SelectKeySourceMessage::Alias(alias) => self.on_update_alias(alias),
                SelectKeySourceMessage::ImportExport(msg) => self.on_import_message(msg),
                SelectKeySourceMessage::Account(index) => self.on_account(index),
                SelectKeySourceMessage::ProviderKey(key) => self.on_provider_key(key),
                SelectKeySourceMessage::Collapse(collapse) => self.on_collapse(collapse),
                SelectKeySourceMessage::Retry => self.on_retry(),
                SelectKeySourceMessage::None => Task::none(),
            },
            _ => Task::none(),
        }
    }
    fn subscription(&self, hws: &HardwareWallets) -> Subscription<Message> {
        let hw = hws.refresh().map(Message::HardwareWallets);
        match &self.modal {
            SelectKeySourceModal::Airgap(modal) => {
                let exchange = modal
                    .subscription()
                    .map(|action| Self::route(SelectKeySourceMessage::Airgap(action)));
                Subscription::batch(vec![hw, exchange])
            }
            SelectKeySourceModal::Export(modal) => match modal.subscription() {
                Some(sub) => {
                    let import = sub.map(|m| {
                        Self::route(SelectKeySourceMessage::ImportExport(
                            ImportExportMessage::Progress(m),
                        ))
                    });
                    Subscription::batch(vec![hw, import])
                }
                None => hw,
            },
            SelectKeySourceModal::None => hw,
        }
    }
    fn view<'a>(&'a self, hws: &'a HardwareWallets) -> Element<'a, Message> {
        if let SelectKeySourceModal::Airgap(modal) = &self.modal {
            return crate::view::airgap::modal(modal, |action| {
                Self::route(SelectKeySourceMessage::Airgap(action))
            });
        }
        let detected_hws = self.detected_hws(hws);
        let content = match self.step {
            Step::Select => self.main_view(detected_hws),
            Step::Details => self.details_view(),
        };
        let content = Column::new()
            .push_maybe(
                self.error
                    .clone()
                    .map(|e| card::error(crate::t!("common-error"), e)),
            )
            .push(content)
            .into();
        if let SelectKeySourceModal::Export(modal) = &self.modal {
            modal.view(content)
        } else {
            content
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn details_view<'a, Alias>(
    header: Element<'a, Message>,
    pick_account: Option<Container<'a, Message>>,
    xpub: Option<String>,
    alias: &'a form::Value<String>,
    error: Option<String>,
    alias_msg: Alias,
    apply_msg: Option<Message>,
    retry_msg: Option<Message>,
    replace_message: Option<Message>,
) -> Element<'a, Message>
where
    Alias: 'static + Fn(String) -> Message,
{
    let pick_account = pick_account
        .map(|pick_account| row![pick_account, Space::with_width(Length::Fill)].spacing(5));
    let info = crate::t!("installer-switch-account-help");

    let submit = error.is_none().then(|| apply_msg.clone()).flatten();
    let error = error.as_deref().map(|e| p1_regular(e).color(color::ORANGE));

    let spacer = replace_message.is_some().then_some(Space::with_width(10));
    let replace_btn = replace_message.map(|m| {
        let mut btn = button::secondary(None, crate::t!("btn-replace"));
        if alias.valid {
            btn = btn.on_press(m);
        }
        btn
    });

    let btn_row = if error.is_none() {
        Row::new()
            .push(Space::with_width(Length::Fill))
            .push_maybe(replace_btn)
            .push_maybe(spacer)
            .push(button::primary(None, crate::t!("btn-apply")).on_press_maybe(apply_msg))
    } else if let Some(retry_msg) = retry_msg {
        row![
            Space::with_width(Length::Fill),
            button::primary(None, crate::t!("btn-retry")).on_press(retry_msg),
            button::secondary(None, crate::t!("btn-apply"))
        ]
        .spacing(5)
        .align_y(Vertical::Center)
    } else {
        Row::new()
            .push(Space::with_width(Length::Fill))
            .push_maybe(replace_btn)
            .push_maybe(spacer)
            .push(button::primary(None, crate::t!("btn-apply")))
    };
    let alias_label = row![
        p1_bold(crate::t!("installer-key-name-alias")),
        Space::fill_width()
    ];
    let alias_help = row![
        p1_regular(crate::t!("installer-key-name-help")),
        Space::fill_width()
    ];
    let alias_input = container(
        form::Form::new(
            &crate::t!("installer-key-alias-placeholder"),
            alias,
            alias_msg,
        )
        .padding(VSpacing::SM.pixels() as u16)
        .id(ALIAS_INPUT_ID)
        .on_submit_maybe(submit),
    )
    .width(300);
    let account_label = pick_account.is_some().then(|| {
        row![
            p1_bold(crate::t!("installer-key-path-account")),
            tooltip(info)
        ]
        .align_y(Vertical::Center)
    });
    let xpub = xpub.map(|xpub| {
        column![
            Space::with_height(VSpacing::SM),
            row![
                p1_bold(crate::t!("installer-extended-public-key")),
                Space::fill_width()
            ],
            Container::new(scrollable::horizontal_thin(
                Container::new(p1_regular(xpub)).padding(VSpacing::SM.pixels() as u16)
            ))
            .style(theme::card::simple)
            .width(Length::Fill),
        ]
    });
    let content = column![
        header,
        alias_label,
        alias_help,
        alias_input,
        Space::with_height(VSpacing::SM),
        account_label,
        pick_account,
        xpub,
        error,
        btn_row,
    ]
    .spacing(VSpacing::XS)
    .width(410);
    card::modal(content).into()
}

#[derive(Debug, Clone)]
pub enum EditKeyAliasMessage {
    Alias(String),
    Save,
    Replace,
    DoReplace {
        path_kind: PathKind,
        coordinates: Vec<(usize, usize)>,
    },
    Close,
}

pub struct EditKeyAlias {
    keys: HashMap<Fingerprint, (Vec<(usize, usize)>, Key)>,
    fingerprint: Fingerprint,
    form_alias: form::Value<String>,
    path_kind: PathKind,
    coordinates: Vec<(usize, usize)>,
}

impl EditKeyAlias {
    pub fn new(
        keys: HashMap<Fingerprint, (Vec<(usize, usize)>, Key)>,
        fingerprint: Fingerprint,
        alias: String,
        path_kind: PathKind,
        coordinates: Vec<(usize, usize)>,
    ) -> Self {
        let form_alias = form::Value {
            value: alias,
            warning: None,
            valid: true,
        };
        Self {
            keys,
            fingerprint,
            form_alias,
            path_kind,
            coordinates,
        }
    }
}

impl super::DescriptorEditModal for EditKeyAlias {
    fn update(&mut self, _hws: &mut HardwareWallets, message: Message) -> Task<Message> {
        if let Message::EditKeyAlias(msg) = message {
            match msg {
                EditKeyAliasMessage::Alias(alias) => {
                    self.form_alias.warning = None;
                    self.form_alias.valid = true;

                    if alias_already_exists(&alias, self.fingerprint, &self.keys) {
                        self.form_alias.warning =
                            Some(crate::t!("installer-key-alias-already-used"));
                        self.form_alias.valid = false;
                    }
                    if alias.chars().count() <= MAX_ALIAS_LEN {
                        self.form_alias.value = alias
                    }
                }
                EditKeyAliasMessage::Save => {
                    return Task::done(Message::DefineDescriptor(
                        message::DefineDescriptor::AliasEdited(
                            self.fingerprint,
                            self.form_alias.value.clone(),
                        ),
                    ))
                }
                EditKeyAliasMessage::Replace => {
                    return Task::done(Message::EditKeyAlias(EditKeyAliasMessage::DoReplace {
                        path_kind: self.path_kind,
                        coordinates: self.coordinates.clone(),
                    }))
                }
                EditKeyAliasMessage::DoReplace { .. } | EditKeyAliasMessage::Close => { /* unreachable  */
                }
            }
        }
        Task::none()
    }

    fn view<'a>(&'a self, _hws: &'a HardwareWallets) -> Element<'a, Message> {
        let header = modal::header(None::<String>, None, Some(Message::Close));
        let apply = (self.form_alias.valid && !self.form_alias.value.is_empty())
            .then(|| Message::EditKeyAlias(EditKeyAliasMessage::Save));
        details_view(
            header,
            None,
            None,
            &self.form_alias,
            None,
            |s| Message::EditKeyAlias(EditKeyAliasMessage::Alias(s)),
            apply,
            None,
            Some(Message::EditKeyAlias(EditKeyAliasMessage::Replace)),
        )
    }
}

#[allow(clippy::type_complexity)]
fn alias_already_exists(
    alias: &str,
    fingerprint: Fingerprint,
    keys: &HashMap<Fingerprint, (Vec<(usize, usize)>, Key)>,
) -> bool {
    for (fg, (_, key)) in keys {
        if *fg != fingerprint && alias == key.name {
            return true;
        }
    }
    false
}

/// LIANA_STANDARD_PATH: m/48'/0'/0'/2';
/// LIANA_TESTNET_STANDARD_PATH: m/48'/1'/0'/2';
pub async fn get_extended_pubkey(
    hw: std::sync::Arc<dyn async_hwi::HWI + Send + Sync>,
    fingerprint: Fingerprint,
    network: Network,
    account: ChildNumber,
) -> Result<DescriptorPublicKey, Error> {
    let derivation_path = derivation_path(network, account);
    let xkey = hw
        .get_extended_pubkey(&derivation_path)
        .await
        .map_err(Error::from)?;
    Ok(DescriptorPublicKey::XPub(DescriptorXKey {
        origin: Some((fingerprint, derivation_path)),
        derivation_path: DerivationPath::master(),
        wildcard: Wildcard::None,
        xkey,
    }))
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        path::PathBuf,
        str::FromStr,
        sync::{Arc, Mutex},
    };

    use bip377::ll::response::{Capabilities, FirmwareVersion, ReleaseFlag};
    use liana::miniscript::{
        bitcoin::{
            bip32::{ChildNumber, Fingerprint},
            Network, NetworkKind,
        },
        descriptor::DescriptorPublicKey,
    };

    use crate::{
        airgap::device::Signer as AirgapSigner,
        device::Device,
        dir::LianaDirectory,
        installer::{
            descriptor::{Key, KeySource},
            step::descriptor::editor::key::{Focus, PathData, SelectKeySource, SelectedKey, Step},
        },
        signer::Signer,
    };

    const ACCOUNT_KEYS: [&str; 3] = [
        "[9f141cf0/48'/1'/0'/2']tpubDFnReAwXvYd6RA46X55HuFpmvZsLanDrwHAUsdYEGEpNGTRnCdbDRXJGLTwDeqKURCPZUDgdkuuu9dYkuBNQHmSNBUu7V2CdLKwpJjx2JuC",
        "[9f141cf0/48'/1'/1'/2']tpubDDwKEc4i4k8rBgVLGxytHrP13VVYucUGmL2cadux7AfMwMnRHKcw1YZKt9SMB4fWut7ZAiZqPefzm3BBCNXLZMxDrWJ4Q6VA1AFB6b8GzbT",
        "[9f141cf0/48'/1'/2'/2']tpubDEnYysximqdZkZnW5W9gYc7N3sxizKyqfdJfZ2qRfwNvSv6E11yDgyLTAnWQqDmVJ7oQ3h3ui59RQm1qmGxMm4jinq5wvSzyueKgrLJj5Cy",
    ];

    fn scanned_signer() -> AirgapSigner {
        AirgapSigner {
            fingerprint: Fingerprint::from_str("9f141cf0").unwrap(),
            vendor: "test vendor".to_owned(),
            model: "test signer".to_owned(),
            version: FirmwareVersion {
                major: 1,
                minor: 0,
                patch: 0,
                flag: ReleaseFlag::Stable,
            },
            capabilities: Capabilities(1),
            keys: ACCOUNT_KEYS
                .iter()
                .map(|key| match DescriptorPublicKey::from_str(key).unwrap() {
                    DescriptorPublicKey::XPub(key) => (key.origin.unwrap().1, key.xkey),
                    _ => unreachable!("the fixtures are xpubs"),
                })
                .collect(),
        }
    }

    fn select_key_source() -> SelectKeySource {
        SelectKeySource::new(
            Network::Testnet,
            PathData {
                coordinates: vec![(0, 0)],
                keys: Vec::new(),
                token_kind: Vec::new(),
            },
            HashMap::new(),
            HashMap::new(),
            Arc::new(Mutex::new(Signer::generate(Network::Testnet).unwrap())),
            false,
            LianaDirectory::new(PathBuf::new()),
        )
    }

    fn selected(step: &SelectKeySource) -> &Key {
        match &step.selected_key {
            SelectedKey::New(key) => key,
            _ => panic!("no key selected"),
        }
    }

    #[test]
    fn a_scan_selects_the_first_account_and_shows_the_details() {
        let mut step = select_key_source();
        step.focus = Focus::ScanAirgapped;
        let _ = step.on_airgapped_signer(scanned_signer());

        assert_eq!(step.step, Step::Details);
        assert_eq!(step.form_account, Some(ChildNumber::Hardened { index: 0 }));
        assert_eq!(selected(&step).key.to_string(), ACCOUNT_KEYS[0]);
        assert_eq!(selected(&step).name, "test vendor test signer");
    }

    #[test]
    fn picking_another_account_swaps_the_key_in_place() {
        let mut step = select_key_source();
        step.focus = Focus::ScanAirgapped;
        let _ = step.on_airgapped_signer(scanned_signer());

        step.select_airgapped_account(ChildNumber::Hardened { index: 2 });

        assert_eq!(step.step, Step::Details, "picking must not commit the key");
        assert_eq!(step.form_account, Some(ChildNumber::Hardened { index: 2 }));
        assert_eq!(selected(&step).key.to_string(), ACCOUNT_KEYS[2]);
        assert_eq!(
            selected(&step).account,
            Some(ChildNumber::Hardened { index: 2 })
        );
        assert!(step.details_error.is_none());
    }

    #[test]
    fn an_account_the_signer_did_not_send_keeps_the_previous_choice() {
        let mut step = select_key_source();
        step.focus = Focus::ScanAirgapped;
        let _ = step.on_airgapped_signer(scanned_signer());

        step.select_airgapped_account(ChildNumber::Hardened { index: 9 });

        assert!(step.details_error.is_none());
        assert_eq!(
            selected(&step).key.to_string(),
            ACCOUNT_KEYS[0],
            "the previous choice must stand"
        );
    }

    #[test]
    fn keys_for_another_network_are_refused() {
        let mut step = select_key_source();
        step.focus = Focus::ScanAirgapped;
        let mut signer = scanned_signer();
        signer.keys[0].1.network = NetworkKind::Main;
        let _ = step.on_airgapped_signer(signer);

        assert!(step.error.is_some());
        assert!(matches!(step.selected_key, SelectedKey::None));
    }

    fn step_with_existing_key(source: KeySource) -> (SelectKeySource, Fingerprint) {
        let mut step = select_key_source();
        let fingerprint = Fingerprint::from_str("9f141cf0").unwrap();
        step.keys.insert(
            fingerprint,
            (
                vec![(0, 0)],
                Key {
                    source,
                    name: "already here".to_owned(),
                    fingerprint,
                    key: DescriptorPublicKey::from_str(ACCOUNT_KEYS[0]).unwrap(),
                    account: None,
                },
            ),
        );
        step.focus = Focus::ScanAirgapped;
        (step, fingerprint)
    }

    #[test]
    fn a_signer_already_in_the_wallet_reuses_its_key() {
        let signer = scanned_signer();
        let record = Device::from_signer(&signer, None);
        let (mut step, fingerprint) = step_with_existing_key(KeySource::Airgapped(record));
        let _ = step.on_airgapped_signer(signer);

        assert!(matches!(step.selected_key, SelectedKey::Existing(fg) if fg == fingerprint));
        assert!(step.airgapped_signer.is_none());
    }

    #[test]
    fn a_key_added_another_way_refuses_the_scan() {
        let (mut step, _) = step_with_existing_key(KeySource::Manual);
        let _ = step.on_airgapped_signer(scanned_signer());

        assert!(step.error.is_some());
        assert_eq!(step.step, Step::Select);
        assert!(!matches!(step.selected_key, SelectedKey::Existing(_)));
    }
}
