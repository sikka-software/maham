//! Workspace backups and task exports.
//!
//! A backup is a plain copy of `tasks/` under `.maham-backups/` in the
//! workspace folder. Copies are staged in a hidden temporary folder and only
//! renamed into place once every file has been written, so an interrupted copy
//! never looks like a usable backup. The trash and the local audit log are not
//! copied; Docs page history lives under `tasks/.maham-docs/.history` and is
//! included with the rest of the Docs folder.
//!
//! Exports flatten live tasks into a CSV or JSON file. Archived tasks are
//! included (flagged in the `Archived` column) because they are still part of
//! the workspace; the trash is never exported.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};
use serde_json::{Map, Value};

use crate::audit::AUDIT_FILE;
use crate::model::{list_folder, list_name, list_space, FieldValue, Task};
use crate::store::StoreError;
use crate::view::FieldDef;

/// Hidden folder holding snapshots of `tasks/`, next to the tasks folder.
pub const BACKUP_DIR: &str = ".maham-backups";
/// How many completed backups are kept; older ones are removed by name.
pub const MAX_BACKUPS: usize = 10;
/// Deleted tasks are never part of a backup.
const TRASH_DIR: &str = ".maham-trash";
/// Backup copies are built here before they are renamed into place.
const STAGING_PREFIX: &str = ".tmp-";
/// `yyyyMMdd-HHmmss`, the folder name of a completed backup.
const BACKUP_NAME_LEN: usize = 15;
const STAMP_FORMAT: &str = "%Y%m%d-%H%M%S";

/// One completed workspace backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupInfo {
    /// Folder name, also the timestamp of the copy.
    pub name: String,
    /// Absolute path of the backup folder.
    pub path: PathBuf,
    /// Local time encoded in the folder name.
    pub created_at: Option<DateTime<Utc>>,
    /// Markdown task files in the copy, excluding Docs and hidden metadata.
    pub task_count: usize,
    /// Total size of the copy, including config, Docs, and assets.
    pub size_bytes: u64,
}

/// File formats available for a task export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportFormat {
    #[default]
    Csv,
    Json,
}

impl ExportFormat {
    pub const ALL: [Self; 2] = [Self::Csv, Self::Json];

    pub fn label(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Json => "JSON",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }
}

/// The hidden backup folder for a workspace.
pub fn default_backup_dir(root: &Path) -> PathBuf {
    root.join(BACKUP_DIR)
}

/// Lists completed backups, newest first. Staging and unrelated folders are
/// ignored so a failed copy never appears in the list.
pub fn list_backups(root: &Path) -> Result<Vec<BackupInfo>, StoreError> {
    let dir = default_backup_dir(root);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(StoreError::io(dir.display().to_string(), err)),
    };

    let mut backups = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !is_backup_name(name) || !path.is_dir() {
            continue;
        }
        backups.push(backup_info(name, &path));
    }
    backups.sort_by(|a, b| b.name.cmp(&a.name));
    Ok(backups)
}

/// Copies `tasks/` into a new timestamped backup and prunes older copies.
pub fn create_backup(root: &Path, stamp: &str) -> Result<BackupInfo, StoreError> {
    let tasks_dir = root.join("tasks");
    if !tasks_dir.is_dir() {
        return Err(StoreError::Unsupported(
            "This workspace has no tasks folder".to_owned(),
        ));
    }

    let dir = default_backup_dir(root);
    fs::create_dir_all(&dir).map_err(|err| StoreError::io(dir.display().to_string(), err))?;
    clean_staging(&dir);
    let name = unique_backup_name(&dir, stamp)?;

    stage_backup(&dir, &name, |staging| {
        copy_tasks_tree(&tasks_dir, &staging.join("tasks"))
    })?;
    prune_backups(&dir);

    let path = dir.join(&name);
    Ok(backup_info(&name, &path))
}

/// Writes live tasks to `<destination>/maham-tasks-<stamp>.<ext>`.
pub fn export_tasks(
    tasks: &[Task],
    fields: &[FieldDef],
    destination: &Path,
    format: ExportFormat,
    stamp: &str,
) -> Result<PathBuf, StoreError> {
    if destination.as_os_str().is_empty() {
        return Err(StoreError::Unsupported(
            "Choose a folder for the export".to_owned(),
        ));
    }
    fs::create_dir_all(destination)
        .map_err(|err| StoreError::io(destination.display().to_string(), err))?;

    let contents = match format {
        ExportFormat::Csv => export_csv(tasks, fields),
        ExportFormat::Json => export_json(tasks, fields)?,
    };
    let path = unique_export_path(destination, stamp, format.extension());
    fs::write(&path, contents).map_err(|err| StoreError::io(path.display().to_string(), err))?;
    Ok(path)
}

/// Builds the CSV document, including a header row.
fn export_csv(tasks: &[Task], fields: &[FieldDef]) -> String {
    const HEADERS: [&str; 14] = [
        "Key",
        "Space",
        "Folder",
        "List",
        "Title",
        "Status",
        "Priority",
        "Due",
        "Start",
        "Assignees",
        "Tags",
        "Created",
        "Updated",
        "Archived",
    ];
    let custom = custom_columns(fields);

    let mut lines = Vec::with_capacity(tasks.len() + 1);
    let mut header: Vec<String> = HEADERS.iter().map(|header| (*header).to_owned()).collect();
    header.extend(custom.iter().map(|column| column.header.clone()));
    lines.push(
        header
            .iter()
            .map(|value| csv_escape(value))
            .collect::<Vec<_>>()
            .join(","),
    );

    for task in tasks {
        let mut row = base_columns(task);
        for column in &custom {
            row.push(
                task.fields
                    .get(&column.id)
                    .map(field_value_text)
                    .unwrap_or_default(),
            );
        }
        lines.push(
            row.iter()
                .map(|value| csv_escape(value))
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    lines.join("\n")
}

/// Builds a JSON array with one object per task. Custom fields are flattened
/// onto the task object, matching the CSV columns.
fn export_json(tasks: &[Task], fields: &[FieldDef]) -> Result<String, StoreError> {
    let custom = custom_columns(fields);
    let rows: Vec<Value> = tasks
        .iter()
        .map(|task| {
            let mut object = Map::new();
            object.insert("key".to_owned(), Value::String(task.key()));
            object.insert(
                "space".to_owned(),
                Value::String(list_space_of(task).to_owned()),
            );
            object.insert(
                "folder".to_owned(),
                Value::String(list_folder_of(task).to_owned()),
            );
            object.insert(
                "list".to_owned(),
                Value::String(list_name_of(task).to_owned()),
            );
            object.insert("title".to_owned(), Value::String(task.title.clone()));
            object.insert("status".to_owned(), Value::String(status_label(task)));
            object.insert(
                "priority".to_owned(),
                Value::String(task.priority.as_str().to_owned()),
            );
            object.insert("due".to_owned(), date_value(task.due_date));
            object.insert("start".to_owned(), date_value(task.start_date));
            object.insert("assignees".to_owned(), string_array(&task.assignees));
            object.insert("tags".to_owned(), string_array(&task.tags));
            object.insert("created".to_owned(), timestamp_value(task.created_at));
            object.insert("updated".to_owned(), timestamp_value(updated_at(task)));
            object.insert("archived".to_owned(), Value::Bool(task.archived));
            for column in &custom {
                let value = task
                    .fields
                    .get(&column.id)
                    .map(field_value_json)
                    .unwrap_or(Value::Null);
                object.insert(column.header.clone(), value);
            }
            Value::Object(object)
        })
        .collect();
    serde_json::to_string_pretty(&rows).map_err(|err| StoreError::Parse {
        path: "task export".to_owned(),
        message: err.to_string(),
    })
}

/// One custom field column. Headers are made unique and never shadow a fixed
/// CSV column, so flattened data stays unambiguous.
struct ExportColumn {
    id: String,
    header: String,
}

fn custom_columns(fields: &[FieldDef]) -> Vec<ExportColumn> {
    let mut used: BTreeSet<String> = [
        "key",
        "space",
        "folder",
        "list",
        "title",
        "status",
        "priority",
        "due",
        "start",
        "assignees",
        "tags",
        "created",
        "updated",
        "archived",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let mut columns = Vec::new();
    for field in fields {
        let base = match field.name.trim() {
            "" => field.id.trim(),
            name => name,
        };
        let base = if base.is_empty() {
            field.id.as_str()
        } else {
            base
        };
        let mut header = base.to_owned();
        let mut suffix = 2;
        while !used.insert(header.to_lowercase()) {
            header = format!("{base} ({suffix})");
            suffix += 1;
        }
        columns.push(ExportColumn {
            id: field.id.clone(),
            header,
        });
    }
    columns
}

fn base_columns(task: &Task) -> Vec<String> {
    vec![
        task.key(),
        list_space_of(task).to_owned(),
        list_folder_of(task).to_owned(),
        list_name_of(task).to_owned(),
        task.title.clone(),
        status_label(task),
        task.priority.as_str().to_owned(),
        task.due_date
            .map(|date| date.format("%Y-%m-%d").to_string())
            .unwrap_or_default(),
        task.start_date
            .map(|date| date.format("%Y-%m-%d").to_string())
            .unwrap_or_default(),
        task.assignees.join(", "),
        task.tags.join(", "),
        format_timestamp(task.created_at),
        format_timestamp(updated_at(task)),
        task.archived.to_string(),
    ]
}

fn list_space_of(task: &Task) -> &str {
    task.list.as_deref().and_then(list_space).unwrap_or("")
}

fn list_folder_of(task: &Task) -> &str {
    task.list.as_deref().and_then(list_folder).unwrap_or("")
}

fn list_name_of(task: &Task) -> &str {
    task.list.as_deref().map(list_name).unwrap_or("")
}

fn status_label(task: &Task) -> String {
    if task.status_name.trim().is_empty() {
        task.status.clone()
    } else {
        task.status_name.clone()
    }
}

/// Tasks have no separate `updated_at`; their activity feed is the history of
/// changes, so the newest entry is the best available timestamp.
fn updated_at(task: &Task) -> DateTime<Utc> {
    task.activity
        .iter()
        .map(|entry| entry.created_at)
        .max()
        .unwrap_or(task.created_at)
}

fn date_value(date: Option<chrono::NaiveDate>) -> Value {
    match date {
        Some(date) => Value::String(date.format("%Y-%m-%d").to_string()),
        None => Value::Null,
    }
}

fn timestamp_value(timestamp: DateTime<Utc>) -> Value {
    Value::String(format_timestamp(timestamp))
}

fn string_array(values: &[String]) -> Value {
    Value::Array(values.iter().cloned().map(Value::String).collect())
}

fn field_value_json(value: &FieldValue) -> Value {
    match value {
        FieldValue::List(values) => string_array(values),
        FieldValue::Text(text) => Value::String(text.clone()),
        FieldValue::Number(number) => serde_json::Number::from_f64(*number)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        FieldValue::Bool(value) => Value::Bool(*value),
    }
}

fn field_value_text(value: &FieldValue) -> String {
    value.display_text()
}

/// Escapes one CSV field: commas, quotes, and line breaks force quoting, and
/// embedded quotes are doubled.
pub fn csv_escape(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

fn format_timestamp(timestamp: DateTime<Utc>) -> String {
    timestamp.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
}

/// Builds a backup in a staging folder, then renames it into place in one
/// step. Any failure removes the partial copy.
fn stage_backup(
    dir: &Path,
    name: &str,
    copy: impl FnOnce(&Path) -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    let final_path = dir.join(name);
    let staging = dir.join(format!("{STAGING_PREFIX}{name}"));
    remove_path(&staging)?;
    if let Err(err) = copy(&staging) {
        remove_path(&staging)?;
        return Err(err);
    }
    if !staging.is_dir() {
        return Err(StoreError::Unsupported(
            "The backup copy did not create a folder".to_owned(),
        ));
    }
    if final_path.exists() {
        remove_path(&staging)?;
        return Err(StoreError::Unsupported(format!(
            "A backup named '{name}' already exists"
        )));
    }
    if let Err(err) = fs::rename(&staging, &final_path) {
        let _ = remove_path(&staging);
        return Err(StoreError::io(staging.display().to_string(), err));
    }
    Ok(())
}

/// Recursively copies `tasks/`, skipping the trash and the local audit log.
/// Config, Docs (including page history), and assets are ordinary files and are
/// kept.
fn copy_tasks_tree(source: &Path, destination: &Path) -> Result<(), StoreError> {
    fs::create_dir_all(destination)
        .map_err(|err| StoreError::io(destination.display().to_string(), err))?;
    let entries =
        fs::read_dir(source).map_err(|err| StoreError::io(source.display().to_string(), err))?;
    for entry in entries {
        let entry = entry.map_err(|err| StoreError::io(source.display().to_string(), err))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name == TRASH_DIR || name == BACKUP_DIR || name == AUDIT_FILE {
            continue;
        }
        let from = entry.path();
        let to = destination.join(name);
        let file_type = entry
            .file_type()
            .map_err(|err| StoreError::io(from.display().to_string(), err))?;
        if file_type.is_dir() {
            copy_tasks_tree(&from, &to)?;
        } else if file_type.is_file() {
            fs::copy(&from, &to).map_err(|err| StoreError::io(from.display().to_string(), err))?;
        }
    }
    Ok(())
}

/// Picks the requested timestamp, advancing by a second when two backups land
/// in the same second. The final name always remains a valid backup name.
fn unique_backup_name(dir: &Path, stamp: &str) -> Result<String, StoreError> {
    let mut at =
        NaiveDateTime::parse_from_str(stamp, STAMP_FORMAT).map_err(|err| StoreError::Parse {
            path: stamp.to_owned(),
            message: err.to_string(),
        })?;
    loop {
        let name = at.format(STAMP_FORMAT).to_string();
        if !dir.join(&name).exists() {
            return Ok(name);
        }
        at += chrono::Duration::seconds(1);
    }
}

fn unique_export_path(destination: &Path, stamp: &str, extension: &str) -> PathBuf {
    let base = format!("maham-tasks-{stamp}");
    let mut candidate = destination.join(format!("{base}.{extension}"));
    let mut suffix = 2;
    while candidate.exists() {
        candidate = destination.join(format!("{base}-{suffix}.{extension}"));
        suffix += 1;
    }
    candidate
}

/// Removes staging folders left by an interrupted copy.
fn clean_staging(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(STAGING_PREFIX))
        {
            let _ = remove_path(&entry.path());
        }
    }
}

fn prune_backups(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            (is_backup_name(&name) && entry.path().is_dir()).then_some(name)
        })
        .collect();
    names.sort();
    while names.len() > MAX_BACKUPS {
        let oldest = names.remove(0);
        let _ = fs::remove_dir_all(dir.join(oldest));
    }
}

fn is_backup_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == BACKUP_NAME_LEN
        && bytes[8] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 8 || byte.is_ascii_digit())
}

fn backup_info(name: &str, path: &Path) -> BackupInfo {
    let created_at = NaiveDateTime::parse_from_str(name, STAMP_FORMAT)
        .ok()
        .and_then(|at| Local.from_local_datetime(&at).earliest())
        .map(|at| at.with_timezone(&Utc));
    BackupInfo {
        name: name.to_owned(),
        path: path.to_path_buf(),
        created_at,
        task_count: count_task_files(&path.join("tasks")),
        size_bytes: directory_size(path),
    }
}

fn count_task_files(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut count = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_hidden = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with('.'));
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if !is_hidden {
                count += count_task_files(&path);
            }
        } else if file_type.is_file()
            && path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        {
            count += 1;
        }
    }
    count
}

fn directory_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            total += directory_size(&entry.path());
        } else if file_type.is_file() {
            total += entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
        }
    }
    total
}

fn remove_path(path: &Path) -> Result<(), StoreError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => {
            fs::remove_dir_all(path).map_err(|err| StoreError::io(path.display().to_string(), err))
        }
        Ok(_) => {
            fs::remove_file(path).map_err(|err| StoreError::io(path.display().to_string(), err))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(StoreError::io(path.display().to_string(), err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Priority;
    use crate::view::FieldKind;

    fn workspace() -> tempfile::TempDir {
        crate::test_support::tempdir()
    }

    fn write(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    fn sample_task(id: &str, title: &str) -> Task {
        Task::new(id, title, Utc::now())
    }

    #[test]
    fn backup_copies_tasks_config_and_docs_but_not_trash() {
        let dir = workspace();
        let tasks = dir.path().join("tasks");
        write(&tasks.join(".maham.yaml"), "version: 1\n");
        write(&tasks.join(".maham-docs/page.md"), "# Page\n");
        write(
            &tasks.join(".maham-docs/.history/page/20261206T101500000000000Z-abc12345.md"),
            "# Older page\n",
        );
        write(&tasks.join("Work/Projects/plan.md"), "# Plan\n");
        write(&tasks.join(".maham-trash/deleted.md"), "# Deleted\n");
        write(&tasks.join(".maham-trash/deleted.json"), "{}");

        let backup = create_backup(dir.path(), "20261206-101500").unwrap();
        assert_eq!(backup.name, "20261206-101500");
        assert_eq!(backup.task_count, 1);
        assert!(backup.size_bytes > 0);
        assert!(backup.path.join("tasks/.maham.yaml").is_file());
        assert!(backup.path.join("tasks/.maham-docs/page.md").is_file());
        assert!(backup
            .path
            .join("tasks/.maham-docs/.history/page/20261206T101500000000000Z-abc12345.md")
            .is_file());
        assert!(backup.path.join("tasks/Work/Projects/plan.md").is_file());
        assert!(!backup.path.join("tasks").join(TRASH_DIR).exists());
        assert!(!dir
            .path()
            .join(BACKUP_DIR)
            .join(format!("{STAGING_PREFIX}20261206-101500"))
            .exists());

        let listed = list_backups(dir.path()).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].task_count, 1);
        assert!(listed[0].created_at.is_some());
    }

    #[test]
    fn a_failed_copy_leaves_no_visible_backup() {
        let dir = workspace();
        write(&dir.path().join("tasks/task.md"), "# Task\n");
        let backup_dir = default_backup_dir(dir.path());
        fs::create_dir_all(&backup_dir).unwrap();

        let error = stage_backup(&backup_dir, "20261206-101500", |staging| {
            write(&staging.join("tasks/task.md"), "# Partial\n");
            Err(StoreError::Unsupported("copy failed".to_owned()))
        })
        .unwrap_err();
        assert!(matches!(error, StoreError::Unsupported(_)));
        assert!(list_backups(dir.path()).unwrap().is_empty());
        assert!(!backup_dir
            .join(format!("{STAGING_PREFIX}20261206-101500"))
            .exists());
    }

    #[test]
    fn stale_staging_folders_are_cleaned_on_the_next_backup() {
        let dir = workspace();
        write(&dir.path().join("tasks/task.md"), "# Task\n");
        let backup_dir = default_backup_dir(dir.path());
        let stale = backup_dir.join(format!("{STAGING_PREFIX}20261206-090000"));
        write(&stale.join("partial.md"), "# Partial\n");

        create_backup(dir.path(), "20261206-101500").unwrap();
        assert!(!stale.exists());
        assert_eq!(list_backups(dir.path()).unwrap().len(), 1);
    }

    #[test]
    fn keeps_the_ten_newest_backups() {
        let dir = workspace();
        write(&dir.path().join("tasks/task.md"), "# Task\n");
        for day in 1..=10 {
            create_backup(dir.path(), &format!("202601{day:02}-000000")).unwrap();
        }
        create_backup(dir.path(), "20261206-120000").unwrap();

        let backups = list_backups(dir.path()).unwrap();
        assert_eq!(backups.len(), MAX_BACKUPS);
        assert_eq!(backups[0].name, "20261206-120000");
        assert!(!backups
            .iter()
            .any(|backup| backup.name == "20260101-000000"));
        assert!(backups
            .iter()
            .any(|backup| backup.name == "20260102-000000"));
    }

    #[test]
    fn two_backups_in_one_second_advance_the_name() {
        let dir = workspace();
        write(&dir.path().join("tasks/task.md"), "# Task\n");
        create_backup(dir.path(), "20261206-120000").unwrap();
        let second = create_backup(dir.path(), "20261206-120000").unwrap();
        assert_eq!(second.name, "20261206-120001");
    }

    #[test]
    fn csv_escape_quotes_commas_quotes_and_newlines() {
        assert_eq!(csv_escape("plain"), "plain");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_escape("line\nbreak"), "\"line\nbreak\"");
        assert_eq!(csv_escape("windows\r\nline"), "\"windows\r\nline\"");
    }

    #[test]
    fn exports_csv_with_a_header_and_escaped_values() {
        let dir = workspace();
        let destination = dir.path().join("exports/nested");
        let mut task = sample_task("task-1", "A, \"quoted\"\nline");
        task.list = Some("Work/Projects/Design".to_owned());
        task.status = "in_progress".to_owned();
        task.status_name = "In progress".to_owned();
        task.priority = Priority::High;
        task.assignees = vec!["Layla".to_owned(), "Omar".to_owned()];
        task.tags = vec!["roadmap".to_owned()];
        task.fields
            .insert("estimate".to_owned(), FieldValue::Number(3.0));
        let mut field = FieldDef::new("estimate", "Estimate", FieldKind::Number);
        field.description = "Days".to_owned();

        let path = export_tasks(
            &[task],
            &[field],
            &destination,
            ExportFormat::Csv,
            "20261206-101500",
        )
        .unwrap();
        assert!(destination.is_dir());
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("maham-tasks-20261206-101500.csv")
        );
        let raw = fs::read_to_string(&path).unwrap();
        let header = raw.lines().next().unwrap();
        assert_eq!(
            header,
            "Key,Space,Folder,List,Title,Status,Priority,Due,Start,Assignees,Tags,Created,Updated,Archived,Estimate"
        );
        assert!(raw.contains("Work/Projects/Design/task-1,Work,Projects,Design,"));
        assert!(raw.contains("\"A, \"\"quoted\"\"\nline\""));
        assert!(raw.contains(",In progress,high,"));
        assert!(raw.contains("Layla, Omar"));
        assert!(raw.ends_with(",false,3"));
    }

    #[test]
    fn exports_json_with_flattened_custom_fields() {
        let dir = workspace();
        let mut task = sample_task("task-1", "Ship it");
        task.list = Some("Work/Projects/Design".to_owned());
        task.tags = vec!["release".to_owned()];
        task.fields
            .insert("estimate".to_owned(), FieldValue::Number(3.0));
        task.fields.insert(
            "labels".to_owned(),
            FieldValue::List(vec!["alpha".to_owned(), "beta".to_owned()]),
        );
        let fields = [
            FieldDef::new("estimate", "Estimate", FieldKind::Number),
            FieldDef::new("labels", "Labels", FieldKind::Labels),
        ];

        let path = export_tasks(
            &[task],
            &fields,
            dir.path(),
            ExportFormat::Json,
            "20261206-101500",
        )
        .unwrap();
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("maham-tasks-20261206-101500.json")
        );
        let raw = fs::read_to_string(&path).unwrap();
        let rows: Vec<Value> = serde_json::from_str(&raw).unwrap();
        assert_eq!(rows.len(), 1);
        let row = rows[0].as_object().unwrap();
        assert_eq!(row["key"], "Work/Projects/Design/task-1");
        assert_eq!(row["space"], "Work");
        assert_eq!(row["folder"], "Projects");
        assert_eq!(row["list"], "Design");
        assert_eq!(row["title"], "Ship it");
        assert_eq!(row["tags"], serde_json::json!(["release"]));
        assert_eq!(row["archived"], false);
        assert_eq!(row["Estimate"], 3.0);
        assert_eq!(row["Labels"], serde_json::json!(["alpha", "beta"]));
    }

    #[test]
    fn export_includes_archived_tasks_and_flags_them() {
        let dir = workspace();
        let mut task = sample_task("task-1", "Old task");
        task.archived = true;
        let path = export_tasks(
            &[task],
            &[],
            dir.path(),
            ExportFormat::Json,
            "20261206-101500",
        )
        .unwrap();
        let rows: Vec<Value> = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["archived"], true);
    }

    #[test]
    fn export_names_do_not_overwrite_an_existing_file() {
        let dir = workspace();
        let task = sample_task("task-1", "Ship it");
        let first = export_tasks(
            std::slice::from_ref(&task),
            &[],
            dir.path(),
            ExportFormat::Json,
            "20261206-101500",
        )
        .unwrap();
        let second = export_tasks(
            &[task],
            &[],
            dir.path(),
            ExportFormat::Json,
            "20261206-101500",
        )
        .unwrap();
        assert_ne!(first, second);
        assert_eq!(
            second.file_name().and_then(|name| name.to_str()),
            Some("maham-tasks-20261206-101500-2.json")
        );
    }
}
