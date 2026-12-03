//! Core domain types for Maham.
//!
//! Everything in this module is platform agnostic and free of UI concerns.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

pub type TaskId = String;

/// Storage identity of a task: `id` for unfiled tasks, `list/id` when the
/// task's Markdown file lives in a list folder.
pub type TaskKey = String;

/// Lifecycle state of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    #[serde(alias = "open", alias = "inbox", alias = "pending")]
    Todo,
    #[serde(
        alias = "in-progress",
        alias = "inprogress",
        alias = "in progress",
        alias = "doing",
        alias = "active"
    )]
    InProgress,
    #[serde(alias = "complete", alias = "completed", alias = "closed")]
    Done,
}

impl Status {
    pub const ALL: [Status; 3] = [Status::Todo, Status::InProgress, Status::Done];

    pub fn label(self) -> &'static str {
        match self {
            Status::Todo => "To do",
            Status::InProgress => "In progress",
            Status::Done => "Done",
        }
    }

    /// The canonical value written to YAML frontmatter.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Todo => "todo",
            Status::InProgress => "in_progress",
            Status::Done => "done",
        }
    }

    pub fn is_done(self) -> bool {
        self == Status::Done
    }

    /// What a checkbox click should do: unfinished tasks become done and
    /// completed tasks return to the todo state.
    pub fn toggled(self) -> Self {
        if self.is_done() {
            Status::Todo
        } else {
            Status::Done
        }
    }
}

/// Task priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    #[serde(alias = "minor", alias = "later")]
    Low,
    #[default]
    #[serde(alias = "normal", alias = "default")]
    Medium,
    #[serde(alias = "urgent", alias = "critical")]
    High,
}

impl Priority {
    pub const ALL: [Priority; 3] = [Priority::Low, Priority::Medium, Priority::High];

    pub fn label(self) -> &'static str {
        match self {
            Priority::Low => "Low",
            Priority::Medium => "Medium",
            Priority::High => "High",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Priority::Low => "low",
            Priority::Medium => "medium",
            Priority::High => "high",
        }
    }

    /// Higher priority sorts first.
    pub fn rank(self) -> u8 {
        match self {
            Priority::Low => 0,
            Priority::Medium => 1,
            Priority::High => 2,
        }
    }
}

/// A typed value stored in a custom field.
///
/// Dates and selects are stored as text; the field definition decides how the
/// value is presented and edited.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FieldValue {
    Text(String),
    Number(f64),
    Bool(bool),
}

impl FieldValue {
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }
}

/// One checklist item inside a task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecklistItem {
    #[serde(default)]
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

impl ChecklistItem {
    pub fn new(text: impl Into<String>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        let now = Utc::now();
        Self {
            id: format!(
                "i{}-{}",
                now.timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            text: text.into().trim().to_owned(),
            done: false,
        }
    }
}

/// A named checklist inside a task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checklist {
    #[serde(default)]
    pub id: String,
    #[serde(default = "default_checklist_name")]
    pub name: String,
    #[serde(default)]
    pub items: Vec<ChecklistItem>,
}

fn default_checklist_name() -> String {
    "Checklist".to_owned()
}

impl Checklist {
    pub fn new(name: impl Into<String>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        let now = Utc::now();
        let name = name.into().trim().to_owned();
        Self {
            id: format!(
                "c{}-{}",
                now.timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            name: if name.is_empty() {
                default_checklist_name()
            } else {
                name
            },
            items: Vec::new(),
        }
    }
}

/// A single Markdown-backed task.
///
/// The `id` doubles as the file stem under `<workspace>/tasks/`, so it must
/// only contain characters that are safe on every supported platform.
///
/// `list` is not part of the file format: the task's folder is the list. It is
/// filled in by the store from the file's location, so moving the file in
/// Obsidian or Explorer moves the task between lists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: TaskId,
    #[serde(default, skip)]
    pub list: Option<String>,
    /// Parent task key for a subtask. `None` for top-level tasks.
    #[serde(default)]
    pub parent: Option<TaskKey>,
    /// Tasks this task is waiting on. Blocking links are derived by reverse
    /// lookup so the two sides cannot drift.
    #[serde(default)]
    pub waiting_on: Vec<TaskKey>,
    pub title: String,
    pub status: Status,
    pub priority: Priority,
    pub tags: Vec<String>,
    /// Local assignee names. A person registry can resolve these to avatars
    /// later; the Markdown file stays readable without one.
    #[serde(default)]
    pub assignees: Vec<String>,
    pub due_date: Option<NaiveDate>,
    pub created_at: DateTime<Utc>,
    /// Archived tasks stay on disk but disappear from normal views.
    #[serde(default)]
    pub archived: bool,
    /// Free-form Markdown notes, including checklists.
    pub body: String,
    /// Values for workspace-defined custom fields, keyed by field id.
    #[serde(default)]
    pub fields: BTreeMap<String, FieldValue>,
    /// Local comments, stored in the task's YAML frontmatter.
    #[serde(default)]
    pub comments: Vec<Comment>,
    /// Named checklists stored in the task's YAML frontmatter.
    #[serde(default)]
    pub checklists: Vec<Checklist>,
}

/// A comment on a task. Author and timestamp stay in the Markdown frontmatter
/// so comments survive moves between tools without an account or database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    #[serde(default)]
    pub id: String,
    #[serde(default = "default_author")]
    pub author: String,
    #[serde(default = "Utc::now")]
    pub created_at: DateTime<Utc>,
    pub body: String,
}

fn default_author() -> String {
    "You".to_owned()
}

impl Comment {
    pub fn new(body: impl Into<String>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        let now = Utc::now();
        Self {
            id: format!(
                "c{}-{}",
                now.timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            author: default_author(),
            created_at: now,
            body: body.into().trim().to_owned(),
        }
    }
}

impl Task {
    pub fn new(id: impl Into<String>, title: impl Into<String>, created_at: DateTime<Utc>) -> Self {
        Self {
            id: id.into(),
            list: None,
            parent: None,
            waiting_on: Vec::new(),
            title: title.into().trim().to_owned(),
            status: Status::Todo,
            priority: Priority::Medium,
            tags: Vec::new(),
            assignees: Vec::new(),
            due_date: None,
            created_at,
            archived: false,
            body: String::new(),
            fields: BTreeMap::new(),
            comments: Vec::new(),
            checklists: Vec::new(),
        }
    }

    pub fn is_done(&self) -> bool {
        self.status.is_done()
    }

    /// Value of a custom field, if the task has one.
    pub fn field(&self, id: &str) -> Option<&FieldValue> {
        self.fields.get(id)
    }

    /// Sets or clears a custom field value.
    pub fn set_field(&mut self, id: &str, value: Option<FieldValue>) {
        match value {
            Some(value) => {
                self.fields.insert(id.to_owned(), value);
            }
            None => {
                self.fields.remove(id);
            }
        }
    }

    /// Unique identity across the workspace. Two lists may contain a file with
    /// the same stem; the list name keeps the keys distinct.
    pub fn key(&self) -> TaskKey {
        task_key(self.list.as_deref(), &self.id)
    }

    /// Path relative to the workspace's `tasks/` folder, for display.
    pub fn relative_file_path(&self) -> String {
        match &self.list {
            Some(list) => format!("{list}/{}.md", self.id),
            None => format!("{}.md", self.id),
        }
    }

    /// Due date used for sorting: missing dates go to the bottom.
    pub fn due_rank(&self) -> (u8, NaiveDate) {
        match self.due_date {
            Some(date) => (0, date),
            None => (1, NaiveDate::MAX),
        }
    }

    /// Human readable due marker for row rendering (`None` when no date).
    pub fn due_label(&self, today: NaiveDate) -> Option<String> {
        let due = self.due_date?;
        let label = if due == today {
            "Today".to_owned()
        } else if due == today + chrono::Days::new(1) {
            "Tomorrow".to_owned()
        } else if due < today {
            format!("Overdue · {}", due.format("%b %-d"))
        } else if due <= today + chrono::Days::new(7) {
            due.format("%a").to_string()
        } else {
            due.format("%b %-d").to_string()
        };
        Some(label)
    }

    pub fn matches_query(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        self.title.to_lowercase().contains(&query)
            || self.body.to_lowercase().contains(&query)
            || self
                .tags
                .iter()
                .any(|tag| tag.to_lowercase().contains(&query))
            || self
                .assignees
                .iter()
                .any(|person| person.to_lowercase().contains(&query))
    }

    /// Merges a patch into this task. Missing fields are left untouched.
    pub fn apply_patch(&mut self, patch: &TaskPatch) {
        if let Some(title) = &patch.title {
            self.title = title.trim().to_owned();
        }
        if let Some(status) = patch.status {
            self.status = status;
        }
        if let Some(priority) = patch.priority {
            self.priority = priority;
        }
        if let Some(tags) = &patch.tags {
            self.tags = normalize_tags(tags.iter().cloned());
        }
        if let Some(assignees) = &patch.assignees {
            self.assignees = normalize_assignees(assignees.iter().cloned());
        }
        if let Some(checklists) = &patch.checklists {
            self.checklists = checklists
                .iter()
                .filter_map(|checklist| {
                    let name = checklist.name.trim();
                    if name.is_empty() {
                        return None;
                    }
                    let mut normalized = checklist.clone();
                    normalized.name = name.to_owned();
                    normalized.items.retain_mut(|item| {
                        item.text = item.text.trim().to_owned();
                        !item.text.is_empty()
                    });
                    Some(normalized)
                })
                .collect();
        }
        if let Some(due) = patch.due_date {
            self.due_date = due;
        }
        if let Some(body) = &patch.body {
            self.body = body.clone();
        }
    }
}

/// Partial update to a task. `due_date: Some(None)` explicitly clears the date.
#[derive(Debug, Clone, Default)]
pub struct TaskPatch {
    pub title: Option<String>,
    pub status: Option<Status>,
    pub priority: Option<Priority>,
    pub tags: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
    pub checklists: Option<Vec<Checklist>>,
    pub due_date: Option<Option<NaiveDate>>,
    pub body: Option<String>,
}

impl TaskPatch {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.status.is_none()
            && self.priority.is_none()
            && self.tags.is_none()
            && self.assignees.is_none()
            && self.checklists.is_none()
            && self.due_date.is_none()
            && self.body.is_none()
    }
}

/// Trims tags, strips leading `#`, removes empties and de-duplicates while
/// preserving the caller's spelling and order.
pub fn normalize_tags<I>(tags: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    let mut out: Vec<String> = Vec::new();
    for raw in tags {
        let tag = raw.trim().trim_start_matches('#').trim();
        if tag.is_empty() {
            continue;
        }
        if !out
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(tag))
        {
            out.push(tag.to_owned());
        }
    }
    out
}

/// Trims assignee names, strips a leading `@`, removes empties, and
/// de-duplicates case-insensitively while preserving the caller's spelling.
pub fn normalize_assignees<I>(people: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    let mut out: Vec<String> = Vec::new();
    for raw in people {
        let person = raw.trim().trim_start_matches('@').trim();
        if person.is_empty() {
            continue;
        }
        if !out
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(person))
        {
            out.push(person.to_owned());
        }
    }
    out
}

/// Turns a title into a safe, human-readable file stem component.
pub fn slugify(title: &str) -> String {
    let mut slug = String::new();
    let mut last_was_dash = false;
    for ch in title.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                slug.push(lower);
            }
            last_was_dash = false;
        } else if !last_was_dash && !slug.is_empty() {
            slug.push('-');
            last_was_dash = true;
        }
        if slug.chars().count() >= 48 {
            break;
        }
    }
    let slug = slug.trim_matches('-').to_owned();
    if slug.is_empty() {
        "task".to_owned()
    } else {
        slug
    }
}

/// Builds a date-prefixed id, e.g. `2026-11-27-buy-groceries`.
pub fn task_id_for(title: &str, date: NaiveDate) -> String {
    format!("{}-{}", date.format("%Y-%m-%d"), slugify(title))
}

/// Recovers a readable title from an id when a file has no frontmatter.
pub fn title_from_id(id: &str) -> String {
    let without_date = if id.len() > 11
        && id.as_bytes().get(4) == Some(&b'-')
        && id.as_bytes().get(7) == Some(&b'-')
        && id.as_bytes().get(10) == Some(&b'-')
    {
        &id[11..]
    } else {
        id
    };
    let words: Vec<String> = without_date
        .split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect();
    if words.is_empty() {
        "Untitled task".to_owned()
    } else {
        words.join(" ")
    }
}

/// Builds the storage key used by the store and the engine.
pub fn task_key(list: Option<&str>, id: &str) -> TaskKey {
    match list {
        Some(list) => format!("{list}/{id}"),
        None => id.to_owned(),
    }
}

/// Joins a space and list name into the list identity stored in `Task::list`.
pub fn list_key(space: &str, name: &str) -> String {
    format!("{space}/{name}")
}

/// Joins a space, optional folder, and list name into a list identity.
pub fn list_key_in(space: &str, folder: Option<&str>, name: &str) -> String {
    match folder {
        Some(folder) => format!("{space}/{folder}/{name}"),
        None => list_key(space, name),
    }
}

/// Splits a list identity into `(space, rest)`. `rest` is the list name for a
/// space-level list, or `Folder/List` for a list inside a folder. A legacy list
/// has no space.
pub fn split_list_key(key: &str) -> Option<(Option<&str>, &str)> {
    let Some((space, rest)) = key.split_once('/') else {
        return is_valid_list_name(key).then_some((None, key));
    };
    if !is_valid_list_name(space) {
        return None;
    }
    let mut parts = rest.split('/');
    let first = parts.next()?;
    if !is_valid_list_name(first) {
        return None;
    }
    match parts.next() {
        None => Some((Some(space), rest)),
        Some(name) => {
            (is_valid_list_name(name) && parts.next().is_none()).then_some((Some(space), rest))
        }
    }
}

/// Display name of a list identity, without its space or folder.
pub fn list_name(key: &str) -> &str {
    key.rsplit_once('/').map_or(key, |(_, name)| name)
}

/// Space of a list identity, if it has one.
pub fn list_space(key: &str) -> Option<&str> {
    split_list_key(key).and_then(|(space, _)| space)
}

/// Folder of a list identity, if it has one.
pub fn list_folder(key: &str) -> Option<&str> {
    split_list_key(key)
        .and_then(|(_, rest)| rest.split_once('/'))
        .map(|(folder, _)| folder)
}

/// True when `key` is a safe list identity (legacy name, `Space/List`, or
/// `Space/Folder/List`).
pub fn is_valid_list_key(key: &str) -> bool {
    split_list_key(key).is_some()
}

/// Splits a storage key into `(space, list, id)`. `list` is the list identity
/// without the space and may contain a folder (`Folder/List`). Legacy keys have
/// a list but no space.
pub fn split_task_key(key: &str) -> Option<(Option<&str>, Option<&str>, &str)> {
    let Some((rest, id)) = key.rsplit_once('/') else {
        return is_valid_task_id(key).then_some((None, None, key));
    };
    if !is_valid_task_id(id) {
        return None;
    }
    let Some((space, list_rest)) = rest.split_once('/') else {
        return is_valid_list_name(rest).then_some((None, Some(rest), id));
    };
    if !is_valid_list_name(space) {
        return None;
    }
    let mut parts = list_rest.split('/');
    let first = parts.next()?;
    if !is_valid_list_name(first) {
        return None;
    }
    match parts.next() {
        None => Some((Some(space), Some(list_rest), id)),
        Some(name) => (is_valid_list_name(name) && parts.next().is_none()).then_some((
            Some(space),
            Some(list_rest),
            id,
        )),
    }
}

const WINDOWS_RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// True when a folder name is safe to use as a list directly inside `tasks/`.
///
/// List names are human-readable folder names, so spaces and Unicode are
/// allowed; path separators, hidden names, and Windows-reserved names are not.
pub fn is_valid_list_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 80
        || name.trim() != name
        || name.starts_with('.')
        || name.ends_with('.')
    {
        return false;
    }
    if name.chars().any(|ch| {
        matches!(
            ch,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
        ) || ch.is_control()
    }) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_ascii_uppercase();
    !WINDOWS_RESERVED_NAMES.contains(&upper.as_str())
}

/// True when an id is safe to use as a file name and cannot escape `tasks/`.
///
/// Generated ids are strict slugs, but this deliberately accepts spaces and
/// other harmless characters so hand-created Markdown files keep working.
pub fn is_valid_task_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && !id.starts_with('.')
        && id != ".."
        && !id.chars().any(|ch| {
            matches!(
                ch,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugifies_titles() {
        assert_eq!(slugify("Buy groceries"), "buy-groceries");
        assert_eq!(slugify("  Ship the  MVP!!  "), "ship-the-mvp");
        assert_eq!(slugify("ملح"), "ملح");
        assert_eq!(slugify("!!!"), "task");
    }

    #[test]
    fn ids_are_safe() {
        assert!(is_valid_task_id("2026-11-27-buy-groceries"));
        assert!(!is_valid_task_id("../escape"));
        assert!(!is_valid_task_id("has/slash"));
        assert!(!is_valid_task_id(""));
    }

    #[test]
    fn list_names_are_safe_folder_names() {
        assert!(is_valid_list_name("Work"));
        assert!(is_valid_list_name("Home projects"));
        assert!(is_valid_list_name("العمل"));
        assert!(!is_valid_list_name(""));
        assert!(!is_valid_list_name(" Work"));
        assert!(!is_valid_list_name("Work."));
        assert!(!is_valid_list_name(".hidden"));
        assert!(!is_valid_list_name("a/b"));
        assert!(!is_valid_list_name("../escape"));
        assert!(!is_valid_list_name("CON"));
        assert!(!is_valid_list_name("com1.notes"));
    }

    #[test]
    fn keys_round_trip_lists_and_ids() {
        let key = task_key(Some("Work"), "2026-11-27-buy-groceries");
        assert_eq!(key, "Work/2026-11-27-buy-groceries");
        assert_eq!(
            split_task_key(&key),
            Some((None, Some("Work"), "2026-11-27-buy-groceries"))
        );

        let nested = task_key(Some("Team/Work"), "2026-11-27-buy-groceries");
        assert_eq!(nested, "Team/Work/2026-11-27-buy-groceries");
        assert_eq!(
            split_task_key(&nested),
            Some((Some("Team"), Some("Work"), "2026-11-27-buy-groceries"))
        );

        let folded = task_key(Some("Team/Design/Work"), "2026-11-27-buy-groceries");
        assert_eq!(folded, "Team/Design/Work/2026-11-27-buy-groceries");
        assert_eq!(
            split_task_key(&folded),
            Some((
                Some("Team"),
                Some("Design/Work"),
                "2026-11-27-buy-groceries"
            ))
        );

        assert_eq!(list_key("Team", "Work"), "Team/Work");
        assert_eq!(
            list_key_in("Team", Some("Design"), "Work"),
            "Team/Design/Work"
        );
        assert_eq!(split_list_key("Team/Work"), Some((Some("Team"), "Work")));
        assert_eq!(
            split_list_key("Team/Design/Work"),
            Some((Some("Team"), "Design/Work"))
        );
        assert_eq!(list_name("Team/Work"), "Work");
        assert_eq!(list_name("Team/Design/Work"), "Work");
        assert_eq!(list_space("Team/Work"), Some("Team"));
        assert_eq!(list_space("Work"), None);
        assert_eq!(list_folder("Team/Design/Work"), Some("Design"));
        assert_eq!(list_folder("Team/Work"), None);

        assert_eq!(
            split_task_key("2026-11-27-buy-groceries"),
            Some((None, None, "2026-11-27-buy-groceries"))
        );
        assert_eq!(split_task_key("Work/../escape"), None);
        assert_eq!(split_task_key("Work/a/b/c/d"), None);
    }

    #[test]
    fn task_key_includes_the_list() {
        let mut task = Task::new("same-id", "Same id", Utc::now());
        assert_eq!(task.key(), "same-id");
        assert_eq!(task.relative_file_path(), "same-id.md");
        task.list = Some("Work".to_owned());
        assert_eq!(task.key(), "Work/same-id");
        assert_eq!(task.relative_file_path(), "Work/same-id.md");
        task.list = Some("Team/Work".to_owned());
        assert_eq!(task.key(), "Team/Work/same-id");
        assert_eq!(task.relative_file_path(), "Team/Work/same-id.md");
    }

    #[test]
    fn tags_are_normalized() {
        let tags = normalize_tags([
            " work ".to_owned(),
            "#mvp".to_owned(),
            String::new(),
            "Work".to_owned(),
            "personal".to_owned(),
        ]);
        assert_eq!(tags, vec!["work", "mvp", "personal"]);
    }

    #[test]
    fn assignees_are_normalized() {
        let people = normalize_assignees([
            " Zakher ".to_owned(),
            "@Layla".to_owned(),
            String::new(),
            "zakher".to_owned(),
        ]);
        assert_eq!(people, vec!["Zakher", "Layla"]);
    }

    #[test]
    fn title_from_id_is_readable() {
        assert_eq!(title_from_id("2026-11-27-buy-groceries"), "Buy Groceries");
    }
}
