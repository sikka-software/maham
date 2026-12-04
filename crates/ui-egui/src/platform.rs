//! Platform hooks supplied by the native and web shells.

use std::path::{Path, PathBuf};

/// Things only a host shell can do. The UI never links against `rfd` or browser
/// APIs directly.
pub trait Platform: 'static {
    fn supports_folder_picking(&self) -> bool {
        false
    }

    fn pick_workspace_folder(&mut self) -> Option<PathBuf> {
        None
    }

    /// Native shells pick local files for task attachments.
    fn pick_files(&mut self) -> Vec<PathBuf> {
        Vec::new()
    }

    fn last_workspace(&mut self) -> Option<PathBuf> {
        None
    }

    fn remember_workspace(&mut self, _path: &Path) {}

    /// A task key passed by the shell at startup, for task windows.
    fn initial_task(&mut self) -> Option<String> {
        None
    }

    /// Opens a task in a separate native window. Returns false when the shell
    /// cannot create one.
    fn open_task_window(&mut self, _workspace: Option<&Path>, _key: &str) -> bool {
        false
    }

    /// Loaded at startup so theme and layout choices survive a restart.
    fn load_preferences(&mut self) -> Option<String> {
        None
    }

    /// Called whenever preferences change.
    fn save_preferences(&mut self, _json: &str) {}
}

/// No-op platform used by the browser.
pub struct WebPlatform;

impl Platform for WebPlatform {}
