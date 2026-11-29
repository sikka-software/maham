//! Locate the workspace an agent wants to work with.
//!
//! Resolution order is intentionally local: an explicit flag wins, then the
//! environment, then the nearest ancestor with a `tasks/` folder, then the
//! workspace remembered by the desktop app.

use std::path::{Path, PathBuf};

use crate::error::{CliError, Result};

pub fn resolve(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return validate(path, "--workspace");
    }

    if let Some(raw) = std::env::var_os("MAHAM_WORKSPACE") {
        let path = PathBuf::from(raw);
        return validate(&path, "MAHAM_WORKSPACE");
    }

    if let Ok(cwd) = std::env::current_dir() {
        if let Some(root) = find_workspace_root(&cwd) {
            return Ok(root);
        }
    }

    if let Some(path) = last_desktop_workspace() {
        return Ok(path);
    }

    Err(CliError::new(
        "No workspace found. Pass --workspace <path>, set MAHAM_WORKSPACE, \
         or run the command inside a folder that contains tasks/.",
    ))
}

fn validate(path: &Path, source: &str) -> Result<PathBuf> {
    if !path.is_dir() {
        return Err(CliError::new(format!(
            "{source} points to a folder that does not exist: {}",
            path.display()
        )));
    }
    std::fs::canonicalize(path).map_err(|error| {
        CliError::new(format!(
            "Could not resolve workspace {}: {error}",
            path.display()
        ))
    })
}

fn find_workspace_root(start: &Path) -> Option<PathBuf> {
    for ancestor in start.ancestors() {
        if ancestor.join("tasks").is_dir() {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

/// Mirrors the desktop shell's remembered-workspace file.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_nearest_workspace_ancestor() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/maham-test-tmp")
            .join(format!("cli-workspace-{}", std::process::id()));
        let root = base.join("workspace");
        let nested = root.join("tasks").join("Work");
        std::fs::create_dir_all(&nested).unwrap();

        let found = find_workspace_root(&nested).unwrap();
        assert_eq!(
            std::fs::canonicalize(&found).unwrap(),
            std::fs::canonicalize(&root).unwrap()
        );

        std::fs::remove_dir_all(&base).ok();
    }
}
