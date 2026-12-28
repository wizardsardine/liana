pub mod airgap;
pub mod app;
pub mod args;
pub mod backup;
pub mod daemon;
#[cfg(feature = "debugger")]
pub mod debug;
pub mod delete;
pub mod device;
pub mod dir;
pub mod download;
pub mod export;
pub mod gui;
pub mod help;
pub mod hw;
pub use liana_i18n::{self as i18n, t};
pub mod installer;
pub mod launcher;
pub mod loader;
pub mod logger;
pub mod node;
pub mod services;
pub mod signer;
pub mod utils;
pub mod view;
pub mod window;

pub const CHANGELOG: &str = include_str!("../../CHANGELOG.md");

/// Where the links of the changelogs relative to the repository root lead.
pub const REPOSITORY_URL: &str = "https://github.com/wizardsardine/liana/blob/master/";

pub const VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION_MAJOR"),
    ".",
    env!("CARGO_PKG_VERSION_MINOR"),
    "-dev"
);

#[cfg(test)]
mod tests {
    #[test]
    fn gui_version() {
        let gui_major: u32 = env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap();
        let lianad_major: u32 = lianad::VERSION.split('.').next().unwrap().parse().unwrap();
        assert!(gui_major >= lianad_major);
    }
}
