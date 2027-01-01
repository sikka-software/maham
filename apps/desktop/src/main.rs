#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

use eframe::egui;
use maham_engine::Engine;
use maham_ui::{version_is_newer, MahamApp, Platform, LATEST_RELEASE_API_URL};

/// Helper commands (curl, reg, powershell) are console programs. Without
/// `CREATE_NO_WINDOW`, launching one from this GUI process flashes a console
/// window and can steal focus from the app.
trait QuietCommand {
    fn quiet(&mut self) -> &mut Self;
}

impl QuietCommand for std::process::Command {
    fn quiet(&mut self) -> &mut Self {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            self.creation_flags(CREATE_NO_WINDOW);
        }
        self
    }
}

struct DesktopPlatform {
    initial_workspace: Option<PathBuf>,
    initial_task: Option<String>,
    initial_doc: Option<String>,
    initial_view: Option<String>,
    initial_location: Option<String>,
    initial_dashboard: bool,
    initial_quick_add: bool,
    active_workspace: Option<PathBuf>,
    /// Kept alive for the process lifetime; `None` where tray creation failed
    /// or is unsupported (macOS needs run-loop integration).
    tray: Option<tray_icon::TrayIcon>,
    tray_actions: std::sync::mpsc::Receiver<String>,
    /// Background update-check result channel and its in-flight flag. The
    /// check itself runs on a worker thread so the UI never blocks on curl.
    update_tx: std::sync::mpsc::Sender<Result<Option<String>, String>>,
    update_rx: std::sync::mpsc::Receiver<Result<Option<String>, String>>,
    update_in_flight: bool,
}

/// Creates the tray icon and menu, forwarding menu ids to `sender`.
#[cfg(not(target_os = "macos"))]
fn create_tray(_sender: std::sync::mpsc::Sender<String>) -> Option<tray_icon::TrayIcon> {
    use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIconBuilder};
    // Menu events are polled via `MenuEvent::receiver()` in `tray_action`.
    let open = MenuItem::with_id("maham-open", "Open Maham", true, None);
    let quick = MenuItem::with_id("maham-quick-add", "Quick add (Ctrl+Shift+M)", true, None);
    let quit = MenuItem::with_id("maham-quit", "Quit Maham", true, None);
    let menu = Menu::new();
    let _ = menu.append(&open);
    let _ = menu.append(&quick);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&quit);
    let icon_data = app_icon();
    let icon = Icon::from_rgba(icon_data.rgba, icon_data.width, icon_data.height).ok()?;
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Maham")
        .with_icon(icon)
        .build()
        .ok()
}

#[cfg(target_os = "macos")]
fn create_tray(_sender: std::sync::mpsc::Sender<String>) -> Option<tray_icon::TrayIcon> {
    None
}

/// Windows global quick-add hotkey (Ctrl+Shift+M) on its own message thread.
#[cfg(target_os = "windows")]
fn spawn_hotkey_thread(sender: std::sync::mpsc::Sender<String>) {
    std::thread::spawn(move || {
        #[repr(C)]
        struct Msg {
            hwnd: *mut std::ffi::c_void,
            message: u32,
            wparam: usize,
            lparam: isize,
            time: u32,
            pt: (i32, i32),
        }
        extern "system" {
            fn RegisterHotKey(hwnd: *mut std::ffi::c_void, id: i32, modifiers: u32, vk: u32)
                -> i32;
            fn GetMessageW(msg: *mut Msg, hwnd: *mut std::ffi::c_void, min: u32, max: u32) -> i32;
            fn TranslateMessage(msg: *const Msg) -> i32;
            fn DispatchMessageW(msg: *const Msg) -> isize;
        }
        const MOD_CONTROL: u32 = 0x0002;
        const MOD_SHIFT: u32 = 0x0001;
        const MOD_NOSAVE: u32 = 0x0004;
        const VK_M: u32 = 0x4D;
        const WM_HOTKEY: u32 = 0x0312;
        unsafe {
            if RegisterHotKey(
                std::ptr::null_mut(),
                1,
                MOD_CONTROL | MOD_SHIFT | MOD_NOSAVE,
                VK_M,
            ) == 0
            {
                return;
            }
            let mut msg = Msg {
                hwnd: std::ptr::null_mut(),
                message: 0,
                wparam: 0,
                lparam: 0,
                time: 0,
                pt: (0, 0),
            };
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY {
                    let _ = sender.send("maham-quick-add".to_owned());
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    });
}

#[cfg(not(target_os = "windows"))]
fn spawn_hotkey_thread(_sender: std::sync::mpsc::Sender<String>) {}

/// Current login-autostart state; `None` where unsupported.
fn launch_at_login_state() -> Option<bool> {
    #[cfg(target_os = "windows")]
    {
        let ok = std::process::Command::new("reg")
            .quiet()
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "Maham",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        Some(ok)
    }
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("osascript")
            .args([
                "-e",
                "tell application \"System Events\" to get the name of every login item",
            ])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        Some(text.split(',').any(|name| name.trim() == "Maham"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let path = autostart_desktop_path()?;
        Some(path.is_file())
    }
    #[cfg(not(any(target_os = "windows", unix)))]
    {
        None
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn autostart_desktop_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config/autostart/maham.desktop"))
}

/// Registers or removes login autostart; false on failure/unsupported.
fn set_launch_at_login_state(enabled: bool) -> bool {
    let Ok(executable) = std::env::current_exe() else {
        return false;
    };
    #[cfg(target_os = "windows")]
    {
        if enabled {
            std::process::Command::new("reg")
                .quiet()
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "Maham",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &format!("\"{}\"", executable.display()),
                    "/f",
                ])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|status| status.success())
                .unwrap_or(false)
        } else {
            std::process::Command::new("reg")
                .quiet()
                .args([
                    "delete",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "Maham",
                    "/f",
                ])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|status| status.success())
                .unwrap_or(false)
        }
    }
    #[cfg(target_os = "macos")]
    {
        let path = executable
            .display()
            .to_string()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        let script = if enabled {
            format!(
                "tell application \"System Events\" to make login item at end with properties {{name:\"Maham\", path:\"{path}\", hidden:false}}"
            )
        } else {
            "tell application \"System Events\" to delete (every login item whose name is \"Maham\")"
                .to_owned()
        };
        std::process::Command::new("osascript")
            .args(["-e", &script])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let Some(path) = autostart_desktop_path() else {
            return false;
        };
        if enabled {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(
                &path,
                format!(
                    "[Desktop Entry]\nType=Application\nName=Maham\nExec=\"{}\"\nTerminal=false\n",
                    executable.display()
                ),
            )
            .is_ok()
        } else {
            std::fs::remove_file(&path).is_ok() || !path.exists()
        }
    }
    #[cfg(not(any(target_os = "windows", unix)))]
    {
        let _ = enabled;
        false
    }
}

/// Extracts the first `"tag_name": "…"` value from a GitHub release payload.
fn latest_release_tag(payload: &str) -> Option<String> {
    let start = payload.find("\"tag_name\"")? + "\"tag_name\"".len();
    let rest = &payload[start..];
    let value_start = rest.find('"')? + 1;
    let rest = &rest[value_start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

fn check_for_updates_inner() -> Result<Option<String>, String> {
    let output = std::process::Command::new("curl")
        .quiet()
        .args([
            "-s",
            "--max-time",
            "10",
            "-H",
            "Accept: application/vnd.github+json",
            LATEST_RELEASE_API_URL,
        ])
        .output()
        .map_err(|err| format!("could not run curl: {err}"))?;
    if !output.status.success() {
        return Err("the update server could not be reached".to_owned());
    }
    let payload = String::from_utf8_lossy(&output.stdout);
    let tag = latest_release_tag(&payload)
        .ok_or_else(|| "unexpected response from the update server".to_owned())?;
    if version_is_newer(&tag, env!("CARGO_PKG_VERSION")) {
        Ok(Some(tag))
    } else {
        Ok(None)
    }
}

impl DesktopPlatform {
    fn spawn_window(&self, workspace: Option<&Path>, flag: &str, value: &str) -> bool {
        let workspace = workspace
            .map(Path::to_path_buf)
            .or_else(|| self.active_workspace.clone());
        let Some(workspace) = workspace else {
            return false;
        };
        let Ok(executable) = std::env::current_exe() else {
            return false;
        };
        std::process::Command::new(executable)
            .arg("--workspace")
            .arg(workspace)
            .arg(flag)
            .arg(value)
            .spawn()
            .is_ok()
    }

    fn spawn_dashboard_window(&self, workspace: Option<&Path>) -> bool {
        let workspace = workspace
            .map(Path::to_path_buf)
            .or_else(|| self.active_workspace.clone());
        let Some(workspace) = workspace else {
            return false;
        };
        let Ok(executable) = std::env::current_exe() else {
            return false;
        };
        std::process::Command::new(executable)
            .arg("--workspace")
            .arg(workspace)
            .arg("--dashboard")
            .spawn()
            .is_ok()
    }
}

/// Best-effort native notification via the OS shell; failures are silent.
fn notify_desktop(title: &str, body: &str) {
    #[cfg(target_os = "windows")]
    {
        let escape = |text: &str| {
            text.chars()
                .filter(|ch| *ch != '<' && *ch != '>')
                .map(|ch| {
                    if ch == '\'' {
                        "''".to_owned()
                    } else {
                        ch.to_string()
                    }
                })
                .collect::<String>()
        };
        let script = format!(
            "Import-Module Appx -ErrorAction SilentlyContinue; \
             $t=[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]; \
             $h=[Windows.UI.Notifications.ToastNotificationHistory,Windows.UI.Notifications,ContentType=WindowsRuntime]; \
             $x=[Windows.Data.Xml.Dom.XmlDocument,Windows.Data.Xml.Dom.XmlDocument,ContentType=WindowsRuntime]; \
             $d=$x::new(); $d.LoadXml(\"<toast><visual><binding template='ToastGeneric'><text>{}</text><text>{}</text></binding></visual></toast>\"); \
             $n=$t::CreateToastNotifier('com.maham.tasks'); $n.Show($t::ToastNotification::new($d))",
            escape(title),
            escape(body)
        );
        let _ = std::process::Command::new("powershell")
            .quiet()
            .args(["-NoProfile", "-Command", &script])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let escape = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
        let _ = std::process::Command::new("osascript")
            .args([
                "-e",
                &format!(
                    "display notification \"{}\" with title \"{}\"",
                    escape(body),
                    escape(title)
                ),
            ])
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("notify-send")
            .arg(title)
            .arg(body)
            .spawn();
    }
}

impl Platform for DesktopPlatform {
    fn supports_folder_picking(&self) -> bool {
        true
    }

    fn pick_workspace_folder(&mut self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choose a Maham workspace folder")
            .pick_folder()
    }

    fn pick_files(&mut self) -> Vec<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Attach files")
            .pick_files()
            .unwrap_or_default()
    }

    fn supports_file_export(&self) -> bool {
        true
    }

    fn pick_export_folder(&mut self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choose a folder for the export")
            .pick_folder()
    }

    fn reveal_in_file_manager(&mut self, path: &Path) -> bool {
        #[cfg(target_os = "windows")]
        {
            std::process::Command::new("explorer")
                .arg(path)
                .spawn()
                .is_ok()
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open").arg(path).spawn().is_ok()
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            std::process::Command::new("xdg-open")
                .arg(path)
                .spawn()
                .is_ok()
        }
    }

    fn open_external_url(&mut self, url: &str) -> bool {
        // Only http and https addresses reach the operating system.
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return false;
        }
        #[cfg(target_os = "windows")]
        {
            // Pass the address as one argument; `cmd /C start` would treat
            // query-string ampersands as command separators.
            std::process::Command::new("rundll32")
                .args(["url.dll,FileProtocolHandler"])
                .arg(url)
                .spawn()
                .is_ok()
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open").arg(url).spawn().is_ok()
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            std::process::Command::new("xdg-open")
                .arg(url)
                .spawn()
                .is_ok()
        }
    }

    fn open_local_path(&mut self, path: &Path) -> bool {
        #[cfg(target_os = "windows")]
        {
            // FileProtocolHandler hands the path to ShellExecute without a
            // shell, so an asset name with `&` cannot become another command.
            std::process::Command::new("rundll32")
                .args(["url.dll,FileProtocolHandler"])
                .arg(path)
                .spawn()
                .is_ok()
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open").arg(path).spawn().is_ok()
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            std::process::Command::new("xdg-open")
                .arg(path)
                .spawn()
                .is_ok()
        }
    }

    fn supports_text_save(&self) -> bool {
        true
    }

    fn save_text_file(&mut self, suggested_name: &str, contents: &str) -> Option<PathBuf> {
        let path = rfd::FileDialog::new()
            .set_title("Save bug report")
            .set_file_name(suggested_name)
            .add_filter("Text", &["txt"])
            .save_file()?;
        std::fs::write(&path, contents).ok()?;
        Some(path)
    }

    fn last_workspace(&mut self) -> Option<PathBuf> {
        self.initial_workspace.take().or_else(read_last_workspace)
    }

    fn remember_workspace(&mut self, path: &Path) {
        self.active_workspace = Some(path.to_path_buf());
        if let Some(file) = config_file() {
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(file, path.display().to_string());
        }
    }

    fn initial_task(&mut self) -> Option<String> {
        self.initial_task.take()
    }

    fn initial_doc(&mut self) -> Option<String> {
        self.initial_doc.take()
    }

    fn initial_view(&mut self) -> Option<String> {
        self.initial_view.take()
    }

    fn initial_location(&mut self) -> Option<String> {
        self.initial_location.take()
    }

    fn open_doc_window(&mut self, workspace: Option<&Path>, id: &str) -> bool {
        self.spawn_window(workspace, "--doc", id)
    }

    fn open_view_window(&mut self, workspace: Option<&Path>, view_id: &str) -> bool {
        self.spawn_window(workspace, "--view", view_id)
    }

    fn initial_dashboard(&mut self) -> bool {
        std::mem::take(&mut self.initial_dashboard)
    }

    fn open_dashboard_window(&mut self, workspace: Option<&Path>) -> bool {
        self.spawn_dashboard_window(workspace)
    }

    fn notify(&mut self, title: &str, body: &str) {
        notify_desktop(title, body);
    }

    fn supports_tray(&self) -> bool {
        self.tray.is_some()
    }

    fn tray_action(&mut self) -> Option<maham_ui::TrayAction> {
        use tray_icon::menu::MenuEvent;
        // Hotkey thread first, then tray-menu events.
        if let Ok(id) = self.tray_actions.try_recv() {
            return match id.as_str() {
                "maham-open" => Some(maham_ui::TrayAction::Open),
                "maham-quit" => Some(maham_ui::TrayAction::Quit),
                _ => Some(maham_ui::TrayAction::QuickAdd),
            };
        }
        match MenuEvent::receiver().try_recv() {
            Ok(event) => match event.id.0.as_str() {
                "maham-open" => Some(maham_ui::TrayAction::Open),
                "maham-quit" => Some(maham_ui::TrayAction::Quit),
                _ => Some(maham_ui::TrayAction::QuickAdd),
            },
            Err(_) => None,
        }
    }

    fn launch_at_login(&self) -> Option<bool> {
        launch_at_login_state()
    }

    fn set_launch_at_login(&mut self, enabled: bool) -> bool {
        set_launch_at_login_state(enabled)
    }

    fn supports_update_checks(&self) -> bool {
        true
    }

    fn begin_update_check(&mut self) {
        if self.update_in_flight {
            return;
        }
        self.update_in_flight = true;
        let sender = self.update_tx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(check_for_updates_inner());
        });
    }

    fn poll_update_check(&mut self) -> Option<Result<Option<String>, String>> {
        match self.update_rx.try_recv() {
            Ok(result) => {
                self.update_in_flight = false;
                Some(result)
            }
            Err(_) => None,
        }
    }

    fn initial_quick_add(&mut self) -> bool {
        std::mem::take(&mut self.initial_quick_add)
    }

    fn open_task_window(&mut self, workspace: Option<&Path>, key: &str) -> bool {
        self.spawn_window(workspace, "--task", key)
    }

    fn load_preferences(&mut self) -> Option<String> {
        std::fs::read_to_string(preferences_file()?).ok()
    }

    fn preferences_path(&self) -> Option<PathBuf> {
        preferences_file()
    }

    fn save_preferences(&mut self, json: &str) {
        if let Some(file) = preferences_file() {
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(file, json);
        }
    }
}

fn config_file() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(|dir| PathBuf::from(dir).join("Maham").join("workspace.txt"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|dir| PathBuf::from(dir).join("Library/Application Support/Maham/workspace.txt"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|dir| PathBuf::from(dir).join(".config")))
            .map(|dir| dir.join("maham").join("workspace.txt"))
    }
}

fn read_last_workspace() -> Option<PathBuf> {
    let file = config_file()?;
    let raw = std::fs::read_to_string(file).ok()?;
    let path = PathBuf::from(raw.trim());
    path.is_dir().then_some(path)
}

fn preferences_file() -> Option<PathBuf> {
    config_file().map(|file| file.with_file_name("preferences.json"))
}

fn app_icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icons/128x128.png");
    let image = image::load_from_memory(bytes)
        .expect("embedded app icon should be a valid PNG")
        .into_rgba8();
    let (width, height) = image.dimensions();
    egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Startup {
    workspace: Option<PathBuf>,
    task: Option<String>,
    doc: Option<String>,
    view: Option<String>,
    location: Option<String>,
    dashboard: bool,
    quick_add: bool,
}

/// Parses a `maham://` deep link into startup fields.
fn apply_deep_link(startup: &mut Startup, url: &str) {
    let rest = url.strip_prefix("maham://").unwrap_or(url);
    let rest = rest.trim_end_matches('/');
    if let Some(key) = rest.strip_prefix("task/") {
        startup.task = Some(key.to_owned());
    } else if let Some(id) = rest.strip_prefix("doc/") {
        startup.doc = Some(id.to_owned());
    } else if let Some(id) = rest.strip_prefix("view/") {
        startup.view = Some(id.to_owned());
    } else if let Some(key) = rest.strip_prefix("list/") {
        startup.location = Some(format!("list:{key}"));
    } else if let Some(name) = rest.strip_prefix("space/") {
        startup.location = Some(format!("space:{name}"));
    } else if rest == "dashboard" {
        startup.dashboard = true;
    } else if rest == "quick-add" || rest == "new-task" {
        startup.quick_add = true;
    }
}

/// Finds the workspace root for a task `.md` file and its task key.
/// Walks ancestors until a folder containing `tasks/` is found.
fn workspace_for_task_file(path: &Path) -> Option<(PathBuf, String)> {
    let stem = path.file_stem()?.to_str()?.to_owned();
    let mut dir = path.parent()?;
    loop {
        let tasks_dir = dir.join("tasks");
        if tasks_dir.is_dir() {
            if let Ok(relative) = path.strip_prefix(&tasks_dir) {
                let parts: Vec<&str> = relative
                    .components()
                    .filter_map(|component| component.as_os_str().to_str())
                    .collect();
                let key = if parts.len() <= 1 {
                    stem.clone()
                } else {
                    format!("{}/{stem}", parts[..parts.len() - 1].join("/"))
                };
                return Some((dir.to_path_buf(), key));
            }
            return Some((dir.to_path_buf(), stem));
        }
        dir = dir.parent()?;
    }
}

fn parse_startup_args<I: Iterator<Item = String>>(args: I) -> Startup {
    let mut startup = Startup::default();
    let mut iter = args;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--workspace" => {
                startup.workspace = iter.next().map(PathBuf::from).filter(|path| path.is_dir());
            }
            "--task" => startup.task = iter.next(),
            "--doc" => startup.doc = iter.next(),
            "--view" => startup.view = iter.next(),
            "--dashboard" => startup.dashboard = true,
            "--quick-add" => startup.quick_add = true,
            other if other.starts_with("maham://") => {
                apply_deep_link(&mut startup, other);
            }
            other if other.starts_with("file://") => {
                // When both file associations and deep links are registered,
                // the OS passes files as file:// URLs.
                let raw = other.strip_prefix("file://").unwrap_or(other);
                let decoded = raw.replace("%20", " ");
                let path = if cfg!(windows) && decoded.starts_with('/') {
                    decoded[1..].to_owned()
                } else {
                    decoded
                };
                let path = PathBuf::from(path);
                if path.is_dir() {
                    startup.workspace = Some(path);
                } else if path.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                {
                    if let Some((workspace, key)) = workspace_for_task_file(&path) {
                        startup.workspace = Some(workspace);
                        startup.task = Some(key);
                    }
                }
            }
            other if !other.starts_with('-') && startup.workspace.is_none() => {
                let path = PathBuf::from(other);
                if path.is_dir() {
                    startup.workspace = Some(path);
                } else if path.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                {
                    if let Some((workspace, key)) = workspace_for_task_file(&path) {
                        startup.workspace = Some(workspace);
                        startup.task = Some(key);
                    }
                }
            }
            _ => {}
        }
    }
    startup
}

fn main() -> eframe::Result<()> {
    let startup = parse_startup_args(std::env::args().skip(1));
    let Startup {
        workspace: initial_workspace,
        task: initial_task,
        doc: initial_doc,
        view: initial_view,
        location: initial_location,
        dashboard: initial_dashboard,
        quick_add: initial_quick_add,
    } = startup;
    let task_window = initial_task.is_some()
        || initial_doc.is_some()
        || initial_view.is_some()
        || initial_dashboard
        || initial_quick_add;
    let (tray_tx, tray_rx) = std::sync::mpsc::channel::<String>();
    spawn_hotkey_thread(tray_tx.clone());
    let tray = create_tray(tray_tx);

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if task_window { "Maham - Task" } else { "Maham" })
            .with_icon(app_icon())
            .with_inner_size(if task_window {
                [1000.0, 860.0]
            } else {
                [1280.0, 820.0]
            })
            .with_min_inner_size([720.0, 560.0])
            // ClickUp opens maximized; the reference capture is the 1920x1040
            // client area of a maximized window.
            .with_maximized(!task_window)
            // The app paints the ClickUp-style title and menu bars itself.
            .with_decorations(false)
            .with_app_id("com.maham.tasks"),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "Maham",
        native_options,
        Box::new(move |cc| {
            let (update_tx, update_rx) = std::sync::mpsc::channel();
            Ok(Box::new(MahamApp::new(
                cc,
                Engine::new(),
                Box::new(DesktopPlatform {
                    initial_workspace,
                    initial_task,
                    initial_doc,
                    initial_view,
                    initial_location,
                    initial_dashboard,
                    initial_quick_add,
                    active_workspace: None,
                    tray,
                    tray_actions: tray_rx,
                    update_tx,
                    update_rx,
                    update_in_flight: false,
                }),
            )))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_deep_links_and_flags() {
        let startup = parse_startup_args(
            ["maham", "--workspace", ".", "--task", "Work/Design/t1"]
                .iter()
                .map(|s| s.to_string()),
        );
        assert_eq!(startup.workspace, Some(PathBuf::from(".")));
        assert_eq!(startup.task.as_deref(), Some("Work/Design/t1"));

        let mut linked = Startup::default();
        apply_deep_link(&mut linked, "maham://doc/launch-notes");
        assert_eq!(linked.doc.as_deref(), Some("launch-notes"));
        apply_deep_link(&mut linked, "maham://list/Work/Design");
        assert_eq!(linked.location.as_deref(), Some("list:Work/Design"));
        apply_deep_link(&mut linked, "maham://view/abc-123");
        assert_eq!(linked.view.as_deref(), Some("abc-123"));
        apply_deep_link(&mut linked, "maham://quick-add");
        assert!(linked.quick_add);
        assert_eq!(
            latest_release_tag("{\"tag_name\":\"v0.6.0\",\"name\":\"x\"}").as_deref(),
            Some("v0.6.0")
        );
    }

    #[test]
    fn task_file_maps_to_workspace_and_key() {
        // Use a path under an existing `tasks/` tree (the lab scratch
        // workspace) so the ancestor walk finds its root without fixtures.
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/ui-lab/space-overview-workspace");
        if !root.join("tasks").is_dir() {
            return;
        }
        let file = root.join("tasks/Work/Design/t1.md");
        let (workspace, key) = workspace_for_task_file(&file).unwrap();
        assert_eq!(workspace, root);
        assert_eq!(key, "Work/Design/t1");
    }
}
