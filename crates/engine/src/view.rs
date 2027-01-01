//! Workspace view configuration: custom fields, list columns, and sorting.
//!
//! The configuration is stored next to the tasks (`tasks/.maham.yaml`). Task
//! values live in each task's YAML frontmatter under `fields`, so a workspace
//! stays readable and portable without Maham.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use chrono::{NaiveDate, Utc};

use crate::filter::{DueFilter, Filter};
use crate::model::{
    list_folder, list_space, slugify, Automation, AutomationAction, AutomationTrigger, DocTemplate,
    FieldValue, Person, Priority, Status, StatusDef, StatusTemplate, TaskTemplate, TaskTypeDef,
    Whiteboard, WhiteboardNodeKind, MAX_AUTOMATION_RUNS,
};

pub const COL_TITLE: &str = "title";
pub const COL_COMMENTS: &str = "comments";
pub const COL_ASSIGNEE: &str = "assignee";
pub const COL_WATCHERS: &str = "watchers";
pub const COL_STATUS: &str = "status";
pub const COL_TASK_TYPE: &str = "task_type";
pub const COL_PRIORITY: &str = "priority";
pub const COL_RANK: &str = "rank";
pub const COL_DUE_DATE: &str = "due_date";
pub const COL_TAGS: &str = "tags";
pub const COL_LIST: &str = "list";
pub const COL_CREATED_AT: &str = "created_at";
pub const COL_CREATED_BY: &str = "created_by";
pub const COL_UPDATED_AT: &str = "updated_at";
pub const COL_CLOSED_AT: &str = "closed_at";
pub const COL_TIME_ESTIMATE: &str = "time_estimate";
pub const COL_SPRINT_POINTS: &str = "sprint_points";
pub const COL_CUSTOM_ID: &str = "custom_id";
pub const COL_TRACKED_TIME: &str = "tracked_time";

const FIELD_PREFIX: &str = "field:";

/// How a saved view presents the task list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ViewKind {
    #[default]
    List,
    Board,
    Table,
    Calendar,
    Workload,
    Gantt,
    Timeline,
    Activity,
    Gallery,
    MindMap,
    Team,
    Map,
    Docs,
}

impl ViewKind {
    pub const ALL: [ViewKind; 13] = [
        ViewKind::List,
        ViewKind::Board,
        ViewKind::Table,
        ViewKind::Calendar,
        ViewKind::Workload,
        ViewKind::Gantt,
        ViewKind::Timeline,
        ViewKind::Activity,
        ViewKind::Gallery,
        ViewKind::MindMap,
        ViewKind::Team,
        ViewKind::Map,
        ViewKind::Docs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ViewKind::List => "List",
            ViewKind::Board => "Board",
            ViewKind::Table => "Table",
            ViewKind::Calendar => "Calendar",
            ViewKind::Workload => "Workload",
            ViewKind::Gantt => "Gantt",
            ViewKind::Timeline => "Timeline",
            ViewKind::Activity => "Activity",
            ViewKind::Gallery => "Gallery",
            ViewKind::MindMap => "Mind Map",
            ViewKind::Team => "Team",
            ViewKind::Map => "Map",
            ViewKind::Docs => "Docs",
        }
    }

    /// Whether a view's task list includes subtasks.
    ///
    /// Every view honours the workspace `show_subtasks` preference. Mind Map is
    /// the documented exception: parent/child links are its content, so it
    /// always keeps the full hierarchy even when the preference hides nested
    /// rows elsewhere.
    pub fn includes_subtasks(self, show_subtasks: bool) -> bool {
        show_subtasks || self == ViewKind::MindMap
    }
}

/// A named snapshot of the list filter state, stored in the workspace config.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedFilter {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub filter: Filter,
    #[serde(default)]
    pub status_filter: Option<String>,
    #[serde(default)]
    pub priority_filter: Option<Priority>,
    #[serde(default)]
    pub due_filter: Option<DueFilter>,
    #[serde(default)]
    pub assignee_filter: Option<String>,
    #[serde(default)]
    pub tag_filter: Option<String>,
    #[serde(default)]
    pub task_type_filter: Option<String>,
    /// Full condition list (watcher/custom-field conditions included).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<crate::filter::FilterCondition>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub match_any_conditions: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub condition_groups: Vec<Vec<crate::filter::FilterCondition>>,
}

impl SavedFilter {
    pub fn is_active(&self) -> bool {
        self.filter != Filter::All
            || !self.conditions.is_empty()
            || self.status_filter.is_some()
            || self.priority_filter.is_some()
            || self.due_filter.is_some()
            || self.assignee_filter.is_some()
            || self.tag_filter.is_some()
            || self.task_type_filter.is_some()
    }

    /// The condition list to apply: the stored list when present, otherwise
    /// built from the legacy single-value fields.
    pub fn effective_conditions(&self) -> Vec<crate::filter::FilterCondition> {
        if !self.conditions.is_empty() {
            return self.conditions.clone();
        }
        let mut conditions = Vec::new();
        if let Some(status) = &self.status_filter {
            conditions.push(crate::filter::FilterCondition::Status {
                status: status.clone(),
            });
        }
        if let Some(priority) = self.priority_filter {
            conditions.push(crate::filter::FilterCondition::Priority { priority });
        }
        if let Some(due) = self.due_filter {
            conditions.push(crate::filter::FilterCondition::Due { due });
        }
        if let Some(person) = &self.assignee_filter {
            conditions.push(crate::filter::FilterCondition::Assignee {
                person: person.clone(),
            });
        }
        if let Some(tag) = &self.tag_filter {
            conditions.push(crate::filter::FilterCondition::Tag { tag: tag.clone() });
        }
        if let Some(task_type) = &self.task_type_filter {
            conditions.push(crate::filter::FilterCondition::TaskType {
                task_type: task_type.clone(),
            });
        }
        conditions
    }
}

/// A saved view tab. Views can be renamed or deleted by the user; their ids
/// stay stable so the active tab and future per-view state keep working.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: ViewKind,
    /// Private views stay in the local workspace file but are hidden from
    /// shared copies of it. Maham is single-user today; the flag keeps the
    /// model ready for shared workspaces.
    #[serde(default, skip_serializing_if = "is_false")]
    pub private: bool,
    /// Pinned views sort ahead of the rest in the tab strip.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
    /// Protected views cannot be renamed or deleted from the UI.
    #[serde(default, skip_serializing_if = "is_false")]
    pub protected: bool,
    /// When non-empty, this view only appears in the tab strips of these
    /// Lists (linked views). Empty means it appears everywhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_lists: Vec<String>,
    /// Optional custom tab icon id (overrides the kind icon).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Optional custom tab colour (hex), tinting the tab icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default)]
    pub settings: ViewSettings,
}

impl ViewConfig {
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: ViewKind) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            private: false,
            pinned: false,
            protected: false,
            linked_lists: Vec::new(),
            icon: None,
            color: None,
            settings: ViewSettings::default(),
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Per-view presentation state. Each tab keeps its own grouping, filters,
/// sort, columns, and display settings, matching ClickUp's saved views.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewSettings {
    pub group_by: String,
    /// Secondary grouping inside each primary group; `none` disables it.
    #[serde(default = "default_subgroup_by")]
    pub subgroup_by: String,
    /// Custom primary group order, by stable group key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_order: Vec<String>,
    pub group_descending: bool,
    pub show_empty_groups: bool,
    pub row_height: String,
    /// Board card density: `compact`, `medium`, or `large`.
    #[serde(default = "default_board_card_size")]
    pub board_card_size: String,
    /// Gallery card size: `small`, `medium`, or `large`.
    #[serde(default = "default_gallery_size")]
    pub gallery_size: String,
    pub show_subtasks: bool,
    pub show_closed: bool,
    /// `all`, `today`, `todo`, `in_progress`, or `done`.
    pub filter: String,
    pub status_filter: Option<String>,
    pub priority_filter: Option<Priority>,
    /// `today`, `overdue`, `this_week`, or `no_date`.
    pub due_filter: Option<String>,
    pub assignee_filter: Option<String>,
    pub tag_filter: Option<String>,
    #[serde(default)]
    pub task_type_filter: Option<String>,
    /// Full condition list; legacy single-value fields above are converted
    /// into it during normalization when this is empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<crate::filter::FilterCondition>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub match_any_conditions: bool,
    /// Nested OR groups: a task must match at least one condition in each
    /// group (groups are ANDed with the flat condition list above).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub condition_groups: Vec<Vec<crate::filter::FilterCondition>>,
    /// Per-view manual task order (task keys), applied ahead of the
    /// workspace sort when non-empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manual_order: Vec<String>,
    /// Everything views ignore the current List scope.
    #[serde(default, skip_serializing_if = "is_false")]
    pub everything: bool,
    pub sort: Option<SortSpec>,
    /// Empty means the view has not captured its own column snapshot yet.
    pub columns: Vec<ColumnConfig>,
    /// Board column WIP limits keyed by status id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub wip_limits: BTreeMap<String, usize>,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            group_by: "status".to_owned(),
            subgroup_by: default_subgroup_by(),
            group_order: Vec::new(),
            group_descending: false,
            show_empty_groups: false,
            row_height: "medium".to_owned(),
            board_card_size: default_board_card_size(),
            gallery_size: default_gallery_size(),
            show_subtasks: true,
            show_closed: true,
            filter: "all".to_owned(),
            status_filter: None,
            priority_filter: None,
            due_filter: None,
            assignee_filter: None,
            tag_filter: None,
            task_type_filter: None,
            conditions: Vec::new(),
            match_any_conditions: false,
            condition_groups: Vec::new(),
            manual_order: Vec::new(),
            everything: false,
            sort: None,
            columns: Vec::new(),
            wip_limits: BTreeMap::new(),
        }
    }
}

impl ViewSettings {
    /// The condition list to apply: the stored list when present, otherwise
    /// built from the legacy single-value fields.
    pub fn effective_conditions(&self) -> Vec<crate::filter::FilterCondition> {
        if !self.conditions.is_empty() {
            return self.conditions.clone();
        }
        let saved = SavedFilter {
            id: String::new(),
            name: String::new(),
            filter: crate::filter::Filter::All,
            status_filter: self.status_filter.clone(),
            priority_filter: self.priority_filter,
            due_filter: self
                .due_filter
                .as_deref()
                .and_then(crate::filter::DueFilter::from_key),
            assignee_filter: self.assignee_filter.clone(),
            tag_filter: self.tag_filter.clone(),
            task_type_filter: self.task_type_filter.clone(),
            conditions: Vec::new(),
            match_any_conditions: false,
            condition_groups: Vec::new(),
        };
        saved.effective_conditions()
    }
}

/// The type of a custom field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    #[default]
    Text,
    LongText,
    Number,
    Currency,
    Date,
    Select,
    Labels,
    Checkbox,
    Email,
    Phone,
    Url,
    Rating,
    Progress,
    Location,
    Percent,
    DateRange,
    People,
    Formula,
    Rollup,
    Relationship,
}

impl FieldKind {
    pub const ALL: [FieldKind; 20] = [
        FieldKind::Text,
        FieldKind::LongText,
        FieldKind::Number,
        FieldKind::Currency,
        FieldKind::Date,
        FieldKind::Select,
        FieldKind::Labels,
        FieldKind::Checkbox,
        FieldKind::Email,
        FieldKind::Phone,
        FieldKind::Url,
        FieldKind::Rating,
        FieldKind::Progress,
        FieldKind::Location,
        FieldKind::Percent,
        FieldKind::DateRange,
        FieldKind::People,
        FieldKind::Formula,
        FieldKind::Rollup,
        FieldKind::Relationship,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FieldKind::Text => "Text",
            FieldKind::LongText => "Long text",
            FieldKind::Number => "Number",
            FieldKind::Currency => "Currency",
            FieldKind::Date => "Date",
            FieldKind::Select => "Dropdown",
            FieldKind::Labels => "Labels",
            FieldKind::Checkbox => "Checkbox",
            FieldKind::Email => "Email",
            FieldKind::Phone => "Phone",
            FieldKind::Url => "Website",
            FieldKind::Rating => "Rating",
            FieldKind::Progress => "Progress",
            FieldKind::Location => "Location",
            FieldKind::Percent => "Percent",
            FieldKind::DateRange => "Date range",
            FieldKind::People => "People",
            FieldKind::Formula => "Formula",
            FieldKind::Rollup => "Rollup",
            FieldKind::Relationship => "Relationship",
        }
    }

    pub fn default_width(self) -> f32 {
        match self {
            FieldKind::Text => 160.0,
            FieldKind::LongText => 220.0,
            FieldKind::Number => 110.0,
            FieldKind::Currency => 120.0,
            FieldKind::Date => 130.0,
            FieldKind::Select => 140.0,
            FieldKind::Labels => 170.0,
            FieldKind::Checkbox => 100.0,
            FieldKind::Email => 190.0,
            FieldKind::Phone => 150.0,
            FieldKind::Url => 190.0,
            FieldKind::Rating => 110.0,
            FieldKind::Progress => 150.0,
            FieldKind::Location => 180.0,
            FieldKind::Percent => 110.0,
            FieldKind::DateRange => 190.0,
            FieldKind::People => 170.0,
            FieldKind::Formula => 130.0,
            FieldKind::Rollup => 130.0,
            FieldKind::Relationship => 180.0,
        }
    }

    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            FieldKind::Number
                | FieldKind::Currency
                | FieldKind::Rating
                | FieldKind::Progress
                | FieldKind::Percent
                | FieldKind::Formula
                | FieldKind::Rollup
        )
    }

    pub fn uses_options(self) -> bool {
        matches!(self, FieldKind::Select | FieldKind::Labels)
    }

    pub fn accepts_text(self) -> bool {
        matches!(
            self,
            FieldKind::Text
                | FieldKind::LongText
                | FieldKind::Date
                | FieldKind::Select
                | FieldKind::Email
                | FieldKind::Phone
                | FieldKind::Url
                | FieldKind::Location
                | FieldKind::DateRange
        )
    }
}

/// A workspace-defined custom field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldDef {
    /// Stable id used as the key in task frontmatter.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: FieldKind,
    /// Choices for [`FieldKind::Select`] and [`FieldKind::Labels`].
    #[serde(default)]
    pub options: Vec<String>,
    /// Optional per-option hex colours, keyed by the option label.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub option_colors: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub required: bool,
    /// Applied to new tasks when the task does not set the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<FieldValue>,
    /// Formula expression for [`FieldKind::Formula`], referencing other
    /// fields by id in braces, for example `{estimate} * {rate}`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub formula: String,
    /// Source field id rolled up from direct subtasks for
    /// [`FieldKind::Rollup`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rollup_field: String,
    /// Rollup operation: `sum`, `average`, `min`, `max`, or `count`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rollup_op: String,
    /// Rollup traversal: empty/`subtasks` aggregates direct subtasks;
    /// `relationship` aggregates tasks linked in `rollup_link_field`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rollup_over: String,
    /// Relationship field whose links a `relationship` rollup traverses.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rollup_link_field: String,
    /// Optional Space scope. `None` keeps the field workspace-wide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    /// Optional folder identity (`Space/Folder`) scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Optional list identity (`Space/List` or `Space/Folder/List`) scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
}

impl FieldDef {
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: FieldKind) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            options: Vec::new(),
            option_colors: BTreeMap::new(),
            description: String::new(),
            required: false,
            default_value: None,
            formula: String::new(),
            rollup_field: String::new(),
            rollup_op: String::new(),
            rollup_over: String::new(),
            rollup_link_field: String::new(),
            space: None,
            folder: None,
            list: None,
        }
    }

    /// True when the field belongs at the given location. List scope wins over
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

    /// Workspace, Space, folder, or list label for Settings and the field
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
        self.space = normalize_scope_value(self.space.take());
        self.folder = normalize_scope_value(self.folder.take());
        self.list = normalize_scope_value(self.list.take());
        if self.list.is_some() {
            self.space = None;
            self.folder = None;
        } else if self.folder.is_some() {
            self.space = None;
        }
    }

    fn scope_rank(&self) -> u8 {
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

fn normalize_scope_value(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Editable field metadata sent by the UI when creating or updating a field.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FieldSpec {
    pub name: String,
    pub kind: FieldKind,
    pub options: Vec<String>,
    pub option_colors: BTreeMap<String, String>,
    pub description: String,
    pub required: bool,
    pub default_value: Option<FieldValue>,
    /// Formula expression for a Formula field.
    pub formula: String,
    /// Source subtask field id for a Rollup field.
    pub rollup_field: String,
    /// Rollup operation (`sum`, `average`, `min`, `max`, `count`).
    pub rollup_op: String,
    /// Rollup traversal: empty/`subtasks` or `relationship`.
    pub rollup_over: String,
    /// Relationship field traversed by a `relationship` rollup.
    pub rollup_link_field: String,
    /// Optional Space scope for a new field.
    pub space: Option<String>,
    /// Optional folder identity (`Space/Folder`) scope for a new field.
    pub folder: Option<String>,
    /// Optional list identity scope for a new field.
    pub list: Option<String>,
}

/// Position, visibility, and width of one list-view column.
///
/// Built-in columns use the `COL_*` constants; custom fields use
/// `field:<field id>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnConfig {
    pub id: String,
    #[serde(default = "default_visible")]
    pub visible: bool,
    #[serde(default = "default_column_width")]
    pub width: f32,
    /// Optional footer calculation: count, filled, empty, sum, average, min, max.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculation: Option<String>,
}

impl ColumnConfig {
    pub fn new(id: impl Into<String>, visible: bool, width: f32) -> Self {
        Self {
            id: id.into(),
            visible,
            width,
            calculation: None,
        }
    }
}

/// The active list sort.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SortSpec {
    /// A column id (`title`, `due_date`, `field:<id>`, …).
    pub column: String,
    #[serde(default)]
    pub descending: bool,
    /// Tie-breaker sorts applied after this column.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub then_by: Vec<SortSpec>,
}

impl SortSpec {
    pub fn new(column: impl Into<String>, descending: bool) -> Self {
        Self {
            column: column.into(),
            descending,
            then_by: Vec::new(),
        }
    }
}

/// A reusable snapshot of one List: its task tree, minus comments, tracked
/// time, and attachments. Stored in the workspace config so it travels with
/// the Markdown folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListTemplate {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default = "Utc::now")]
    pub created_at: chrono::DateTime<Utc>,
    /// Top-level tasks; subtasks live in each task's `children`.
    #[serde(default)]
    pub tasks: Vec<TaskTemplate>,
}

impl ListTemplate {
    pub fn new(name: impl Into<String>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        Self {
            id: format!(
                "lt{}-{}",
                Utc::now().timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            name: name.into().trim().to_owned(),
            description: String::new(),
            created_at: Utc::now(),
            tasks: Vec::new(),
        }
    }

    pub fn task_count(&self) -> usize {
        fn count(tasks: &[TaskTemplate]) -> usize {
            tasks
                .iter()
                .map(|task| 1 + count(&task.children))
                .sum::<usize>()
        }
        count(&self.tasks)
    }
}

/// A reusable snapshot of one Folder: its direct Lists and their tasks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FolderTemplate {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default = "Utc::now")]
    pub created_at: chrono::DateTime<Utc>,
    #[serde(default)]
    pub lists: Vec<ListTemplate>,
}

impl FolderTemplate {
    pub fn new(name: impl Into<String>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        Self {
            id: format!(
                "ft{}-{}",
                Utc::now().timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            name: name.into().trim().to_owned(),
            description: String::new(),
            created_at: Utc::now(),
            lists: Vec::new(),
        }
    }

    pub fn task_count(&self) -> usize {
        self.lists.iter().map(ListTemplate::task_count).sum()
    }
}

/// A reusable snapshot of one Space: its status catalogue, direct Lists,
/// Folders, and tasks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpaceTemplate {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default = "Utc::now")]
    pub created_at: chrono::DateTime<Utc>,
    #[serde(default)]
    pub statuses: Vec<StatusDef>,
    #[serde(default)]
    pub lists: Vec<ListTemplate>,
    #[serde(default)]
    pub folders: Vec<FolderTemplate>,
}

impl SpaceTemplate {
    pub fn new(name: impl Into<String>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        Self {
            id: format!(
                "st{}-{}",
                Utc::now().timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            name: name.into().trim().to_owned(),
            description: String::new(),
            created_at: Utc::now(),
            statuses: Vec::new(),
            lists: Vec::new(),
            folders: Vec::new(),
        }
    }

    pub fn task_count(&self) -> usize {
        self.lists
            .iter()
            .map(ListTemplate::task_count)
            .sum::<usize>()
            + self
                .folders
                .iter()
                .map(FolderTemplate::task_count)
                .sum::<usize>()
    }

    pub fn list_count(&self) -> usize {
        self.lists.len()
            + self
                .folders
                .iter()
                .map(|folder| folder.lists.len())
                .sum::<usize>()
    }
}

/// A reusable checklist body: a name plus plain item texts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChecklistTemplate {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub items: Vec<String>,
}

impl ChecklistTemplate {
    pub fn new(name: impl Into<String>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        Self {
            id: format!(
                "ct{}-{}",
                Utc::now().timestamp_millis(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            name: name.into().trim().to_owned(),
            items: Vec::new(),
        }
    }
}

/// Local-only Space branding and description.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SpaceMeta {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// Local privacy label. Maham has no accounts or access control, so this
    /// only marks the Space in the workspace config.
    #[serde(default, skip_serializing_if = "is_false")]
    pub private: bool,
    /// Default task ID prefix inherited by Lists without their own prefix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_prefix: Option<String>,
    /// Saved view id applied when this Space is opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_view: Option<String>,
    /// Saved view ids in the order shown for this Space.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub view_order: Vec<String>,
    /// Saved view ids that cannot be deleted while part of this Space.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_views: Vec<String>,
    /// Task type applied to new tasks in Lists without their own default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_task_type: Option<String>,
    /// Custom fields that must be filled before completing tasks in this Space.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_fields: Vec<String>,
    /// Custom field ids in the order shown for this Space.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_order: Vec<String>,
    /// Custom field ids hidden for this Space.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_fields: Vec<String>,
}

/// Local List Info metadata edited from List settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMeta {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<NaiveDate>,
    /// Person id from the workspace People registry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    /// Custom field ids that should be filled before a task is completed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_fields: Vec<String>,
    /// Custom field ids in the order shown for this list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_order: Vec<String>,
    /// Custom field ids hidden for this list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_fields: Vec<String>,
    /// Task type id used for new tasks in this list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_task_type: Option<String>,
    /// Saved view id applied when this list is opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_view: Option<String>,
    /// Saved view ids in the order shown for this list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub view_order: Vec<String>,
    /// Saved view ids that cannot be deleted while part of this list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_views: Vec<String>,
    /// Uppercase prefix added to new task ids in this list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_prefix: Option<String>,
    /// Local privacy label; Maham has no accounts or access control.
    #[serde(default, skip_serializing_if = "is_false")]
    pub private: bool,
}

/// Local Folder description, colour, icon, and privacy label.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderMeta {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub private: bool,
    /// Saved view id applied when this folder is opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_view: Option<String>,
    /// Saved view ids in the order shown for this folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub view_order: Vec<String>,
    /// Saved view ids that cannot be deleted while part of this folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_views: Vec<String>,
    /// Task type applied to new tasks in Lists without their own default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_task_type: Option<String>,
    /// Custom fields that must be filled before completing tasks in this Folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_fields: Vec<String>,
    /// Custom field ids in the order shown for this Folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_order: Vec<String>,
    /// Custom field ids hidden for this Folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_fields: Vec<String>,
}

/// Current on-disk workspace schema version. Bump when a migration changes
/// how fields are represented; additive serde-defaulted fields only need a
/// version bump when older builds must not silently drop them.
pub const SCHEMA_VERSION: u32 = 4;

/// Everything that describes how a workspace is presented and extended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceConfig {
    pub version: u32,
    #[serde(default = "default_statuses")]
    pub statuses: Vec<StatusDef>,
    #[serde(default = "default_task_types")]
    pub task_types: Vec<TaskTypeDef>,
    /// Space-specific status catalogues. A space without an entry inherits the
    /// workspace catalogue; a Space rename moves its entry.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub space_statuses: BTreeMap<String, Vec<StatusDef>>,
    /// Folder-specific status catalogues, keyed by `Space/Folder`. A Folder
    /// without an entry inherits its Space, then the workspace catalogue.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub folder_statuses: BTreeMap<String, Vec<StatusDef>>,
    /// List-specific status catalogues. A list without an entry inherits its
    /// Space, then the workspace catalogue.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub list_statuses: BTreeMap<String, Vec<StatusDef>>,
    /// Reusable status catalogues saved from any scope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status_templates: Vec<StatusTemplate>,
    #[serde(default = "default_people")]
    pub people: Vec<Person>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub whiteboards: Vec<Whiteboard>,
    /// Local-first Forms and their submissions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forms: Vec<crate::model::Form>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub form_submissions: Vec<crate::model::FormSubmission>,
    /// Sprints over Lists (backlogs).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sprints: Vec<crate::model::Sprint>,
    /// Personal (non-task) reminders.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub personal_reminders: Vec<crate::model::PersonalReminder>,
    /// Local Chat channels and messages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chat_channels: Vec<crate::model::ChatChannel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chat_messages: Vec<crate::model::ChatMessage>,
    /// Last-read timestamp per Chat channel for the local user.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub chat_last_read: BTreeMap<String, chrono::DateTime<chrono::Utc>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automations: Vec<Automation>,
    /// Delayed automation actions waiting for their run time. Processed by
    /// the engine at the start of the next command after they come due.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_automations: Vec<crate::model::PendingAutomationRun>,
    /// List keys starred in the sidebar Favorites section.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub favorite_lists: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub task_templates: Vec<TaskTemplate>,
    /// Reusable List snapshots created from the sidebar or Template Center.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list_templates: Vec<ListTemplate>,
    /// Reusable Folder snapshots (direct Lists plus their tasks).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folder_templates: Vec<FolderTemplate>,
    /// Reusable Space snapshots (statuses, folders, lists, and tasks).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub space_templates: Vec<SpaceTemplate>,
    /// Reusable Docs page blueprints.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub doc_templates: Vec<DocTemplate>,
    /// Per-Space description, colour, and icon.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub space_meta: BTreeMap<String, SpaceMeta>,
    /// Local List Info metadata keyed by list identity.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub list_meta: BTreeMap<String, ListMeta>,
    /// Next custom-id sequence per Space (keyed by Space name, case
    /// preserved as first written). Counters only move forward so ids are
    /// never reused after deletes or moves.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub id_sequences: BTreeMap<String, u64>,
    /// Trash retention in whole days. `None` keeps trashed items until the
    /// user purges them; `Some(0)` purges expired entries on the next trash
    /// listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_retention_days: Option<u32>,
    /// Me Mode: restrict every view to tasks involving the current user.
    #[serde(default, skip_serializing_if = "is_false")]
    pub me_mode: bool,
    /// Manual Space order from sidebar drag-reorder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub space_order: Vec<String>,
    /// Local Folder settings keyed by `Space/Folder`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub folder_meta: BTreeMap<String, FolderMeta>,
    /// Reusable checklist item lists saved from a task.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checklist_templates: Vec<ChecklistTemplate>,
    pub fields: Vec<FieldDef>,
    pub columns: Vec<ColumnConfig>,
    /// Manual width of the flexible Name column, in points. `None` fills the
    /// available width.
    pub title_width: Option<f32>,
    pub views: Vec<ViewConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_filters: Vec<SavedFilter>,
    pub sort: Option<SortSpec>,
}

impl Default for WorkspaceConfig {
    fn default() -> Self {
        Self {
            version: SCHEMA_VERSION,
            statuses: default_statuses(),
            task_types: default_task_types(),
            space_statuses: BTreeMap::new(),
            folder_statuses: BTreeMap::new(),
            list_statuses: BTreeMap::new(),
            status_templates: Vec::new(),
            people: default_people(),
            whiteboards: Vec::new(),
            forms: Vec::new(),
            form_submissions: Vec::new(),
            sprints: Vec::new(),
            personal_reminders: Vec::new(),
            chat_channels: Vec::new(),
            chat_messages: Vec::new(),
            chat_last_read: BTreeMap::new(),
            automations: Vec::new(),
            pending_automations: Vec::new(),
            favorite_lists: Vec::new(),
            task_templates: Vec::new(),
            list_templates: Vec::new(),
            folder_templates: Vec::new(),
            space_templates: Vec::new(),
            doc_templates: Vec::new(),
            space_meta: BTreeMap::new(),
            list_meta: BTreeMap::new(),
            id_sequences: BTreeMap::new(),
            trash_retention_days: None,
            me_mode: false,
            space_order: Vec::new(),
            folder_meta: BTreeMap::new(),
            checklist_templates: Vec::new(),
            fields: Vec::new(),
            columns: default_columns(),
            title_width: None,
            views: default_views(),
            saved_filters: Vec::new(),
            sort: None,
        }
    }
}

/// ClickUp's default "Category" select field, used to group the list view.
/// Users can rename or remove it; task values stay plain YAML.
pub fn default_category_field() -> FieldDef {
    let mut field = FieldDef::new("group", "Category", FieldKind::Select);
    field.options = vec![
        "Development".to_owned(),
        "Serves".to_owned(),
        "Administration".to_owned(),
        "Design".to_owned(),
        "Marketing".to_owned(),
        "Finance".to_owned(),
        "Legal".to_owned(),
        "R&D".to_owned(),
    ];
    field
}

impl WorkspaceConfig {
    pub fn task_type(&self, id: &str) -> Option<&TaskTypeDef> {
        self.task_types
            .iter()
            .find(|task_type| task_type.id.eq_ignore_ascii_case(id))
    }

    /// Repairs a hand-edited config: removes duplicates, adds new built-in
    /// columns, and drops references to deleted fields.
    pub fn normalize(&mut self) {
        self.migrate();
    }

    /// Forward-migrates older configs to [`SCHEMA_VERSION`]. Migrations are
    /// additive: v2 added forms, sprints, chat, Me Mode, space order, and
    /// per-view condition groups/manual order/everything/linked lists, all
    /// serde-defaulted, so a v1 file needs no rewriting beyond the version.
    /// v3 shows the task ID column after Name so task IDs are visible by
    /// default in every List and saved view.
    fn migrate(&mut self) {
        if self.version < 2 {
            // v1 → v2: new collections start empty via serde defaults.
            self.version = 2;
        }
        if self.version < 3 {
            if let Some(column) = self
                .columns
                .iter_mut()
                .find(|column| column.id == COL_CUSTOM_ID)
            {
                column.visible = true;
            } else {
                self.columns
                    .push(ColumnConfig::new(COL_CUSTOM_ID, true, 110.0));
            }
            move_column_after_title(&mut self.columns, COL_CUSTOM_ID);
            for view in &mut self.views {
                if view.settings.columns.is_empty() {
                    continue;
                }
                if let Some(column) = view
                    .settings
                    .columns
                    .iter_mut()
                    .find(|column| column.id == COL_CUSTOM_ID)
                {
                    column.visible = true;
                } else {
                    view.settings
                        .columns
                        .push(ColumnConfig::new(COL_CUSTOM_ID, true, 110.0));
                }
                move_column_after_title(&mut view.settings.columns, COL_CUSTOM_ID);
            }
            self.version = 3;
        }
        if self.version < 4 {
            ensure_visible_column(&mut self.columns, COL_RANK, 96.0);
            move_column_after_any(
                &mut self.columns,
                COL_RANK,
                &[COL_PRIORITY, COL_CUSTOM_ID, COL_TITLE],
            );
            for view in &mut self.views {
                if view.settings.columns.is_empty() {
                    continue;
                }
                ensure_visible_column(&mut view.settings.columns, COL_RANK, 96.0);
                move_column_after_any(
                    &mut view.settings.columns,
                    COL_RANK,
                    &[COL_PRIORITY, COL_CUSTOM_ID, COL_TITLE],
                );
            }
            self.version = 4;
        }
        self.version = SCHEMA_VERSION;

        if self.statuses.is_empty() {
            self.statuses = default_statuses();
        }
        self.saved_filters
            .retain(|saved| !saved.name.trim().is_empty());
        normalize_status_list(&mut self.statuses);
        normalize_task_types(&mut self.task_types);
        if self.statuses.is_empty() {
            self.statuses = default_statuses();
        }

        let mut seen_spaces = std::collections::BTreeSet::new();
        let entries: Vec<_> = std::mem::take(&mut self.space_statuses)
            .into_iter()
            .collect();
        for (name, mut statuses) in entries {
            let name = name.trim().to_owned();
            if name.is_empty() || statuses.is_empty() || !seen_spaces.insert(name.to_lowercase()) {
                continue;
            }
            normalize_status_list(&mut statuses);
            if statuses.is_empty() {
                continue;
            }
            self.space_statuses.insert(name, statuses);
        }

        let mut seen_folders = std::collections::BTreeSet::new();
        let entries: Vec<_> = std::mem::take(&mut self.folder_statuses)
            .into_iter()
            .collect();
        for (name, mut statuses) in entries {
            let name = name.trim().to_owned();
            let valid =
                name.split('/').count() == 2 && name.split('/').all(|part| !part.trim().is_empty());
            if !valid || statuses.is_empty() || !seen_folders.insert(name.to_lowercase()) {
                continue;
            }
            normalize_status_list(&mut statuses);
            if statuses.is_empty() {
                continue;
            }
            self.folder_statuses.insert(name, statuses);
        }

        let mut seen_lists = std::collections::BTreeSet::new();
        let entries: Vec<_> = std::mem::take(&mut self.list_statuses)
            .into_iter()
            .collect();
        for (name, mut statuses) in entries {
            let name = name.trim().to_owned();
            if name.is_empty() || statuses.is_empty() || !seen_lists.insert(name.to_lowercase()) {
                continue;
            }
            normalize_status_list(&mut statuses);
            if statuses.is_empty() {
                continue;
            }
            self.list_statuses.insert(name, statuses);
        }

        if let Some(width) = self.title_width {
            self.title_width = width.is_finite().then(|| width.clamp(240.0, 2400.0));
        }

        let mut seen_favorites = std::collections::BTreeSet::new();
        self.favorite_lists.retain_mut(|list| {
            *list = list.trim().to_owned();
            !list.is_empty() && seen_favorites.insert(list.to_lowercase())
        });

        let mut seen_template_ids = std::collections::BTreeSet::new();
        self.task_templates.retain_mut(|template| {
            template.id = template.id.trim().to_owned();
            template.name = template.name.trim().to_owned();
            if template.name.is_empty() {
                template.name = if template.title.trim().is_empty() {
                    "Untitled template".to_owned()
                } else {
                    template.title.trim().to_owned()
                };
            }
            template.title = template.title.trim().to_owned();
            template.tags = crate::model::normalize_tags(template.tags.iter().cloned());
            template.assignees =
                crate::model::normalize_assignees(template.assignees.iter().cloned());
            template.watchers =
                crate::model::normalize_assignees(template.watchers.iter().cloned());
            !template.id.is_empty() && seen_template_ids.insert(template.id.clone())
        });

        let mut seen_list_template_ids = std::collections::BTreeSet::new();
        self.list_templates.retain_mut(|template| {
            template.id = template.id.trim().to_owned();
            template.name = template.name.trim().to_owned();
            template.description = template.description.trim().to_owned();
            if template.name.is_empty() {
                template.name = "Untitled list template".to_owned();
            }
            if template.id.is_empty() {
                template.id = slugify(&template.name);
            }
            if template.id.is_empty() || !seen_list_template_ids.insert(template.id.clone()) {
                return false;
            }
            fn normalize_tasks(tasks: &mut Vec<TaskTemplate>) {
                tasks.retain_mut(|task| {
                    task.title = task.title.trim().to_owned();
                    if task.title.is_empty() {
                        return false;
                    }
                    task.tags = crate::model::normalize_tags(task.tags.iter().cloned());
                    task.assignees =
                        crate::model::normalize_assignees(task.assignees.iter().cloned());
                    task.watchers =
                        crate::model::normalize_assignees(task.watchers.iter().cloned());
                    normalize_tasks(&mut task.children);
                    true
                });
            }
            normalize_tasks(&mut template.tasks);
            true
        });

        let mut seen_folder_template_ids = std::collections::BTreeSet::new();
        self.folder_templates.retain_mut(|template| {
            template.id = template.id.trim().to_owned();
            template.name = template.name.trim().to_owned();
            template.description = template.description.trim().to_owned();
            if template.name.is_empty() {
                template.name = "Untitled folder template".to_owned();
            }
            if template.id.is_empty() {
                template.id = slugify(&template.name);
            }
            if template.id.is_empty() || !seen_folder_template_ids.insert(template.id.clone()) {
                return false;
            }
            template.lists.retain_mut(|list| {
                list.name = list.name.trim().to_owned();
                list.description = list.description.trim().to_owned();
                !list.name.is_empty()
            });
            true
        });

        let mut seen_space_template_ids = std::collections::BTreeSet::new();
        self.space_templates.retain_mut(|template| {
            template.id = template.id.trim().to_owned();
            template.name = template.name.trim().to_owned();
            template.description = template.description.trim().to_owned();
            if template.name.is_empty() {
                template.name = "Untitled space template".to_owned();
            }
            if template.id.is_empty() {
                template.id = slugify(&template.name);
            }
            if template.id.is_empty() || !seen_space_template_ids.insert(template.id.clone()) {
                return false;
            }
            template.lists.retain_mut(|list| {
                list.name = list.name.trim().to_owned();
                !list.name.is_empty()
            });
            template.folders.retain_mut(|folder| {
                folder.name = folder.name.trim().to_owned();
                folder.lists.retain_mut(|list| {
                    list.name = list.name.trim().to_owned();
                    !list.name.is_empty()
                });
                !folder.name.is_empty()
            });
            true
        });

        let mut seen_doc_template_ids = std::collections::BTreeSet::new();
        self.doc_templates.retain_mut(|template| {
            template.id = template.id.trim().to_owned();
            template.name = template.name.trim().to_owned();
            template.title = template.title.trim().to_owned();
            if template.name.is_empty() {
                template.name = if template.title.is_empty() {
                    "Untitled doc template".to_owned()
                } else {
                    template.title.clone()
                };
            }
            if template.title.is_empty() {
                template.title = template.name.clone();
            }
            if template.id.is_empty() {
                template.id = slugify(&template.name);
            }
            if template.id.is_empty() || !seen_doc_template_ids.insert(template.id.clone()) {
                return false;
            }
            template.icon = template.icon.take().filter(|icon| !icon.trim().is_empty());
            template.tags = crate::model::normalize_tags(template.tags.iter().cloned());
            true
        });

        let mut seen_status_template_ids = std::collections::BTreeSet::new();
        self.status_templates.retain_mut(|template| {
            template.id = template.id.trim().to_owned();
            template.name = template.name.trim().to_owned();
            if template.name.is_empty() {
                template.name = "Untitled status template".to_owned();
            }
            if template.id.is_empty() {
                template.id = format!("status-template-{}", slugify(&template.name));
            }
            if template.id.is_empty() || !seen_status_template_ids.insert(template.id.clone()) {
                return false;
            }
            normalize_status_list(&mut template.statuses);
            !template.statuses.is_empty()
        });

        let entries: Vec<_> = std::mem::take(&mut self.space_meta).into_iter().collect();
        for (space, mut meta) in entries {
            let space = space.trim().to_owned();
            if space.is_empty() {
                continue;
            }
            meta.description = meta.description.trim().to_owned();
            meta.color = meta.color.trim().to_owned();
            meta.icon = meta.icon.trim().to_owned();
            meta.id_prefix = meta
                .id_prefix
                .take()
                .map(|value| value.trim().to_ascii_uppercase())
                .filter(|value| !value.is_empty());
            meta.default_view = meta
                .default_view
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            let mut seen = std::collections::BTreeSet::new();
            meta.view_order = meta
                .view_order
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty() && seen.insert(value.clone()))
                .collect();
            let mut seen = std::collections::BTreeSet::new();
            meta.required_views = meta
                .required_views
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty() && seen.insert(value.clone()))
                .collect();
            meta.default_task_type = meta
                .default_task_type
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| {
                    self.task_types
                        .iter()
                        .any(|task_type| &task_type.id == value)
                });
            let known_fields: std::collections::BTreeSet<String> =
                self.fields.iter().map(|field| field.id.clone()).collect();
            let mut seen_fields = std::collections::BTreeSet::new();
            meta.required_fields = meta
                .required_fields
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| known_fields.contains(value) && seen_fields.insert(value.clone()))
                .collect();
            let mut seen_order = std::collections::BTreeSet::new();
            meta.field_order = meta
                .field_order
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| known_fields.contains(value) && seen_order.insert(value.clone()))
                .collect();
            let mut seen_hidden = std::collections::BTreeSet::new();
            meta.hidden_fields = meta
                .hidden_fields
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| known_fields.contains(value) && seen_hidden.insert(value.clone()))
                .collect();
            if meta.description.is_empty()
                && meta.color.is_empty()
                && meta.icon.is_empty()
                && meta.id_prefix.is_none()
                && meta.default_view.is_none()
                && meta.view_order.is_empty()
                && meta.required_views.is_empty()
                && meta.default_task_type.is_none()
                && meta.required_fields.is_empty()
                && meta.field_order.is_empty()
                && meta.hidden_fields.is_empty()
                && !meta.private
            {
                continue;
            }
            self.space_meta.insert(space, meta);
        }

        let entries: Vec<_> = std::mem::take(&mut self.list_meta).into_iter().collect();
        for (list, mut meta) in entries {
            let list = list.trim().to_owned();
            if list.is_empty() {
                continue;
            }
            meta.description = meta.description.trim().to_owned();
            meta.color = meta.color.trim().to_owned();
            meta.icon = meta.icon.trim().to_owned();
            meta.assignee = meta
                .assignee
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            let mut seen = std::collections::BTreeSet::new();
            meta.required_fields = meta
                .required_fields
                .into_iter()
                .map(|field| field.trim().to_owned())
                .filter(|field| !field.is_empty() && seen.insert(field.clone()))
                .collect();
            let mut seen = std::collections::BTreeSet::new();
            meta.field_order = meta
                .field_order
                .into_iter()
                .map(|field| field.trim().to_owned())
                .filter(|field| !field.is_empty() && seen.insert(field.clone()))
                .collect();
            let mut seen = std::collections::BTreeSet::new();
            meta.hidden_fields = meta
                .hidden_fields
                .into_iter()
                .map(|field| field.trim().to_owned())
                .filter(|field| !field.is_empty() && seen.insert(field.clone()))
                .collect();
            meta.default_task_type = meta
                .default_task_type
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            meta.default_view = meta
                .default_view
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            let mut seen = std::collections::BTreeSet::new();
            meta.view_order = meta
                .view_order
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty() && seen.insert(value.clone()))
                .collect();
            let mut seen = std::collections::BTreeSet::new();
            meta.required_views = meta
                .required_views
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty() && seen.insert(value.clone()))
                .collect();
            meta.id_prefix = meta
                .id_prefix
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            if meta == ListMeta::default() {
                continue;
            }
            self.list_meta.insert(list, meta);
        }

        let entries: Vec<_> = std::mem::take(&mut self.folder_meta).into_iter().collect();
        for (folder, mut meta) in entries {
            let folder = folder.trim().to_owned();
            if folder.is_empty() {
                continue;
            }
            meta.description = meta.description.trim().to_owned();
            meta.color = meta.color.trim().to_owned();
            meta.icon = meta.icon.trim().to_owned();
            meta.default_view = meta
                .default_view
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            let mut seen = std::collections::BTreeSet::new();
            meta.view_order = meta
                .view_order
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty() && seen.insert(value.clone()))
                .collect();
            let mut seen = std::collections::BTreeSet::new();
            meta.required_views = meta
                .required_views
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty() && seen.insert(value.clone()))
                .collect();
            meta.default_task_type = meta
                .default_task_type
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| {
                    self.task_types
                        .iter()
                        .any(|task_type| &task_type.id == value)
                });
            let known_fields: std::collections::BTreeSet<String> =
                self.fields.iter().map(|field| field.id.clone()).collect();
            let mut seen_fields = std::collections::BTreeSet::new();
            meta.required_fields = meta
                .required_fields
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| known_fields.contains(value) && seen_fields.insert(value.clone()))
                .collect();
            let mut seen_order = std::collections::BTreeSet::new();
            meta.field_order = meta
                .field_order
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| known_fields.contains(value) && seen_order.insert(value.clone()))
                .collect();
            let mut seen_hidden = std::collections::BTreeSet::new();
            meta.hidden_fields = meta
                .hidden_fields
                .into_iter()
                .map(|value| value.trim().to_owned())
                .filter(|value| known_fields.contains(value) && seen_hidden.insert(value.clone()))
                .collect();
            if meta.description.is_empty()
                && meta.color.is_empty()
                && meta.icon.is_empty()
                && meta.default_view.is_none()
                && meta.view_order.is_empty()
                && meta.required_views.is_empty()
                && meta.default_task_type.is_none()
                && meta.required_fields.is_empty()
                && meta.field_order.is_empty()
                && meta.hidden_fields.is_empty()
                && !meta.private
            {
                continue;
            }
            self.folder_meta.insert(folder, meta);
        }

        let mut seen_checklist_template_ids = std::collections::BTreeSet::new();
        self.checklist_templates.retain_mut(|template| {
            template.id = template.id.trim().to_owned();
            template.name = template.name.trim().to_owned();
            template.items.retain_mut(|item| {
                *item = item.trim().to_owned();
                !item.is_empty()
            });
            if template.name.is_empty() || template.id.is_empty() {
                return false;
            }
            seen_checklist_template_ids.insert(template.id.clone())
        });

        if self.views.is_empty() {
            self.views = default_views();
        }
        let mut seen_views = std::collections::BTreeSet::new();
        self.views.retain_mut(|view| {
            view.id = view.id.trim().to_owned();
            view.name = view.name.trim().to_owned();
            if view.id.is_empty() || !seen_views.insert(view.id.clone()) {
                return false;
            }
            if view.name.is_empty() {
                view.name = view.kind.label().to_owned();
            }
            let settings = &mut view.settings;
            settings.group_by = settings.group_by.trim().to_owned();
            if settings.group_by.is_empty() {
                settings.group_by = "status".to_owned();
            }
            settings.row_height = match settings.row_height.trim() {
                "compact" => "compact".to_owned(),
                "tall" => "tall".to_owned(),
                _ => "medium".to_owned(),
            };
            settings.board_card_size = match settings.board_card_size.trim() {
                "compact" => "compact".to_owned(),
                "large" => "large".to_owned(),
                _ => "medium".to_owned(),
            };
            settings.gallery_size = match settings.gallery_size.trim() {
                "small" => "small".to_owned(),
                "large" => "large".to_owned(),
                _ => "medium".to_owned(),
            };
            settings.filter = match settings.filter.trim() {
                "today" => "today".to_owned(),
                "todo" => "todo".to_owned(),
                "in_progress" => "in_progress".to_owned(),
                "done" => "done".to_owned(),
                _ => "all".to_owned(),
            };
            settings.due_filter = settings.due_filter.take().and_then(|due| {
                matches!(due.trim(), "today" | "overdue" | "this_week" | "no_date")
                    .then(|| due.trim().to_owned())
            });
            for value in [
                &mut settings.status_filter,
                &mut settings.assignee_filter,
                &mut settings.tag_filter,
                &mut settings.task_type_filter,
            ] {
                if let Some(text) = value {
                    let text = text.trim().to_owned();
                    *value = (!text.is_empty()).then_some(text);
                }
            }
            // Legacy single-value filters become the condition list so older
            // workspace files keep filtering after the upgrade.
            if settings.conditions.is_empty() {
                settings.conditions = settings.effective_conditions();
            }
            settings
                .wip_limits
                .retain(|status, limit| !status.trim().is_empty() && *limit > 0);
            for limit in settings.wip_limits.values_mut() {
                *limit = (*limit).min(999);
            }
            true
        });
        if self.views.is_empty() {
            self.views = default_views();
        }

        let mut seen_people_ids = std::collections::BTreeSet::new();
        let mut seen_people_names = std::collections::BTreeSet::new();
        self.people.retain_mut(|person| {
            person.id = person.id.trim().to_owned();
            person.name = person.name.trim().to_owned();
            person.email = person.email.trim().to_owned();
            person.title = person.title.trim().to_owned();
            person.color = normalize_hex_color(&person.color);
            person.kind = if person.kind.trim().eq_ignore_ascii_case("agent") {
                "agent".to_owned()
            } else {
                "person".to_owned()
            };
            !(person.id.is_empty()
                || person.name.is_empty()
                || !seen_people_ids.insert(person.id.clone())
                || !seen_people_names.insert(person.name.to_lowercase()))
        });
        if self.people.is_empty() {
            self.people = default_people();
        }

        let mut seen_board_ids = std::collections::BTreeSet::new();
        for board in &mut self.whiteboards {
            board.name = board.name.trim().to_owned();
            if board.name.is_empty() {
                board.name = "Untitled whiteboard".to_owned();
            }
            board.id = board.id.trim().to_owned();
            if board.id.is_empty() {
                board.id = slugify(&board.name);
            }
            if board.id.is_empty() {
                board.id = "whiteboard".to_owned();
            }
            let base = board.id.clone();
            let mut suffix = 2;
            while !seen_board_ids.insert(board.id.clone()) {
                board.id = format!("{base}-{suffix}");
                suffix += 1;
            }
            board.background = match board.background.trim().to_lowercase().as_str() {
                "grid" => "grid".to_owned(),
                "plain" => "plain".to_owned(),
                _ => "dots".to_owned(),
            };
            let mut seen_node_ids = std::collections::BTreeSet::new();
            for (index, node) in board.nodes.iter_mut().enumerate() {
                node.id = node.id.trim().to_owned();
                if node.id.is_empty() {
                    node.id = format!("n{}", index + 1);
                }
                let base = node.id.clone();
                let mut suffix = 2;
                while !seen_node_ids.insert(node.id.clone()) {
                    node.id = format!("{base}-{suffix}");
                    suffix += 1;
                }
                if !node.x.is_finite() {
                    node.x = 0.0;
                }
                if !node.y.is_finite() {
                    node.y = 0.0;
                }
                node.x = node.x.clamp(-100_000.0, 100_000.0);
                node.y = node.y.clamp(-100_000.0, 100_000.0);
                if !node.w.is_finite() || node.w < 40.0 {
                    node.w = match node.kind {
                        WhiteboardNodeKind::Text => 220.0,
                        _ => 200.0,
                    };
                }
                if !node.h.is_finite() || node.h < 40.0 {
                    node.h = if node.kind == WhiteboardNodeKind::Text {
                        80.0
                    } else {
                        160.0
                    };
                }
                node.w = node.w.min(4000.0);
                node.h = node.h.min(4000.0);
                node.color = normalize_hex_color(&node.color);
            }
            let node_ids: std::collections::BTreeSet<String> =
                board.nodes.iter().map(|node| node.id.clone()).collect();
            let mut seen_edge_ids = std::collections::BTreeSet::new();
            let mut seen_edges = std::collections::BTreeSet::new();
            board.edges.retain_mut(|edge| {
                edge.id = edge.id.trim().to_owned();
                if edge.id.is_empty() {
                    edge.id = "e1".to_owned();
                }
                let base = edge.id.clone();
                let mut suffix = 2;
                while !seen_edge_ids.insert(edge.id.clone()) {
                    edge.id = format!("{base}-{suffix}");
                    suffix += 1;
                }
                edge.from = edge.from.trim().to_owned();
                edge.to = edge.to.trim().to_owned();
                edge.from != edge.to
                    && node_ids.contains(&edge.from)
                    && node_ids.contains(&edge.to)
                    && seen_edges.insert((edge.from.clone(), edge.to.clone()))
            });
        }

        let mut seen_automation_ids = std::collections::BTreeSet::new();
        self.automations.retain_mut(|automation| {
            automation.name = automation.name.trim().to_owned();
            if automation.name.is_empty() {
                automation.name = "Untitled automation".to_owned();
            }
            automation.id = automation.id.trim().to_owned();
            if automation.id.is_empty() {
                automation.id = slugify(&automation.name);
            }
            if automation.id.is_empty() {
                automation.id = "automation".to_owned();
            }
            let base = automation.id.clone();
            let mut suffix = 2;
            while !seen_automation_ids.insert(automation.id.clone()) {
                automation.id = format!("{base}-{suffix}");
                suffix += 1;
            }
            match &mut automation.trigger {
                AutomationTrigger::StatusChanged { status } => {
                    if let Some(value) = status {
                        *value = value.trim().to_owned();
                        if value.is_empty() {
                            *status = None;
                        }
                    }
                }
                AutomationTrigger::PriorityChanged { .. }
                | AutomationTrigger::TaskCreated
                | AutomationTrigger::AssigneeAdded
                | AutomationTrigger::DueDateSet
                | AutomationTrigger::CommentAdded
                | AutomationTrigger::TaskUpdated
                | AutomationTrigger::AttachmentAdded
                | AutomationTrigger::ChecklistCompleted
                | AutomationTrigger::TaskArchived
                | AutomationTrigger::TaskRestored
                | AutomationTrigger::DependencyResolved => {}
                AutomationTrigger::Schedule { minutes } => {
                    *minutes = (*minutes).clamp(1, 525_600);
                }
            }
            if automation.actions.is_empty()
                || automation.actions.len() > crate::model::MAX_AUTOMATION_ACTIONS
            {
                return false;
            }
            for action in &mut automation.actions {
                match action {
                    AutomationAction::SetStatus { status } => {
                        *status = status.trim().to_owned();
                        if status.is_empty() {
                            return false;
                        }
                    }
                    AutomationAction::SetPriority { .. } => {}
                    AutomationAction::AddAssignee { person }
                    | AutomationAction::RemoveAssignee { person }
                    | AutomationAction::AddWatcher { person } => {
                        *person = person.trim().to_owned();
                        if person.is_empty() {
                            return false;
                        }
                    }
                    AutomationAction::AddTag { tag } | AutomationAction::RemoveTag { tag } => {
                        *tag = tag.trim().trim_start_matches('#').trim().to_owned();
                        if tag.is_empty() {
                            return false;
                        }
                    }
                    AutomationAction::SetDueDate { offset_days }
                    | AutomationAction::SetStartDate { offset_days } => {
                        *offset_days = (*offset_days).clamp(-365, 365);
                    }
                    AutomationAction::SetField { field, value } => {
                        *field = field.trim().to_owned();
                        *value = value.trim().to_owned();
                        if field.is_empty() {
                            return false;
                        }
                    }
                    AutomationAction::AddComment { body } => {
                        *body = body.trim().to_owned();
                        if body.is_empty() {
                            return false;
                        }
                    }
                    AutomationAction::DelayMinutes { minutes } => {
                        *minutes = (*minutes).clamp(0, 43_200);
                    }
                }
            }
            if automation.conditions.len() > crate::model::MAX_AUTOMATION_CONDITIONS {
                return false;
            }
            for condition in &mut automation.conditions {
                use crate::model::AutomationCondition;
                // Trim every string payload; an empty payload invalidates
                // the automation rather than silently dropping the gate.
                let payloads: Vec<&mut String> = match condition {
                    AutomationCondition::StatusIs { status } => vec![status],
                    AutomationCondition::AssigneeIncludes { person } => vec![person],
                    AutomationCondition::CreatorIs { person } => vec![person],
                    AutomationCondition::TaskTypeIs { task_type } => vec![task_type],
                    AutomationCondition::TagIncludes { tag } => vec![tag],
                    AutomationCondition::FieldIsEmpty { field }
                    | AutomationCondition::FieldIsNotEmpty { field } => vec![field],
                    AutomationCondition::FieldEquals { field, value }
                    | AutomationCondition::FieldNotEquals { field, value } => {
                        vec![field, value]
                    }
                    AutomationCondition::FieldContains { field, value } => vec![field, value],
                    AutomationCondition::StatusGroupIs { .. }
                    | AutomationCondition::PriorityIs { .. }
                    | AutomationCondition::DueWithinDays { .. } => Vec::new(),
                };
                let mut invalid = false;
                for payload in payloads {
                    let trimmed = payload.trim().trim_start_matches('#').trim().to_owned();
                    *payload = trimmed;
                    if payload.is_empty() {
                        invalid = true;
                    }
                }
                if invalid {
                    return false;
                }
            }
            for run in &mut automation.runs {
                run.trigger = run.trigger.trim().to_owned();
                run.task_key = run.task_key.trim().to_owned();
                run.task_title = run.task_title.trim().to_owned();
                run.action = run.action.trim().to_owned();
                if let Some(error) = &mut run.error {
                    *error = error.trim().to_owned();
                    if error.is_empty() {
                        run.error = None;
                    }
                }
            }
            automation.runs.sort_by_key(|run| std::cmp::Reverse(run.at));
            automation.runs.truncate(MAX_AUTOMATION_RUNS);
            true
        });
        self.pending_automations.retain(|pending| {
            !pending.automation_id.trim().is_empty()
                && !pending.task_key.trim().is_empty()
                && !pending.actions.is_empty()
        });
        self.pending_automations
            .sort_by_key(|pending| pending.run_at);
        self.pending_automations
            .truncate(crate::model::MAX_PENDING_AUTOMATIONS);

        let mut seen_fields = std::collections::BTreeSet::new();
        self.fields.retain_mut(|field| {
            field.id = field.id.trim().to_owned();
            field.name = field.name.trim().to_owned();
            field.description = field.description.trim().to_owned();
            field.normalize_scope();
            if field.name.is_empty() || field.id.is_empty() || !seen_fields.insert(field.id.clone())
            {
                return false;
            }
            if field.kind.uses_options() {
                let mut seen_options = std::collections::BTreeSet::new();
                field.options = field
                    .options
                    .iter()
                    .map(|option| option.trim().to_owned())
                    .filter(|option| !option.is_empty() && seen_options.insert(option.clone()))
                    .collect();
                let mut colors = BTreeMap::new();
                for (option, color) in std::mem::take(&mut field.option_colors) {
                    if let Some(canonical) = field
                        .options
                        .iter()
                        .find(|candidate| candidate.eq_ignore_ascii_case(option.trim()))
                    {
                        colors.insert(canonical.clone(), normalize_hex_color(&color));
                    }
                }
                field.option_colors = colors;
            } else {
                field.options.clear();
                field.option_colors.clear();
            }
            true
        });

        let field_ids: std::collections::BTreeSet<String> =
            self.fields.iter().map(|field| field.id.clone()).collect();

        for view in &mut self.views {
            if view.settings.columns.is_empty() {
                continue;
            }
            let mut seen = std::collections::BTreeSet::new();
            view.settings.columns.retain_mut(|column| {
                column.id = column.id.trim().to_owned();
                if column.id.is_empty() || !seen.insert(column.id.clone()) {
                    return false;
                }
                if let Some(field_id) = field_id_from_column(&column.id) {
                    if !field_ids.contains(field_id) {
                        return false;
                    }
                }
                column.width = column.width.clamp(80.0, 640.0);
                true
            });
            for field in &self.fields {
                let id = column_id_for_field(&field.id);
                if !seen.contains(&id) {
                    view.settings.columns.push(ColumnConfig::new(
                        id,
                        true,
                        field.kind.default_width(),
                    ));
                }
            }
        }

        let mut seen_columns = std::collections::BTreeSet::new();
        self.columns.retain_mut(|column| {
            column.id = column.id.trim().to_owned();
            if column.id.is_empty() || !seen_columns.insert(column.id.clone()) {
                return false;
            }
            if let Some(field_id) = field_id_from_column(&column.id) {
                if !field_ids.contains(field_id) {
                    return false;
                }
            }
            column.width = column.width.clamp(80.0, 640.0);
            true
        });

        let had_assignee = seen_columns.contains(COL_ASSIGNEE);
        let had_custom_id = seen_columns.contains(COL_CUSTOM_ID);
        let had_rank = seen_columns.contains(COL_RANK);
        let mut initial = default_columns();
        initial.retain(|column| !seen_columns.contains(&column.id));
        self.columns.extend(initial);

        // Put a newly introduced Assignee column immediately after Name,
        // where ClickUp keeps it, without overriding a saved user order.
        if !had_assignee {
            if let Some(index) = self
                .columns
                .iter()
                .position(|column| column.id == COL_ASSIGNEE)
            {
                let column = self.columns.remove(index);
                let target = self
                    .columns
                    .iter()
                    .position(|column| column.id == COL_TITLE)
                    .map_or(1, |index| index + 1);
                self.columns.insert(target.min(self.columns.len()), column);
            }
        }
        if !had_custom_id {
            move_column_after_title(&mut self.columns, COL_CUSTOM_ID);
        }
        if !had_rank {
            move_column_after_any(
                &mut self.columns,
                COL_RANK,
                &[COL_PRIORITY, COL_CUSTOM_ID, COL_TITLE],
            );
        }

        // Existing saved views predate newly introduced built-in columns.
        // Add them hidden so a migration never changes the visible layout.
        let builtin_columns: Vec<ColumnConfig> = self
            .columns
            .iter()
            .filter(|column| is_builtin_column(&column.id))
            .cloned()
            .collect();
        for view in &mut self.views {
            if view.settings.columns.is_empty() {
                continue;
            }
            for column in &builtin_columns {
                if !view
                    .settings
                    .columns
                    .iter()
                    .any(|existing| existing.id == column.id)
                {
                    view.settings.columns.push(ColumnConfig::new(
                        column.id.clone(),
                        false,
                        column.width,
                    ));
                }
            }
        }

        for field in &self.fields {
            let id = column_id_for_field(&field.id);
            if !seen_columns.contains(&id) {
                self.columns
                    .push(ColumnConfig::new(id, true, field.kind.default_width()));
            }
        }

        if let Some(index) = self
            .columns
            .iter()
            .position(|column| column.id == COL_TITLE)
        {
            self.columns[index].visible = true;
            if index != 0 {
                let title = self.columns.remove(index);
                self.columns.insert(0, title);
            }
        }

        let status_ids: std::collections::BTreeSet<String> = self
            .statuses
            .iter()
            .chain(self.space_statuses.values().flatten())
            .map(|status| status.id.clone())
            .collect();
        let global_columns = &self.columns;
        for view in &mut self.views {
            let columns = if view.settings.columns.is_empty() {
                global_columns.as_slice()
            } else {
                view.settings.columns.as_slice()
            };
            if let Some(sort) = &view.settings.sort {
                let valid = columns
                    .iter()
                    .any(|column| column.id == sort.column && column.visible);
                if !valid {
                    view.settings.sort = None;
                }
            }
            if view
                .settings
                .status_filter
                .as_ref()
                .is_some_and(|status| !status_ids.contains(status))
            {
                view.settings.status_filter = None;
                view.settings
                    .conditions
                    .retain(|condition| condition.kind_key() != "status");
            }
        }

        if let Some(sort) = &self.sort {
            let column_exists = self
                .columns
                .iter()
                .any(|column| column.id == sort.column && column.visible);
            if !column_exists {
                self.sort = None;
            }
        }
    }

    pub fn field(&self, id: &str) -> Option<&FieldDef> {
        self.fields.iter().find(|field| field.id == id)
    }

    pub fn status(&self, id: &str) -> Option<&StatusDef> {
        self.statuses.iter().find(|status| status.id == id)
    }

    /// Effective catalogue for a Space, falling back to the workspace list.
    pub fn statuses_for_space(&self, space: &str) -> &[StatusDef] {
        self.space_statuses
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(space))
            .map(|(_, statuses)| statuses.as_slice())
            .unwrap_or(&self.statuses)
    }

    pub fn status_for_space(&self, space: &str, id: &str) -> Option<&StatusDef> {
        self.statuses_for_space(space)
            .iter()
            .find(|status| status.id == id)
    }

    pub fn default_status_for_space(&self, space: &str) -> &StatusDef {
        let statuses = self.statuses_for_space(space);
        statuses
            .iter()
            .find(|status| status.default)
            .or_else(|| statuses.first())
            .unwrap_or_else(|| self.default_status())
    }

    /// Effective catalogue for a Folder key such as `Work/Website`.
    pub fn statuses_for_folder(&self, folder: &str) -> &[StatusDef] {
        if let Some(statuses) = self
            .folder_statuses
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(folder))
            .map(|(_, statuses)| statuses.as_slice())
        {
            return statuses;
        }
        match list_space(folder) {
            Some(space) => self.statuses_for_space(space),
            None => &self.statuses,
        }
    }

    /// Effective catalogue for a list key such as `Work/Projects`.
    pub fn statuses_for_list(&self, list: Option<&str>) -> &[StatusDef] {
        if let Some(list) = list {
            if let Some(statuses) = self
                .list_statuses
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(list))
                .map(|(_, statuses)| statuses.as_slice())
            {
                return statuses;
            }
            if let Some((space, folder)) = list_space(list).zip(list_folder(list)) {
                let key = format!("{space}/{folder}");
                if let Some(statuses) = self
                    .folder_statuses
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&key))
                    .map(|(_, statuses)| statuses.as_slice())
                {
                    return statuses;
                }
            }
        }
        match list.and_then(list_space) {
            Some(space) => self.statuses_for_space(space),
            None => &self.statuses,
        }
    }

    pub fn status_for_list(&self, list: Option<&str>, id: &str) -> Option<&StatusDef> {
        self.statuses_for_list(list)
            .iter()
            .find(|status| status.id == id)
    }

    pub fn default_status_for_list(&self, list: Option<&str>) -> &StatusDef {
        let statuses = self.statuses_for_list(list);
        statuses
            .iter()
            .find(|status| status.default)
            .or_else(|| statuses.first())
            .unwrap_or_else(|| self.default_status())
    }

    /// Task type inherited by new tasks in a list: List first, then its
    /// Folder, then its Space. `None` falls back to the built-in `task` type.
    /// Fields visible at one location: workspace fields first, then Space,
    /// folder, and list definitions in creation order.
    pub fn fields_for_location(
        &self,
        space: Option<&str>,
        folder: Option<&str>,
        list: Option<&str>,
    ) -> Vec<&FieldDef> {
        let mut fields: Vec<&FieldDef> = self
            .fields
            .iter()
            .filter(|field| field.applies_to(space, folder, list))
            .collect();
        fields.sort_by_key(|field| field.scope_rank());
        fields
    }

    /// Fields visible for a task's list identity, including the inbox as the
    /// workspace scope.
    pub fn fields_for_list(&self, list: Option<&str>) -> Vec<&FieldDef> {
        self.fields_for_location(list.and_then(list_space), list.and_then(list_folder), list)
    }

    /// Task types visible at one location: workspace types first, then Space,
    /// folder, and list definitions in creation order.
    pub fn task_types_for_location(
        &self,
        space: Option<&str>,
        folder: Option<&str>,
        list: Option<&str>,
    ) -> Vec<&TaskTypeDef> {
        let mut types: Vec<&TaskTypeDef> = self
            .task_types
            .iter()
            .filter(|task_type| task_type.applies_to(space, folder, list))
            .collect();
        types.sort_by_key(|task_type| task_type.scope_rank());
        types
    }

    /// Task types visible for a list identity.
    pub fn task_types_for_list(&self, list: Option<&str>) -> Vec<&TaskTypeDef> {
        self.task_types_for_location(list.and_then(list_space), list.and_then(list_folder), list)
    }

    pub fn default_task_type_for_list(&self, list: Option<&str>) -> Option<&str> {
        let list = list?;
        if let Some(task_type) = self
            .list_meta
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(list))
            .and_then(|(_, meta)| meta.default_task_type.as_deref())
        {
            return Some(task_type);
        }
        if let (Some(space), Some(folder)) = (list_space(list), list_folder(list)) {
            let key = format!("{space}/{folder}");
            if let Some(task_type) = self
                .folder_meta
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&key))
                .and_then(|(_, meta)| meta.default_task_type.as_deref())
            {
                return Some(task_type);
            }
        }
        if let Some(space) = list_space(list) {
            if let Some(task_type) = self
                .space_meta
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(space))
                .and_then(|(_, meta)| meta.default_task_type.as_deref())
            {
                return Some(task_type);
            }
        }
        None
    }

    /// Custom fields required by a task's List, its Folder, and its Space.
    /// The union is returned in nearest-first order without duplicates.
    pub fn required_fields_for_list(&self, list: Option<&str>) -> Vec<&str> {
        let mut required: Vec<&str> = Vec::new();
        let Some(list) = list else {
            return required;
        };
        if let Some(meta) = self
            .list_meta
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(list))
            .map(|(_, meta)| meta)
        {
            for id in &meta.required_fields {
                if !required.contains(&id.as_str()) {
                    required.push(id);
                }
            }
        }
        if let (Some(space), Some(folder)) = (list_space(list), list_folder(list)) {
            let key = format!("{space}/{folder}");
            if let Some(meta) = self
                .folder_meta
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&key))
                .map(|(_, meta)| meta)
            {
                for id in &meta.required_fields {
                    if !required.contains(&id.as_str()) {
                        required.push(id);
                    }
                }
            }
        }
        if let Some(space) = list_space(list) {
            if let Some(meta) = self
                .space_meta
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(space))
                .map(|(_, meta)| meta)
            {
                for id in &meta.required_fields {
                    if !required.contains(&id.as_str()) {
                        required.push(id);
                    }
                }
            }
        }
        required
    }

    /// Custom field order for a List, Folder, or Space scope. The nearest
    /// non-empty order wins.
    pub fn field_order_for_location(
        &self,
        space: Option<&str>,
        folder: Option<&str>,
        list: Option<&str>,
    ) -> Vec<&str> {
        if let Some(list) = list {
            if let Some(meta) = self
                .list_meta
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(list))
                .map(|(_, meta)| meta)
            {
                if !meta.field_order.is_empty() {
                    return meta.field_order.iter().map(String::as_str).collect();
                }
            }
        }
        if let (Some(space), Some(folder)) = (space, folder) {
            let key = format!("{space}/{folder}");
            if let Some(meta) = self
                .folder_meta
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&key))
                .map(|(_, meta)| meta)
            {
                if !meta.field_order.is_empty() {
                    return meta.field_order.iter().map(String::as_str).collect();
                }
            }
        }
        if let Some(space) = space {
            if let Some(meta) = self
                .space_meta
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(space))
                .map(|(_, meta)| meta)
            {
                if !meta.field_order.is_empty() {
                    return meta.field_order.iter().map(String::as_str).collect();
                }
            }
        }
        Vec::new()
    }

    /// Fields hidden by the List, its Folder, or its Space.
    pub fn hidden_fields_for_location(
        &self,
        space: Option<&str>,
        folder: Option<&str>,
        list: Option<&str>,
    ) -> Vec<&str> {
        let mut hidden: Vec<&str> = Vec::new();
        if let Some(list) = list {
            if let Some(meta) = self
                .list_meta
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(list))
                .map(|(_, meta)| meta)
            {
                for id in &meta.hidden_fields {
                    if !hidden.contains(&id.as_str()) {
                        hidden.push(id);
                    }
                }
            }
        }
        if let (Some(space), Some(folder)) = (space, folder) {
            let key = format!("{space}/{folder}");
            if let Some(meta) = self
                .folder_meta
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&key))
                .map(|(_, meta)| meta)
            {
                for id in &meta.hidden_fields {
                    if !hidden.contains(&id.as_str()) {
                        hidden.push(id);
                    }
                }
            }
        }
        if let Some(space) = space {
            if let Some(meta) = self
                .space_meta
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(space))
                .map(|(_, meta)| meta)
            {
                for id in &meta.hidden_fields {
                    if !hidden.contains(&id.as_str()) {
                        hidden.push(id);
                    }
                }
            }
        }
        hidden
    }

    /// Every unique status definition across the workspace and its spaces.
    /// Used by cross-space pickers, filters, and dashboard breakdowns.
    pub fn all_statuses(&self) -> Vec<StatusDef> {
        let mut result = self.statuses.clone();
        for statuses in self.space_statuses.values() {
            for status in statuses {
                if !result.iter().any(|existing| existing.id == status.id) {
                    result.push(status.clone());
                }
            }
        }
        for statuses in self.folder_statuses.values() {
            for status in statuses {
                if !result.iter().any(|existing| existing.id == status.id) {
                    result.push(status.clone());
                }
            }
        }
        for statuses in self.list_statuses.values() {
            for status in statuses {
                if !result.iter().any(|existing| existing.id == status.id) {
                    result.push(status.clone());
                }
            }
        }
        result
    }

    /// Returns a Space catalogue for editing, seeding it from the workspace
    /// catalogue the first time the Space is customized.
    pub fn ensure_space_statuses(&mut self, space: &str) -> &mut Vec<StatusDef> {
        let existing = self
            .space_statuses
            .keys()
            .find(|name| name.eq_ignore_ascii_case(space))
            .cloned();
        if let Some(key) = existing {
            return self
                .space_statuses
                .get_mut(&key)
                .expect("space catalogue exists");
        }
        let seed = self.statuses.clone();
        self.space_statuses.insert(space.to_owned(), seed);
        self.space_statuses
            .get_mut(space)
            .expect("space catalogue was inserted")
    }

    /// Drops a Space override so it inherits the workspace catalogue again.
    pub fn clear_space_statuses(&mut self, space: &str) -> bool {
        let key = self
            .space_statuses
            .keys()
            .find(|name| name.eq_ignore_ascii_case(space))
            .cloned();
        key.is_some_and(|key| self.space_statuses.remove(&key).is_some())
    }

    /// Returns a Folder catalogue for editing, seeding it from the folder's
    /// current effective catalogue the first time the Folder is customized.
    pub fn ensure_folder_statuses(&mut self, folder: &str) -> &mut Vec<StatusDef> {
        let existing = self
            .folder_statuses
            .keys()
            .find(|name| name.eq_ignore_ascii_case(folder))
            .cloned();
        if let Some(key) = existing {
            return self
                .folder_statuses
                .get_mut(&key)
                .expect("folder catalogue exists");
        }
        let seed = self.statuses_for_folder(folder).to_vec();
        self.folder_statuses.insert(folder.to_owned(), seed);
        self.folder_statuses
            .get_mut(folder)
            .expect("folder catalogue was inserted")
    }

    /// Drops a Folder override so it inherits its Space or workspace.
    pub fn clear_folder_statuses(&mut self, folder: &str) -> bool {
        let key = self
            .folder_statuses
            .keys()
            .find(|name| name.eq_ignore_ascii_case(folder))
            .cloned();
        key.is_some_and(|key| self.folder_statuses.remove(&key).is_some())
    }

    pub fn rename_folder_statuses(&mut self, from: &str, to: &str) {
        let key = self
            .folder_statuses
            .keys()
            .find(|name| name.eq_ignore_ascii_case(from))
            .cloned();
        if let Some(key) = key {
            if let Some(statuses) = self.folder_statuses.remove(&key) {
                self.folder_statuses.insert(to.to_owned(), statuses);
            }
        }
    }

    /// Moves Folder status overrides when a Space is renamed.
    pub fn rename_folder_statuses_prefix(&mut self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        let entries: Vec<(String, Vec<StatusDef>)> = self
            .folder_statuses
            .iter()
            .filter(|(key, _)| key.starts_with(&prefix))
            .map(|(key, statuses)| (key.clone(), statuses.clone()))
            .collect();
        for (key, statuses) in entries {
            self.folder_statuses.remove(&key);
            if let Some(rest) = key.strip_prefix(&prefix) {
                self.folder_statuses
                    .insert(format!("{to}/{rest}"), statuses);
            }
        }
    }

    /// Returns a List catalogue for editing, seeding it from the list's current
    /// effective catalogue the first time the list is customized.
    pub fn ensure_list_statuses(&mut self, list: &str) -> &mut Vec<StatusDef> {
        let existing = self
            .list_statuses
            .keys()
            .find(|name| name.eq_ignore_ascii_case(list))
            .cloned();
        if let Some(key) = existing {
            return self
                .list_statuses
                .get_mut(&key)
                .expect("list catalogue exists");
        }
        let seed = self.statuses_for_list(Some(list)).to_vec();
        self.list_statuses.insert(list.to_owned(), seed);
        self.list_statuses
            .get_mut(list)
            .expect("list catalogue was inserted")
    }

    /// Drops a List override so it inherits its Space or workspace catalogue.
    pub fn clear_list_statuses(&mut self, list: &str) -> bool {
        let key = self
            .list_statuses
            .keys()
            .find(|name| name.eq_ignore_ascii_case(list))
            .cloned();
        key.is_some_and(|key| self.list_statuses.remove(&key).is_some())
    }

    pub fn rename_list_statuses(&mut self, from: &str, to: &str) {
        let key = self
            .list_statuses
            .keys()
            .find(|name| name.eq_ignore_ascii_case(from))
            .cloned();
        if let Some(key) = key {
            if let Some(statuses) = self.list_statuses.remove(&key) {
                self.list_statuses.insert(to.to_owned(), statuses);
            }
        }
    }

    /// Moves List status overrides when a Space or Folder is renamed.
    pub fn rename_list_statuses_prefix(&mut self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        let entries: Vec<(String, Vec<StatusDef>)> = self
            .list_statuses
            .iter()
            .filter(|(key, _)| key.starts_with(&prefix))
            .map(|(key, statuses)| (key.clone(), statuses.clone()))
            .collect();
        for (key, statuses) in entries {
            self.list_statuses.remove(&key);
            if let Some(rest) = key.strip_prefix(&prefix) {
                self.list_statuses.insert(format!("{to}/{rest}"), statuses);
            }
        }
    }

    pub fn rename_space_statuses(&mut self, from: &str, to: &str) {
        let key = self
            .space_statuses
            .keys()
            .find(|name| name.eq_ignore_ascii_case(from))
            .cloned();
        let Some(key) = key else {
            return;
        };
        if let Some(statuses) = self.space_statuses.remove(&key) {
            let mut new_key = to.to_owned();
            while self
                .space_statuses
                .keys()
                .any(|name| name.eq_ignore_ascii_case(&new_key))
            {
                new_key.push(' ');
            }
            self.space_statuses.insert(new_key, statuses);
        }
    }

    /// Moves every Space-scoped setting when a Space is renamed.
    pub fn rename_space(&mut self, from: &str, to: &str) {
        self.rename_space_statuses(from, to);
        let key = self
            .space_meta
            .keys()
            .find(|name| name.eq_ignore_ascii_case(from))
            .cloned();
        if let Some(key) = key {
            if let Some(meta) = self.space_meta.remove(&key) {
                self.space_meta.insert(to.to_owned(), meta);
            }
        }
        self.rename_list_meta_prefix(from, to);
        self.rename_list_statuses_prefix(from, to);
        self.rename_folder_statuses_prefix(from, to);
        self.rename_folder_meta_prefix(from, to);
    }

    /// Moves Folder settings when a Folder is renamed.
    pub fn rename_folder_meta(&mut self, from: &str, to: &str) {
        if let Some(meta) = self.folder_meta.remove(from) {
            self.folder_meta.insert(to.to_owned(), meta);
        }
        self.rename_folder_statuses(from, to);
    }

    /// Moves Folder settings for every Folder under a Space.
    pub fn rename_folder_meta_prefix(&mut self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        let entries: Vec<(String, FolderMeta)> = self
            .folder_meta
            .iter()
            .filter(|(key, _)| key.starts_with(&prefix))
            .map(|(key, meta)| (key.clone(), meta.clone()))
            .collect();
        for (key, meta) in entries {
            self.folder_meta.remove(&key);
            if let Some(rest) = key.strip_prefix(&prefix) {
                self.folder_meta.insert(format!("{to}/{rest}"), meta);
            }
        }
    }

    /// Moves List Info metadata when a List is renamed or moved.
    pub fn rename_list_meta(&mut self, from: &str, to: &str) {
        if let Some(meta) = self.list_meta.remove(from) {
            self.list_meta.insert(to.to_owned(), meta);
        }
    }

    /// Moves List Info metadata for every list under a Space or Folder.
    pub fn rename_list_meta_prefix(&mut self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        let entries: Vec<(String, ListMeta)> = self
            .list_meta
            .iter()
            .filter(|(key, _)| key.starts_with(&prefix))
            .map(|(key, meta)| (key.clone(), meta.clone()))
            .collect();
        for (key, meta) in entries {
            self.list_meta.remove(&key);
            if let Some(rest) = key.strip_prefix(&prefix) {
                self.list_meta.insert(format!("{to}/{rest}"), meta);
            }
        }
    }

    pub fn default_status(&self) -> &StatusDef {
        self.statuses
            .iter()
            .find(|status| status.default)
            .or_else(|| self.statuses.first())
            .expect("normalized workspaces always have a status")
    }

    pub fn statuses_of_kind(&self, kind: Status) -> impl Iterator<Item = &StatusDef> {
        self.statuses
            .iter()
            .filter(move |status| status.kind == kind)
    }

    pub fn column(&self, id: &str) -> Option<&ColumnConfig> {
        self.columns.iter().find(|column| column.id == id)
    }

    pub fn visible_columns(&self) -> impl Iterator<Item = &ColumnConfig> {
        self.columns.iter().filter(|column| column.visible)
    }

    pub fn move_column(&mut self, id: &str, offset: isize) {
        let Some(index) = self.columns.iter().position(|column| column.id == id) else {
            return;
        };
        let target = (index as isize + offset)
            .clamp(0, self.columns.len().saturating_sub(1) as isize) as usize;
        if index != target {
            let column = self.columns.remove(index);
            self.columns.insert(target, column);
        }
    }

    pub fn set_column_width(&mut self, id: &str, width: f32) {
        if let Some(column) = self.columns.iter_mut().find(|column| column.id == id) {
            column.width = width.clamp(80.0, 640.0);
        }
    }
}

/// Generates a field id that does not collide with an existing field.
pub fn next_field_id(fields: &[FieldDef], name: &str) -> String {
    let base = slugify(name);
    let base = if base.is_empty() { "field" } else { &base };
    let mut id = base.to_owned();
    let mut suffix = 2;
    while fields.iter().any(|field| field.id == id) {
        id = format!("{base}-{suffix}");
        suffix += 1;
    }
    id
}

pub fn column_id_for_field(field_id: &str) -> String {
    format!("{FIELD_PREFIX}{field_id}")
}

pub fn field_id_from_column(column_id: &str) -> Option<&str> {
    column_id.strip_prefix(FIELD_PREFIX)
}

pub fn is_builtin_column(id: &str) -> bool {
    matches!(
        id,
        COL_TITLE
            | COL_COMMENTS
            | COL_ASSIGNEE
            | COL_WATCHERS
            | COL_STATUS
            | COL_TASK_TYPE
            | COL_PRIORITY
            | COL_DUE_DATE
            | COL_TAGS
            | COL_LIST
            | COL_CREATED_AT
            | COL_CREATED_BY
            | COL_UPDATED_AT
            | COL_CLOSED_AT
            | COL_TIME_ESTIMATE
            | COL_SPRINT_POINTS
            | COL_CUSTOM_ID
            | COL_RANK
            | COL_TRACKED_TIME
    )
}

fn default_visible() -> bool {
    true
}

fn default_column_width() -> f32 {
    140.0
}

fn default_subgroup_by() -> String {
    "none".to_owned()
}

fn default_board_card_size() -> String {
    "medium".to_owned()
}

fn default_gallery_size() -> String {
    "medium".to_owned()
}

pub fn default_views() -> Vec<ViewConfig> {
    vec![
        ViewConfig::new("view-board", "Board", ViewKind::Board),
        ViewConfig::new("view-calendar", "Calendar", ViewKind::Calendar),
        ViewConfig::new("view-list", "List", ViewKind::List),
    ]
}

/// Generates a stable id for a new view of `kind`.
pub fn next_view_id(views: &[ViewConfig], kind: ViewKind) -> String {
    let base = match kind {
        ViewKind::List => "view-list",
        ViewKind::Board => "view-board",
        ViewKind::Table => "view-table",
        ViewKind::Calendar => "view-calendar",
        ViewKind::Workload => "view-workload",
        ViewKind::Gantt => "view-gantt",
        ViewKind::Timeline => "view-timeline",
        ViewKind::Activity => "view-activity",
        ViewKind::Gallery => "view-gallery",
        ViewKind::MindMap => "view-mind-map",
        ViewKind::Team => "view-team",
        ViewKind::Map => "view-map",
        ViewKind::Docs => "view-docs",
    };
    if !views.iter().any(|view| view.id == base) {
        return base.to_owned();
    }
    for suffix in 2.. {
        let candidate = format!("{base}-{suffix}");
        if !views.iter().any(|view| view.id == candidate) {
            return candidate;
        }
    }
    unreachable!()
}

/// Generates a display name that does not repeat an existing view name.
pub fn next_view_name(views: &[ViewConfig], kind: ViewKind) -> String {
    let base = kind.label();
    if !views
        .iter()
        .any(|view| view.name.eq_ignore_ascii_case(base))
    {
        return base.to_owned();
    }
    for suffix in 2.. {
        let candidate = format!("{base} {suffix}");
        if !views
            .iter()
            .any(|view| view.name.eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
    }
    unreachable!()
}

fn default_people() -> Vec<Person> {
    vec![Person::new("you", "You")]
}

pub fn default_task_types() -> Vec<TaskTypeDef> {
    vec![
        TaskTypeDef {
            id: "task".to_owned(),
            name: "Task".to_owned(),
            color: "#7B68EE".to_owned(),
            icon: "list".to_owned(),
            space: None,
            folder: None,
            list: None,
        },
        TaskTypeDef {
            id: "bug".to_owned(),
            name: "Bug".to_owned(),
            color: "#E93D82".to_owned(),
            icon: "bug".to_owned(),
            space: None,
            folder: None,
            list: None,
        },
        TaskTypeDef {
            id: "feature".to_owned(),
            name: "Feature".to_owned(),
            color: "#4A9EFF".to_owned(),
            icon: "sparkles".to_owned(),
            space: None,
            folder: None,
            list: None,
        },
        TaskTypeDef {
            id: "idea".to_owned(),
            name: "Idea".to_owned(),
            color: "#F9D900".to_owned(),
            icon: "lightbulb".to_owned(),
            space: None,
            folder: None,
            list: None,
        },
    ]
}

/// Repairs hand-edited task type catalogues: trims entries, normalizes colours
/// and icons, drops duplicates, and keeps the built-in `task` type available.
fn normalize_task_types(task_types: &mut Vec<TaskTypeDef>) {
    let mut seen = std::collections::BTreeSet::new();
    task_types.retain_mut(|task_type| {
        task_type.id = task_type.id.trim().to_lowercase();
        task_type.name = task_type.name.trim().to_owned();
        task_type.color = if crate::model::is_hex_color(&task_type.color) {
            task_type.color.trim().to_uppercase()
        } else {
            crate::model::default_task_type_color()
        };
        task_type.icon = task_type.icon.trim().to_lowercase();
        if !crate::model::is_task_type_icon(&task_type.icon) {
            task_type.icon = "list".to_owned();
        }
        task_type.normalize_scope();
        !task_type.id.is_empty() && !task_type.name.is_empty() && seen.insert(task_type.id.clone())
    });
    if task_types.is_empty() {
        *task_types = default_task_types();
    }
    if !task_types.iter().any(|task_type| task_type.id == "task") {
        task_types.insert(
            0,
            TaskTypeDef {
                id: "task".to_owned(),
                name: "Task".to_owned(),
                color: crate::model::default_task_type_color(),
                icon: "list".to_owned(),
                space: None,
                folder: None,
                list: None,
            },
        );
    }
}

fn default_statuses() -> Vec<StatusDef> {
    Status::ALL
        .into_iter()
        .enumerate()
        .map(|(order, kind)| StatusDef {
            id: kind.as_str().to_owned(),
            name: kind.label().to_owned(),
            color: kind.default_color().to_owned(),
            kind,
            order: order as u32,
            default: order == 0,
        })
        .collect()
}

pub(crate) fn normalize_status_list(statuses: &mut Vec<StatusDef>) {
    let mut seen = std::collections::BTreeSet::new();
    statuses.retain_mut(|status| {
        status.id = status.id.trim().to_owned();
        status.name = status.name.trim().to_owned();
        status.color = normalize_hex_color(&status.color);
        !status.id.is_empty() && !status.name.is_empty() && seen.insert(status.id.clone())
    });
    statuses.sort_by_key(|status| status.order);
    for (index, status) in statuses.iter_mut().enumerate() {
        status.order = index as u32;
    }
    if statuses.is_empty() {
        return;
    }
    if !statuses.iter().any(|status| status.default) {
        if let Some(first) = statuses.first_mut() {
            first.default = true;
        }
    }
    let mut default_seen = false;
    for status in statuses.iter_mut() {
        if status.default {
            if default_seen {
                status.default = false;
            } else {
                default_seen = true;
            }
        }
    }
}

fn normalize_hex_color(raw: &str) -> String {
    if crate::model::is_hex_color(raw) {
        raw.trim().to_uppercase()
    } else {
        "#87909E".to_owned()
    }
}

fn move_column_after_title(columns: &mut Vec<ColumnConfig>, id: &str) {
    move_column_after_any(columns, id, &[COL_TITLE]);
}

fn move_column_after_any(columns: &mut Vec<ColumnConfig>, id: &str, anchors: &[&str]) {
    if let Some(index) = columns.iter().position(|column| column.id == id) {
        let column = columns.remove(index);
        let target = anchors
            .iter()
            .find_map(|anchor| {
                columns
                    .iter()
                    .position(|column| column.id == *anchor)
                    .map(|index| index + 1)
            })
            .unwrap_or(0);
        columns.insert(target.min(columns.len()), column);
    }
}

fn ensure_visible_column(columns: &mut Vec<ColumnConfig>, id: &str, width: f32) {
    if let Some(column) = columns.iter_mut().find(|column| column.id == id) {
        column.visible = true;
    } else {
        columns.push(ColumnConfig::new(id, true, width));
    }
}

fn default_columns() -> Vec<ColumnConfig> {
    // ClickUp's default List: Name, ID, Assignee, Due date, Priority, Rank.
    vec![
        ColumnConfig::new(COL_TITLE, true, 340.0),
        ColumnConfig::new(COL_CUSTOM_ID, true, 110.0),
        ColumnConfig::new(COL_ASSIGNEE, true, 160.0),
        ColumnConfig::new(COL_WATCHERS, false, 140.0),
        ColumnConfig::new(COL_DUE_DATE, true, 160.0),
        ColumnConfig::new(COL_PRIORITY, true, 160.0),
        ColumnConfig::new(COL_RANK, true, 96.0),
        ColumnConfig::new(COL_STATUS, false, 132.0),
        ColumnConfig::new(COL_TASK_TYPE, false, 130.0),
        ColumnConfig::new(COL_COMMENTS, false, 100.0),
        ColumnConfig::new(COL_TAGS, false, 160.0),
        ColumnConfig::new(COL_LIST, false, 130.0),
        ColumnConfig::new(COL_CREATED_AT, false, 132.0),
        ColumnConfig::new(COL_CREATED_BY, false, 140.0),
        ColumnConfig::new(COL_UPDATED_AT, false, 132.0),
        ColumnConfig::new(COL_CLOSED_AT, false, 132.0),
        ColumnConfig::new(COL_TIME_ESTIMATE, false, 116.0),
        ColumnConfig::new(COL_SPRINT_POINTS, false, 116.0),
        ColumnConfig::new(COL_TRACKED_TIME, false, 112.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v1_config_migrates_to_current_schema() {
        let mut config: WorkspaceConfig = serde_yaml_ng::from_str("version: 1\n").unwrap();
        config.normalize();
        assert_eq!(config.version, SCHEMA_VERSION);
        assert!(!config.statuses.is_empty());
    }

    #[test]
    fn default_config_has_all_builtin_columns() {
        let config = WorkspaceConfig::default();
        assert_eq!(config.version, SCHEMA_VERSION);
        assert_eq!(config.columns.len(), 19);
        assert!(config
            .column(COL_TITLE)
            .is_some_and(|column| column.visible));
        assert!(config
            .column(COL_COMMENTS)
            .is_some_and(|column| !column.visible));
        assert!(config
            .column(COL_ASSIGNEE)
            .is_some_and(|column| column.visible));
        assert!(config
            .column(COL_DUE_DATE)
            .is_some_and(|column| column.visible));
        assert!(config
            .column(COL_CREATED_AT)
            .is_some_and(|column| !column.visible));
        assert!(config
            .column(COL_CREATED_BY)
            .is_some_and(|column| !column.visible));
        assert!(config
            .column(COL_UPDATED_AT)
            .is_some_and(|column| !column.visible));
        assert!(config
            .column(COL_CLOSED_AT)
            .is_some_and(|column| !column.visible));
        assert!(config
            .column(COL_TASK_TYPE)
            .is_some_and(|column| !column.visible && column.width == 130.0));
        assert!(config
            .column(COL_CUSTOM_ID)
            .is_some_and(|column| column.visible && column.width == 110.0));
        assert_eq!(config.columns[1].id, COL_CUSTOM_ID);
        assert!(config
            .column(COL_RANK)
            .is_some_and(|column| column.visible && column.width == 96.0));
        assert_eq!(
            config
                .columns
                .iter()
                .position(|column| column.id == COL_RANK),
            config
                .columns
                .iter()
                .position(|column| column.id == COL_PRIORITY)
                .map(|index| index + 1)
        );
        assert!(is_builtin_column(COL_RANK));
        assert!(is_builtin_column(COL_TASK_TYPE));
        assert_eq!(config.views.len(), 3);
        assert_eq!(next_view_name(&config.views, ViewKind::List), "List 2");
    }

    #[test]
    fn every_view_honours_show_subtasks_except_mind_map() {
        for kind in ViewKind::ALL {
            assert!(
                kind.includes_subtasks(true),
                "{kind:?} shows subtasks when on"
            );
            if kind == ViewKind::MindMap {
                assert!(
                    kind.includes_subtasks(false),
                    "Mind Map keeps its hierarchy when subtasks are hidden"
                );
            } else {
                assert!(
                    !kind.includes_subtasks(false),
                    "{kind:?} hides subtasks when off"
                );
            }
        }
        assert_eq!(ViewKind::ALL.len(), 13);
    }

    #[test]
    fn view_settings_task_type_filter_round_trips() {
        let settings = ViewSettings {
            task_type_filter: Some("bug".to_owned()),
            ..Default::default()
        };
        let yaml = serde_yaml_ng::to_string(&settings).expect("view settings serialize");
        assert!(yaml.contains("task_type_filter: bug"));
        let parsed: ViewSettings = serde_yaml_ng::from_str(&yaml).expect("view settings load");
        assert_eq!(parsed, settings);
    }

    #[test]
    fn old_view_config_without_task_type_filter_loads() {
        let yaml = r#"
views:
  - id: view-list
    name: List
    kind: list
    settings:
      group_by: priority
      status_filter: todo
"#;
        let config: WorkspaceConfig = serde_yaml_ng::from_str(yaml).expect("old config loads");
        let settings = &config.views[0].settings;
        assert_eq!(settings.group_by, "priority");
        assert_eq!(settings.status_filter.as_deref(), Some("todo"));
        assert_eq!(settings.task_type_filter, None);
        assert_eq!(settings.subgroup_by, "none");
        assert_eq!(settings.board_card_size, "medium");
        assert_eq!(settings.gallery_size, "medium");
    }

    #[test]
    fn gallery_view_kind_serializes_and_reloads() {
        assert_eq!(ViewKind::Gallery.label(), "Gallery");
        assert_eq!(
            next_view_id(&[], ViewKind::Gallery),
            "view-gallery".to_owned()
        );

        let view = ViewConfig::new("view-gallery", "Gallery", ViewKind::Gallery);
        let yaml = serde_yaml_ng::to_string(&view).expect("view serializes");
        assert!(yaml.contains("kind: gallery"));
        assert!(yaml.contains("gallery_size: medium"));

        let parsed: ViewConfig = serde_yaml_ng::from_str(&yaml).expect("view reloads");
        assert_eq!(parsed.kind, ViewKind::Gallery);
        assert_eq!(parsed.settings.gallery_size, "medium");
    }

    #[test]
    fn mind_map_view_kind_has_a_stable_id() {
        assert_eq!(ViewKind::MindMap.label(), "Mind Map");
        assert_eq!(
            next_view_id(&[], ViewKind::MindMap),
            "view-mind-map".to_owned()
        );

        let view = ViewConfig::new("view-mind-map", "Mind Map", ViewKind::MindMap);
        let yaml = serde_yaml_ng::to_string(&view).expect("view serializes");
        assert!(yaml.contains("kind: mind_map"));

        let parsed: ViewConfig = serde_yaml_ng::from_str(&yaml).expect("view reloads");
        assert_eq!(parsed.kind, ViewKind::MindMap);
    }

    #[test]
    fn team_view_kind_has_a_stable_id() {
        assert_eq!(ViewKind::Team.label(), "Team");
        assert_eq!(next_view_id(&[], ViewKind::Team), "view-team".to_owned());

        let view = ViewConfig::new("view-team", "Team", ViewKind::Team);
        let yaml = serde_yaml_ng::to_string(&view).expect("view serializes");
        assert!(yaml.contains("kind: team"));

        let parsed: ViewConfig = serde_yaml_ng::from_str(&yaml).expect("view reloads");
        assert_eq!(parsed.kind, ViewKind::Team);
    }

    #[test]
    fn map_view_kind_serializes_and_reloads() {
        assert_eq!(ViewKind::Map.label(), "Map");
        assert_eq!(next_view_id(&[], ViewKind::Map), "view-map".to_owned());

        let view = ViewConfig::new("view-map", "Map", ViewKind::Map);
        let yaml = serde_yaml_ng::to_string(&view).expect("view serializes");
        assert!(yaml.contains("kind: map"));

        let parsed: ViewConfig = serde_yaml_ng::from_str(&yaml).expect("view reloads");
        assert_eq!(parsed.kind, ViewKind::Map);
    }

    #[test]
    fn docs_view_kind_serializes_and_reloads() {
        assert_eq!(ViewKind::Docs.label(), "Docs");
        assert_eq!(next_view_id(&[], ViewKind::Docs), "view-docs".to_owned());

        let view = ViewConfig::new("view-docs", "Docs", ViewKind::Docs);
        let yaml = serde_yaml_ng::to_string(&view).expect("view serializes");
        assert!(yaml.contains("kind: docs"));

        let parsed: ViewConfig = serde_yaml_ng::from_str(&yaml).expect("view reloads");
        assert_eq!(parsed.kind, ViewKind::Docs);
    }

    #[test]
    fn location_field_kind_is_in_the_catalogue_and_serializes() {
        assert!(FieldKind::ALL.contains(&FieldKind::Location));
        assert_eq!(FieldKind::ALL.len(), 20);
        assert!(FieldKind::ALL.contains(&FieldKind::Relationship));
        assert!(FieldKind::ALL.contains(&FieldKind::Percent));
        assert!(FieldKind::ALL.contains(&FieldKind::DateRange));
        assert!(FieldKind::ALL.contains(&FieldKind::People));
        assert!(FieldKind::ALL.contains(&FieldKind::Formula));
        assert!(FieldKind::ALL.contains(&FieldKind::Rollup));
        assert!(FieldKind::Formula.is_numeric());
        assert!(FieldKind::Rollup.is_numeric());
        assert!(FieldKind::Percent.is_numeric());
        assert!(FieldKind::DateRange.accepts_text());
        assert!(!FieldKind::People.uses_options());
        assert_eq!(FieldKind::Location.label(), "Location");
        assert!(FieldKind::Location.accepts_text());
        assert!(!FieldKind::Location.is_numeric());
        assert!(!FieldKind::Location.uses_options());
        assert_eq!(FieldKind::Location.default_width(), 180.0);

        let yaml = serde_yaml_ng::to_string(&FieldKind::Location).expect("field kind serializes");
        assert_eq!(yaml.trim(), "location");
        let parsed: FieldKind = serde_yaml_ng::from_str(&yaml).expect("field kind reloads");
        assert_eq!(parsed, FieldKind::Location);

        let field = FieldDef::new("place", "Location", FieldKind::Location);
        let yaml = serde_yaml_ng::to_string(&field).expect("field definition serializes");
        assert!(yaml.contains("kind: location"));

        let mut scoped = FieldDef::new("stage", "Design stage", FieldKind::Text);
        scoped.list = Some("Work/Website/Design".to_owned());
        let yaml = serde_yaml_ng::to_string(&scoped).expect("scoped field serializes");
        assert!(yaml.contains("list: Work/Website/Design"));
        let parsed: FieldDef = serde_yaml_ng::from_str(&yaml).expect("scoped field reloads");
        assert_eq!(parsed, scoped);
        assert_eq!(
            parsed.scope_label().as_deref(),
            Some("List · Work/Website/Design")
        );

        let mut scoped_type = TaskTypeDef {
            id: "design-task".to_owned(),
            name: "Design task".to_owned(),
            color: "#7B68EE".to_owned(),
            icon: "list".to_owned(),
            space: None,
            folder: None,
            list: Some("Work/Website/Design".to_owned()),
        };
        let yaml = serde_yaml_ng::to_string(&scoped_type).expect("scoped task type serializes");
        assert!(yaml.contains("list: Work/Website/Design"));
        let parsed: TaskTypeDef = serde_yaml_ng::from_str(&yaml).expect("scoped type reloads");
        assert_eq!(parsed, scoped_type);
        scoped_type.space = Some("Work".to_owned());
        scoped_type.normalize_scope();
        assert_eq!(scoped_type.space, None);
    }

    #[test]
    fn gallery_size_defaults_and_normalizes() {
        assert_eq!(ViewSettings::default().gallery_size, "medium");
        assert_eq!(
            WorkspaceConfig::default().views[0].settings.gallery_size,
            "medium"
        );

        let mut config = WorkspaceConfig::default();
        let settings = &mut config.views[0].settings;

        settings.gallery_size = "small".to_owned();
        config.normalize();
        assert_eq!(config.views[0].settings.gallery_size, "small");

        config.views[0].settings.gallery_size = " large ".to_owned();
        config.normalize();
        assert_eq!(config.views[0].settings.gallery_size, "large");

        config.views[0].settings.gallery_size = "huge".to_owned();
        config.normalize();
        assert_eq!(config.views[0].settings.gallery_size, "medium");
    }

    #[test]
    fn old_people_config_defaults_to_active() {
        let yaml = r##"
people:
  - id: you
    name: You
  - id: layla
    name: Layla Haddad
    color: "#B36BFF"
"##;
        let config: WorkspaceConfig = serde_yaml_ng::from_str(yaml).expect("old config loads");
        assert!(config.people.iter().all(|person| person.active));
        assert!(config.people.iter().all(Person::is_active));
    }

    #[test]
    fn board_card_size_serializes_and_defaults_to_medium() {
        assert_eq!(ViewSettings::default().board_card_size, "medium");
        assert_eq!(
            WorkspaceConfig::default().views[0].settings.board_card_size,
            "medium"
        );

        let settings = ViewSettings {
            board_card_size: "large".to_owned(),
            ..Default::default()
        };
        let yaml = serde_yaml_ng::to_string(&settings).expect("view settings serialize");
        assert!(yaml.contains("board_card_size: large"));
        let parsed: ViewSettings = serde_yaml_ng::from_str(&yaml).expect("view settings load");
        assert_eq!(parsed, settings);
    }

    #[test]
    fn normalize_board_card_size_falls_back_to_medium() {
        let mut config = WorkspaceConfig::default();
        let settings = &mut config.views[0].settings;

        settings.board_card_size = "compact".to_owned();
        config.normalize();
        assert_eq!(config.views[0].settings.board_card_size, "compact");

        config.views[0].settings.board_card_size = " large ".to_owned();
        config.normalize();
        assert_eq!(config.views[0].settings.board_card_size, "large");

        config.views[0].settings.board_card_size = "huge".to_owned();
        config.normalize();
        assert_eq!(config.views[0].settings.board_card_size, "medium");
    }

    #[test]
    fn normalize_keeps_deleted_views_deleted() {
        let mut config = WorkspaceConfig::default();
        config.views.retain(|view| view.id != "view-board");
        config.normalize();
        assert!(!config.views.iter().any(|view| view.id == "view-board"));
        assert_eq!(config.views.len(), 2);
    }

    #[test]
    fn v2_config_shows_the_id_column_after_name_in_columns_and_views() {
        let mut config = WorkspaceConfig::default();
        config.version = 2;
        for column in &mut config.columns {
            if column.id == COL_CUSTOM_ID {
                column.visible = false;
            }
        }
        let moved = config
            .columns
            .iter()
            .position(|column| column.id == COL_CUSTOM_ID)
            .unwrap();
        let column = config.columns.remove(moved);
        config.columns.push(column);
        for view in &mut config.views {
            if let Some(column) = view
                .settings
                .columns
                .iter_mut()
                .find(|column| column.id == COL_CUSTOM_ID)
            {
                column.visible = false;
            }
        }

        config.normalize();

        assert_eq!(config.version, SCHEMA_VERSION);
        assert_eq!(config.columns[0].id, COL_TITLE);
        assert_eq!(config.columns[1].id, COL_CUSTOM_ID);
        assert!(config.columns[1].visible);
        for view in &config.views {
            if view.settings.columns.is_empty() {
                continue;
            }
            let index = view
                .settings
                .columns
                .iter()
                .position(|column| column.id == COL_CUSTOM_ID)
                .expect("view keeps the ID column");
            assert_eq!(index, 1);
            assert!(view.settings.columns[index].visible);
        }
    }

    #[test]
    fn v3_config_adds_the_rank_column_after_priority() {
        let mut config = WorkspaceConfig::default();
        config.version = 3;
        config.columns.retain(|column| column.id != COL_RANK);
        let view = config
            .views
            .iter_mut()
            .find(|view| view.id == "view-list")
            .expect("default list view");
        view.settings.columns = vec![
            ColumnConfig::new(COL_TITLE, true, 340.0),
            ColumnConfig::new(COL_PRIORITY, true, 160.0),
            ColumnConfig::new(COL_STATUS, false, 132.0),
        ];

        config.normalize();

        assert_eq!(config.version, SCHEMA_VERSION);
        let global = config
            .columns
            .iter()
            .position(|column| column.id == COL_RANK)
            .expect("rank column exists");
        let priority = config
            .columns
            .iter()
            .position(|column| column.id == COL_PRIORITY)
            .unwrap();
        assert_eq!(global, priority + 1);
        assert!(config.columns[global].visible);
        let view = config
            .views
            .iter()
            .find(|view| view.id == "view-list")
            .unwrap();
        let index = view
            .settings
            .columns
            .iter()
            .position(|column| column.id == COL_RANK)
            .expect("view gets rank");
        assert_eq!(index, 2);
        assert!(view.settings.columns[index].visible);
    }

    #[test]
    fn normalize_keeps_a_saved_assignee_column() {
        let mut config = WorkspaceConfig::default();
        config.columns.retain(|column| column.id != COL_ASSIGNEE);
        config.normalize();
        assert!(config
            .column(COL_ASSIGNEE)
            .is_some_and(|column| column.visible));
    }

    #[test]
    fn normalize_adds_the_task_type_column_without_moving_existing_columns() {
        let mut config = WorkspaceConfig::default();
        // Simulate a workspace saved before the Task type column existed.
        config.columns.retain(|column| column.id != COL_TASK_TYPE);
        let view = config
            .views
            .iter_mut()
            .find(|view| view.id == "view-list")
            .expect("default list view");
        view.settings.columns = vec![
            ColumnConfig::new(COL_TITLE, true, 340.0),
            ColumnConfig::new(COL_DUE_DATE, true, 160.0),
        ];

        config.normalize();

        let column = config
            .column(COL_TASK_TYPE)
            .expect("normalize adds the built-in column");
        assert!(!column.visible);
        assert_eq!(column.width, 130.0);
        let view = config
            .views
            .iter()
            .find(|view| view.id == "view-list")
            .expect("default list view");
        assert!(view
            .settings
            .columns
            .iter()
            .any(|column| column.id == COL_TASK_TYPE && !column.visible));
        assert_eq!(config.columns[0].id, COL_TITLE);
        assert_eq!(config.columns[0].width, 340.0);
    }

    #[test]
    fn workload_view_has_a_stable_id() {
        assert_eq!(ViewKind::Workload.label(), "Workload");
        assert_eq!(
            next_view_id(&[], ViewKind::Workload),
            "view-workload".to_owned()
        );
        assert_eq!(ViewKind::Gantt.label(), "Gantt");
        assert_eq!(next_view_id(&[], ViewKind::Gantt), "view-gantt".to_owned());
        assert_eq!(ViewKind::Activity.label(), "Activity");
        assert_eq!(
            next_view_id(&[], ViewKind::Activity),
            "view-activity".to_owned()
        );
        assert_eq!(ViewKind::Timeline.label(), "Timeline");
        assert_eq!(
            next_view_id(&[], ViewKind::Timeline),
            "view-timeline".to_owned()
        );
    }

    #[test]
    fn normalize_clamps_board_wip_limits() {
        let mut config = WorkspaceConfig::default();
        config.views[0]
            .settings
            .wip_limits
            .insert("todo".to_owned(), 0);
        config.views[0]
            .settings
            .wip_limits
            .insert("done".to_owned(), 2_000);
        config.normalize();
        assert!(!config.views[0].settings.wip_limits.contains_key("todo"));
        assert_eq!(config.views[0].settings.wip_limits.get("done"), Some(&999));
    }

    #[test]
    fn normalize_adds_columns_for_new_fields() {
        let mut config = WorkspaceConfig::default();
        config
            .fields
            .push(FieldDef::new("estimate", "Estimate", FieldKind::Number));
        config.normalize();

        let column = config
            .column(&column_id_for_field("estimate"))
            .expect("field column should exist");
        assert!(column.visible);
        assert_eq!(column.width, FieldKind::Number.default_width());
    }

    #[test]
    fn normalize_drops_columns_for_deleted_fields() {
        let mut config = WorkspaceConfig::default();
        config
            .columns
            .push(ColumnConfig::new(column_id_for_field("gone"), true, 140.0));
        config.normalize();
        assert!(config.column(&column_id_for_field("gone")).is_none());
    }

    #[test]
    fn normalize_forces_title_visible_and_clears_invalid_sort() {
        let mut config = WorkspaceConfig::default();
        if let Some(title) = config.columns.first_mut() {
            title.visible = false;
        }
        config.sort = Some(SortSpec::new("missing", false));
        config.normalize();

        assert!(config
            .column(COL_TITLE)
            .is_some_and(|column| column.visible));
        assert!(config.sort.is_none());
    }

    #[test]
    fn field_ids_are_unique() {
        let fields = vec![
            FieldDef::new("estimate", "Estimate", FieldKind::Number),
            FieldDef::new("estimate-2", "Estimate", FieldKind::Number),
        ];
        assert_eq!(next_field_id(&fields, "Estimate"), "estimate-3");
    }
}
