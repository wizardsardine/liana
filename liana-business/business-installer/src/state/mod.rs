use crate::{
    backend::Backend,
    client::Client,
    state::app::AppState,
    views::{
        keys_view, loading_view, login_view, modals, org_select_view, registration_view,
        template_builder_view, wallet_edit::wallet_edit_route, wallet_select_view, xpub_view,
    },
};
use async_hwi::{bitbox::NoiseConfig, service::HwiService};
use crossbeam::channel;
use liana_connect::ws_business::{self, KeyIdentity, Wallet};
use liana_gui::{
    app::{
        settings::global::PersistedBitboxNoiseConfig,
        state::airgap::{AirgapModal, Message as AirgapMessage},
    },
    dir::LianaDirectory,
};
use liana_ui::widget::{modal::Modal, Element};
pub use message::{HardwareWalletRequestId, Message, Msg};
use miniscript::bitcoin::Network;
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    task::Waker,
};
use uuid::Uuid;
use views::keys::SignerOption;

/// Shared waker for the notification stream.
/// When a message is sent to notif_sender, the sender should wake this
/// so the stream gets polled again by the async executor.
pub type SharedWaker = Arc<Mutex<Option<Waker>>>;

pub mod app;
pub mod message;
pub mod update;
pub mod views;

/// Current selected view
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Login,
    OrgSelect,
    WalletSelect,
    TemplateEdit,
    Xpub,
    Keys,
    Registration,
    Loading,
}

/// Main application state
pub struct State {
    pub app: AppState,
    pub views: views::ViewsState,
    pub backend: Client,
    pub current_view: View,
    pub notif_sender: channel::Sender<Message>,
    pub notif_receiver: channel::Receiver<Message>,
    /// Shared waker for the notification stream - wake this after sending to notif_sender
    pub notif_waker: SharedWaker,
    pub hw: HwiService<Message, HardwareWalletRequestId>,
    /// Track if HW listener is running (to make stop_hw idempotent)
    hw_running: bool,
    /// Bitcoin network (mainnet, testnet, signet, regtest)
    pub network: Network,
    /// Datadir used to reload network-specific cache state.
    pub datadir: LianaDirectory,
    /// Dedicated sender for HwiService - messages are bridged to notif_sender with waking
    hw_sender: channel::Sender<Message>,
    /// Handle to the bridge thread (kept alive until State is dropped)
    _hw_bridge_handle: Option<std::thread::JoinHandle<()>>,
    /// Shared BitBox noise config for pairing persistence (kept for potential future use)
    #[allow(dead_code)]
    bitbox_config: Arc<dyn NoiseConfig>,
    /// Error from RunLianaBusiness connection failure
    pub connection_error: Option<String>,
    pending_user_fetches: BTreeSet<Uuid>,
    pub modal: Option<AirgapModal>,
}

impl State {
    pub fn new(network: Network, datadir: LianaDirectory) -> Self {
        let (notif_sender, notif_receiver) = channel::unbounded();
        let notif_waker: SharedWaker = Arc::new(Mutex::new(None));

        // Create a dedicated channel for HwiService
        let (hw_sender, hw_receiver) = channel::unbounded::<Message>();

        // Spawn bridge thread: forwards HW messages to notif_sender with waking
        let bridge_notif_sender = notif_sender.clone();
        let bridge_waker = notif_waker.clone();
        let hw_bridge_handle = std::thread::spawn(move || {
            tracing::debug!("HW bridge thread started");
            while let Ok(msg) = hw_receiver.recv() {
                if bridge_notif_sender.send(msg).is_ok() {
                    if let Ok(guard) = bridge_waker.lock() {
                        if let Some(waker) = guard.as_ref() {
                            waker.wake_by_ref();
                        }
                    }
                }
            }
            tracing::debug!("HW bridge thread stopped (channel disconnected)");
        });

        let rt = tokio::runtime::Handle::current().clone();

        // Create shared BitBox noise config for pairing persistence
        let bitbox_config: Arc<dyn NoiseConfig> =
            Arc::new(PersistedBitboxNoiseConfig::new(&datadir));

        // Create HwiService and set BitBox noise config for pairing persistence
        let hw = HwiService::new(network, Some(rt));
        hw.set_bitbox_noise_config(bitbox_config.clone());

        Self {
            app: AppState::new(),
            views: views::ViewsState::new(),
            backend: Client::new(notif_sender.clone(), notif_waker.clone()),
            current_view: View::Login,
            notif_sender,
            notif_receiver,
            notif_waker,
            hw,
            hw_running: false,
            network,
            datadir,
            hw_sender,
            _hw_bridge_handle: Some(hw_bridge_handle),
            bitbox_config,
            connection_error: None,
            pending_user_fetches: BTreeSet::new(),
            modal: None,
        }
    }

    /// Start hardware wallet listening (call when modal opens)
    pub fn start_hw(&mut self) {
        if !self.hw_running {
            self.hw.start(self.hw_sender.clone());
            self.hw_running = true;
        }
    }

    /// Stop hardware wallet listening (call when modal closes)
    /// This is idempotent - safe to call multiple times
    pub fn stop_hw(&mut self) {
        if self.hw_running {
            self.hw.stop();
            self.hw_running = false;
        }
    }

    /// Close the backend connection
    pub fn close_backend(&mut self) {
        self.backend.close();
    }

    /// Determine which view should be displayed based on current state
    pub fn route(&self) -> View {
        // If authenticated but still on login view, navigate to org select
        if self.current_view == View::Login
            && self.views.login.current == views::LoginState::Authenticated
        {
            View::OrgSelect
        } else {
            wallet_edit_route(self)
        }
    }

    /// Render the current view with modals
    pub fn view(&self) -> Element<'_, Message> {
        let has_error = self.connection_error.is_some();
        let view_content = match self.route() {
            View::Login => login_view(self),
            View::OrgSelect => org_select_view(self),
            View::WalletSelect => wallet_select_view(self),
            View::TemplateEdit => template_builder_view(self),
            View::Xpub => xpub_view(self),
            View::Keys => keys_view(self),
            View::Registration => registration_view(self),
            View::Loading => loading_view(self.network, has_error),
        };

        // Wrap content with connection error banner if present
        let content: Element<'_, Message> = if let Some(error) = &self.connection_error {
            use iced::widget::Column;
            use iced::Length;
            use liana_i18n::t;
            use liana_ui::component::notification;

            Column::new()
                .push(
                    notification::warning(t!("common-connection-failed"), error.clone())
                        .width(Length::Fill),
                )
                .push(view_content)
                .into()
        } else {
            view_content
        };

        // Overlay modals if any are open
        // modals_view() already handles stacking (warning on top of other modals)
        if let Some(modal) = modals::modals_view(self) {
            // Determine which cancel message to use based on which modal is open
            // Warning modal has priority - if it's open, close it first
            let cancel_msg = if self.views.modals.warning.is_some() {
                Message::WarningCloseModal
            } else if self.views.modals.template_help.is_some() {
                Message::TemplateHelpCloseModal
            } else if self.views.keys.edit_key_modal.is_some() {
                Message::KeyCancelModal
            } else if self.views.paths.edit_path_modal.is_some() {
                Message::TemplateCancelPathModal
            } else if self.views.xpub.modal.is_some() {
                if self.modal.is_some() {
                    Message::XpubAirgap(AirgapMessage::Cancel)
                } else {
                    Message::XpubCancelModal
                }
            } else if self.views.registration.modal.is_some() {
                Message::RegistrationCancelModal
            } else {
                Message::TemplateHelpCloseModal
            };
            Modal::new(content, modal).on_blur(Some(cancel_msg)).into()
        } else {
            content
        }
    }

    /// Check if the template is valid and ready for validation
    pub fn is_template_valid(&self) -> bool {
        self.app.template().is_valid()
    }

    pub fn selected_wallet(&self) -> Option<Wallet> {
        let wallet_id = self.app.selected_wallet?;
        self.backend.get_wallet(wallet_id)
    }
}

fn signer_options_for_key_modal(
    app: &AppState,
    backend: &impl Backend,
    editing_key_id: Option<u8>,
    key_type: ws_business::KeyType,
) -> Vec<SignerOption> {
    let used_emails = app
        .keys()
        .iter()
        .filter_map(|(&key_id, key)| {
            (Some(key_id) != editing_key_id).then_some(match &key.identity {
                KeyIdentity::Email(email) | KeyIdentity::Other(email) => email.clone(),
                _ => return None,
            })
        })
        .map(|email| email.to_lowercase())
        .collect::<BTreeSet<_>>();

    let mut options = Vec::new();

    // Internal keys are held by an org member, so only then list the org directory.
    if key_type == ws_business::KeyType::Internal {
        let user_ids = app
            .selected_org
            .and_then(|org_id| backend.get_org(org_id))
            .map(|org| org.users.clone())
            .unwrap_or_default();
        for user_id in user_ids {
            if let Some(user) = backend.get_user(user_id) {
                options.push(SignerOption {
                    name: user.name,
                    already_used: used_emails.contains(&user.email.to_lowercase()),
                    email: user.email,
                });
            }
        }
        options.sort_by(|left, right| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| left.email.to_lowercase().cmp(&right.email.to_lowercase()))
        });
        options.dedup_by(|left, right| left.email.eq_ignore_ascii_case(&right.email));
    }

    // Emails already assigned to other keys of the same type but not org members:
    // offer them for reuse, labeled by the key's alias (or the bare email when empty).
    let member_emails = options
        .iter()
        .map(|option| option.email.to_lowercase())
        .collect::<BTreeSet<_>>();
    let mut extra = app
        .keys()
        .iter()
        .filter(|(&key_id, _)| Some(key_id) != editing_key_id)
        .filter(|(_, key)| key.key_type == key_type)
        .filter_map(|(_, key)| match &key.identity {
            KeyIdentity::Email(email) | KeyIdentity::Other(email) => {
                Some((key.alias.clone(), email.clone()))
            }
            _ => None,
        })
        .filter(|(_, email)| !member_emails.contains(&email.to_lowercase()))
        .collect::<Vec<_>>();
    extra.sort_unstable_by(|left, right| left.1.to_lowercase().cmp(&right.1.to_lowercase()));
    extra.dedup_by(|left, right| left.1.eq_ignore_ascii_case(&right.1));
    options.extend(extra.into_iter().map(|(alias, email)| SignerOption {
        name: alias,
        email,
        already_used: true,
    }));

    options
}

fn fetch_key_modal_signer_users(
    app: &AppState,
    backend: &mut impl Backend,
    pending_user_fetches: &mut BTreeSet<Uuid>,
) {
    let Some(org_id) = app.selected_org else {
        return;
    };
    let Some(org) = backend.get_org(org_id) else {
        return;
    };

    for user_id in org.users {
        if backend.get_user(user_id).is_none() && pending_user_fetches.insert(user_id) {
            backend.fetch_user(user_id);
        }
    }
}

fn refresh_key_modal_signers(
    app: &AppState,
    backend: &impl Backend,
    keys: &mut views::KeysViewState,
) {
    let Some((key_id, key_type)) = keys
        .edit_key_modal
        .as_ref()
        .map(|modal_state| (modal_state.key_id, modal_state.key_type))
    else {
        return;
    };
    let signer_options = signer_options_for_key_modal(app, backend, Some(key_id), key_type);
    keys.refresh_signer_options(signer_options);
}

// NOTE: implementation of State::update() is in src/state/update.rs

// Default removed - State requires explicit initialization with datadir and network
