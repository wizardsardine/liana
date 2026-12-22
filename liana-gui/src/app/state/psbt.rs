use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use iced::Subscription;

use iced::Task;
use liana::{
    descriptors::LianaPolicy,
    miniscript::bitcoin::{bip32::Fingerprint, psbt::Psbt, Network, Txid},
};
use lianad::commands::CoinStatus;

use liana_ui::component::toast;
use liana_ui::{widget::modal, widget::Element};

use crate::{
    airgap::{device::Answer, error::Error as AirgapError},
    app::{
        cache::Cache,
        error::Error,
        message::Message,
        state::{
            airgap::{AirgapModal, AirgapOutcome, Message as AirgapMessage},
            export::ExportModal,
            fiat_converter_for_wallet,
            label::{label_item_from_str, LabelsEdited},
        },
        view,
        wallet::{Wallet, WalletError},
    },
    daemon::{
        model::{LabelItem, Labelled, LabelsLoader, SpendStatus, SpendTx},
        Daemon,
    },
    dir::LianaDirectory,
    export::{ImportExportMessage, ImportExportType, Progress},
    hw::{HardwareWallet, HardwareWallets},
};

pub trait Modal {
    fn load(&self, _daemon: Arc<dyn Daemon + Sync + Send>) -> Task<Message> {
        Task::none()
    }
    fn subscription(&self) -> Subscription<Message> {
        Subscription::none()
    }
    fn update(
        &mut self,
        _daemon: Arc<dyn Daemon + Sync + Send>,
        _message: Message,
        _tx: &mut SpendTx,
    ) -> Task<Message> {
        Task::none()
    }
    fn view<'a>(&'a self, content: Element<'a, view::Message>) -> Element<'a, view::Message>;
}

#[allow(clippy::large_enum_variant)]
pub enum PsbtModal {
    Save(SaveModal),
    Sign(SignModal),
    Broadcast(BroadcastModal),
    Delete(DeleteModal),
    Export(ExportModal),
}

impl<'a> AsRef<dyn Modal + 'a> for PsbtModal {
    fn as_ref(&self) -> &(dyn Modal + 'a) {
        match &self {
            Self::Save(a) => a,
            Self::Sign(a) => a,
            Self::Broadcast(a) => a,
            Self::Delete(a) => a,
            Self::Export(a) => a,
        }
    }
}

impl<'a> AsMut<dyn Modal + 'a> for PsbtModal {
    fn as_mut(&mut self) -> &mut (dyn Modal + 'a) {
        match self {
            Self::Save(a) => a,
            Self::Sign(a) => a,
            Self::Broadcast(a) => a,
            Self::Delete(a) => a,
            Self::Export(a) => a,
        }
    }
}

pub struct PsbtState {
    pub wallet: Arc<Wallet>,
    pub desc_policy: LianaPolicy,
    pub tx: SpendTx,
    pub saved: bool,
    pub warning: Option<Error>,
    pub labels_edited: LabelsEdited,
    pub modal: Option<PsbtModal>,
}

impl PsbtState {
    pub fn new(wallet: Arc<Wallet>, tx: SpendTx, saved: bool) -> Self {
        Self {
            desc_policy: wallet.main_descriptor.policy(),
            wallet,
            labels_edited: LabelsEdited::default(),
            warning: None,
            modal: None,
            tx,
            saved,
        }
    }

    pub fn interrupt(&mut self) {
        self.modal = None;
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if let Some(modal) = &self.modal {
            modal.as_ref().subscription()
        } else {
            Subscription::none()
        }
    }

    pub fn load(&self, daemon: Arc<dyn Daemon + Sync + Send>) -> Task<Message> {
        if let Some(modal) = &self.modal {
            modal.as_ref().load(daemon)
        } else {
            Task::none()
        }
    }

    pub fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::ExportPsbt) => {
                if self.modal.is_none() {
                    let psbt_str = self.tx.psbt.to_string();
                    let modal = ExportModal::new(None, ImportExportType::ExportPsbt(psbt_str));
                    let launch = modal.launch(true);
                    self.modal = Some(PsbtModal::Export(modal));
                    return launch;
                }
            }
            Message::View(view::Message::ImportPsbt) => {
                if self.modal.is_none() {
                    let modal = ExportModal::new(
                        Some(daemon.clone()),
                        ImportExportType::ImportPsbt(Some(self.tx.psbt.unsigned_tx.compute_txid())),
                    );
                    let launch = modal.launch(false);
                    self.modal = Some(PsbtModal::Export(modal));
                    return launch;
                }
            }
            Message::View(view::Message::ImportExport(ImportExportMessage::Close)) => {
                if matches!(self.modal, Some(PsbtModal::Export(_))) {
                    self.modal = None;
                }
            }
            Message::View(view::Message::ImportExport(m)) => {
                if let Some(PsbtModal::Export(modal)) = self.modal.as_mut() {
                    return modal.update(m);
                }
            }
            Message::View(view::Message::Spend(view::SpendTxMessage::Cancel)) => {
                if let Some(PsbtModal::Sign(SignModal {
                    display_modal,
                    signing,
                    ..
                })) = &mut self.modal
                {
                    if !signing.is_empty() {
                        *display_modal = false;
                        return Task::none();
                    }
                }

                self.modal = None;
            }
            Message::View(view::Message::Spend(view::SpendTxMessage::Delete)) => {
                self.modal = Some(PsbtModal::Delete(DeleteModal::default()));
            }
            Message::View(view::Message::Spend(view::SpendTxMessage::Sign)) => {
                if let Some(PsbtModal::Sign(SignModal { display_modal, .. })) = &mut self.modal {
                    *display_modal = true;
                    return Task::none();
                }

                let modal = SignModal::new(
                    self.tx.signers(),
                    self.wallet.clone(),
                    cache.datadir_path.clone(),
                    cache.network,
                    self.saved,
                    self.tx.recovery_timelock(),
                    cache.variant,
                );
                let cmd = modal.load(daemon);
                self.modal = Some(PsbtModal::Sign(modal));
                return cmd;
            }
            Message::View(view::Message::Spend(view::SpendTxMessage::Broadcast)) => {
                let outpoints: Vec<_> = self.tx.coins.keys().cloned().collect();
                return Task::perform(
                    async move {
                        daemon
                            .list_coins(&[CoinStatus::Spending], &outpoints)
                            .await
                            .map(|res| {
                                res.coins
                                    .iter()
                                    .filter_map(|c| c.spend_info.map(|info| info.txid))
                                    .collect()
                            })
                            .map_err(|e| e.into())
                    },
                    Message::BroadcastModal,
                );
            }
            Message::View(view::Message::Spend(view::SpendTxMessage::Save)) => {
                self.modal = Some(PsbtModal::Save(SaveModal::default()));
            }
            Message::View(view::Message::Label(_, _)) | Message::LabelsUpdated(_) => {
                match self.labels_edited.update(
                    daemon,
                    message,
                    std::iter::once(&mut self.tx).map(|tx| tx as &mut dyn LabelsLoader),
                ) {
                    Ok(cmd) => {
                        return cmd;
                    }
                    Err(e) => {
                        self.warning = Some(e);
                    }
                };
            }
            Message::Updated(Ok(_)) => {
                self.saved = true;
                if let Some(modal) = self.modal.as_mut() {
                    let cmd = modal.as_mut().update(daemon.clone(), message, &mut self.tx);
                    // The daemon gave us the status when it listed the psbt, signing here makes it
                    // stale. Not once broadcast: the coins only show the spend after the next poll.
                    if self.tx.status != SpendStatus::Broadcast {
                        self.tx
                            .refresh_status(&self.wallet.main_descriptor, cache.blockheight());
                    }
                    // if modal is only the pending notif then we remove it once the psbt was
                    // updated.
                    if let PsbtModal::Sign(SignModal { display_modal, .. }) = modal {
                        if !*display_modal {
                            self.modal = None;
                        }
                    }
                    return cmd;
                }
            }
            Message::BroadcastModal(res) => match res {
                Ok(conflicting_txids) => {
                    self.modal = Some(PsbtModal::Broadcast(BroadcastModal {
                        conflicting_txids,
                        ..Default::default()
                    }));
                }
                Err(e) => {
                    self.warning = Some(e);
                }
            },
            Message::Export(ImportExportMessage::Progress(Progress::Psbt(psbt))) => {
                merge_signatures(&mut self.tx.psbt, &psbt);
                self.tx.sigs = self
                    .wallet
                    .main_descriptor
                    .partial_spend_info(&self.tx.psbt)
                    .expect("already check in psbt import logic");
                self.tx
                    .refresh_status(&self.wallet.main_descriptor, cache.blockheight());
            }
            Message::DevicesRecorded(wallet) => {
                self.wallet = wallet.clone();
                if let Some(modal) = self.modal.as_mut() {
                    return modal.as_mut().update(
                        daemon,
                        Message::DevicesRecorded(wallet),
                        &mut self.tx,
                    );
                }
            }
            _ => {
                if let Some(modal) = self.modal.as_mut() {
                    return modal.as_mut().update(daemon.clone(), message, &mut self.tx);
                }
            }
        };
        Task::none()
    }

    pub fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        let content = view::psbt::psbt_view(
            cache,
            &self.tx,
            self.saved,
            &self.desc_policy,
            &self.wallet.keys_aliases,
            self.labels_edited.cache(),
            if let Some(PsbtModal::Sign(m)) = &self.modal {
                m.is_signing()
            } else {
                false
            },
            self.warning.as_ref(),
            fiat_converter_for_wallet(&self.wallet, cache),
        );
        if let Some(modal) = &self.modal {
            modal.as_ref().view(content)
        } else {
            content
        }
    }
}

#[derive(Default)]
pub struct SaveModal {
    saved: bool,
    error: Option<Error>,
}

impl Modal for SaveModal {
    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        message: Message,
        tx: &mut SpendTx,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::Spend(view::SpendTxMessage::Confirm)) => {
                let daemon = daemon.clone();
                let psbt = tx.psbt.clone();
                let mut labels = HashMap::<LabelItem, Option<String>>::new();
                for (item, label) in tx.labels() {
                    if !label.is_empty() {
                        labels.insert(label_item_from_str(item), Some(label.clone()));
                    }
                }
                return Task::perform(
                    async move {
                        daemon.update_spend_tx(&psbt).await?;
                        daemon.update_labels(&labels).await.map_err(|e| e.into())
                    },
                    Message::Updated,
                );
            }
            Message::Updated(res) => match res {
                Ok(()) => self.saved = true,
                Err(e) => self.error = Some(e),
            },
            _ => {}
        }
        Task::none()
    }
    fn view<'a>(&'a self, content: Element<'a, view::Message>) -> Element<'a, view::Message> {
        modal::Modal::new(
            content,
            view::psbt::save_action(self.error.as_ref(), self.saved),
        )
        .on_blur(Some(view::Message::Spend(view::SpendTxMessage::Cancel)))
        .into()
    }
}

#[derive(Default)]
pub struct BroadcastModal {
    broadcast: bool,
    error: Option<Error>,
    /// IDs of any directly conflicting transactions.
    conflicting_txids: HashSet<Txid>,
}

impl Modal for BroadcastModal {
    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        message: Message,
        tx: &mut SpendTx,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::Spend(view::SpendTxMessage::Confirm)) => {
                let daemon = daemon.clone();
                let psbt = tx.psbt.clone();
                self.error = None;
                return Task::perform(
                    async move {
                        daemon
                            .broadcast_spend_tx(&psbt.unsigned_tx.compute_txid())
                            .await
                            .map_err(|e| e.into())
                    },
                    Message::Updated,
                );
            }
            Message::Updated(res) => match res {
                Ok(()) => {
                    tx.status = SpendStatus::Broadcast;
                    self.broadcast = true;
                }
                Err(e) => self.error = Some(e),
            },
            _ => {}
        }
        Task::none()
    }
    fn view<'a>(&'a self, content: Element<'a, view::Message>) -> Element<'a, view::Message> {
        modal::Modal::new(
            content,
            view::psbt::broadcast_action(
                &self.conflicting_txids,
                self.error.as_ref(),
                self.broadcast,
            ),
        )
        .on_blur(Some(view::Message::Spend(view::SpendTxMessage::Cancel)))
        .into()
    }
}

#[derive(Default)]
pub struct DeleteModal {
    deleted: bool,
    error: Option<Error>,
}

impl Modal for DeleteModal {
    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        message: Message,
        tx: &mut SpendTx,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::Spend(view::SpendTxMessage::Confirm)) => {
                let daemon = daemon.clone();
                let psbt = tx.psbt.clone();
                self.error = None;
                return Task::perform(
                    async move {
                        daemon
                            .delete_spend_tx(&psbt.unsigned_tx.compute_txid())
                            .await
                            .map_err(|e| e.into())
                    },
                    Message::Updated,
                );
            }
            Message::Updated(res) => match res {
                Ok(()) => self.deleted = true,
                Err(e) => self.error = Some(e),
            },
            _ => {}
        }
        Task::none()
    }
    fn view<'a>(&'a self, content: Element<'a, view::Message>) -> Element<'a, view::Message> {
        modal::Modal::new(
            content,
            view::psbt::delete_action(self.error.as_ref(), self.deleted),
        )
        .on_blur(Some(view::Message::Spend(view::SpendTxMessage::Cancel)))
        .into()
    }
}

pub struct SignModal {
    wallet: Arc<Wallet>,
    hws: HardwareWallets,
    error: Option<Error>,
    signing: HashSet<Fingerprint>,
    signed: HashSet<Fingerprint>,
    is_saved: bool,
    display_modal: bool,
    recovery_timelock: Option<u16>,
    datadir_path: LianaDirectory,
    variant: liana_ui::Variant,
    modal: Option<AirgapModal>,
    options_open: bool,
}

impl SignModal {
    pub fn new(
        signed: HashSet<Fingerprint>,
        wallet: Arc<Wallet>,
        datadir_path: LianaDirectory,
        network: Network,
        is_saved: bool,
        recovery_timelock: Option<u16>,
        variant: liana_ui::Variant,
    ) -> Self {
        Self {
            signing: HashSet::new(),
            hws: HardwareWallets::new(datadir_path.clone(), network).with_wallet(wallet.clone()),
            wallet,
            error: None,
            signed,
            is_saved,
            display_modal: true,
            recovery_timelock,
            datadir_path,
            variant,
            modal: None,
            options_open: false,
        }
    }

    pub fn is_signing(&self) -> bool {
        !self.signing.is_empty()
    }

    fn on_select_airgapped_signer(
        &mut self,
        fingerprint: Fingerprint,
        tx: &SpendTx,
    ) -> Task<Message> {
        let Some(signer) = self.wallet.airgapped_signer(fingerprint) else {
            log::warn!("no signing device {fingerprint} in this wallet");
            return Task::none();
        };
        match self
            .wallet
            .for_airgapped_signer(signer)
            .sign(&tx.psbt)
            .and_then(|request| {
                AirgapModal::new(
                    Some(fingerprint),
                    crate::t!("airgap-sign-title"),
                    request,
                    &self.datadir_path,
                    self.variant,
                )
            }) {
            Ok((modal, task)) => {
                self.modal = Some(modal);
                task.map(view::Message::Airgap).map(Message::View)
            }
            Err(e) => {
                self.error = Some(e.into());
                Task::none()
            }
        }
    }

    fn on_select_any_airgapped_signer(&mut self, tx: &SpendTx) -> Task<Message> {
        match self
            .wallet
            .for_any_airgapped_signer()
            .sign(&tx.psbt)
            .and_then(|request| {
                AirgapModal::new(
                    None,
                    crate::t!("airgap-sign-title"),
                    request,
                    &self.datadir_path,
                    self.variant,
                )
            }) {
            Ok((modal, task)) => {
                self.modal = Some(modal);
                task.map(view::Message::Airgap).map(Message::View)
            }
            Err(e) => {
                self.error = Some(e.into());
                Task::none()
            }
        }
    }

    fn on_airgap(&mut self, action: AirgapMessage, tx: &SpendTx) -> Task<Message> {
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
                Task::batch([
                    task,
                    self.signed_by_airgapped_signer(fingerprint, &tx.psbt, *answer),
                ])
            }
            Some(AirgapOutcome::Cancelled) => {
                self.modal = None;
                task
            }
            None => task,
        }
    }

    fn signed_by_airgapped_signer(
        &mut self,
        fingerprint: Option<Fingerprint>,
        original: &Psbt,
        answer: Answer,
    ) -> Task<Message> {
        let Answer::Signed(psbt) = answer else {
            self.error = Some(AirgapError::NotSigned.into());
            return Task::none();
        };
        let signers = new_signers(original, &psbt);
        let Some(&signer) = signers.iter().next() else {
            self.error = Some(AirgapError::NoNewSignature.into());
            return Task::none();
        };
        if let Some(fingerprint) = fingerprint {
            if !signers.contains(&fingerprint) {
                self.error = Some(AirgapError::NotSignedBy(fingerprint).into());
                return Task::none();
            }
        }
        self.signed.extend(&signers);
        Task::done(Message::Signed(fingerprint.unwrap_or(signer), Ok(psbt)))
    }
}

fn new_signers(before: &Psbt, after: &Psbt) -> HashSet<Fingerprint> {
    let mut signers = HashSet::new();
    for (before, after) in before.inputs.iter().zip(&after.inputs) {
        for key in after.partial_sigs.keys() {
            if !before.partial_sigs.contains_key(key) {
                signers.extend(before.bip32_derivation.get(&key.inner).map(|(fg, _)| *fg));
            }
        }
        for (key, leaf) in after.tap_script_sigs.keys() {
            if !before.tap_script_sigs.contains_key(&(*key, *leaf)) {
                signers.extend(before.tap_key_origins.get(key).map(|(_, (fg, _))| *fg));
            }
        }
        if after.tap_key_sig.is_some() && before.tap_key_sig.is_none() {
            signers.extend(
                before
                    .tap_internal_key
                    .and_then(|key| before.tap_key_origins.get(&key))
                    .map(|(_, (fg, _))| *fg),
            );
        }
    }
    signers
}

impl Modal for SignModal {
    fn subscription(&self) -> Subscription<Message> {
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

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        message: Message,
        tx: &mut SpendTx,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::SelectHardwareWallet(i)) => {
                if let Some(HardwareWallet::Supported {
                    fingerprint,
                    device,
                    ..
                }) = self.hws.list.get(i)
                {
                    self.display_modal = false;
                    self.signing.insert(*fingerprint);
                    let psbt = tx.psbt.clone();
                    let fingerprint = *fingerprint;
                    return Task::perform(
                        sign_psbt(self.wallet.clone(), device.clone(), psbt),
                        move |res| Message::Signed(fingerprint, res),
                    );
                }
            }
            Message::View(view::Message::Spend(view::SpendTxMessage::SelectAirgappedSigner(
                fingerprint,
            ))) => return self.on_select_airgapped_signer(fingerprint, tx),
            Message::View(view::Message::Spend(view::SpendTxMessage::SelectAnyAirgappedSigner)) => {
                return self.on_select_any_airgapped_signer(tx)
            }
            Message::View(view::Message::Spend(view::SpendTxMessage::ShowSignOptions(open))) => {
                self.options_open = open;
            }
            Message::View(view::Message::Airgap(action)) => return self.on_airgap(action, tx),
            Message::View(view::Message::Spend(view::SpendTxMessage::SelectHotSigner)) => {
                return Task::perform(
                    sign_psbt_with_hot_signer(self.wallet.clone(), tx.psbt.clone()),
                    |(fg, res)| Message::Signed(fg, res),
                );
            }
            Message::Signed(fingerprint, res) => {
                self.signing.remove(&fingerprint);
                match res {
                    Err(e) => {
                        self.display_modal = true;
                        if !matches!(e, Error::HardwareWallet(async_hwi::Error::UserRefused)) {
                            self.error = Some(e)
                        }
                    }
                    Ok(psbt) => {
                        self.error = None;
                        self.signed.insert(fingerprint);
                        let daemon = daemon.clone();
                        merge_signatures(&mut tx.psbt, &psbt);
                        if self.is_saved {
                            return Task::perform(
                                async move { daemon.update_spend_tx(&psbt).await.map_err(|e| e.into()) },
                                Message::Updated,
                            );
                        // If the spend transaction was never saved before, then both the psbt and
                        // labels attached to it must be updated.
                        } else {
                            let mut labels = HashMap::<LabelItem, Option<String>>::new();
                            for (item, label) in tx.labels() {
                                if !label.is_empty() {
                                    labels.insert(label_item_from_str(item), Some(label.clone()));
                                }
                            }
                            return Task::perform(
                                async move {
                                    daemon.update_spend_tx(&psbt).await?;
                                    daemon.update_labels(&labels).await.map_err(|e| e.into())
                                },
                                Message::Updated,
                            );
                        }
                    }
                }
            }
            Message::Updated(res) => match res {
                Ok(()) => match self.wallet.main_descriptor.partial_spend_info(&tx.psbt) {
                    Ok(sigs) => tx.sigs = sigs,
                    Err(e) => self.error = Some(Error::Unexpected(e.to_string())),
                },
                Err(e) => self.error = Some(e),
            },

            Message::HardwareWallets(msg) => match self.hws.update(msg) {
                Ok(cmd) => {
                    return cmd.map(Message::HardwareWallets);
                }
                Err(e) => {
                    self.error = Some(e.into());
                }
            },
            Message::DevicesRecorded(wallet) => {
                self.wallet = wallet;
            }
            _ => {}
        };
        Task::none()
    }
    fn view<'a>(&'a self, content: Element<'a, view::Message>) -> Element<'a, view::Message> {
        if let Some(modal) = &self.modal {
            return modal::Modal::new(
                content,
                crate::view::airgap::modal(modal, view::Message::Airgap),
            )
            .on_blur(Some(view::Message::Airgap(AirgapMessage::Cancel)))
            .into();
        }
        let content = toast::Manager::new(
            content,
            view::psbt::sign_action_toasts(self.error.as_ref(), &self.hws.list, &self.signing),
        )
        .into();
        if self.display_modal {
            modal::Modal::new(
                content,
                view::psbt::sign_action(
                    self.error.as_ref(),
                    &self.hws.list,
                    &self.wallet.devices,
                    &self.wallet.keys_aliases,
                    &self.wallet.main_descriptor,
                    self.wallet.signer.as_ref().map(|s| s.fingerprint()),
                    self.wallet
                        .signer
                        .as_ref()
                        .and_then(|signer| self.wallet.keys_aliases.get(&signer.fingerprint)),
                    &self.signed,
                    &self.signing,
                    self.recovery_timelock,
                    self.options_open,
                ),
            )
            .on_blur(Some(view::Message::Spend(view::SpendTxMessage::Cancel)))
            .into()
        } else {
            content
        }
    }
}

fn merge_signatures(psbt: &mut Psbt, signed_psbt: &Psbt) {
    for i in 0..signed_psbt.inputs.len() {
        let psbtin = match psbt.inputs.get_mut(i) {
            Some(psbtin) => psbtin,
            None => continue,
        };
        let signed_psbtin = match signed_psbt.inputs.get(i) {
            Some(signed_psbtin) => signed_psbtin,
            None => continue,
        };
        psbtin
            .partial_sigs
            .extend(&mut signed_psbtin.partial_sigs.iter());
        psbtin
            .tap_script_sigs
            .extend(&mut signed_psbtin.tap_script_sigs.iter());
        if let Some(sig) = signed_psbtin.tap_key_sig {
            psbtin.tap_key_sig = Some(sig);
        }
    }
}

async fn sign_psbt_with_hot_signer(
    wallet: Arc<Wallet>,
    psbt: Psbt,
) -> (Fingerprint, Result<Psbt, Error>) {
    if let Some(signer) = &wallet.signer {
        let res = signer
            .sign_psbt(psbt)
            .map_err(|e| WalletError::HotSigner(format!("Hot signer failed to sign psbt: {e}")))
            .map_err(|e| e.into());
        (signer.fingerprint(), res)
    } else {
        (
            Fingerprint::default(),
            Err(WalletError::HotSigner("Hot signer not loaded".to_string()).into()),
        )
    }
}

async fn sign_psbt(
    wallet: Arc<Wallet>,
    hw: std::sync::Arc<dyn async_hwi::HWI + Send + Sync>,
    mut psbt: Psbt,
) -> Result<Psbt, Error> {
    // The BitBox02 is only going to produce a signature for a single key in the Script. In order
    // to make sure it doesn't sign for a public key from another spending path we remove the BIP32
    // derivation for the other paths.
    if matches!(hw.device_kind(), async_hwi::DeviceKind::BitBox02) {
        // We need to make sure we don't prune the BIP32 derivations from the original PSBT (which
        // would end up being updated in the daemon's database and erase the previously unpruned
        // one). To this end we create a new, pruned, psbt we use for signing and then merge its
        // signatures back into the original PSBT.
        let mut pruned_psbt = wallet
            .main_descriptor
            .prune_bip32_derivs_last_avail(psbt.clone())
            .map_err(Error::Desc)?;
        hw.sign_tx(&mut pruned_psbt).await.map_err(Error::from)?;
        for (i, psbt_in) in psbt.inputs.iter_mut().enumerate() {
            if let Some(pruned_psbt_in) = pruned_psbt.inputs.get_mut(i) {
                psbt_in
                    .partial_sigs
                    .append(&mut pruned_psbt_in.partial_sigs);
                if let Some(tap_key_sig) = pruned_psbt_in.tap_key_sig {
                    psbt_in.tap_key_sig = Some(tap_key_sig);
                }
                psbt_in
                    .tap_script_sigs
                    .append(&mut pruned_psbt_in.tap_script_sigs);
            } else {
                log::error!(
                    "Not all PSBT inputs are present in the pruned psbt. Pruned psbt: '{}'.",
                    &pruned_psbt
                );
            }
        }
    } else {
        hw.sign_tx(&mut psbt).await.map_err(Error::from)?;
    }
    Ok(psbt)
}

#[cfg(test)]
mod new_signature_tests {
    use liana::miniscript::bitcoin::{
        base64::{prelude::BASE64_STANDARD, Engine},
        psbt::Psbt,
    };

    use crate::app::state::psbt::new_signers;

    fn unsigned() -> Psbt {
        let base64 = include_str!("../../../test_assets/airgap/taproot-unsigned.psbt.base64");
        Psbt::deserialize(&BASE64_STANDARD.decode(base64.trim()).unwrap()).unwrap()
    }

    fn signed() -> Psbt {
        let base64 =
            include_str!("../../../test_assets/airgap/taproot-key-path-signed.psbt.base64");
        let signature = Psbt::deserialize(&BASE64_STANDARD.decode(base64.trim()).unwrap())
            .unwrap()
            .inputs[0]
            .tap_key_sig;
        let mut psbt = unsigned();
        psbt.inputs[0].tap_key_sig = signature;
        psbt
    }

    #[test]
    fn a_new_signature_names_its_signer() {
        let unsigned = unsigned();
        let internal_key = unsigned.inputs[0].tap_internal_key.unwrap();
        let (_, (fingerprint, _)) = &unsigned.inputs[0].tap_key_origins[&internal_key];
        assert_eq!(
            new_signers(&unsigned, &signed())
                .into_iter()
                .collect::<Vec<_>>(),
            vec![*fingerprint]
        );
    }

    #[test]
    fn an_unchanged_transaction_has_no_signer() {
        assert!(new_signers(&unsigned(), &unsigned()).is_empty());
        assert!(new_signers(&signed(), &signed()).is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{cache::Cache, state::PsbtsPanel},
        daemon::client::{Lianad, Request},
        utils::{mock::Daemon, sandbox::Sandbox},
    };

    use liana::descriptors::LianaDescriptor;
    use serde_json::json;
    use std::str::FromStr;

    const DESC: &str = "wsh(or_d(multi(2,[f714c228/48'/1'/0'/2']tpubDEwJnTwfKoMvu8AXXBPydBVWDpzNP5tatjjZ56q4TQioGL7iL9xzTbMoCCQ3tfGihtff7vtR4xsjcRuhZ7HWARVAkGZ1HZcpBhVdou76k7j/<0;1>/*,[2522f23c/48'/1'/0'/2']tpubDEoTU4bDW1EXN1rnLXnRfue1a7DeqjJcs39PkEeLcVXhVKzCnFo9yQX2EeeXJ6kh4hgbz5o9v7YAc1EE97AEJpJbKNmDxE3ZQo4msGPSp2J/<0;1>/*),and_v(v:thresh(1,pkh([f714c228/48'/1'/0'/2']tpubDEwJnTwfKoMvu8AXXBPydBVWDpzNP5tatjjZ56q4TQioGL7iL9xzTbMoCCQ3tfGihtff7vtR4xsjcRuhZ7HWARVAkGZ1HZcpBhVdou76k7j/<2;3>/*),a:pkh([2522f23c/48'/1'/0'/2']tpubDEoTU4bDW1EXN1rnLXnRfue1a7DeqjJcs39PkEeLcVXhVKzCnFo9yQX2EeeXJ6kh4hgbz5o9v7YAc1EE97AEJpJbKNmDxE3ZQo4msGPSp2J/<2;3>/*)),older(65535))))#9s8ekrce";

    #[tokio::test]
    async fn test_update_psbt() {
        let daemon = Daemon::new(vec![
            (
                Some(json!({"method": "getinfo", "params": Option::<Request>::None})),
                Ok(json!({
                    "version": "",
                    "network": "signet",
                    "block_height": 1000,
                    "sync": 1.0,
                    "descriptors": { "main": LianaDescriptor::from_str(DESC).unwrap() },
                    "receive_index": 4,
                    "change_index": 3,
                    "timestamp": 1000,
                })),
            ),
            (
                Some(json!({"method": "listspendtxs", "params": Option::<Request>::None})),
                Ok(json!({ "spend_txs": [{
                    "psbt": "cHNidP8BAIkCAAAAAc0x/jtWvFugrl8zc34KVIlWCugXT6JNtgir6UqX+Vv6AQAAAAD9////AkBCDwAAAAAAIgAgtQu/fA/8rQhJ0I6wUoBDO0vNa3lgsEpEIj7rTOMnBcXuIEkBAAAAACIAIOdCiXh7yL2V/f6S6KMTOzgqKkqyIXgmFuwDnmXbIiosAAAAAAABAP04AQIAAAAAAQKYYriMs/PtSqm6LPNWWFYskTL6nWZegJdwxYcVCRn8vwEAAAAA/f///87D7dkdgMd1Laj/v6xspNRtrQXGP+8BPFMLqkeBb6MRAQAAAAD9////AuGQDgAAAAAAIlEg7DgdNxI7WybaPUZXcMCh+uN1E4X8E5DzJIlj83S+tIMQZFgBAAAAACIAIJZAn7j5iOen7xo2sKzjMc24llTZIuS+RpdwcLHtE6ufAUCksqYUJBbHB9x8eHdoRvRqiGzG4wQXpmY96vh14zAJEM2CS/oZaNVC4Wj8rY2cdjAvZj9dlVZFPbOxx9g5tFxUAUA24s2KJ7sjSHUAcUSd4yqRK/G3CZM8qhkhyHhGDSS0zZvZaIcgoqOPe23gH32wAI9Aax1gJUDv4kKOqOx64ltg9BADAAEBKxBkWAEAAAAAIgAglkCfuPmI56fvGjawrOMxzbiWVNki5L5Gl3Bwse0Tq58BBYZSIQIeYxzruE4/cvi6zbRmB1asJO0bMfUutoH0bpubw1zAZSEDLZSmORZKW/k5A+4QxJR2/H+vcV8U0WPX9SvS+MRMffNSrnNkdqkUmNf1mL657o/oxxnHkIrtdNkbge+IrGt2qRSIigBO15eaB9dj93ihNpAX9HHDuoisbJNRiAP//wCyaCIGAh5jHOu4Tj9y+LrNtGYHVqwk7Rsx9S62gfRum5vDXMBlHPcUwigwAACAAQAAgAAAAIACAACAAAAAAAAAAAAiBgIr7HqsyKEvERWQsmsv6FleMuXThpI77+TVkQ3TSOOLURz3FMIoMAAAgAEAAIAAAACAAgAAgAIAAAAAAAAAIgYDLZSmORZKW/k5A+4QxJR2/H+vcV8U0WPX9SvS+MRMffMcJSLyPDAAAIABAACAAAAAgAIAAIAAAAAAAAAAACIGA/h0pUXGHq1+kSuTYVTO8RHKfQLJlhfNtm+qdcIIr09jHCUi8jwwAACAAQAAgAAAAIACAACAAgAAAAAAAAAAIgICGAO/4xFiX/S5DXTV6uARFTcMwP1hto8BtPkdn3gIjf0c9xTCKDAAAIABAACAAAAAgAIAAIACAAAAAgAAACICAuNOSbsNRv31XkF2ygwCOuCnsJNRLhV0isJ/VRdj1k7IHPcUwigwAACAAQAAgAAAAIACAACAAAAAAAIAAAAiAgOpBJHEchNOeXuQwuLHlwOfkAyfoGvrYfb4pCFLKEPw2hwlIvI8MAAAgAEAAIAAAACAAgAAgAIAAAACAAAAIgIDyLkJiZTjLCysDOQotYs9us5CEYev4kyTYW2uL2r5H1McJSLyPDAAAIABAACAAAAAgAIAAIAAAAAAAgAAAAAiAgIlvGBvHRPmmVP6sn9g/akW2VJAvbJagMnZ/24gLdITsxz3FMIoMAAAgAEAAIAAAACAAgAAgAMAAAADAAAAIgIDNmVQOMMezQgABjk1zjfc3I2eKFJ4xLqT55jG4BP4p0Ec9xTCKDAAAIABAACAAAAAgAIAAIABAAAAAwAAACICA4Subm7T6yYCMWLgDtMy92hOgjanJefukbCOSVEHlX0IHCUi8jwwAACAAQAAgAAAAIACAACAAQAAAAMAAAAiAgPpsETw12nxLEM6OSOPfxp4YYj8NtRcLdqBpi3S4/BTuRwlIvI8MAAAgAEAAIAAAACAAgAAgAMAAAADAAAAAA==",
                    "status": "broadcastable",
                }]})),
            ),
            (
                Some(
                    json!({"method": "listcoins", "params": vec![Vec::new(), vec!["fa5bf9974ae9ab08b64da24f17e80a5689540a7e73335faea05bbc563bfe31cd:1"]]}),
                ),
                Ok(json!({ "coins": [{
                    "amount": 10000,
                    "outpoint": "fa5bf9974ae9ab08b64da24f17e80a5689540a7e73335faea05bbc563bfe31cd:1",
                    "address": "TB1QJEQFLW8E3RN60MC6X6C2ECE3EKUFV4XEYTJTU35HWPCTRMGN4W0S3DCXH5",
                    "block_height": 200949,
                    "derivation_index": 0,
                    "is_immature": false,
                    "is_change": false,
                    "is_from_self": false,

                }]})),
            ),
            (
                Some(json!({"method": "getlabels", "params": vec![vec![
                    "4bc07e8fe753f7314b69da02a7cfbedc3e4e0d5fbee316a048240ae87b8aaa58",
                    "4bc07e8fe753f7314b69da02a7cfbedc3e4e0d5fbee316a048240ae87b8aaa58:0",
                    "4bc07e8fe753f7314b69da02a7cfbedc3e4e0d5fbee316a048240ae87b8aaa58:1",
                    "fa5bf9974ae9ab08b64da24f17e80a5689540a7e73335faea05bbc563bfe31cd:1",
                    "tb1qjeqflw8e3rn60mc6x6c2ece3ekufv4xeytjtu35hwpctrmgn4w0s3dcxh5",
                    "tb1qk59m7lq0ljkssjws36c99qzr8d9u66mevzcy53pz8m45ece8qhzs6alndx",
                    "tb1quapgj7rmez7etl07jt52xyem8q4z5j4jy9uzv9hvqw0xtkez9gkqaw7rgr",
                ]]})),
                Ok(json!({ "labels": {}})),
            ),
            (
                Some(json!({"method": "updatespend", "params": vec![vec![json!({})]]})),
                Ok(json!({})),
            ),
        ]);
        let wallet = Arc::new(Wallet::new(LianaDescriptor::from_str(DESC).unwrap()));
        let sandbox: Sandbox<PsbtsPanel> = Sandbox::new(PsbtsPanel::new(wallet.clone()));
        let client = Arc::new(Lianad::new(daemon.run()));
        let cache = Cache::default();
        let sandbox = sandbox
            .load(client.clone(), &Cache::default(), wallet)
            .await;
        let _sandbox = sandbox
            .update(
                client.clone(),
                &cache,
                Message::View(view::Message::Select(0)),
            )
            .await;
    }

    fn airgap_psbt(base64: &str) -> Psbt {
        Psbt::from_str(base64.trim()).unwrap()
    }

    fn airgap_sign(picked: Fingerprint) -> SignModal {
        let descriptor = LianaDescriptor::from_str(
            include_str!("../../../test_assets/airgap/multisig-testnet.descriptor").trim(),
        )
        .unwrap();
        let mut modal = SignModal::new(
            HashSet::new(),
            Arc::new(Wallet::new(descriptor)),
            LianaDirectory::new(std::env::temp_dir()),
            Network::Testnet,
            true,
            None,
            liana_ui::Variant::Liana,
        );
        let _ = modal.signed_by_airgapped_signer(
            Some(picked),
            &airgap_psbt(include_str!(
                "../../../test_assets/airgap/unsigned.psbt.base64"
            )),
            Answer::Signed(airgap_psbt(include_str!(
                "../../../test_assets/airgap/partially-signed.psbt.base64"
            ))),
        );
        modal
    }

    #[test]
    fn an_airgap_answer_from_another_device_is_refused() {
        let picked = Fingerprint::from_str("daba2d5f").unwrap();
        let modal = airgap_sign(picked);
        assert!(matches!(
            modal.error,
            Some(Error::Airgap(AirgapError::NotSignedBy(fingerprint))) if fingerprint == picked
        ));
        assert!(modal.signed.is_empty());
    }

    #[test]
    fn an_airgap_answer_marks_the_devices_that_signed() {
        let picked = Fingerprint::from_str("73c5da0a").unwrap();
        let modal = airgap_sign(picked);
        assert!(modal.error.is_none());
        assert_eq!(modal.signed, HashSet::from([picked]));
    }
}
