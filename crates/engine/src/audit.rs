//! Local audit log.
//!
//! Every command that persists a task or workspace configuration change
//! appends one JSON object per line to `<workspace>/tasks/.maham-audit.jsonl`.
//! The log never leaves the machine and is not a replacement for Git history or
//! a server-side audit trail: it only records the commands this engine ran.
//!
//! The file is hidden, so the task scanner ignores it, and backups skip it
//! explicitly. It is bounded to [`MAX_AUDIT_ENTRIES`] lines; when an append
//! would exceed that, the oldest lines are dropped and the file is replaced
//! atomically through a temporary file.
//!
//! Clearing the log removes the whole file and deliberately does **not** record
//! a final "ClearAuditLog" entry. Clear means clear; the Settings confirmation
//! and the success toast are the only record of that action.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// File name inside `<workspace>/tasks/`.
pub const AUDIT_FILE: &str = ".maham-audit.jsonl";

/// Newest lines kept before the log is rewritten.
pub const MAX_AUDIT_ENTRIES: usize = 5000;

/// One recorded command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    /// UTC instant the command finished.
    pub at: DateTime<Utc>,
    /// Stable command name, such as `UpdateTask`.
    pub command: String,
    /// Short human-readable description.
    #[serde(default)]
    pub summary: String,
    /// Task key the command affected, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_key: Option<String>,
    /// Current person's name, or `Local user` when the registry is empty.
    #[serde(default = "local_actor")]
    pub actor: String,
    /// Field-level changes (`"status: To do → Done"`), when known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<String>,
}

fn local_actor() -> String {
    "Local user".to_owned()
}

/// Read filter for [`read_entries`]. An empty query matches everything.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditFilter {
    query: String,
}

impl AuditFilter {
    pub fn new(query: impl Into<String>) -> Self {
        Self {
            query: query.into().trim().to_owned(),
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn is_empty(&self) -> bool {
        self.query.is_empty()
    }

    /// Case-insensitive match against the command, actor, task key, and
    /// summary. Matching the summary lets a title find its entry even though
    /// the key is a slug.
    pub fn matches(&self, entry: &AuditEntry) -> bool {
        if self.query.is_empty() {
            return true;
        }
        let needle = self.query.to_lowercase();
        entry.command.to_lowercase().contains(&needle)
            || entry.actor.to_lowercase().contains(&needle)
            || entry
                .task_key
                .as_deref()
                .is_some_and(|key| key.to_lowercase().contains(&needle))
            || entry.summary.to_lowercase().contains(&needle)
    }
}

/// Health and size of the local audit file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditStatus {
    /// Absolute path of the file, for the desktop workspace. `None` in the
    /// browser build and in memory-only workspaces.
    pub path: Option<PathBuf>,
    /// Failed audit writes or reads since the workspace was opened.
    pub errors: usize,
    /// Number of unparsable lines skipped by the last status scan.
    pub malformed: usize,
    /// Number of parsed entries currently in the file.
    pub entries: usize,
    /// Most recent audit I/O error, kept for the Settings warning.
    pub last_error: Option<String>,
}

/// Builds a status snapshot from the engine's error counters and a full scan
/// of the file. Read errors are added to the counter instead of failing the
/// read API.
pub fn status(path: Option<PathBuf>, errors: usize, last_error: Option<String>) -> AuditStatus {
    let mut status = AuditStatus {
        path,
        errors,
        last_error,
        ..AuditStatus::default()
    };
    if let Some(path) = &status.path {
        match scan(path) {
            Ok(scan) => {
                status.entries = scan.entries;
                status.malformed = scan.malformed;
            }
            Err(err) => {
                status.errors += 1;
                if status.last_error.is_none() {
                    status.last_error = Some(err.to_string());
                }
            }
        }
    }
    status
}

/// Summary of a parsed audit file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AuditScan {
    pub entries: usize,
    pub malformed: usize,
}

/// Appends one entry, trimming to the newest [`MAX_AUDIT_ENTRIES`] lines when
/// needed. The trim path writes a temporary file and renames it over the log so
/// a reader never sees a half-written history.
pub fn append(path: &Path, entry: &AuditEntry) -> io::Result<()> {
    let line = serde_json::to_string(entry).map_err(io::Error::other)?;
    let existing = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err),
    };

    let old_lines = existing
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    if old_lines + 1 > MAX_AUDIT_ENTRIES {
        let skip = old_lines + 1 - MAX_AUDIT_ENTRIES;
        let mut contents = String::new();
        for line in existing
            .lines()
            .filter(|line| !line.trim().is_empty())
            .skip(skip)
        {
            contents.push_str(line);
            contents.push('\n');
        }
        contents.push_str(&line);
        contents.push('\n');
        return write_atomic(path, &contents);
    }

    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    if !existing.is_empty() && !existing.ends_with('\n') {
        file.write_all(b"\n")?;
    }
    file.write_all(line.as_bytes())?;
    file.write_all(b"\n")?;
    file.flush()
}

/// Reads entries newest first, skipping malformed and blank lines. `limit` is
/// the maximum number of matching entries returned; zero returns none.
pub fn read_entries(
    path: &Path,
    limit: usize,
    filter: Option<&AuditFilter>,
) -> io::Result<(Vec<AuditEntry>, usize)> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
        Err(err) => return Err(err),
    };

    let mut entries = Vec::new();
    let mut malformed = 0;
    if limit == 0 {
        return Ok((entries, malformed));
    }
    for line in contents.lines().rev() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<AuditEntry>(line) {
            Ok(entry) => {
                if filter.is_none_or(|filter| filter.matches(&entry)) {
                    entries.push(entry);
                    if entries.len() >= limit {
                        break;
                    }
                }
            }
            Err(_) => malformed += 1,
        }
    }
    Ok((entries, malformed))
}

/// Counts parsed and malformed lines without materializing the entries.
pub fn scan(path: &Path) -> io::Result<AuditScan> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(AuditScan::default());
        }
        Err(err) => return Err(err),
    };
    let mut scan = AuditScan::default();
    for line in contents.lines() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<AuditEntry>(line) {
            Ok(_) => scan.entries += 1,
            Err(_) => scan.malformed += 1,
        }
    }
    Ok(scan)
}

/// Removes the log. Missing files count as already clear.
pub fn clear(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

/// Raw JSONL for a user-requested export. A missing file is an empty export.
pub fn export_text(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Ok(contents) => Ok(contents),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(err),
    }
}

fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("maham-audit");
    let stamp = Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let temp = parent.join(format!(".{name}.{stamp}.tmp"));
    fs::write(&temp, contents)?;
    if let Err(err) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::command::Command;
    use crate::engine::Engine;
    use crate::model::TaskPatch;

    use super::*;

    fn workspace() -> tempfile::TempDir {
        crate::test_support::tempdir()
    }

    fn open(dir: &tempfile::TempDir) -> Engine {
        let mut engine = Engine::new();
        engine.open_workspace(dir.path().to_path_buf()).unwrap();
        engine
    }

    fn create(engine: &mut Engine, title: &str) -> String {
        engine
            .execute(Command::CreateTask {
                title: title.to_owned(),
                list: None,
            })
            .unwrap()
            .task
            .unwrap()
    }

    #[test]
    fn records_create_update_and_delete_with_actor_and_task_key() {
        let dir = workspace();
        let mut engine = open(&dir);
        let key = create(&mut engine, "Ship the audit log");

        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some("done".to_owned()),
                    ..TaskPatch::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::DeleteTask { key: key.clone() })
            .unwrap();

        let entries = engine.audit_entries(10, None);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].command, "DeleteTask");
        assert_eq!(entries[1].command, "UpdateTask");
        assert_eq!(entries[2].command, "CreateTask");
        assert!(entries
            .iter()
            .all(|entry| entry.task_key == Some(key.clone())));
        assert!(entries[0].summary.contains("Ship the audit log"));
        assert!(entries[1].summary.contains("Done"));
        assert!(entries[2].summary.contains("Ship the audit log"));
        assert_eq!(entries[0].actor, "You");
        assert!(engine.audit_path().unwrap().ends_with(AUDIT_FILE));
    }

    #[test]
    fn duplicate_with_options_records_one_command_for_the_copy() {
        let dir = workspace();
        let mut engine = open(&dir);
        let key = create(&mut engine, "Duplicate with options");
        let copy = engine
            .execute(Command::DuplicateTaskWithOptions {
                key,
                options: crate::model::DuplicateOptions {
                    include_subtasks: true,
                    include_comments: true,
                    ..Default::default()
                },
            })
            .unwrap()
            .task
            .unwrap();

        let entries = engine.audit_entries(10, None);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].command, "DuplicateTaskWithOptions");
        assert_eq!(entries[0].task_key, Some(copy));
        assert!(entries[0].summary.contains("Duplicate with options"));
    }

    #[test]
    fn actor_follows_the_current_person() {
        let dir = workspace();
        let mut engine = open(&dir);
        engine
            .execute(Command::UpdatePerson {
                id: "you".to_owned(),
                name: "Layla".to_owned(),
                email: String::new(),
                title: String::new(),
                color: "#4A9EFF".to_owned(),
            })
            .unwrap();
        create(&mut engine, "Assigned by Layla");

        let entries = engine.audit_entries(10, None);
        let created = entries
            .iter()
            .find(|entry| entry.command == "CreateTask")
            .unwrap();
        assert_eq!(created.actor, "Layla");
        // The profile update itself is attributed to the person who made it.
        let updated = entries
            .iter()
            .find(|entry| entry.command == "UpdatePerson")
            .unwrap();
        assert_eq!(updated.actor, "You");
    }

    #[test]
    fn read_only_commands_and_no_op_updates_are_not_recorded() {
        let dir = workspace();
        let mut engine = open(&dir);
        let key = create(&mut engine, "Leave no trace");
        assert_eq!(engine.audit_entries(10, None).len(), 1);

        engine.execute(Command::ListTrash).unwrap();
        engine.execute(Command::Refresh).unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch::default(),
            })
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    title: Some("Leave no trace".to_owned()),
                    ..TaskPatch::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::SetTaskArchived {
                key: key.clone(),
                archived: false,
            })
            .unwrap();
        engine
            .execute(Command::SetTaskParent { key, parent: None })
            .unwrap();

        assert_eq!(engine.audit_entries(10, None).len(), 1);
    }

    #[test]
    fn malformed_lines_are_skipped_and_entries_are_newest_first() {
        let dir = workspace();
        let engine = open(&dir);
        let path = engine.audit_path().unwrap();
        let old = AuditEntry {
            at: Utc::now(),
            command: "CreateTask".to_owned(),
            summary: "Created the old entry".to_owned(),
            task_key: None,
            actor: "You".to_owned(),
            changes: Vec::new(),
        };
        let new = AuditEntry {
            at: Utc::now(),
            command: "UpdateTask".to_owned(),
            summary: "Updated the new entry".to_owned(),
            task_key: Some("Tasks/entry".to_owned()),
            actor: "You".to_owned(),
            changes: Vec::new(),
        };
        fs::write(
            &path,
            format!(
                "{}\n{{\"not\":\"an entry\"}}\n\n{}\n",
                serde_json::to_string(&old).unwrap(),
                serde_json::to_string(&new).unwrap()
            ),
        )
        .unwrap();

        let entries = engine.audit_entries(10, None);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].command, "UpdateTask");
        assert_eq!(entries[1].command, "CreateTask");

        let status = engine.audit_status();
        assert_eq!(status.entries, 2);
        assert_eq!(status.malformed, 1);
        assert_eq!(status.errors, 0);
    }

    #[test]
    fn filter_matches_command_actor_task_and_summary() {
        let dir = workspace();
        let mut engine = open(&dir);
        create(&mut engine, "Filter me");

        assert_eq!(
            engine
                .audit_entries(10, Some(&AuditFilter::new("createtask")))
                .len(),
            1
        );
        assert_eq!(
            engine
                .audit_entries(10, Some(&AuditFilter::new("you")))
                .len(),
            1
        );
        assert_eq!(
            engine
                .audit_entries(10, Some(&AuditFilter::new("filter me")))
                .len(),
            1
        );
        assert!(engine
            .audit_entries(10, Some(&AuditFilter::new("no such thing")))
            .is_empty());
    }

    #[test]
    fn keeps_the_newest_5000_lines() {
        let dir = workspace();
        let mut engine = open(&dir);
        let path = engine.audit_path().unwrap();
        let mut contents = String::new();
        for index in 0..MAX_AUDIT_ENTRIES {
            let entry = AuditEntry {
                at: Utc::now(),
                command: format!("Old{index}"),
                summary: "oldest".to_owned(),
                task_key: None,
                actor: "You".to_owned(),
                changes: Vec::new(),
            };
            contents.push_str(&serde_json::to_string(&entry).unwrap());
            contents.push('\n');
        }
        fs::write(&path, contents).unwrap();

        create(&mut engine, "Newest entry");

        let raw = fs::read_to_string(&path).unwrap();
        assert_eq!(raw.lines().count(), MAX_AUDIT_ENTRIES);
        assert!(!raw.contains("\"command\":\"Old0\""));
        assert!(raw.contains("\"command\":\"Old4999\""));
        assert!(raw.contains("CreateTask"));
        let entries = engine.audit_entries(1, None);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, "CreateTask");
    }

    #[test]
    fn audit_log_survives_reopening_the_workspace() {
        let dir = workspace();
        let key = {
            let mut engine = open(&dir);
            create(&mut engine, "Persist this entry")
        };
        let mut reopened = open(&dir);
        let entries = reopened.audit_entries(10, None);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, "CreateTask");
        assert_eq!(entries[0].task_key.as_deref(), Some(key.as_str()));
        reopened.execute(Command::Refresh).unwrap();
        assert_eq!(reopened.tasks().len(), 1);
    }

    #[test]
    fn a_failed_audit_write_does_not_break_the_command() {
        let dir = workspace();
        let mut engine = open(&dir);
        let path = engine.audit_path().unwrap();
        fs::create_dir_all(&path).unwrap();

        let outcome = engine.execute(Command::CreateTask {
            title: "Still created".to_owned(),
            list: None,
        });
        assert!(outcome.is_ok());
        assert_eq!(engine.tasks().len(), 1);
        assert!(engine.audit_entries(10, None).is_empty());

        let status = engine.audit_status();
        assert!(status.errors >= 1);
        assert!(status.last_error.is_some());
    }

    #[test]
    fn clearing_removes_the_log_and_is_not_recorded() {
        let dir = workspace();
        let mut engine = open(&dir);
        create(&mut engine, "Clear me");
        assert_eq!(engine.audit_entries(10, None).len(), 1);

        engine.execute(Command::ClearAuditLog).unwrap();
        assert!(engine.audit_entries(10, None).is_empty());
        assert!(!engine.audit_path().unwrap().exists());
        assert_eq!(engine.audit_status().entries, 0);
    }

    #[test]
    fn audit_file_is_not_scanned_backed_up_or_exported() {
        let dir = workspace();
        let mut engine = open(&dir);
        create(&mut engine, "Keep the audit file out");
        assert!(engine.audit_path().unwrap().is_file());

        engine.execute(Command::CreateBackup).unwrap();
        let backups = engine.backups().unwrap();
        assert_eq!(backups.len(), 1);
        assert!(!backups[0].path.join("tasks").join(AUDIT_FILE).exists());
        assert_eq!(backups[0].task_count, 1);

        let destination = dir.path().join("export");
        engine
            .execute(Command::ExportTasks {
                destination: destination.clone(),
                format: crate::backup::ExportFormat::Json,
            })
            .unwrap();
        let export = fs::read_dir(&destination)
            .unwrap()
            .flatten()
            .find(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            .unwrap();
        let raw = fs::read_to_string(export.path()).unwrap();
        assert!(!raw.contains("CreateTask"));
        assert!(!raw.contains(AUDIT_FILE));
    }
}
