use iced::{
    event::{self, Event},
    keyboard,
    widget::{operation::focus_next, operation::focus_previous, pane_grid},
    Length, Size, Subscription, Task,
};
use iced_runtime::window;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tracing::{error, info};
use tracing_subscriber::filter::LevelFilter;
extern crate serde;
extern crate serde_json;

use liana::miniscript::bitcoin;
use liana_ui::widget::{Column, Container, Element};

mod bitcoind_upgrade;
mod cache;
pub mod changelog;
pub mod pane;
pub mod tab;

#[cfg(feature = "debugger")]
use crate::debug;

use crate::{
    app::{
        cache::{FiatPrice, FiatPriceRequest},
        message::{FiatMessage as AppFiatMessage, Message as AppMessage},
        settings::{
            global::{GlobalSettings, WindowConfig},
            LianaSettings, SettingsTrait,
        },
    },
    dir::LianaDirectory,
    gui::cache::GlobalCache,
    installer, launcher,
    logger::setup_logger,
    services::fiat::{
        api::{ListCurrenciesResult, PriceApi, PriceApiError},
        Currency, PriceClient, PriceSource,
    },
};

use iced::window::Id;
use std::marker::PhantomData;

pub type LianaGUI = GUI<installer::LianaInstaller, LianaSettings, installer::Message>;

pub struct GUI<I, S, M>
where
    I: for<'a> installer::Installer<'a, M>,
    S: SettingsTrait,
    M: Clone + Send + 'static,
{
    panes: pane_grid::State<pane::Pane<I, S, M>>,
    focus: Option<pane_grid::Pane>,
    config: Config,
    window_id: Option<Id>,
    window_init: Option<bool>,
    window_config: Option<WindowConfig>,
    global_cache: GlobalCache,
    version: &'static str,
    #[cfg(feature = "debugger")]
    debug_view: Option<(usize, usize)>,
    #[cfg(feature = "debugger")]
    debug_stacks: &'static [&'static debug::DebugStack],
    #[cfg(feature = "debugger")]
    ctrl_d_held: bool,
    _phantom: PhantomData<M>,
}

#[derive(Debug)]
#[cfg(not(feature = "debugger"))]
pub enum Key {
    Tab(bool),
}

#[derive(Debug)]
#[cfg(feature = "debugger")]
pub enum Key {
    Tab(bool),
    CtrlDPressed,
    CtrlDReleased,
    DebugNext,
    DebugPrev,
    DebugStackNext,
    DebugStackPrev,
    DebugClose,
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum Message<M>
where
    M: Clone + Send + 'static,
{
    CtrlC,
    Tick,
    FontLoaded(Result<(), iced::font::Error>),
    Pane(pane_grid::Pane, pane::Message<M>),
    KeyPressed(Key),
    Event(iced::Event),
    #[cfg(feature = "debugger")]
    DebugNoOp,

    Clicked(pane_grid::Pane),
    Dragged(pane_grid::DragEvent),
    Resized(pane_grid::ResizeEvent),
    Window(Option<Id>),
    WindowSize(Size),

    Fiat(FiatMessage),
}

#[derive(Debug)]
pub enum FiatMessage {
    GetPriceResult(FiatPrice),
    /// Result of a request for the list of available currencies for a given source.
    ///
    /// The pane and tab that requested the list are included to be able to return the result.
    ListCurrenciesResult(
        pane_grid::Pane,
        usize, // tab id
        PriceSource,
        Instant,
        Result<ListCurrenciesResult, PriceApiError>,
    ),
}

impl<M> From<FiatMessage> for Message<M>
where
    M: Clone + Send + 'static,
{
    fn from(value: FiatMessage) -> Self {
        Self::Fiat(value)
    }
}

impl<M> From<Result<(), iced::font::Error>> for Message<M>
where
    M: Clone + Send + 'static,
{
    fn from(value: Result<(), iced::font::Error>) -> Self {
        Self::FontLoaded(value)
    }
}

async fn ctrl_c() -> Result<(), ()> {
    if let Err(e) = tokio::signal::ctrl_c().await {
        error!("{}", e);
    };
    info!("Signal received, exiting");
    Ok(())
}

impl<I, S, M> GUI<I, S, M>
where
    I: for<'a> installer::Installer<'a, M>,
    S: SettingsTrait,
    M: Clone + Send + 'static,
{
    pub fn title(&self) -> String {
        format!("{} v{}", self.config.app_name, self.version)
    }

    pub fn new(
        (config, log_level, version): (Config, Option<LevelFilter>, &'static str),
        #[cfg(feature = "debugger")] extra_stacks: &'static [&'static debug::DebugStack],
    ) -> (GUI<I, S, M>, Task<Message<M>>) {
        let log_level = log_level.unwrap_or(LevelFilter::INFO);
        if let Err(e) = setup_logger(log_level, config.liana_directory.clone()) {
            tracing::warn!("Error while setting error: {}", e);
        }
        let mut cmds = vec![
            window::oldest().map(Message::Window),
            Task::perform(ctrl_c(), |_| Message::CtrlC),
        ];
        let (mut pane, cmd) = pane::Pane::<I, S, M>::new(&config);
        if let Some(changelog) = config.changelog.and_then(|changelog| {
            changelog::Changelog::on_start(
                &config.liana_directory,
                &config.app_name,
                version,
                changelog,
            )
        }) {
            pane.open_changelog(changelog);
        }
        let (panes, focused_pane) = pane_grid::State::new(pane);
        cmds.push(cmd.map(move |msg| Message::Pane(focused_pane, msg)));
        let window_config =
            GlobalSettings::load_window_config(&GlobalSettings::path(&config.liana_directory));
        let window_init = window_config.is_some().then_some(true);

        #[cfg(feature = "debugger")]
        let debug_stacks: &'static [&'static debug::DebugStack] = {
            let combined: Vec<&'static debug::DebugStack> = debug::STACKS
                .iter()
                .copied()
                .chain(extra_stacks.iter().copied())
                .collect();
            Box::leak(combined.into_boxed_slice())
        };

        (
            Self {
                panes,
                focus: Some(focused_pane),
                config,
                window_id: None,
                window_init,
                window_config,
                version,
                global_cache: GlobalCache::default(),
                #[cfg(feature = "debugger")]
                debug_view: None,
                #[cfg(feature = "debugger")]
                debug_stacks,
                #[cfg(feature = "debugger")]
                ctrl_d_held: false,
                _phantom: PhantomData,
            },
            Task::batch(cmds),
        )
    }

    pub fn update(&mut self, message: Message<M>) -> Task<Message<M>> {
        match message {
            // we get this message only once at startup
            Message::Window(id) => {
                self.window_id = id;
                // Common case: if there is an already saved screen size we reuse it
                if let (Some(id), Some(WindowConfig { width, height })) = (id, &self.window_config)
                {
                    window::resize(
                        id,
                        Size {
                            width: *width,
                            height: *height,
                        },
                    )
                // Initial startup: we maximize the screen in order to know the max usable screen area
                } else if let Some(id) = &self.window_id {
                    window::maximize(*id, true)
                } else {
                    Task::none()
                }
            }
            Message::WindowSize(monitor_size) => {
                let cloned_cfg = self.window_config.clone();
                match (cloned_cfg, &self.window_init, &self.window_id) {
                    // no previous screen size recorded && window maximized
                    (None, Some(false), Some(id)) => {
                        self.window_init = Some(true);
                        let mut batch = vec![window::maximize(*id, false)];
                        let new_size = if monitor_size.height >= 1200.0 {
                            let size = Size {
                                width: 1200.0,
                                height: 950.0,
                            };
                            batch.push(window::resize(*id, size));
                            size
                        } else {
                            batch.push(window::resize(*id, iced::window::Settings::default().size));
                            iced::window::Settings::default().size
                        };
                        self.window_config = Some(WindowConfig {
                            width: new_size.width,
                            height: new_size.height,
                        });
                        Task::batch(batch)
                    }
                    // we already have a record of the last window size and we update it
                    (Some(WindowConfig { width, height }), _, _) => {
                        if width != monitor_size.width || height != monitor_size.height {
                            if let Some(cfg) = &mut self.window_config {
                                cfg.width = monitor_size.width;
                                cfg.height = monitor_size.height;
                            }
                        }
                        Task::none()
                    }
                    // we ignore the first notification about initial window size it will always be
                    // the default one
                    _ => {
                        if self.window_init.is_none() {
                            self.window_init = Some(false);
                        }
                        Task::none()
                    }
                }
            }
            Message::CtrlC
            | Message::Event(iced::Event::Window(iced::window::Event::CloseRequested)) => {
                for (_, pane) in self.panes.iter_mut() {
                    pane.stop();
                }
                if let Some(window_config) = &self.window_config {
                    let path = GlobalSettings::path(&self.config.liana_directory);
                    if let Err(e) = GlobalSettings::update_window_config(&path, window_config) {
                        tracing::error!("Failed to update the window config: {e}");
                    }
                }
                iced::window::latest().and_then(iced::window::close)
            }
            Message::KeyPressed(Key::Tab(shift)) => {
                log::debug!("Tab pressed!");
                if shift {
                    focus_previous()
                } else {
                    focus_next()
                }
            }
            #[cfg(feature = "debugger")]
            Message::KeyPressed(Key::CtrlDPressed) => {
                self.ctrl_d_held = true;
                Task::none()
            }
            #[cfg(feature = "debugger")]
            Message::KeyPressed(Key::CtrlDReleased) => {
                self.ctrl_d_held = false;
                Task::none()
            }
            #[cfg(feature = "debugger")]
            Message::KeyPressed(Key::DebugNext) => {
                if self.ctrl_d_held {
                    self.debug_view = match self.debug_view {
                        None => Some((0, 0)),
                        Some((s, p)) => {
                            let last = self.debug_stacks[s].pages.len().saturating_sub(1);
                            Some((s, p.saturating_add(1).min(last)))
                        }
                    };
                }
                Task::none()
            }
            #[cfg(feature = "debugger")]
            Message::KeyPressed(Key::DebugPrev) => {
                if self.ctrl_d_held {
                    self.debug_view = self.debug_view.map(|(s, p)| (s, p.saturating_sub(1)));
                }
                Task::none()
            }
            #[cfg(feature = "debugger")]
            Message::KeyPressed(Key::DebugStackNext) => {
                if self.ctrl_d_held {
                    self.debug_view = self
                        .debug_view
                        .map(|(s, _)| ((s + 1) % self.debug_stacks.len(), 0));
                }
                Task::none()
            }
            #[cfg(feature = "debugger")]
            Message::KeyPressed(Key::DebugStackPrev) => {
                if self.ctrl_d_held {
                    self.debug_view = self.debug_view.map(|(s, _)| {
                        let prev = if s == 0 {
                            self.debug_stacks.len() - 1
                        } else {
                            s - 1
                        };
                        (prev, 0)
                    });
                }
                Task::none()
            }
            #[cfg(feature = "debugger")]
            Message::KeyPressed(Key::DebugClose) => {
                if self.ctrl_d_held {
                    self.debug_view = None;
                }
                Task::none()
            }
            Message::Fiat(FiatMessage::GetPriceResult(price)) => {
                if self
                    .global_cache
                    .pending_fiat_price_request(price.source(), price.currency())
                    != Some(&price.request)
                {
                    tracing::debug!(
                        "Ignoring fiat price result for {} from {} as it is not the last request",
                        price.currency(),
                        price.source(),
                    );
                    return Task::none();
                }
                match price.res.as_ref() {
                    Ok(res) => {
                        tracing::debug!(
                            "Fiat price request for {} from {} completed successfully: {:?}",
                            price.currency(),
                            price.source(),
                            res,
                        );
                    }
                    Err(e) => {
                        tracing::error!(
                            "Fiat price request for {} from {} returned error: {}",
                            price.currency(),
                            price.source(),
                            e
                        );
                    }
                }
                // Update the cache with the result even if there was an error.
                self.global_cache
                    .remove_fiat_price_request(price.source(), price.currency());
                self.global_cache.insert_fiat_price(price);
                Task::none()
            }
            Message::Fiat(FiatMessage::ListCurrenciesResult(
                pane_id,
                tab_id,
                source,
                instant,
                res,
            )) => {
                if let Ok(list) = res.as_ref() {
                    self.global_cache
                        .insert_currencies(source, instant, list.currencies.clone());
                }
                // Return the result to the tab even if there was an error.
                if let Some(pane) = self.panes.get_mut(pane_id) {
                    pane.update_tab_with_app_msg(
                        tab_id,
                        AppFiatMessage::ListCurrenciesResult(source, res),
                        &self.config,
                    )
                    .map(move |msg| Message::Pane(pane_id, msg))
                } else {
                    Task::none()
                }
            }
            Message::Pane(pane_id, pane::Message::View(pane::ViewMessage::SplitTab(i))) => {
                if let Some(p) = self.panes.get_mut(pane_id) {
                    if let Some(tab) = p.remove_tab(i) {
                        let result = self.panes.split(
                            pane_grid::Axis::Vertical,
                            pane_id,
                            pane::Pane::new_with_tab(tab.state),
                        );

                        if let Some((pane, _)) = result {
                            self.focus = Some(pane);
                        }
                    }
                }
                Task::none()
            }
            Message::Pane(pane_id, pane::Message::View(pane::ViewMessage::CloseTab(i))) => {
                if let Some(pane) = self.panes.get_mut(pane_id) {
                    let _ = pane
                        .update(
                            pane::Message::View(pane::ViewMessage::CloseTab(i)),
                            &self.config,
                        )
                        .map(move |msg| Message::Pane(pane_id, msg));
                    if pane.tabs.is_empty() {
                        self.panes.close(pane_id);
                        if self.focus == Some(pane_id) {
                            self.focus = None;
                        }
                    }
                }
                if !self.panes.iter().any(|(_, p)| !p.tabs.is_empty()) {
                    return iced::window::latest().and_then(iced::window::close);
                }
                Task::none()
            }
            // In case of wallet deletion, remove any tab where the wallet id is currently running.
            Message::Pane(p, pane::Message::Tab(_, tab::Message::Launch(msg)))
                if matches!(
                    msg.as_ref(),
                    launcher::Message::View(launcher::ViewMessage::OpenChangelog)
                ) =>
            {
                let changelog = self.config.changelog.and_then(|changelog| {
                    changelog::Changelog::new(&self.config.app_name, self.version, changelog)
                });
                if let (Some(pane), Some(changelog)) = (self.panes.get_mut(p), changelog) {
                    pane.open_changelog(changelog);
                }
                Task::none()
            }
            Message::Pane(p, pane::Message::Tab(t, tab::Message::Launch(msg))) => {
                let mut tasks = Vec::new();
                if let launcher::Message::View(launcher::ViewMessage::DeleteWallet(
                    launcher::DeleteWalletMessage::Confirm(wallet_id),
                )) = msg.as_ref()
                {
                    let mut panes_to_close = Vec::<pane_grid::Pane>::new();
                    for (id, pane) in self.panes.iter_mut() {
                        let tabs_to_close: Vec<usize> = pane
                            .tabs
                            .iter()
                            .enumerate()
                            .filter_map(|(i, tab)| {
                                if match &tab.state {
                                    tab::State::App(a) => a.wallet_id() == *wallet_id,
                                    tab::State::Loader(l) => {
                                        l.wallet_settings.wallet_id() == *wallet_id
                                    }
                                    tab::State::Upgrade(u) => u.wallet.wallet_id() == *wallet_id,
                                    _ => false,
                                } {
                                    Some(i)
                                } else {
                                    None
                                }
                            })
                            .collect();
                        for i in tabs_to_close {
                            pane.close_tab(i);
                        }
                        if pane.tabs.is_empty() {
                            panes_to_close.push(*id);
                        }
                    }
                    for id in panes_to_close {
                        self.panes.close(id);
                    }
                    for (&id, pane) in self.panes.iter() {
                        for tab in &pane.tabs {
                            if let tab::State::Launcher(l) = &tab.state {
                                let tab_id = tab.id;
                                tasks.push(l.reload().map(move |msg| {
                                    Message::Pane(
                                        id,
                                        pane::Message::Tab(
                                            tab_id,
                                            tab::Message::Launch(Box::new(msg)),
                                        ),
                                    )
                                }));
                            }
                        }
                    }
                }
                if let Some(pane) = self.panes.get_mut(p) {
                    tasks.push(
                        pane.update(
                            pane::Message::Tab(t, tab::Message::Launch(msg)),
                            &self.config,
                        )
                        .map(move |msg| Message::Pane(p, msg)),
                    );
                }
                Task::batch(tasks)
            }
            Message::Pane(i, msg) => {
                match msg {
                    // Handle ListCurrencies requests separately.
                    pane::Message::Tab(tab_id, tab::Message::Run(inner))
                        if matches!(
                            inner.as_ref(),
                            AppMessage::Fiat(AppFiatMessage::ListCurrencies(_))
                        ) =>
                    {
                        let AppMessage::Fiat(AppFiatMessage::ListCurrencies(source)) = *inner
                        else {
                            tracing::error!("Unexpected message type after unboxing");
                            return Task::none();
                        };
                        // If we already have a fresh list of currencies for this source, return it directly to the tab.
                        if let Some(fresh_list) = self.global_cache.fresh_currencies(source) {
                            tracing::debug!("Using cached currencies list for {}", source,);
                            if let Some(pane) = self.panes.get_mut(i) {
                                return pane
                                    .update_tab_with_app_msg(
                                        tab_id,
                                        AppFiatMessage::ListCurrenciesResult(
                                            source,
                                            Ok(ListCurrenciesResult {
                                                currencies: fresh_list.clone(),
                                            }),
                                        ),
                                        &self.config,
                                    )
                                    .map(move |msg| Message::Pane(i, msg));
                            }
                        } else {
                            tracing::debug!("Requesting list of currencies from {}", source);
                            return Task::perform(
                                async move {
                                    let client = PriceClient::default_from_source(source);
                                    (
                                        tab_id,
                                        source,
                                        Instant::now(),
                                        client.list_currencies().await,
                                    )
                                },
                                move |(tab_id, source, now, res)| {
                                    FiatMessage::ListCurrenciesResult(i, tab_id, source, now, res)
                                        .into()
                                },
                            );
                        }
                    }
                    _ => {
                        if let Some(pane) = self.panes.get_mut(i) {
                            return pane
                                .update(msg, &self.config)
                                .map(move |msg| Message::Pane(i, msg));
                        }
                    }
                }
                Task::none()
            }
            Message::Clicked(pane) => {
                self.focus = Some(pane);
                Task::none()
            }
            Message::Resized(pane_grid::ResizeEvent { split, ratio }) => {
                self.panes.resize(split, ratio);
                Task::none()
            }
            Message::Dragged(pane_grid::DragEvent::Dropped { pane, target }) => {
                if let pane_grid::Target::Pane(p, pane_grid::Region::Center) = target {
                    let (tabs, focused_tab) = if let Some(origin) = self.panes.get_mut(pane) {
                        (std::mem::take(&mut origin.tabs), origin.focused_tab)
                    } else {
                        (Vec::new(), 0)
                    };

                    if let Some(dest) = self.panes.get_mut(p) {
                        if !tabs.is_empty() {
                            dest.add_tabs(tabs, focused_tab);
                        }
                    }
                    self.panes.close(pane);
                    self.focus = Some(p);
                } else {
                    self.panes.drop(pane, target);
                }
                Task::none()
            }
            #[cfg(feature = "debugger")]
            Message::DebugNoOp => Task::none(),
            Message::Tick => {
                let mut tasks = vec![];

                // These are the required (source, currency) pairs for which the global price is stale.
                let mut stale_pairs = HashSet::<(PriceSource, Currency)>::new();
                // These are the tabs that need the cached global price.
                let mut need_cached = HashMap::<(pane_grid::Pane, usize), FiatPrice>::new();
                for (&pane_id, pane) in self.panes.iter() {
                    for tab in pane.tabs.iter() {
                        // Skip remote backend wallets — they fetch fiat via App::on_tick.
                        if tab
                            .wallet()
                            .is_some_and(|w| w.remote_backend_auth.is_some())
                        {
                            continue;
                        }
                        if let Some(sett) = tab
                            .wallet()
                            .and_then(|w| w.fiat_price_setting.as_ref())
                            .filter(|sett| sett.is_enabled)
                        {
                            if let Some(fresh_price) = self
                                .global_cache
                                .fresh_fiat_price(sett.source, sett.currency)
                            {
                                if !tab.cache().and_then(|c| c.fiat_price.as_ref()).is_some_and(
                                    |tab_price| tab_price.request == fresh_price.request,
                                ) {
                                    need_cached.insert((pane_id, tab.id), fresh_price.clone());
                                }
                            } else if self
                                .global_cache
                                .pending_fiat_price_request(sett.source, sett.currency)
                                .is_none()
                            {
                                stale_pairs.insert((sett.source, sett.currency));
                            }
                        }
                    }
                }
                for (source, currency) in stale_pairs {
                    let request = FiatPriceRequest::new(source, currency);
                    // Store request immediately to avoid multiple requests for the same pair.
                    self.global_cache.insert_fiat_price_request(request);
                    tasks.push(Task::perform(request.send_default(), |res| {
                        FiatMessage::GetPriceResult(res).into()
                    }));
                }
                for ((pane_id, tab_id), global_price) in need_cached {
                    if let Some(pane) = self.panes.get_mut(pane_id) {
                        // Return the cached global price to the tab.
                        tracing::debug!(
                            "Updating tab {} in pane {:?} with cached fiat price {:?}",
                            tab_id,
                            pane_id,
                            global_price
                        );
                        tasks.push(
                            pane.update_tab_with_app_msg(
                                tab_id,
                                AppFiatMessage::GetPriceResult(global_price, None),
                                &self.config,
                            )
                            .map(move |msg| Message::Pane(pane_id, msg)),
                        );
                    }
                }
                tasks.extend(
                    self.panes
                        .iter_mut()
                        .map(|(&id, p)| p.on_tick().map(move |msg| Message::Pane(id, msg))),
                );

                Task::batch(tasks)
            }
            _ => Task::none(),
        }
    }

    pub fn subscription(&self) -> Subscription<Message<M>> {
        let mut vec = vec![
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick),
            iced::event::listen_with(|event, status, _| match (&event, status) {
                (
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab),
                        modifiers,
                        ..
                    }),
                    event::Status::Ignored,
                ) => Some(Message::KeyPressed(Key::Tab(modifiers.shift()))),
                #[cfg(feature = "debugger")]
                (
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Character(c),
                        modifiers,
                        ..
                    }),
                    event::Status::Ignored,
                ) if modifiers.command() && c.as_str().eq_ignore_ascii_case("d") => {
                    Some(Message::KeyPressed(Key::CtrlDPressed))
                }
                #[cfg(feature = "debugger")]
                (
                    Event::Keyboard(keyboard::Event::KeyReleased {
                        key: iced::keyboard::Key::Character(c),
                        ..
                    }),
                    _,
                ) if c.as_str().eq_ignore_ascii_case("d") => {
                    Some(Message::KeyPressed(Key::CtrlDReleased))
                }
                #[cfg(feature = "debugger")]
                (
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowRight),
                        modifiers,
                        ..
                    }),
                    event::Status::Ignored,
                ) if modifiers.command() => Some(Message::KeyPressed(Key::DebugNext)),
                #[cfg(feature = "debugger")]
                (
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft),
                        modifiers,
                        ..
                    }),
                    event::Status::Ignored,
                ) if modifiers.command() => Some(Message::KeyPressed(Key::DebugPrev)),
                #[cfg(feature = "debugger")]
                (
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowDown),
                        modifiers,
                        ..
                    }),
                    event::Status::Ignored,
                ) if modifiers.command() => Some(Message::KeyPressed(Key::DebugStackNext)),
                #[cfg(feature = "debugger")]
                (
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowUp),
                        modifiers,
                        ..
                    }),
                    event::Status::Ignored,
                ) if modifiers.command() => Some(Message::KeyPressed(Key::DebugStackPrev)),
                #[cfg(feature = "debugger")]
                (
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                        modifiers,
                        ..
                    }),
                    event::Status::Ignored,
                ) if modifiers.command() => Some(Message::KeyPressed(Key::DebugClose)),
                (
                    iced::Event::Window(iced::window::Event::CloseRequested),
                    event::Status::Ignored,
                ) => Some(Message::Event(event)),
                (iced::Event::Window(iced::window::Event::Resized(size)), _) => {
                    Some(Message::WindowSize(*size))
                }
                _ => None,
            }),
        ];
        for (id, pane) in self.panes.iter() {
            vec.push(
                pane.subscription()
                    .with(*id)
                    .map(|(id, msg)| Message::Pane(id, msg)),
            );
        }
        Subscription::batch(vec).with_filter(|event| {
            matches!(
                event,
                iced::advanced::subscription::Event::Interaction {
                    event: iced::Event::Keyboard(_) | iced::Event::Window(_),
                    ..
                }
            )
        })
    }

    #[cfg(not(feature = "debugger"))]
    pub fn view(&self) -> Element<'_, Message<M>> {
        self.base_view()
    }

    #[cfg(feature = "debugger")]
    pub fn view(&self) -> Element<'_, Message<M>> {
        let base = self.base_view();
        match self.debug_view {
            Some((stack, page)) => {
                let overlay = debug::render_location(self.debug_stacks, stack, page)
                    .map(|_| Message::DebugNoOp);
                iced::widget::stack![base, overlay].into()
            }
            None => base,
        }
    }

    fn base_view(&self) -> Element<'_, Message<M>> {
        if self.panes.len() == 1 {
            if let Some((&id, pane)) = self.panes.iter().nth(0) {
                return Column::new()
                    .push(pane.tabs_menu_view().map(move |msg| Message::Pane(id, msg)))
                    .push(pane.view().map(move |msg| Message::Pane(id, msg)))
                    .into();
            }
        }

        let focus = self.focus;
        let pane_grid = pane_grid::PaneGrid::new(&self.panes, |id, pane, _| {
            let _is_focused = focus == Some(id);

            pane_grid::Content::new(pane.view().map(move |msg| Message::Pane(id, msg))).title_bar(
                pane_grid::TitleBar::new(
                    pane.tabs_menu_view().map(move |msg| Message::Pane(id, msg)),
                ),
            )
        })
        .spacing(10)
        .width(Length::Fill)
        .height(Length::Fill)
        .on_click(Message::Clicked)
        .on_drag(Message::Dragged)
        .on_resize(10, Message::Resized);

        Container::new(pane_grid)
            .style(liana_ui::theme::pane_grid::pane_grid_background)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    pub fn scale_factor(&self) -> f32 {
        1.0
    }
}

#[derive(Clone)]
pub struct Config {
    pub liana_directory: LianaDirectory,
    network: Option<bitcoin::Network>,
    app_name: String,
    changelog: Option<changelog::Source>,
}

impl Config {
    pub fn new(
        liana_directory: LianaDirectory,
        network: Option<bitcoin::Network>,
        app_name: String,
    ) -> Self {
        Self {
            liana_directory,
            network,
            app_name,
            changelog: None,
        }
    }

    /// Show the release notes of the running version, taken from this changelog, the first
    /// time this version is opened.
    pub fn with_changelog(mut self, changelog: changelog::Source) -> Self {
        self.changelog = Some(changelog);
        self
    }
}
