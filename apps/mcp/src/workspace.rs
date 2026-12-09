//! Resolve the workspace for the MCP server.
//!
//! Resolution matches the CLI: explicit `--workspace`, `MAHAM_WORKSPACE`, the
//! nearest ancestor with a `tasks/` folder, then the desktop app's remembered
//! workspace.

use std::path::{Path, PathBuf};

pub fn resolve(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return validate(path);
    }
    if let Some(raw) = std::env::var_os("MAHAM_WORKSPACE") {
        return validate(&PathBuf::from(raw));
    }
    if let Ok(cwd) = std::env::current_dir() {
        if let Some(root) = find_workspace_root(&cwd) {
            return Some(root);
        }
    }
    last_desktop_workspace()
}

fn validate(path: &Path) -> Option<PathBuf> {
    path.is_dir()
        .then(|| std::fs::canonicalize(path).ok())
        .flatten()
}

fn find_workspace_root(start: &Path) -> Option<PathBuf> {
    for ancestor in start.ancestors() {
        if ancestor.join("tasks").is_dir() {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

fn last_desktop_workspace() -> Option<PathBuf> {
    let raw = std::fs::read_to_string(config_file()?).ok()?;
    let path = PathBuf::from(raw.trim());
    path.is_dir().then_some(path)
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
