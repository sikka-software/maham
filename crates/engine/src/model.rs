//! Core domain types for Maham.
//!
//! Everything in this module is platform agnostic and free of UI concerns.

use std::collections::BTreeMap;

use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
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

    /// The canonical value written to YAML frontmatter for built-in statuses.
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

    /// Default catalogue colour for a built-in status kind.
    pub fn default_color(self) -> &'static str {
        match self {
            Status::Todo => "#87909E",
            Status::InProgress => "#4A9EFF",
            Status::Done => "#2ECC71",
        }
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

/// Unresolved work that a task still carries when it is closed.
///
/// The counts feed the close-warning dialog. They cover direct open subtasks,
/// unchecked checklist items, and dependencies whose task is still open.
/// Dangling dependency ids are not tasks, so they are reported separately by
/// [`crate::Engine::unresolved_dependencies`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CompletionWarnings {
    pub open_subtasks: usize,
    pub open_checklist_items: usize,
    pub unfinished_dependencies: usize,
    pub missing_fields: usize,
}

impl CompletionWarnings {
    pub fn is_empty(&self) -> bool {
        self.open_subtasks == 0
            && self.open_checklist_items == 0
            && self.unfinished_dependencies == 0
            && self.missing_fields == 0
    }

    pub fn total(&self) -> usize {
        self.open_subtasks
            + self.open_checklist_items
            + self.unfinished_dependencies
            + self.missing_fields
    }
}

/// Shifts a calendar date by whole days, keeping any time-of-day semantics at
/// the caller. Dates use `NaiveDate`, so there is no clock component to lose.
pub fn shift_date(date: NaiveDate, days: i64) -> NaiveDate {
    date.checked_add_signed(chrono::Duration::days(days))
        .unwrap_or(date)
}

/// Whole-day distance from `from` to `to`; negative when `to` is earlier.
pub fn day_delta(from: NaiveDate, to: NaiveDate) -> i64 {
    (to - from).num_days()
}

/// One user-defined status in a workspace or list catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusDef {
    pub id: String,
    pub name: String,
    /// Hex colour such as `#87909E`.
    #[serde(default = "default_status_color")]
    pub color: String,
    #[serde(default)]
    pub kind: Status,
    #[serde(default)]
    pub order: u32,
    #[serde(default)]
    pub default: bool,
}

fn default_status_color() -> String {
    Status::Todo.default_color().to_owned()
}

pub fn default_status_id() -> String {
    "todo".to_owned()
}

pub fn default_task_type() -> String {
    "task".to_owned()
}

/// A workspace task type such as Task, Bug, or Feature. Types are metadata
/// only: the Markdown file stores the stable id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskTypeDef {
    pub id: String,
    pub name: String,
    #[serde(default = "default_task_type_color")]
    pub color: String,
    #[serde(default)]
    pub icon: String,
    /// Optional Space scope. `None` keeps the type workspace-wide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    /// Optional folder identity (`Space/Folder`) scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Optional list identity scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
}

impl TaskTypeDef {
    /// True when the type belongs at the given location. List scope wins over
    /// folder scope, which wins over Space scope.
    pub fn applies_to(
        &self,
        space: Option<&str>,
        folder: Option<&str>,
        list: Option<&str>,
    ) -> bool {
        if let Some(scope) = &self.list {
            return list.is_some_and(|list| scope.eq_ignore_ascii_case(list));
        }
        if let Some(scope) = &self.folder {
            return match (space, folder) {
                (Some(space), Some(folder)) => {
                    scope.eq_ignore_ascii_case(&format!("{space}/{folder}"))
                }
                _ => false,
            };
        }
        if let Some(scope) = &self.space {
            return space.is_some_and(|space| scope.eq_ignore_ascii_case(space));
        }
        true
    }

    /// Workspace, Space, folder, or list label for Settings and the type
    /// manager.
    pub fn scope_label(&self) -> Option<String> {
        if let Some(list) = &self.list {
            return Some(format!("List · {list}"));
        }
        if let Some(folder) = &self.folder {
            return Some(format!("Folder · {folder}"));
        }
        self.space.as_ref().map(|space| format!("Space · {space}"))
    }

    /// Trims and keeps only the nearest scope.
    pub(crate) fn normalize_scope(&mut self) {
        self.space = normalize_type_scope(self.space.take());
        self.folder = normalize_type_scope(self.folder.take());
        self.list = normalize_type_scope(self.list.take());
        if self.list.is_some() {
            self.space = None;
            self.folder = None;
        } else if self.folder.is_some() {
            self.space = None;
        }
    }

    pub(crate) fn scope_rank(&self) -> u8 {
        if self.list.is_some() {
            3
        } else if self.folder.is_some() {
            2
        } else if self.space.is_some() {
            1
        } else {
            0
        }
    }
}

fn normalize_type_scope(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

pub fn default_task_type_color() -> String {
    "#7B68EE".to_owned()
}

/// Icon ids a task type may use. They name the built-in Lucide glyphs that the
/// task type picker, table column, board cards, and manager can paint.
pub const TASK_TYPE_ICONS: [&str; 16] = [
    "list",
    "bug",
    "sparkles",
    "lightbulb",
    "flag",
    "star",
    "check-circle",
    "flask",
    "trophy",
    "calendar",
    "clock",
    "tag",
    "folder",
    "doc",
    "chart",
    "users",
];

/// True when `icon` names a built-in task type icon.
pub fn is_task_type_icon(icon: &str) -> bool {
    TASK_TYPE_ICONS.contains(&icon)
}

/// True for a six-digit `#RRGGBB` colour.
pub fn is_hex_color(raw: &str) -> bool {
    let color = raw.trim();
    color.len() == 7
        && color.starts_with('#')
        && color[1..].chars().all(|ch| ch.is_ascii_hexdigit())
}

impl StatusDef {
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: Status, color: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            color: color.to_owned(),
            kind,
            order: 0,
            default: false,
        }
    }
}

/// Task priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    #[default]
    #[serde(alias = "no_priority", alias = "no-priority")]
    None,
    #[serde(alias = "minor", alias = "later")]
    Low,
    #[serde(alias = "medium", alias = "default")]
    Normal,
    #[serde(alias = "critical")]
    High,
    Urgent,
}

impl Priority {
    pub const ALL: [Priority; 5] = [
        Priority::Urgent,
        Priority::High,
        Priority::Normal,
        Priority::Low,
        Priority::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Priority::None => "No priority",
            Priority::Low => "Low",
            Priority::Normal => "Normal",
            Priority::High => "High",
            Priority::Urgent => "Urgent",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Priority::None => "none",
            Priority::Low => "low",
            Priority::Normal => "normal",
            Priority::High => "high",
            Priority::Urgent => "urgent",
        }
    }

    /// Higher priority sorts first.
    pub fn rank(self) -> u8 {
        match self {
            Priority::None => 0,
            Priority::Low => 1,
            Priority::Normal => 2,
            Priority::High => 3,
            Priority::Urgent => 4,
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
    List(Vec<String>),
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

    pub fn as_list(&self) -> Option<&[String]> {
        match self {
            Self::List(values) => Some(values),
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

    /// A plain-text rendering used by summaries, sorting, and search.
    pub fn display_text(&self) -> String {
        match self {
            Self::List(values) => values.join(", "),
            Self::Text(value) => value.clone(),
            Self::Number(value) => {
                if value.fract() == 0.0 && value.abs() < 1e15 {
                    format!("{}", *value as i64)
                } else {
                    value.to_string()
                }
            }
            Self::Bool(value) => value.to_string(),
        }
    }
}

/// A local person in the workspace registry. Tasks keep storing names in
/// frontmatter; the registry supplies stable colours, titles, and contact data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub email: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default = "default_person_color")]
    pub color: String,
    /// `person` for the local user, `agent` for a local AI teammate.
    #[serde(default = "default_person_kind")]
    pub kind: String,
    /// Deactivated people stay in the registry and keep their existing task
    /// assignments, but pickers leave them out of new selections.
    #[serde(default = "default_true")]
    pub active: bool,
    #[serde(default)]
    pub archived: bool,
}

fn default_person_color() -> String {
    "#7B68EE".to_owned()
}

fn default_person_kind() -> String {
    "person".to_owned()
}

impl Person {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into().trim().to_owned(),
            email: String::new(),
            title: String::new(),
            color: default_person_color(),
            kind: default_person_kind(),
            active: true,
            archived: false,
        }
    }

    /// Whether this person can be picked for new assignments and mentions.
    pub fn is_agent(&self) -> bool {
        self.kind.eq_ignore_ascii_case("agent")
    }

    pub fn is_active(&self) -> bool {
        self.active && !self.archived
    }
}

/// Visual style for a Whiteboard node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhiteboardNodeKind {
    Sticky,
    Rectangle,
    Ellipse,
    Text,
}

impl WhiteboardNodeKind {
    pub fn label(self) -> &'static str {
        match self {
            WhiteboardNodeKind::Sticky => "Sticky note",
            WhiteboardNodeKind::Rectangle => "Rectangle",
            WhiteboardNodeKind::Ellipse => "Ellipse",
            WhiteboardNodeKind::Text => "Text",
        }
    }
}

/// One freely positioned item on a Whiteboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhiteboardNode {
    #[serde(default)]
    pub id: String,
    pub kind: WhiteboardNodeKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub text: String,
    #[serde(default = "default_whiteboard_node_color")]
    pub color: String,
}

fn default_whiteboard_node_color() -> String {
    "#FFD166".to_owned()
}

impl WhiteboardNode {
    pub fn new(
        id: impl Into<String>,
        kind: WhiteboardNodeKind,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            x,
            y,
            w,
            h,
            text: String::new(),
            color: default_whiteboard_node_color(),
        }
    }
}

/// A directed connector between two Whiteboard nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhiteboardEdge {
    #[serde(default)]
    pub id: String,
    pub from: String,
    pub to: String,
}

impl WhiteboardEdge {
    pub fn new(id: impl Into<String>, from: impl Into<String>, to: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            from: from.into(),
            to: to.into(),
        }
    }
}

/// A local infinite canvas stored with the workspace configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Whiteboard {
    pub id: String,
    pub name: String,
    #[serde(default = "default_whiteboard_background")]
    pub background: String,
    #[serde(default)]
    pub nodes: Vec<WhiteboardNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<WhiteboardEdge>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn default_whiteboard_background() -> String {
    "dots".to_owned()
}

impl Whiteboard {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: id.into(),
            name: name.into().trim().to_owned(),
            background: default_whiteboard_background(),
            nodes: Vec::new(),
            edges: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }
}

/// How many runs each automation keeps. Newest runs are stored first.
pub const MAX_AUTOMATION_RUNS: usize = 20;

/// One recorded automation execution, kept for the automation's run history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationRun {
    /// When the automation fired, in UTC.
    pub at: DateTime<Utc>,
    /// The trigger label at the time of the run.
    pub trigger: String,
    /// Storage key of the task that triggered the automation.
    pub task_key: String,
    /// Title of the task that triggered the automation.
    pub task_title: String,
    /// Human-readable summary of the action that ran.
    pub action: String,
    /// Why the action could not be applied. `None` means the run succeeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One local automation: a single trigger and a single action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub trigger: AutomationTrigger,
    pub action: AutomationAction,
    /// Recent runs, newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<AutomationRun>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AutomationTrigger {
    TaskCreated,
    StatusChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<String>,
    },
    PriorityChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        priority: Option<Priority>,
    },
    AssigneeAdded,
    DueDateSet,
    CommentAdded,
}

impl AutomationTrigger {
    pub fn label(&self) -> String {
        match self {
            AutomationTrigger::TaskCreated => "Task created".to_owned(),
            AutomationTrigger::StatusChanged { status } => match status {
                Some(status) => format!("Status changes to {status}"),
                None => "Status changes".to_owned(),
            },
            AutomationTrigger::PriorityChanged { priority } => match priority {
                Some(priority) => format!("Priority changes to {}", priority.label()),
                None => "Priority changes".to_owned(),
            },
            AutomationTrigger::AssigneeAdded => "Assignee added".to_owned(),
            AutomationTrigger::DueDateSet => "Due date set".to_owned(),
            AutomationTrigger::CommentAdded => "Comment added".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AutomationAction {
    SetStatus { status: String },
    SetPriority { priority: Priority },
    AddAssignee { person: String },
    AddTag { tag: String },
    SetDueDate { offset_days: i64 },
    AddComment { body: String },
}

impl AutomationAction {
    pub fn label(&self) -> String {
        match self {
            AutomationAction::SetStatus { status } => format!("Set status to {status}"),
            AutomationAction::SetPriority { priority } => {
                format!("Set priority to {}", priority.label())
            }
            AutomationAction::AddAssignee { person } => format!("Assign {person}"),
            AutomationAction::AddTag { tag } => format!("Add tag #{tag}"),
            AutomationAction::SetDueDate { offset_days } => {
                format!("Set due date in {offset_days} day(s)")
            }
            AutomationAction::AddComment { body } => format!("Comment: {body}"),
        }
    }
}

impl Automation {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        trigger: AutomationTrigger,
        action: AutomationAction,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into().trim().to_owned(),
            enabled: true,
            trigger,
            action,
            runs: Vec::new(),
        }
    }

    /// Records a run at the front of the history and drops the oldest entries.
    pub fn push_run(&mut self, run: AutomationRun) {
        self.runs.insert(0, run);
        self.runs.truncate(MAX_AUTOMATION_RUNS);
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
    /// Assignee name kept as plain text, matching task assignees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<NaiveDate>,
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
            assignee: None,
            due_date: None,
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

/// A file attached to a task. `path` is relative to the workspace `tasks/`
/// directory so moving the workspace keeps the link valid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub size: u64,
}

impl Attachment {
    pub fn new(name: impl Into<String>, path: impl Into<String>, size: u64) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        Self {
            id: format!(
                "a{}-{}",
                Utc::now().timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            name: name.into(),
            path: path.into(),
            size,
        }
    }
}

/// One tracked-time segment. A segment with no `end` is the running timer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default = "Utc::now")]
    pub start: DateTime<Utc>,
    #[serde(default)]
    pub end: Option<DateTime<Utc>>,
    /// Stored seconds. Running entries store `0` and derive elapsed time.
    #[serde(default)]
    pub duration: u64,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub billable: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl TimeEntry {
    fn next_id(prefix: &str) -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        format!(
            "{prefix}{}-{}",
            Utc::now().timestamp_millis(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        )
    }

    pub fn running(start: DateTime<Utc>) -> Self {
        Self {
            id: Self::next_id("t"),
            start,
            end: None,
            duration: 0,
            description: String::new(),
            billable: false,
            tags: Vec::new(),
        }
    }

    pub fn manual(start: DateTime<Utc>, duration: u64) -> Self {
        Self {
            id: Self::next_id("t"),
            start,
            end: Some(start + chrono::Duration::seconds(duration as i64)),
            duration,
            description: String::new(),
            billable: false,
            tags: Vec::new(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.end.is_none()
    }

    /// Seconds this entry contributes at `now`, including a live timer.
    pub fn seconds_at(&self, now: DateTime<Utc>) -> u64 {
        if self.is_running() {
            (now - self.start).num_seconds().max(0) as u64
        } else {
            self.duration
        }
    }

    pub fn stop(&mut self, now: DateTime<Utc>) {
        if self.end.is_none() {
            self.end = Some(now);
            self.duration = (now - self.start).num_seconds().max(0) as u64;
        }
    }
}

/// Formats seconds the way ClickUp labels tracked time: `2h 30m`, `45m`.
pub fn format_duration(seconds: u64) -> String {
    if seconds == 0 {
        return "0m".to_owned();
    }
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let rest = seconds % 60;
    if hours > 0 && minutes > 0 {
        format!("{hours}h {minutes}m")
    } else if hours > 0 {
        format!("{hours}h")
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        format!("{rest}s")
    }
}

/// Parses `1h 30m`, `1h30m`, `90m`, `1.5h`, `1:30`, or a bare minute count.
pub fn parse_duration(input: &str) -> Option<u64> {
    let text = input.trim().to_lowercase();
    if text.is_empty() {
        return None;
    }
    if let Some((hours, minutes)) = text.split_once(':') {
        let hours: f64 = hours.trim().parse().ok()?;
        let minutes: f64 = minutes.trim().parse().ok()?;
        let total = hours * 3600.0 + minutes * 60.0;
        return (total > 0.0).then(|| total.round() as u64);
    }
    let mut total = 0.0;
    let mut number = String::new();
    let mut saw_unit = false;
    for ch in text.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            number.push(ch);
        } else if ch.is_whitespace() {
            continue;
        } else {
            let value: f64 = number.parse().ok()?;
            number.clear();
            let multiplier = match ch {
                'h' => 3600.0,
                'm' => 60.0,
                's' => 1.0,
                _ => return None,
            };
            total += value * multiplier;
            saw_unit = true;
        }
    }
    if !number.is_empty() {
        let value: f64 = number.parse().ok()?;
        // A bare number is a minute count, like ClickUp's duration field.
        total += if saw_unit { value } else { value * 60.0 };
    }
    (total > 0.0).then(|| total.round() as u64)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecurrenceFrequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl RecurrenceFrequency {
    pub fn label(self) -> &'static str {
        match self {
            RecurrenceFrequency::Daily => "Daily",
            RecurrenceFrequency::Weekly => "Weekly",
            RecurrenceFrequency::Monthly => "Monthly",
            RecurrenceFrequency::Yearly => "Yearly",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            RecurrenceFrequency::Daily => "daily",
            RecurrenceFrequency::Weekly => "weekly",
            RecurrenceFrequency::Monthly => "monthly",
            RecurrenceFrequency::Yearly => "yearly",
        }
    }

    pub fn unit_label(self) -> &'static str {
        match self {
            RecurrenceFrequency::Daily => "day",
            RecurrenceFrequency::Weekly => "week",
            RecurrenceFrequency::Monthly => "month",
            RecurrenceFrequency::Yearly => "year",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recurrence {
    pub frequency: RecurrenceFrequency,
    #[serde(default = "default_recurrence_interval")]
    pub interval: u32,
}

fn default_recurrence_interval() -> u32 {
    1
}

impl Recurrence {
    pub fn new(frequency: RecurrenceFrequency) -> Self {
        Self {
            frequency,
            interval: 1,
        }
    }

    pub fn normalized(mut self) -> Self {
        self.interval = self.interval.clamp(1, 999);
        self
    }

    pub fn label(&self) -> String {
        if self.interval <= 1 {
            format!("Every {}", self.frequency.unit_label())
        } else {
            format!("Every {} {}s", self.interval, self.frequency.unit_label())
        }
    }

    /// Next due date after completing an occurrence on `date`.
    pub fn next_due(&self, date: NaiveDate) -> NaiveDate {
        match self.frequency {
            RecurrenceFrequency::Daily => date + chrono::Days::new(u64::from(self.interval.max(1))),
            RecurrenceFrequency::Weekly => {
                date + chrono::Days::new(u64::from(self.interval.max(1)) * 7)
            }
            RecurrenceFrequency::Monthly => {
                add_months_clamped(date, i32::try_from(self.interval.max(1)).unwrap_or(999))
            }
            RecurrenceFrequency::Yearly => add_months_clamped(
                date,
                i32::try_from(self.interval.max(1)).unwrap_or(999) * 12,
            ),
        }
    }
}

/// Adds calendar months, clamping to the last day of the target month.
fn add_months_clamped(date: NaiveDate, months: i32) -> NaiveDate {
    use chrono::{Datelike, Months};
    if let Some(shifted) = date.checked_add_months(Months::new(months.max(0) as u32)) {
        return shifted;
    }
    let total = date.year() * 12 + date.month0() as i32 + months.max(0);
    let year = total.div_euclid(12);
    let month = total.rem_euclid(12) as u32 + 1;
    (28..=31)
        .rev()
        .find_map(|day| NaiveDate::from_ymd_opt(year, month, day))
        .unwrap_or(date)
}

/// A local reminder attached to a task's due date. Reminders use 09:00 local
/// time on the due date as their anchor because tasks store date-only due
/// dates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    #[serde(default)]
    pub id: String,
    /// Minutes before 09:00 local on the due date. Zero means at that time.
    #[serde(default)]
    pub minutes_before: i64,
    /// An absolute reminder instant; when set it overrides the relative rule.
    #[serde(default)]
    pub at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub fired: bool,
}

impl Reminder {
    pub fn new(minutes_before: i64) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        Self {
            id: format!(
                "rm{}-{}",
                Utc::now().timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            minutes_before: minutes_before.max(0),
            at: None,
            fired: false,
        }
    }

    pub fn absolute(at: DateTime<Utc>) -> Self {
        let mut reminder = Self::new(0);
        reminder.at = Some(at);
        reminder
    }

    pub fn label(&self) -> String {
        if let Some(at) = self.at {
            return at.with_timezone(&Local).format("%b %-d, %H:%M").to_string();
        }
        match self.minutes_before {
            0 => "At due time (9:00)".to_owned(),
            60 => "1 hour before".to_owned(),
            1_440 => "1 day before".to_owned(),
            2_880 => "2 days before".to_owned(),
            10_080 => "1 week before".to_owned(),
            minutes if minutes % 1_440 == 0 => {
                format!("{} days before", minutes / 1_440)
            }
            minutes if minutes % 60 == 0 => {
                format!("{} hours before", minutes / 60)
            }
            minutes => format!("{minutes} minutes before"),
        }
    }

    pub fn fire_at(&self, due: Option<NaiveDate>) -> Option<DateTime<Local>> {
        if let Some(at) = self.at {
            return Some(at.with_timezone(&Local));
        }
        let due = due?;
        let naive = due.and_hms_opt(9, 0, 0)?;
        let base = Local.from_local_datetime(&naive).single()?;
        base.checked_sub_signed(chrono::Duration::minutes(self.minutes_before.max(0)))
    }
}

/// A reusable task blueprint stored in the workspace configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskTemplate {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub watchers: Vec<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub checklists: Vec<Checklist>,
    #[serde(default)]
    pub fields: BTreeMap<String, FieldValue>,
    #[serde(default)]
    pub time_estimate: Option<u64>,
    /// Status name captured when saving a list template. Task templates ignore it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status_name: String,
    /// Absolute dates for templates applied without shifting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<NaiveDate>,
    /// Day offsets relative to the day the template was saved, used when
    /// applying with "shift dates to today".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_offset_days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_offset_days: Option<i64>,
    /// Nested subtasks captured by a list template.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TaskTemplate>,
}

impl TaskTemplate {
    pub fn new(name: impl Into<String>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        Self {
            id: format!(
                "tt{}-{}",
                Utc::now().timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            name: name.into().trim().to_owned(),
            title: String::new(),
            priority: Priority::None,
            tags: Vec::new(),
            assignees: Vec::new(),
            watchers: Vec::new(),
            body: String::new(),
            checklists: Vec::new(),
            fields: BTreeMap::new(),
            time_estimate: None,
            status_name: String::new(),
            due_date: None,
            start_date: None,
            due_offset_days: None,
            start_offset_days: None,
            children: Vec::new(),
        }
    }

    pub fn from_task(name: impl Into<String>, task: &Task) -> Self {
        let mut template = Self::new(name);
        template.title = task.title.clone();
        template.priority = task.priority;
        template.tags = task.tags.clone();
        template.assignees = task.assignees.clone();
        template.watchers = task.watchers.clone();
        template.body = task.body.clone();
        template.checklists = task.checklists.clone();
        template.fields = task.fields.clone();
        template.time_estimate = task.time_estimate;
        template.status_name = task.status_name.clone();
        template.due_date = task.due_date;
        template.start_date = task.start_date;
        template
    }
}

/// What a task merge carries from the source into the target. Defaults merge
/// comments, attachments, checklists, time, and body text; the target keeps its
/// own field values unless `source_fields_win` is set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MergeOptions {
    pub comments: bool,
    pub attachments: bool,
    pub checklists: bool,
    pub time: bool,
    pub body: bool,
    pub source_fields_win: bool,
}

impl Default for MergeOptions {
    fn default() -> Self {
        Self {
            comments: true,
            attachments: true,
            checklists: true,
            time: true,
            body: true,
            source_fields_win: false,
        }
    }
}

/// What a task duplication should carry over. Defaults match the quick
/// duplicate: the task itself, its attachments, checklists, fields, and
/// estimates, without comments, tracked time, or subtasks.
///
/// `destination_list` is `None` for the source task's list. When duplicating
/// subtasks, every copy joins the destination list and `parent` links point at
/// the new copies; dependency links that leave the copied set are dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DuplicateOptions {
    pub include_subtasks: bool,
    pub include_comments: bool,
    pub include_attachments: bool,
    pub include_checklists: bool,
    pub include_fields: bool,
    pub include_time: bool,
    /// Destination list identity (`Space/List` or `Space/Folder/List`).
    pub destination_list: Option<String>,
}

impl Default for DuplicateOptions {
    fn default() -> Self {
        Self {
            include_subtasks: false,
            include_comments: false,
            include_attachments: true,
            include_checklists: true,
            include_fields: true,
            include_time: false,
            destination_list: None,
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
    /// Non-blocking related-task links. Reverse links are derived by lookup.
    #[serde(default)]
    pub related: Vec<TaskKey>,
    pub title: String,
    #[serde(default = "default_status_id")]
    pub status: String,
    /// Resolved from the workspace status catalogue; not written to disk.
    #[serde(skip)]
    pub status_kind: Status,
    /// Resolved display name; not written to disk.
    #[serde(skip)]
    pub status_name: String,
    /// Resolved hex colour; not written to disk.
    #[serde(skip)]
    pub status_color: String,
    /// Workspace task-type id, e.g. `task`, `bug`, or `feature`.
    #[serde(default = "default_task_type")]
    pub task_type: String,
    pub priority: Priority,
    pub tags: Vec<String>,
    /// Local assignee names. A person registry can resolve these to avatars
    /// later; the Markdown file stays readable without one.
    #[serde(default)]
    pub assignees: Vec<String>,
    /// People following the task; names stay readable without a registry.
    #[serde(default)]
    pub watchers: Vec<String>,
    #[serde(default)]
    pub due_date: Option<NaiveDate>,
    #[serde(default)]
    pub start_date: Option<NaiveDate>,
    /// When set, completing this task creates the next occurrence.
    #[serde(default)]
    pub recurrence: Option<Recurrence>,
    #[serde(default)]
    pub reminders: Vec<Reminder>,
    pub created_at: DateTime<Utc>,
    /// Manual position within a view. Tasks created inline keep this value so
    /// they stay at the end of their group instead of jumping to the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<f64>,
    /// Archived tasks stay on disk but disappear from normal views.
    #[serde(default)]
    pub archived: bool,
    /// Milestones render as diamonds instead of task dots/bars.
    #[serde(default)]
    pub milestone: bool,
    /// Marks the task as private. Maham is single-user and local-first, so
    /// this is metadata for future sharing, not access control.
    #[serde(default)]
    pub private: bool,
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
    /// Files attached to the task, stored under `.maham/assets/`.
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    /// Path of the attachment used as the task cover.
    #[serde(default)]
    pub cover: Option<String>,
    /// Vertical focus of the cover image, 0 (top) to 100 (bottom).
    #[serde(default)]
    pub cover_position: Option<f32>,
    /// Estimated effort in seconds.
    #[serde(default)]
    pub time_estimate: Option<u64>,
    /// Tracked-time segments, newest last.
    #[serde(default)]
    pub time_entries: Vec<TimeEntry>,
    /// Local change history shown in the task's Activity tab.
    #[serde(default)]
    pub activity: Vec<ActivityEntry>,
}

/// One entry in a task's local activity feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default = "Utc::now")]
    pub created_at: DateTime<Utc>,
    #[serde(default = "default_author")]
    pub author: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub message: String,
}

impl ActivityEntry {
    pub fn new(kind: impl Into<String>, message: impl Into<String>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        let now = Utc::now();
        Self {
            id: format!(
                "e{}-{}",
                now.timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            created_at: now,
            author: default_author(),
            kind: kind.into(),
            message: message.into(),
        }
    }
}

/// One emoji reaction by one local author.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    #[serde(default = "default_author")]
    pub author: String,
}

/// A comment on a task. Author and timestamp stay in the Markdown frontmatter
/// so comments survive moves between tools without an account or database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    #[serde(default)]
    pub id: String,
    /// Parent comment id for a threaded reply.
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default = "default_author")]
    pub author: String,
    #[serde(default = "Utc::now")]
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub edited_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    #[serde(default)]
    pub assigned_to: Option<String>,
    #[serde(default)]
    pub resolved: bool,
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
            parent: None,
            author: default_author(),
            created_at: now,
            edited_at: None,
            reactions: Vec::new(),
            assigned_to: None,
            resolved: false,
            body: body.into().trim().to_owned(),
        }
    }

    pub fn reply(parent: impl Into<String>, body: impl Into<String>) -> Self {
        let mut comment = Self::new(body);
        comment.parent = Some(parent.into());
        comment
    }

    pub fn reaction_count(&self, emoji: &str) -> usize {
        self.reactions
            .iter()
            .filter(|reaction| reaction.emoji == emoji)
            .count()
    }
}

impl Task {
    pub fn new(id: impl Into<String>, title: impl Into<String>, created_at: DateTime<Utc>) -> Self {
        Self {
            id: id.into(),
            list: None,
            parent: None,
            waiting_on: Vec::new(),
            related: Vec::new(),
            title: title.into().trim().to_owned(),
            status: default_status_id(),
            status_kind: Status::Todo,
            status_name: Status::Todo.label().to_owned(),
            status_color: Status::Todo.default_color().to_owned(),
            task_type: default_task_type(),
            priority: Priority::None,
            tags: Vec::new(),
            assignees: Vec::new(),
            watchers: Vec::new(),
            due_date: None,
            start_date: None,
            recurrence: None,
            reminders: Vec::new(),
            created_at,
            order: None,
            archived: false,
            milestone: false,
            private: false,
            body: String::new(),
            fields: BTreeMap::new(),
            comments: Vec::new(),
            checklists: Vec::new(),
            attachments: Vec::new(),
            cover: None,
            cover_position: None,
            time_estimate: None,
            time_entries: Vec::new(),
            activity: Vec::new(),
        }
    }

    /// Total tracked seconds, including the size of a running timer.
    pub fn tracked_seconds(&self) -> u64 {
        self.tracked_seconds_at(Utc::now())
    }

    pub fn tracked_seconds_at(&self, now: DateTime<Utc>) -> u64 {
        self.time_entries
            .iter()
            .map(|entry| entry.seconds_at(now))
            .sum()
    }

    pub fn running_time_entry(&self) -> Option<&TimeEntry> {
        self.time_entries.iter().find(|entry| entry.is_running())
    }

    /// Estimate remaining after tracked time, if an estimate exists.
    pub fn time_remaining(&self) -> Option<i64> {
        self.time_estimate
            .map(|estimate| estimate as i64 - self.tracked_seconds() as i64)
    }

    pub fn is_done(&self) -> bool {
        self.status_kind.is_done()
    }

    /// Display name for the current status.
    pub fn status_label(&self) -> &str {
        if self.status_name.is_empty() {
            &self.status
        } else {
            &self.status_name
        }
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
            let next = title.trim().to_owned();
            if next != self.title {
                self.activity.push(ActivityEntry::new(
                    "title",
                    format!("renamed this task to \"{next}\""),
                ));
                self.title = next;
            }
        }
        if let Some(status) = &patch.status {
            if *status != self.status {
                self.activity
                    .push(ActivityEntry::new("status", "changed the status"));
                self.status = status.clone();
            }
        }
        if let Some(task_type) = &patch.task_type {
            if *task_type != self.task_type {
                self.activity.push(ActivityEntry::new(
                    "task_type",
                    format!("changed the task type to {task_type}"),
                ));
                self.task_type = task_type.clone();
            }
        }
        if let Some(priority) = patch.priority {
            if priority != self.priority {
                self.activity.push(ActivityEntry::new(
                    "priority",
                    format!(
                        "changed priority from {} to {}",
                        self.priority.label(),
                        priority.label()
                    ),
                ));
                self.priority = priority;
            }
        }
        if let Some(tags) = &patch.tags {
            let next = normalize_tags(tags.iter().cloned());
            if next != self.tags {
                self.activity
                    .push(ActivityEntry::new("tags", "updated the tags"));
                self.tags = next;
            }
        }
        if let Some(assignees) = &patch.assignees {
            let next = normalize_assignees(assignees.iter().cloned());
            if next != self.assignees {
                let message = if next.is_empty() {
                    "unassigned this task".to_owned()
                } else {
                    format!("assigned to {}", next.join(", "))
                };
                self.activity.push(ActivityEntry::new("assignees", message));
                self.assignees = next;
            }
        }
        if let Some(watchers) = &patch.watchers {
            let next = normalize_assignees(watchers.iter().cloned());
            if next != self.watchers {
                let message = if next.is_empty() {
                    "stopped watching this task".to_owned()
                } else {
                    format!("watching with {}", next.join(", "))
                };
                self.activity.push(ActivityEntry::new("watchers", message));
                self.watchers = next;
            }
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
                        item.assignee = item
                            .assignee
                            .as_ref()
                            .map(|name| name.trim().trim_start_matches('@').trim().to_owned())
                            .filter(|name| !name.is_empty());
                        !item.text.is_empty()
                    });
                    Some(normalized)
                })
                .collect();
        }
        if let Some(due) = patch.due_date {
            if due != self.due_date {
                let message = match due {
                    Some(date) => format!("set the due date to {}", date.format("%b %-d, %Y")),
                    None => "removed the due date".to_owned(),
                };
                self.activity.push(ActivityEntry::new("due", message));
                self.due_date = due;
                for reminder in &mut self.reminders {
                    if reminder.at.is_none() {
                        reminder.fired = false;
                    }
                }
            }
        }
        if let Some(start) = patch.start_date {
            if start != self.start_date {
                let message = match start {
                    Some(date) => {
                        format!("set the start date to {}", date.format("%b %-d, %Y"))
                    }
                    None => "removed the start date".to_owned(),
                };
                self.activity.push(ActivityEntry::new("start", message));
                self.start_date = start;
            }
        }
        if let Some(recurrence) = &patch.recurrence {
            let next = recurrence.clone().map(Recurrence::normalized);
            if next != self.recurrence {
                let message = match &next {
                    Some(rule) => format!("set the task to repeat {}", rule.label()),
                    None => "stopped repeating this task".to_owned(),
                };
                self.activity
                    .push(ActivityEntry::new("recurrence", message));
                self.recurrence = next;
            }
        }
        if let Some(reminders) = &patch.reminders {
            let mut next = Vec::new();
            let mut seen = std::collections::BTreeSet::new();
            for mut reminder in reminders.clone() {
                reminder.minutes_before = reminder.minutes_before.max(0);
                reminder.id = reminder.id.trim().to_owned();
                if reminder.id.is_empty() || !seen.insert(reminder.id.clone()) {
                    reminder.id = Reminder::new(reminder.minutes_before).id;
                    seen.insert(reminder.id.clone());
                }
                next.push(reminder);
            }
            next.sort_by_key(|reminder| reminder.minutes_before);
            let schedule_changed = next.len() != self.reminders.len()
                || next
                    .iter()
                    .zip(&self.reminders)
                    .any(|(new, old)| new.id != old.id || new.minutes_before != old.minutes_before);
            if schedule_changed {
                self.activity.push(ActivityEntry::new(
                    "reminder",
                    if next.is_empty() {
                        "removed the reminder".to_owned()
                    } else {
                        "set a reminder".to_owned()
                    },
                ));
            }
            self.reminders = next;
        }
        if let Some(body) = &patch.body {
            self.body = body.clone();
        }
        if let Some(milestone) = patch.milestone {
            if milestone != self.milestone {
                self.activity.push(ActivityEntry::new(
                    "milestone",
                    if milestone {
                        "marked this task as a milestone"
                    } else {
                        "removed the milestone marker"
                    },
                ));
                self.milestone = milestone;
            }
        }
        if let Some(private) = patch.private {
            if private != self.private {
                self.activity.push(ActivityEntry::new(
                    "private",
                    if private {
                        "made this task private"
                    } else {
                        "made this task public"
                    },
                ));
                self.private = private;
            }
        }
        if let Some(position) = patch.cover_position {
            let next = position.map(|value| value.clamp(0.0, 100.0));
            if next != self.cover_position {
                if next.is_some() {
                    self.activity
                        .push(ActivityEntry::new("cover", "repositioned the cover"));
                }
                self.cover_position = next;
            }
        }
        if let Some(estimate) = patch.time_estimate {
            let next = estimate.filter(|seconds| *seconds > 0);
            if next != self.time_estimate {
                self.activity
                    .push(ActivityEntry::new("estimate", "updated the time estimate"));
                self.time_estimate = next;
            }
        }
        if let Some(order) = patch.order {
            self.order = Some(order);
        }
    }
}

/// Metadata for one task file in `<workspace>/tasks/.maham-trash/`.
///
/// The Markdown file keeps its original bytes; this sidecar records where it
/// came from so it can be restored without inspecting the frontmatter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrashEntry {
    /// Stable id of the trashed copy. It names the `.md` and `.json` files.
    pub id: String,
    /// Original file stem, used when the task returns to its list.
    pub task_id: String,
    /// Title at the time of deletion.
    pub title: String,
    /// Original list identity (`Space/List` or `Space/Folder/List`).
    #[serde(default)]
    pub list: Option<String>,
    /// Original storage key (`list/id`, or just `id` for inbox tasks).
    pub key: String,
    /// Original path relative to `tasks/`, for display and diagnostics.
    pub original_path: String,
    /// When the task was moved into the trash.
    pub deleted_at: DateTime<Utc>,
}

impl TrashEntry {
    /// The list shown beside a trashed task, with the inbox as a fallback.
    pub fn list_label(&self) -> &str {
        self.list.as_deref().unwrap_or("Inbox")
    }
}

/// A Markdown document in the workspace Docs hub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Doc {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub parent: Option<String>,
    /// Optional Space, folder, or list view this page belongs to. Stored as a
    /// scope key such as `space:Work`, `folder:Work/Website`, or
    /// `list:Work/Website/Design`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    /// Wiki pages are shown by the Docs hub Wiki filter.
    #[serde(default)]
    pub wiki: bool,
    /// Archived pages stay on disk but are hidden from the normal Docs tree.
    #[serde(default)]
    pub archived: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub body: String,
    /// Local tags for the page, stored in its frontmatter.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Local comments, stored in the page's YAML frontmatter.
    #[serde(default)]
    pub comments: Vec<Comment>,
}

impl Doc {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: id.into(),
            title: title.into().trim().to_owned(),
            parent: None,
            location: None,
            icon: None,
            cover: None,
            favorite: false,
            wiki: false,
            archived: false,
            created_at: now,
            updated_at: now,
            body: String::new(),
            tags: Vec::new(),
            comments: Vec::new(),
        }
    }
}

/// Format for exporting a Docs page to a standalone file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocExportFormat {
    Markdown,
    Html,
}

impl DocExportFormat {
    pub fn label(self) -> &'static str {
        match self {
            DocExportFormat::Markdown => "Markdown",
            DocExportFormat::Html => "HTML",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            DocExportFormat::Markdown => "md",
            DocExportFormat::Html => "html",
        }
    }
}

/// A reusable Docs page blueprint stored in the workspace config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocTemplate {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub wiki: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// A reusable status catalogue stored in the workspace config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusTemplate {
    pub id: String,
    pub name: String,
    pub statuses: Vec<StatusDef>,
}

/// Metadata for one saved version of a Docs page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocVersion {
    /// File stem, `<UTC timestamp>-<short hash>`, used to restore the version.
    pub id: String,
    pub doc_id: String,
    pub created_at: DateTime<Utc>,
    pub title: String,
    pub size_bytes: u64,
    pub word_count: usize,
}

/// The restoreable content of one saved Docs page version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocVersionContent {
    pub title: String,
    pub body: String,
}

/// Partial update to a Doc.
#[derive(Debug, Clone, Default)]
pub struct DocPatch {
    pub title: Option<String>,
    pub body: Option<String>,
    pub parent: Option<Option<String>>,
    pub location: Option<Option<String>>,
    pub icon: Option<Option<String>>,
    pub cover: Option<Option<String>>,
    pub favorite: Option<bool>,
    pub wiki: Option<bool>,
    pub tags: Option<Vec<String>>,
}

/// A target inside a Goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalTargetKind {
    #[default]
    Number,
    Currency,
    Boolean,
    Tasks,
}

impl GoalTargetKind {
    pub fn label(self) -> &'static str {
        match self {
            GoalTargetKind::Number => "Number",
            GoalTargetKind::Currency => "Currency",
            GoalTargetKind::Boolean => "True / false",
            GoalTargetKind::Tasks => "Task completion",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoalTarget {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub kind: GoalTargetKind,
    /// For task-completion targets, the list to track. `None` tracks every
    /// task in the workspace.
    #[serde(default)]
    pub linked_list: Option<String>,
    #[serde(default)]
    pub start: f64,
    pub target: f64,
    #[serde(default)]
    pub current: f64,
}

impl GoalTarget {
    pub fn new(name: impl Into<String>, target: f64) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        Self {
            id: format!(
                "gt{}-{}",
                Utc::now().timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            name: name.into(),
            unit: String::new(),
            kind: GoalTargetKind::Number,
            linked_list: None,
            start: 0.0,
            target,
            current: 0.0,
        }
    }

    pub fn progress(&self) -> f32 {
        let span = self.target - self.start;
        if span.abs() < f64::EPSILON {
            return if self.current >= self.target {
                1.0
            } else {
                0.0
            };
        }
        ((self.current - self.start) / span).clamp(0.0, 1.0) as f32
    }
}

/// One progress update posted on a Goal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoalUpdate {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub author: String,
    pub text: String,
    #[serde(default = "Utc::now")]
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub progress: f32,
}

impl GoalUpdate {
    pub fn new(text: impl Into<String>, author: impl Into<String>, progress: f32) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        Self {
            id: format!(
                "gu{}-{}",
                Utc::now().timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            author: author.into(),
            text: text.into(),
            created_at: Utc::now(),
            progress,
        }
    }
}

/// A local Goal with one or more measurable targets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Goal {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub start_date: Option<NaiveDate>,
    #[serde(default)]
    pub due_date: Option<NaiveDate>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub targets: Vec<GoalTarget>,
    #[serde(default)]
    pub updates: Vec<GoalUpdate>,
    #[serde(default = "Utc::now")]
    pub created_at: DateTime<Utc>,
    #[serde(default = "Utc::now")]
    pub updated_at: DateTime<Utc>,
}

impl Goal {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: id.into(),
            name: name.into().trim().to_owned(),
            description: String::new(),
            owner: None,
            folder: None,
            parent: None,
            start_date: None,
            due_date: None,
            archived: false,
            targets: Vec::new(),
            updates: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }

    pub fn progress(&self) -> f32 {
        if self.targets.is_empty() {
            return 0.0;
        }
        self.targets.iter().map(GoalTarget::progress).sum::<f32>() / self.targets.len() as f32
    }
}

/// Partial update to a Goal.
#[derive(Debug, Clone, Default)]
pub struct GoalPatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub owner: Option<Option<String>>,
    pub folder: Option<Option<String>>,
    pub parent: Option<Option<String>>,
    pub start_date: Option<Option<NaiveDate>>,
    pub due_date: Option<Option<NaiveDate>>,
    pub archived: Option<bool>,
}

/// Partial update to a task. `due_date: Some(None)` explicitly clears the date.
#[derive(Debug, Clone, Default)]
pub struct TaskPatch {
    pub title: Option<String>,
    pub status: Option<String>,
    pub task_type: Option<String>,
    pub priority: Option<Priority>,
    pub tags: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
    pub watchers: Option<Vec<String>>,
    pub checklists: Option<Vec<Checklist>>,
    pub due_date: Option<Option<NaiveDate>>,
    pub start_date: Option<Option<NaiveDate>>,
    /// `Some(None)` clears the recurrence rule.
    pub recurrence: Option<Option<Recurrence>>,
    pub reminders: Option<Vec<Reminder>>,
    pub body: Option<String>,
    pub time_estimate: Option<Option<u64>>,
    pub milestone: Option<bool>,
    pub private: Option<bool>,
    /// `Some(None)` clears the cover focus.
    pub cover_position: Option<Option<f32>>,
    pub order: Option<f64>,
}

impl TaskPatch {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.status.is_none()
            && self.task_type.is_none()
            && self.priority.is_none()
            && self.tags.is_none()
            && self.assignees.is_none()
            && self.watchers.is_none()
            && self.checklists.is_none()
            && self.due_date.is_none()
            && self.start_date.is_none()
            && self.recurrence.is_none()
            && self.reminders.is_none()
            && self.body.is_none()
            && self.time_estimate.is_none()
            && self.milestone.is_none()
            && self.private.is_none()
            && self.cover_position.is_none()
            && self.order.is_none()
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
/// Maps legacy status spellings to the built-in ids. Custom ids only get
/// trimmed and lowercased, so `in-review` stays `in-review`.
pub fn canonical_status_key(raw: &str) -> String {
    let normalized = raw.trim().to_lowercase();
    match normalized.as_str() {
        "" | "todo" | "open" | "inbox" | "pending" => Status::Todo.as_str().to_owned(),
        "in_progress" | "in-progress" | "inprogress" | "in progress" | "doing" | "active" => {
            Status::InProgress.as_str().to_owned()
        }
        "done" | "complete" | "completed" | "closed" => Status::Done.as_str().to_owned(),
        other => other.to_owned(),
    }
}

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

/// Stable, filesystem-safe Doc id.
pub fn doc_id_for(title: &str) -> String {
    let slug = slugify(title);
    let slug = if slug.is_empty() { "untitled" } else { &slug };
    format!("d{}-{slug}", Utc::now().timestamp_millis())
}

/// Picks a unique title for a duplicated Doc page: `<title> copy`, then
/// `<title> copy 2`, `<title> copy 3`, and so on. Titles compare
/// case-insensitively so a copy never collides with a hand-written page.
pub fn doc_copy_title<S: AsRef<str>>(title: &str, existing: impl IntoIterator<Item = S>) -> String {
    let used: std::collections::HashSet<String> = existing
        .into_iter()
        .map(|title| title.as_ref().trim().to_lowercase())
        .collect();
    let base = format!("{title} copy");
    let mut candidate = base.clone();
    let mut suffix = 2;
    while used.contains(&candidate.to_lowercase()) {
        candidate = format!("{base} {suffix}");
        suffix += 1;
    }
    candidate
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
    is_valid_list_rest(rest, 3).then_some((Some(space), rest))
}

/// Validates a list path without the Space: `List`, `Folder/List`, or
/// `Folder/Subfolder/List`.
fn is_valid_list_rest(rest: &str, max_segments: usize) -> bool {
    let mut count = 0;
    for part in rest.split('/') {
        if !is_valid_list_name(part) {
            return false;
        }
        count += 1;
        if count > max_segments {
            return false;
        }
    }
    count > 0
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

/// Subfolder of a list identity, if it has one. Lists directly in a folder
/// return `None`.
pub fn list_subfolder(key: &str) -> Option<&str> {
    let (_, rest) = split_list_key(key)?;
    let (_, after_folder) = rest.split_once('/')?;
    let (subfolder, _) = after_folder.split_once('/')?;
    Some(subfolder)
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
    is_valid_list_rest(list_rest, 3).then_some((Some(space), Some(list_rest), id))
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
    fn doc_copy_titles_are_unique_and_readable() {
        assert_eq!(
            doc_copy_title("Handbook", std::iter::empty::<&str>()),
            "Handbook copy"
        );
        assert_eq!(
            doc_copy_title("Handbook", ["Handbook", "Handbook copy"]),
            "Handbook copy 2"
        );
        assert_eq!(
            doc_copy_title("Handbook", ["handbook COPY 2", "Handbook copy"]),
            "Handbook copy 3"
        );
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
        assert_eq!(list_subfolder("Team/Design/Work"), None);
        assert_eq!(
            split_list_key("Team/Design/Studio/Work"),
            Some((Some("Team"), "Design/Studio/Work"))
        );
        assert_eq!(list_subfolder("Team/Design/Studio/Work"), Some("Studio"));

        assert_eq!(
            split_task_key("2026-11-27-buy-groceries"),
            Some((None, None, "2026-11-27-buy-groceries"))
        );
        assert_eq!(split_task_key("Work/../escape"), None);
        assert_eq!(
            split_task_key("Work/a/b/c/d"),
            Some((Some("Work"), Some("a/b/c"), "d"))
        );
        assert_eq!(split_task_key("Work/a/b/c/d/e"), None);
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
    fn task_patch_records_activity() {
        let mut task = Task::new("a", "Original", chrono::Utc::now());
        task.apply_patch(&TaskPatch {
            title: Some("Renamed".to_owned()),
            status: Some("in_progress".to_owned()),
            priority: Some(Priority::High),
            assignees: Some(vec!["Zakher".to_owned()]),
            due_date: Some(Some(NaiveDate::from_ymd_opt(2026, 12, 10).unwrap())),
            ..Default::default()
        });
        assert_eq!(task.title, "Renamed");
        assert!(task
            .activity
            .iter()
            .any(|entry| entry.kind == "status" && entry.message == "changed the status"));
        assert!(task
            .activity
            .iter()
            .any(|entry| entry.kind == "priority" && entry.message.contains("High")));
        assert!(task
            .activity
            .iter()
            .any(|entry| entry.kind == "assignees" && entry.message.contains("Zakher")));
        assert!(task
            .activity
            .iter()
            .any(|entry| entry.kind == "due" && entry.message.contains("Dec 10")));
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
