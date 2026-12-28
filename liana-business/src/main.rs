//! Liana Business - Policy Template Builder
//!
//! This application provides the full GUI experience for liana-business,
//! using the standard `GUI<I, S, M>` framework from liana-gui with
//! BusinessInstaller and BusinessSettings implementations.

#![windows_subsystem = "windows"]

use std::error::Error;

use iced::Size;

use liana::miniscript::bitcoin;
use liana_ui::{image, theme};

use business_installer::{BusinessInstaller, Message};
use liana_business::BusinessSettings;
use liana_gui::{
    app::settings::global::GlobalSettings,
    args::{args_to_config, parse_args},
    gui::{changelog, GUI},
    logger::parse_log_level,
    window::{create_app_settings, create_window_settings, load_initial_size},
};
use liana_i18n as i18n;

use liana_business::{CHANGELOG, VERSION};

/// Type alias for liana-business GUI.
///
/// This combines the BusinessInstaller (policy builder flow) with BusinessSettings
/// (wallet configuration without bitcoind) in the standard GUI framework.
pub type LianaBusiness = GUI<BusinessInstaller, BusinessSettings, Message>;

fn main() -> Result<(), Box<dyn Error>> {
    use bitcoin::Network::{Bitcoin, Signet};

    let _ = rustls::crypto::ring::default_provider().install_default();

    // Check if Signet is enabled via environment variable
    let signet_enabled = std::env::var("LIANA_BUSINESS_SIGNET")
        .map(|v| v == "1")
        .unwrap_or(false);

    // When LIANA_BUSINESS_SIGNET=1, default to Signet (no --signet flag needed)
    let default_network = if signet_enabled { Signet } else { Bitcoin };

    let available_networks: Vec<bitcoin::Network> = if signet_enabled {
        vec![Bitcoin, Signet]
    } else {
        vec![Bitcoin]
    };

    let args = parse_args(
        std::env::args().collect(),
        VERSION,
        &available_networks,
        Some(default_network),
    )?;

    let config = args_to_config(&args, Some(default_network), "Liana Business".into())?
        .with_changelog(changelog::Source {
            text: CHANGELOG,
            base_url: concat!(
                "https://github.com/wizardsardine/liana/blob/master/",
                "liana-business/"
            ),
        });
    let log_level = parse_log_level()?;
    i18n::init(GlobalSettings::load_locale(&GlobalSettings::path(
        &config.liana_directory,
    )));

    let settings = create_app_settings("LianaBusiness");
    let initial_size = load_initial_size(&config.liana_directory, Some(Size::new(1200.0, 800.0)));
    let mut window_settings = create_window_settings("LianaBusiness", initial_size);
    // Use business-specific app icon (blue instead of green)
    window_settings.icon = Some(image::liana_business_app_icon());

    if let Err(e) = iced::application(
        move || {
            LianaBusiness::new(
                (config.clone(), log_level, VERSION),
                #[cfg(feature = "debugger")]
                &[], // Pass liana-business debug stack later here
            )
        },
        LianaBusiness::update,
        LianaBusiness::view,
    )
    .title(LianaBusiness::title)
    .theme(|_: &_| theme::Theme::business())
    .scale_factor(LianaBusiness::scale_factor)
    .subscription(LianaBusiness::subscription)
    .settings(settings)
    // Required for the canvas spinner ring to render smoothly; iced has no
    // per-widget antialiasing toggle, so it must be enabled application-wide.
    .antialiasing(true)
    .window(window_settings)
    .run()
    {
        log::error!("{}", e);
        Err(format!("Failed to launch UI: {e}").into())
    } else {
        Ok(())
    }
}
