use std::marker::PhantomData;
use std::sync::Arc;

use bip377::{backend::rust_bitcoin::RustBitcoin, request};
use iced::{Subscription, Task};

use liana::miniscript::bitcoin::{bip32::Fingerprint, Network};
use liana_ui::widget::{modal, Element};

use crate::{
    airgap::{
        device::{get_descriptor_keys, Answer, Signer},
        error::Error as AirgapError,
    },
    app::{
        cache::Cache,
        error::Error,
        menu::Menu,
        message::Message,
        settings::{LianaSettings, SettingsTrait},
        state::{
            airgap::{AirgapModal, AirgapOutcome, Message as AirgapMessage},
            settings::wallet::{
                record_airgapped_registration, record_airgapped_signer, register_wallet,
                remove_device, DeviceStore,
            },
            State,
        },
        view,
        wallet::Wallet,
    },
    daemon::Daemon,
    device::Device,
    dir::LianaDirectory,
    hw::{HardwareWallet, HardwareWallets},
};

/// A modal over the list, about one device.
enum DeviceModal {
    Details(Fingerprint),
    Remove(Fingerprint),
}

/// The settings section listing the recorded signing devices.
pub struct DevicesSettingsState<S = LianaSettings> {
    data_dir: LianaDirectory,
    wallet: Arc<Wallet>,
    warning: Option<Error>,
    modal: Option<DeviceModal>,
    /// The plugged devices: a device seen is recorded, a locked one is unlocked.
    hws: HardwareWallets,
    /// The QR exchange adding a device: its keys, then the wallet registration.
    airgap: Option<AirgapModal>,
    processing: bool,
    /// The USB device asked to register the wallet.
    registering: Option<Fingerprint>,
    backend_signers: bool,
    settings: PhantomData<fn() -> S>,
}

impl<S: SettingsTrait> DevicesSettingsState<S> {
    pub fn new(data_dir: LianaDirectory, wallet: Arc<Wallet>, network: Network) -> Self {
        Self {
            hws: HardwareWallets::new(data_dir.clone(), network).with_wallet(wallet.clone()),
            data_dir,
            wallet,
            warning: None,
            modal: None,
            airgap: None,
            processing: false,
            registering: None,
            backend_signers: false,
            settings: PhantomData,
        }
    }

    pub fn with_backend_signers(mut self) -> Self {
        self.backend_signers = true;
        self
    }

    fn store(&self, daemon: Arc<dyn Daemon + Sync + Send>, network: Network) -> DeviceStore {
        DeviceStore::new(self.backend_signers, self.data_dir.clone(), daemon, network)
    }

    fn open_airgap(
        &mut self,
        fingerprint: Option<Fingerprint>,
        title: String,
        request: Result<request::Body<RustBitcoin>, AirgapError>,
        cache: &Cache,
    ) -> Task<Message> {
        match request.and_then(|request| {
            AirgapModal::new(
                fingerprint,
                title,
                request,
                &cache.datadir_path,
                cache.variant,
            )
        }) {
            Ok((modal, task)) => {
                self.warning = None;
                self.airgap = Some(modal);
                task.map(view::Message::Airgap).map(Message::View)
            }
            Err(e) => {
                self.warning = Some(e.into());
                Task::none()
            }
        }
    }

    /// Records the device that sent its keys, then asks it to register the wallet.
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
        let device = Device::from_signer(&signer, None);
        let register = match device.airgapped() {
            Some(airgapped) => self.open_airgap(
                Some(signer.fingerprint),
                crate::t!("airgap-register-title"),
                self.wallet.for_airgapped_signer(airgapped).register(),
                cache,
            ),
            None => Task::none(),
        };
        self.processing = true;
        let record = Task::perform(
            record_airgapped_signer::<S>(
                self.store(daemon, cache.network),
                signer,
                self.wallet.clone(),
            ),
            Message::WalletChanged,
        );
        Task::batch([record, register])
    }

    /// Registers the wallet on a QR device over QR codes, on a USB one plugged in.
    fn on_register_device(
        &mut self,
        fingerprint: Fingerprint,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
    ) -> Task<Message> {
        if let Some(airgapped) = self.wallet.airgapped_signer(fingerprint) {
            // The page shows the exchange or its error, not the details on top.
            self.modal = None;
            let request = self.wallet.for_airgapped_signer(airgapped).register();
            return self.open_airgap(
                Some(fingerprint),
                crate::t!("airgap-register-title"),
                request,
                cache,
            );
        }
        let Some(HardwareWallet::Supported { device, .. }) = self
            .hws
            .list
            .iter()
            .find(|hw| hw.fingerprint() == Some(fingerprint))
        else {
            log::warn!("signing device {fingerprint} is not plugged");
            return Task::none();
        };
        self.warning = None;
        self.processing = true;
        self.registering = Some(fingerprint);
        Task::perform(
            register_wallet(
                self.data_dir.clone(),
                cache.network,
                device.clone(),
                fingerprint,
                self.wallet.clone(),
                daemon,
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
        let Some(modal) = self.airgap.as_mut() else {
            return Task::none();
        };
        let task = modal
            .update(action)
            .map(view::Message::Airgap)
            .map(Message::View);
        match modal.outcome.take() {
            Some(AirgapOutcome::Answer(answer)) => {
                let fingerprint = modal.fingerprint;
                self.airgap = None;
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
                                    self.store(daemon, cache.network),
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
                self.airgap = None;
                task
            }
            None => task,
        }
    }
}

impl<S: SettingsTrait + 'static> State for DevicesSettingsState<S> {
    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        let content = view::dashboard(
            &Menu::Settings,
            cache,
            None,
            view::settings::devices::devices_settings(
                self.warning.as_ref(),
                &self.wallet,
                &self.hws.list,
                self.processing,
            ),
        );
        if let Some(airgap) = &self.airgap {
            return modal::Modal::new(
                content,
                crate::view::airgap::modal(airgap, view::Message::Airgap),
            )
            .on_blur(Some(view::Message::Airgap(AirgapMessage::Cancel)))
            .into();
        }
        match &self.modal {
            Some(DeviceModal::Details(fingerprint)) => {
                match self
                    .wallet
                    .devices
                    .iter()
                    .find(|device| device.fingerprint == *fingerprint)
                {
                    Some(device) => modal::Modal::new(
                        content,
                        view::settings::devices::device_details_modal(
                            device,
                            &self.wallet,
                            &self.hws.list,
                            self.processing,
                        ),
                    )
                    .on_blur(Some(view::Message::Close))
                    .into(),
                    None => content,
                }
            }
            Some(DeviceModal::Remove(fingerprint)) => modal::Modal::new(
                content,
                view::settings::devices::remove_device_modal(*fingerprint),
            )
            .on_blur(Some(view::Message::Settings(
                view::SettingsMessage::CancelRemoveDevice,
            )))
            .into(),
            None => content,
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let hws = self.hws.refresh().map(Message::HardwareWallets);
        match &self.airgap {
            Some(airgap) => Subscription::batch([
                hws,
                airgap
                    .subscription()
                    .map(view::Message::Airgap)
                    .map(Message::View),
            ]),
            None => hws,
        }
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::HardwareWallets(msg) => match self.hws.update(msg) {
                Ok(task) => task.map(Message::HardwareWallets),
                Err(e) => {
                    self.warning = Some(e.into());
                    Task::none()
                }
            },
            Message::View(view::Message::Settings(view::SettingsMessage::AddDevice)) => self
                .open_airgap(
                    None,
                    crate::t!("airgap-add-signer-title"),
                    Ok(get_descriptor_keys(&self.wallet.main_descriptor)),
                    cache,
                ),
            Message::View(view::Message::Airgap(action)) => self.on_airgap(action, daemon, cache),
            Message::WalletUpdated(res) => {
                self.processing = false;
                let registering = self.registering.take();
                match res {
                    Ok(wallet) => {
                        self.wallet = wallet;
                        // Most devices keep no token of the registration: mark it on the device.
                        if let Some(HardwareWallet::Supported { registered, .. }) = self
                            .hws
                            .list
                            .iter_mut()
                            .find(|hw| registering.is_some() && hw.fingerprint() == registering)
                        {
                            *registered = Some(true);
                        }
                    }
                    // The user said no on the device, nothing to report.
                    Err(Error::HardwareWallet(async_hwi::Error::UserRefused)) => {}
                    Err(e) => {
                        // The page shows the error, not the details on top.
                        self.modal = None;
                        self.warning = Some(e);
                    }
                }
                Task::none()
            }
            Message::DevicesRecorded(wallet) => {
                self.wallet = wallet;
                Task::none()
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ShowDevice(
                fingerprint,
            ))) => {
                self.modal = Some(DeviceModal::Details(fingerprint));
                Task::none()
            }
            Message::View(view::Message::Settings(view::SettingsMessage::RegisterDevice(
                fingerprint,
            ))) => self.on_register_device(fingerprint, daemon, cache),
            Message::View(view::Message::Settings(view::SettingsMessage::RemoveDevice(
                fingerprint,
            ))) => {
                self.modal = Some(DeviceModal::Remove(fingerprint));
                Task::none()
            }
            Message::View(view::Message::Close)
            | Message::View(view::Message::Settings(view::SettingsMessage::CancelRemoveDevice)) => {
                self.modal = None;
                Task::none()
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ConfirmRemoveDevice)) => {
                let Some(DeviceModal::Remove(fingerprint)) = self.modal.take() else {
                    return Task::none();
                };
                self.warning = None;
                self.processing = true;
                Task::perform(
                    remove_device::<S>(self.store(daemon, cache.network), fingerprint),
                    Message::WalletChanged,
                )
            }
            _ => Task::none(),
        }
    }

    fn reload(
        &mut self,
        _daemon: Arc<dyn Daemon + Sync + Send>,
        wallet: Arc<Wallet>,
    ) -> Task<Message> {
        self.wallet = wallet;
        self.warning = None;
        self.modal = None;
        Task::none()
    }
}

impl<S: SettingsTrait + 'static> From<DevicesSettingsState<S>> for Box<dyn State> {
    fn from(s: DevicesSettingsState<S>) -> Box<dyn State> {
        Box::new(s)
    }
}

#[cfg(test)]
mod tests {
    use std::{str::FromStr, sync::Arc};

    use async_hwi::DeviceKind;
    use bip377::ll::response::Capabilities;
    use iced::futures::StreamExt;
    use iced_runtime::{task::into_stream, Action};
    use liana::{
        descriptors::LianaDescriptor, miniscript::bitcoin::bip32::Fingerprint, temp_dir::TempDir,
    };

    use crate::{
        airgap::device::Registration,
        app::{
            cache::Cache,
            message::Message,
            settings::{LianaSettings, SETTINGS_FILE_NAME},
            state::{settings::devices::DevicesSettingsState, State},
            view,
            wallet::Wallet,
        },
        daemon::client::Lianad,
        device::{Airgapped, Device, DeviceType},
        dir::LianaDirectory,
        utils::mock::Daemon,
    };

    const DESCRIPTOR: &str =
        include_str!("../../../../test_assets/airgap/multisig-testnet.descriptor");

    #[tokio::test]
    async fn removing_a_device_keeps_the_devices_recorded_meanwhile() {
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
        let mut state = DevicesSettingsState::<LianaSettings>::new(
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
        let _ = state.update(
            daemon.clone(),
            &cache,
            Message::DevicesRecorded(Arc::new(recorded.clone())),
        );
        let _ = state.update(
            daemon.clone(),
            &cache,
            Message::View(view::Message::Settings(
                view::SettingsMessage::RemoveDevice(fingerprint),
            )),
        );
        let task = state.update(
            daemon.clone(),
            &cache,
            Message::View(view::Message::Settings(
                view::SettingsMessage::ConfirmRemoveDevice,
            )),
        );
        let mut stream = into_stream(task).unwrap();
        while let Some(action) = stream.next().await {
            if let Action::Output(Message::WalletChanged(res)) = action {
                let res = res.map(|change| {
                    recorded.apply(change);
                    Arc::new(recorded.clone())
                });
                let _ = state.update(daemon.clone(), &cache, Message::WalletUpdated(res));
            }
        }

        assert!(state.warning.is_none());
        assert!(state.wallet.devices.contains(&ledger));
        assert!(state.wallet.airgapped_signer(fingerprint).is_none());
    }

    #[test]
    fn a_failed_registration_closes_the_details_to_show_its_error() {
        let tmp_dir = TempDir::new();
        let data_dir = LianaDirectory::new(tmp_dir.path().to_path_buf());
        let cache = Cache::default();
        let wallet = Wallet::new(LianaDescriptor::from_str(DESCRIPTOR.trim()).unwrap());
        let fingerprint = Fingerprint::from_str("9f141cf0").unwrap();
        // No capability known, so no descriptor form to send.
        let signer = Device {
            device_type: DeviceType::Airgapped(Airgapped {
                capabilities: Capabilities(0),
                registrations: Vec::new(),
            }),
            ..Device::from_usb(DeviceKind::Jade, fingerprint, None)
        };
        let mut state = DevicesSettingsState::<LianaSettings>::new(
            data_dir,
            Arc::new(wallet.with_devices(&[signer])),
            cache.network,
        );
        let daemon = Arc::new(Lianad::new(Daemon::new(Vec::new()).run()));
        for message in [
            view::SettingsMessage::ShowDevice(fingerprint),
            view::SettingsMessage::RegisterDevice(fingerprint),
        ] {
            let _ = state.update(
                daemon.clone(),
                &cache,
                Message::View(view::Message::Settings(message)),
            );
        }

        assert!(state.modal.is_none());
        assert!(state.airgap.is_none());
        assert!(state.warning.is_some());
    }
}
