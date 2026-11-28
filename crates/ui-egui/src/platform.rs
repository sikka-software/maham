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

    fn last_workspace(&mut self) -> Option<PathBuf> {
        None
    }

    fn remember_workspace(&mut self, _path: &Path) {}
}

/// No-op platform used by the browser.
pub struct WebPlatform;

impl Platform for WebPlatform {}
