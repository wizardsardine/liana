//! Liana Business Library
//!
//! This library provides the `BusinessInstaller` component which implements
//! the `Installer` trait from liana-gui, enabling it to be used as an
//! installer within the liana-gui application.

// Re-export the main public API from business-installer
pub use business_installer::{BusinessInstaller, Message};

pub mod settings;
pub use settings::BusinessSettings;

pub const CHANGELOG: &str = include_str!("../CHANGELOG.md");

pub const VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION_MAJOR"),
    ".",
    env!("CARGO_PKG_VERSION_MINOR"),
    "-dev"
);

#[cfg(test)]
mod tests {
    use liana_gui::gui::changelog::{Changelog, Source};

    #[test]
    fn running_version_has_release_notes() {
        let source = Source {
            text: super::CHANGELOG,
            base_url: "",
        };
        assert!(Changelog::new("Liana Business", super::VERSION, source).is_some());
    }
}
