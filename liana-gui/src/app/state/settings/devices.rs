use std::marker::PhantomData;
use std::sync::Arc;

use bip377::{backend::rust_bitcoin::RustBitcoin, request};
use iced::{Subscription, Task};

use liana::miniscript::bitcoin::{bip32::Fingerprint, Network};
use liana_ui::widget::{modal, Element};

use crate::{
    airgap::{
        device::{get_descriptor_keys, AirgappedDevice, Answer, Signer},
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
                record_airgapped_registration, record_airgapped_signer, remove_airgapped_signer,
                AirgappedSignerStore,
            },
            State,
        },
        view,
        wallet::Wallet,
    },
    daemon::Daemon,
    dir::LianaDirectory,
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
    /// The QR exchange adding a device: its keys, then the wallet registration.
    airgap: Option<AirgapModal>,
    processing: bool,
    backend_signers: bool,
    settings: PhantomData<fn() -> S>,
}

impl<S: SettingsTrait> DevicesSettingsState<S> {
    pub fn new(data_dir: LianaDirectory, wallet: Arc<Wallet>) -> Self {
        Self {
            data_dir,
            wallet,
            warning: None,
            modal: None,
            airgap: None,
            processing: false,
            backend_signers: false,
            settings: PhantomData,
        }
    }

    pub fn with_backend_signers(mut self) -> Self {
        self.backend_signers = true;
        self
    }

    fn store(
        &self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        network: Network,
    ) -> AirgappedSignerStore {
        AirgappedSignerStore::new(self.backend_signers, self.data_dir.clone(), daemon, network)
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
        let device = AirgappedDevice::new(&signer, None);
        let register = self.open_airgap(
            Some(signer.fingerprint),
            crate::t!("airgap-register-title"),
            self.wallet.for_airgapped_signer(&device).register(),
            cache,
        );
        self.processing = true;
        let record = Task::perform(
            record_airgapped_signer::<S>(
                self.store(daemon, cache.network),
                signer,
                self.wallet.clone(),
            ),
            Message::WalletUpdated,
        );
        Task::batch([record, register])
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
                                Message::WalletUpdated,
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
                    .airgapped_signers
                    .iter()
                    .find(|device| device.fingerprint == *fingerprint)
                {
                    Some(device) => modal::Modal::new(
                        content,
                        view::settings::devices::device_details_modal(device, &self.wallet),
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
        match &self.airgap {
            Some(airgap) => airgap
                .subscription()
                .map(view::Message::Airgap)
                .map(Message::View),
            None => Subscription::none(),
        }
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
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
                match res {
                    Ok(wallet) => self.wallet = wallet,
                    Err(e) => self.warning = Some(e),
                }
                Task::none()
            }
            Message::View(view::Message::Settings(view::SettingsMessage::ShowDevice(
                fingerprint,
            ))) => {
                self.modal = Some(DeviceModal::Details(fingerprint));
                Task::none()
            }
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
                    remove_airgapped_signer::<S>(
                        self.store(daemon, cache.network),
                        fingerprint,
                        self.wallet.clone(),
                    ),
                    Message::WalletUpdated,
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
