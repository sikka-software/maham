//! Background Git synchronization.
//!
//! The engine never runs Git on the UI thread. A sync is a short-lived worker
//! thread that shells out to the user's own `git` binary (so SSH keys, the
//! credential helper and GitHub CLI auth all just work) and reports back over
//! a channel.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use chrono::{DateTime, Utc};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GitStatus {
    #[default]
    Idle,
    Syncing,
    Synced,
    Error(String),
}

impl GitStatus {
    pub fn is_syncing(&self) -> bool {
        matches!(self, GitStatus::Syncing)
    }

    pub fn label(&self) -> &'static str {
        match self {
            GitStatus::Idle => "Not synced",
            GitStatus::Syncing => "Syncing…",
            GitStatus::Synced => "Synced",
            GitStatus::Error(_) => "Sync failed",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitRepoInfo {
    pub is_repo: bool,
    pub branch: Option<String>,
    pub remote: Option<String>,
}

impl GitRepoInfo {
    pub fn summary(&self) -> String {
        match (&self.branch, &self.remote) {
            (Some(branch), Some(remote)) => format!("{branch} → {remote}"),
            (Some(branch), None) => format!("{branch} · no remote"),
            (None, Some(remote)) => remote.clone(),
            (None, None) => "Git repository".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncReport {
    pub initialized: bool,
    pub committed: bool,
    pub files_changed: usize,
    pub pushed: bool,
    pub branch: Option<String>,
    pub remote: Option<String>,
}

impl SyncReport {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.initialized {
            parts.push("Initialized repository".to_owned());
        }
        if self.committed {
            let noun = if self.files_changed == 1 {
                "file"
            } else {
                "files"
            };
            parts.push(format!("Committed {} {noun}", self.files_changed));
        } else {
            parts.push("No changes to commit".to_owned());
        }
        if let Some(remote) = &self.remote {
            if self.pushed {
                parts.push(format!("pushed to {remote}"));
            }
        } else {
            parts.push("no remote configured".to_owned());
        }
        parts.join(" · ")
    }
}

struct WorkerOutcome {
    result: Result<SyncReport, String>,
    info: GitRepoInfo,
}

pub struct GitService {
    status: GitStatus,
    info: GitRepoInfo,
    last_sync: Option<DateTime<Utc>>,
    detail: Option<String>,
    rx: Option<Receiver<WorkerOutcome>>,
}

impl Default for GitService {
    fn default() -> Self {
        Self::new()
    }
}

impl GitService {
    pub fn new() -> Self {
        Self {
            status: GitStatus::Idle,
            info: GitRepoInfo::default(),
            last_sync: None,
            detail: None,
            rx: None,
        }
    }

    pub fn status(&self) -> &GitStatus {
        &self.status
    }

    pub fn info(&self) -> &GitRepoInfo {
        &self.info
    }

    pub fn last_sync(&self) -> Option<DateTime<Utc>> {
        self.last_sync
    }

    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }

    /// Forgets the previous workspace's repository and in-flight result.
    pub fn reset(&mut self, info: GitRepoInfo) {
        self.status = GitStatus::Idle;
        self.info = info;
        self.last_sync = None;
        self.detail = None;
        self.rx = None;
    }

    /// Starts a background sync. Returns an error only when a sync cannot be
    /// started; operation failures arrive later through [`GitService::poll`].
    pub fn sync(&mut self, workspace: PathBuf, commit_message: String) -> Result<(), String> {
        if self.status.is_syncing() {
            return Err("A sync is already in progress".to_owned());
        }

        #[cfg(target_arch = "wasm32")]
        {
            let _ = (workspace, commit_message);
            return Err("Git sync is only available in the desktop app".to_owned());
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::Builder::new()
                .name("maham-git-sync".to_owned())
                .spawn(move || {
                    let outcome = match run_sync(&workspace, &commit_message) {
                        Ok(report) => WorkerOutcome {
                            result: Ok(report),
                            info: detect_repo(&workspace),
                        },
                        Err(err) => WorkerOutcome {
                            result: Err(err),
                            info: detect_repo(&workspace),
                        },
                    };
                    let _ = tx.send(outcome);
                })
                .map_err(|err| format!("Could not start the Git worker: {err}"))?;

            self.rx = Some(rx);
            self.status = GitStatus::Syncing;
            self.detail = None;
            Ok(())
        }
    }

    /// Non-blocking pump for the background worker. Call once per frame.
    pub fn poll(&mut self) {
        let Some(rx) = self.rx.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(outcome) => {
                self.info = outcome.info;
                match outcome.result {
                    Ok(report) => {
                        self.status = GitStatus::Synced;
                        self.last_sync = Some(Utc::now());
                        self.detail = Some(report.summary());
                    }
                    Err(err) => {
                        self.status = GitStatus::Error(err.clone());
                        self.detail = Some(err);
                    }
                }
            }
            Err(TryRecvError::Empty) => {
                self.rx = Some(rx);
            }
            Err(TryRecvError::Disconnected) => {
                self.status = GitStatus::Error("The Git worker stopped unexpectedly".to_owned());
            }
        }
    }

    /// Detects a repository. On wasm this always returns the empty info.
    pub fn detect(workspace: &Path) -> GitRepoInfo {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = workspace;
            GitRepoInfo::default()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            detect_repo(workspace)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn detect_repo(workspace: &Path) -> GitRepoInfo {
    if !workspace.join(".git").exists() {
        return GitRepoInfo::default();
    }
    let branch = run_git(workspace, &["symbolic-ref", "--short", "HEAD"])
        .or_else(|_| run_git(workspace, &["rev-parse", "--abbrev-ref", "HEAD"]))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty() && value != "HEAD");
    let remote = run_git(workspace, &["remote"]).ok().and_then(|remotes| {
        let mut names: Vec<String> = remotes
            .lines()
            .map(|line| line.trim().to_owned())
            .filter(|line| !line.is_empty())
            .collect();
        names.sort_by_key(|name| if name == "origin" { 0 } else { 1 });
        names.into_iter().next()
    });
    GitRepoInfo {
        is_repo: true,
        branch,
        remote,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_sync(workspace: &Path, commit_message: &str) -> Result<SyncReport, String> {
    if !workspace.exists() {
        return Err("The workspace folder no longer exists".to_owned());
    }

    let initialized = if workspace.join(".git").exists() {
        false
    } else {
        run_git(workspace, &["init"])?;
        true
    };

    run_git(workspace, &["add", "-A", "--", "tasks"])?;

    let staged = run_git(workspace, &["diff", "--cached", "--name-only"]).unwrap_or_default();
    let files_changed = staged
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();

    let committed = if files_changed > 0 {
        let message = if commit_message.trim().is_empty() {
            "tasks: sync workspace"
        } else {
            commit_message.trim()
        };
        // A brand-new machine often has no Git identity yet. Use a local-only
        // fallback rather than mutating the user's global Git configuration.
        let has_name = run_git(workspace, &["config", "user.name"]).is_ok_and(|v| !v.is_empty());
        let has_email = run_git(workspace, &["config", "user.email"]).is_ok_and(|v| !v.is_empty());
        let mut args: Vec<&str> = Vec::new();
        if !has_name || !has_email {
            args.extend(["-c", "user.name=Maham", "-c", "user.email=maham@localhost"]);
        }
        args.extend(["commit", "-m", message]);
        run_git(workspace, &args)?;
        true
    } else {
        false
    };

    let remotes = run_git(workspace, &["remote"]).unwrap_or_default();
    let mut remote_names: Vec<String> = remotes
        .lines()
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    remote_names.sort_by_key(|name| if name == "origin" { 0 } else { 1 });
    let remote = remote_names.into_iter().next();

    let mut pushed = false;
    if let Some(remote_name) = &remote {
        let has_upstream = run_git(workspace, &["rev-parse", "--abbrev-ref", "@{u}"]).is_ok();
        if has_upstream {
            run_git(workspace, &["pull", "--rebase"])?;
            run_git(workspace, &["push"])?;
        } else {
            run_git(workspace, &["push", "-u", remote_name, "HEAD"])?;
        }
        pushed = true;
    }

    let info = detect_repo(workspace);
    Ok(SyncReport {
        initialized,
        committed,
        files_changed,
        pushed,
        branch: info.branch,
        remote,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn run_git(workspace: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = std::process::Command::new("git");
    command
        .current_dir(workspace)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true");

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Do not flash a console window for each Git invocation.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let output = command.output().map_err(|err| {
        format!("Could not run Git. Install Git and ensure it is on PATH ({err})")
    })?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = [stderr.trim(), stdout.trim()]
            .into_iter()
            .find(|part| !part.is_empty())
            .unwrap_or("Git returned a non-zero exit status");
        let detail = truncate(detail, 600);
        Err(format!("git {} failed: {detail}", args.join(" ")))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn truncate(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        value.to_owned()
    } else {
        let mut out: String = value.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn initializes_commits_and_reports_noop_on_second_run() {
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("git is not installed; skipping");
            return;
        }

        let dir = crate::test_support::tempdir();
        let tasks = dir.path().join("tasks");
        fs::create_dir_all(&tasks).unwrap();
        fs::write(tasks.join("note.md"), "hello").unwrap();

        let report = run_sync(dir.path(), "tasks: test sync").unwrap();
        assert!(report.initialized);
        assert!(report.committed);
        assert_eq!(report.files_changed, 1);
        assert!(dir.path().join(".git").exists());

        let second = run_sync(dir.path(), "tasks: test sync").unwrap();
        assert!(!second.initialized);
        assert!(!second.committed);
        assert_eq!(second.files_changed, 0);

        let log = run_git(dir.path(), &["log", "--oneline"]).unwrap();
        assert_eq!(log.lines().count(), 1);
    }

    #[test]
    fn detect_finds_repository_and_branch() {
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let dir = crate::test_support::tempdir();
        run_git(dir.path(), &["init"]).unwrap();
        let info = detect_repo(dir.path());
        assert!(info.is_repo);
        assert!(info.branch.is_some());
        assert!(info.remote.is_none());
    }
}
