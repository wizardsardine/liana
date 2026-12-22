use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use iced::{Length, Subscription, Task};
use liana::miniscript::bitcoin::{
    bip32::{ChildNumber, Fingerprint},
    Address, Network,
};
use liana_ui::{component::form, widget::modal, widget::*};

use crate::{
    airgap::device::Answer,
    app::{
        cache::Cache,
        error::Error,
        menu::Menu,
        message::Message,
        state::{
            airgap::{AirgapModal, AirgapOutcome, Message as AirgapMessage},
            label::LabelsEdited,
            State,
        },
        view,
        wallet::Wallet,
    },
    daemon::{
        model::{LabelItem, Labelled, LabelsLoader},
        Daemon,
    },
    device::{self, Device},
    dir::LianaDirectory,
    hw::{HardwareWallet, HardwareWallets},
};

const PREV_ADDRESSES_PAGE_SIZE: usize = 20;

#[allow(clippy::large_enum_variant)]
pub enum Modal {
    VerifyAddress(VerifyAddressModal),
    ShowQrCode(ShowQrCodeModal),
    EditLabel(String),
    NewAddress(NewAddressModal),
    None,
}

#[derive(Debug, Default)]
pub struct Addresses {
    list: Vec<Address>,
    derivation_indexes: Vec<ChildNumber>,
    labels: HashMap<String, String>,
}

impl Addresses {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.derivation_indexes.is_empty() && self.labels.is_empty()
    }
}

impl Labelled for Addresses {
    fn labelled(&self) -> Vec<LabelItem> {
        self.list
            .iter()
            .map(|a| LabelItem::Address(a.clone()))
            .collect()
    }
    fn labels(&mut self) -> &mut HashMap<String, String> {
        &mut self.labels
    }
}

pub struct ReceivePanel {
    data_dir: LianaDirectory,
    wallet: Arc<Wallet>,
    prev_addresses: Addresses,
    prev_continue_from: Option<ChildNumber>,
    show_prev_addresses: bool,
    labels_edited: LabelsEdited,
    modal: Modal,
    warning: Option<Error>,
    processing: bool,
}

impl ReceivePanel {
    pub fn new(data_dir: LianaDirectory, wallet: Arc<Wallet>) -> Self {
        Self {
            data_dir,
            wallet,
            prev_addresses: Addresses::default(),
            prev_continue_from: None,
            show_prev_addresses: false,
            labels_edited: LabelsEdited::default(),
            modal: Modal::None,
            warning: None,
            processing: false,
        }
    }

    pub fn address(&self, i: usize) -> Option<&Address> {
        self.prev_addresses.list.get(i)
    }

    pub fn derivation_index(&self, i: usize) -> Option<&ChildNumber> {
        self.prev_addresses.derivation_indexes.get(i)
    }
}

impl State for ReceivePanel {
    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        let content = view::dashboard(
            &Menu::Receive,
            cache,
            self.warning.as_ref(),
            view::receive::receive(
                &self.prev_addresses.list,
                &self.prev_addresses.labels,
                self.show_prev_addresses,
                self.labels_edited.cache(),
                self.prev_continue_from.is_none(),
                self.processing,
            ),
        );

        match &self.modal {
            Modal::VerifyAddress(m) => modal::Modal::new(content, m.view())
                .on_blur(Some(m.on_blur()))
                .into(),
            Modal::ShowQrCode(m) => modal::Modal::new(content, m.view())
                .on_blur(Some(view::Message::Close))
                .into(),
            Modal::EditLabel(addr) => {
                let value = self
                    .labels_edited
                    .cache()
                    .get(addr)
                    .expect("seeded when EditLabel modal opened");
                modal::Modal::new(content, view::receive::edit_label_modal(addr, value))
                    .on_blur(Some(view::Message::Label(
                        vec![addr.clone()],
                        view::LabelMessage::Cancel,
                    )))
                    .into()
            }
            Modal::NewAddress(m) => {
                // No blur-to-close while the label is saving and the address is revealing.
                let on_blur = (!m.is_processing())
                    .then_some(view::Message::NewAddress(view::NewAddressMessage::Close));
                modal::Modal::new(content, m.view()).on_blur(on_blur).into()
            }
            Modal::None => content,
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        match &self.modal {
            Modal::VerifyAddress(modal) => modal.subscription(),
            Modal::NewAddress(m) => m
                .verify_sub()
                .map(VerifyAddressModal::subscription)
                .unwrap_or_else(Subscription::none),
            _ => Subscription::none(),
        }
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::Label(items, view::LabelMessage::Edit)) => {
                let addr = items.into_iter().next().unwrap_or_default();
                let current = self
                    .prev_addresses
                    .labels
                    .get(&addr)
                    .cloned()
                    .unwrap_or_default();
                self.labels_edited.edit(addr.clone(), current);
                self.modal = Modal::EditLabel(addr);
                Task::none()
            }
            Message::View(view::Message::Label(_, view::LabelMessage::Confirm))
            | Message::View(view::Message::Label(_, view::LabelMessage::Cancel)) => {
                self.modal = Modal::None;
                match self.labels_edited.update(
                    daemon,
                    message,
                    std::iter::once(&mut self.prev_addresses as &mut dyn LabelsLoader),
                ) {
                    Ok(cmd) => cmd,
                    Err(e) => {
                        self.warning = Some(e);
                        Task::none()
                    }
                }
            }
            Message::View(view::Message::Label(_, _)) | Message::LabelsUpdated(_) => {
                match self.labels_edited.update(
                    daemon,
                    message,
                    std::iter::once(&mut self.prev_addresses as &mut dyn LabelsLoader),
                ) {
                    Ok(cmd) => cmd,
                    Err(e) => {
                        self.warning = Some(e);
                        Task::none()
                    }
                }
            }
            Message::ReceiveAddress(res) => {
                // Reveal-and-label completed: record the revealed address and switch the
                // modal to its show step.
                match res {
                    Ok((address, index)) => {
                        self.warning = None;
                        if let Modal::NewAddress(m) = &mut self.modal {
                            if let Some(label) = m.revealed(address.clone(), index) {
                                let key = LabelItem::Address(address.clone()).to_string();
                                self.prev_addresses.list.insert(0, address);
                                self.prev_addresses.derivation_indexes.insert(0, index);
                                self.prev_addresses.labels.insert(key, label);
                            }
                        }
                    }
                    Err(e) => {
                        self.warning = Some(e);
                        self.modal = Modal::None;
                    }
                }
                Task::none()
            }
            Message::View(view::Message::NewAddress(msg)) => match msg {
                view::NewAddressMessage::LabelEdited(s) => {
                    if let Modal::NewAddress(m) = &mut self.modal {
                        m.edit_label(s);
                    }
                    Task::none()
                }
                view::NewAddressMessage::Confirm => {
                    // Reveal first, then store the label on the address that was actually
                    // revealed. Labelling the revealed address (not a guessed one) makes a
                    // mislabel impossible; the worst case is a missing label.
                    let label = if let Modal::NewAddress(m) = &mut self.modal {
                        m.start_reveal()
                    } else {
                        None
                    };
                    if let Some(label) = label {
                        let daemon = daemon.clone();
                        let wallet = self.wallet.clone();
                        let network = cache.network;
                        Task::perform(
                            async move {
                                let res = daemon.get_new_address().await?;
                                check_receive_address(
                                    &wallet,
                                    &res.address,
                                    res.derivation_index,
                                    network,
                                )?;
                                let updates = HashMap::from([(
                                    LabelItem::Address(res.address.clone()),
                                    Some(label),
                                )]);
                                if let Err(e) = daemon.update_labels(&updates).await {
                                    // FIXME: should we add a retry or error mechanism here?
                                    tracing::warn!(
                                        "failed to store label for {}: {e}",
                                        res.address
                                    );
                                }
                                Ok((res.address, res.derivation_index))
                            },
                            Message::ReceiveAddress,
                        )
                    } else {
                        Task::none()
                    }
                }
                view::NewAddressMessage::Verify => {
                    let verify = if let Modal::NewAddress(m) = &self.modal {
                        m.shown().map(|(address, index)| {
                            VerifyAddressModal::new(
                                self.data_dir.clone(),
                                self.wallet.clone(),
                                cache.network,
                                address.clone(),
                                index,
                            )
                        })
                    } else {
                        None
                    };
                    if let (Modal::NewAddress(m), Some(verify)) = (&mut self.modal, verify) {
                        m.set_sub(NewAddressSubModal::Verify(verify));
                    }
                    Task::none()
                }
                view::NewAddressMessage::ShowQr => {
                    let qr = if let Modal::NewAddress(m) = &self.modal {
                        m.shown()
                            .map(|(address, _)| ShowQrCodeModal::new(address, None))
                    } else {
                        None
                    };
                    if let (Modal::NewAddress(m), Some(qr)) = (&mut self.modal, qr) {
                        m.set_sub(NewAddressSubModal::Qr(qr));
                    }
                    Task::none()
                }
                view::NewAddressMessage::Close => {
                    self.modal = Modal::None;
                    Task::none()
                }
            },
            Message::View(view::Message::Close) => {
                // Closing a stacked sub-modal returns to the show-address modal.
                if let Modal::NewAddress(m) = &mut self.modal {
                    if m.close_sub() {
                        return Task::none();
                    }
                }
                self.modal = Modal::None;
                Task::none()
            }
            Message::View(view::Message::Select(i)) => {
                let (address, index) = (
                    self.address(i).expect("Must be present"),
                    self.derivation_index(i).expect("Must be present"),
                );
                self.modal = Modal::VerifyAddress(VerifyAddressModal::new(
                    self.data_dir.clone(),
                    self.wallet.clone(),
                    cache.network,
                    address.clone(),
                    *index,
                ));
                Task::none()
            }
            Message::View(view::Message::NextReceiveAddress) => {
                self.modal = Modal::NewAddress(NewAddressModal::new());
                Task::none()
            }
            Message::View(view::Message::ToggleShowPreviousAddresses) => {
                self.show_prev_addresses = !self.show_prev_addresses;
                Task::none()
            }
            Message::RevealedAddresses(res, start_index) => {
                self.processing = false;
                match res {
                    Ok(revealed) => {
                        self.warning = None;
                        // Make sure these results are for the expected continuation.
                        // The start index can only be None for the first request when there are no prev addresses saved.
                        if self.prev_continue_from == start_index
                            && (start_index.is_some() || self.prev_addresses.is_empty())
                        {
                            if let Err(e) = revealed.addresses.iter().try_for_each(|entry| {
                                check_receive_address(
                                    &self.wallet,
                                    &entry.address,
                                    entry.index,
                                    cache.network,
                                )
                            }) {
                                self.warning = Some(e);
                                return Task::none();
                            }
                            for entry in revealed.addresses.iter() {
                                // A new wallet always has index 0 "revealed", but we ignore it as
                                // it was not generated by the user.
                                if entry.index == 0.into() {
                                    continue;
                                }
                                self.prev_addresses.list.push(entry.address.clone());
                                self.prev_addresses.derivation_indexes.push(entry.index);
                                if let Some(label) = &entry.label {
                                    self.prev_addresses.labels.insert(
                                        LabelItem::from(entry.address.clone()).to_string(),
                                        label.clone(),
                                    );
                                }
                            }
                            self.prev_continue_from = revealed.continue_from;
                        }
                    }
                    Err(e) => {
                        self.warning = Some(e);
                    }
                };
                Task::none()
            }
            Message::View(view::Message::Next) => {
                if self.prev_continue_from.is_some() {
                    self.processing = true;
                    let start_index = self.prev_continue_from;
                    Task::perform(
                        async move {
                            (
                                daemon
                                    .list_revealed_addresses(
                                        false,
                                        true,
                                        PREV_ADDRESSES_PAGE_SIZE,
                                        start_index,
                                    )
                                    .await
                                    .map_err(|e| e.into()),
                                start_index,
                            )
                        },
                        |(res, start_index)| Message::RevealedAddresses(res, start_index),
                    )
                } else {
                    Task::none()
                }
            }
            Message::View(view::Message::ShowAddressQrCode(view::AddressQrSource::Row(i))) => {
                // The address QR code does not encode the derivation index.
                if let Some(address) = self.address(i) {
                    self.modal = Modal::ShowQrCode(ShowQrCodeModal::new(address, None));
                }
                Task::none()
            }
            Message::View(view::Message::ShowAddressQrCode(view::AddressQrSource::WithIndex(
                address,
                i,
            ))) => {
                // Specter DIY devices need the derivation index in the QR code.
                let qr = ShowQrCodeModal::new(&address, Some(i));
                if let Modal::NewAddress(m) = &mut self.modal {
                    m.set_sub(NewAddressSubModal::Qr(qr));
                } else {
                    self.modal = Modal::ShowQrCode(qr);
                }
                Task::none()
            }
            Message::View(view::Message::ShowQrOptSection(open)) => {
                // The verify modal can be standalone or stacked on the new-address modal.
                let modal = match &mut self.modal {
                    Modal::VerifyAddress(m) => Some(m),
                    Modal::NewAddress(m) => m.verify_sub_mut(),
                    _ => None,
                };
                if let Some(modal) = modal {
                    modal.qr_section_open = open;
                }
                Task::none()
            }
            Message::DevicesRecorded(wallet) => {
                self.wallet = wallet.clone();
                match &mut self.modal {
                    Modal::VerifyAddress(m) => {
                        m.update(daemon, cache, Message::DevicesRecorded(wallet))
                    }
                    Modal::NewAddress(m) => m
                        .verify_sub_mut()
                        .map(|v| v.update(daemon, cache, Message::DevicesRecorded(wallet)))
                        .unwrap_or_else(Task::none),
                    _ => Task::none(),
                }
            }
            _ => match &mut self.modal {
                Modal::VerifyAddress(m) => m.update(daemon, cache, message),
                Modal::NewAddress(m) => m
                    .verify_sub_mut()
                    .map(|v| v.update(daemon, cache, message))
                    .unwrap_or_else(Task::none),
                _ => Task::none(),
            },
        }
    }

    fn reload(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        wallet: Arc<Wallet>,
    ) -> Task<Message> {
        let data_dir = self.data_dir.clone();
        *self = Self::new(data_dir, wallet);
        Task::perform(
            async move {
                daemon
                    .list_revealed_addresses(false, true, PREV_ADDRESSES_PAGE_SIZE, None)
                    .await
                    .map_err(|e| e.into())
            },
            |res| Message::RevealedAddresses(res, None),
        )
    }
}

impl From<ReceivePanel> for Box<dyn State> {
    fn from(s: ReceivePanel) -> Box<dyn State> {
        Box::new(s)
    }
}

pub struct VerifyAddressModal {
    warning: Option<Error>,
    chosen_hws: HashSet<Fingerprint>,
    hws: HardwareWallets,
    wallet: Arc<Wallet>,
    address: Address,
    derivation_index: ChildNumber,
    /// Whether the "Other options" (specter DIY QR code) section is open.
    qr_section_open: bool,
    verified: HashSet<Fingerprint>,
    modal: Option<DeviceCheckModal>,
}

/// A check of the address on a tracked device, over QR codes.
#[allow(clippy::large_enum_variant)]
enum DeviceCheckModal {
    Bip377(AirgapModal),
    /// The address QR code, with whether its QR settings are open.
    AddressQr(Fingerprint, ShowQrCodeModal, bool),
}

impl DeviceCheckModal {
    fn fingerprint(&self) -> Option<Fingerprint> {
        match self {
            DeviceCheckModal::Bip377(modal) => modal.fingerprint,
            DeviceCheckModal::AddressQr(fingerprint, ..) => Some(*fingerprint),
        }
    }
}

impl VerifyAddressModal {
    pub fn new(
        data_dir: LianaDirectory,
        wallet: Arc<Wallet>,
        network: Network,
        address: Address,
        derivation_index: ChildNumber,
    ) -> Self {
        Self {
            warning: None,
            chosen_hws: HashSet::new(),
            hws: HardwareWallets::new(data_dir, network).with_wallet(wallet.clone()),
            wallet,
            address,
            derivation_index,
            qr_section_open: false,
            verified: HashSet::new(),
            modal: None,
        }
    }
}

impl VerifyAddressModal {
    /// The tracked devices that can check the address over QR codes, but the plugged ones.
    fn qr_devices(&self) -> Vec<&Device> {
        device::unplugged(&self.wallet.devices, &self.hws.list)
            .filter(|device| device.airgapped().is_some() || device.reads_address_qr())
            .collect()
    }

    /// Specter devices read the address QR code, the QR signing devices answer a BIP-377
    /// request.
    fn on_verify_on_device(&mut self, fingerprint: Fingerprint, cache: &Cache) -> Task<Message> {
        let Some(device) = self
            .wallet
            .devices
            .iter()
            .find(|device| device.fingerprint == fingerprint)
        else {
            log::warn!("no signing device {fingerprint} in this wallet");
            return Task::none();
        };
        if device.reads_address_qr() {
            self.show_address_qr(fingerprint, false);
            Task::none()
        } else if device.airgapped().is_some() {
            self.send_bip377_request(fingerprint, false, cache)
        } else {
            log::warn!("signing device {fingerprint} cannot check an address over QR codes");
            Task::none()
        }
    }

    fn on_toggle_address_qr(&mut self, address_qr: bool, cache: &Cache) -> Task<Message> {
        let Some(fingerprint) = self.modal.as_ref().and_then(DeviceCheckModal::fingerprint) else {
            return Task::none();
        };
        // The switch lives in the QR settings, keep them open in the other check.
        if address_qr {
            self.show_address_qr(fingerprint, true);
            Task::none()
        } else {
            self.send_bip377_request(fingerprint, true, cache)
        }
    }

    fn show_address_qr(&mut self, fingerprint: Fingerprint, settings_expanded: bool) {
        self.warning = None;
        self.modal = Some(DeviceCheckModal::AddressQr(
            fingerprint,
            ShowQrCodeModal::new(&self.address, Some(self.derivation_index)),
            settings_expanded,
        ));
    }

    fn send_bip377_request(
        &mut self,
        fingerprint: Fingerprint,
        settings_expanded: bool,
        cache: &Cache,
    ) -> Task<Message> {
        let request = match self.wallet.airgapped_signer(fingerprint) {
            Some(airgapped) => self.wallet.for_airgapped_signer(airgapped),
            None => self.wallet.for_any_airgapped_signer(),
        };
        match request
            .verify_address(&self.address, self.derivation_index)
            .and_then(|request| {
                AirgapModal::new(
                    Some(fingerprint),
                    crate::t!("airgap-verify-address-title"),
                    request,
                    &cache.datadir_path,
                    cache.variant,
                )
            }) {
            Ok((mut modal, task)) => {
                modal.settings_expanded = settings_expanded;
                self.warning = None;
                self.modal = Some(DeviceCheckModal::Bip377(modal));
                task.map(view::Message::Airgap).map(Message::View)
            }
            Err(e) => {
                self.warning = Some(e.into());
                self.modal = None;
                Task::none()
            }
        }
    }

    fn on_airgap(&mut self, action: AirgapMessage) -> Task<Message> {
        let Some(DeviceCheckModal::Bip377(modal)) = self.modal.as_mut() else {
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
                if let (Answer::AddressVerified, Some(fingerprint)) = (*answer, fingerprint) {
                    self.verified.insert(fingerprint);
                }
                task
            }
            Some(AirgapOutcome::Cancelled) => {
                self.modal = None;
                task
            }
            None => task,
        }
    }

    /// A click outside leaves a running device check, not the modal.
    fn on_blur(&self) -> view::Message {
        match &self.modal {
            Some(DeviceCheckModal::Bip377(_)) => view::Message::Airgap(AirgapMessage::Cancel),
            Some(DeviceCheckModal::AddressQr(..)) => view::Message::CloseDeviceCheck,
            None => view::Message::Close,
        }
    }

    fn view(&self) -> Element<'_, view::Message> {
        match &self.modal {
            Some(DeviceCheckModal::Bip377(modal)) => crate::view::airgap::modal_with_setting(
                modal,
                view::Message::Airgap,
                Some(view::receive::modals::address_qr_toggle(false)),
            ),
            Some(DeviceCheckModal::AddressQr(_, qr, settings_expanded)) => {
                view::receive::modals::address_qr_check_modal(
                    &qr.uri,
                    &qr.address,
                    *settings_expanded,
                )
            }
            None => view::receive::verify_address_modal(
                self.warning.as_ref(),
                &self.hws.list,
                self.qr_devices(),
                &self.wallet.keys_aliases,
                &self.chosen_hws,
                &self.verified,
                &self.address,
                self.derivation_index,
                self.qr_section_open,
            ),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let hws = self.hws.refresh().map(Message::HardwareWallets);
        match &self.modal {
            Some(DeviceCheckModal::Bip377(modal)) => Subscription::batch([
                hws,
                modal
                    .subscription()
                    .map(view::Message::Airgap)
                    .map(Message::View),
            ]),
            Some(DeviceCheckModal::AddressQr(..)) | None => hws,
        }
    }

    fn update(
        &mut self,
        _daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::VerifyOnDevice(fingerprint)) => {
                self.on_verify_on_device(fingerprint, cache)
            }
            Message::View(view::Message::ToggleAddressQr(address_qr)) => {
                self.on_toggle_address_qr(address_qr, cache)
            }
            Message::View(view::Message::ToggleAddressQrSettings) => {
                if let Some(DeviceCheckModal::AddressQr(_, _, settings_expanded)) = &mut self.modal
                {
                    *settings_expanded = !*settings_expanded;
                }
                Task::none()
            }
            Message::View(view::Message::CloseDeviceCheck) => {
                self.modal = None;
                Task::none()
            }
            Message::View(view::Message::Airgap(action)) => self.on_airgap(action),
            Message::HardwareWallets(msg) => match self.hws.update(msg) {
                Ok(cmd) => cmd.map(Message::HardwareWallets),
                Err(e) => {
                    self.warning = Some(e.into());
                    Task::none()
                }
            },
            Message::Verified(fg, res) => {
                self.chosen_hws.remove(&fg);
                if let Err(e) = res {
                    self.warning = Some(e);
                }
                Task::none()
            }
            Message::View(view::Message::SelectHardwareWallet(i)) => {
                if let Some(HardwareWallet::Supported {
                    device,
                    fingerprint,
                    ..
                }) = self.hws.list.get(i)
                {
                    self.warning = None;
                    self.chosen_hws.insert(*fingerprint);
                    let fg = *fingerprint;
                    Task::perform(
                        verify_address(device.clone(), self.derivation_index),
                        move |res| Message::Verified(fg, res),
                    )
                } else {
                    Task::none()
                }
            }
            Message::DevicesRecorded(wallet) => {
                self.wallet = wallet;
                Task::none()
            }
            _ => Task::none(),
        }
    }
}

pub struct ShowQrCodeModal {
    uri: String,
    address: String,
}

impl ShowQrCodeModal {
    pub fn new(address: &Address, index: Option<ChildNumber>) -> Self {
        let index = index.map(|i| format!("?index={i}")).unwrap_or_default();
        Self {
            uri: format!("bitcoin:{address}{index}"),
            address: address.to_string(),
        }
    }

    fn view(&self) -> Element<'_, view::Message> {
        view::receive::qr_modal(&self.uri, &self.address)
    }
}

/// A modal stacked on top of the show-address step (verify on hardware, or QR code).
#[allow(clippy::large_enum_variant)]
enum NewAddressSubModal {
    Verify(VerifyAddressModal),
    Qr(ShowQrCodeModal),
}

impl NewAddressSubModal {
    fn view(&self) -> Element<'_, view::Message> {
        match self {
            NewAddressSubModal::Verify(m) => m.view(),
            NewAddressSubModal::Qr(m) => m.view(),
        }
    }

    fn on_blur(&self) -> view::Message {
        match self {
            NewAddressSubModal::Verify(m) => m.on_blur(),
            NewAddressSubModal::Qr(_) => view::Message::Close,
        }
    }
}

/// Modal for a freshly generated address. The user enters a label, then the address
/// is revealed and its label stored. The address is never shown before it is revealed.
pub struct NewAddressModal {
    step: Step,
}

#[allow(clippy::large_enum_variant)]
enum Step {
    /// Entering the label. No address is revealed or displayed at this step.
    Label { label: form::Value<String> },
    /// Revealing the address and storing its label.
    Processing { label: String },
    /// Address revealed and displayed, with an optional stacked verify/QR sub-modal.
    Show {
        address: Address,
        index: ChildNumber,
        sub: Option<NewAddressSubModal>,
    },
}

impl NewAddressModal {
    fn new() -> Self {
        Self {
            step: Step::Label {
                label: form::Value {
                    value: String::new(),
                    warning: None,
                    valid: true,
                },
            },
        }
    }

    fn edit_label(&mut self, value: String) {
        if let Step::Label { label, .. } = &mut self.step {
            // Empty is valid (no warning); the Generate button is gated on non-empty
            // by the modal itself.
            label.valid = super::label::is_valid_label_value(&value);
            label.value = value;
        }
    }

    /// Move to the reveal step, returning the label to persist. None if not at the
    /// label step or the label is empty.
    fn start_reveal(&mut self) -> Option<String> {
        let Step::Label { label } = &self.step else {
            return None;
        };
        if label.value.is_empty() {
            return None;
        }
        let label = label.value.clone();
        self.step = Step::Processing {
            label: label.clone(),
        };
        Some(label)
    }

    /// Complete the reveal: switch to the show step, returning the stored label. None
    /// if not awaiting a reveal.
    fn revealed(&mut self, address: Address, index: ChildNumber) -> Option<String> {
        if let Step::Processing { label } = &mut self.step {
            let label = std::mem::take(label);
            self.step = Step::Show {
                address,
                index,
                sub: None,
            };
            Some(label)
        } else {
            None
        }
    }

    /// The revealed address and its index, if at the show step.
    fn shown(&self) -> Option<(&Address, ChildNumber)> {
        if let Step::Show { address, index, .. } = &self.step {
            Some((address, *index))
        } else {
            None
        }
    }

    fn set_sub(&mut self, new_sub: NewAddressSubModal) {
        if let Step::Show { sub, .. } = &mut self.step {
            *sub = Some(new_sub);
        }
    }

    /// Pop a stacked sub-modal, returning to the show step. True if one was open.
    fn close_sub(&mut self) -> bool {
        if let Step::Show { sub, .. } = &mut self.step {
            if sub.is_some() {
                *sub = None;
                return true;
            }
        }
        false
    }

    fn verify_sub(&self) -> Option<&VerifyAddressModal> {
        if let Step::Show {
            sub: Some(NewAddressSubModal::Verify(m)),
            ..
        } = &self.step
        {
            Some(m)
        } else {
            None
        }
    }

    fn verify_sub_mut(&mut self) -> Option<&mut VerifyAddressModal> {
        if let Step::Show {
            sub: Some(NewAddressSubModal::Verify(m)),
            ..
        } = &mut self.step
        {
            Some(m)
        } else {
            None
        }
    }

    fn is_processing(&self) -> bool {
        matches!(self.step, Step::Processing { .. })
    }

    fn view(&self) -> Element<'_, view::Message> {
        match &self.step {
            Step::Label { label, .. } => view::receive::new_address_label_modal(label),
            Step::Processing { .. } => view::receive::new_address_processing_modal(),
            Step::Show { address, sub, .. } => {
                let base = view::receive::new_address_show_modal(address);
                // A nested sub-modal stacks on top of the show-address modal: it becomes
                // an overlay over the (full-screen) base, so the base stays rendered behind
                // and reappears once the sub-modal is closed.
                if let Some(sub) = sub {
                    modal::Modal::new(Container::new(base).center(Length::Fill), sub.view())
                        .on_blur(Some(sub.on_blur()))
                        .into()
                } else {
                    base
                }
            }
        }
    }
}

/// Reject a daemon-provided address that the wallet descriptor does not derive at `index`.
fn check_receive_address(
    wallet: &Wallet,
    address: &Address,
    index: ChildNumber,
    network: Network,
) -> Result<(), Error> {
    if wallet.is_receive_address(address, index, network) {
        Ok(())
    } else {
        Err(Error::Unexpected(format!(
            "Address {address} does not match the wallet descriptor at index {index}"
        )))
    }
}

async fn verify_address(
    hw: std::sync::Arc<dyn async_hwi::HWI + Send + Sync>,
    index: ChildNumber,
) -> Result<(), Error> {
    hw.display_address(&async_hwi::AddressScript::Miniscript {
        change: false,
        index: index.into(),
    })
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        airgap::error::Error as AirgapError,
        app::{cache::Cache, view::Message as viewMessage, Message},
        daemon::{
            client::{Lianad, Request},
            model::*,
        },
        device::{Airgapped, Device, DeviceType},
        utils::{mock::Daemon, sandbox::Sandbox},
    };

    use bip377::ll::response::Capabilities;
    use liana::{descriptors::LianaDescriptor, miniscript::bitcoin::secp256k1};
    use serde_json::json;
    use std::{path::PathBuf, str::FromStr};

    const DESC: &str = "wsh(or_d(multi(2,[ffd63c8d/48'/1'/0'/2']tpubDExA3EC3iAsPxPhFn4j6gMiVup6V2eH3qKyk69RcTc9TTNRfFYVPad8bJD5FCHVQxyBT4izKsvr7Btd2R4xmQ1hZkvsqGBaeE82J71uTK4N/<0;1>/*,[de6eb005/48'/1'/0'/2']tpubDFGuYfS2JwiUSEXiQuNGdT3R7WTDhbaE6jbUhgYSSdhmfQcSx7ZntMPPv7nrkvAqjpj3jX9wbhSGMeKVao4qAzhbNyBi7iQmv5xxQk6H6jz/<0;1>/*),and_v(v:pkh([ffd63c8d/48'/1'/0'/2']tpubDExA3EC3iAsPxPhFn4j6gMiVup6V2eH3qKyk69RcTc9TTNRfFYVPad8bJD5FCHVQxyBT4izKsvr7Btd2R4xmQ1hZkvsqGBaeE82J71uTK4N/<2;3>/*),older(3))))#p9ax3xxp";

    #[tokio::test]
    async fn test_receive_panel() {
        let wallet = Arc::new(Wallet::new(LianaDescriptor::from_str(DESC).unwrap()));
        // The reveal returns the next receive address; derive the same one here to build
        // the getnewaddress mock response.
        let secp = secp256k1::Secp256k1::verification_only();
        let index = ChildNumber::from_normal_idx(1).unwrap();
        let addr = wallet
            .main_descriptor
            .receive_descriptor()
            .derive(index, &secp)
            .address(Network::Bitcoin);
        let daemon = Daemon::new(vec![
            (
                Some(
                    json!({"method": "listrevealedaddresses", "params": [false, true, 20, Option::<ChildNumber>::None]}),
                ),
                Ok(json!(ListRevealedAddressesResult {
                    addresses: vec![],
                    continue_from: None,
                })),
            ),
            (
                // getnewaddress: reveal first.
                Some(json!({"method": "getnewaddress", "params": Option::<Request>::None})),
                Ok(json!(GetAddressResult::new(addr.clone(), index))),
            ),
            // updatelabels: store the label on the revealed address.
            (None, Ok(json!(null))),
        ]);
        let sandbox: Sandbox<ReceivePanel> = Sandbox::new(ReceivePanel::new(
            LianaDirectory::new(PathBuf::new()),
            wallet.clone(),
        ));
        let client = Arc::new(Lianad::new(daemon.run()));
        let cache = Cache::default();
        let sandbox = sandbox.load(client.clone(), &cache, wallet).await;
        let sandbox = sandbox
            .update(
                client.clone(),
                &cache,
                Message::View(viewMessage::NextReceiveAddress),
            )
            .await;

        // Generating opens the modal at the mandatory-label step, without revealing or
        // displaying any address.
        assert!(matches!(
            &sandbox.state().modal,
            Modal::NewAddress(m) if matches!(&m.step, Step::Label { .. })
        ));

        // Enter a label, then confirm: the address is revealed, then its label stored.
        let sandbox = sandbox
            .update(
                client.clone(),
                &cache,
                Message::View(viewMessage::NewAddress(
                    view::NewAddressMessage::LabelEdited("test".to_string()),
                )),
            )
            .await;
        let sandbox = sandbox
            .update(
                client,
                &cache,
                Message::View(viewMessage::NewAddress(view::NewAddressMessage::Confirm)),
            )
            .await;

        // After the reveal, the address is recorded with its label and shown.
        let panel = sandbox.state();
        assert_eq!(panel.prev_addresses.list, vec![addr.clone()]);
        assert_eq!(
            panel.prev_addresses.labels.get(&addr.to_string()),
            Some(&"test".to_string())
        );
        assert!(matches!(
            &panel.modal,
            Modal::NewAddress(m) if matches!(m.step, Step::Show { .. })
        ));
    }

    #[tokio::test]
    async fn rejects_new_address_not_derived_at_its_index() {
        let wallet = Arc::new(Wallet::new(LianaDescriptor::from_str(DESC).unwrap()));
        let secp = secp256k1::Secp256k1::verification_only();
        // The daemon claims index 1 but returns the index 2 address.
        let addr = wallet
            .main_descriptor
            .receive_descriptor()
            .derive(ChildNumber::from_normal_idx(2).unwrap(), &secp)
            .address(Network::Bitcoin);
        let daemon = Daemon::new(vec![
            (
                Some(
                    json!({"method": "listrevealedaddresses", "params": [false, true, 20, Option::<ChildNumber>::None]}),
                ),
                Ok(json!(ListRevealedAddressesResult {
                    addresses: vec![],
                    continue_from: None,
                })),
            ),
            (
                Some(json!({"method": "getnewaddress", "params": Option::<Request>::None})),
                Ok(json!(GetAddressResult::new(
                    addr.clone(),
                    ChildNumber::from_normal_idx(1).unwrap(),
                ))),
            ),
        ]);
        let sandbox: Sandbox<ReceivePanel> = Sandbox::new(ReceivePanel::new(
            LianaDirectory::new(PathBuf::new()),
            wallet.clone(),
        ));
        let client = Arc::new(Lianad::new(daemon.run()));
        let cache = Cache::default();
        let sandbox = sandbox.load(client.clone(), &cache, wallet).await;
        let sandbox = sandbox
            .update(
                client.clone(),
                &cache,
                Message::View(viewMessage::NextReceiveAddress),
            )
            .await;
        let sandbox = sandbox
            .update(
                client.clone(),
                &cache,
                Message::View(viewMessage::NewAddress(
                    view::NewAddressMessage::LabelEdited("test".to_string()),
                )),
            )
            .await;
        let sandbox = sandbox
            .update(
                client,
                &cache,
                Message::View(viewMessage::NewAddress(view::NewAddressMessage::Confirm)),
            )
            .await;

        let panel = sandbox.state();
        assert!(panel.prev_addresses.list.is_empty());
        assert!(matches!(panel.modal, Modal::None));
        assert_eq!(
            panel.warning.as_ref().map(|e| e.to_string()),
            Some(format!(
                "Unexpected error: Address {addr} does not match the wallet descriptor at index 1"
            ))
        );
    }

    #[tokio::test]
    async fn rejects_revealed_addresses_not_derived_at_their_index() {
        let wallet = Arc::new(Wallet::new(LianaDescriptor::from_str(DESC).unwrap()));
        let secp = secp256k1::Secp256k1::verification_only();
        let derive = |i: u32| {
            wallet
                .main_descriptor
                .receive_descriptor()
                .derive(ChildNumber::from_normal_idx(i).unwrap(), &secp)
                .address(Network::Bitcoin)
        };
        let entry = |index: u32, address| ListRevealedAddressesEntry {
            index: ChildNumber::from_normal_idx(index).unwrap(),
            address,
            label: None,
            used_count: 0,
        };
        // Index 1 is genuine, index 2 carries the index 3 address.
        let daemon = Daemon::new(vec![(
            Some(
                json!({"method": "listrevealedaddresses", "params": [false, true, 20, Option::<ChildNumber>::None]}),
            ),
            Ok(json!(ListRevealedAddressesResult {
                addresses: vec![entry(2, derive(3)), entry(1, derive(1))],
                continue_from: None,
            })),
        )]);
        let sandbox: Sandbox<ReceivePanel> = Sandbox::new(ReceivePanel::new(
            LianaDirectory::new(PathBuf::new()),
            wallet.clone(),
        ));
        let client = Arc::new(Lianad::new(daemon.run()));
        let cache = Cache::default();
        let sandbox = sandbox.load(client, &cache, wallet.clone()).await;

        let panel = sandbox.state();
        assert!(panel.prev_addresses.list.is_empty());
        assert_eq!(
            panel.warning.as_ref().map(|e| e.to_string()),
            Some(format!(
                "Unexpected error: Address {} does not match the wallet descriptor at index 2",
                derive(3)
            ))
        );
    }

    #[tokio::test]
    async fn a_tracked_device_starts_its_check_by_brand_and_toggles() {
        let specter = Fingerprint::from_str("ffd63c8d").unwrap();
        let jade = Fingerprint::from_str("de6eb005").unwrap();
        let qr = |kind, fingerprint| Device {
            device_type: DeviceType::Airgapped(Airgapped {
                capabilities: Capabilities(Capabilities::BIP380_DESCRIPTORS),
                registrations: Vec::new(),
            }),
            ..Device::from_usb(kind, fingerprint, None)
        };
        let wallet = Wallet::new(LianaDescriptor::from_str(DESC).unwrap()).with_devices(&[
            qr(async_hwi::DeviceKind::Specter, specter),
            qr(async_hwi::DeviceKind::Jade, jade),
        ]);
        let index = ChildNumber::from_normal_idx(1).unwrap();
        let address = wallet
            .main_descriptor
            .receive_descriptor()
            .derive(index, &secp256k1::Secp256k1::verification_only())
            .address(Network::Bitcoin);
        let cache = Cache::default();
        let mut modal = VerifyAddressModal::new(
            cache.datadir_path.clone(),
            Arc::new(wallet),
            Network::Bitcoin,
            address.clone(),
            index,
        );

        let _ = modal.on_verify_on_device(specter, &cache);
        let Some(DeviceCheckModal::AddressQr(fingerprint, qr, _)) = &modal.modal else {
            panic!("a Specter device starts on the address QR code");
        };
        assert_eq!(*fingerprint, specter);
        assert_eq!(qr.uri, format!("bitcoin:{address}?index=1"));

        let _ = modal.on_toggle_address_qr(false, &cache);
        assert!(matches!(
            &modal.modal,
            Some(DeviceCheckModal::Bip377(airgap)) if airgap.fingerprint == Some(specter)
        ));
        let _ = modal.on_toggle_address_qr(true, &cache);
        assert!(matches!(
            &modal.modal,
            Some(DeviceCheckModal::AddressQr(fingerprint, ..)) if *fingerprint == specter
        ));

        modal.modal = None;
        let _ = modal.on_verify_on_device(jade, &cache);
        assert!(matches!(
            &modal.modal,
            Some(DeviceCheckModal::Bip377(airgap)) if airgap.fingerprint == Some(jade)
        ));
    }

    #[tokio::test]
    async fn only_a_device_able_to_check_the_address_over_qr_starts_a_check() {
        let specter = Fingerprint::from_str("ffd63c8d").unwrap();
        let ledger = Fingerprint::from_str("de6eb005").unwrap();
        let wallet = Wallet::new(LianaDescriptor::from_str(DESC).unwrap()).with_devices(&[
            Device::from_usb(async_hwi::DeviceKind::Specter, specter, None),
            Device::from_usb(async_hwi::DeviceKind::Ledger, ledger, None),
        ]);
        let index = ChildNumber::from_normal_idx(1).unwrap();
        let address = wallet
            .main_descriptor
            .receive_descriptor()
            .derive(index, &secp256k1::Secp256k1::verification_only())
            .address(Network::Bitcoin);
        let cache = Cache::default();
        let mut modal = VerifyAddressModal::new(
            cache.datadir_path.clone(),
            Arc::new(wallet),
            Network::Bitcoin,
            address,
            index,
        );

        let listed: Vec<Fingerprint> = modal
            .qr_devices()
            .iter()
            .map(|device| device.fingerprint)
            .collect();
        assert_eq!(listed, vec![specter]);

        let _ = modal.on_verify_on_device(ledger, &cache);
        assert!(modal.modal.is_none());
        assert!(modal.warning.is_none());

        let _ = modal.on_verify_on_device(Fingerprint::from_str("00000001").unwrap(), &cache);
        assert!(modal.modal.is_none());
        assert!(modal.warning.is_none());

        let _ = modal.on_verify_on_device(specter, &cache);
        assert!(matches!(
            &modal.modal,
            Some(DeviceCheckModal::AddressQr(fingerprint, ..)) if *fingerprint == specter
        ));
    }

    #[tokio::test]
    async fn a_failed_request_shows_a_warning_and_no_check() {
        let jade = Fingerprint::from_str("de6eb005").unwrap();
        let wallet =
            Wallet::new(LianaDescriptor::from_str(DESC).unwrap()).with_devices(&[Device {
                device_type: DeviceType::Airgapped(Airgapped {
                    capabilities: Capabilities(0),
                    registrations: Vec::new(),
                }),
                ..Device::from_usb(async_hwi::DeviceKind::Jade, jade, None)
            }]);
        let index = ChildNumber::from_normal_idx(1).unwrap();
        let address = wallet
            .main_descriptor
            .receive_descriptor()
            .derive(index, &secp256k1::Secp256k1::verification_only())
            .address(Network::Bitcoin);
        let cache = Cache::default();
        let mut modal = VerifyAddressModal::new(
            cache.datadir_path.clone(),
            Arc::new(wallet),
            Network::Bitcoin,
            address,
            index,
        );

        let _ = modal.on_verify_on_device(jade, &cache);
        assert!(modal.modal.is_none());
        assert!(matches!(
            modal.warning,
            Some(Error::Airgap(AirgapError::UnsupportedDescriptor))
        ));
    }
}
