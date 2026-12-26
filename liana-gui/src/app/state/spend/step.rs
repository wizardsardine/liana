#![allow(clippy::result_large_err)]

use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    convert::TryInto,
    iter::FromIterator,
    str::FromStr,
    sync::Arc,
};

use iced::{Subscription, Task};
use liana::{
    miniscript::bitcoin::{
        address,
        bip32::{DerivationPath, Fingerprint},
        psbt::Psbt,
        secp256k1, Address, Amount, Denomination, Network, OutPoint,
    },
    spend::{SpendCreationError, DUST_OUTPUT_SATS, MAX_FEERATE_VB, MIN_FEERATE_VB},
};
use lianad::commands::{CreateRecoveryWarning, ListCoinsEntry};

use liana_ui::{
    component::{
        form,
        panels::spend::{DustWarning, FeeLevel},
    },
    widget::Element,
};

use crate::{
    app::{
        cache::Cache,
        error::Error,
        message::Message,
        state::{fiat_converter_for_wallet, psbt},
        view,
        wallet::Wallet,
    },
    daemon::{
        model::{
            coin_is_owned, remaining_sequence, spend_status_from_coins, Coin, CreateSpendResult,
            SpendTx,
        },
        Daemon,
    },
};
pub use liana_ui::component::amount::FiatAmount;

#[derive(Clone)]
pub struct TransactionDraft {
    network: Network,
    inputs: Vec<Coin>,
    recipients: Vec<Recipient>,
    generated: Option<(Psbt, Vec<CreateRecoveryWarning>)>,
    tx_label: Option<String>,
    labels: HashMap<String, String>,
    /// The timelock of the recovery path to use for spending.
    ///
    /// If the primary path will be used, this value will remain as `None`.
    /// Otherwise, its value should always be set to a recovery path,
    /// which may change from one to another.
    recovery_timelock: Option<u16>,
}

impl TransactionDraft {
    pub fn new(network: Network, recovery_timelock: Option<u16>) -> Self {
        Self {
            network,
            inputs: Vec::new(),
            recipients: Vec::new(),
            generated: None,
            tx_label: None,
            labels: HashMap::new(),
            recovery_timelock,
        }
    }

    pub fn is_recovery(&self) -> bool {
        self.recovery_timelock.is_some()
    }
}

pub trait Step {
    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message>;
    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message>;
    fn apply(&self, _draft: &mut TransactionDraft) {}
    fn interrupt(&mut self) {}
    fn load(&mut self, _coins: &[Coin], _tip_height: i32, _draft: &TransactionDraft) {}
    fn reload_wallet(&mut self, _wallet: Arc<Wallet>) {}
    fn subscription(&self) -> Subscription<Message> {
        Subscription::none()
    }
}

/// Filter the coins that should be available for selection.
///
/// `selected` will be `None` if the coins are being filtered for the first time.
/// In that case, all suitable coins will be selected for a recovery spend,
/// while for a primary path spend, no coins will be selected.
fn filter_coins(
    coins: &[Coin],
    recovery_timelock: Option<u16>,
    tip_height: i32,
    selected: Option<HashSet<OutPoint>>,
) -> Vec<(Coin, bool)> {
    coins
        .iter()
        .filter_map(|c| {
            if c.spend_info.is_none() && !c.is_immature {
                if let Some(recovery_timelock) = recovery_timelock {
                    c.block_height
                        .filter(|bh| {
                            tip_height + 1 >= bh + <u16 as Into<i32>>::into(recovery_timelock)
                        })
                        .map(|_| {
                            (
                                c.clone(),
                                selected
                                    .as_ref()
                                    .map(|sel| sel.contains(&c.outpoint))
                                    .unwrap_or(true),
                            )
                        })
                } else {
                    Some((
                        c.clone(),
                        selected
                            .as_ref()
                            .map(|sel| sel.contains(&c.outpoint))
                            .unwrap_or(false),
                    ))
                }
            } else {
                None
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub enum FeeMode {
    Manual,
    Smart(FeeLevel),
}

pub struct DefineSpend {
    recipients: Vec<Recipient>,
    /// If set, this is the index of a recipient that should
    /// receive the max amount.
    send_max_to_recipient: Option<usize>,
    /// Will be `true` if coins for spend were manually selected by user.
    /// Otherwise, will be `false` (including for self-send & recovery).
    is_user_coin_selection: bool,
    is_valid: bool,
    is_duplicate: bool,

    network: Network,
    wallet: Arc<Wallet>,
    curve: secp256k1::Secp256k1<secp256k1::VerifyOnly>,
    /// Leave as `None` for a primary path spend. Otherwise, this is the timelock
    /// corresponding to the recovery path to use for the spend.
    ///
    /// For a recovery path spend, this value can change from one timelock to another, but
    /// it must never be set to `None`.
    recovery_timelock: Option<u16>,
    tip_height: u32,
    coins: Vec<(Coin, bool)>,
    coins_labels: HashMap<String, String>,
    tx_label: form::Value<String>,
    amount_left_to_select: Option<Amount>,
    feerate: form::Value<String>,
    fee_mode: FeeMode,
    fee_amount: Option<Amount>,
    generated: Option<(Psbt, Vec<CreateRecoveryWarning>)>,
    warning: Option<Error>,
    /// Whether this is the first step of the spend creation.
    /// Required in order to know whether the user can navigate to a previous step.
    is_first_step: bool,
}

impl DefineSpend {
    pub fn new(
        network: Network,
        wallet: Arc<Wallet>,
        coins: &[Coin],
        tip_height: u32,
        recovery_timelock: Option<u16>,
        is_first_step: bool,
    ) -> Self {
        let coins = filter_coins(
            coins,
            recovery_timelock,
            tip_height.try_into().expect("i32 by consensus"),
            None,
        );

        Self {
            network,
            wallet,
            curve: secp256k1::Secp256k1::verification_only(),
            recovery_timelock,
            tip_height,
            generated: None,
            coins,
            coins_labels: HashMap::new(),
            tx_label: form::Value::default(),
            recipients: vec![Recipient::new(recovery_timelock.is_some())],
            // For recovery, send max to the (single) recipient.
            send_max_to_recipient: recovery_timelock.map(|_| 0),
            is_user_coin_selection: false,
            is_valid: false,
            is_duplicate: false,
            feerate: form::Value::default(),
            fee_mode: FeeMode::Smart(FeeLevel::Low),
            fee_amount: None,
            amount_left_to_select: None,
            warning: None,
            is_first_step,
        }
    }

    pub fn with_preselected_coins(mut self, preselected_coins: &[OutPoint]) -> Self {
        for (coin, selected) in &mut self.coins {
            *selected = preselected_coins.contains(&coin.outpoint);
        }
        self
    }

    pub fn with_coins_sorted(mut self, blockheight: u32) -> Self {
        self.sort_coins(blockheight);
        self
    }

    fn sort_coins(&mut self, blockheight: u32) {
        let timelock = self.timelock();
        self.coins.sort_by(|(a, a_selected), (b, b_selected)| {
            if *a_selected && !b_selected || !a_selected && *b_selected {
                b_selected.cmp(a_selected)
            } else if remaining_sequence(a, blockheight, timelock)
                == remaining_sequence(b, blockheight, timelock)
            {
                // bigger amount first
                b.amount.cmp(&a.amount)
            } else {
                // smallest blockheight (remaining_sequence) first
                a.block_height.cmp(&b.block_height)
            }
        });
    }

    pub fn self_send(mut self) -> Self {
        self.recipients = Vec::new();
        self.is_user_coin_selection = true;
        self
    }

    /// This is used for calculating a coin's remaining sequence.
    ///
    /// Use the first timelock if this is a primary path spend and otherwise the same
    /// timelock as used for the recovery.
    pub fn timelock(&self) -> u16 {
        self.recovery_timelock
            .unwrap_or_else(|| self.wallet.main_descriptor.first_timelock_value())
    }

    // If `is_redraft`, the validation of recipients will take into account
    // whether any should receive the max amount. Otherwise, all recipients
    // will be fully validated.
    fn form_values_are_valid(&self, is_redraft: bool) -> bool {
        self.feerate.valid
            && !self.feerate.value.is_empty()
            && (self.tx_label.valid || !self.needs_tx_label())
            // Recipients will be empty for self-send.
            && self.recipients.iter().enumerate().all(|(i, r)|
            r.valid() || (is_redraft && self.send_max_to_recipient == Some(i) && r.address_valid()))
    }

    fn needs_tx_label(&self) -> bool {
        let is_consolidation = self.recipients.is_empty()
            && self.coins.iter().filter(|(_, selected)| *selected).count() > 1;
        self.recipients.len() > 1 || is_consolidation
    }

    fn exists_duplicate(&self) -> bool {
        for (i, recipient) in self.recipients.iter().enumerate() {
            if !recipient.address.value.is_empty()
                && self.recipients[..i]
                    .iter()
                    .any(|r| r.address.value == recipient.address.value)
            {
                return true;
            }
        }
        false
    }

    fn check_valid(&mut self) {
        self.is_valid =
            self.form_values_are_valid(false) && self.coins.iter().any(|(_, selected)| *selected);
        self.is_duplicate = self.exists_duplicate();
    }
    /// redraft calculates the amount left to select and auto selects coins
    /// if the user did not select a coin manually
    fn redraft(&mut self, daemon: Arc<dyn Daemon + Sync + Send>) {
        if !self.form_values_are_valid(true) || self.exists_duplicate() {
            // The current form details are not valid to draft a spend, so remove any previously
            // calculated amount as it will no longer be valid and could be misleading, e.g. if
            // the user removes the amount from one of the recipients.
            // We can leave any coins selected as they will either be automatically updated
            // as soon as the form is valid or the user has selected these specific coins and
            // so we should not touch them.
            self.amount_left_to_select = None;
            // Remove any max amount from a recipient as it could be misleading.
            if let Some(i) = self.send_max_to_recipient {
                self.recipients
                    .get_mut(i)
                    .expect("max has been requested for this recipient so it must exist")
                    .update(
                        self.network,
                        view::CreateSpendMessage::RecipientEdited(i, "amount", "".to_string()),
                    );
            }
            self.fee_amount = None;
            return;
        }
        let is_self_transfer = self.recipients.is_empty();
        // Define the destinations for a primary path spend from all non-max recipients.
        // TODO: Set this variable only in the non-recovery case. For now, we use it later below
        // for setting `amount_left_to_select`, which is only required in the non-recovery case.
        let destinations: HashMap<Address<address::NetworkUnchecked>, u64> = self
            .recipients
            .iter()
            .enumerate()
            .filter_map(|(i, recipient)| {
                // A recipient that receives the max should be treated as change for coin selection.
                // Note that we only give a change output if its value is above the dust
                // threshold, but a user can only send payments above the same dust threshold,
                // so using change output to determine the max amount for a recipient will
                // not prevent a value that could otherwise be entered manually by the user.
                if self.send_max_to_recipient == Some(i) {
                    None
                } else {
                    Some((
                        Address::from_str(&recipient.address.value).expect("Checked before"),
                        recipient.amount().expect("Checked before"),
                    ))
                }
            })
            .collect();

        // we drop dust warning
        self.recipients.iter_mut().for_each(|r| {
            r.dust_warning = None;
            r.estimated_max = None;
        });

        let total_recipients = self.recipients.len();

        let recipient_with_max = if let Some(i) = self.send_max_to_recipient {
            Some((
                i,
                self.recipients
                    .get_mut(i)
                    .expect("max has been requested for this recipient so it must exist"),
            ))
        } else {
            None
        };
        let outpoints = if self.is_user_coin_selection
            || is_self_transfer
            || self.recovery_timelock.is_some()
        {
            // If user has edited selection, or otherwise for self-transfers and recovery spends, we pass the outpoints list.
            // (We could also in principle pass an empty outpoints list for a recovery spend if all should
            // be selected, i.e. not user edited, but this way we don't need to worry about checking selected
            // coins match those used in the recovery).
            let outpoints: Vec<_> = self
                .coins
                .iter()
                .filter_map(
                    |(c, selected)| {
                        if *selected {
                            Some(c.outpoint)
                        } else {
                            None
                        }
                    },
                )
                .collect();
            if outpoints.is_empty() {
                // If the user has deselected all coins, set any recipient's max amount to 0.
                if let Some((i, recipient)) = recipient_with_max {
                    recipient.update(
                        self.network,
                        view::CreateSpendMessage::RecipientEdited(i, "amount", "0".to_string()),
                    );
                }
                // Simply set the amount left to select as the total destination value. Note this
                // doesn't take account of the fee, but passing an empty list to `create_spend_tx`
                // would use auto-selection and so we settle for this approximation.
                // Note that for a recovery, the amount left to select is ignored by the view.
                self.amount_left_to_select = Some(Amount::from_sat(destinations.values().sum()));
                self.fee_amount = None;
                return;
            }
            outpoints
        } else if !self.is_user_coin_selection && self.send_max_to_recipient.is_some() {
            // If user has not selected coins, send the max available from all owned coins.
            self.coins
                .iter()
                .filter_map(|(c, _)| coin_is_owned(c).then_some(c.outpoint))
                .collect()
        } else {
            Vec::new() // pass empty list for auto-selection
        };

        // If sending the max to a recipient, use that recipient's address as the
        // change/recovery address.
        // Otherwise, for a primary path spend, use a fixed change address from the user's
        // own wallet so that we don't increment the change index.
        let max_address = if let Some((_, recipient)) = &recipient_with_max {
            Address::from_str(&recipient.address.value)
                .expect("Checked before")
                .as_unchecked()
                .clone()
        } else {
            self.wallet
                .main_descriptor
                .change_descriptor()
                .derive(0.into(), &self.curve)
                .address(self.network)
                .as_unchecked()
                .clone()
        };

        let feerate_vb = self.feerate.value.parse::<u64>().expect("Checked before");
        let recovery_timelock = self.recovery_timelock;
        match tokio::runtime::Handle::current().block_on(async {
            // If recovery timelock is set, create a recovery transaction. Otherwise, a regular spend.
            if let Some(reco_tl) = recovery_timelock {
                daemon
                    .create_recovery(max_address.clone(), &outpoints, feerate_vb, Some(reco_tl))
                    .await
                    // Map the PSBT to `CreateSpendResult` result. We only need the PSBT below.
                    .map(|(psbt, warnings)| CreateSpendResult::Success {
                        psbt,
                        warnings: warnings.iter().map(|w| w.to_string()).collect(),
                    })
            } else {
                daemon
                    .create_spend_tx(
                        &outpoints,
                        &destinations,
                        feerate_vb,
                        Some(max_address.clone()),
                    )
                    .await
            }
        }) {
            Ok(CreateSpendResult::Success { psbt, .. }) => {
                self.warning = None;
                self.fee_amount = Some(psbt.fee().expect("Valid fees"));
                // Update selected coins for auto-selection (non-recovery case).
                if !self.is_user_coin_selection && self.recovery_timelock.is_none() {
                    let selected_coins: Vec<OutPoint> = psbt
                        .unsigned_tx
                        .input
                        .iter()
                        .map(|c| c.previous_output)
                        .collect();
                    // Mark coins as selected.
                    for (coin, selected) in &mut self.coins {
                        *selected = selected_coins.contains(&coin.outpoint);
                    }
                }
                // As coin selection was successful, we can assume there is nothing left to select.
                self.amount_left_to_select = Some(Amount::from_sat(0));
                if let Some((i, recipient)) = recipient_with_max {
                    // If there's no change output, any excess must be below the dust threshold
                    // and so the max available for this recipient is 0.
                    let amount = psbt
                        .unsigned_tx
                        .output
                        .iter()
                        .find(|o| {
                            o.script_pubkey == max_address.clone().assume_checked().script_pubkey()
                        })
                        .map(|change_output| change_output.value.to_btc())
                        .unwrap_or(0.0)
                        .to_string();
                    recipient.update(
                        self.network,
                        view::CreateSpendMessage::RecipientEdited(i, "amount", amount),
                    );
                }
            }
            Ok(CreateSpendResult::InsufficientFunds { missing }) => handle_max_under_dust(
                &mut self.fee_amount,
                self.is_user_coin_selection,
                self.recovery_timelock.is_none(),
                &mut self.coins,
                recipient_with_max,
                &mut self.amount_left_to_select,
                &mut self.warning,
                Some(missing),
                total_recipients,
                self.network,
            ),
            Err(e) => {
                self.warning = Some(e.into());
                self.fee_amount = None;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_max_under_dust(
    fee_amount: &mut Option<Amount>,
    is_user_coin_selection: bool,
    recovery_timelock_none: bool,
    coins: &mut [(Coin, bool)],
    recipient_with_max: Option<(usize, &mut Recipient)>,
    amount_left_to_select: &mut Option<Amount>,
    warning: &mut Option<Error>,
    missing: Option<u64>,
    total_recipients: usize,
    network: Network,
) {
    *fee_amount = None;
    let missing = missing.unwrap_or(DUST_OUTPUT_SATS);
    let mut selected_coins = 0;
    // To be sure, we exclude recovery transactions here, although they
    // can't currently reach this part of code.
    if !is_user_coin_selection && recovery_timelock_none {
        // The missing amount is based on all candidates for coin selection
        // being used, which are all owned coins.
        coins.iter_mut().for_each(|(coin, selected)| {
            *selected = coin_is_owned(coin);
            if *selected {
                selected_coins += 1;
            }
        })
    }
    let all_selected = selected_coins == coins.len();
    if let Some((i, recipient)) = recipient_with_max {
        *amount_left_to_select = None;
        // In this case an output has MAX selected, but the available amount
        // is lower than the dust limit.
        recipient.dust_warning = Some(if all_selected {
            DustWarning::AddFunds
        } else {
            DustWarning::SelectMoreCoins
        });
        let amount = String::new();
        recipient.update(
            network,
            view::CreateSpendMessage::RecipientEdited(i, "amount", amount),
        );
        *amount_left_to_select = None;
        if total_recipients > 1 {
            recipient.estimated_max = None;
        } else if missing > DUST_OUTPUT_SATS {
            // NOTE: Not reachable in theory
        } else {
            recipient.estimated_max = Some(Amount::from_sat(DUST_OUTPUT_SATS - missing));
        }
    } else {
        *warning = None;
        *amount_left_to_select = Some(Amount::from_sat(missing));
    }
}

impl Step for DefineSpend {
    fn load(&mut self, coins: &[Coin], tip_height: i32, draft: &TransactionDraft) {
        self.tip_height = tip_height as u32;
        match (self.recovery_timelock, draft.recovery_timelock) {
            (Some(old_tl), Some(new_tl)) => {
                if old_tl != new_tl {
                    // If the timelock has changed, reinitialise this step.
                    let new = Self::new(
                        self.network,
                        self.wallet.clone(),
                        coins,
                        tip_height as u32,
                        Some(new_tl),
                        self.is_first_step,
                    );
                    *self = new;
                    return;
                } else {
                    // If the timelock has not changed, we keep the existing coins selection if it has already been edited
                    // by the user or otherwise if the form values are valid. The form values being valid means a redraft has
                    // been performed and so we keep the currently selected coins in order that the recipient amount displayed
                    // matches the selection.
                    let selected = (self.is_user_coin_selection
                        || self.form_values_are_valid(true))
                    .then_some(
                        self.coins
                            .iter()
                            .filter_map(|(coin, sel)| sel.then_some(coin.outpoint))
                            .collect(),
                    );
                    self.coins = filter_coins(coins, self.recovery_timelock, tip_height, selected);
                }
            }
            _ => {
                // We don't handle the case of a recovery timelock being added or removed:
                // A spend is either primary or recovery and cannot change from one to the other.
            }
        }
        self.check_valid();
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::View(view::Message::CreateSpend(msg)) => {
                let is_label_edit = matches!(
                    msg,
                    view::CreateSpendMessage::TxLabelEdited(_)
                        | view::CreateSpendMessage::RecipientEdited(_, "label", _)
                );
                let draft_inputs = (self.form_values_are_valid(true), self.feerate.value.clone());
                match msg {
                    view::CreateSpendMessage::TxLabelEdited(label) => {
                        self.tx_label.valid =
                            crate::app::state::label::is_valid_label_value(&label);
                        self.tx_label.value = label;
                    }
                    view::CreateSpendMessage::Clear => {
                        let is_self_send = self.recipients.is_empty();
                        let mut cleared = Self::new(
                            self.network,
                            self.wallet.clone(),
                            self.coins
                                .iter()
                                .map(|(c, _)| c.clone())
                                .collect::<Vec<ListCoinsEntry>>()
                                .as_slice(),
                            self.tip_height,
                            self.recovery_timelock,
                            self.is_first_step,
                        );
                        if is_self_send {
                            cleared = cleared.self_send();
                        }
                        cleared.coins_labels = std::mem::take(&mut self.coins_labels);
                        cleared.sort_coins(self.tip_height);
                        *self = cleared;
                        return Task::none();
                    }
                    view::CreateSpendMessage::AddRecipient => {
                        self.recipients.push(Recipient::default());
                    }
                    view::CreateSpendMessage::DeleteRecipient(i) => {
                        self.recipients.remove(i);
                        if self.recipients.len() < 2 {
                            self.tx_label.valid = true;
                            self.tx_label.value = "".to_string();
                        }
                        if let Some(j) = self.send_max_to_recipient {
                            match j.cmp(&i) {
                                Ordering::Equal => {
                                    self.send_max_to_recipient = None;
                                }
                                Ordering::Greater => {
                                    self.send_max_to_recipient = Some(
                                        j.checked_sub(1)
                                            .expect("j must be greater than 0 in this case"),
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                    view::CreateSpendMessage::SelfTransfer => {
                        self.recipients.clear();
                        self.send_max_to_recipient = None;
                        self.tx_label.valid = true;
                        self.tx_label.value = String::new();
                    }
                    view::CreateSpendMessage::RecipientEdited(i, _, _)
                    | view::CreateSpendMessage::RecipientFiatAmountEdited(i, _, _) => {
                        self.recipients
                            .get_mut(i)
                            .unwrap()
                            .update(cache.network, msg);
                    }
                    view::CreateSpendMessage::FeerateEdited(s) => {
                        if let Ok(value) = s.parse::<u64>() {
                            self.feerate.value = s;
                            self.feerate.valid = (MIN_FEERATE_VB..=MAX_FEERATE_VB).contains(&value);
                        } else if s.is_empty() {
                            self.feerate.value = "".to_string();
                            self.feerate.valid = true;
                        } else {
                            self.feerate.valid = false;
                        }
                        self.warning = None;
                    }
                    view::CreateSpendMessage::FeeModeManual => {
                        self.fee_mode = FeeMode::Manual;
                        self.warning = None;
                    }
                    view::CreateSpendMessage::FeeModeSmart => {
                        self.fee_mode = FeeMode::Smart(FeeLevel::Low);
                        self.warning = None;
                    }
                    view::CreateSpendMessage::SelectFeeLevel(level) => {
                        self.fee_mode = FeeMode::Smart(level);
                        self.warning = None;
                    }
                    view::CreateSpendMessage::Generate => {
                        let inputs: Vec<OutPoint> = self
                            .coins
                            .iter()
                            .filter_map(
                                |(coin, selected)| {
                                    if *selected {
                                        Some(coin.outpoint)
                                    } else {
                                        None
                                    }
                                },
                            )
                            .collect();
                        let mut outputs: HashMap<Address<address::NetworkUnchecked>, u64> =
                            HashMap::new();
                        let feerate_vb = self.feerate.value.parse::<u64>().unwrap_or(0);
                        self.warning = None;
                        if let Some(reco_tl) = self.recovery_timelock {
                            let recovery_address = Address::from_str(
                                &self
                                    .recipients
                                    .first()
                                    .expect("recovery spend has a recipient")
                                    .address
                                    .value,
                            )
                            .expect("Checked before");
                            return Task::perform(
                                async move {
                                    daemon
                                        .create_recovery(
                                            recovery_address,
                                            &inputs,
                                            feerate_vb,
                                            Some(reco_tl),
                                        )
                                        .await
                                        .map_err(|e| e.into())
                                },
                                Message::Psbt,
                            );
                        } else {
                            for recipient in &self.recipients {
                                let address = Address::from_str(&recipient.address.value)
                                    .expect("Checked before");
                                outputs
                                    .insert(address, recipient.amount().expect("Checked before"));
                            }
                            return Task::perform(
                                async move {
                                    daemon
                                        .create_spend_tx(&inputs, &outputs, feerate_vb, None)
                                        .await
                                        .map_err(|e| e.into())
                                        .and_then(|res| match res {
                                            CreateSpendResult::Success { psbt, warnings } => {
                                                // The daemon returns these already worded, so
                                                // they pass through untranslated.
                                                Ok((
                                                    psbt,
                                                    warnings
                                                        .into_iter()
                                                        .map(CreateRecoveryWarning::String)
                                                        .collect(),
                                                ))
                                            }
                                            CreateSpendResult::InsufficientFunds { missing } => {
                                                Err(SpendCreationError::CoinSelection(
                                                    liana::spend::InsufficientFunds { missing },
                                                )
                                                .into())
                                            }
                                        })
                                },
                                Message::Psbt,
                            );
                        }
                    }
                    view::CreateSpendMessage::SelectCoin(i) => {
                        if let Some(coin) = self.coins.get_mut(i) {
                            coin.1 = !coin.1;
                            // Once user edits selection, auto-selection can no longer be used.
                            self.is_user_coin_selection = true;
                        }
                    }
                    view::CreateSpendMessage::SendMaxToRecipient(i) => {
                        if let Some(recipient) = self.recipients.get_mut(i) {
                            if self.send_max_to_recipient == Some(i) {
                                // If already set to this recipient, then unset it.
                                self.send_max_to_recipient = None;
                                recipient.dust_warning = None;
                                recipient.estimated_max = None;
                            } else {
                                // Either it's set to some other recipient or not at all.
                                self.send_max_to_recipient = Some(i);
                            };
                        }
                    }
                    _ => {}
                }

                if let (FeeMode::Smart(level), Some(est)) = (self.fee_mode, cache.feerate_estimate)
                {
                    let value = match level {
                        FeeLevel::Low => est.low,
                        FeeLevel::Medium => est.medium.unwrap_or(est.low),
                        FeeLevel::High => est.high,
                    };
                    self.feerate.value = value.to_string();
                    self.feerate.valid = (MIN_FEERATE_VB..=MAX_FEERATE_VB).contains(&value);
                }

                // Attempt to select coins automatically if:
                // - all form values have been added and validated
                // - not a self-send
                // - user has not yet selected coins manually
                // A label is not part of the draft: editing one only requires a new draft if
                // it changes whether the form can be drafted.
                if !is_label_edit
                    || draft_inputs
                        != (self.form_values_are_valid(true), self.feerate.value.clone())
                {
                    self.redraft(daemon);
                }
                self.check_valid();
            }
            Message::Psbt(res) => match res {
                Ok(psbt) => {
                    self.generated = Some(psbt);
                    return Task::perform(async {}, |_| Message::View(view::Message::Next));
                }
                Err(e) => self.warning = Some(e),
            },
            Message::Labels(res) => match res {
                Ok(labels) => {
                    self.coins_labels = labels;
                }
                Err(e) => self.warning = Some(e),
            },
            Message::CoinsTipHeight(res_coins, res_tip) => match (res_coins, res_tip) {
                (Ok(coins), Ok(tip)) => {
                    self.tip_height = tip as u32;
                    // If it's a recovery spend and user has never edited the selection, then we won't pass
                    // any selection and will let `filter_coins` select all by default.
                    let selected = (self.recovery_timelock.is_none()
                        || self.is_user_coin_selection)
                        .then_some(HashSet::from_iter(self.coins.iter().filter_map(
                            |(c, selected)| {
                                if *selected {
                                    Some(c.outpoint)
                                } else {
                                    None
                                }
                            },
                        )));
                    self.coins = filter_coins(&coins, self.recovery_timelock, tip, selected);
                    self.sort_coins(tip as u32);
                    // In case some selected coins are not spendable anymore and
                    // new coins make more sense to be selected. A redraft is triggered
                    // if all forms are valid (checked in the redraft method)
                    self.redraft(daemon);
                    self.check_valid();
                }
                (Err(e), _) | (Ok(_), Err(e)) => self.warning = Some(e),
            },
            _ => {}
        };
        Task::none()
    }

    fn apply(&self, draft: &mut TransactionDraft) {
        draft.inputs = self
            .coins
            .iter()
            .filter_map(|(coin, selected)| if *selected { Some(coin) } else { None })
            .cloned()
            .collect();
        if let Some((psbt, _)) = &self.generated {
            draft.labels.clone_from(&self.coins_labels);
            for (i, output) in psbt.unsigned_tx.output.iter().enumerate() {
                if let Some(label) = self
                    .recipients
                    .iter()
                    .find(|recipient| {
                        !recipient.label.value.is_empty()
                            && Address::from_str(&recipient.address.value)
                                .unwrap()
                                .assume_checked()
                                .matches_script_pubkey(&output.script_pubkey)
                            && output.value.to_sat() == recipient.amount().unwrap()
                    })
                    .map(|recipient| recipient.label.value.to_string())
                {
                    draft.labels.insert(
                        OutPoint {
                            txid: psbt.unsigned_tx.compute_txid(),
                            vout: i as u32,
                        }
                        .to_string(),
                        label,
                    );
                }
            }
        }
        draft.recipients.clone_from(&self.recipients);
        draft.tx_label = self.needs_tx_label().then(|| self.tx_label.value.clone());
        draft.generated.clone_from(&self.generated);
    }

    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        let converter = fiat_converter_for_wallet(&self.wallet, cache);
        let max_under_dust = self
            .recipients
            .iter()
            .any(|r| r.estimated_max.is_some() || r.dust_warning.is_some());
        view::spend::create_spend_tx(
            cache,
            converter.as_ref(),
            &self.recipients,
            self.send_max_to_recipient,
            self.is_duplicate,
            self.timelock(),
            self.recovery_timelock,
            &self.coins,
            &self.coins_labels,
            self.needs_tx_label().then_some(&self.tx_label),
            self.amount_left_to_select.as_ref(),
            &self.feerate,
            self.fee_mode,
            self.fee_amount.as_ref(),
            self.warning.as_ref(),
            self.is_first_step,
            max_under_dust,
        )
    }

    fn reload_wallet(&mut self, wallet: Arc<Wallet>) {
        self.wallet = wallet;
    }
}

#[derive(Debug, Default, Clone)]
pub struct Recipient {
    pub label: form::Value<String>,
    pub address: form::Value<String>,
    pub amount: form::Value<String>,
    pub estimated_max: Option<Amount>,
    // This is only `Some` if the user has entered a fiat amount directly.
    pub fiat_amount: Option<form::Value<String>>,
    pub fiat_converter: Option<view::FiatAmountConverter>,
    pub is_recovery: bool,
    pub dust_warning: Option<DustWarning>,
}

impl Recipient {
    fn new(is_recovery: bool) -> Self {
        Self {
            is_recovery,
            ..Default::default()
        }
    }

    fn amount(&self) -> Result<u64, Error> {
        if self.amount.value.is_empty() {
            return Err(Error::Unexpected("Amount should be non-zero".to_string()));
        }

        let amount = Amount::from_str_in(&self.amount.value, Denomination::Bitcoin)
            .map_err(|_| Error::Unexpected("cannot parse output amount".to_string()))?;

        if amount.to_sat() == 0 {
            return Err(Error::Unexpected("Amount should be non-zero".to_string()));
        }

        if amount.to_sat() < DUST_OUTPUT_SATS {
            return Err(Error::Unexpected("Amount should be non-zero".to_string()));
        }

        if let Ok(address) = Address::from_str(&self.address.value) {
            if amount <= address.assume_checked().script_pubkey().minimal_non_dust() {
                return Err(Error::Unexpected(
                    "Amount must be superior to script dust value".to_string(),
                ));
            }
        }

        Ok(amount.to_sat())
    }

    fn address_valid(&self) -> bool {
        !self.address.value.is_empty() && self.address.valid
    }

    fn valid(&self) -> bool {
        self.address_valid()
            && !self.amount.value.is_empty()
            && self.amount.valid
            && !self.label.value.is_empty()
            && self.label.valid
    }

    fn update(&mut self, network: Network, message: view::CreateSpendMessage) {
        match message {
            view::CreateSpendMessage::RecipientEdited(_, "address", address) => {
                self.address.value = address;
                if let Ok(address) = Address::from_str(&self.address.value) {
                    self.address.valid = address.is_valid_for_network(network);
                    if !self.amount.value.is_empty() {
                        self.amount.valid = self.amount().is_ok();
                    }
                } else if self.address.value.is_empty() {
                    // Make the error disappear if we deleted the invalid address
                    self.address.valid = true;
                } else {
                    self.address.valid = false;
                }
            }
            view::CreateSpendMessage::RecipientFiatAmountEdited(_, fiat_amt_str, converter) => {
                self.amount.warning = None; // Clear any warning on the BTC amount as it is no longer the last edited field.
                self.fiat_converter = Some(converter);
                if fiat_amt_str.is_empty() {
                    self.fiat_amount = Some(form::Value::default());
                    self.amount = form::Value::default(); // reset the BTC amount to be consistent
                    return;
                }
                // Don't allow more than currency's decimal places for fiat amounts.
                if fiat_amt_str
                    .split_once(".")
                    .filter(|(_, decimals)| {
                        converter.currency().decimals() == 0
                            || decimals.len() > converter.currency().decimals()
                    })
                    .is_some()
                {
                    return;
                }
                let Ok(fiat_amount) = FiatAmount::from_str_in(&fiat_amt_str, converter.currency())
                else {
                    // We don't save the invalid fiat amount.
                    return;
                };
                match converter.convert_to_btc(&fiat_amount) {
                    Ok(btc_amount) => {
                        // Update both BTC and fiat amounts.
                        self.amount.value = btc_amount.to_btc().to_string();
                        self.amount.valid = self.amount().is_ok();
                        self.fiat_amount = Some(form::Value {
                            value: fiat_amt_str,
                            valid: true,
                            warning: None,
                        });
                    }
                    Err(e) => {
                        // Probably the BTC amount is too large.
                        tracing::debug!("Could not convert fiat to BTC: {e}");
                        self.fiat_amount = Some(form::Value {
                            value: fiat_amt_str,
                            valid: false,
                            warning: Some(crate::t!("spend-could-not-convert-btc")),
                        });
                    }
                }
            }
            view::CreateSpendMessage::RecipientEdited(_, "amount", amount) => {
                self.fiat_amount = None; // Clear any fiat amount to indicate BTC amount is now primary.
                self.fiat_converter = None;
                self.amount.warning = None;

                // If a float has been passed with more than 8 decimal places, and truncating it
                // to 8 decimal places would result in a valid BTC amount, we truncate it and show a warning.
                // This can only happen if the user pastes an amount, as the input only allows up to 8 decimal places.
                // Otherwise, keep the full string value.
                self.amount.value = f64::from_str(&amount)
                    .ok()
                    .and_then(|_| amount.split_once('.'))
                    .filter(|(_, fraction)| fraction.len() > 8)
                    .map(|(integer, fraction)| format!("{}.{}", integer, &fraction[..8]))
                    .filter(|truncated| {
                        Amount::from_str_in(truncated, Denomination::Bitcoin).is_ok()
                    })
                    .inspect(|_| {
                        self.amount.warning = Some(crate::t!("spend-amount-truncated"));
                    })
                    .unwrap_or(amount);

                if !self.amount.value.is_empty() {
                    self.amount.valid = self.amount().is_ok();
                } else {
                    // Make the error disappear if we deleted the invalid amount
                    self.amount.valid = true;
                }
            }
            view::CreateSpendMessage::RecipientEdited(_, "label", label) => {
                self.label.valid = super::super::label::is_valid_label_value(&label);
                self.label.value = label;
            }
            _ => {}
        };
    }

    pub fn view(
        &self,
        i: usize,
        is_max_selected: bool,
        fiat_converter: Option<&view::FiatAmountConverter>,
        can_delete: bool,
    ) -> Element<'_, view::CreateSpendMessage> {
        let mut fiat_form_value = self.fiat_amount.as_ref();

        // If we have a fiat converter, check if it has changed since the last time we set
        // the fiat amount. If it has changed, we may need to update the fiat amount
        // depending on whether the currency or price has changed.
        if let (Some(current_conv), Some(prev_conv)) =
            (fiat_converter, self.fiat_converter.as_ref())
        {
            if current_conv.currency() != prev_conv.currency() {
                fiat_form_value = None; // convert any BTC amount to fiat in the new currency
            } else if current_conv.price_per_btc() != prev_conv.price_per_btc() {
                // If the fiat amount is not valid, keep it as is so the user can correct it.
                // Else, convert any BTC amount to fiat at the new price.
                if self.fiat_amount.as_ref().is_some_and(|fa| fa.valid) {
                    fiat_form_value = None;
                }
            }
        }

        view::spend::recipient_view(
            i,
            &self.address,
            &self.amount,
            fiat_form_value,
            fiat_converter,
            &self.label,
            is_max_selected,
            self.is_recovery,
            can_delete,
            self.dust_warning,
            self.estimated_max,
        )
    }
}

pub struct SaveSpend {
    wallet: Arc<Wallet>,
    spend: Option<(psbt::PsbtState, Vec<CreateRecoveryWarning>)>,
    curve: secp256k1::Secp256k1<secp256k1::VerifyOnly>,
}

impl SaveSpend {
    pub fn new(wallet: Arc<Wallet>) -> Self {
        Self {
            wallet,
            spend: None,
            curve: secp256k1::Secp256k1::verification_only(),
        }
    }
}

impl Step for SaveSpend {
    fn load(&mut self, _coins: &[Coin], tip_height: i32, draft: &TransactionDraft) {
        let (psbt, warnings) = draft.generated.clone().unwrap();
        let status = spend_status_from_coins(
            &psbt,
            &draft.inputs,
            &self.wallet.main_descriptor,
            tip_height,
        );
        let mut tx = SpendTx::new_with_status(
            None,
            psbt,
            draft.inputs.clone(),
            status,
            &self.wallet.main_descriptor,
            &self.curve,
            draft.network,
        );
        tx.labels.clone_from(&draft.labels);

        if let Some(label) = &draft.tx_label {
            let txid = tx.psbt.unsigned_tx.compute_txid();
            tx.labels.insert(txid.to_string(), label.clone());
            // A single input change inherits the label of its coin.
            if tx.is_send_to_self() && tx.psbt.unsigned_tx.input.len() > 1 {
                for index in tx.change_address_indexes() {
                    tx.labels
                        .insert(OutPoint::new(txid, index as u32).to_string(), label.clone());
                }
            }
        }

        self.spend = Some((
            psbt::PsbtState::new(self.wallet.clone(), tx, false),
            warnings,
        ));
    }

    fn reload_wallet(&mut self, wallet: Arc<Wallet>) {
        self.wallet = wallet;
    }

    fn interrupt(&mut self) {
        if let Some((psbt_state, _)) = &mut self.spend {
            psbt_state.interrupt()
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        if let Some((psbt_state, _)) = &self.spend {
            psbt_state.subscription()
        } else {
            Subscription::none()
        }
    }

    fn update(
        &mut self,
        daemon: Arc<dyn Daemon + Sync + Send>,
        cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        if let Some((psbt_state, _)) = &mut self.spend {
            psbt_state.update(daemon, cache, message)
        } else {
            Task::none()
        }
    }

    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        let (psbt_state, warnings) = self.spend.as_ref().unwrap();
        let content = view::spend::spend_view(
            cache,
            &psbt_state.tx,
            warnings,
            psbt_state.saved,
            &psbt_state.desc_policy,
            &psbt_state.wallet.keys_aliases,
            psbt_state.labels_edited.cache(),
            if let Some(psbt::PsbtModal::Sign(m)) = &psbt_state.modal {
                m.is_signing()
            } else {
                false
            },
            psbt_state.warning.as_ref(),
            fiat_converter_for_wallet(&psbt_state.wallet, cache),
        );
        if let Some(modal) = &psbt_state.modal {
            modal.as_ref().view(content)
        } else {
            content
        }
    }
}

pub struct SelectRecoveryPath {
    wallet: Arc<Wallet>,
    recovery_paths: Vec<RecoveryPath>,
    selected_path: Option<usize>,
    warning: Option<Error>,
}

impl SelectRecoveryPath {
    pub fn new(wallet: Arc<Wallet>, coins: &[Coin], tip_height: i32) -> Self {
        Self {
            recovery_paths: recovery_paths(&wallet, coins, tip_height),
            wallet,
            selected_path: None,
            warning: None,
        }
    }

    pub fn load_from_coins_and_tip_height(&mut self, coins: &[Coin], tip_height: i32) {
        self.warning = None;
        // Update the available recovery paths, maintaining any selected path.
        let selected_seq = self.selected_path.and_then(|selected| {
            self.recovery_paths
                .get(selected)
                .map(|reco_path| reco_path.sequence)
        });
        self.recovery_paths = recovery_paths(&self.wallet, coins, tip_height);
        self.selected_path = selected_seq.and_then(|seq| {
            self.recovery_paths
                .iter()
                .enumerate()
                .find_map(|(i, path)| (path.sequence == seq).then_some(i))
        });
    }
}

impl Step for SelectRecoveryPath {
    fn load(&mut self, coins: &[Coin], tip_height: i32, _draft: &TransactionDraft) {
        self.load_from_coins_and_tip_height(coins, tip_height);
    }

    fn reload_wallet(&mut self, wallet: Arc<Wallet>) {
        self.wallet = wallet;
    }

    fn view<'a>(&'a self, cache: &'a Cache) -> Element<'a, view::Message> {
        view::recovery::recovery(
            cache,
            self.recovery_paths
                .iter()
                .enumerate()
                .filter_map(|(i, path)| {
                    if path.number_of_coins > 0 {
                        Some(view::recovery::recovery_path_entry(
                            i,
                            path.threshold,
                            &path.origins,
                            path.total_amount,
                            path.number_of_coins,
                            &self.wallet.keys_aliases,
                            self.selected_path == Some(i),
                            cache.hide_amounts,
                        ))
                    } else {
                        None
                    }
                })
                .collect(),
            self.selected_path,
            self.warning.as_ref(),
        )
    }

    fn update(
        &mut self,
        _daemon: Arc<dyn Daemon + Sync + Send>,
        _cache: &Cache,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::CoinsTipHeight(res_coins, res_tip) => match (res_coins, res_tip) {
                (Ok(coins), Ok(tip)) => {
                    self.load_from_coins_and_tip_height(&coins, tip);
                }
                (Err(e), _) | (Ok(_), Err(e)) => {
                    self.warning = Some(e);
                }
            },
            Message::View(view::Message::CreateSpend(view::CreateSpendMessage::SelectPath(
                index,
            ))) => {
                if Some(index) == self.selected_path {
                    self.selected_path = None;
                } else {
                    self.selected_path = Some(index);
                }
            }
            _ => {}
        };
        Task::none()
    }

    fn apply(&self, draft: &mut TransactionDraft) {
        if let Some(selected_path) = self.selected_path {
            if let Some(path) = self.recovery_paths.get(selected_path) {
                draft.recovery_timelock = Some(path.sequence);
            }
        }
    }
}

pub struct RecoveryPath {
    threshold: usize,
    sequence: u16,
    origins: Vec<(Fingerprint, HashSet<DerivationPath>)>,
    total_amount: Amount,
    number_of_coins: usize,
}

fn recovery_paths(wallet: &Wallet, coins: &[Coin], tip_height: i32) -> Vec<RecoveryPath> {
    wallet
        .main_descriptor
        .policy()
        .recovery_paths()
        .iter()
        .map(|(&sequence, path)| {
            let (number_of_coins, total_amount) = coins
                .iter()
                .filter(|coin| {
                    coin.block_height.is_some() // only confirmed coins are included in a recovery transaction
                        && coin.spend_info.is_none()
                        && remaining_sequence(coin, tip_height as u32, sequence) <= 1
                })
                .fold(
                    (0, Amount::from_sat(0)),
                    |(number_of_coins, total_amount), coin| {
                        (number_of_coins + 1, total_amount + coin.amount)
                    },
                );

            let (threshold, origins) = path.thresh_origins();
            RecoveryPath {
                total_amount,
                number_of_coins,
                sequence,
                threshold,
                origins: origins.into_iter().collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{daemon::client::Lianad, utils::mock::Daemon as DaemonMock};
    use liana::{label::Label, miniscript::bitcoin};
    use std::str::FromStr;

    const DESC: &str = "wsh(or_d(multi(2,[f714c228/48'/1'/0'/2']tpubDEwJnTwfKoMvu8AXXBPydBVWDpzNP5tatjjZ56q4TQioGL7iL9xzTbMoCCQ3tfGihtff7vtR4xsjcRuhZ7HWARVAkGZ1HZcpBhVdou76k7j/<0;1>/*,[2522f23c/48'/1'/0'/2']tpubDEoTU4bDW1EXN1rnLXnRfue1a7DeqjJcs39PkEeLcVXhVKzCnFo9yQX2EeeXJ6kh4hgbz5o9v7YAc1EE97AEJpJbKNmDxE3ZQo4msGPSp2J/<0;1>/*),and_v(v:thresh(1,pkh([f714c228/48'/1'/0'/2']tpubDEwJnTwfKoMvu8AXXBPydBVWDpzNP5tatjjZ56q4TQioGL7iL9xzTbMoCCQ3tfGihtff7vtR4xsjcRuhZ7HWARVAkGZ1HZcpBhVdou76k7j/<2;3>/*),a:pkh([2522f23c/48'/1'/0'/2']tpubDEoTU4bDW1EXN1rnLXnRfue1a7DeqjJcs39PkEeLcVXhVKzCnFo9yQX2EeeXJ6kh4hgbz5o9v7YAc1EE97AEJpJbKNmDxE3ZQo4msGPSp2J/<2;3>/*)),older(65535))))#9s8ekrce";

    fn dummy_coin(vout: u32, block_height: i32) -> Coin {
        Coin {
            outpoint: OutPoint::new(
                bitcoin::Txid::from_str(
                    "f7bd1b2a995b689d326e51eb742eb1088c4a8f110d9cb56128fd553acc9f88e5",
                )
                .unwrap(),
                vout,
            ),
            amount: Amount::from_sat(100_000),
            address: bitcoin::Address::from_str("bc1qvrl2849aggm6qry9ea7xqp2kk39j8vaa8r3cwg")
                .unwrap()
                .assume_checked(),
            derivation_index: bitcoin::bip32::ChildNumber::Normal { index: vout },
            block_height: Some(block_height),
            is_immature: false,
            is_change: false,
            is_from_self: false,
            default_label: Label::None,
            spend_info: None,
        }
    }

    #[tokio::test]
    async fn test_clear_keeps_coins_labels() {
        let tip_height = 800_000;
        let coins = [dummy_coin(0, 700_000), dummy_coin(1, 750_000)];
        let wallet = Arc::new(Wallet::new(
            liana::descriptors::LianaDescriptor::from_str(DESC).unwrap(),
        ));
        let mut step = DefineSpend::new(Network::Bitcoin, wallet, &coins, tip_height, None, true);
        let labels: HashMap<String, String> = coins
            .iter()
            .map(|c| (c.outpoint.to_string(), format!("label {}", c.outpoint.vout)))
            .collect();
        step.coins_labels = labels.clone();
        step.coins[0].1 = true;
        step.is_user_coin_selection = true;
        step.feerate.value = "2".to_string();

        let client = Arc::new(Lianad::new(DaemonMock::new(Vec::new()).run()));
        let _ = step.update(
            client,
            &Cache::default(),
            Message::View(view::Message::CreateSpend(view::CreateSpendMessage::Clear)),
        );

        assert_eq!(step.coins_labels, labels);
        assert!(step.coins.iter().all(|(_, selected)| !selected));
        assert!(!step.is_user_coin_selection);
        assert!(step.feerate.value.is_empty());
    }

    #[tokio::test]
    async fn test_label_edit_does_not_redraft() {
        let coins = [dummy_coin(0, 700_000)];
        let wallet = Arc::new(Wallet::new(
            liana::descriptors::LianaDescriptor::from_str(DESC).unwrap(),
        ));
        let mut step = DefineSpend::new(Network::Bitcoin, wallet, &coins, 800_000, None, true);
        step.fee_mode = FeeMode::Manual;
        step.feerate.value = "2".to_string();
        for (field, value) in [
            ("address", "bc1qvrl2849aggm6qry9ea7xqp2kk39j8vaa8r3cwg"),
            ("amount", "0.0001"),
            ("label", "rent"),
        ] {
            step.recipients[0].update(
                Network::Bitcoin,
                view::CreateSpendMessage::RecipientEdited(0, field, value.to_string()),
            );
        }
        assert!(step.form_values_are_valid(true));
        step.fee_amount = Some(Amount::from_sat(300));

        // The mock daemon expects no request: a redraft would panic.
        let client = Arc::new(Lianad::new(DaemonMock::new(Vec::new()).run()));
        let _ = step.update(
            client,
            &Cache::default(),
            Message::View(view::Message::CreateSpend(
                view::CreateSpendMessage::RecipientEdited(0, "label", "rent 2026".to_string()),
            )),
        );

        assert_eq!(step.recipients[0].label.value, "rent 2026");
        assert_eq!(step.fee_amount, Some(Amount::from_sat(300)));
    }
}
