use super::{
    fetch_key_modal_signer_users,
    message::{HardwareWalletRequestId, Msg},
    refresh_key_modal_signers, signer_options_for_key_modal,
    views::{self, paths::TimelockUnit},
    State, View,
};
use crate::{
    backend::{Backend, Error, Notification},
    client::{ws_url, PROTOCOL_VERSION},
    state::views::modals::{ConflictModalState, ConflictType},
    state::views::registration::RegistrationModalStep,
};
use iced::Task;
use liana_connect::ws_business::{
    self, Key, KeyIdentity, PolicyTemplate, SecondaryPath, SpendingPath, Timelock, UserRole,
    Wallet, WalletStatus, BLOCKS_PER_DAY,
};
use liana_gui::{
    airgap::{
        device::{get_keys, Answer, Signer as AirgapSigner},
        error::Error as AirgapError,
    },
    app::state::airgap::{AirgapModal, AirgapOutcome, Message as AirgapMessage},
    device::Device,
};
use liana_i18n::t;
use liana_ui::widget::text_input;
use miniscript::{
    bitcoin::bip32::{DerivationPath, Fingerprint},
    descriptor::{DescriptorXKey, Wildcard},
    DescriptorPublicKey,
};
use tracing::{debug, error, trace};
use url::form_urlencoded::Serializer;
use uuid::Uuid;

fn navigate_back_target(current_view: View) -> Option<View> {
    match current_view {
        View::WalletSelect => Some(View::OrgSelect),
        View::TemplateEdit | View::Keys | View::Xpub | View::Registration => {
            Some(View::WalletSelect)
        }
        View::OrgSelect => Some(View::Login),
        View::Login | View::Loading => None,
    }
}

fn hardware_wallet_error_message(error: &str) -> String {
    let message = if error.contains("status: Unknown,") {
        t!("business-device-disconnected")
    } else {
        t!("warning-hardware-wallet-error")
    };
    t!("common-error-with-detail", message = message, error = error)
}

// Update routing logic
impl State {
    #[rustfmt::skip]
    pub fn update(&mut self, message: Msg) -> Task<Msg> {
        if !matches!(message, Msg::Update) {
            debug!("received message");
        } else {
            trace!("received message");
        }
        match message {
            // Login/Auth
            Msg::LoginUpdateEmail(email) => self.views.login.on_update_email(email),
            Msg::LoginUpdateCode(code) => self.on_login_update_code(code),
            Msg::LoginSendToken => self.on_login_send_token(),
            Msg::LoginResendToken => self.on_login_resend_token(),
            Msg::LoginSendAuthCode => self.on_login_send_auth_code(),

            // Account selection (cached token login)
            Msg::AccountSelectConnect(email) => return self.on_account_select_connect(email),
            Msg::AccountSelectDelete(email) => self.on_account_select_delete(email),
            Msg::AccountSelectNewEmail => return self.on_account_select_new_email(),
            Msg::EscapePressed => self.on_escape_pressed(),

            // Org management
            Msg::OrgSelected(id) => self.on_org_selected(id),
            Msg::OrgWalletSelected(id) => return self.on_org_wallet_selected(id),

            // Wallet selection
            Msg::WalletSelectUpdateSearchFilter(filter) => {
                self.views.wallet_select.search_filter = filter;
            }

            // Organization selection
            Msg::OrgSelectUpdateSearchFilter(filter) => {
                self.views.org_select.search_filter = filter;
            }

            // Keys management
            Msg::KeyCancelModal => self.views.keys.on_key_cancel_modal(),
            Msg::KeyUpdateAlias(value) => self.views.keys.on_key_update_alias(value),
            Msg::KeyUpdateDescr(value) => self.views.keys.on_key_update_descr(value),
            Msg::KeyUpdateEmail(value) => self.views.keys.on_key_update_email(value),
            Msg::KeySelectSigner(email) => self.on_key_select_signer(email),
            Msg::KeyUpdateToken(value) => self.views.keys.on_key_update_token(value, self.app.keys()),
            Msg::KeyUpdateType(key_type) => {
                self.views.keys.on_key_update_type(key_type);
                refresh_key_modal_signers(&self.app, &self.backend, &mut self.views.keys);
            }
            Msg::KeyAdd => self.on_key_add(),
            Msg::KeyEdit(key_id) => self.on_key_edit(key_id),
            Msg::KeyDelete(key_id) => self.on_key_delete(key_id),
            Msg::KeySave => self.on_key_save(),
            Msg::MarkKeysReady(ready) => self.on_mark_keys_ready(ready),

            // Template management
            Msg::TemplateCancelPathModal => self.views.paths.on_template_cancel_path_modal(),
            Msg::TemplateUpdateThreshold(v) => self.views.paths.on_template_update_threshold(v),
            Msg::TemplateUpdateTimelock(v) => self.views.paths.on_template_update_timelock(v),
            Msg::TemplateUpdateTimelockUnit(u) => self.views.paths.on_template_update_timelock_unit(u),
            Msg::TemplateToggleKeyInPath(id) => self.views.paths.on_template_toggle_key_in_path(id),
            Msg::TemplateAddKeyToPrimary(id) => self.on_template_add_key_to_primary(id),
            Msg::TemplateDelKeyFromPrimary(id) => self.on_template_del_key_from_primary(id),
            Msg::TemplateAddKeyToSecondary(i, id) => self.on_template_add_key_to_secondary(i, id),
            Msg::TemplateDelKeyFromSecondary(i, id) => self.on_template_del_key_from_secondary(i, id),
            Msg::TemplateAddSecondaryPath => self.on_template_add_secondary_path(),
            Msg::TemplateDeleteSecondaryPath(i) => self.on_template_delete_secondary_path(i),
            Msg::TemplateEditPath(primary, i) => self.on_template_edit_path(primary, i),
            Msg::TemplateNewPathModal => self.on_template_new_path_modal(),
            Msg::TemplateSavePath => self.on_template_save_path(),
            Msg::TemplateLock => self.on_template_lock(),
            Msg::TemplateUnlock => self.on_template_unlock(),
            Msg::TemplateValidate => self.on_template_validate(),
            Msg::TemplateHelpShowModal => self.on_template_help_show_modal(),
            Msg::TemplateHelpCloseModal => self.on_template_help_close_modal(),
            Msg::TemplateHelpEmailWs => self.on_template_help_email_ws(),

            // Navigation
            Msg::NavigateToHome => self.on_navigate_to_home(),
            Msg::NavigateToKeys => self.on_navigate_to_keys(),
            Msg::NavigateToOrgSelect => self.on_navigate_to_org_select(),
            Msg::NavigateToWalletSelect => self.on_navigate_to_wallet_select(),
            Msg::NavigateBack => return self.on_navigate_back(),
            Msg::BackToLogin => return self.on_back_to_login(),

            // Backend
            Msg::BackendNotif(notif) => return self.on_backend_notif(notif),
            Msg::BackendDisconnected => self.on_backend_disconnected(),

            // Hardware Wallets
            Msg::HardwareWallets(msg) => return self.on_hw_message(msg),

            // Xpub management
            Msg::XpubSelectKey(key_id) => self.on_xpub_select_key(key_id),
            Msg::XpubUpdateInput(input) => self.on_xpub_update_input(input),
            Msg::XpubSelectDevice(fingerprint) => return self.on_xpub_select_device(fingerprint),
            Msg::XpubDeviceBack => self.on_xpub_device_back(),
            Msg::XpubFetchFromDevice(fingerprint, account, request_id) => {
                return self.on_xpub_fetch_from_device(fingerprint, account, request_id)
            }
            Msg::XpubRetry => return self.on_xpub_retry(),
            Msg::XpubLoadFromFile => return self.on_xpub_load_from_file(),
            Msg::XpubFileLoaded(result) => self.on_xpub_file_loaded(result),
            Msg::XpubSelectPaste => self.on_xpub_select_paste(),
            Msg::XpubPaste => return self.on_xpub_paste(),
            Msg::XpubPasted(xpub) => self.on_xpub_pasted(xpub),
            Msg::XpubUpdateAccount(account) => return self.on_xpub_update_account(account),
            Msg::XpubSave => return self.on_xpub_save(),
            Msg::XpubClear => return self.on_xpub_clear(),
            Msg::XpubCancelModal => self.on_xpub_cancel_modal(),
            Msg::XpubToggleOptions => self.on_xpub_toggle_options(),
            Msg::XpubSelectScanAirgapped => return self.on_xpub_select_scan_airgapped(),
            Msg::XpubAirgap(action) => return self.on_xpub_airgap(action),

            // Registration
            Msg::RegistrationSelectDevice(fingerprint) => return self.on_registration_select_device(fingerprint),
            Msg::RegistrationResult(result) => return self.on_registration_result(result),
            Msg::RegistrationCancelModal => self.on_registration_cancel_modal(),
            Msg::RegistrationRetry => return self.on_registration_retry(),
            Msg::RegistrationConfirmYes => return self.on_registration_confirm_yes(),
            Msg::RegistrationConfirmNo => self.on_registration_confirm_no(),
            Msg::RegistrationSkip(fingerprint) => return self.on_registration_skip(fingerprint),
            Msg::RegistrationSkipAll => return self.on_registration_skip_all(),

            // Warnings
            Msg::WarningShowModal(title, message) => self.on_warning_show_modal(title, message),
            Msg::WarningCloseModal => self.on_warning_close_modal(),

            // Conflict resolution
            Msg::ConflictReload => return self.on_conflict_reload(),
            Msg::ConflictKeepLocal => self.on_conflict_keep_local(),
            Msg::ConflictDismiss => self.on_conflict_dismiss(),

            // Logout
            Msg::Disconnect => return self.on_logout(),

            // Handled by BusinessInstaller before routing into State.
            Msg::LanguageEdited(_) => {}

            // No-op: just triggers a view refresh
            Msg::Update => {}
        }
        Task::none()
    }

    #[rustfmt::skip]
    fn on_backend_notif(&mut self, response: Notification) -> Task<Msg> {
        match response {
            Notification::Connected => self.on_backend_connected(),
            Notification::Disconnected => self.on_backend_disconnected(),
            Notification::AuthCodeSent => return self.on_backend_auth_code_sent(),
            Notification::InvalidEmail => self.on_backend_invalid_email(),
            Notification::AuthCodeFail => self.on_backend_auth_code_fail(),
            Notification::LoginSuccess => self.on_backend_login_success(),
            Notification::LoginFail => self.on_backend_login_fail(),
            Notification::Error(error) => self.on_backend_error(error),
            Notification::Org(_) => { /* Cache already updated, no action needed */ }
            Notification::Wallet(wallet_id) => return self.on_backend_wallet(wallet_id),
            Notification::User(user_id) => {
                self.pending_user_fetches.remove(&user_id);
                // Check if this user matches the logged-in user's email
                // If so, set their global role
                let logged_in_email = self.views.login.email.form.value.to_lowercase();
                if let Some(user) = self.backend.get_user(user_id) {
                    if user.email.to_lowercase() == logged_in_email {
                        self.app.global_user_role = Some(user.role);
                    }
                }
                refresh_key_modal_signers(&self.app, &self.backend, &mut self.views.keys);
            }
            Notification::Update => { /* Update view */ }
        }
        Task::none()
    }
}

// Login/Auth
impl State {
    fn on_login_update_code(&mut self, code: String) {
        self.views.login.on_update_code(code);
        if self.views.login.code.can_send() {
            let code = self.views.login.code.form.value.clone();
            self.backend.auth_code(code);
            self.views.login.code.processing = true;
        }
    }
    fn on_login_send_token(&mut self) {
        let email = self.views.login.email.form.value.clone();
        tracing::debug!(
            "on_login_send_token: email={} valid={}",
            email,
            self.views.login.email.form.valid
        );
        if self.views.login.email.form.valid && !email.is_empty() {
            tracing::debug!("on_login_send_token: calling auth_request");
            self.views.login.email.processing = true;
            self.backend.auth_request(email);
        } else {
            tracing::debug!("on_login_send_token: skipped - invalid or empty");
        }
    }
    fn on_login_resend_token(&mut self) {
        // FIXME: should we "rate limit" here or only on server?
        self.on_login_send_token();
    }
    fn on_login_send_auth_code(&mut self) {
        // Trim the code value before sending to backend
        let code = self.views.login.code.form.value.trim().to_string();
        self.backend.auth_code(code);
    }
}

// Account selection (cached token login)
impl State {
    /// Connect with a cached account's token
    fn on_account_select_connect(&mut self, email: String) -> Task<Msg> {
        // Find token for this email
        let token = self
            .views
            .login
            .account_select
            .accounts
            .iter()
            .find(|a| a.email == email)
            .map(|a| a.tokens.access_token.clone());

        if let Some(token) = token {
            // Set processing state
            self.views.login.account_select.processing = true;
            self.views.login.account_select.selected_email = Some(email.clone());

            // Store email for later use (e.g., in exit_maybe)
            self.views.login.email.form.value = email;

            // Set token and connect
            self.backend.set_token(token);
            self.backend.connect_ws(
                ws_url(self.network),
                PROTOCOL_VERSION,
                self.notif_sender.clone(),
            );
        }

        Task::none()
    }

    /// User wants to login with a new email (start fresh auth flow)
    fn on_account_select_new_email(&mut self) -> Task<Msg> {
        self.views.login.current = views::LoginState::EmailEntry;
        self.views.login.email.form.value.clear();
        self.views.login.email.form.valid = false;
        self.views.login.email.form.warning = None;
        text_input::focus("login_email")
    }

    /// Delete a cached account (remove from UI and cache)
    fn on_account_select_delete(&mut self, email: String) {
        self.backend
            .clear_invalid_tokens(std::slice::from_ref(&email));
        self.views
            .login
            .account_select
            .accounts
            .retain(|a| a.email != email);
        if self.views.login.account_select.accounts.is_empty() {
            self.views.login.current = views::LoginState::EmailEntry;
        }
    }

    fn on_escape_pressed(&mut self) {
        if self.network != miniscript::bitcoin::Network::Bitcoin {
            return;
        }
        if self.current_view != View::Login {
            return;
        }

        self.app.escape_pressed_count = self.app.escape_pressed_count.saturating_add(1);
        if self.app.escape_pressed_count < 3 {
            return;
        }

        self.network = miniscript::bitcoin::Network::Signet;
        self.backend.set_network(self.network, self.datadir.clone());

        let (valid_accounts, to_remove) = self.backend.validate_all_cached_tokens();
        self.backend.clear_invalid_tokens(&to_remove);
        self.views.login = views::login::Login::with_cached_accounts(valid_accounts);
    }
}

// Org management
impl State {
    fn on_org_selected(&mut self, id: Uuid) {
        if self.backend.get_org(id).is_some() {
            self.app.selected_org = Some(id);
            self.current_view = View::WalletSelect;
        }
    }
    fn on_org_wallet_selected(&mut self, wallet_id: Uuid) -> Task<Msg> {
        // Extract user_id first to avoid borrow conflict with mutex guard
        let user_id = *self.backend.user_id.lock().expect("poisoned");
        let user = match user_id {
            Some(id) => self.backend.get_user(id),
            None => {
                tracing::error!(
                    "BUG: State::on_org_wallet_selected() selected but user_id unknown."
                );
                self.on_warning_show_modal(
                    t!("common-error"),
                    t!("business-user-session-not-found"),
                );
                return Task::none();
            }
        };
        // Get wallet and check access before loading
        let user_email = self.views.login.email.form.value.clone();
        let (wallet_status, user_role) = {
            if let (Some(wallet), Some(user)) = (self.backend.get_wallet(wallet_id), user) {
                let role = user.role(&wallet);
                (Some(wallet.effective_status(&user_email)), role)
            } else {
                (None, None)
            }
        };

        // Log error if user has no role in this wallet
        if user_role.is_none() {
            tracing::error!(
                "User has no role in wallet {}. Access may be restricted.",
                wallet_id
            );
            self.on_warning_show_modal(
                t!("business-access-error"),
                t!("business-wallet-access-denied"),
            );
            return Task::none();
        }

        // Store user role for the selected wallet
        self.app.current_user_role = user_role;

        // Load wallet template into AppState
        self.app.selected_wallet = Some(wallet_id);
        if let Some(wallet) = self.backend.get_wallet(wallet_id) {
            let wallet_template = wallet.template.clone().unwrap_or(PolicyTemplate::new());
            self.app.current_wallet_template = Some(wallet_template.clone());
            self.app.apply_server_template(wallet_template);
        }

        // Check if wallet is in registration
        if let Some(wallet) = self.backend.get_wallet(wallet_id) {
            if wallet.effective_status(&user_email) == WalletStatus::Registration {
                // Registration -> Device Registration view
                self.current_view = View::Registration;

                // Start hardware wallet listening
                self.start_hw();

                // Populate registration state from wallet data
                self.views
                    .registration
                    .load_wallet(wallet.descriptor.clone(), wallet.user_devices(&user_email));
                return Task::none();
            }
        }

        // Route based on wallet status
        match wallet_status {
            Some(WalletStatus::Registration) => {
                // Registration handled above with early return
                unreachable!();
            }
            Some(WalletStatus::Validated) => {
                // Validated -> Add Key Information (xpub entry)
                self.current_view = View::Xpub;
            }
            Some(WalletStatus::Finalized) => {
                // Final -> Signal exit to Wallet GUI
                // Show loading view before exiting
                self.current_view = View::Loading;
                self.app.exit = true;
                return Task::done(Msg::Update);
            }
            Some(WalletStatus::Created)
            | Some(WalletStatus::Drafted)
            | Some(WalletStatus::Locked) => {
                // Draft/Locked + (WS Admin|Wallet Manager) -> Edit Template
                self.current_view = View::TemplateEdit;
            }
            None => {
                // Fallback -> Edit Template
                self.current_view = View::TemplateEdit;
            }
        }
        Task::none()
    }
}

// Key management
impl State {
    fn on_key_add(&mut self) {
        // Open modal for creating a new key
        let key_id = self.app.next_key_id();
        self.pending_user_fetches.clear();
        fetch_key_modal_signer_users(&self.app, &mut self.backend, &mut self.pending_user_fetches);
        let signer_options = signer_options_for_key_modal(
            &self.app,
            &self.backend,
            None,
            ws_business::KeyType::Internal,
        );
        self.views.keys.edit_key_modal = Some(views::EditKeyModalState::new(
            key_id,
            String::new(),
            String::new(),
            ws_business::KeyType::Internal,
            true,
            String::new(),
            String::new(),
            None,
            signer_options,
        ));
    }

    fn on_key_edit(&mut self, key_id: u8) {
        if let Some(key) = self.app.keys().get(&key_id).cloned() {
            let (email, token, provider) = match &key.identity {
                KeyIdentity::Email(e) => (e.clone(), String::new(), None),
                KeyIdentity::TokenWithProvider { token: t, provider } => {
                    (String::new(), t.clone(), provider.clone())
                }
                KeyIdentity::Token(t) => (String::new(), t.clone(), None),
                KeyIdentity::Other(o) => (o.clone(), String::new(), None),
            };
            self.pending_user_fetches.clear();
            fetch_key_modal_signer_users(
                &self.app,
                &mut self.backend,
                &mut self.pending_user_fetches,
            );
            let signer_options =
                signer_options_for_key_modal(&self.app, &self.backend, Some(key_id), key.key_type);
            self.views.keys.edit_key_modal = Some(views::EditKeyModalState::new(
                key_id,
                key.alias.clone(),
                key.description.clone(),
                key.key_type,
                false,
                email,
                token,
                provider,
                signer_options,
            ));
        }
    }

    fn on_key_select_signer(&mut self, email: String) {
        let previous_alias_blank = self
            .views
            .keys
            .edit_key_modal
            .as_ref()
            .is_some_and(|modal| modal.alias.trim().is_empty());
        self.views.keys.on_key_update_email(email.clone());

        if !previous_alias_blank {
            return;
        }

        let Some(org_id) = self.app.selected_org else {
            return;
        };
        let Some(org) = self.backend.get_org(org_id) else {
            return;
        };
        let lower_email = email.to_lowercase();
        for user_id in org.users {
            let Some(user) = self.backend.get_user(user_id) else {
                continue;
            };
            if user.email.to_lowercase() == lower_email {
                self.views.keys.on_key_update_alias(user.name);
                break;
            }
        }
    }

    fn on_key_delete(&mut self, key_id: u8) {
        // Close modal if it was open for this key (UI state only).
        if let Some(modal_state) = &self.views.keys.edit_key_modal {
            if modal_state.key_id == key_id {
                self.views.keys.edit_key_modal = None;
            }
        }

        // Build the deletion on a clone (server owns the template) and send it; the server's wallet
        // update applies it back to AppState.
        if matches!(
            self.app.current_user_role,
            Some(UserRole::WizardSardineAdmin) | Some(UserRole::WalletManager)
        ) {
            let mut template = self.app.template();
            template.keys.remove(&key_id);
            template.primary_path.key_ids.retain(|&id| id != key_id);
            for secondary in &mut template.secondary_paths {
                secondary.path.key_ids.retain(|&id| id != key_id);
            }
            if let Some(wallet) = self.build_wallet(WalletStatus::Drafted, template) {
                self.backend.edit_wallet(wallet);
            }
        }
    }

    fn on_key_save(&mut self) {
        if let Some(modal_state) = &self.views.keys.edit_key_modal {
            let identity = if matches!(
                modal_state.key_type,
                ws_business::KeyType::Cosigner | ws_business::KeyType::SafetyNet
            ) {
                KeyIdentity::TokenWithProvider {
                    token: modal_state.token.clone(),
                    provider: modal_state.provider.clone(),
                }
            } else {
                KeyIdentity::Email(modal_state.email.clone())
            };

            // Build key from modal without updating local state
            let mut keys = self.app.keys().clone();
            if modal_state.is_new {
                let key = Key {
                    id: modal_state.key_id,
                    alias: modal_state.alias.clone(),
                    description: modal_state.description.clone(),
                    identity,
                    key_type: modal_state.key_type,
                    xpub: None,
                    xpub_source: None,
                    xpub_device_kind: None,
                    xpub_device_version: None,
                    xpub_file_name: None,
                    last_edited: None,
                    last_editor: None,
                };
                keys.insert(modal_state.key_id, key);
            } else if let Some(key) = keys.get_mut(&modal_state.key_id) {
                key.alias = modal_state.alias.clone();
                key.description = modal_state.description.clone();
                key.identity = identity;
                key.key_type = modal_state.key_type;
            }

            self.views.keys.edit_key_modal = None;

            // Send to backend; local state will be updated when the backend responds
            if matches!(
                self.app.current_user_role,
                Some(UserRole::WizardSardineAdmin) | Some(UserRole::WalletManager)
            ) {
                let template = PolicyTemplate {
                    keys,
                    ..self.app.template()
                };
                if let Some(wallet) = self.build_wallet(WalletStatus::Drafted, template) {
                    self.backend.edit_wallet(wallet);
                }
            }
        }
    }

    fn on_mark_keys_ready(&mut self, ready: bool) {
        if !matches!(self.app.current_user_role, Some(UserRole::WalletManager)) {
            return;
        }

        // keys_ready is server-owned: never set it locally. Push the toggle through edit_wallet and
        // let the server's wallet update apply the new value.
        let status = self
            .app
            .selected_wallet
            .and_then(|id| self.backend.get_wallet(id))
            .map(|w| w.status);
        if let Some(status) = status {
            let template = PolicyTemplate {
                keys_ready: ready,
                ..self.app.template()
            };
            if let Some(wallet) = self.build_wallet(status, template) {
                self.backend.edit_wallet(wallet);
            }
        }
    }
}

// Template management
impl State {
    /// Snapshot the current AppState template fields. Edits clone this and tweak the copy so
    /// `self.app` is never mutated on a user action: the server owns those fields and applies them
    /// back through `on_backend_wallet`.
    /// Apply an edit to a clone of the current template and push it to the backend (WS Admin only).
    /// Never mutates `self.app`: the server echo lands the change through `apply_server_template`.
    fn edit_template(&mut self, edit: impl FnOnce(&mut PolicyTemplate)) {
        if !matches!(
            self.app.current_user_role,
            Some(UserRole::WizardSardineAdmin)
        ) {
            return;
        }
        let mut template = self.app.template();
        edit(&mut template);
        if let Some(wallet) = self.build_wallet(WalletStatus::Drafted, template) {
            self.backend.edit_wallet(wallet);
        }
    }

    /// Build a Wallet for the selected wallet with the given status and template.
    /// Returns None if the wallet cannot be found.
    fn build_wallet(&self, status: WalletStatus, template: PolicyTemplate) -> Option<Wallet> {
        let wallet = self.backend.get_wallet(self.app.selected_wallet?)?;
        Some(Wallet {
            id: wallet.id,
            alias: wallet.alias.clone(),
            org: wallet.org,
            owner: wallet.owner,
            status,
            template: Some(template),
            last_edited: None,
            last_editor: None,
            descriptor: wallet.descriptor.clone(),
            devices: wallet.devices.clone(),
        })
    }

    /// Build a Wallet from the current AppState with the specified status.
    fn build_wallet_from_app_state(&self, status: WalletStatus) -> Option<Wallet> {
        self.build_wallet(status, self.app.template())
    }
    fn on_template_add_key_to_primary(&mut self, key_id: u8) {
        self.edit_template(|t| {
            if !t.primary_path.contains_key(key_id) {
                t.primary_path.key_ids.push(key_id);
            }
        });
    }

    fn on_template_del_key_from_primary(&mut self, key_id: u8) {
        self.edit_template(|t| {
            t.primary_path.key_ids.retain(|&id| id != key_id);
            let m = t.primary_path.key_ids.len();
            if t.primary_path.threshold_n as usize > m && m > 0 {
                t.primary_path.threshold_n = m as u8;
            }
        });
    }

    fn on_template_add_key_to_secondary(&mut self, path_index: usize, key_id: u8) {
        self.edit_template(|t| {
            if let Some(secondary) = t.secondary_paths.get_mut(path_index) {
                if !secondary.path.contains_key(key_id) {
                    secondary.path.key_ids.push(key_id);
                }
            }
        });
    }

    fn on_template_del_key_from_secondary(&mut self, path_index: usize, key_id: u8) {
        self.edit_template(|t| {
            if let Some(secondary) = t.secondary_paths.get_mut(path_index) {
                secondary.path.key_ids.retain(|&id| id != key_id);
                let m = secondary.path.key_ids.len();
                if secondary.path.threshold_n as usize > m && m > 0 {
                    secondary.path.threshold_n = m as u8;
                }
            }
        });
    }

    fn on_template_add_secondary_path(&mut self) {
        // threshold_n defaults to 1, timelock defaults to 0 blocks (set later via the edit modal).
        self.edit_template(|t| {
            t.secondary_paths.push(SecondaryPath {
                path: SpendingPath::new(false, 1, Vec::new()),
                timelock: Timelock::new(0),
            });
            t.secondary_paths
                .sort_by(|a, b| a.timelock.blocks.cmp(&b.timelock.blocks));
        });
    }

    fn on_template_delete_secondary_path(&mut self, path_index: usize) {
        self.edit_template(|t| {
            if path_index < t.secondary_paths.len() {
                t.secondary_paths.remove(path_index);
            }
        });
    }

    fn on_template_edit_path(&mut self, is_primary: bool, path_index: Option<usize>) {
        if is_primary {
            self.views.paths.edit_path_modal = Some(views::EditPathModalState {
                is_primary: true,
                path_index: None,
                selected_key_ids: self.app.primary_path().key_ids.clone(),
                threshold: self.app.primary_path().threshold_n.to_string(),
                timelock_value: None,
                timelock_unit: TimelockUnit::default(),
            });
        } else if let Some(index) = path_index {
            if let Some(secondary) = self.app.secondary_paths().get(index) {
                // Determine the best unit for display (largest unit that divides evenly)
                let blocks = secondary.timelock.blocks;
                let (unit, value) = if blocks >= TimelockUnit::Months.blocks_per_unit()
                    && blocks % TimelockUnit::Months.blocks_per_unit() == 0
                {
                    (
                        TimelockUnit::Months,
                        TimelockUnit::Months.from_blocks(blocks),
                    )
                } else if blocks >= TimelockUnit::Days.blocks_per_unit()
                    && blocks % TimelockUnit::Days.blocks_per_unit() == 0
                {
                    (TimelockUnit::Days, TimelockUnit::Days.from_blocks(blocks))
                } else if blocks >= TimelockUnit::Hours.blocks_per_unit()
                    && blocks % TimelockUnit::Hours.blocks_per_unit() == 0
                {
                    (TimelockUnit::Hours, TimelockUnit::Hours.from_blocks(blocks))
                } else {
                    (TimelockUnit::Blocks, blocks)
                };

                self.views.paths.edit_path_modal = Some(views::EditPathModalState {
                    is_primary: false,
                    path_index: Some(index),
                    selected_key_ids: secondary.path.key_ids.clone(),
                    threshold: secondary.path.threshold_n.to_string(),
                    timelock_value: Some(value.to_string()),
                    timelock_unit: unit,
                });
            }
        }
    }

    fn on_template_new_path_modal(&mut self) {
        // Open modal for creating a new recovery path (all keys deselected)
        self.views.paths.edit_path_modal = Some(views::EditPathModalState {
            is_primary: false,
            path_index: None, // None indicates a new path
            selected_key_ids: Vec::new(),
            threshold: String::new(),
            timelock_value: Some(String::new()),
            timelock_unit: TimelockUnit::Days,
        });
    }

    fn on_template_save_path(&mut self) {
        // Snapshot the modal inputs so the rest can work off a template clone (no `self.app` writes).
        let Some(modal_state) = &self.views.paths.edit_path_modal else {
            return;
        };
        let is_primary = modal_state.is_primary;
        let path_index = modal_state.path_index;
        let selected_keys = modal_state.selected_key_ids.clone();
        let threshold = modal_state.threshold.clone();
        let timelock_value = modal_state.timelock_value.clone();
        let timelock_unit = modal_state.timelock_unit;

        let selected_count = selected_keys.len();
        // Resolve the threshold, defaulting to "all selected keys required" when blank/invalid.
        let resolved_threshold = |parsed: Result<u8, _>| -> Option<u8> {
            match parsed {
                Ok(n) if n > 0 && (n as usize) <= selected_count && selected_count > 0 => Some(n),
                _ if selected_count > 0 => Some(selected_count as u8),
                _ => None,
            }
        };

        let mut template = self.app.template();

        if is_primary {
            template.primary_path.key_ids = selected_keys;
            if let Some(n) = resolved_threshold(threshold.parse::<u8>()) {
                template.primary_path.threshold_n = n;
            }
        } else if let Some(path_index) = path_index {
            // Editing an existing secondary path.
            if let Some(secondary) = template.secondary_paths.get_mut(path_index) {
                secondary.path.key_ids = selected_keys;
                if let Some(n) = resolved_threshold(threshold.parse::<u8>()) {
                    secondary.path.threshold_n = n;
                }
                if let Some(value_str) = &timelock_value {
                    if let Ok(value) = value_str.parse::<u64>() {
                        secondary.timelock.blocks = timelock_unit.to_blocks_capped(value);
                    }
                }
            }
            template
                .secondary_paths
                .sort_by(|a, b| a.timelock.blocks.cmp(&b.timelock.blocks));
        } else {
            // Creating a new secondary path.
            let threshold_n = resolved_threshold(threshold.parse::<u8>()).unwrap_or(1);
            let blocks = timelock_value
                .as_deref()
                .and_then(|s| s.parse::<u64>().ok())
                .map(|value| timelock_unit.to_blocks_capped(value))
                .unwrap_or(BLOCKS_PER_DAY);
            template.secondary_paths.push(SecondaryPath {
                path: ws_business::SpendingPath::new(false, threshold_n, selected_keys),
                timelock: ws_business::Timelock::new(blocks),
            });
            template
                .secondary_paths
                .sort_by(|a, b| a.timelock.blocks.cmp(&b.timelock.blocks));
        }

        self.views.paths.edit_path_modal = None;

        // Auto-save for WS Admin only: push changes to server with status = Drafted.
        if matches!(
            self.app.current_user_role,
            Some(UserRole::WizardSardineAdmin)
        ) {
            if let Some(wallet) = self.build_wallet(WalletStatus::Drafted, template) {
                self.backend.edit_wallet(wallet);
            }
        }
    }

    fn on_template_lock(&mut self) {
        // Only WS Admin can lock
        if !matches!(
            self.app.current_user_role,
            Some(UserRole::WizardSardineAdmin)
        ) {
            return;
        }

        if self.is_template_valid() {
            // Push template to server with status = Locked
            if let Some(wallet) = self.build_wallet_from_app_state(WalletStatus::Locked) {
                self.backend.edit_wallet(wallet);
            }
        }
    }

    fn on_template_unlock(&mut self) {
        // Only WS Admin can unlock
        if !matches!(
            self.app.current_user_role,
            Some(UserRole::WizardSardineAdmin)
        ) {
            return;
        }

        // Push template to server with status = Drafted (unlocking)
        if let Some(wallet) = self.build_wallet_from_app_state(WalletStatus::Drafted) {
            self.backend.edit_wallet(wallet);
        }
    }

    fn on_template_validate(&mut self) {
        // Only Wallet Manager can validate
        if !matches!(self.app.current_user_role, Some(UserRole::WalletManager)) {
            return;
        }

        // Wallet Manager can only validate Locked wallets
        let wallet_status = self
            .app
            .selected_wallet
            .and_then(|id| self.backend.get_wallet(id))
            .map(|w| w.status);

        if !matches!(wallet_status, Some(WalletStatus::Locked)) {
            return;
        }

        // Push template to server with status = Validated
        if let Some(wallet) = self.build_wallet_from_app_state(WalletStatus::Validated) {
            self.backend.edit_wallet(wallet);
        }
    }

    fn on_template_help_show_modal(&mut self) {
        let wallet_name = self
            .selected_wallet()
            .map(|wallet| wallet.alias)
            .unwrap_or_else(|| "this wallet".to_string());
        self.views.modals.template_help = Some(
            crate::state::views::modals::TemplateHelpModalState::new(wallet_name),
        );
    }

    fn on_template_help_close_modal(&mut self) {
        self.views.modals.template_help = None;
    }

    fn on_template_help_email_ws(&mut self) {
        let wallet_name = self
            .views
            .modals
            .template_help
            .as_ref()
            .map(|modal| modal.wallet_name.as_str())
            .unwrap_or("this wallet");
        let subject = format!("Changes needed before I can approve \"{wallet_name}\"");
        let body = format!(
            "Hi,\n\nI reviewed the template for {wallet_name} and can't approve it as-is. Could you adjust:\n\n<your requirements>\n\nThanks."
        );
        let query = Serializer::new(String::new())
            .append_pair("subject", &subject)
            .append_pair("body", &body)
            .finish();
        let url = format!("mailto:hello@lianawallet.com?{query}");

        if let Err(error) = open::that_detached(&url) {
            error!("Error opening '{}': {}", url, error);
            self.on_warning_show_modal(
                t!("business-email-app-open-failed"),
                t!("business-email-app-open-failed-message"),
            );
        }
    }
}

// Warnings
impl State {
    fn on_warning_show_modal<T: Into<String>, M: Into<String>>(&mut self, title: T, message: M) {
        let title: String = title.into();
        let message: String = message.into();
        self.views.modals.warning = Some(crate::state::views::modals::WarningModalState::new(
            title, message,
        ));
    }

    fn on_warning_close_modal(&mut self) {
        self.views.modals.warning = None;
    }
}

// Navigation
impl State {
    fn on_navigate_to_home(&mut self) {
        self.current_view = View::TemplateEdit;
    }

    fn on_navigate_to_keys(&mut self) {
        self.current_view = View::Keys;
    }

    fn on_navigate_to_org_select(&mut self) {
        if self.views.login.current == views::LoginState::Authenticated {
            self.current_view = View::OrgSelect;
        }
    }

    fn on_navigate_to_wallet_select(&mut self) {
        if self.app.selected_org.is_some() {
            // Stop HW listening if leaving Registration view
            if self.current_view == View::Registration {
                self.stop_hw();
            }
            self.current_view = View::WalletSelect;
        }
    }

    fn on_navigate_back(&mut self) -> Task<Msg> {
        match self.current_view {
            View::OrgSelect => {
                self.current_view = View::Login;
                // Focus email input when returning to login
                text_input::focus("login_email")
            }
            View::Login => match self.views.login.current {
                views::LoginState::CodeEntry => {
                    self.views.login.email.processing = false;
                    self.views.login.current = views::LoginState::EmailEntry;
                    // Focus email input when going back from code entry
                    text_input::focus("login_email")
                }
                // From the email step, go back to the account list when there is one.
                views::LoginState::EmailEntry
                    if !self.views.login.account_select.accounts.is_empty() =>
                {
                    self.views.login.current = views::LoginState::AccountSelect;
                    Task::none()
                }
                _ => Task::none(),
            },
            View::Registration => {
                self.stop_hw();
                self.current_view =
                    navigate_back_target(self.current_view).expect("registration back target");
                Task::none()
            }
            View::Loading => {
                // Cannot navigate back from loading state
                Task::none()
            }
            current_view => {
                if let Some(previous_view) = navigate_back_target(current_view) {
                    self.current_view = previous_view;
                }
                Task::none()
            }
        }
    }
}

// Backend updates
impl State {
    fn on_backend_connected(&mut self) {
        // Check if this connection came from cached token login (AccountSelect flow)
        if self.views.login.account_select.processing {
            // Success! Transition to authenticated state
            self.views.login.current = views::LoginState::Authenticated;
            self.views.login.account_select.processing = false;
            self.views.login.account_select.selected_email = None;
            self.current_view = View::OrgSelect;
        }

        // Start background token refresh thread
        self.backend.start_token_refresh_thread();
    }

    fn on_backend_auth_code_sent(&mut self) -> Task<Msg> {
        tracing::debug!("on_backend_auth_code_sent: transitioning to CodeEntry");
        self.views.login.current = views::LoginState::CodeEntry;
        // Clear any previous errors
        self.views.login.code.form.warning = None;
        self.views.login.code.form.valid = true;
        // Reset code field
        self.views.login.code.form = liana_ui::component::form::Value {
            value: String::new(),
            warning: None,
            valid: true,
        };
        self.views.login.email.processing = false;
        // Focus the code input field
        text_input::focus("login_code")
    }

    fn on_backend_invalid_email(&mut self) {
        self.views.login.email.form.valid = false;
        self.views.login.email.form.warning = Some(t!("settings-email-invalid"));
        self.views.login.email.processing = false;
    }

    fn on_backend_auth_code_fail(&mut self) {
        self.views.login.email.form.valid = false;
        self.views.login.email.form.warning = Some(t!("business-auth-code-request-failed"));
        self.views.login.email.processing = false;
    }

    fn on_backend_login_success(&mut self) {
        self.views.login.current = views::LoginState::Authenticated;
        self.views.login.code.form.value = String::new();
        self.current_view = View::OrgSelect;
        self.views.login.code.processing = false;

        // Token was already set by auth_code() after successful verify

        // Mark that we're intentionally reconnecting (old channel will close)
        self.app.reconnecting = true;

        // Connect WebSocket immediately after login success
        // This will establish the connection now that we have a token
        // (token refresh thread is started in on_backend_connected)
        self.backend.connect_ws(
            ws_url(self.network),
            PROTOCOL_VERSION,
            self.notif_sender.clone(),
        );
    }

    fn on_backend_login_fail(&mut self) {
        self.views.login.code.form.valid = false;
        self.views.login.code.form.warning = Some(t!("business-login-failed"));
        self.views.login.code.processing = false;
    }

    fn on_backend_error(&mut self, error: Error) {
        error!("on_backend_error: received error={:?}", error);

        // Check if error occurred during cached token connection
        if self.views.login.account_select.processing {
            self.handle_cached_token_connection_failure();
            return;
        }

        // Reset login processing flags so user can retry
        // This handles errors that bypass the specific InvalidEmail/AuthCodeFail handlers
        if self.views.login.email.processing {
            self.views.login.email.processing = false;
        }
        if self.views.login.code.processing {
            self.views.login.code.processing = false;
        }

        if error.show_warning() {
            self.on_warning_show_modal(t!("business-backend-error"), error.to_string());
        }
    }

    fn on_backend_disconnected(&mut self) {
        // Check if disconnect occurred during cached token connection
        if self.views.login.account_select.processing {
            self.handle_cached_token_connection_failure();
            return;
        }

        // // If we're intentionally reconnecting, don't show error
        // if self.app.reconnecting {
        //     self.app.reconnecting = false;
        //     return;
        // }

        // Show error modal - don't retry connection
        self.on_warning_show_modal(
            t!("business-connection-error"),
            t!("business-lost-connection-restart"),
        );
    }

    /// Handle failure when connecting with a cached token
    fn handle_cached_token_connection_failure(&mut self) {
        let failed_email = self
            .views
            .login
            .account_select
            .selected_email
            .take()
            .unwrap_or_default();

        // Reset processing state
        self.views.login.account_select.processing = false;

        // Clear the failed token from cache
        if !failed_email.is_empty() {
            self.backend
                .clear_invalid_tokens(std::slice::from_ref(&failed_email));
        }

        // Remove the failed account from the current list
        self.views
            .login
            .account_select
            .accounts
            .retain(|a| a.email != failed_email);

        // Show warning modal
        self.on_warning_show_modal(
            t!("common-connection-failed"),
            t!("business-account-connection-failed", email = failed_email),
        );

        // Decide next state based on remaining accounts
        if self.views.login.account_select.accounts.is_empty() {
            // No valid tokens left, go to EmailEntry
            self.views.login.current = views::LoginState::EmailEntry;
        } else {
            // Still have valid accounts, stay on AccountSelect
            self.views.login.current = views::LoginState::AccountSelect;
        }
    }

    fn on_logout(&mut self) -> Task<Msg> {
        self.backend.logout();

        // Re-read connect.json so the login view reflects the cache as it
        // is now, not the snapshot taken at app startup.
        let (valid_accounts, to_remove) = self.backend.validate_all_cached_tokens();
        self.backend.clear_invalid_tokens(&to_remove);
        self.views.login = views::login::Login::with_cached_accounts(valid_accounts);

        // Reset application-level selections.
        self.app.selected_org = None;
        self.app.selected_wallet = None;
        self.app.current_wallet_template = None;
        self.app.global_user_role = None;
        self.app.reconnecting = false;
        self.app.exit = false;

        self.current_view = View::Login;

        if self.views.login.current == views::LoginState::EmailEntry {
            text_input::focus("login_email")
        } else {
            Task::none()
        }
    }

    /// Handle "Back to login" button click after connection error
    fn on_back_to_login(&mut self) -> Task<Msg> {
        // Clear the connection error banner
        self.connection_error = None;

        // Get and clear the failed email
        let failed_email = self
            .views
            .login
            .account_select
            .selected_email
            .take()
            .unwrap_or_default();

        // Clear the failed token from cache
        if !failed_email.is_empty() {
            self.backend
                .clear_invalid_tokens(std::slice::from_ref(&failed_email));
        }

        // Remove the failed account from the current list
        self.views
            .login
            .account_select
            .accounts
            .retain(|a| a.email != failed_email);

        // Decide next login state based on remaining accounts
        if self.views.login.account_select.accounts.is_empty() {
            self.views.login.current = views::LoginState::EmailEntry;
        } else {
            self.views.login.current = views::LoginState::AccountSelect;
        }

        // Navigate to login view
        self.current_view = View::Login;

        // Focus email input if going to EmailEntry
        if self.views.login.current == views::LoginState::EmailEntry {
            text_input::focus("login_email")
        } else {
            Task::none()
        }
    }
}

// Wallet notifications and conflict resolution
impl State {
    /// Handle wallet notification - check for modal conflicts and refresh state
    fn on_backend_wallet(&mut self, wallet_id: Uuid) -> Task<Msg> {
        debug!(
            "on_backend_wallet: received wallet update for wallet_id={}",
            wallet_id
        );

        // Get the updated wallet from cache first (needed to check org)
        let Some(wallet) = self.backend.get_wallet(wallet_id) else {
            debug!("on_backend_wallet: wallet not found in cache");
            return Task::none();
        };

        // Check if wallet belongs to selected org
        let is_selected_org = self.app.selected_org == Some(wallet.org);

        // If not the selected wallet, only log and return
        // The cache is already updated by handle_wallet(), and iced will
        // re-render the wallet list view automatically
        if self.app.selected_wallet != Some(wallet_id) {
            if is_selected_org {
                debug!("on_backend_wallet: wallet in selected org but not selected, cache updated");
            } else {
                debug!(
                    "on_backend_wallet: ignoring - wallet not in selected org (wallet_org={}, selected_org={:?})",
                    wallet.org,
                    self.app.selected_org
                );
            }
            return Task::none();
        }

        debug!(
            "on_backend_wallet: wallet '{}' status={:?}, current_view={:?}",
            wallet.alias, wallet.status, self.current_view
        );

        // Check for conflicts with open modals before updating state
        self.check_modal_conflicts(&wallet, wallet_id);

        // If no conflict modal was shown, refresh local state
        if self.views.modals.conflict.is_none() {
            self.load_wallet_into_app_state(&wallet);
        }

        // Redirect views on WalletStatus change
        let user_id = *self.backend.user_id.lock().expect("poisoned");
        let current_user = user_id.and_then(|id| self.backend.get_user(id));
        if let Some(user) = current_user {
            if let Some(role) = user.role(&wallet) {
                let email = &self.views.login.email.form.value;
                let status = wallet.effective_status(email);
                match role {
                    UserRole::WalletManager => match (self.current_view, status) {
                        (View::Keys, WalletStatus::Locked) => {
                            debug!("on_backend_wallet: wallet locked while on Keys view, redirecting to wallet edit");
                            self.current_view = View::TemplateEdit;
                            return Task::none();
                        }
                        (View::TemplateEdit, WalletStatus::Validated) => {
                            debug!("on_backend_wallet: wallet validated, redirecting to Xpub view");
                            self.current_view = View::Xpub;
                            return Task::none();
                        }
                        _ => {}
                    },
                    UserRole::WizardSardineAdmin => {
                        if let (View::TemplateEdit, WalletStatus::Validated) =
                            (self.current_view, status)
                        {
                            debug!(
                                "on_backend_wallet: wallet validated, redirecting to wallet list"
                            );
                            self.current_view = View::WalletSelect;
                            self.app.selected_wallet = None;
                        }
                    }
                    _ => {}
                }
            }
        }

        // Update registration state if on Registration view
        if self.current_view == View::Registration {
            let email = &self.views.login.email.form.value;
            let wallet_status = wallet.effective_status(email);
            debug!("on_backend_wallet: on Registration view, checking status");
            if wallet_status == WalletStatus::Registration {
                let devices = wallet.user_devices(email);
                let descriptor_len = wallet.descriptor.as_ref().map(|d| d.len()).unwrap_or(0);
                debug!(
                    "on_backend_wallet: Registration with {} devices, descriptor_len={}",
                    devices.len(),
                    descriptor_len
                );
                self.views
                    .registration
                    .sync_wallet(wallet.descriptor.clone(), devices);
                debug!(
                    "on_backend_wallet: user_devices: {:?}",
                    self.views.registration.user_devices
                );
            } else if wallet_status == WalletStatus::Finalized {
                debug!("on_backend_wallet: wallet is Finalized, signaling exit to open wallet");

                // Close registration modal if open and stop HW listening
                if self.views.registration.modal.is_some() {
                    self.views.registration.close_modal();
                }
                self.stop_hw();

                // Signal exit to open the main wallet application
                // Show loading view before exiting
                self.current_view = View::Loading;
                self.app.exit = true;
                return Task::done(Msg::Update);
            } else {
                debug!(
                    "on_backend_wallet: wallet not in Registration status: {:?}",
                    wallet.status
                );
            }
        }

        // Handle Xpub view status changes when wallet becomes Finalized
        if self.current_view == View::Xpub {
            let email = &self.views.login.email.form.value;
            let wallet_status = wallet.effective_status(email);
            debug!(
                "on_backend_wallet: on Xpub view, effective status: {:?}",
                wallet_status
            );

            match wallet_status {
                WalletStatus::Registration => {
                    debug!(
                        "on_backend_wallet: wallet moved to Registration, transitioning from Xpub"
                    );

                    // Set up registration state (mirrors on_org_wallet_selected pattern)
                    self.views
                        .registration
                        .load_wallet(wallet.descriptor.clone(), wallet.user_devices(email));

                    // Close xpub modal if open
                    if self.views.xpub.modal.is_some() {
                        self.close_xpub_modal();
                    }

                    // Start hardware wallet listening for registration
                    self.start_hw();

                    // Navigate to Registration view
                    self.current_view = View::Registration;
                    return Task::none();
                }
                WalletStatus::Finalized => {
                    debug!("on_backend_wallet: wallet is Finalized, signaling exit to open wallet");

                    // Close xpub modal if open and stop HW listening
                    if self.views.xpub.modal.is_some() {
                        self.close_xpub_modal();
                        self.stop_hw();
                    }

                    // Signal exit to open the main wallet application
                    // Show loading view before exiting
                    self.current_view = View::Loading;
                    self.app.exit = true;
                    return Task::done(Msg::Update);
                }
                _ => {
                    // Other statuses - stay on Xpub view
                }
            }
        }

        // Close xpub modal if open (edit was successful and wallet updated)
        // The modal should be closed after successful save/clear operations
        if self.views.xpub.modal.is_some() {
            self.close_xpub_modal();
            self.stop_hw();
        }

        Task::none()
    }

    /// Check for conflicts between open modals and the new wallet state
    fn check_modal_conflicts(&mut self, wallet: &Wallet, wallet_id: Uuid) {
        let new_template = wallet.template.as_ref();

        // Check if key modal is open
        if let Some(modal) = &self.views.keys.edit_key_modal {
            if !modal.is_new {
                let key_id = modal.key_id;
                // Check if the key still exists in the new wallet
                let key_exists = new_template
                    .map(|t| t.keys.contains_key(&key_id))
                    .unwrap_or(false);

                if !key_exists {
                    // Key was deleted
                    self.views.keys.edit_key_modal = None;
                    self.views.modals.conflict = Some(ConflictModalState {
                        conflict_type: ConflictType::KeyDeleted,
                        title: t!("business-key-deleted"),
                        message: t!("business-key-deleted-message"),
                    });
                    return;
                }

                // Check if the key was modified
                if let Some(template) = new_template {
                    if let Some(server_key) = template.keys.get(&key_id) {
                        if let Some(local_key) = self.app.keys().get(&key_id) {
                            if server_key != local_key {
                                // Key was modified
                                self.views.modals.conflict = Some(ConflictModalState {
                                    conflict_type: ConflictType::KeyModified { key_id, wallet_id },
                                    title: t!("business-key-modified"),
                                    message: t!("business-key-modified-message"),
                                });
                                return;
                            }
                        }
                    }
                }
            }
        }

        // Check if path modal is open
        if let Some(modal) = &mut self.views.paths.edit_path_modal {
            // Check for deleted keys in the path being edited
            if let Some(template) = new_template {
                let mut deleted_keys = Vec::new();
                for &key_id in &modal.selected_key_ids {
                    if !template.keys.contains_key(&key_id) {
                        let key_alias = self
                            .app
                            .keys()
                            .get(&key_id)
                            .map(|k| k.alias.clone())
                            .unwrap_or_else(|| t!("business-key-number", id = key_id));
                        deleted_keys.push((key_id, key_alias));
                    }
                }

                // Remove deleted keys from selection and show warning
                if !deleted_keys.is_empty() {
                    for (key_id, _) in &deleted_keys {
                        modal.selected_key_ids.retain(|&id| id != *key_id);
                    }

                    // Validate threshold after key removal
                    let selected_count = modal.selected_key_ids.len();
                    if let Ok(threshold) = modal.threshold.parse::<u8>() {
                        if (threshold as usize) > selected_count && selected_count > 0 {
                            modal.threshold = selected_count.to_string();
                        }
                    }

                    let (_first_key_id, first_key_alias) = deleted_keys[0].clone();
                    self.views.modals.conflict = Some(ConflictModalState {
                        conflict_type: ConflictType::KeyInPathDeleted,
                        title: t!("business-key-removed"),
                        message: t!("business-key-removed-from-path", alias = first_key_alias),
                    });
                    return;
                }

                // Check if the path being edited was modified or deleted
                if modal.is_primary {
                    // Check if primary path was modified
                    if let Some(_local_primary) =
                        self.app.keys().is_empty().then_some(()).or_else(|| {
                            // Compare modal's selected keys with server's primary path
                            let modal_keys: std::collections::HashSet<u8> =
                                modal.selected_key_ids.iter().copied().collect();
                            let server_keys: std::collections::HashSet<u8> =
                                template.primary_path.key_ids.iter().copied().collect();
                            let modal_threshold = modal.threshold.parse::<u8>().unwrap_or(0);
                            if modal_keys != server_keys
                                || modal_threshold != template.primary_path.threshold_n
                            {
                                Some(())
                            } else {
                                None
                            }
                        })
                    {
                        self.views.modals.conflict = Some(ConflictModalState {
                            conflict_type: ConflictType::PathModified {
                                is_primary: true,
                                path_index: None,
                                wallet_id,
                            },
                            title: t!("business-path-modified"),
                            message: t!("business-primary-path-modified-message"),
                        });
                    }
                } else if let Some(path_index) = modal.path_index {
                    if path_index >= template.secondary_paths.len() {
                        // Path was deleted
                        self.views.paths.edit_path_modal = None;
                        self.views.modals.conflict = Some(ConflictModalState {
                            conflict_type: ConflictType::PathDeleted,
                            title: t!("business-path-deleted"),
                            message: t!("business-path-deleted-message"),
                        });
                        return;
                    }

                    // Check if secondary path was modified
                    let server_secondary = &template.secondary_paths[path_index];
                    let modal_keys: std::collections::HashSet<u8> =
                        modal.selected_key_ids.iter().copied().collect();
                    let server_keys: std::collections::HashSet<u8> =
                        server_secondary.path.key_ids.iter().copied().collect();
                    let modal_threshold = modal.threshold.parse::<u8>().unwrap_or(0);
                    // Convert modal timelock from display units to blocks for comparison
                    let modal_timelock_blocks = modal
                        .timelock_value
                        .as_ref()
                        .and_then(|v| v.parse::<u64>().ok())
                        .map(|v| modal.timelock_unit.to_blocks_capped(v))
                        .unwrap_or(0);

                    if modal_keys != server_keys
                        || modal_threshold != server_secondary.path.threshold_n
                        || modal_timelock_blocks != server_secondary.timelock.blocks
                    {
                        self.views.modals.conflict = Some(ConflictModalState {
                            conflict_type: ConflictType::PathModified {
                                is_primary: false,
                                path_index: Some(path_index),
                                wallet_id,
                            },
                            title: t!("business-path-modified"),
                            message: t!("business-recovery-path-modified-message"),
                        });
                    }
                }
            }
        }
    }

    /// Load wallet data into AppState
    fn load_wallet_into_app_state(&mut self, wallet: &Wallet) {
        self.app
            .apply_server_template(wallet.template.clone().unwrap_or_default());
    }

    /// Handle conflict reload - user chose to reload from server
    fn on_conflict_reload(&mut self) -> Task<Msg> {
        if let Some(conflict) = self.views.modals.conflict.take() {
            match conflict.conflict_type {
                ConflictType::KeyModified { key_id, wallet_id } => {
                    // Refresh from cache (already updated) and update modal
                    if let Some(wallet) = self.backend.get_wallet(wallet_id) {
                        if let Some(template) = &wallet.template {
                            if let Some(key) = template.keys.get(&key_id) {
                                // Extract identity fields
                                let (email, token) = match &key.identity {
                                    KeyIdentity::Email(e) => (e.clone(), String::new()),
                                    KeyIdentity::TokenWithProvider { token: t, .. } => {
                                        (String::new(), t.clone())
                                    }
                                    KeyIdentity::Token(t) => (String::new(), t.clone()),
                                    KeyIdentity::Other(o) => (o.clone(), String::new()),
                                };
                                // Update the modal with server data
                                if let Some(modal) = &mut self.views.keys.edit_key_modal {
                                    modal.alias = key.alias.clone();
                                    modal.description = key.description.clone();
                                    modal.email = email;
                                    modal.token = token;
                                    modal.key_type = key.key_type;
                                    modal.token_warning = None;
                                }
                                // Re-apply the server template; the server owns AppState.
                                self.app.apply_server_template(template.clone());
                            }
                        }
                    }
                }
                ConflictType::PathModified {
                    is_primary,
                    path_index,
                    wallet_id,
                } => {
                    // Refresh from cache and update modal
                    if let Some(wallet) = self.backend.get_wallet(wallet_id) {
                        if let Some(template) = &wallet.template {
                            if is_primary {
                                // Update modal with primary path data
                                if let Some(modal) = &mut self.views.paths.edit_path_modal {
                                    modal.selected_key_ids = template.primary_path.key_ids.clone();
                                    modal.threshold = template.primary_path.threshold_n.to_string();
                                }
                                self.app.apply_server_template(template.clone());
                            } else if let Some(idx) = path_index {
                                if let Some(secondary) = template.secondary_paths.get(idx) {
                                    if let Some(modal) = &mut self.views.paths.edit_path_modal {
                                        modal.selected_key_ids = secondary.path.key_ids.clone();
                                        modal.threshold = secondary.path.threshold_n.to_string();
                                        modal.timelock_value =
                                            Some(secondary.timelock.blocks.to_string());
                                    }
                                    self.app.apply_server_template(template.clone());
                                }
                            }
                        }
                    }
                }
                _ => {
                    // For delete conflicts, just dismiss (they're info-only)
                }
            }
        }
        Task::none()
    }

    /// Handle conflict keep local - user chose to keep local changes
    fn on_conflict_keep_local(&mut self) {
        // Just close the conflict modal, keep local changes
        self.views.modals.conflict = None;
    }

    /// Handle conflict dismiss - dismiss info-only conflict (deletion notice)
    fn on_conflict_dismiss(&mut self) {
        self.views.modals.conflict = None;
    }
}

// Hardware wallet handlers
impl State {
    /// Handle hardware wallet messages from async-hwi service
    fn on_hw_message(
        &mut self,
        msg: async_hwi::service::SigningDeviceMsg<HardwareWalletRequestId>,
    ) -> Task<Msg> {
        use async_hwi::service::SigningDeviceMsg;
        use miniscript::bitcoin::bip32::DerivationPath;
        use miniscript::descriptor::{DescriptorPublicKey, DescriptorXKey, Wildcard};

        match msg {
            SigningDeviceMsg::Update => {
                // Device list changed - UI will redraw automatically with new state.hw content
            }
            SigningDeviceMsg::XPub(request_id, fingerprint, path, xpub) => {
                // xpub fetch completed - populate input
                // Look up device info for audit
                let device_info = self.hw.list().values().find_map(|dev| {
                    if dev.fingerprint() == Some(fingerprint) {
                        let kind = format!("{:?}", dev.kind());
                        let version = match dev {
                            async_hwi::service::SigningDevice::Supported(s) => s.version().cloned(),
                            async_hwi::service::SigningDevice::Unsupported { version, .. } => {
                                version.clone()
                            }
                            _ => None,
                        };
                        let record = Device::from_usb(*dev.kind(), fingerprint, version.as_ref());
                        Some((kind, version.map(|v| v.to_string()), record))
                    } else {
                        None
                    }
                });

                // Log xpub fetch source info
                debug!(
                    source = "device",
                    device_kind = device_info.as_ref().map(|(k, _, _)| k.as_str()).unwrap_or("Unknown"),
                    device_fingerprint = %fingerprint,
                    device_version = device_info.as_ref().and_then(|(_, v, _)| v.as_deref()).unwrap_or("Unknown"),
                    derivation_path = %path,
                    "Fetched xpub from hardware device"
                );

                if let Some(modal) = self.views.xpub.modal_mut() {
                    if !modal.matches_fetch_request(request_id, fingerprint, &path) {
                        return Task::none();
                    }
                    modal.set_processing(false);
                    // Convert xpub to DescriptorPublicKey and populate input
                    let desc_xpub = DescriptorPublicKey::XPub(DescriptorXKey {
                        origin: Some((fingerprint, path)),
                        derivation_path: DerivationPath::master(),
                        wildcard: Wildcard::None,
                        xkey: xpub,
                    });
                    modal.update_input(desc_xpub.to_string());
                    // Set source for audit
                    let (kind, version, record) = match device_info {
                        Some((kind, version, record)) => (kind, version, Some(record)),
                        None => ("Unknown".to_string(), None, None),
                    };
                    modal.input_source = Some(views::XpubInputSource::Device {
                        kind,
                        fingerprint: fingerprint.to_string(),
                        version,
                        record,
                    });
                }
            }
            SigningDeviceMsg::Error(Some(request_id), e) => {
                if let Some(modal) = self.views.xpub.modal_mut() {
                    if modal.matches_fetch_error_request(request_id) {
                        modal.set_fetch_error(hardware_wallet_error_message(&e));
                    }
                }
            }
            SigningDeviceMsg::Error(None, _) => {}
            // Ignore other messages (Version, WalletRegistered, etc.)
            _ => {}
        }
        Task::none()
    }
}

// Xpub management handlers
impl State {
    /// Open xpub entry modal for a key
    fn on_xpub_select_key(&mut self, key_id: u8) {
        if let Some(key) = self.app.keys().get(&key_id) {
            self.views
                .xpub
                .open_modal(key_id, key.alias.clone(), key.xpub.clone(), self.network);
            // Start hardware wallet listening when modal opens
            self.start_hw();
        }
    }

    /// Update xpub input text
    fn on_xpub_update_input(&mut self, input: String) {
        if let Some(modal) = self.views.xpub.modal_mut() {
            modal.update_input(input);
        }
    }

    /// Select hardware wallet device - transitions to Details step and triggers fetch
    fn on_xpub_select_device(
        &mut self,
        fingerprint: miniscript::bitcoin::bip32::Fingerprint,
    ) -> Task<Msg> {
        let (account, request_id) = if let Some(modal) = self.views.xpub.modal_mut() {
            modal.select_device(fingerprint); // This sets step to Details and processing=true
            (modal.selected_account, modal.start_fetch())
        } else {
            return Task::none();
        };
        // Trigger the initial fetch with default account
        Task::done(Msg::XpubFetchFromDevice(fingerprint, account, request_id))
    }

    /// Go back from Details to Select step
    fn on_xpub_device_back(&mut self) {
        if let Some(modal) = self.views.xpub.modal_mut() {
            modal.go_back();
        }
    }

    /// Retry fetch after error
    fn on_xpub_retry(&mut self) -> Task<Msg> {
        if let Some(modal) = self.views.xpub.modal_mut() {
            if let Some(fp) = modal.selected_device {
                let account = modal.selected_account;
                let request_id = modal.start_fetch();
                return Task::done(Msg::XpubFetchFromDevice(fp, account, request_id));
            }
        }
        Task::none()
    }

    /// Fetch xpub from hardware wallet device
    fn on_xpub_fetch_from_device(
        &mut self,
        fingerprint: miniscript::bitcoin::bip32::Fingerprint,
        account: miniscript::bitcoin::bip32::ChildNumber,
        request_id: HardwareWalletRequestId,
    ) -> Task<Msg> {
        use async_hwi::service::SigningDevice;
        #[allow(unused_imports)]
        use miniscript::bitcoin::bip32::{ChildNumber, DerivationPath};

        // Find supported device with matching fingerprint
        let devices = self.hw.list();
        let device = devices
            .values()
            .find(|dev| dev.is_supported() && dev.fingerprint() == Some(fingerprint));

        match device {
            Some(SigningDevice::Supported(supported)) => {
                // Build derivation path: m/48'/network'/account'/2'
                // network' is 0' for mainnet, 1' for testnet/signet/regtest
                let network_idx = if self.network == miniscript::bitcoin::Network::Bitcoin {
                    ChildNumber::Hardened { index: 0 }
                } else {
                    ChildNumber::Hardened { index: 1 }
                };

                let derivation_path = DerivationPath::from(vec![
                    ChildNumber::Hardened { index: 48 },
                    network_idx,
                    account,
                    ChildNumber::Hardened { index: 2 },
                ]);

                // Non-blocking! Result comes via SigningDeviceMsg::XPub
                supported.get_extended_pubkey(request_id, &derivation_path, false);
            }
            Some(SigningDevice::Locked { .. }) => {
                if let Some(modal) = self.views.xpub.modal_mut() {
                    modal.set_processing(false);
                    modal.set_fetch_error(t!("business-device-locked-unlock"));
                }
            }
            Some(SigningDevice::Unsupported { .. }) => {
                if let Some(modal) = self.views.xpub.modal_mut() {
                    modal.set_processing(false);
                    modal.set_fetch_error(t!("business-device-not-supported"));
                }
            }
            None => {
                // Device not found
                if let Some(modal) = self.views.xpub.modal_mut() {
                    modal.set_processing(false);
                    modal.set_fetch_error(t!("business-hardware-wallet-not-found"));
                }
            }
        }
        Task::none()
    }

    /// Trigger file picker for xpub
    fn on_xpub_load_from_file(&mut self) -> Task<Msg> {
        // Use async file dialog by spawning a thread with Tokio runtime
        // This avoids "no reactor running" panic with Iced's ThreadPool executor
        let (tx, rx) = std::sync::mpsc::channel();
        let select_xpub_file = t!("business-select-xpub-file");
        let text_files = t!("business-text-files");
        let all_files = t!("business-all-files");
        let failed_file_dialog = t!("business-file-dialog-result-failed");
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let result = rt.block_on(async {
                let file_handle = rfd::AsyncFileDialog::new()
                    .set_title(&select_xpub_file)
                    .add_filter(&text_files, &["txt"])
                    .add_filter(&all_files, &["*"])
                    .pick_file()
                    .await;

                if let Some(handle) = file_handle {
                    let filename = handle.file_name();
                    // Read the file content
                    match tokio::fs::read_to_string(handle.path()).await {
                        Ok(content) => {
                            // Get the first non-empty line as xpub
                            let xpub = content
                                .lines()
                                .find(|line| !line.trim().is_empty())
                                .unwrap_or("")
                                .trim()
                                .to_string();
                            Ok((xpub, filename))
                        }
                        Err(e) => Err(t!("business-file-read-failed", error = e)),
                    }
                } else {
                    // User cancelled - return empty error to do nothing
                    Err(String::new())
                }
            });
            let _ = tx.send(result);
        });

        // Poll the channel for the result
        Task::perform(
            async move {
                // Block until result is available
                rx.recv().unwrap_or(Err(failed_file_dialog))
            },
            |result| {
                // Only send message if there was an actual error (non-empty)
                match result {
                    Ok((xpub, filename)) => Msg::XpubFileLoaded(Ok((xpub, filename))),
                    Err(e) if !e.is_empty() => Msg::XpubFileLoaded(Err(e)),
                    Err(_) => Msg::XpubFileLoaded(Err(String::new())), // User cancelled
                }
            },
        )
    }

    /// Handle file loaded result
    fn on_xpub_file_loaded(&mut self, result: Result<(String, String), String>) {
        if let Some(modal) = self.views.xpub.modal_mut() {
            match result {
                Ok((content, filename)) => {
                    debug!(
                        source = "file",
                        filename = %filename,
                        "Loaded xpub from file"
                    );
                    modal.update_input(content);
                    modal.input_source = Some(views::XpubInputSource::File { name: filename });
                }
                Err(error) if !error.is_empty() => {
                    // Log error (user cancelled shows empty string)
                    debug!(error = %error, "Failed to load xpub file");
                }
                Err(_) => {
                    // User cancelled - do nothing
                }
            }
        }
    }

    /// Handle paste xpub from clipboard
    fn on_xpub_paste(&mut self) -> Task<Msg> {
        use iced::clipboard;

        clipboard::read().map(|contents| {
            if let Some(text) = contents {
                // Get the first non-empty line as xpub
                let xpub = text
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                Msg::XpubPasted(xpub)
            } else {
                Msg::XpubFileLoaded(Err(t!("business-clipboard-empty")))
            }
        })
    }

    /// Handle pasted xpub (sets source to Pasted)
    fn on_xpub_pasted(&mut self, xpub: String) {
        debug!(source = "pasted", "Xpub pasted from clipboard");
        if let Some(modal) = self.views.xpub.modal_mut() {
            modal.update_input(xpub);
            modal.input_source = Some(views::XpubInputSource::Pasted);
        }
    }

    /// Update derivation account for HW wallet - triggers re-fetch if in Details step
    fn on_xpub_update_account(
        &mut self,
        account: miniscript::bitcoin::bip32::ChildNumber,
    ) -> Task<Msg> {
        if let Some(modal) = self.views.xpub.modal_mut() {
            if modal.processing {
                return Task::none();
            }
            if modal.airgapped_signer.is_some() {
                modal.select_airgapped_account(account);
                return Task::none();
            }
            modal.update_account(account);
            // If in Details step with a selected device, trigger re-fetch
            if modal.step == crate::state::views::ModalStep::Details {
                if let Some(fp) = modal.selected_device {
                    let request_id = modal.start_fetch();
                    return Task::done(Msg::XpubFetchFromDevice(fp, account, request_id));
                }
            }
        }
        Task::none()
    }

    /// Save xpub to backend
    fn on_xpub_save(&mut self) -> Task<Msg> {
        use liana_connect::ws_business::{DeviceKind, Xpub, XpubSource};
        use std::str::FromStr;

        let mut task = Task::none();
        // Validate and save xpub
        if let Some(modal) = &mut self.views.xpub.modal {
            match modal.validate() {
                Ok(xpub) => {
                    let key_id = modal.key_id;

                    // Build Xpub with source info
                    let xpub_data = {
                        let (source, device_kind, device_version, file_name) =
                            match &modal.input_source {
                                Some(views::XpubInputSource::Device {
                                    kind,
                                    fingerprint: _,
                                    version,
                                    record: _,
                                }) => {
                                    // Parse device kind string to enum
                                    let dk = DeviceKind::from_str(kind).ok();
                                    (XpubSource::Device, dk, version.clone(), None)
                                }
                                Some(views::XpubInputSource::Airgapped(device)) => (
                                    XpubSource::Device,
                                    Some(DeviceKind::Other(format!(
                                        "{} {}",
                                        device.vendor, device.model
                                    ))),
                                    Some(device.version.clone()),
                                    None,
                                ),
                                Some(views::XpubInputSource::File { name }) => {
                                    (XpubSource::File, None, None, Some(name.clone()))
                                }
                                Some(views::XpubInputSource::Pasted) | None => {
                                    (XpubSource::Pasted, None, None, None)
                                }
                            };
                        Xpub {
                            value: xpub.to_string(),
                            source,
                            device_kind,
                            device_version,
                            file_name,
                        }
                    };

                    // Log key update with xpub source info
                    if let Some(key) = self.app.keys().get(&key_id) {
                        debug!(
                            key_id = key_id,
                            key_alias = %key.alias,
                            key_identity = %key.identity,
                            key_type = ?key.key_type,
                            xpub_source = %xpub_data.source,
                            xpub_device_kind = ?xpub_data.device_kind,
                            xpub_device_version = xpub_data.device_version.as_deref().unwrap_or("N/A"),
                            xpub_file_name = xpub_data.file_name.as_deref().unwrap_or("N/A"),
                            "Key updated with xpub"
                        );
                    }

                    // Send to backend
                    if let Some(wallet_id) = self.app.selected_wallet {
                        self.backend.edit_xpub(wallet_id, Some(xpub_data), key_id);
                    }

                    let device = match &modal.input_source {
                        Some(views::XpubInputSource::Airgapped(device)) => Some(device),
                        Some(views::XpubInputSource::Device {
                            record: Some(device),
                            ..
                        }) => Some(device),
                        _ => None,
                    };
                    if let Some(device) = device {
                        let mut device = device.clone();
                        device.alias = self
                            .app
                            .keys()
                            .get(&key_id)
                            .map(|key| key.alias.clone())
                            .filter(|alias| !alias.is_empty());
                        task = self.store_device(device);
                    }

                    // Close modal on success and stop HW listening
                    self.close_xpub_modal();
                    self.stop_hw();
                }
                Err(error) => {
                    // Validation errors are shown inline by the view
                    debug!(error = %error, "Xpub validation failed on save");
                }
            }
        }
        task
    }

    fn store_device(&self, device: Device) -> Task<Msg> {
        let store = crate::settings::store_device(
            self.network,
            self.datadir.network_directory(self.network),
            self.views.login.email.form.value.clone(),
            device,
        );
        Task::future(store).then(|result| match result {
            Ok(()) => Task::none(),
            Err(e) => {
                error!("Failed to store the signing device: {e}");
                Task::done(Msg::WarningShowModal(
                    t!("airgap-error-title"),
                    e.to_string(),
                ))
            }
        })
    }

    /// Clear xpub (set to null)
    fn on_xpub_clear(&mut self) -> Task<Msg> {
        if let Some(modal) = &self.views.xpub.modal {
            let key_id = modal.key_id;

            // Send to backend (None means clear/delete the xpub)
            if let Some(wallet_id) = self.app.selected_wallet {
                self.backend.edit_xpub(wallet_id, None, key_id);
            }

            // Close modal and stop HW listening
            self.close_xpub_modal();
            self.stop_hw();
        }
        Task::none()
    }

    /// Close xpub modal
    fn on_xpub_cancel_modal(&mut self) {
        self.close_xpub_modal();
        self.stop_hw();
    }

    /// Close the xpub modal and the QR exchange opened from it.
    fn close_xpub_modal(&mut self) {
        self.views.xpub.close_modal();
        self.modal = None;
    }

    fn on_xpub_select_scan_airgapped(&mut self) -> Task<Msg> {
        if self.modal.is_some() {
            return Task::none();
        }
        let Some(modal) = self.views.xpub.modal_mut() else {
            return Task::none();
        };
        modal.airgap_error = None;
        match AirgapModal::new(
            None,
            t!("device-import-xpub-qr"),
            get_keys(self.network),
            &self.datadir,
            liana_ui::Variant::LianaBusiness,
        ) {
            Ok((airgap, task)) => {
                self.modal = Some(airgap);
                task.map(Msg::XpubAirgap)
            }
            Err(e) => {
                modal.airgap_error = Some(e.to_string());
                Task::none()
            }
        }
    }

    fn on_xpub_airgap(&mut self, action: AirgapMessage) -> Task<Msg> {
        let Some(airgap) = self.modal.as_mut() else {
            return Task::none();
        };
        let task = airgap.update(action).map(Msg::XpubAirgap);
        match airgap.outcome.take() {
            Some(AirgapOutcome::Answer(answer)) => {
                self.modal = None;
                if let Answer::Xpubs(signer) = *answer {
                    self.on_xpub_airgapped_signer(signer);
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

    fn on_xpub_airgapped_signer(&mut self, signer: AirgapSigner) {
        let network = self.network;
        let fingerprint = signer.fingerprint;
        let Some(key_id) = self.views.xpub.modal.as_ref().map(|modal| modal.key_id) else {
            return;
        };
        let in_use = self
            .app
            .keys()
            .iter()
            .any(|(id, key)| *id != key_id && key.fingerprint() == Some(fingerprint));
        let wrong_network = signer.keys.iter().any(|(_, xpub)| {
            !views::xpub::check_key_network(
                &DescriptorPublicKey::XPub(DescriptorXKey {
                    origin: None,
                    derivation_path: DerivationPath::master(),
                    wildcard: Wildcard::None,
                    xkey: *xpub,
                }),
                network,
            )
        });
        let Some(modal) = self.views.xpub.modal_mut() else {
            return;
        };
        if wrong_network {
            modal.airgap_error = Some(AirgapError::WrongNetwork.to_string());
        } else if in_use {
            modal.airgap_error = Some(t!("device-already-used"));
        } else {
            debug!(
                source = "airgapped",
                fingerprint = %fingerprint,
                vendor = %signer.vendor,
                model = %signer.model,
                "Scanned xpubs from QR signing device"
            );
            modal.select_airgapped_signer(signer);
        }
    }

    fn on_xpub_toggle_options(&mut self) {
        if let Some(modal) = self.views.xpub.modal_mut() {
            modal.options_collapsed = !modal.options_collapsed;
        }
    }

    fn on_xpub_select_paste(&mut self) {
        if let Some(modal) = self.views.xpub.modal_mut() {
            modal.paste_expanded = !modal.paste_expanded;
            if modal.paste_expanded {
                modal.xpub_input.clear();
                modal.input_source = None;
            }
        }
    }

    // ========================================================================
    // Registration handlers
    // ========================================================================

    /// User clicked on a connected device to register descriptor
    fn on_registration_select_device(
        &mut self,
        fingerprint: miniscript::bitcoin::bip32::Fingerprint,
    ) -> Task<Msg> {
        use async_hwi::service::SigningDevice;

        debug!("on_registration_select_device: fingerprint={}", fingerprint);

        // Find the device in HwiService
        let devices = self.hw.list();
        trace!(
            "on_registration_select_device: found {} devices",
            devices.len()
        );

        let device = devices.values().find(|d| {
            if let SigningDevice::Supported(hw) = d {
                hw.fingerprint() == &fingerprint
            } else {
                false
            }
        });

        let Some(SigningDevice::Supported(hw)) = device else {
            error!(
                "on_registration_select_device: device not found or not supported for fingerprint={}",
                fingerprint
            );
            return Task::none();
        };

        let device_kind = hw.kind();
        debug!(
            "on_registration_select_device: found device kind={:?}, fingerprint={}",
            device_kind, fingerprint
        );

        // Open modal with device kind
        self.views
            .registration
            .open_modal(fingerprint, Some(*device_kind));

        // Get descriptor from registration status
        let Some(descriptor) = self.views.registration.descriptor.clone() else {
            error!("on_registration_select_device: no descriptor available");
            self.views
                .registration
                .set_modal_error(t!("business-no-descriptor-available"));
            return Task::none();
        };

        trace!(
            "on_registration_select_device: descriptor length={}, first 100 chars: {}",
            descriptor.len(),
            &descriptor[..descriptor.len().min(100)]
        );

        // Get wallet name from backend
        let wallet_name = self
            .app
            .selected_wallet
            .and_then(|id| self.backend.get_wallet(id))
            .map(|w| w.alias.clone())
            .unwrap_or_else(|| "Liana".to_string());

        debug!(
            "on_registration_select_device: wallet_name='{}', starting registration on {:?}",
            wallet_name, device_kind
        );

        // Clone device handle for async task
        let hw_arc = hw.device().clone();

        // Start registration via async-hwi
        Task::perform(
            async move {
                trace!(
                    "register_wallet: calling hw.register_wallet(name='{}', descriptor_len={})",
                    wallet_name,
                    descriptor.len()
                );
                match hw_arc.register_wallet(&wallet_name, &descriptor).await {
                    Ok(hmac) => {
                        debug!(
                            "register_wallet: success for fingerprint={}, hmac={:?}",
                            fingerprint,
                            hmac.map(hex::encode)
                        );
                        Ok((fingerprint, hmac, wallet_name))
                    }
                    Err(e) => {
                        error!(
                            "register_wallet: failed for fingerprint={}, error={}",
                            fingerprint, e
                        );
                        Err(e.to_string())
                    }
                }
            },
            Msg::RegistrationResult,
        )
    }

    /// Handle registration result from async-hwi
    fn on_registration_result(
        &mut self,
        result: Result<
            (
                miniscript::bitcoin::bip32::Fingerprint,
                Option<[u8; 32]>,
                String,
            ),
            String,
        >,
    ) -> Task<Msg> {
        debug!("on_registration_result: received result");

        match result {
            Ok((fingerprint, hmac, registered_alias)) => {
                debug!(
                    "on_registration_result: success for fingerprint={}, alias='{}', hmac={:?}",
                    fingerprint,
                    registered_alias,
                    hmac.map(hex::encode)
                );

                // Check if device is Coldcard - it doesn't block during registration
                // so we need user confirmation before sending to server
                let is_coldcard = self
                    .views
                    .registration
                    .modal
                    .as_ref()
                    .and_then(|m| m.device_kind)
                    .map(|k| matches!(k, async_hwi::DeviceKind::Coldcard))
                    .unwrap_or(false);

                if is_coldcard {
                    debug!(
                        "on_registration_result: Coldcard detected, showing confirmation dialog"
                    );
                    // Show confirmation dialog - Coldcard returns immediately without blocking
                    if let Some(modal) = &mut self.views.registration.modal {
                        modal.step = RegistrationModalStep::ConfirmColdcard {
                            hmac,
                            wallet_name: registered_alias,
                        };
                    }
                    return Task::none();
                }

                // For other devices, send immediately
                self.send_device_registered(fingerprint, hmac, registered_alias);
            }
            Err(error) => {
                error!("on_registration_result: registration failed - {}", error);
                // Show error in modal
                self.views
                    .registration
                    .set_modal_error(hardware_wallet_error_message(&error));
            }
        }
        Task::none()
    }

    /// Send DeviceRegistered to server and close modal
    fn send_device_registered(
        &mut self,
        fingerprint: miniscript::bitcoin::bip32::Fingerprint,
        hmac: Option<[u8; 32]>,
        registered_alias: String,
    ) {
        // Convert HMAC to Vec<u8> for proof
        let proof = hmac.map(|h| h.to_vec());

        // Get wallet ID
        let Some(wallet_id) = self.app.selected_wallet else {
            error!("send_device_registered: no wallet selected");
            self.views
                .registration
                .set_modal_error(t!("business-no-wallet-selected"));
            return;
        };

        // Get current user ID
        let Some(user_id) = *self.backend.user_id.lock().expect("poisoned") else {
            error!("send_device_registered: no user ID available");
            self.views
                .registration
                .set_modal_error(t!("business-no-user-id-available"));
            return;
        };

        // Build RegistrationInfos
        let infos = liana_connect::ws_business::RegistrationInfos {
            user: user_id,
            fingerprint,
            registered: true,
            registered_alias: Some(registered_alias.clone()),
            proof_of_registration: proof.clone(),
        };

        debug!(
            "send_device_registered: sending DeviceRegistered to server - wallet_id={}, user={}, fingerprint={}, alias='{}', proof_len={:?}",
            wallet_id,
            user_id,
            fingerprint,
            registered_alias,
            proof.as_ref().map(|p| p.len())
        );

        // Send DeviceRegistered request to server. The device is marked registered only when
        // the backend confirms it via the next wallet sync, never optimistically here.
        self.backend.device_registered(wallet_id, infos);

        // Close modal (keep HW listening for next device)
        self.views.registration.close_modal();
    }

    /// Close registration modal (keep HW listening for next device)
    fn on_registration_cancel_modal(&mut self) {
        self.views.registration.close_modal();
    }

    /// Retry registration after error
    fn on_registration_retry(&mut self) -> Task<Msg> {
        if let Some(modal) = &self.views.registration.modal {
            let fingerprint = modal.fingerprint;
            self.views.registration.close_modal();
            return self.on_registration_select_device(fingerprint);
        }
        Task::none()
    }

    /// User confirms Coldcard registration succeeded
    fn on_registration_confirm_yes(&mut self) -> Task<Msg> {
        if let Some(modal) = &self.views.registration.modal {
            let fingerprint = modal.fingerprint;
            if let RegistrationModalStep::ConfirmColdcard { hmac, wallet_name } = &modal.step {
                debug!(
                    "on_registration_confirm_yes: user confirmed Coldcard registration for fingerprint={}",
                    fingerprint
                );
                let hmac = *hmac;
                let wallet_name = wallet_name.clone();
                self.send_device_registered(fingerprint, hmac, wallet_name);
            }
        }
        Task::none()
    }

    /// User says Coldcard registration failed
    fn on_registration_confirm_no(&mut self) {
        debug!("on_registration_confirm_no: user says Coldcard registration failed");
        // Close modal - user can retry if they want
        self.views.registration.close_modal();
    }

    /// User skips device registration
    fn on_registration_skip(&mut self, fingerprint: Fingerprint) -> Task<Msg> {
        debug!("on_registration_skip: user skipping device {}", fingerprint);

        let Some(wallet_id) = self.app.selected_wallet else {
            error!("on_registration_skip: no wallet selected");
            return Task::none();
        };

        let Some(user_id) = *self.backend.user_id.lock().expect("poisoned") else {
            error!("on_registration_skip: no user_id");
            return Task::none();
        };

        // Send DeviceRegistered with registered=false (skipped)
        let infos = liana_connect::ws_business::RegistrationInfos {
            user: user_id,
            fingerprint,
            registered: false, // Skipped
            registered_alias: None,
            proof_of_registration: None,
        };

        self.backend.device_registered(wallet_id, infos);

        // Remove device from local list (server will update us)
        self.views
            .registration
            .user_devices
            .retain(|fp| *fp != fingerprint);

        Task::none()
    }

    /// Skip all remaining devices (only disconnected ones - connected devices can still be registered)
    fn on_registration_skip_all(&mut self) -> Task<Msg> {
        debug!("on_registration_skip_all: skipping all remaining devices");

        let Some(wallet_id) = self.app.selected_wallet else {
            error!("on_registration_skip_all: no wallet selected");
            return Task::none();
        };

        let Some(user_id) = *self.backend.user_id.lock().expect("poisoned") else {
            error!("on_registration_skip_all: no user_id");
            return Task::none();
        };

        // Send DeviceRegistered with registered=false for all remaining devices
        for fingerprint in &self.views.registration.user_devices {
            debug!("on_registration_skip_all: skipping device {}", fingerprint);
            let infos = liana_connect::ws_business::RegistrationInfos {
                user: user_id,
                fingerprint: *fingerprint,
                registered: false, // Skipped
                registered_alias: None,
                proof_of_registration: None,
            };
            self.backend.device_registered(wallet_id, infos);
        }

        // Stop HW listening and transition directly to loading
        self.stop_hw();
        self.current_view = View::Loading;
        self.app.exit = true;
        Task::done(Msg::Update)
    }
}

#[cfg(test)]
mod tests {
    use super::navigate_back_target;
    use crate::state::{State, View};
    use liana_connect::ws_business::{Wallet, WalletStatus};
    use liana_gui::{
        airgap::device::get_keys, app::state::airgap::AirgapModal, dir::LianaDirectory,
    };
    use miniscript::bitcoin::Network;
    use uuid::Uuid;

    #[test]
    fn wallet_edit_and_keys_back_to_wallet_select() {
        assert_eq!(
            navigate_back_target(View::TemplateEdit),
            Some(View::WalletSelect)
        );
        assert_eq!(navigate_back_target(View::Keys), Some(View::WalletSelect));
    }

    #[test]
    fn a_wallet_notification_closes_the_qr_modal_with_the_xpub_modal() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let _runtime = runtime.enter();
        let datadir = LianaDirectory::new(std::env::temp_dir().join(Uuid::new_v4().to_string()));
        let mut state = State::new(Network::Regtest, datadir.clone());
        let wallet = Wallet {
            alias: "Test".to_owned(),
            org: Uuid::new_v4(),
            owner: Uuid::new_v4(),
            id: Uuid::new_v4(),
            status: WalletStatus::Validated,
            template: None,
            last_edited: None,
            last_editor: None,
            descriptor: None,
            devices: None,
        };
        state
            .backend
            .wallets
            .lock()
            .unwrap()
            .insert(wallet.id, wallet.clone());
        state.app.selected_wallet = Some(wallet.id);
        state.current_view = View::Xpub;
        state
            .views
            .xpub
            .open_modal(1, "Test".to_owned(), None, Network::Regtest);
        let (airgap, _) = AirgapModal::new(
            None,
            "Test".to_owned(),
            get_keys(Network::Regtest),
            &datadir,
            liana_ui::Variant::LianaBusiness,
        )
        .unwrap();
        state.modal = Some(airgap);

        let _ = state.on_backend_wallet(wallet.id);

        assert!(state.views.xpub.modal.is_none());
        assert!(state.modal.is_none());
    }
}
