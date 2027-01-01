//! Thin egui frontend for Maham.
//!
//! This crate only renders engine state and dispatches [`maham_engine::Command`]s.
//! It never performs file or Git I/O itself.

mod app;
mod app_lock;
mod automations;
mod changelog;
mod columns;
mod dashboard;
mod doc_comments;
mod doc_covers;
mod doc_history;
mod doc_icons;
mod docs_format;
mod docs_media;
mod docs_slash;
mod duplicate;
mod editor;
mod folder_overview;
mod fonts;
mod formats;
mod gallery;
mod list_overview;
mod map;
mod markdown_format;
mod mind_map;
mod palette;
mod people;
mod platform;
mod selection_toolbar;
mod settings;
mod shortcuts;
mod space_overview;
mod statuses;
mod table;
mod tags;
mod task_types;
mod team;
#[cfg(test)]
mod text_bidi_tests;
mod theme;
mod whiteboards;
mod widgets;

pub use app::MahamApp;
pub use changelog::{version_is_newer, CURRENT_VERSION};
pub use platform::{
    Platform, TrayAction, WebPlatform, LATEST_RELEASE_API_URL, RELEASES_PAGE_URL,
};
pub use settings::Preferences;
