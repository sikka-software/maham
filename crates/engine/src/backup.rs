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

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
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

/// Writes one task as a printable HTML page (open in a browser and print to
/// PDF) to `<destination>/maham-task-<stamp>.html`.
pub fn export_task_html(
    task: &Task,
    destination: &Path,
    stamp: &str,
) -> Result<PathBuf, StoreError> {
    if destination.as_os_str().is_empty() {
        return Err(StoreError::Unsupported(
            "Choose a folder for the export".to_owned(),
        ));
    }
    fs::create_dir_all(destination)
        .map_err(|err| StoreError::io(destination.display().to_string(), err))?;
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let meta = |label: &str, value: &str| {
        if value.is_empty() {
            String::new()
        } else {
            format!("<tr><th>{label}</th><td>{}</td></tr>", escape(value))
        }
    };
    let due = task
        .due_date
        .map(|date| date.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    let mut comments = String::new();
    for comment in &task.comments {
        comments.push_str(&format!(
            "<div class=\"comment\"><strong>{}</strong> <span>{}</span><p>{}</p></div>",
            escape(&comment.author),
            comment.created_at.format("%Y-%m-%d"),
            escape(&comment.body).replace('\n', "<br>")
        ));
    }
    let mut checklists = String::new();
    for checklist in &task.checklists {
        checklists.push_str(&format!("<h2>{}</h2><ul>", escape(&checklist.name)));
        for item in &checklist.items {
            checklists.push_str(&format!(
                "<li>{} {}</li>",
                if item.done { "☑" } else { "☐" },
                escape(&item.text)
            ));
        }
        checklists.push_str("</ul>");
    }
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title>\
<style>body{{font-family:system-ui,sans-serif;margin:40px;color:#111}}table{{border-collapse:collapse}}th,td{{text-align:left;padding:4px 12px 4px 0}}pre{{white-space:pre-wrap}}.comment{{border-top:1px solid #ddd;padding:8px 0}}</style></head><body>\
<h1>{}</h1><table>{}{}{}{}{}{}</table><pre>{}</pre>{}{}</body></html>",
        escape(&task.title),
        escape(&task.title),
        meta("Status", &task.status_name),
        meta("Priority", task.priority.as_str()),
        meta("Due", &due),
        meta("Assignees", &task.assignees.join(", ")),
        meta("Tags", &task.tags.join(", ")),
        meta("Created", &task.created_at.format("%Y-%m-%d").to_string()),
        escape(&task.body),
        checklists,
        comments,
    );
    let path = destination.join(format!("maham-task-{stamp}.html"));
    fs::write(&path, html).map_err(|err| StoreError::io(path.display().to_string(), err))?;
    Ok(path)
}

/// Writes a whole view as a printable/public HTML page grouped by status.
pub fn export_view_html(
    tasks: &[Task],
    title: &str,
    destination: &Path,
    stamp: &str,
) -> Result<PathBuf, StoreError> {
    if destination.as_os_str().is_empty() {
        return Err(StoreError::Unsupported(
            "Choose a folder for the export".to_owned(),
        ));
    }
    fs::create_dir_all(destination)
        .map_err(|err| StoreError::io(destination.display().to_string(), err))?;
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let mut groups: Vec<(String, Vec<&Task>)> = Vec::new();
    for task in tasks {
        if let Some(group) = groups.iter_mut().find(|group| group.0 == task.status_name) {
            group.1.push(task);
        } else {
            groups.push((task.status_name.clone(), vec![task]));
        }
    }
    let mut body = String::new();
    for (status, group_tasks) in &groups {
        body.push_str(&format!(
            "<h2>{} ({})</h2><ul>",
            escape(status),
            group_tasks.len()
        ));
        for task in group_tasks.iter().copied() {
            let due = task
                .due_date
                .map(|date| date.format("%Y-%m-%d").to_string())
                .unwrap_or_default();
            body.push_str(&format!(
                "<li>{} <span class=\"meta\">{}</span></li>",
                escape(&task.title),
                escape(&due)
            ));
        }
        body.push_str("</ul>");
    }
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title>\
<style>body{{font-family:system-ui,sans-serif;margin:40px;color:#111}}li{{margin:4px 0}}.meta{{color:#888}}</style></head><body><h1>{}</h1><p>{} tasks</p>{}</body></html>",
        escape(title),
        escape(title),
        tasks.len(),
        body
    );
    let path = destination.join(format!("maham-view-{stamp}.html"));
    fs::write(&path, html).map_err(|err| StoreError::io(path.display().to_string(), err))?;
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
            let value = fields
                .iter()
                .find(|field| field.id == column.id)
                .and_then(|field| crate::model::resolved_field_value(task, field, fields, tasks))
                .or_else(|| task.fields.get(&column.id).cloned());
            row.push(value.as_ref().map(field_value_text).unwrap_or_default());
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
                let value = fields
                    .iter()
                    .find(|field| field.id == column.id)
                    .and_then(|field| {
                        crate::model::resolved_field_value(task, field, fields, tasks)
                    })
                    .or_else(|| task.fields.get(&column.id).cloned())
                    .as_ref()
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
        if name == TRASH_DIR || name == BACKUP_DIR || name == AUDIT_FILE || name == ".maham-lock" {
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

/// File formats accepted by the task importer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImportFormat {
    #[default]
    Csv,
    Json,
}

impl ImportFormat {
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension
            .trim()
            .trim_start_matches('.')
            .to_lowercase()
            .as_str()
        {
            "csv" => Some(Self::Csv),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Json => "JSON",
        }
    }
}

/// One imported task row before engine-side mapping (status catalogs, list
/// creation, custom-field typing).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedTaskRow {
    pub title: String,
    pub space: String,
    pub folder: String,
    pub list: String,
    pub status: String,
    pub priority: String,
    pub due: Option<NaiveDate>,
    pub start: Option<NaiveDate>,
    pub due_time: Option<NaiveTime>,
    pub start_time: Option<NaiveTime>,
    pub assignees: Vec<String>,
    pub tags: Vec<String>,
    pub archived: bool,
    pub body: String,
    /// Unrecognised columns keyed by their header, for custom-field mapping.
    pub fields: BTreeMap<String, String>,
}

/// Parses a CSV or JSON task import. CSV needs a `Title` column (Maham's own
/// export headers work unchanged); JSON accepts an array of task objects or
/// an object with a `tasks` array.
pub fn parse_task_import(text: &str, format: ImportFormat) -> Result<Vec<ImportedTaskRow>, String> {
    match format {
        ImportFormat::Csv => parse_task_import_csv(text),
        ImportFormat::Json => parse_task_import_json(text),
    }
}

fn parse_task_import_csv(text: &str) -> Result<Vec<ImportedTaskRow>, String> {
    let records = parse_csv_records(text);
    let Some((header, rows)) = records.split_first() else {
        return Err("The CSV file is empty".to_owned());
    };
    rows_to_import(header, rows)
}

fn rows_to_import(header: &[String], rows: &[Vec<String>]) -> Result<Vec<ImportedTaskRow>, String> {
    let columns: Vec<String> = header
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect();
    let title_index = columns
        .iter()
        .position(|name| matches!(name.as_str(), "title" | "name" | "task"))
        .ok_or_else(|| "The CSV file needs a Title column".to_owned())?;
    let get = |row: &[String], aliases: &[&str]| -> String {
        for alias in aliases {
            if let Some(index) = columns.iter().position(|name| name == alias) {
                if let Some(value) = row.get(index) {
                    return value.trim().to_owned();
                }
            }
        }
        String::new()
    };
    let _ = title_index;
    let mut imported = Vec::new();
    for row in rows {
        if row.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        let mut fields = BTreeMap::new();
        for (index, name) in columns.iter().enumerate() {
            if is_known_import_column(name) {
                continue;
            }
            if let Some(value) = row.get(index) {
                if !value.trim().is_empty() {
                    fields.insert(header[index].trim().to_owned(), value.trim().to_owned());
                }
            }
        }
        imported.push(ImportedTaskRow {
            title: get(row, &["title", "name", "task"]),
            space: get(row, &["space"]),
            folder: get(row, &["folder"]),
            list: get(row, &["list"]),
            status: get(row, &["status"]),
            priority: get(row, &["priority"]),
            due: parse_import_date_flexible(&get(row, &["due", "due date", "deadline"])),
            start: parse_import_date_flexible(&get(row, &["start", "start date"])),
            due_time: None,
            start_time: None,
            assignees: split_import_list(&get(row, &["assignees", "assignee"])),
            tags: split_import_list(&get(row, &["tags", "tag"])),
            archived: parse_import_bool(&get(row, &["archived"])),
            body: get(row, &["description", "body", "notes"]),
            fields,
        });
    }
    Ok(imported)
}

fn parse_task_import_json(text: &str) -> Result<Vec<ImportedTaskRow>, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|err| format!("That JSON file could not be read: {err}"))?;
    if value
        .as_object()
        .is_some_and(|map| map.contains_key("spaces"))
    {
        // ClickUp's own JSON export shape.
        return Ok(parse_clickup_json(&value));
    }
    let items = match &value {
        Value::Array(items) => items.clone(),
        Value::Object(map) => match map.get("tasks").and_then(Value::as_array) {
            Some(items) => items.clone(),
            None => return Err("The JSON file needs a task array or a \"tasks\" array".to_owned()),
        },
        _ => return Err("The JSON file needs a task array or a \"tasks\" array".to_owned()),
    };
    let mut imported = Vec::new();
    for item in &items {
        let Some(object) = item.as_object() else {
            continue;
        };
        let get_str = |aliases: &[&str]| -> String {
            for alias in aliases {
                if let Some(value) = object.get(*alias) {
                    match value {
                        Value::String(text) => return text.trim().to_owned(),
                        Value::Number(number) => return number.to_string(),
                        Value::Bool(flag) => return flag.to_string(),
                        _ => {}
                    }
                }
            }
            String::new()
        };
        let get_list = |aliases: &[&str]| -> Vec<String> {
            for alias in aliases {
                if let Some(value) = object.get(*alias) {
                    match value {
                        Value::Array(values) => {
                            return values
                                .iter()
                                .filter_map(Value::as_str)
                                .map(|text| text.trim().to_owned())
                                .filter(|text| !text.is_empty())
                                .collect();
                        }
                        Value::String(text) => return split_import_list(text),
                        _ => {}
                    }
                }
            }
            Vec::new()
        };
        let mut fields = BTreeMap::new();
        for (key, value) in object {
            if is_known_import_column(&key.to_lowercase()) {
                continue;
            }
            let text = match value {
                Value::String(text) => text.trim().to_owned(),
                Value::Number(number) => number.to_string(),
                Value::Bool(flag) => flag.to_string(),
                Value::Array(values) => values
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => String::new(),
            };
            if !text.is_empty() {
                fields.insert(key.clone(), text);
            }
        }
        imported.push(ImportedTaskRow {
            title: get_str(&["title", "Title", "name", "task"]),
            space: get_str(&["space", "Space"]),
            folder: get_str(&["folder", "Folder"]),
            list: get_str(&["list", "List"]),
            status: get_str(&["status", "Status"]),
            priority: get_str(&["priority", "Priority"]),
            due: parse_import_date(&get_str(&["due", "Due", "due_date"])),
            start: parse_import_date(&get_str(&["start", "Start", "start_date"])),
            due_time: None,
            start_time: None,
            assignees: get_list(&["assignees", "Assignees", "assignee"]),
            tags: get_list(&["tags", "Tags", "tag"]),
            archived: object
                .get("archived")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| parse_import_bool(&get_str(&["archived", "Archived"]))),
            body: get_str(&["description", "Description", "body", "Body"]),
            fields,
        });
    }
    Ok(imported)
}

fn is_known_import_column(name: &str) -> bool {
    matches!(
        name.trim().to_lowercase().as_str(),
        "key"
            | "space"
            | "folder"
            | "list"
            | "title"
            | "name"
            | "task"
            | "status"
            | "priority"
            | "due"
            | "due date"
            | "deadline"
            | "due_date"
            | "start"
            | "start date"
            | "start_date"
            | "assignees"
            | "assignee"
            | "tags"
            | "tag"
            | "created"
            | "updated"
            | "archived"
            | "description"
            | "body"
            | "notes"
    )
}

fn split_import_list(value: &str) -> Vec<String> {
    value
        .split([',', ';', '|'])
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

fn parse_import_bool(value: &str) -> bool {
    matches!(
        value.trim().to_lowercase().as_str(),
        "true" | "1" | "yes" | "y" | "x" | "✓"
    )
}

/// Like [`parse_import_date`], but also accepts Excel serial day numbers.
fn parse_import_date_flexible(value: &str) -> Option<NaiveDate> {
    if let Some(date) = parse_import_date(value) {
        return Some(date);
    }
    let serial: f64 = value.trim().parse().ok()?;
    if serial < 20000.0 {
        return None;
    }
    NaiveDate::from_ymd_opt(1899, 12, 30)
        .map(|epoch| epoch + chrono::Duration::days(serial.floor() as i64))
}

fn parse_import_date(value: &str) -> Option<NaiveDate> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let date_part = trimmed.split('T').next().unwrap_or(trimmed);
    NaiveDate::parse_from_str(date_part, "%Y-%m-%d").ok()
}

/// Splits CSV text into records, honouring quoted fields with embedded
/// commas, quotes (doubled), and newlines.
fn parse_csv_records(text: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() => quoted = true,
                ',' => {
                    record.push(std::mem::take(&mut field));
                }
                '\n' => {
                    record.push(std::mem::take(&mut field));
                    records.push(std::mem::take(&mut record));
                }
                '\r' => {}
                _ => field.push(ch),
            }
        }
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    records
}

/// Parses an iCalendar (`.ics`) calendar into task rows.
pub fn parse_calendar_ics(text: &str) -> Result<Vec<ImportedTaskRow>, String> {
    let unfolded = text
        .replace("\r\n ", "")
        .replace("\n ", "")
        .replace("\r\n\t", "")
        .replace("\n\t", "");
    let mut rows = Vec::new();
    let mut current: Option<BTreeMap<String, String>> = None;
    for line in unfolded.lines() {
        let line = line.trim_end();
        if line == "BEGIN:VEVENT" {
            current = Some(BTreeMap::new());
        } else if line == "END:VEVENT" {
            if let Some(event) = current.take() {
                if let Some(row) = ics_event_row(&event) {
                    rows.push(row);
                }
            }
        } else if let Some(event) = &mut current {
            if let Some((key, value)) = line.split_once(':') {
                let name = key.split(';').next().unwrap_or(key).trim().to_uppercase();
                event.insert(name, value.trim().to_owned());
            }
        }
    }
    if rows.is_empty() && !text.contains("BEGIN:VEVENT") {
        return Err("That file has no calendar events".to_owned());
    }
    Ok(rows)
}

fn ics_event_row(event: &BTreeMap<String, String>) -> Option<ImportedTaskRow> {
    let title = ics_unescape(event.get("SUMMARY")?.trim());
    if title.is_empty() {
        return None;
    }
    let (start, start_time) = event
        .get("DTSTART")
        .map(|value| parse_ics_dt(value))
        .unwrap_or((None, None));
    let (due, due_time) = event
        .get("DTEND")
        .map(|value| parse_ics_dt(value))
        .unwrap_or((start, start_time));
    Some(ImportedTaskRow {
        title,
        body: event
            .get("DESCRIPTION")
            .map(|value| ics_unescape(value))
            .unwrap_or_default(),
        start,
        start_time,
        due,
        due_time,
        ..Default::default()
    })
}

fn parse_ics_dt(value: &str) -> (Option<NaiveDate>, Option<NaiveTime>) {
    let value = value.trim();
    if let Some((date, time)) = value.split_once('T') {
        let parsed_date = NaiveDate::parse_from_str(date, "%Y%m%d").ok();
        let digits: String = time.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        let parsed_time = if digits.len() >= 4 {
            NaiveTime::parse_from_str(&digits[..digits.len().min(6)], "%H%M%S")
                .ok()
                .or_else(|| NaiveTime::parse_from_str(&digits[..4], "%H%M").ok())
        } else {
            None
        };
        (parsed_date, parsed_time)
    } else {
        (NaiveDate::parse_from_str(value, "%Y%m%d").ok(), None)
    }
}

fn ics_unescape(value: &str) -> String {
    value
        .replace("\\n", "\n")
        .replace("\\N", "\n")
        .replace("\\,", ",")
        .replace("\\;", ";")
        .replace("\\\\", "\\")
}

fn ics_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', "\\n")
}

/// Builds an iCalendar document from tasks that have a start or due date.
pub fn export_ics_text(tasks: &[Task]) -> String {
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Maham//Tasks//EN\r\n");
    for task in tasks {
        if task.start_date.is_none() && task.due_date.is_none() {
            continue;
        }
        let start_date = task.start_date.or(task.due_date);
        let due_date = task.due_date.or(task.start_date);
        let (Some(start), Some(due)) = (start_date, due_date) else {
            continue;
        };
        out.push_str("BEGIN:VEVENT\r\n");
        out.push_str(&format!("UID:{}@maham\r\n", task.key()));
        let start_time = task.start_time.or(task.due_time);
        let due_time = task.due_time.or(task.start_time);
        match start_time {
            Some(time) => {
                out.push_str(&format!("DTSTART:{}\r\n", format_ics_dt(start, Some(time))))
            }
            None => out.push_str(&format!(
                "DTSTART;VALUE=DATE:{}\r\n",
                start.format("%Y%m%d")
            )),
        }
        match due_time {
            Some(time) => out.push_str(&format!("DTEND:{}\r\n", format_ics_dt(due, Some(time)))),
            None => out.push_str(&format!(
                "DTEND;VALUE=DATE:{}\r\n",
                (due + chrono::Duration::days(1)).format("%Y%m%d")
            )),
        }
        out.push_str(&format!("SUMMARY:{}\r\n", ics_escape(&task.title)));
        if !task.body.trim().is_empty() {
            out.push_str(&format!("DESCRIPTION:{}\r\n", ics_escape(task.body.trim())));
        }
        out.push_str(&format!(
            "STATUS:{}\r\n",
            if task.is_done() {
                "COMPLETED"
            } else {
                "CONFIRMED"
            }
        ));
        out.push_str("END:VEVENT\r\n");
    }
    out.push_str("END:VCALENDAR\r\n");
    out
}

fn format_ics_dt(date: NaiveDate, time: Option<NaiveTime>) -> String {
    match time {
        Some(time) => format!("{}T{}", date.format("%Y%m%d"), time.format("%H%M%S")),
        None => date.format("%Y%m%d").to_string(),
    }
}

/// Best-effort ClickUp JSON export mapping: walks
/// spaces → folders → lists → tasks and flattens each task to a row.
pub fn parse_clickup_json(value: &Value) -> Vec<ImportedTaskRow> {
    let mut rows = Vec::new();
    let spaces = match value {
        Value::Array(items) => items.clone(),
        Value::Object(map) => map
            .get("spaces")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    for space in &spaces {
        let space_name = json_str(space, &["name"]);
        for list in json_array(space, "lists") {
            clickup_list_tasks(list, &space_name, "", &mut rows);
        }
        for folder in json_array(space, "folders") {
            let folder_name = json_str(folder, &["name"]);
            for list in json_array(folder, "lists") {
                clickup_list_tasks(list, &space_name, &folder_name, &mut rows);
            }
        }
    }
    rows
}

fn clickup_list_tasks(list: &Value, space: &str, folder: &str, rows: &mut Vec<ImportedTaskRow>) {
    let list_name = json_str(list, &["name"]);
    for task in json_array(list, "tasks") {
        let title = json_str(task, &["name", "title"]);
        if title.is_empty() {
            continue;
        }
        let status = match json_value(task, "status") {
            Some(Value::Object(_)) => json_str(
                &json_value(task, "status").cloned().unwrap_or(Value::Null),
                &["status", "name"],
            ),
            Some(Value::String(text)) => text.clone(),
            _ => String::new(),
        };
        let priority = match json_value(task, "priority") {
            Some(Value::Object(_)) => json_str(
                &json_value(task, "priority").cloned().unwrap_or(Value::Null),
                &["name", "priority", "priority_name"],
            ),
            Some(Value::Number(number)) => match number.as_i64() {
                Some(1) => "urgent".to_owned(),
                Some(2) => "high".to_owned(),
                Some(3) => "normal".to_owned(),
                Some(4) => "low".to_owned(),
                _ => String::new(),
            },
            Some(Value::String(text)) => text.clone(),
            _ => String::new(),
        };
        let assignees = json_array(task, "assignees")
            .iter()
            .map(|person| {
                let name = json_str(person, &["username", "name", "email"]);
                if name.is_empty() {
                    person.as_str().unwrap_or_default().to_owned()
                } else {
                    name
                }
            })
            .filter(|name| !name.is_empty())
            .collect();
        let tags: Vec<String> = json_array(task, "tags")
            .iter()
            .map(|tag| {
                let name = json_str(tag, &["name", "tag"]);
                if name.is_empty() {
                    tag.as_str().unwrap_or_default().to_owned()
                } else {
                    name
                }
            })
            .filter(|name| !name.is_empty())
            .collect();
        rows.push(ImportedTaskRow {
            title,
            space: space.to_owned(),
            folder: folder.to_owned(),
            list: list_name.clone(),
            status,
            priority,
            due: clickup_ms_date(json_value(task, "due_date")),
            start: clickup_ms_date(json_value(task, "start_date")),
            assignees,
            tags,
            body: {
                let text = json_str(
                    task,
                    &["text_content", "description", "markdown_description"],
                );
                text
            },
            ..Default::default()
        });
    }
}

fn clickup_ms_date(value: Option<&Value>) -> Option<NaiveDate> {
    let millis = match value {
        Some(Value::Number(number)) => number.as_i64()?,
        Some(Value::String(text)) => text.trim().parse::<i64>().ok()?,
        _ => return None,
    };
    DateTime::from_timestamp_millis(millis).map(|date| date.date_naive())
}

fn json_value<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.as_object().and_then(|map| map.get(key))
}

fn json_str(value: &Value, keys: &[&str]) -> String {
    for key in keys {
        if let Some(text) = json_value(value, key).and_then(Value::as_str) {
            return text.trim().to_owned();
        }
    }
    String::new()
}

fn json_array<'a>(value: &'a Value, key: &str) -> Vec<&'a Value> {
    json_value(value, key)
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}

/// Parses Markdown files (Obsidian-style) into task rows. Frontmatter, when
/// present, supplies title/tags/dates; the body becomes the description.
pub fn parse_markdown_import(files: &[(String, String)]) -> Vec<ImportedTaskRow> {
    let mut rows = Vec::new();
    for (name, content) in files {
        let (frontmatter, body) = split_frontmatter(content);
        let get = |keys: &[&str]| -> String {
            let Some(map) = frontmatter.as_ref().and_then(Value::as_object) else {
                return String::new();
            };
            for key in keys {
                if let Some(value) = map.get(*key) {
                    match value {
                        Value::String(text) => return text.trim().to_owned(),
                        Value::Number(number) => return number.to_string(),
                        Value::Bool(flag) => return flag.to_string(),
                        Value::Array(values) => {
                            return values
                                .iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join(", ");
                        }
                        _ => {}
                    }
                }
            }
            String::new()
        };
        let title = {
            let from_frontmatter = get(&["title", "name"]);
            if from_frontmatter.is_empty() {
                Path::new(name)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or("Imported task")
                    .trim()
                    .to_owned()
            } else {
                from_frontmatter
            }
        };
        rows.push(ImportedTaskRow {
            title,
            space: get(&["space"]),
            folder: get(&["folder"]),
            list: get(&["list"]),
            status: get(&["status"]),
            priority: get(&["priority"]),
            due: parse_import_date(&get(&["due", "due_date", "deadline"])),
            start: parse_import_date(&get(&["start", "start_date"])),
            assignees: split_import_list(&get(&["assignees", "assignee"])),
            tags: split_import_list(&get(&["tags", "tag"])),
            body: body.trim().to_owned(),
            ..Default::default()
        });
    }
    rows
}

fn split_frontmatter(content: &str) -> (Option<Value>, String) {
    let trimmed = content.trim_start_matches('\u{feff}');
    let Some(rest) = trimmed
        .strip_prefix("---\n")
        .or_else(|| trimmed.strip_prefix("---\r\n"))
    else {
        return (None, content.to_owned());
    };
    if let Some(end) = rest.find("\n---\n").or_else(|| rest.find("\n---\r\n")) {
        let yaml = &rest[..end];
        let after = &rest[end + 5..];
        let body = after.strip_prefix('\n').unwrap_or(after);
        return (serde_yaml_ng::from_str::<Value>(yaml).ok(), body.to_owned());
    }
    (None, content.to_owned())
}

/// Writes the workspace `tasks/` tree as an uncompressed ZIP archive to
/// `<destination>/maham-workspace-<stamp>.zip`.
pub fn export_workspace_zip(
    root: &Path,
    destination: &Path,
    stamp: &str,
) -> Result<PathBuf, StoreError> {
    if destination.as_os_str().is_empty() {
        return Err(StoreError::Unsupported(
            "Choose a folder for the export".to_owned(),
        ));
    }
    fs::create_dir_all(destination)
        .map_err(|err| StoreError::io(destination.display().to_string(), err))?;
    let tasks_dir = root.join("tasks");
    let mut files: Vec<PathBuf> = Vec::new();
    collect_zip_files(&tasks_dir, &mut files);
    files.sort();
    let mut path = destination.join(format!("maham-workspace-{stamp}.zip"));
    let mut suffix = 2;
    while path.exists() {
        path = destination.join(format!("maham-workspace-{stamp}-{suffix}.zip"));
        suffix += 1;
    }
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for file in &files {
        let relative = file
            .strip_prefix(root)
            .unwrap_or(file.as_path())
            .to_string_lossy()
            .replace('\\', "/");
        let bytes =
            fs::read(file).map_err(|err| StoreError::io(file.display().to_string(), err))?;
        let crc = crc32(&bytes);
        let offset = out.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 filename flag
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&dos_date().to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&(relative.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra
        out.extend_from_slice(relative.as_bytes());
        out.extend_from_slice(&bytes);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&dos_date().to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        central.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        central.extend_from_slice(&(relative.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(relative.as_bytes());
    }
    let central_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    fs::write(&path, out).map_err(|err| StoreError::io(path.display().to_string(), err))?;
    Ok(path)
}

fn collect_zip_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name == TRASH_DIR || name == BACKUP_DIR || name == ".maham-lock" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            collect_zip_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

fn dos_date() -> u16 {
    // 2026-01-01 in DOS date encoding.
    (((2026 - 1980) as u16) << 9) | (1 << 5) | 1
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// Restores a named backup over the workspace. A safety backup of the
/// current state is created first (best effort), then the backup's `tasks/`
/// tree is swapped in via a staging folder. Returns the restored file count.
pub fn restore_backup(root: &Path, name: &str, stamp: &str) -> Result<usize, StoreError> {
    if !is_backup_name(name) {
        return Err(StoreError::Unsupported(format!(
            "'{name}' is not a backup name"
        )));
    }
    let source = default_backup_dir(root).join(name).join("tasks");
    if !source.is_dir() {
        return Err(StoreError::Unsupported(format!(
            "Backup '{name}' was not found"
        )));
    }
    let _ = create_backup(root, stamp);
    let staging = root.join(".maham-restore-tmp");
    let previous = root.join(".maham-restore-old");
    remove_path(&staging)?;
    remove_path(&previous)?;
    copy_tasks_tree(&source, &staging.join("tasks"))?;
    let tasks_dir = root.join("tasks");
    if tasks_dir.exists() {
        fs::rename(&tasks_dir, &previous)
            .map_err(|err| StoreError::io(tasks_dir.display().to_string(), err))?;
    }
    if let Err(err) = fs::rename(staging.join("tasks"), &tasks_dir) {
        if previous.exists() {
            let _ = fs::rename(&previous, &tasks_dir);
        }
        return Err(StoreError::io(tasks_dir.display().to_string(), err));
    }
    let _ = remove_path(&previous);
    let _ = remove_path(&staging);
    Ok(count_task_files(&tasks_dir))
}

/// Unescapes the five predefined XML entities plus numeric references.
fn xml_unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let Some(end) = tail.find(';') else {
            out.push_str(tail);
            break;
        };
        let entity = &tail[1..end];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let code = entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()));
                match code.and_then(char::from_u32) {
                    Some(ch) => out.push(ch),
                    None => {
                        out.push('&');
                        out.push_str(entity);
                        out.push(';');
                    }
                }
            }
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// All text contents of `<tag>...</tag>` elements (including namespaced
/// variants like `<w:t>` when `tag` is "t" and the tag has a prefix handled
/// by callers via segment splitting). Plain hand-rolled scanning: enough for
/// sharedStrings/sheet/docx payloads, with no XML dependency.
fn xml_texts(xml: &str, tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(open_end) = after.find('>') else {
            break;
        };
        let content_start = start + open.len() + open_end + 1;
        let Some(close_at) = rest[content_start..].find(&close) else {
            break;
        };
        let inner = &rest[content_start..content_start + close_at];
        // Strip any nested tags (e.g. rich-text runs) but keep their text.
        let mut text = String::new();
        let mut chars = inner.chars();
        let mut in_tag = false;
        for ch in chars.by_ref() {
            if ch == '<' {
                in_tag = true;
            } else if ch == '>' {
                in_tag = false;
            } else if !in_tag {
                text.push(ch);
            }
        }
        out.push(xml_unescape(&text));
        rest = &rest[content_start + close_at + close.len()..];
    }
    out
}

/// Parses the first worksheet of an `.xlsx` workbook into task rows using
/// the CSV header mapping (Title column required, Excel serial dates ok).
pub fn parse_xlsx_import(bytes: &[u8]) -> Result<Vec<ImportedTaskRow>, String> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|err| format!("That Excel file could not be read: {err}"))?;
    let read_entry =
        |archive: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>, name: &str| -> String {
            let Ok(mut entry) = archive.by_name(name) else {
                return String::new();
            };
            let mut text = String::new();
            let _ = entry.read_to_string(&mut text);
            text
        };
    let shared_xml = read_entry(&mut archive, "xl/sharedStrings.xml");
    let shared: Vec<String> = if shared_xml.is_empty() {
        Vec::new()
    } else {
        // Each <si> joins its <t> runs.
        let mut items = Vec::new();
        let mut rest = shared_xml.as_str();
        while let Some(start) = rest.find("<si") {
            let Some(end) = rest[start..].find("</si>") else {
                break;
            };
            let segment = &rest[start..start + end];
            items.push(xml_texts(segment, "t").join(""));
            rest = &rest[start + end + 5..];
        }
        items
    };
    let sheet_name = (0..archive.len())
        .filter_map(|index| {
            let entry = archive.by_index(index).ok()?;
            let name = entry.name().to_string();
            (name.starts_with("xl/worksheets/") && name.ends_with(".xml")).then_some(name)
        })
        .min();
    let Some(sheet_name) = sheet_name else {
        return Err("The Excel file has no worksheet".to_owned());
    };
    let sheet_xml = read_entry(&mut archive, &sheet_name);
    if sheet_xml.is_empty() {
        return Err("The Excel worksheet is empty".to_owned());
    }
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut rest = sheet_xml.as_str();
    while let Some(start) = rest.find("<row") {
        let Some(end) = rest[start..].find("</row>") else {
            break;
        };
        let segment = &rest[start..start + end];
        rest = &rest[start + end + 6..];
        let mut row: Vec<String> = Vec::new();
        let mut cells = segment;
        while let Some(cell_start) = cells.find("<c") {
            let after = &cells[cell_start + 2..];
            let Some(tag_end) = after.find('>') else {
                break;
            };
            let attrs = &after[..tag_end];
            let cell_ref = attrs
                .split_whitespace()
                .find_map(|attr| attr.strip_prefix("r=\""))
                .map(|value| value.trim_end_matches('"').to_owned())
                .unwrap_or_default();
            let cell_type = attrs
                .split_whitespace()
                .find_map(|attr| attr.strip_prefix("t=\""))
                .map(|value| value.trim_end_matches('"').to_owned())
                .unwrap_or_default();
            let column = cell_ref
                .chars()
                .take_while(|ch| ch.is_ascii_alphabetic())
                .fold(0usize, |acc, ch| {
                    acc * 26 + (ch.to_ascii_uppercase() as usize - 'A' as usize + 1)
                });
            let column = column.saturating_sub(1);
            let body = &after[tag_end + 1..];
            let value_text = if cell_type == "s" {
                let raw = body
                    .split("</v>")
                    .next()
                    .and_then(|part| part.rsplit("<v>").next())
                    .unwrap_or("")
                    .trim();
                raw.parse::<usize>()
                    .ok()
                    .and_then(|index| shared.get(index).cloned())
                    .unwrap_or_default()
            } else if cell_type == "inlineStr" {
                xml_texts(body, "t").join("")
            } else {
                body.split("</v>")
                    .next()
                    .and_then(|part| part.rsplit("<v>").next())
                    .unwrap_or("")
                    .trim()
                    .to_owned()
            };
            if row.len() <= column {
                row.resize(column + 1, String::new());
            }
            row[column] = xml_unescape(value_text.trim());
            cells = &after[tag_end + 1..];
        }
        if !row.is_empty() {
            rows.push(row);
        }
    }
    let Some((header, data)) = rows.split_first() else {
        return Err("The Excel worksheet is empty".to_owned());
    };
    rows_to_import(header, data)
}

/// Todoist backup CSV: Type/Content rows with project/section context rows.
pub fn parse_todoist_csv(text: &str) -> Result<Vec<ImportedTaskRow>, String> {
    let records = parse_csv_records(text);
    let Some((header, rows)) = records.split_first() else {
        return Err("The CSV file is empty".to_owned());
    };
    let columns: Vec<String> = header.iter().map(|h| h.trim().to_lowercase()).collect();
    let get = |row: &[String], name: &str| -> String {
        columns
            .iter()
            .position(|column| column == name)
            .and_then(|index| row.get(index))
            .map(|value| value.trim().to_owned())
            .unwrap_or_default()
    };
    let mut current_list = "Todoist".to_owned();
    let mut imported = Vec::new();
    for row in rows {
        let kind = get(row, "type").to_lowercase();
        let content = get(row, "content");
        if content.is_empty() && kind != "project" && kind != "section" {
            continue;
        }
        match kind.as_str() {
            "project" | "section" => {
                if !content.is_empty() {
                    current_list = content;
                }
            }
            "task" | "" => {
                if content.is_empty() {
                    continue;
                }
                let priority = match get(row, "priority").as_str() {
                    "4" | "p1" => "urgent",
                    "3" | "p2" => "high",
                    "2" | "p3" => "normal",
                    _ => "low",
                };
                imported.push(ImportedTaskRow {
                    title: content,
                    list: current_list.clone(),
                    priority: priority.to_owned(),
                    due: parse_import_date_flexible(&get(row, "date")),
                    assignees: {
                        let responsible = get(row, "responsible");
                        if responsible.is_empty() {
                            Vec::new()
                        } else {
                            vec![responsible]
                        }
                    },
                    body: get(row, "description"),
                    ..Default::default()
                });
            }
            _ => {}
        }
    }
    Ok(imported)
}

/// Trello board JSON export: lists + cards.
pub fn parse_trello_json(text: &str) -> Result<Vec<ImportedTaskRow>, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|err| format!("That JSON file could not be read: {err}"))?;
    let board_name = value
        .as_object()
        .and_then(|map| map.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("Trello")
        .to_owned();
    let mut list_names: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    if let Some(lists) = value
        .as_object()
        .and_then(|map| map.get("lists"))
        .and_then(Value::as_array)
    {
        for list in lists {
            if let (Some(id), Some(name)) = (
                list.as_object()
                    .and_then(|m| m.get("id"))
                    .and_then(Value::as_str),
                list.as_object()
                    .and_then(|m| m.get("name"))
                    .and_then(Value::as_str),
            ) {
                list_names.insert(id.to_owned(), name.to_owned());
            }
        }
    }
    let cards = value
        .as_object()
        .and_then(|map| map.get("cards"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut imported = Vec::new();
    for card in &cards {
        if card
            .as_object()
            .and_then(|m| m.get("closed"))
            .and_then(Value::as_bool)
            == Some(true)
        {
            continue;
        }
        let title = card
            .as_object()
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        if title.is_empty() {
            continue;
        }
        let list_id = card
            .as_object()
            .and_then(|m| m.get("idList"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let tags: Vec<String> = card
            .as_object()
            .and_then(|m| m.get("labels"))
            .and_then(Value::as_array)
            .map(|labels| {
                labels
                    .iter()
                    .filter_map(|label| {
                        label
                            .as_object()
                            .and_then(|m| m.get("name"))
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .filter(|label| !label.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        imported.push(ImportedTaskRow {
            title,
            space: board_name.clone(),
            list: list_names.get(list_id).cloned().unwrap_or_default(),
            due: parse_import_date_flexible(
                card.as_object()
                    .and_then(|m| m.get("due"))
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            ),
            tags,
            body: card
                .as_object()
                .and_then(|m| m.get("desc"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            status: if card
                .as_object()
                .and_then(|m| m.get("dueComplete"))
                .and_then(Value::as_bool)
                == Some(true)
            {
                "done".to_owned()
            } else {
                String::new()
            },
            ..Default::default()
        });
    }
    Ok(imported)
}

/// Asana CSV export: skips preamble lines until the Task header row.
pub fn parse_asana_csv(text: &str) -> Result<Vec<ImportedTaskRow>, String> {
    let header_start = text
        .lines()
        .position(|line| line.to_lowercase().contains("task") && line.contains(','))
        .ok_or_else(|| "No Task header row found in that CSV".to_owned())?;
    let sliced: String = text
        .lines()
        .skip(header_start)
        .collect::<Vec<_>>()
        .join("\n");
    parse_task_import_csv(&sliced)
}

/// Converts an HTML document (or Word .doc pseudo-HTML) to `(title, body)`.
pub fn html_to_doc(content: &str) -> (String, String) {
    let title = extract_tag_inner(content, "title").unwrap_or_default();
    let mut out = String::new();
    let mut rest = content;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            out.push_str(&rest[start..]);
            break;
        };
        let tag = rest[start + 1..start + end].trim().to_lowercase();
        let name = tag
            .trim_start_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_owned();
        let closing = tag.starts_with('/');
        match name.as_str() {
            "br" => out.push('\n'),
            "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "section" | "article" => {
                if closing {
                    out.push_str("\n\n");
                }
            }
            _ => {}
        }
        if name == "li" && !closing {
            out.push_str("- ");
        }
        if (name == "h1" || name == "h2" || name == "h3") && !closing {
            out.push_str(&"#".repeat(name[1..].parse::<usize>().unwrap_or(1)));
            out.push(' ');
        }
        rest = &rest[start + end + 1..];
    }
    let text = xml_unescape(&out);
    let mut body = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !body.ends_with("\n\n") {
                body.push('\n');
            }
        } else {
            body.push_str(trimmed);
            body.push('\n');
        }
    }
    let title = if title.trim().is_empty() {
        body.lines()
            .find(|line| !line.trim().is_empty())
            .map(|line| line.trim().trim_start_matches('#').trim().to_owned())
            .unwrap_or_else(|| "Imported document".to_owned())
    } else {
        title.trim().to_owned()
    };
    (title, body.trim().to_owned())
}

fn extract_tag_inner(content: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = content.find(&open)? + open.len();
    let end = content[start..].find(&close)? + start;
    Some(content[start..end].to_owned())
}

/// Extracts plain text from a `.docx` (zip of `word/document.xml`).
pub fn docx_to_doc(bytes: &[u8]) -> Result<(String, String), String> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|err| format!("That Word file could not be read: {err}"))?;
    let mut entry = archive
        .by_name("word/document.xml")
        .map_err(|err| format!("That Word file has no document body: {err}"))?;
    let mut xml = String::new();
    entry
        .read_to_string(&mut xml)
        .map_err(|err| format!("That Word file could not be read: {err}"))?;
    let mut paragraphs: Vec<String> = Vec::new();
    let mut rest = xml.as_str();
    while let Some(start) = rest.find("<w:p") {
        let Some(end) = rest[start..].find("</w:p>") else {
            break;
        };
        let segment = &rest[start..start + end];
        let text: String = xml_texts(segment, "w:t").join("");
        let text = xml_unescape(&text);
        if !text.trim().is_empty() {
            paragraphs.push(text.trim().to_owned());
        }
        rest = &rest[start + end + 6..];
    }
    let body = paragraphs.join("\n\n");
    let title = paragraphs
        .first()
        .cloned()
        .unwrap_or_else(|| "Imported document".to_owned());
    let title: String = title.chars().take(80).collect();
    Ok((title, body))
}

/// Imports a workspace ZIP (as produced by [`export_workspace_zip`]) into
/// `root`, replacing files under `tasks/`. Returns the file count.
pub fn import_workspace_zip(root: &Path, zip_path: &Path) -> Result<usize, StoreError> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (root, zip_path);
        return Err(StoreError::Unsupported(
            "Workspace ZIP import is only available in the desktop app".to_owned(),
        ));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        import_workspace_zip_native(root, zip_path)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn import_workspace_zip_native(root: &Path, zip_path: &Path) -> Result<usize, StoreError> {
    use std::io::Read;
    let file = fs::File::open(zip_path)
        .map_err(|err| StoreError::io(zip_path.display().to_string(), err))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|err| StoreError::Parse {
        path: zip_path.display().to_string(),
        message: err.to_string(),
    })?;
    let mut count = 0usize;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|err| StoreError::Parse {
            path: zip_path.display().to_string(),
            message: err.to_string(),
        })?;
        let name = entry.name().to_string();
        if entry.is_dir() || !name.starts_with("tasks/") || name.contains("..") {
            continue;
        }
        let destination = root.join(&name);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| StoreError::io(parent.display().to_string(), err))?;
        }
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|err| StoreError::io(name.clone(), err))?;
        crate::store::fs::write_atomic(&destination, &bytes)?;
        count += 1;
    }
    Ok(count)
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

    #[test]
    fn parses_csv_and_json_task_imports() {
        let csv = "Title,Space,List,Priority,Due,Assignees,Tags,Estimate,Archived\n\
            \"Plan, phase 2\",Work,Design,high,2026-01-05,\"Layla, Omar\",release,3,false\n\
            Plain,,,,,,,,true\n";
        let rows = parse_task_import(csv, ImportFormat::Csv).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Plan, phase 2");
        assert_eq!(rows[0].space, "Work");
        assert_eq!(rows[0].list, "Design");
        assert_eq!(rows[0].priority, "high");
        assert_eq!(rows[0].due, NaiveDate::from_ymd_opt(2026, 1, 5));
        assert_eq!(rows[0].assignees, vec!["Layla", "Omar"]);
        assert_eq!(rows[0].tags, vec!["release"]);
        assert_eq!(rows[0].fields["Estimate"], "3");
        assert!(!rows[0].archived);
        assert!(rows[1].archived);

        let json =
            r#"{"tasks":[{"title":"Ship","list":"Design","assignees":["Omar"],"Estimate":2.5}]}"#;
        let rows = parse_task_import(json, ImportFormat::Json).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Ship");
        assert_eq!(rows[0].assignees, vec!["Omar"]);
        assert_eq!(rows[0].fields["Estimate"], "2.5");

        assert!(parse_task_import("A,B\n1,2", ImportFormat::Csv).is_err());
    }

    #[test]
    fn parses_ics_and_exports_it() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Planning\\, phase 2\r\nDTSTART:20260105T090000\r\nDTEND:20260105T100000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let rows = parse_calendar_ics(ics).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Planning, phase 2");
        assert_eq!(rows[0].start, NaiveDate::from_ymd_opt(2026, 1, 5));
        assert_eq!(rows[0].start_time, NaiveTime::from_hms_opt(9, 0, 0));
        assert_eq!(rows[0].due_time, NaiveTime::from_hms_opt(10, 0, 0));

        let mut task = sample_task("t1", "Timed task");
        task.due_date = NaiveDate::from_ymd_opt(2026, 1, 6);
        task.due_time = NaiveTime::from_hms_opt(17, 30, 0);
        let text = export_ics_text(&[task]);
        assert!(text.contains("DTSTART:20260106T173000"), "{text}");
        assert!(text.contains("SUMMARY:Timed task"));
    }

    #[test]
    fn parses_clickup_json_and_markdown_files() {
        let clickup = r#"{"spaces":[{"name":"Work","folders":[{"name":"Web","lists":[{"name":"Design","tasks":[{"name":"Ship","status":{"status":"in progress"},"priority":{"priority_name":"high"},"assignees":[{"username":"Layla"}],"tags":[{"name":"release"}],"due_date":1767225600000}]}]}]}]}"#;
        let value: Value = serde_json::from_str(clickup).unwrap();
        let rows = parse_clickup_json(&value);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Ship");
        assert_eq!(rows[0].space, "Work");
        assert_eq!(rows[0].folder, "Web");
        assert_eq!(rows[0].list, "Design");
        assert_eq!(rows[0].status, "in progress");
        assert_eq!(rows[0].priority, "high");
        assert_eq!(rows[0].assignees, vec!["Layla"]);
        assert_eq!(rows[0].due, NaiveDate::from_ymd_opt(2026, 1, 1));

        let files = vec![(
            "My Note.md".to_owned(),
            "---\ntitle: \"Vault task\"\ntags: [work]\ndue_date: 2026-03-01\n---\nBody text\n"
                .to_owned(),
        )];
        let rows = parse_markdown_import(&files);
        assert_eq!(rows[0].title, "Vault task");
        assert_eq!(rows[0].tags, vec!["work"]);
        assert_eq!(rows[0].body, "Body text");
    }

    #[test]
    fn workspace_zip_and_restore_round_trip() {
        let dir = workspace();
        write(&dir.path().join("tasks/Work/a.md"), "# A\n");
        write(&dir.path().join("tasks/.maham.yaml"), "version: 1\n");
        let zip = export_workspace_zip(dir.path(), dir.path(), "20261206-101500").unwrap();
        let bytes = fs::read(&zip).unwrap();
        assert!(bytes.starts_with(b"PK\x03\x04"));
        assert!(bytes.windows(4).any(|w| w == b"PK\x01\x02"));
        assert!(bytes.windows(4).any(|w| w == b"PK\x05\x06"));

        // Mutate, back up the mutated state is not needed: restore the
        // pre-mutation backup created above through create+restore.
        let backup = create_backup(dir.path(), "20261206-120000").unwrap();
        write(&dir.path().join("tasks/Work/b.md"), "# B\n");
        let count = restore_backup(dir.path(), &backup.name, "20261206-130000").unwrap();
        assert_eq!(count, 1);
        assert!(dir.path().join("tasks/Work/a.md").is_file());
        assert!(!dir.path().join("tasks/Work/b.md").exists());
    }

    fn make_zip(entries: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, content) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(content.as_bytes()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn parses_xlsx_todoist_trello_asana_html_and_docx() {
        let shared = "<sst><si><t>Ship it</t></si><si><t>2026-01-05</t></si></sst>";
        let sheet = "<worksheet><sheetData>\
            <row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\"><v>46110</v></c></row>\
            <row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>Second</t></is></c><c r=\"B2\" t=\"s\"><v>1</v></c></row>\
            </sheetData></worksheet>";
        let bytes = make_zip(&[
            ("xl/sharedStrings.xml", shared),
            ("xl/worksheets/sheet1.xml", sheet),
        ]);
        // No Title header in the first fixture: mapping must refuse it.
        assert!(parse_xlsx_import(&bytes).is_err());

        let xlsx2 = make_zip(&[
            ("xl/sharedStrings.xml", "<sst><si><t>Title</t></si><si><t>Due</t></si><si><t>Ship it</t></si></sst>"),
            ("xl/worksheets/sheet1.xml", "<worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"s\"><v>1</v></c></row><row r=\"2\"><c r=\"A2\" t=\"s\"><v>2</v></c><c r=\"B2\"><v>46110</v></c></row></sheetData></worksheet>"),
        ]);
        let rows = parse_xlsx_import(&xlsx2).unwrap();
        assert_eq!(rows[0].title, "Ship it");
        assert!(rows[0].due.is_some());

        let todoist = "TYPE,CONTENT,PRIORITY,DATE\nproject,Inbox,,2026-01-01\ntask,Buy milk,4,2026-01-05\nsection,Errands,,\ntask,Water plants,2,2026-01-06\n";
        let rows = parse_todoist_csv(todoist).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Buy milk");
        assert_eq!(rows[0].priority, "urgent");
        assert_eq!(rows[1].list, "Errands");

        let trello = r#"{"name":"Roadmap","lists":[{"id":"l1","name":"To Do"}],"cards":[{"name":"Launch","idList":"l1","due":"2026-02-01T00:00:00.000Z","desc":"Ship it","labels":[{"name":"release"}]}]}"#;
        let rows = parse_trello_json(trello).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].space, "Roadmap");
        assert_eq!(rows[0].list, "To Do");
        assert_eq!(rows[0].tags, vec!["release"]);

        let asana = "***\nExport\nTask,Assignee,Due Date\nWrite docs,Layla,2026-03-01\n";
        let rows = parse_asana_csv(asana).unwrap();
        assert_eq!(rows[0].title, "Write docs");
        assert_eq!(rows[0].assignees, vec!["Layla"]);

        let (title, body) = html_to_doc(
            "<html><head><title>My Page</title></head><body><h1>Hello</h1><p>World</p><ul><li>One</li></ul></body></html>",
        );
        assert_eq!(title, "My Page");
        assert!(body.contains("Hello"), "{body}");
        assert!(body.contains("- One"), "{body}");

        let docx = make_zip(&[(
            "word/document.xml",
            "<w:document><w:body><w:p><w:r><w:t>First para</w:t></w:r></w:p><w:p><w:r><w:t>Second para</w:t></w:r></w:p></w:body></w:document>",
        )]);
        let (title, body) = docx_to_doc(&docx).unwrap();
        assert_eq!(title, "First para");
        assert!(body.contains("Second para"));
    }
}
