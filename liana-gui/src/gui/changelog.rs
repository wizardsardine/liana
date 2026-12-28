//! The release notes of the running version, shown in their own tab the first time this
//! version is opened.

use iced::widget::column;
use liana_ui::{
    component::{markdown, scrollable, text::new},
    spacing::VSpacing,
    widget::*,
};

use crate::{app::settings::global::GlobalSettings, dir::LianaDirectory, t};

const CONTENT_MAX_WIDTH: u32 = 800;
const CONTENT_PADDING: u16 = 40;

#[derive(Debug, Clone)]
pub enum Message {
    OpenUrl(String),
}

/// The release notes of an application, for all its versions.
#[derive(Debug, Clone, Copy)]
pub struct Source {
    /// A Markdown document with a second level heading by release, named after its version.
    pub text: &'static str,
    /// Where the relative links of the document lead.
    pub base_url: &'static str,
}

pub struct Changelog {
    title: String,
    base_url: &'static str,
    blocks: Vec<markdown::Block>,
}

/// The version without its pre-release suffix: "16.0" for "16.0-dev".
fn release(version: &str) -> &str {
    version.split('-').next().unwrap_or(version)
}

/// The notes of the given release: what is between its second level heading and the next one.
fn section<'a>(changelog: &'a str, version: &str) -> Option<&'a str> {
    let heading = format!("## {}", release(version));
    let mut lines = changelog.split_inclusive('\n');
    let mut offset = 0;
    for line in lines.by_ref() {
        offset += line.len();
        if line.trim_end() == heading {
            break;
        }
    }
    let notes = &changelog[offset..];
    let end = lines
        .take_while(|line| !line.starts_with("## "))
        .map(str::len)
        .sum();
    Some(notes[..end].trim()).filter(|notes| !notes.is_empty())
}

fn major_minor(version: &str) -> Option<(u32, u32)> {
    let (major, minor) = release(version).split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// Whether `current` is a later release than `previous`. A pre-release is not older than its
/// release. Versions we cannot compare are newer as soon as they differ.
fn is_newer(previous: &str, current: &str) -> bool {
    match (major_minor(previous), major_minor(current)) {
        (Some(previous), Some(current)) => current > previous,
        _ => previous != current,
    }
}

impl Changelog {
    /// The release notes of `version`, if the changelog has some.
    pub fn new(app_name: &str, version: &str, source: Source) -> Option<Self> {
        Some(Self {
            title: t!(
                "changelog-title",
                app = app_name,
                version = format!("v{version}")
            ),
            base_url: source.base_url,
            blocks: markdown::parse(section(source.text, version)?),
        })
    }

    /// Record `version` as the last one this installation ran, and return its release notes if
    /// it is the first time a version this recent is opened. A fresh installation gets none.
    pub fn on_start(
        directory: &LianaDirectory,
        app_name: &str,
        version: &str,
        source: Source,
    ) -> Option<Self> {
        let fresh = !directory.exists();
        if fresh {
            if let Err(e) = directory.init() {
                tracing::error!("Failed to create the data directory: {e}");
                return None;
            }
        }
        let previous = match GlobalSettings::update_version(
            &GlobalSettings::path(directory),
            app_name,
            version,
        ) {
            Ok(previous) => previous,
            Err(e) => {
                tracing::error!("Failed to record the running version: {e}");
                return None;
            }
        };
        if fresh || previous.is_some_and(|previous| !is_newer(&previous, version)) {
            return None;
        }
        Self::new(app_name, version, source)
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::OpenUrl(url) => {
                let url = if url.contains("://") {
                    url
                } else {
                    format!("{}{url}", self.base_url)
                };
                if let Err(e) = open::that_detached(&url) {
                    tracing::error!("Error opening '{}': {}", url, e);
                }
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let content = column![
            new::d2(&self.title),
            markdown::view(&self.blocks, Message::OpenUrl),
        ]
        .spacing(VSpacing::M)
        .max_width(CONTENT_MAX_WIDTH);
        scrollable::vertical(
            Container::new(content)
                .padding(CONTENT_PADDING)
                .center_x(iced::Length::Fill),
        )
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CHANGELOG;

    const NOTES: &str = "# Release notes\n\n## 16.0\n\nSixteen.\n\n### Features\n\n- One\n\n## 15.1\n\nFifteen one.\n\n## 15.0\n\nFifteen.\n";

    fn directory(name: &str) -> LianaDirectory {
        let path =
            std::env::temp_dir().join(format!("liana-changelog-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        LianaDirectory::new(path)
    }

    fn source(text: &'static str) -> Source {
        Source {
            text,
            base_url: "https://example.com/",
        }
    }

    fn shown_for(directory: &LianaDirectory, app_name: &str, version: &str) -> bool {
        Changelog::on_start(directory, app_name, version, source(NOTES)).is_some()
    }

    fn shown(directory: &LianaDirectory, version: &str) -> bool {
        shown_for(directory, "Liana", version)
    }

    #[test]
    fn release_section() {
        assert_eq!(
            section(NOTES, "16.0-dev"),
            Some("Sixteen.\n\n### Features\n\n- One")
        );
        assert_eq!(section(NOTES, "15.1"), Some("Fifteen one."));
        assert_eq!(section(NOTES, "15.0"), Some("Fifteen."));
        assert_eq!(section(NOTES, "15"), None);
        assert_eq!(section(NOTES, "17.0"), None);
    }

    #[test]
    fn running_version_has_release_notes() {
        assert!(Changelog::new("Liana", crate::VERSION, source(CHANGELOG)).is_some());
    }

    #[test]
    fn newer_version() {
        assert!(is_newer("15.0", "16.0"));
        assert!(is_newer("9.0", "10.0"));
        assert!(is_newer("16.0", "16.1"));
        assert!(is_newer("15.0", "16.0-dev"));
        assert!(!is_newer("16.0-dev", "16.0"));
        assert!(!is_newer("16.0", "16.0"));
        assert!(!is_newer("17.0", "16.0"));
        assert!(is_newer("unknown", "16.0"));
    }

    #[test]
    fn fresh_installation_shows_nothing() {
        let directory = directory("fresh");
        assert!(!shown(&directory, "15.0"));
        assert!(!shown(&directory, "15.0"));
        // Until it is upgraded, once.
        assert!(shown(&directory, "16.0"));
        assert!(!shown(&directory, "16.0"));
        // A downgrade shows nothing, but upgrading again does.
        assert!(!shown(&directory, "15.0"));
        assert!(shown(&directory, "16.0"));
        let _ = std::fs::remove_dir_all(directory.path());
    }

    #[test]
    fn applications_do_not_share_their_version() {
        let directory = directory("apps");
        directory.init().unwrap();
        assert!(shown_for(&directory, "Liana", "16.0"));
        // A lower version number, but of another application.
        assert!(shown_for(&directory, "Liana Business", "15.0"));
        assert!(!shown_for(&directory, "Liana", "16.0"));
        assert!(!shown_for(&directory, "Liana Business", "15.0"));
        let _ = std::fs::remove_dir_all(directory.path());
    }

    #[test]
    fn installation_without_recorded_version_shows_once() {
        let directory = directory("existing");
        directory.init().unwrap();
        assert!(shown(&directory, "16.0"));
        assert!(!shown(&directory, "16.0"));
        // No release notes for this version.
        assert!(!shown(&directory, "17.0"));
        let _ = std::fs::remove_dir_all(directory.path());
    }
}
