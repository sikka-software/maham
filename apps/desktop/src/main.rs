#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

use eframe::egui;
use maham_engine::Engine;
use maham_ui::{MahamApp, Platform};

struct DesktopPlatform {
    initial_workspace: Option<PathBuf>,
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

    fn last_workspace(&mut self) -> Option<PathBuf> {
        self.initial_workspace.take().or_else(read_last_workspace)
    }

    fn remember_workspace(&mut self, path: &Path) {
        if let Some(file) = config_file() {
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(file, path.display().to_string());
        }
    }

    fn load_preferences(&mut self) -> Option<String> {
        std::fs::read_to_string(preferences_file()?).ok()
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

fn main() -> eframe::Result<()> {
    let initial_workspace = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .filter(|path| path.is_dir());

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Maham")
            .with_icon(app_icon())
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([960.0, 600.0])
            // ClickUp opens maximized; the reference capture is the 1920x1040
            // client area of a maximized window.
            .with_maximized(true)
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
            Ok(Box::new(MahamApp::new(
                cc,
                Engine::new(),
                Box::new(DesktopPlatform { initial_workspace }),
            )))
        }),
    )
}
