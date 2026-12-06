#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

use eframe::egui;
use maham_engine::Engine;
use maham_ui::{MahamApp, Platform};

struct DesktopPlatform {
    initial_workspace: Option<PathBuf>,
    initial_task: Option<String>,
    active_workspace: Option<PathBuf>,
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

    fn open_task_window(&mut self, workspace: Option<&Path>, key: &str) -> bool {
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
            .arg("--task")
            .arg(key)
            .spawn()
            .is_ok()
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

fn parse_args() -> (Option<PathBuf>, Option<String>) {
    let mut workspace = None;
    let mut task = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--workspace" => {
                workspace = args.next().map(PathBuf::from).filter(|path| path.is_dir());
            }
            "--task" => task = args.next(),
            other if !other.starts_with('-') && workspace.is_none() => {
                workspace = Some(PathBuf::from(other)).filter(|path| path.is_dir());
            }
            _ => {}
        }
    }
    (workspace, task)
}

fn main() -> eframe::Result<()> {
    let (initial_workspace, initial_task) = parse_args();
    let task_window = initial_task.is_some();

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
            Ok(Box::new(MahamApp::new(
                cc,
                Engine::new(),
                Box::new(DesktopPlatform {
                    initial_workspace,
                    initial_task,
                    active_workspace: None,
                }),
            )))
        }),
    )
}
