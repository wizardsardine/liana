use std::collections::HashSet;

use async_hwi::{DeviceKind, Version};
use bip377::ll::response::{Capabilities, FirmwareVersion, ReleaseFlag};
use liana::miniscript::bitcoin::bip32::Fingerprint;
use serde::{Deserialize, Serialize};

use crate::{
    airgap::device::{Registration, Signer},
    hw::HardwareWallet,
};

/// A signing device seen by the wallet, whatever the way it talks to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub fingerprint: Fingerprint,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    pub vendor: String,
    pub model: String,
    pub version: String,
    #[serde(flatten)]
    pub device_type: DeviceType,
}

/// How the wallet talks to a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceType {
    Usb,
    Airgapped(Airgapped),
}

/// What a device answering BIP-377 requests over QR codes carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Airgapped {
    pub capabilities: Capabilities,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub registrations: Vec<Registration>,
}

impl Airgapped {
    pub fn registration(&self, descriptor_checksum: &str) -> Option<&Registration> {
        self.registrations
            .iter()
            .find(|registration| registration.is_for_descriptor(descriptor_checksum))
    }

    pub fn record(&mut self, registration: Registration) {
        if registration.descriptor_checksum.is_none() {
            return;
        }
        self.registrations
            .retain(|known| known.descriptor_checksum != registration.descriptor_checksum);
        self.registrations.push(registration);
    }
}

impl Device {
    pub fn from_signer(signer: &Signer, alias: Option<String>) -> Self {
        Self {
            fingerprint: signer.fingerprint,
            alias,
            vendor: signer.vendor.clone(),
            model: signer.model.clone(),
            version: firmware_version(&signer.version),
            device_type: DeviceType::Airgapped(Airgapped {
                capabilities: signer.capabilities,
                registrations: Vec::new(),
            }),
        }
    }

    /// The model is left empty, a kind covers several. An unknown version is left empty.
    pub fn from_usb(kind: DeviceKind, fingerprint: Fingerprint, version: Option<&Version>) -> Self {
        let vendor = match kind {
            DeviceKind::BitBox02 => "BitBox",
            DeviceKind::Coldcard => "Coldcard",
            DeviceKind::Specter | DeviceKind::SpecterSimulator => "Specter",
            DeviceKind::Ledger | DeviceKind::LedgerSimulator => "Ledger",
            DeviceKind::Jade => "Jade",
        };
        Self {
            fingerprint,
            alias: None,
            vendor: vendor.to_owned(),
            model: String::new(),
            version: version.map(ToString::to_string).unwrap_or_default(),
            device_type: DeviceType::Usb,
        }
    }

    /// The model, else the vendor.
    pub fn label(&self) -> &str {
        if self.model.is_empty() {
            &self.vendor
        } else {
            &self.model
        }
    }

    /// Specter devices read the address QR code.
    pub fn reads_address_qr(&self) -> bool {
        self.vendor == "Specter"
    }

    pub fn airgapped(&self) -> Option<&Airgapped> {
        match &self.device_type {
            DeviceType::Airgapped(airgapped) => Some(airgapped),
            DeviceType::Usb => None,
        }
    }

    pub fn airgapped_mut(&mut self) -> Option<&mut Airgapped> {
        match &mut self.device_type {
            DeviceType::Airgapped(airgapped) => Some(airgapped),
            DeviceType::Usb => None,
        }
    }

    /// Keeps the known fields, fills the empty ones, becomes air-gapped if the other is and adds
    /// the registrations.
    pub fn merge(&mut self, other: Device) {
        if self.alias.is_none() {
            self.alias = other.alias;
        }
        if self.vendor.is_empty() {
            self.vendor = other.vendor;
        }
        if self.model.is_empty() {
            self.model = other.model;
        }
        if self.version.is_empty() {
            self.version = other.version;
        }
        match (&mut self.device_type, other.device_type) {
            (DeviceType::Airgapped(known), DeviceType::Airgapped(other)) => {
                for registration in other.registrations {
                    known.record(registration);
                }
            }
            (DeviceType::Usb, other) => self.device_type = other,
            (DeviceType::Airgapped(_), DeviceType::Usb) => {}
        }
    }

    /// Takes what the device just told about itself, keeps the vendor, the alias and the
    /// registrations.
    pub fn refresh(&mut self, seen: Device) {
        if self.vendor.is_empty() {
            self.vendor = seen.vendor;
        }
        if !seen.model.is_empty() {
            self.model = seen.model;
        }
        if !seen.version.is_empty() {
            self.version = seen.version;
        }
        if self.alias.is_none() {
            self.alias = seen.alias;
        }
        match (&mut self.device_type, seen.device_type) {
            (DeviceType::Airgapped(known), DeviceType::Airgapped(seen)) => {
                known.capabilities = seen.capabilities;
                for registration in seen.registrations {
                    known.record(registration);
                }
            }
            (DeviceType::Usb, seen) => self.device_type = seen,
            (DeviceType::Airgapped(_), DeviceType::Usb) => {}
        }
    }
}

/// The devices not plugged in.
pub fn unplugged<'a>(
    devices: &'a [Device],
    hws: &[HardwareWallet],
) -> impl Iterator<Item = &'a Device> {
    let plugged: HashSet<Fingerprint> =
        hws.iter().filter_map(HardwareWallet::fingerprint).collect();
    devices
        .iter()
        .filter(move |device| !plugged.contains(&device.fingerprint))
}

pub fn save_device(devices: &mut Vec<Device>, device: Device) {
    match devices
        .iter_mut()
        .find(|known| known.fingerprint == device.fingerprint)
    {
        Some(known) => known.merge(device),
        None => devices.push(device),
    }
}

/// Records a device just seen, returns whether the list changed.
pub fn save_seen_device(devices: &mut Vec<Device>, device: Device) -> bool {
    match devices
        .iter_mut()
        .find(|known| known.fingerprint == device.fingerprint)
    {
        Some(known) => {
            let before = known.clone();
            known.refresh(device);
            *known != before
        }
        None => {
            devices.push(device);
            true
        }
    }
}

pub fn firmware_version(version: &FirmwareVersion) -> String {
    let base = format!("{}.{}.{}", version.major, version.minor, version.patch);
    match version.flag {
        ReleaseFlag::Stable => base,
        ReleaseFlag::Alpha(number) => format!("{base}-alpha{number}"),
        ReleaseFlag::Beta(number) => format!("{base}-beta{number}"),
        ReleaseFlag::ReleaseCandidate(number) => format!("{base}-rc{number}"),
        ReleaseFlag::Unknown { number, .. } => format!("{base}-prerelease{number}"),
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use async_hwi::{DeviceKind, Version};
    use bip377::ll::response::{Capabilities, FirmwareVersion, ReleaseFlag};
    use liana::miniscript::bitcoin::bip32::Fingerprint;

    use crate::{
        airgap::device::Registration,
        device::{firmware_version, save_device, save_seen_device, Airgapped, Device, DeviceType},
    };

    fn device(registration: Registration) -> Device {
        let mut airgapped = Airgapped {
            capabilities: Capabilities(7),
            registrations: Vec::new(),
        };
        airgapped.record(registration);
        Device {
            fingerprint: Fingerprint::from_str("9f141cf0").unwrap(),
            alias: Some("Cold signer".to_owned()),
            vendor: "Vendor".to_owned(),
            model: "Model".to_owned(),
            version: "1.2.3".to_owned(),
            device_type: DeviceType::Airgapped(airgapped),
        }
    }

    fn airgapped(device: &Device) -> &Airgapped {
        device.airgapped().unwrap()
    }

    #[test]
    fn a_device_keeps_a_registration_per_descriptor() {
        let mut device = device(Registration {
            descriptor_checksum: Some("u768v50p".to_owned()),
            stored: Some(false),
            proof: Some(vec![7; 32]),
        });
        device.airgapped_mut().unwrap().record(Registration {
            descriptor_checksum: Some("another".to_owned()),
            stored: Some(true),
            proof: None,
        });

        let json = serde_json::to_value(&device).unwrap();
        assert_eq!(json["registrations"][0]["proof"], "07".repeat(32));
        let read: Device = serde_json::from_value(json).unwrap();
        assert_eq!(read, device);

        let wallet = airgapped(&read).registration("u768v50p").unwrap();
        assert_eq!(wallet.proof, Some(vec![7; 32]));
        assert_eq!(wallet.stored, Some(false));
        let other = airgapped(&read).registration("another").unwrap();
        assert_eq!(other.stored, Some(true));
        assert_eq!(other.proof, None);
        assert_eq!(airgapped(&read).registration("unknown"), None);
    }

    #[test]
    fn saving_a_known_device_adds_its_registration() {
        let mut devices = vec![device(Registration {
            descriptor_checksum: Some("u768v50p".to_owned()),
            stored: Some(true),
            proof: None,
        })];
        save_device(
            &mut devices,
            device(Registration {
                descriptor_checksum: Some("another".to_owned()),
                stored: Some(false),
                proof: Some(vec![1; 32]),
            }),
        );
        save_device(&mut devices, device(Registration::default()));

        assert_eq!(devices.len(), 1);
        assert_eq!(airgapped(&devices[0]).registrations.len(), 2);
        assert!(airgapped(&devices[0]).registration("u768v50p").is_some());
    }

    #[test]
    fn merging_a_device_keeps_the_known_fields() {
        let mut known = device(Registration {
            descriptor_checksum: Some("u768v50p".to_owned()),
            stored: Some(true),
            proof: None,
        });
        let kept = known.clone();
        let mut incoming = device(Registration {
            descriptor_checksum: Some("another".to_owned()),
            stored: Some(false),
            proof: Some(vec![1; 32]),
        });
        incoming.alias = Some("From a backup".to_owned());
        incoming.vendor = String::new();
        incoming.model = String::new();
        incoming.version = "0.9.0".to_owned();
        incoming.airgapped_mut().unwrap().capabilities = Capabilities(0);

        known.merge(incoming);

        assert_eq!(known.alias, kept.alias);
        assert_eq!(known.vendor, kept.vendor);
        assert_eq!(known.model, kept.model);
        assert_eq!(known.version, kept.version);
        assert_eq!(
            airgapped(&known).capabilities,
            airgapped(&kept).capabilities
        );
        assert!(airgapped(&known).registration("u768v50p").is_some());
        assert_eq!(
            airgapped(&known).registration("another").unwrap().proof,
            Some(vec![1; 32])
        );
    }

    #[test]
    fn merging_a_qr_device_into_a_usb_one_adds_its_qr_part() {
        let mut known = Device::from_usb(
            DeviceKind::Jade,
            Fingerprint::from_str("9f141cf0").unwrap(),
            None,
        );
        let incoming = device(Registration::default());
        known.merge(incoming.clone());
        assert_eq!(known.vendor, "Jade");
        assert_eq!(known.alias, incoming.alias);
        assert_eq!(known.model, incoming.model);
        assert_eq!(known.version, incoming.version);
        assert_eq!(known.device_type, incoming.device_type);
    }

    #[test]
    fn a_device_seen_over_usb_then_qr_keeps_its_vendor_and_takes_the_qr_fields() {
        let fingerprint = Fingerprint::from_str("9f141cf0").unwrap();
        let mut devices = vec![Device::from_usb(DeviceKind::Jade, fingerprint, None)];
        let scanned = device(Registration::default());

        assert!(save_seen_device(&mut devices, scanned.clone()));
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].vendor, "Jade");
        assert_eq!(devices[0].alias, scanned.alias);
        assert_eq!(devices[0].model, scanned.model);
        assert_eq!(devices[0].version, scanned.version);
        assert_eq!(devices[0].device_type, scanned.device_type);

        assert!(!save_seen_device(&mut devices, scanned));
        assert!(!save_seen_device(
            &mut devices,
            Device::from_usb(DeviceKind::Jade, fingerprint, None),
        ));
        assert_eq!(devices[0].vendor, "Jade");
    }

    #[test]
    fn a_device_seen_over_qr_then_usb_keeps_its_vendor_and_its_qr_fields() {
        let fingerprint = Fingerprint::from_str("9f141cf0").unwrap();
        let mut devices = vec![device(Registration {
            descriptor_checksum: Some("u768v50p".to_owned()),
            stored: Some(true),
            proof: None,
        })];
        let kept = devices[0].clone();

        assert!(!save_seen_device(
            &mut devices,
            Device::from_usb(DeviceKind::Jade, fingerprint, None),
        ));
        assert_eq!(devices[0], kept);

        assert!(!save_seen_device(
            &mut devices,
            device(Registration::default())
        ));
        assert_eq!(devices[0], kept);
    }

    #[test]
    fn a_seen_usb_device_updates_its_record() {
        let fingerprint = Fingerprint::from_str("9f141cf0").unwrap();
        let version = Version {
            major: 2,
            minor: 1,
            patch: 0,
            prerelease: Some("rc1".to_owned()),
        };
        let mut devices = vec![device(Registration {
            descriptor_checksum: Some("u768v50p".to_owned()),
            stored: Some(true),
            proof: None,
        })];
        let kept = devices[0].clone();

        assert!(save_seen_device(
            &mut devices,
            Device::from_usb(DeviceKind::Specter, fingerprint, Some(&version)),
        ));
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].vendor, kept.vendor);
        assert_eq!(devices[0].model, kept.model);
        assert_eq!(devices[0].version, "2.1.0-rc1");
        assert_eq!(devices[0].alias, kept.alias);
        assert_eq!(devices[0].device_type, kept.device_type);

        assert!(!save_seen_device(
            &mut devices,
            Device::from_usb(DeviceKind::Specter, fingerprint, None),
        ));
        assert_eq!(devices[0].version, "2.1.0-rc1");

        let other = Fingerprint::from_str("00000001").unwrap();
        assert!(save_seen_device(
            &mut devices,
            Device::from_usb(DeviceKind::Ledger, other, None),
        ));
        assert_eq!(devices[1].version, "");
        assert_eq!(devices[1].device_type, DeviceType::Usb);
    }

    #[test]
    fn a_seen_qr_device_takes_the_scanned_fields_and_keeps_its_registrations() {
        let mut devices = vec![device(Registration {
            descriptor_checksum: Some("u768v50p".to_owned()),
            stored: Some(true),
            proof: None,
        })];
        let mut scanned = device(Registration::default());
        scanned.alias = Some("Scanned".to_owned());
        scanned.vendor = "New vendor".to_owned();
        scanned.version = "1.3.0".to_owned();
        scanned.airgapped_mut().unwrap().capabilities = Capabilities(3);

        assert!(save_seen_device(&mut devices, scanned));
        assert_eq!(devices[0].alias.as_deref(), Some("Cold signer"));
        assert_eq!(devices[0].vendor, "Vendor");
        assert_eq!(devices[0].version, "1.3.0");
        assert_eq!(airgapped(&devices[0]).capabilities, Capabilities(3));
        assert!(airgapped(&devices[0]).registration("u768v50p").is_some());
    }

    #[test]
    fn the_label_is_the_model_else_the_vendor() {
        let mut device = device(Registration::default());
        assert_eq!(device.label(), "Model");
        device.model = String::new();
        assert_eq!(device.label(), "Vendor");
    }

    #[test]
    fn the_firmware_version_keeps_its_pre_release_number() {
        for (flag, expected) in [
            (ReleaseFlag::Stable, "1.2.3"),
            (ReleaseFlag::Alpha(1), "1.2.3-alpha1"),
            (ReleaseFlag::Beta(3), "1.2.3-beta3"),
            (ReleaseFlag::ReleaseCandidate(2), "1.2.3-rc2"),
            (
                ReleaseFlag::Unknown {
                    channel: 0,
                    number: 4,
                },
                "1.2.3-prerelease4",
            ),
        ] {
            let version = FirmwareVersion {
                major: 1,
                minor: 2,
                patch: 3,
                flag,
            };
            assert_eq!(firmware_version(&version), expected);
        }
    }
}
