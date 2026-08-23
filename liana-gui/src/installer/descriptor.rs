use async_hwi::{DeviceKind, Version};
use bip377::ll::response::Capability;
use liana::miniscript::{
    bitcoin::bip32::{ChildNumber, Fingerprint},
    descriptor::DescriptorPublicKey,
};

use crate::{
    airgap::device::AirgappedDevice,
    app::settings::ProviderKey,
    hw::{is_compatible_with_tapminiscript, min_taproot_version},
    t,
};
use liana_connect::keys::api::KeyKind;

/// Whether to enable cosigner keys on all paths (excluding safety net paths).
const ENABLE_COSIGNER_KEYS: bool = true;

/// The source of a descriptor public key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySource {
    /// A hardware signing device with the given kind and version.
    Device(DeviceKind, Option<Version>),
    Airgapped(AirgappedDevice),
    /// A hot signer on the user's computer.
    HotSigner,
    /// A manually inserted xpub.
    Manual,
    /// A token for a key with the given kind.
    Token(KeyKind, ProviderKey),
}

impl KeySource {
    pub fn device_kind(&self) -> Option<&DeviceKind> {
        if let KeySource::Device(ref device_kind, _) = self {
            Some(device_kind)
        } else {
            None
        }
    }

    pub fn device_version(&self) -> Option<&Version> {
        if let KeySource::Device(_, ref version) = self {
            version.as_ref()
        } else {
            None
        }
    }

    /// Whether this key can sign a taproot descriptor, or a segwit one.
    pub fn is_compatible(&self, use_taproot: bool) -> bool {
        match self {
            KeySource::Device(device_kind, version) => {
                !use_taproot || is_compatible_with_tapminiscript(device_kind, version.as_ref())
            }
            KeySource::Airgapped(device) => device.capabilities.supports(if use_taproot {
                Capability::MiniscriptTaproot
            } else {
                Capability::MiniscriptSegwitV0
            }),
            _ => true,
        }
    }

    /// Why this key cannot sign a taproot descriptor, or a segwit one: the firmware of its
    /// device is too old, or the device will never support it.
    pub fn compatibility_warning(&self, use_taproot: bool) -> Option<String> {
        if self.is_compatible(use_taproot) {
            return None;
        }
        Some(match self {
            KeySource::Device(device_kind, _) => match min_taproot_version(device_kind) {
                Some(required) => t!(
                    "hw-taproot-firmware-outdated",
                    version = required.to_string()
                ),
                None => t!("hw-no-taproot-miniscript"),
            },
            _ if use_taproot => t!("hw-no-taproot-miniscript"),
            _ => t!("hw-no-segwit-miniscript"),
        })
    }

    /// For a key whose device we cannot inspect, the taproot support we have to
    /// take on trust, as a note and the help page backing it.
    pub fn taproot_note(&self) -> Option<(String, String)> {
        matches!(self, KeySource::Manual).then(|| {
            (
                t!("installer-manual-xpub-taproot-note"),
                crate::help::TAPROOT_COMPATIBLE_DEVICES_URL.to_string(),
            )
        })
    }

    pub fn is_manual(&self) -> bool {
        matches!(self, KeySource::Manual)
    }

    pub fn is_token(&self) -> bool {
        matches!(self, KeySource::Token(_, _))
    }

    pub fn kind(&self) -> KeySourceKind {
        match self {
            Self::Device(_, _) => KeySourceKind::Device,
            Self::Airgapped(_) => KeySourceKind::Airgapped,
            Self::HotSigner => KeySourceKind::HotSigner,
            Self::Manual => KeySourceKind::Manual,
            Self::Token(kind, _) => KeySourceKind::Token(*kind),
        }
    }

    pub fn airgapped_signer(&self) -> Option<&AirgappedDevice> {
        match self {
            KeySource::Airgapped(signer) => Some(signer),
            _ => None,
        }
    }

    pub fn token(&self) -> Option<&String> {
        if let KeySource::Token(_, ProviderKey { token, .. }) = self {
            Some(token)
        } else {
            None
        }
    }

    pub fn provider_key(&self) -> Option<ProviderKey> {
        if let KeySource::Token(_, provider_key) = self {
            Some(provider_key.clone())
        } else {
            None
        }
    }

    pub fn provider_key_kind(&self) -> Option<KeyKind> {
        if let KeySource::Token(key_kind, _) = self {
            Some(*key_kind)
        } else {
            None
        }
    }
}

/// The kind of `KeySource`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Copy)]
pub enum KeySourceKind {
    /// A hardware signing device.
    Device,
    Airgapped,
    /// A hot signer.
    HotSigner,
    /// A manually inserted xpub.
    Manual,
    /// A token for a key with the given kind.
    Token(KeyKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub source: KeySource,
    pub name: String,
    pub fingerprint: Fingerprint,
    pub key: DescriptorPublicKey,
    pub account: Option<ChildNumber>,
}

pub struct Path {
    pub keys: Vec<Option<Key>>,
    pub threshold: usize,
    pub sequence: PathSequence,
    pub warning: Option<PathWarning>,
}

impl Path {
    pub fn new(kind: PathKind) -> Self {
        let sequence = match kind {
            PathKind::Primary => PathSequence::Primary,
            PathKind::Recovery => PathSequence::Recovery(52_596), // displays "1y" in GUI
            PathKind::SafetyNet => PathSequence::SafetyNet,
        };
        Self {
            keys: vec![None],
            threshold: 1,
            sequence,
            warning: None,
        }
    }

    pub fn new_primary_path() -> Self {
        Self::new(PathKind::Primary)
    }

    pub fn new_recovery_path() -> Self {
        Self::new(PathKind::Recovery)
    }

    pub fn new_safety_net_path() -> Self {
        Self::new(PathKind::SafetyNet)
    }

    pub fn with_n_keys(mut self, n: usize) -> Self {
        self.keys = Vec::new();
        for _i in 0..n {
            self.keys.push(None);
        }
        self
    }

    pub fn with_threshold(mut self, t: usize) -> Self {
        self.threshold = if t > self.keys.len() {
            self.keys.len()
        } else {
            t
        };
        self
    }

    pub fn kind(&self) -> PathKind {
        self.sequence.path_kind()
    }

    pub fn valid(&self) -> bool {
        !self.keys.is_empty() && !self.keys.iter().any(|k| k.is_none()) && self.warning.is_none()
    }
}

/// The kind of spending path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    Primary,
    Recovery,
    SafetyNet,
}

impl PathKind {
    /// Whether a key with the given `KeySourceKind` can be chosen for this `PathKind`.
    pub fn can_choose_key_source_kind(&self, source_kind: &KeySourceKind) -> bool {
        match (self, source_kind) {
            // Safety net path only allows safety net keys.
            (Self::SafetyNet, KeySourceKind::Token(KeyKind::SafetyNet)) => true,
            (Self::SafetyNet, _) => false,
            // Safety net keys cannot be used in any other path kind.
            (_, KeySourceKind::Token(KeyKind::SafetyNet)) => false,
            // Enable/disable cosigner keys.
            (_, KeySourceKind::Token(KeyKind::Cosigner)) => ENABLE_COSIGNER_KEYS,
            _ => true,
        }
    }
}

/// The sequence of a spending path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathSequence {
    Primary,
    Recovery(u16), // this excludes zero, but we don't enforce it here.
    SafetyNet,
}

impl PathSequence {
    pub fn as_u16(&self) -> u16 {
        match self {
            Self::Primary => 0,
            Self::Recovery(s) => *s,
            Self::SafetyNet => u16::MAX,
        }
    }

    pub fn path_kind(&self) -> PathKind {
        match self {
            Self::Primary => PathKind::Primary,
            Self::Recovery(_) => PathKind::Recovery,
            Self::SafetyNet => PathKind::SafetyNet,
        }
    }
}

impl From<PathSequence> for PathKind {
    fn from(value: PathSequence) -> Self {
        value.path_kind()
    }
}

/// A path warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathWarning {
    DuplicateSequence,
    OnlyCosignerKeys,
    KeySourceKindDisallowed,
}

impl PathWarning {
    pub fn message(&self) -> String {
        match self {
            Self::DuplicateSequence => t!("installer-path-duplicate-sequence"),
            Self::OnlyCosignerKeys => t!("installer-path-only-cosigner-keys"),
            Self::KeySourceKindDisallowed => t!("installer-path-key-source-disallowed"),
        }
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use bip377::ll::response::{Capabilities, FirmwareVersion, ReleaseFlag};
    use liana::miniscript::bitcoin::bip32::Fingerprint;

    use crate::{airgap::device::AirgappedDevice, installer::descriptor::KeySource};

    fn qr_signer(capabilities: u32) -> KeySource {
        KeySource::Airgapped(AirgappedDevice {
            fingerprint: Fingerprint::from_str("9f141cf0").unwrap(),
            alias: None,
            vendor: "Blockstream".to_owned(),
            model: "Jade".to_owned(),
            version: FirmwareVersion {
                major: 1,
                minor: 0,
                patch: 0,
                flag: ReleaseFlag::Stable,
            },
            capabilities: Capabilities(capabilities),
            registrations: Vec::new(),
        })
    }

    #[test]
    fn a_segwit_only_qr_signer_is_refused_in_taproot() {
        let source = qr_signer(Capabilities::MINISCRIPT_SEGWIT_V0);
        assert!(source.is_compatible(false));
        assert!(source.compatibility_warning(false).is_none());
        assert!(!source.is_compatible(true));
        assert!(source.compatibility_warning(true).is_some());
    }

    #[test]
    fn a_taproot_qr_signer_is_accepted_in_taproot() {
        let source = qr_signer(Capabilities::MINISCRIPT_TAPROOT);
        assert!(source.is_compatible(true));
        assert!(source.compatibility_warning(true).is_none());
        assert!(!source.is_compatible(false));
        assert!(source.compatibility_warning(false).is_some());
    }

    #[test]
    fn a_qr_signer_without_miniscript_is_refused_in_any_descriptor() {
        let source = qr_signer(Capabilities::BIP380_DESCRIPTORS);
        assert!(!source.is_compatible(false));
        assert!(!source.is_compatible(true));
    }
}
