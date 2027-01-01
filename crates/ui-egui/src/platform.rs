//! Platform hooks supplied by the native and web shells.

use std::path::{Path, PathBuf};

/// GitHub API endpoint for the newest published Maham release.
pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/sikka-software/maham/releases/latest";

/// Release page for one tag, or the list when the tag is empty.
pub const RELEASES_PAGE_URL: &str = "https://github.com/sikka-software/maham/releases";

/// An action requested from the system tray menu or a global hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    /// Show/focus the main window.
    Open,
    /// Open a new-task draft (quick-add).
    QuickAdd,
    /// Quit the application.
    Quit,
}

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

    /// Whether this shell can write a task export to a local folder.
    fn supports_file_export(&self) -> bool {
        false
    }

    /// Picks the folder that receives a CSV or JSON task export.
    fn pick_export_folder(&mut self) -> Option<PathBuf> {
        None
    }

    /// Opens a folder in the operating system's file manager. Returns false
    /// when the shell has no file manager or the folder is not local.
    fn reveal_in_file_manager(&mut self, _path: &Path) -> bool {
        false
    }

    /// Opens an http or https address in the user's browser. The browser build
    /// returns false so the UI can explain that links are desktop-only.
    fn open_external_url(&mut self, _url: &str) -> bool {
        false
    }

    /// Hands a local file to the operating system's default application. The
    /// browser build returns false because there is no local file to open.
    fn open_local_path(&mut self, _path: &Path) -> bool {
        false
    }

    /// Whether the shell can write a generated text file chosen by the user.
    fn supports_text_save(&self) -> bool {
        false
    }

    /// Asks the user where to save generated text. Returns the saved path, or
    /// `None` when the picker was cancelled or the shell cannot save files.
    fn save_text_file(&mut self, _suggested_name: &str, _contents: &str) -> Option<PathBuf> {
        None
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

    /// A Doc id passed by the shell at startup (deep link / second window).
    fn initial_doc(&mut self) -> Option<String> {
        None
    }

    /// A saved-view id passed by the shell at startup.
    fn initial_view(&mut self) -> Option<String> {
        None
    }

    /// Encoded location passed at startup: `list:<key>` or `space:<name>`.
    fn initial_location(&mut self) -> Option<String> {
        None
    }

    /// Opens a Doc in a separate native window.
    fn open_doc_window(&mut self, _workspace: Option<&Path>, _id: &str) -> bool {
        false
    }

    /// Opens a saved view in a separate native window.
    fn open_view_window(&mut self, _workspace: Option<&Path>, _view_id: &str) -> bool {
        false
    }

    /// True when the shell was started as a Dashboard window (`--dashboard`).
    fn initial_dashboard(&mut self) -> bool {
        false
    }

    /// Opens the Dashboard in a separate native window.
    fn open_dashboard_window(&mut self, _workspace: Option<&Path>) -> bool {
        false
    }

    /// Shows a native OS notification (best effort; shells without one no-op).
    fn notify(&mut self, _title: &str, _body: &str) {}

    /// Whether this shell provides a system-tray icon.
    fn supports_tray(&self) -> bool {
        false
    }

    /// Polls for a tray-menu or global-hotkey action since the last frame.
    fn tray_action(&mut self) -> Option<TrayAction> {
        None
    }

    /// Whether the app is registered to launch at login; `None` when the
    /// shell cannot manage autostart.
    fn launch_at_login(&self) -> Option<bool> {
        None
    }

    /// Registers or removes the login autostart entry. Returns success.
    fn set_launch_at_login(&mut self, _enabled: bool) -> bool {
        false
    }

    /// Whether this shell can check the release channel for a newer version.
    fn supports_update_checks(&self) -> bool {
        false
    }

    /// Starts a background update check. Shells must never block the UI
    /// thread on the network: the desktop shell fetches on a worker thread
    /// and the browser shell with an async fetch, reporting the outcome
    /// through [`Platform::poll_update_check`].
    fn begin_update_check(&mut self) {}

    /// Takes a finished update check, if any. `Ok(Some(tag))` when a newer
    /// release exists, `Ok(None)` when this build is current, `Err` on
    /// failure. `None` means no check has finished yet.
    fn poll_update_check(&mut self) -> Option<Result<Option<String>, String>> {
        None
    }

    /// Whether applying an update means reloading the app (the browser
    /// build) rather than downloading a new build (the desktop shell).
    fn update_via_reload(&self) -> bool {
        false
    }

    /// Reloads the app so the latest release takes over. Returns false when
    /// this shell cannot reload in place.
    fn reload_for_update(&mut self) -> bool {
        false
    }

    /// True when the shell was started for quick-add (`--quick-add` or the
    /// global hotkey), so the app opens a new-task draft.
    fn initial_quick_add(&mut self) -> bool {
        false
    }

    /// Loaded at startup so theme and layout choices survive a restart.
    fn load_preferences(&mut self) -> Option<String> {
        None
    }

    /// The desktop preferences file, shown in Settings for recovery and
    /// diagnostics. Browser shells have no file and keep the default.
    fn preferences_path(&self) -> Option<PathBuf> {
        None
    }

    /// Called whenever preferences change.
    fn save_preferences(&mut self, _json: &str) {}
}

/// No-op platform used by the browser.
pub struct WebPlatform;

impl Platform for WebPlatform {}
