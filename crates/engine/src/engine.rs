//! Headless application engine.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::audit::{self, AuditEntry, AuditFilter, AuditStatus};
use crate::backup::{self, BackupInfo, ExportFormat};
use crate::command::{Command, Outcome};
use crate::error::EngineError;
use crate::filter::{compare_tasks, Counts, Filter, ListFilter};
use crate::git::{GitRepoInfo, GitService, GitStatus};
use crate::location::LocationValue;
use crate::markdown::serialize_task;
#[cfg(not(target_arch = "wasm32"))]
use crate::markdown::{parse_doc, serialize_doc};
use crate::model::{
    doc_copy_title, doc_id_for, is_valid_list_name, list_folder, list_key, list_key_in, list_name,
    list_space, slugify, split_list_key, split_task_key, task_id_for, task_key, ActivityEntry,
    Attachment, Automation, AutomationAction, AutomationRun, AutomationTrigger, Checklist,
    ChecklistItem, Comment, CompletionWarnings, Doc, DocExportFormat, DocPatch, DocTemplate,
    DocVersion, DocVersionContent, DuplicateOptions, FieldValue, Goal, GoalPatch, GoalTarget,
    GoalTargetKind, GoalUpdate, MergeOptions, Person, Status, StatusDef, Task, TaskKey, TaskPatch,
    TaskTemplate, TaskTypeDef, TrashEntry, Whiteboard,
};
use crate::rollup::{
    direct_subtask_rollup, nested_subtask_rollup, parent_breadcrumb, ParentBreadcrumb,
    SubtaskRollup,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::store::FsTaskStore;
#[cfg(not(target_arch = "wasm32"))]
use crate::store::StoreError;
use crate::store::{MemoryTaskStore, StoreKind, TaskStore};
use crate::view::{
    column_id_for_field, next_field_id, next_view_id, next_view_name, ChecklistTemplate,
    ColumnConfig, FieldDef, FieldKind, FieldSpec, FolderMeta, FolderTemplate, ListMeta,
    ListTemplate, SavedFilter, SortSpec, SpaceMeta, SpaceTemplate, ViewConfig, ViewKind,
    ViewSettings, WorkspaceConfig, COL_CREATED_AT, COL_DUE_DATE, COL_LIST, COL_PRIORITY,
    COL_STATUS, COL_TAGS, COL_TASK_TYPE, COL_TIME_ESTIMATE, COL_TITLE, COL_TRACKED_TIME,
};

const WATCH_DEBOUNCE: Duration = Duration::from_millis(300);
const MAX_TITLE_CHARS: usize = 300;

/// Optional Space, folder, and list identity for a scoped definition.
type DefinitionScope = (Option<String>, Option<String>, Option<String>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

impl Theme {
    pub fn toggled(self) -> Self {
        match self {
            Theme::Dark => Theme::Light,
            Theme::Light => Theme::Dark,
        }
    }
}

#[derive(Debug, Clone)]
pub struct WorkspaceInfo {
    pub label: String,
    pub kind: StoreKind,
    pub root: Option<PathBuf>,
}

/// Workspace attachment storage totals for Settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttachmentUsage {
    pub files: usize,
    pub total_bytes: u64,
    /// Assets that no task or Doc in `tasks/` references.
    pub unused_files: usize,
    pub unused_bytes: u64,
    /// Largest assets, biggest first, capped by the engine.
    pub largest: Vec<AttachmentUsageFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentUsageFile {
    pub name: String,
    pub bytes: u64,
}

/// A command's audit record before the command runs. The snapshot lets the
/// engine drop no-op updates without teaching every command handler about the
/// audit log.
struct PendingAudit {
    command: &'static str,
    summary: String,
    task_key: Option<TaskKey>,
    actor: String,
    snapshot: AuditSnapshot,
    /// Use the post-command task key, which can differ from the input key when
    /// a task is created, restored, duplicated, or moved.
    use_outcome_task: bool,
}

enum AuditSnapshot {
    /// Always record when the command returns `Ok`.
    Always,
    /// One task, compared before and after the command.
    Task(Box<Option<Task>>),
    /// Every task, for bulk operations such as manual ordering.
    Tasks(Vec<Task>),
    /// The workspace configuration.
    Config(Box<WorkspaceConfig>),
    /// Tasks and configuration, for renames and deletes that touch both.
    TasksAndConfig(Vec<Task>, Box<WorkspaceConfig>),
    /// The trash listing.
    Trash(Vec<TrashEntry>),
}

impl AuditSnapshot {
    fn task(task: Option<Task>) -> Self {
        Self::Task(Box::new(task))
    }

    fn tasks(tasks: Vec<Task>) -> Self {
        Self::Tasks(tasks)
    }

    fn config(config: WorkspaceConfig) -> Self {
        Self::Config(Box::new(config))
    }

    fn tasks_and_config(tasks: Vec<Task>, config: WorkspaceConfig) -> Self {
        Self::TasksAndConfig(tasks, Box::new(config))
    }

    fn trash(trash: Vec<TrashEntry>) -> Self {
        Self::Trash(trash)
    }

    fn changed(&self, engine: &Engine) -> bool {
        match self {
            Self::Always => true,
            Self::Task(before) => {
                let before = before.as_ref();
                let key = before.as_ref().map(Task::key);
                let after = key.as_deref().and_then(|key| engine.task(key));
                match (before.as_ref(), after) {
                    (Some(before), Some(after)) => before != after,
                    (None, None) => false,
                    _ => true,
                }
            }
            Self::Tasks(before) => &engine.tasks != before,
            Self::Config(before) => &engine.config != before.as_ref(),
            Self::TasksAndConfig(tasks, config) => {
                &engine.tasks != tasks || &engine.config != config.as_ref()
            }
            Self::Trash(before) => &engine.trash != before,
        }
    }
}

pub struct Engine {
    store: Option<Box<dyn TaskStore>>,
    workspace: Option<WorkspaceInfo>,
    tasks: Vec<Task>,
    trash: Vec<TrashEntry>,
    docs: Vec<Doc>,
    goals: Vec<Goal>,
    lists: Vec<String>,
    folders: Vec<String>,
    spaces: Vec<String>,
    archived_spaces: Vec<String>,
    archived_lists: Vec<String>,
    archived_folders: Vec<String>,
    filter: Filter,
    status_filter: Option<String>,
    list_filter: ListFilter,
    tag_filter: Option<String>,
    task_type_filter: Option<String>,
    assignee_filter: Option<String>,
    priority_filter: Option<crate::model::Priority>,
    due_filter: Option<crate::filter::DueFilter>,
    show_closed: bool,
    query: String,
    selected_key: Option<TaskKey>,
    config: WorkspaceConfig,
    config_error: Option<String>,
    theme: Theme,
    git: GitService,
    watch_rx: Option<Receiver<()>>,
    watch_pending: Option<Instant>,
    /// Failed local audit writes or reads since this workspace was opened.
    audit_errors: usize,
    /// Most recent audit error, surfaced in Settings without failing commands.
    audit_last_error: Option<String>,
    /// Previous task snapshots for undo, oldest first.
    undo_tasks: Vec<Task>,
    /// Undone task snapshots for redo, oldest first.
    redo_tasks: Vec<Task>,
    /// Last task created by `CreateTask`, for creation undo.
    last_created_key: Option<TaskKey>,
    /// Trash entry created by undoing the last task creation.
    last_created_trash: Option<String>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    /// An engine with no workspace. Native clients show an open-folder screen.
    pub fn new() -> Self {
        Self {
            store: None,
            workspace: None,
            tasks: Vec::new(),
            trash: Vec::new(),
            docs: Vec::new(),
            goals: Vec::new(),
            lists: Vec::new(),
            folders: Vec::new(),
            spaces: Vec::new(),
            archived_spaces: Vec::new(),
            archived_lists: Vec::new(),
            archived_folders: Vec::new(),
            filter: Filter::All,
            status_filter: None,
            list_filter: ListFilter::Any,
            tag_filter: None,
            task_type_filter: None,
            assignee_filter: None,
            priority_filter: None,
            due_filter: None,
            show_closed: true,
            query: String::new(),
            selected_key: None,
            config: WorkspaceConfig::default(),
            config_error: None,
            theme: Theme::Dark,
            git: GitService::new(),
            watch_rx: None,
            watch_pending: None,
            audit_errors: 0,
            audit_last_error: None,
            undo_tasks: Vec::new(),
            redo_tasks: Vec::new(),
            last_created_key: None,
            last_created_trash: None,
        }
    }

    /// The browser demo, backed by [`MemoryTaskStore`].
    pub fn sample() -> Self {
        let store = MemoryTaskStore::seeded();
        let mut tasks = store.list_tasks().unwrap_or_default();
        tasks.sort_by(compare_tasks);
        let mut trash = store.list_trash().unwrap_or_default();
        sort_trash(&mut trash);
        let mut lists = store.list_lists().unwrap_or_default();
        sort_lists(&mut lists);
        let mut folders = store.list_folders().unwrap_or_default();
        folders.sort_by_key(|name| name.to_lowercase());
        let mut spaces = store.list_spaces().unwrap_or_default();
        spaces.sort_by_key(|name| name.to_lowercase());
        let mut archived_spaces = store.list_archived_spaces().unwrap_or_default();
        archived_spaces.sort_by_key(|name| name.to_lowercase());
        let mut archived_lists = store.list_archived_lists().unwrap_or_default();
        archived_lists.sort_by_key(|name| name.to_lowercase());
        let mut archived_folders = store.list_archived_folders().unwrap_or_default();
        archived_folders.sort_by_key(|name| name.to_lowercase());
        let mut engine = Self {
            store: Some(Box::new(store)),
            workspace: Some(WorkspaceInfo {
                label: "Demo workspace".to_owned(),
                kind: StoreKind::Memory,
                root: None,
            }),
            tasks,
            trash,
            docs: Vec::new(),
            goals: Vec::new(),
            lists,
            folders,
            spaces,
            archived_spaces,
            archived_lists,
            archived_folders,
            filter: Filter::All,
            status_filter: None,
            list_filter: ListFilter::Any,
            tag_filter: None,
            task_type_filter: None,
            assignee_filter: None,
            priority_filter: None,
            due_filter: None,
            show_closed: true,
            query: String::new(),
            selected_key: None,
            config: WorkspaceConfig::default(),
            config_error: None,
            theme: Theme::Dark,
            git: GitService::new(),
            watch_rx: None,
            watch_pending: None,
            audit_errors: 0,
            audit_last_error: None,
            undo_tasks: Vec::new(),
            redo_tasks: Vec::new(),
            last_created_key: None,
            last_created_trash: None,
        };
        // The demo mirrors ClickUp's default "Category" grouping. Persist it in
        // the memory store as well so reloads (folder/list renames, watches)
        // keep the same columns.
        engine
            .config
            .fields
            .push(crate::view::default_category_field());
        engine.config.columns.insert(
            2,
            ColumnConfig::new(crate::view::column_id_for_field("group"), true, 126.0),
        );
        if let Some(store) = engine.store.as_mut() {
            let _ = store.save_config(&engine.config);
        }
        engine.apply_status_catalog();
        engine.selected_key = engine.first_open_task_key();
        engine
    }

    /// Mounts an already-loaded store, used by the browser shell for a GitHub
    /// repository. Native clients open a folder through [`Engine::open_workspace`].
    pub fn from_store(store: Box<dyn TaskStore>) -> Result<Self, EngineError> {
        let mut tasks = store.list_tasks()?;
        let mut trash = store.list_trash()?;
        let mut lists = store.list_lists()?;
        let mut folders = store.list_folders()?;
        let mut spaces = store.list_spaces()?;
        let mut archived_spaces = store.list_archived_spaces()?;
        let mut archived_lists = store.list_archived_lists()?;
        let mut archived_folders = store.list_archived_folders()?;
        let (mut config, config_error) = match store.load_config() {
            Ok(config) => (config, None),
            Err(err) => (WorkspaceConfig::default(), Some(err.to_string())),
        };
        config.normalize();

        tasks.sort_by(compare_tasks);
        sort_trash(&mut trash);
        sort_lists(&mut lists);
        folders.sort_by_key(|name| name.to_lowercase());
        spaces.sort_by_key(|name| name.to_lowercase());
        archived_spaces.sort_by_key(|name| name.to_lowercase());
        archived_lists.sort_by_key(|name| name.to_lowercase());
        archived_folders.sort_by_key(|name| name.to_lowercase());

        let workspace = WorkspaceInfo {
            label: store.label(),
            kind: store.kind(),
            root: store.root(),
        };
        let mut engine = Self {
            store: Some(store),
            workspace: Some(workspace),
            tasks,
            trash,
            docs: Vec::new(),
            goals: Vec::new(),
            lists,
            folders,
            spaces,
            archived_spaces,
            archived_lists,
            archived_folders,
            filter: Filter::All,
            status_filter: None,
            list_filter: ListFilter::Any,
            tag_filter: None,
            task_type_filter: None,
            assignee_filter: None,
            priority_filter: None,
            due_filter: None,
            show_closed: true,
            query: String::new(),
            selected_key: None,
            config,
            config_error,
            theme: Theme::Dark,
            git: GitService::new(),
            watch_rx: None,
            watch_pending: None,
            audit_errors: 0,
            audit_last_error: None,
            undo_tasks: Vec::new(),
            redo_tasks: Vec::new(),
            last_created_key: None,
            last_created_trash: None,
        };
        engine.selected_key = engine.first_open_task_key();
        Ok(engine)
    }

    pub fn workspace(&self) -> Option<&WorkspaceInfo> {
        self.workspace.as_ref()
    }

    pub fn has_workspace(&self) -> bool {
        self.store.is_some()
    }

    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_tasks.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo_tasks.len()
    }

    /// Deleted tasks waiting in the workspace trash, newest first.
    pub fn trash_entries(&self) -> &[TrashEntry] {
        &self.trash
    }

    /// All Docs-hub pages, newest update first.
    pub fn docs(&self) -> &[Doc] {
        &self.docs
    }

    pub fn doc(&self, id: &str) -> Option<&Doc> {
        self.docs.iter().find(|doc| doc.id == id)
    }

    pub fn doc_backlinks(&self, doc_id: &str) -> Vec<crate::search::DocBacklink> {
        crate::search::doc_backlinks(&self.docs, doc_id)
    }

    pub fn doc_unlinked_references(&self, doc_id: &str) -> Vec<crate::search::DocBacklink> {
        crate::search::doc_unlinked_references(&self.docs, doc_id)
    }

    /// Saved versions of a Doc, newest first. History is local-only, so the
    /// web build returns an empty list.
    pub fn doc_versions(&self, doc_id: &str) -> Vec<DocVersion> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(dir) = self.docs_root() else {
                return Vec::new();
            };
            crate::doc_history::list_versions(&dir, doc_id)
                .into_iter()
                .map(|snapshot| DocVersion {
                    id: snapshot.id,
                    doc_id: doc_id.to_owned(),
                    created_at: snapshot.created_at,
                    title: snapshot.title,
                    size_bytes: snapshot.size_bytes,
                    word_count: snapshot.word_count,
                })
                .collect()
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = doc_id;
            Vec::new()
        }
    }

    /// The title and body of one saved version, for preview and compare.
    pub fn doc_version_content(&self, doc_id: &str, version_id: &str) -> Option<DocVersionContent> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = self.docs_root()?;
            crate::doc_history::read_version(&dir, doc_id, version_id)
                .ok()
                .map(|doc| DocVersionContent {
                    title: doc.title,
                    body: doc.body,
                })
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (doc_id, version_id);
            None
        }
    }

    /// All Goals, newest update first.
    pub fn goals(&self) -> &[Goal] {
        &self.goals
    }

    pub fn goal(&self, id: &str) -> Option<&Goal> {
        self.goals.iter().find(|goal| goal.id == id)
    }

    /// Current and goal values for a target, resolving task-completion targets
    /// against the live task store.
    pub fn goal_target_values(&self, target: &GoalTarget) -> (f64, f64) {
        match target.kind {
            GoalTargetKind::Tasks => {
                let matching: Vec<&Task> = self
                    .tasks
                    .iter()
                    .filter(|task| !task.archived)
                    .filter(|task| {
                        target
                            .linked_list
                            .as_deref()
                            .is_none_or(|list| task.list.as_deref() == Some(list))
                    })
                    .collect();
                let done = matching.iter().filter(|task| task.is_done()).count();
                (done as f64, matching.len() as f64)
            }
            GoalTargetKind::Boolean => (if target.current >= 1.0 { 1.0 } else { 0.0 }, 1.0),
            GoalTargetKind::Number | GoalTargetKind::Currency => {
                (target.current.max(0.0), target.target.max(1.0))
            }
        }
    }

    pub fn goal_target_progress(&self, target: &GoalTarget) -> f32 {
        if target.kind == GoalTargetKind::Tasks {
            let (current, total) = self.goal_target_values(target);
            return if total <= 0.0 {
                0.0
            } else {
                (current / total).clamp(0.0, 1.0) as f32
            };
        }
        let (current, target_value) = self.goal_target_values(target);
        let span = target_value - target.start;
        if span.abs() < f64::EPSILON {
            return if current >= target_value { 1.0 } else { 0.0 };
        }
        ((current - target.start) / span).clamp(0.0, 1.0) as f32
    }

    /// Average progress across a goal's targets, resolving task-derived
    /// targets against live task completion. A goal without targets rolls up
    /// its active sub-goals instead.
    pub fn goal_progress(&self, goal: &Goal) -> f32 {
        self.goal_progress_depth(goal, 0)
    }

    fn goal_progress_depth(&self, goal: &Goal, depth: usize) -> f32 {
        if depth > 16 {
            return 0.0;
        }
        if !goal.targets.is_empty() {
            return goal
                .targets
                .iter()
                .map(|target| self.goal_target_progress(target))
                .sum::<f32>()
                / goal.targets.len() as f32;
        }
        let children: Vec<&Goal> = self
            .goals
            .iter()
            .filter(|candidate| {
                candidate.parent.as_deref() == Some(goal.id.as_str())
                    && !candidate.archived
                    && candidate.id != goal.id
            })
            .collect();
        if children.is_empty() {
            return 0.0;
        }
        children
            .iter()
            .map(|child| self.goal_progress_depth(child, depth + 1))
            .sum::<f32>()
            / children.len() as f32
    }

    pub fn is_favorite_list(&self, list: &str) -> bool {
        self.config
            .favorite_lists
            .iter()
            .any(|favorite| favorite == list)
    }

    pub fn lists(&self) -> &[String] {
        &self.lists
    }

    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    pub fn spaces(&self) -> &[String] {
        &self.spaces
    }

    /// Spaces hidden in the workspace archive, sorted for display.
    pub fn archived_spaces(&self) -> &[String] {
        &self.archived_spaces
    }

    /// Lists hidden in the workspace archive, sorted for display.
    pub fn archived_lists(&self) -> &[String] {
        &self.archived_lists
    }

    /// Folders hidden in the workspace archive, sorted for display.
    pub fn archived_folders(&self) -> &[String] {
        &self.archived_folders
    }

    /// Workspace-defined fields, columns, and sorting.
    pub fn config(&self) -> &WorkspaceConfig {
        &self.config
    }

    pub fn fields(&self) -> &[FieldDef] {
        &self.config.fields
    }

    /// Custom fields visible for one list identity.
    pub fn fields_for_list(&self, list: Option<&str>) -> Vec<FieldDef> {
        self.config
            .fields_for_list(list)
            .into_iter()
            .cloned()
            .collect()
    }

    /// Custom fields visible for the task's own list.
    pub fn fields_for_task(&self, task: &Task) -> Vec<FieldDef> {
        self.fields_for_list(task.list.as_deref())
    }

    /// Task types visible for one list identity.
    pub fn task_types_for_list(&self, list: Option<&str>) -> Vec<TaskTypeDef> {
        self.config
            .task_types_for_list(list)
            .into_iter()
            .cloned()
            .collect()
    }

    /// Task types visible for the task's own list.
    pub fn task_types_for_task(&self, task: &Task) -> Vec<TaskTypeDef> {
        self.task_types_for_list(task.list.as_deref())
    }

    pub fn columns(&self) -> &[ColumnConfig] {
        &self.config.columns
    }

    pub fn sort(&self) -> Option<&SortSpec> {
        self.config.sort.as_ref()
    }

    /// A parse error from `tasks/.maham.yaml`, if the last load fell back to
    /// the default column layout.
    pub fn config_error(&self) -> Option<&str> {
        self.config_error.as_deref()
    }

    /// Task counts per list, in the same order as [`Engine::lists`].
    pub fn list_summaries(&self) -> Vec<(String, usize)> {
        self.lists
            .iter()
            .map(|name| {
                let count = self
                    .tasks
                    .iter()
                    .filter(|task| task.list.as_deref() == Some(name.as_str()))
                    .count();
                (name.clone(), count)
            })
            .collect()
    }

    pub fn inbox_count(&self) -> usize {
        self.tasks.iter().filter(|task| task.list.is_none()).count()
    }

    pub fn filter(&self) -> Filter {
        self.filter
    }

    pub fn status_filter(&self) -> Option<&str> {
        self.status_filter.as_deref()
    }

    pub fn list_filter(&self) -> &ListFilter {
        &self.list_filter
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn tag_filter(&self) -> Option<&str> {
        self.tag_filter.as_deref()
    }

    pub fn task_type_filter(&self) -> Option<&str> {
        self.task_type_filter.as_deref()
    }

    pub fn assignee_filter(&self) -> Option<&str> {
        self.assignee_filter.as_deref()
    }

    pub fn priority_filter(&self) -> Option<crate::model::Priority> {
        self.priority_filter
    }

    pub fn due_filter(&self) -> Option<crate::filter::DueFilter> {
        self.due_filter
    }

    pub fn show_closed(&self) -> bool {
        self.show_closed
    }

    /// Unique tags in the workspace, case-insensitively sorted.
    pub fn tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = Vec::new();
        for task in &self.tasks {
            for tag in &task.tags {
                if !tags
                    .iter()
                    .any(|existing: &String| existing.eq_ignore_ascii_case(tag))
                {
                    tags.push(tag.clone());
                }
            }
        }
        tags.sort_by_key(|tag| tag.to_lowercase());
        tags
    }

    pub fn people(&self) -> &[Person] {
        &self.config.people
    }

    /// Resolves a stored assignee name to its registry profile. Deactivated
    /// people still resolve so existing assignments keep their colours.
    pub fn person(&self, name: &str) -> Option<&Person> {
        self.config
            .people
            .iter()
            .find(|person| !person.archived && person.name.eq_ignore_ascii_case(name.trim()))
    }

    /// The person who owns this local workspace; the default is "You".
    pub fn current_person(&self) -> Option<&Person> {
        self.config
            .people
            .iter()
            .find(|person| person.id == "you" && !person.archived)
            .or_else(|| self.config.people.iter().find(|person| !person.archived))
    }

    /// The current person when they can still take new work. Deactivated
    /// people keep authorship of old activity but are not offered as a new
    /// assignee or watcher.
    pub fn active_current_person(&self) -> Option<&Person> {
        self.config
            .people
            .iter()
            .find(|person| person.id == "you" && person.is_active())
            .or_else(|| self.config.people.iter().find(|person| person.is_active()))
    }

    pub fn whiteboards(&self) -> &[Whiteboard] {
        &self.config.whiteboards
    }

    pub fn whiteboard(&self, id: &str) -> Option<&Whiteboard> {
        self.config.whiteboards.iter().find(|board| board.id == id)
    }

    pub fn automations(&self) -> &[Automation] {
        &self.config.automations
    }

    pub fn automation(&self, id: &str) -> Option<&Automation> {
        self.config
            .automations
            .iter()
            .find(|automation| automation.id == id)
    }

    /// Assignee names offered for new selections: active registry people plus
    /// ad-hoc names already stored on tasks. Deactivated people are skipped,
    /// which also keeps them out of workload rows and assignee filters. Their
    /// existing assignments still resolve through [`Engine::person`].
    pub fn assignees(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .config
            .people
            .iter()
            .filter(|person| person.is_active())
            .map(|person| person.name.clone())
            .collect();
        for task in &self.tasks {
            for person in &task.assignees {
                let deactivated = self.config.people.iter().any(|registered| {
                    !registered.is_active() && registered.name.eq_ignore_ascii_case(person)
                });
                if deactivated
                    || names
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(person))
                {
                    continue;
                }
                names.push(person.clone());
            }
        }
        names.sort_by_key(|name| name.to_lowercase());
        names
    }

    /// Every assignee name that can appear in the UI, including deactivated
    /// people who still own tasks. Grouping uses this so existing work does not
    /// disappear from a board when its assignee is deactivated.
    pub fn all_assignees(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .config
            .people
            .iter()
            .filter(|person| !person.archived)
            .map(|person| person.name.clone())
            .collect();
        for task in &self.tasks {
            for person in &task.assignees {
                if !names
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(person))
                {
                    names.push(person.clone());
                }
            }
        }
        names.sort_by_key(|name| name.to_lowercase());
        names
    }

    /// Storage key of the selected task (`list/id`, or just `id`).
    pub fn selected_key(&self) -> Option<&str> {
        self.selected_key.as_deref()
    }

    pub fn selected_task(&self) -> Option<&Task> {
        let key = self.selected_key.as_deref()?;
        self.task(key)
    }

    pub fn task(&self, key: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.key() == key)
    }

    pub fn theme(&self) -> Theme {
        self.theme
    }

    pub fn git_status(&self) -> &GitStatus {
        self.git.status()
    }

    pub fn git_info(&self) -> &GitRepoInfo {
        self.git.info()
    }

    pub fn git_last_sync(&self) -> Option<chrono::DateTime<Utc>> {
        self.git.last_sync()
    }

    pub fn git_detail(&self) -> Option<&str> {
        self.git.detail()
    }

    pub fn can_sync_git(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.workspace
                .as_ref()
                .is_some_and(|workspace| workspace.kind == StoreKind::Filesystem)
                && self
                    .workspace
                    .as_ref()
                    .and_then(|w| w.root.as_ref())
                    .is_some()
        }
    }

    pub fn today(&self) -> NaiveDate {
        Local::now().date_naive()
    }

    /// Builds a new task id with the list's optional prefix.
    fn task_id_with_prefix(&self, title: &str, list: Option<&str>, today: NaiveDate) -> String {
        let base = task_id_for(title, today);
        let list_prefix = list
            .and_then(|list| {
                self.config
                    .list_meta
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(list))
                    .map(|(_, meta)| meta)
            })
            .and_then(|meta| meta.id_prefix.clone());
        let prefix = list_prefix.or_else(|| {
            list.and_then(list_space).and_then(|space| {
                self.config
                    .space_meta
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(space))
                    .and_then(|(_, meta)| meta.id_prefix.clone())
            })
        });
        match prefix {
            Some(prefix) => format!("{prefix}-{base}"),
            None => base,
        }
    }

    /// All tasks matching the current filter, tag, and search, in UI order.
    pub fn visible_tasks(&self) -> Vec<&Task> {
        self.collect_visible(false)
    }

    /// Visible tasks including subtasks, for the expandable list tree.
    pub fn visible_tasks_with_subtasks(&self) -> Vec<&Task> {
        self.collect_visible(true)
    }

    /// Visible tasks for one view kind. Every view honours `show_subtasks`
    /// except Mind Map, which always keeps the hierarchy that it draws.
    pub fn visible_tasks_for_view(&self, kind: ViewKind, show_subtasks: bool) -> Vec<&Task> {
        self.collect_visible(kind.includes_subtasks(show_subtasks))
    }

    fn collect_visible(&self, include_subtasks: bool) -> Vec<&Task> {
        let today = self.today();
        let mut tasks: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|task| self.filter.matches(task, today))
            .filter(|task| {
                self.status_filter
                    .as_ref()
                    .is_none_or(|status| task.status == *status)
            })
            .filter(|task| self.list_filter.matches(task))
            .filter(|task| match self.tag_filter.as_deref() {
                Some(tag) => task
                    .tags
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(tag)),
                None => true,
            })
            .filter(|task| match self.task_type_filter.as_deref() {
                Some(task_type) => task.task_type.eq_ignore_ascii_case(task_type),
                None => true,
            })
            .filter(|task| task.matches_query(&self.query))
            .filter(|task| !task.archived)
            .filter(|task| include_subtasks || task.parent.is_none())
            .filter(|task| self.show_closed || !task.is_done())
            .filter(|task| match self.assignee_filter.as_deref() {
                Some(person) => task
                    .assignees
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(person)),
                None => true,
            })
            .filter(|task| {
                self.priority_filter
                    .is_none_or(|priority| task.priority == priority)
            })
            .filter(|task| self.due_filter.is_none_or(|due| due.matches(task, today)))
            .collect();
        match &self.config.sort {
            Some(sort) => tasks.sort_by(|a, b| compare_by_column(a, b, sort, &self.config)),
            None => tasks.sort_by(|a, b| compare_tasks(a, b)),
        }
        tasks
    }

    /// Direct children of a task, in normal task order.
    pub fn subtasks(&self, parent: &str) -> Vec<&Task> {
        self.tasks
            .iter()
            .filter(|task| task.parent.as_deref() == Some(parent))
            .collect()
    }

    /// Direct subtask completion for a task, ignoring archived children.
    pub fn subtask_rollup(&self, key: &str) -> SubtaskRollup {
        direct_subtask_rollup(&self.tasks, key)
    }

    /// Subtask completion across every non-archived descendant.
    pub fn nested_subtask_rollup(&self, key: &str) -> SubtaskRollup {
        nested_subtask_rollup(&self.tasks, key)
    }

    /// Root-first parent chain for the task panel breadcrumb.
    pub fn parent_breadcrumb(&self, key: &str) -> ParentBreadcrumb {
        parent_breadcrumb(&self.tasks, key)
    }

    /// Searches tasks, Docs, Lists, Spaces, Goals, Whiteboards, People, saved
    /// views, and the Dashboard page in the loaded workspace.
    pub fn search(&self, query: &str, limit: usize) -> crate::search::SearchResults {
        self.search_filtered(query, &crate::search::SearchFilters::default(), limit)
    }

    /// Workspace search restricted to tasks that match the given filters.
    pub fn search_filtered(
        &self,
        query: &str,
        filters: &crate::search::SearchFilters,
        limit: usize,
    ) -> crate::search::SearchResults {
        let mut results = crate::search::search_workspace(
            query,
            &self.tasks,
            &self.docs,
            &self.lists,
            &self.spaces,
            &self.goals,
            &self.config.whiteboards,
            filters,
            limit,
        );
        if filters.is_empty() {
            let mut extra = crate::search::search_people(query, &self.config.people, limit);
            extra.extend(crate::search::search_views(
                query,
                &self.config.views,
                limit,
            ));
            extra.extend(crate::search::search_dashboard(query, limit));
            extra.extend(crate::search::search_attachments(query, &self.tasks, limit));
            if !extra.is_empty() {
                results.hits.append(&mut extra);
                results.hits.sort_by(|left, right| {
                    right
                        .score
                        .cmp(&left.score)
                        .then_with(|| left.title.to_lowercase().cmp(&right.title.to_lowercase()))
                });
                results.hits.truncate(limit);
            }
        }
        results
    }

    /// Splits search operators out of a query and resolves `me`, person names,
    /// and list identities against the live workspace.
    pub fn parse_search_query(&self, raw: &str) -> (String, crate::search::SearchFilters) {
        let (query, mut filters) = crate::search::parse_filters(raw);
        if filters
            .assignee
            .as_deref()
            .is_some_and(|value| value.eq_ignore_ascii_case("me"))
        {
            filters.assignee = self.current_person().map(|person| person.id.clone());
        }
        if let Some(value) = filters.assignee.clone() {
            if let Some(person) = self.config.people.iter().find(|person| {
                person.id.eq_ignore_ascii_case(&value) || person.name.eq_ignore_ascii_case(&value)
            }) {
                filters.assignee = Some(person.id.clone());
            }
        }
        if let Some(value) = filters.list.clone() {
            if let Some(list) = self
                .lists
                .iter()
                .find(|list| list.eq_ignore_ascii_case(&value))
            {
                filters.list = Some(list.clone());
            }
        }
        (query, filters)
    }

    pub fn counts(&self) -> Counts {
        let tasks: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| !task.archived)
            .cloned()
            .collect();
        Counts::from_tasks(&tasks, self.today())
    }

    /// Counts restricted to the active list scope, for headers.
    pub fn scoped_counts(&self) -> Counts {
        if matches!(self.list_filter, ListFilter::Any) {
            return self.counts();
        }
        let tasks: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| !task.archived)
            .filter(|task| self.list_filter.matches(task))
            .cloned()
            .collect();
        Counts::from_tasks(&tasks, self.today())
    }

    /// Tags across the whole workspace, ordered by frequency then name.
    pub fn tag_counts(&self) -> Vec<(String, usize)> {
        let mut tags: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for task in &self.tasks {
            for tag in &task.tags {
                let entry = tags
                    .entry(tag.to_lowercase())
                    .or_insert_with(|| (tag.clone(), 0));
                entry.1 += 1;
            }
        }
        let mut tags: Vec<(String, usize)> = tags.into_values().collect();
        tags.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
        tags
    }

    /// Every distinct tag spelling and the number of tasks that use it,
    /// ordered by frequency then name.
    ///
    /// Unlike [`Engine::tag_counts`], spellings that differ only by case stay
    /// separate so the tag manager can show and merge duplicates. The count is
    /// per task, not per occurrence.
    pub fn tag_usage(&self) -> Vec<(String, usize)> {
        let mut tags: BTreeMap<(String, String), usize> = BTreeMap::new();
        for task in &self.tasks {
            let mut seen: Vec<&str> = Vec::new();
            for tag in &task.tags {
                if seen
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(tag))
                {
                    continue;
                }
                seen.push(tag);
                *tags.entry((tag.to_lowercase(), tag.clone())).or_insert(0) += 1;
            }
        }
        let mut tags: Vec<(String, usize)> = tags
            .into_iter()
            .map(|((_, spelling), count)| (spelling, count))
            .collect();
        tags.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
                .then_with(|| a.0.cmp(&b.0))
        });
        tags
    }

    /// Opens a native workspace folder, creating it (and `tasks/`) if needed.
    pub fn open_workspace(&mut self, path: PathBuf) -> Result<Outcome, EngineError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            return Err(EngineError::UnsupportedOnWeb);
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut store = FsTaskStore::open(path)?;
            let mut tasks = store.list_tasks()?;
            let mut trash = store.list_trash()?;
            let mut lists = store.list_lists()?;
            let mut folders = store.list_folders()?;
            let mut spaces = store.list_spaces()?;
            let mut archived_spaces = store.list_archived_spaces()?;
            let mut archived_lists = store.list_archived_lists()?;
            let mut archived_folders = store.list_archived_folders()?;
            let (mut config, config_error) = match store.load_config() {
                Ok(config) => (config, None),
                Err(err) => (WorkspaceConfig::default(), Some(err.to_string())),
            };
            config.normalize();
            let watch_rx = store.take_watch_events();
            let root = store.root();
            let workspace = WorkspaceInfo {
                label: store.label(),
                kind: store.kind(),
                root: root.clone(),
            };
            let git_info = root.as_deref().map(GitService::detect).unwrap_or_default();

            tasks.sort_by(compare_tasks);
            sort_trash(&mut trash);
            sort_lists(&mut lists);
            folders.sort_by_key(|name| name.to_lowercase());
            spaces.sort_by_key(|name| name.to_lowercase());
            archived_spaces.sort_by_key(|name| name.to_lowercase());
            archived_lists.sort_by_key(|name| name.to_lowercase());
            archived_folders.sort_by_key(|name| name.to_lowercase());

            self.store = Some(Box::new(store));
            self.workspace = Some(workspace);
            self.tasks = tasks;
            self.trash = trash;
            self.docs = root.as_deref().map(load_docs).unwrap_or_default();
            self.goals = root.as_deref().map(load_goals).unwrap_or_default();
            self.lists = lists;
            self.folders = folders;
            self.spaces = spaces;
            self.archived_spaces = archived_spaces;
            self.archived_lists = archived_lists;
            self.archived_folders = archived_folders;
            self.config = config;
            self.config_error = config_error;
            self.apply_status_catalog();
            self.filter = Filter::All;
            self.status_filter = None;
            self.list_filter = ListFilter::Any;
            self.tag_filter = None;
            self.task_type_filter = None;
            self.query.clear();
            self.git.reset(git_info);
            self.watch_rx = watch_rx;
            self.watch_pending = None;
            self.audit_errors = 0;
            self.audit_last_error = None;
            self.undo_tasks.clear();
            self.redo_tasks.clear();
            self.last_created_key = None;
            self.last_created_trash = None;
            self.selected_key = self.first_open_task_key();
            Ok(Outcome::notice("Workspace opened"))
        }
    }

    /// Non-blocking background pump: Git results and external file edits.
    /// Call once per UI frame.
    pub fn poll(&mut self) {
        self.git.poll();

        let mut changed = false;
        if let Some(rx) = &self.watch_rx {
            while rx.try_recv().is_ok() {
                changed = true;
            }
        }
        if changed {
            self.watch_pending = Some(Instant::now());
        }
        if let Some(since) = self.watch_pending {
            if since.elapsed() >= WATCH_DEBOUNCE {
                self.watch_pending = None;
                let _ = self.reload_from_store(false);
            }
        }
    }

    /// Runs one command. Mutating commands that actually change task or
    /// workspace state are appended to the local audit log *after* they
    /// succeed. Audit I/O never turns a successful command into an error.
    pub fn execute(&mut self, command: Command) -> Result<Outcome, EngineError> {
        let pending = self.prepare_audit(&command);
        match self.dispatch(command) {
            Ok(outcome) => {
                if let Some(pending) = pending {
                    self.commit_audit(pending, &outcome);
                }
                Ok(outcome)
            }
            Err(err) => Err(err),
        }
    }

    fn dispatch(&mut self, command: Command) -> Result<Outcome, EngineError> {
        match command {
            Command::CreateTask { title, list } => self.create_task(title, list),
            Command::SaveTaskAsTemplate { key, name } => self.save_task_as_template(&key, name),
            Command::DeleteTaskTemplate { id } => self.delete_task_template(&id),
            Command::SaveChecklistTemplate {
                key,
                checklist_id,
                name,
            } => self.save_checklist_template(&key, &checklist_id, name),
            Command::DeleteChecklistTemplate { id } => self.delete_checklist_template(&id),
            Command::AddChecklistFromTemplate { key, template } => {
                self.add_checklist_from_template(&key, &template)
            }
            Command::CreateTaskFromTemplate {
                template,
                list,
                title,
            } => self.create_task_from_template(&template, list, title),
            Command::SaveListAsTemplate {
                list,
                name,
                description,
                shift_dates,
            } => self.save_list_as_template(&list, name, description, shift_dates),
            Command::DeleteListTemplate { id } => self.delete_list_template(&id),
            Command::CreateListFromTemplate {
                template,
                space,
                folder,
                name,
                shift_dates,
            } => self.create_list_from_template(&template, space, folder, name, shift_dates),
            Command::SaveFolderAsTemplate {
                folder,
                name,
                description,
                shift_dates,
            } => self.save_folder_as_template(&folder, name, description, shift_dates),
            Command::DeleteFolderTemplate { id } => self.delete_folder_template(&id),
            Command::CreateFolderFromTemplate {
                template,
                space,
                name,
                shift_dates,
            } => self.create_folder_from_template(&template, space, name, shift_dates),
            Command::SaveSpaceAsTemplate {
                space,
                name,
                description,
                shift_dates,
            } => self.save_space_as_template(&space, name, description, shift_dates),
            Command::DeleteSpaceTemplate { id } => self.delete_space_template(&id),
            Command::CreateSpaceFromTemplate {
                template,
                name,
                shift_dates,
            } => self.create_space_from_template(&template, name, shift_dates),
            Command::CreateDoc {
                title,
                parent,
                location,
            } => self.create_doc(title, parent, location),
            Command::UpdateDoc { id, patch } => self.update_doc(&id, patch),
            Command::DeleteDoc { id } => self.delete_doc(&id),
            Command::SetDocArchived { doc_id, archived } => {
                self.set_doc_archived(&doc_id, archived)
            }
            Command::DuplicateDoc { doc_id, parent } => self.duplicate_doc(&doc_id, parent),
            Command::ListDocVersions { doc_id } => self.list_doc_versions(&doc_id),
            Command::RestoreDocVersion { doc_id, version_id } => {
                self.restore_doc_version(&doc_id, &version_id)
            }
            Command::ClearDocHistory { doc_id } => self.clear_doc_history(&doc_id),
            Command::ExportDoc {
                doc_id,
                destination,
                format,
            } => self.export_doc(&doc_id, destination, format),
            Command::SaveDocAsTemplate { doc_id, name } => self.save_doc_as_template(&doc_id, name),
            Command::DeleteDocTemplate { id } => self.delete_doc_template(&id),
            Command::CreateDocFromTemplate {
                template_id,
                parent,
            } => self.create_doc_from_template(&template_id, parent),
            Command::AddDocComment { doc_id, body } => self.add_doc_comment(&doc_id, &body),
            Command::UpdateDocComment {
                doc_id,
                comment_id,
                body,
            } => self.update_doc_comment(&doc_id, &comment_id, &body),
            Command::DeleteDocComment { doc_id, comment_id } => {
                self.delete_doc_comment(&doc_id, &comment_id)
            }
            Command::CreateGoal { name } => self.create_goal(name),
            Command::UpdateGoal { id, patch } => self.update_goal(&id, patch),
            Command::DeleteGoal { id } => self.delete_goal(&id),
            Command::AddGoalTarget { goal, name, target } => {
                self.add_goal_target(&goal, name, target)
            }
            Command::SetGoalTarget {
                goal,
                target,
                current,
            } => self.set_goal_target(&goal, &target, current),
            Command::SetGoalTargets { goal, targets } => self.set_goal_targets(&goal, targets),
            Command::AddGoalUpdate { goal, text } => self.add_goal_update(&goal, text),
            Command::DeleteGoalUpdate { goal, update } => self.delete_goal_update(&goal, &update),
            Command::ToggleFavoriteList { list } => self.toggle_favorite_list(&list),
            Command::CreateSubtask { parent, title } => self.create_subtask(&parent, title),
            Command::SetDependencies { key, waiting_on } => self.set_dependencies(&key, waiting_on),
            Command::SetRelated { key, related } => self.set_related(&key, related),
            Command::UndoTaskEdit => self.undo_task_edit(),
            Command::RedoTaskEdit => self.redo_task_edit(),
            Command::UndoLastCreate => self.undo_last_create(),
            Command::RedoLastCreate => self.redo_last_create(),
            Command::DuplicateTask { key } => self.duplicate_task(&key),
            Command::MergeTasks {
                source,
                target,
                options,
            } => self.merge_tasks(&source, &target, options),
            Command::DuplicateTaskWithOptions { key, options } => {
                self.duplicate_task_with_options(&key, options)
            }
            Command::SetTaskArchived { key, archived } => self.set_task_archived(&key, archived),
            Command::SetTaskParent { key, parent } => self.set_task_parent(&key, parent),
            Command::AttachFile { key, path } => self.attach_file(&key, &path),
            Command::AttachBytes { key, name, bytes } => self.attach_bytes(&key, &name, &bytes),
            Command::ExportAttachments { key } => self.export_attachments(&key),
            Command::RemoveAttachment { key, attachment } => {
                self.remove_attachment(&key, &attachment)
            }
            Command::SetCover { key, cover } => self.set_cover(&key, cover),
            Command::StartTimer { key } => self.start_timer(&key),
            Command::StopTimer { key } => self.stop_timer(&key),
            Command::AddTimeEntry {
                key,
                start,
                duration,
                description,
                billable,
                tags,
            } => self.add_time_entry(&key, start, duration, description, billable, tags),
            Command::UpdateTimeEntry {
                key,
                entry,
                start,
                duration,
                description,
                billable,
                tags,
            } => self.update_time_entry(&key, &entry, start, duration, description, billable, tags),
            Command::DeleteTimeEntry { key, entry } => self.delete_time_entry(&key, &entry),
            Command::UpdateTask { key, patch } => self.update_task(&key, patch),
            Command::RenameChecklist {
                key,
                checklist_id,
                name,
            } => self.rename_checklist(&key, &checklist_id, name),
            Command::AddChecklist { key, name } => self.add_checklist(&key, name),
            Command::DeleteChecklist { key, checklist_id } => {
                self.delete_checklist(&key, &checklist_id)
            }
            Command::ReorderChecklist {
                key,
                checklist_id,
                offset,
            } => self.reorder_checklist(&key, &checklist_id, offset),
            Command::AddChecklistItem {
                key,
                checklist_id,
                text,
            } => self.add_checklist_item(&key, &checklist_id, text),
            Command::RenameChecklistItem {
                key,
                checklist_id,
                item_id,
                text,
            } => self.rename_checklist_item(&key, &checklist_id, &item_id, text),
            Command::SetChecklistItemDone {
                key,
                checklist_id,
                item_id,
                done,
            } => self.set_checklist_item_done(&key, &checklist_id, &item_id, done),
            Command::SetChecklistItemAssignee {
                key,
                checklist_id,
                item_id,
                assignee,
            } => self.set_checklist_item_assignee(&key, &checklist_id, &item_id, assignee),
            Command::SetChecklistItemDue {
                key,
                checklist_id,
                item_id,
                due,
            } => self.set_checklist_item_due(&key, &checklist_id, &item_id, due),
            Command::DeleteChecklistItem {
                key,
                checklist_id,
                item_id,
            } => self.delete_checklist_item(&key, &checklist_id, &item_id),
            Command::ReorderChecklistItem {
                key,
                checklist_id,
                item_id,
                offset,
            } => self.reorder_checklist_item(&key, &checklist_id, &item_id, offset),
            Command::ConvertChecklistItemToSubtask {
                key,
                checklist_id,
                item_id,
            } => self.convert_checklist_item_to_subtask(&key, &checklist_id, &item_id),
            Command::ConvertSubtaskToChecklistItem {
                parent,
                child,
                checklist_id,
            } => self.convert_subtask_to_checklist_item(&parent, &child, checklist_id),
            Command::ToggleStatus { key } => self.toggle_status(&key),
            Command::AdvanceTaskStatus { key } => self.advance_task_status(&key),
            Command::SetTasksStatus { keys, status, kind } => {
                self.set_tasks_status(keys, status, kind)
            }
            Command::DeleteTask { key } => self.delete_task(&key),
            Command::ListTrash => self.list_trash(),
            Command::RestoreTask { trash_id } => self.restore_task(&trash_id),
            Command::UndoLastDelete => self.undo_last_delete(),
            Command::PurgeTask { trash_id } => self.purge_task(&trash_id),
            Command::EmptyTrash => self.empty_trash(),
            Command::CleanupUnusedAssets => self.cleanup_unused_assets(),
            Command::MoveTaskToList { key, list } => self.move_task_to_list(&key, list),
            Command::CreateList {
                space,
                folder,
                name,
            } => self.create_list(space, folder, name),
            Command::RenameList { from, to } => self.rename_list(from, to),
            Command::MoveList {
                from,
                space,
                folder,
            } => self.move_list(from, space, folder),
            Command::DeleteList { name } => self.delete_list(name),
            Command::SetListMeta { list, meta } => self.set_list_meta(&list, meta),
            Command::CreateFolder { space, name } => self.create_folder(space, name),
            Command::CreateSubfolder { folder, name } => self.create_subfolder(folder, name),
            Command::RenameFolder { from, to } => self.rename_folder(from, to),
            Command::MoveFolder { from, space } => self.move_folder(from, space),
            Command::MoveSubfolder { from, folder } => self.move_subfolder(from, folder),
            Command::DeleteFolder { name } => self.delete_folder(name),
            Command::ArchiveFolder { folder } => self.archive_folder(folder),
            Command::DuplicateFolder { folder } => self.duplicate_folder(folder),
            Command::RestoreFolder { folder } => self.restore_folder(folder),
            Command::CreateSpace { name } => self.create_space(name),
            Command::SetSpaceMeta {
                space,
                description,
                color,
                icon,
                id_prefix,
                default_view,
                view_order,
                required_views,
                default_task_type,
                required_fields,
                field_order,
                hidden_fields,
            } => self.set_space_meta(
                &space,
                description,
                color,
                icon,
                id_prefix,
                default_view,
                view_order,
                required_views,
                default_task_type,
                required_fields,
                field_order,
                hidden_fields,
            ),
            Command::RenameSpace { from, to } => self.rename_space(from, to),
            Command::DeleteSpace { name } => self.delete_space(name),
            Command::ArchiveSpace { name } => self.archive_space(name),
            Command::SetSpacePrivate { space, private } => self.set_space_private(&space, private),
            Command::RestoreSpace { name } => self.restore_space(name),
            Command::DuplicateSpace { space } => self.duplicate_space(space),
            Command::ExportSpace {
                space,
                destination,
                format,
            } => self.export_space(space, destination, format),
            Command::ArchiveList { name } => self.archive_list(name),
            Command::DuplicateList { name } => self.duplicate_list(name),
            Command::RestoreList { name } => self.restore_list(name),
            Command::SetListPrivate { list, private } => self.set_list_private(&list, private),
            Command::SetFolderMeta {
                folder,
                description,
                color,
                icon,
                default_view,
                view_order,
                required_views,
                default_task_type,
                required_fields,
                field_order,
                hidden_fields,
            } => self.set_folder_meta(
                &folder,
                description,
                color,
                icon,
                default_view,
                view_order,
                required_views,
                default_task_type,
                required_fields,
                field_order,
                hidden_fields,
            ),
            Command::SetFolderPrivate { folder, private } => {
                self.set_folder_private(&folder, private)
            }
            Command::SelectTask { key } => self.select_task(key),
            Command::SetFilter { filter } => {
                self.filter = filter;
                Ok(Outcome::none())
            }
            Command::SetStatusFilter { status } => {
                self.status_filter = status;
                Ok(Outcome::none())
            }
            Command::SetListFilter { list } => {
                self.list_filter = list;
                Ok(Outcome::none())
            }
            Command::SetQuery { query } => {
                self.query = query;
                Ok(Outcome::none())
            }
            Command::SetTagFilter { tag } => {
                self.tag_filter = tag;
                Ok(Outcome::none())
            }
            Command::SetAssigneeFilter { assignee } => {
                self.assignee_filter = assignee;
                Ok(Outcome::none())
            }
            Command::SetPriorityFilter { priority } => {
                self.priority_filter = priority;
                Ok(Outcome::none())
            }
            Command::SetDueFilter { due } => {
                self.due_filter = due;
                Ok(Outcome::none())
            }
            Command::SetTaskTypeFilter { task_type } => {
                self.task_type_filter = task_type;
                Ok(Outcome::none())
            }
            Command::SetShowClosed { show } => {
                self.show_closed = show;
                Ok(Outcome::none())
            }
            Command::SaveFilter { name } => self.save_filter(name),
            Command::ApplySavedFilter { id } => self.apply_saved_filter(&id),
            Command::RenameSavedFilter { id, name } => self.rename_saved_filter(&id, name),
            Command::DeleteSavedFilter { id } => self.delete_saved_filter(&id),
            Command::SetColumns { columns } => self.set_columns(columns),
            Command::SetTitleWidth { width } => self.set_title_width(width),
            Command::AddView {
                kind,
                pinned,
                private,
            } => self.add_view(kind, pinned, private),
            Command::RenameView { id, name } => self.rename_view(&id, name),
            Command::DeleteView { id } => self.delete_view(&id),
            Command::DuplicateView { id } => self.duplicate_view(&id),
            Command::MoveView { id, offset } => self.move_view(&id, offset),
            Command::MoveViewBefore { id, before } => self.move_view_before(&id, &before),
            Command::MoveViewAfter { id, after } => self.move_view_after(&id, &after),
            Command::SetViewPinned { id, pinned } => self.set_view_pinned(&id, pinned),
            Command::SetViewProtected { id, protected } => self.set_view_protected(&id, protected),
            Command::SetViewPrivate { id, private } => self.set_view_private(&id, private),
            Command::SaveViewSettings { id, settings } => self.save_view_settings(&id, settings),
            Command::AddStatus {
                space,
                name,
                color,
                kind,
            } => self.add_status(space, None, None, name, color, kind),
            Command::UpdateStatus {
                space,
                id,
                name,
                color,
                kind,
            } => self.update_status(space, None, None, &id, name, color, kind),
            Command::DeleteStatus { space, id } => self.delete_status(space, None, None, &id),
            Command::ReorderStatus { space, id, offset } => {
                self.reorder_status(space, None, None, &id, offset)
            }
            Command::SetDefaultStatus { space, id } => {
                self.set_default_status(space, None, None, &id)
            }
            Command::ResetStatuses { space } => self.reset_statuses(&space),
            Command::AddListStatus {
                list,
                name,
                color,
                kind,
            } => self.add_status(None, None, Some(list), name, color, kind),
            Command::UpdateListStatus {
                list,
                id,
                name,
                color,
                kind,
            } => self.update_status(None, None, Some(list), &id, name, color, kind),
            Command::DeleteListStatus { list, id } => {
                self.delete_status(None, None, Some(list), &id)
            }
            Command::ReorderListStatus { list, id, offset } => {
                self.reorder_status(None, None, Some(list), &id, offset)
            }
            Command::SetDefaultListStatus { list, id } => {
                self.set_default_status(None, None, Some(list), &id)
            }
            Command::ResetListStatuses { list } => self.reset_list_statuses(&list),
            Command::AddFolderStatus {
                folder,
                name,
                color,
                kind,
            } => self.add_status(None, Some(folder), None, name, color, kind),
            Command::UpdateFolderStatus {
                folder,
                id,
                name,
                color,
                kind,
            } => self.update_status(None, Some(folder), None, &id, name, color, kind),
            Command::DeleteFolderStatus { folder, id } => {
                self.delete_status(None, Some(folder), None, &id)
            }
            Command::ReorderFolderStatus { folder, id, offset } => {
                self.reorder_status(None, Some(folder), None, &id, offset)
            }
            Command::SetDefaultFolderStatus { folder, id } => {
                self.set_default_status(None, Some(folder), None, &id)
            }
            Command::ResetFolderStatuses { folder } => self.reset_folder_statuses(&folder),
            Command::SaveStatusTemplate { name, statuses } => {
                self.save_status_template(name, statuses)
            }
            Command::DeleteStatusTemplate { id } => self.delete_status_template(&id),
            Command::ApplyStatusTemplate {
                id,
                space,
                folder,
                list,
            } => self.apply_status_template(&id, space, folder, list),
            Command::AddTaskType {
                name,
                color,
                icon,
                space,
                folder,
                list,
            } => self.add_task_type(name, color, icon, space, folder, list),
            Command::UpdateTaskType {
                id,
                name,
                color,
                icon,
            } => self.update_task_type(&id, name, color, icon),
            Command::DeleteTaskType { id } => self.delete_task_type(&id),
            Command::ReorderTaskType { id, offset } => self.reorder_task_type(&id, offset),
            Command::RenameTag { from, to } => self.rename_tag(&from, &to),
            Command::DeleteTag { tag } => self.delete_tag(&tag),
            Command::MergeTags { from, into } => self.merge_tags(&from, &into),
            Command::AddPerson {
                name,
                email,
                title,
                color,
            } => self.add_person(name, email, title, color),
            Command::UpdatePerson {
                id,
                name,
                email,
                title,
                color,
            } => self.update_person(&id, name, email, title, color),
            Command::SetPersonActive { id, active } => self.set_person_active(&id, active),
            Command::SetPersonKind { id, kind } => self.set_person_kind(&id, kind),
            Command::DeletePerson { id } => self.delete_person(&id),
            Command::CreateWhiteboard { name } => self.create_whiteboard(name),
            Command::UpdateWhiteboard { board } => self.update_whiteboard(board),
            Command::DeleteWhiteboard { id } => self.delete_whiteboard(&id),
            Command::AddAutomation {
                name,
                trigger,
                action,
            } => self.add_automation(name, trigger, action),
            Command::UpdateAutomation { automation } => self.update_automation(automation),
            Command::SetAutomationEnabled { id, enabled } => {
                self.set_automation_enabled(&id, enabled)
            }
            Command::DeleteAutomation { id } => self.delete_automation(&id),
            Command::ClearAutomationRuns { id } => self.clear_automation_runs(&id),
            Command::AddField { field } => self.add_field(field),
            Command::UpdateField { id, field } => self.update_field(&id, field),
            Command::DeleteField { id } => self.delete_field(&id),
            Command::SetTaskField { key, field, value } => self.set_task_field(&key, &field, value),
            Command::AddComment { key, body } => self.add_comment(&key, &body),
            Command::AddReply { key, parent, body } => self.add_reply(&key, &parent, &body),
            Command::EditComment { key, comment, body } => self.edit_comment(&key, &comment, &body),
            Command::ToggleCommentReaction {
                key,
                comment,
                emoji,
            } => self.toggle_comment_reaction(&key, &comment, &emoji),
            Command::AssignComment {
                key,
                comment,
                assignee,
            } => self.assign_comment(&key, &comment, assignee),
            Command::ResolveComment {
                key,
                comment,
                resolved,
            } => self.resolve_comment(&key, &comment, resolved),
            Command::DeleteComment { key, comment } => self.delete_comment(&key, &comment),
            Command::SetSort {
                column,
                descending,
                then_by,
            } => self.set_sort(column, descending, then_by),
            Command::AddSort { column, descending } => self.add_sort(column, descending),
            Command::SetTaskOrder { keys } => self.set_task_order(keys),
            Command::OpenWorkspace { path } => self.open_workspace(path),
            Command::CreateBackup => self.create_backup(),
            Command::ExportTasks {
                destination,
                format,
            } => self.export_tasks(destination, format),
            Command::ExportList {
                list,
                destination,
                format,
            } => self.export_list(list, destination, format),
            Command::ExportFolder {
                folder,
                destination,
                format,
            } => self.export_folder(folder, destination, format),
            Command::ClearAuditLog => self.clear_audit_log(),
            Command::Refresh => self.refresh(),
            Command::GitSync => self.git_sync(),
            Command::ToggleTheme => {
                self.theme = self.theme.toggled();
                Ok(Outcome::none())
            }
            Command::SetTheme { theme } => {
                self.theme = theme;
                Ok(Outcome::none())
            }
        }
    }

    fn require_store(&self) -> Result<&dyn TaskStore, EngineError> {
        self.store.as_deref().ok_or(EngineError::NoWorkspace)
    }

    /// Absolute path of the local audit file, or `None` for memory-only
    /// workspaces and the browser build.
    pub fn audit_path(&self) -> Option<PathBuf> {
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.workspace
                .as_ref()
                .and_then(|workspace| workspace.root.as_deref())
                .map(|root| root.join("tasks").join(audit::AUDIT_FILE))
        }
    }

    /// Newest-first audit entries, with malformed lines skipped. `limit` caps
    /// the returned entries after filtering; zero returns none. I/O failures
    /// yield an empty list and are reported by [`Engine::audit_status`].
    pub fn audit_entries(&self, limit: usize, filter: Option<&AuditFilter>) -> Vec<AuditEntry> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (limit, filter);
            Vec::new()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(path) = self.audit_path() else {
                return Vec::new();
            };
            match audit::read_entries(&path, limit, filter) {
                Ok((entries, _)) => entries,
                Err(_) => Vec::new(),
            }
        }
    }

    /// Audit file health, including write failures that were kept out of the
    /// command result and malformed lines skipped by a full scan.
    pub fn audit_status(&self) -> AuditStatus {
        audit::status(
            self.audit_path(),
            self.audit_errors,
            self.audit_last_error.clone(),
        )
    }

    /// Raw JSONL for the Export log action. A missing file exports as an empty
    /// document; there is nothing hidden to add.
    pub fn audit_export_text(&self) -> Result<String, EngineError> {
        #[cfg(target_arch = "wasm32")]
        {
            Err(EngineError::UnsupportedOnWeb)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = self.audit_path().ok_or_else(|| {
                EngineError::Store(StoreError::Unsupported(
                    "The audit log needs a local workspace folder".to_owned(),
                ))
            })?;
            audit::export_text(&path)
                .map_err(|err| EngineError::Store(StoreError::io(path.display().to_string(), err)))
        }
    }

    fn clear_audit_log(&mut self) -> Result<Outcome, EngineError> {
        #[cfg(target_arch = "wasm32")]
        {
            Err(EngineError::UnsupportedOnWeb)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.require_store()?;
            let path = self.audit_path().ok_or_else(|| {
                EngineError::Store(StoreError::Unsupported(
                    "The audit log needs a local workspace folder".to_owned(),
                ))
            })?;
            audit::clear(&path).map_err(|err| {
                EngineError::Store(StoreError::io(path.display().to_string(), err))
            })?;
            self.audit_errors = 0;
            self.audit_last_error = None;
            // Deliberately no final entry: clearing means an empty log.
            Ok(Outcome::notice("Audit log cleared"))
        }
    }

    /// Describes a mutating command and snapshots the state needed to drop
    /// no-op updates. Read-only and transient UI commands return `None`.
    fn prepare_audit(&self, command: &Command) -> Option<PendingAudit> {
        let actor = self
            .current_person()
            .map(|person| person.name.trim())
            .filter(|name| !name.is_empty())
            .unwrap_or("Local user")
            .to_owned();
        let make = |command: &'static str,
                    summary: String,
                    task_key: Option<TaskKey>,
                    snapshot: AuditSnapshot| PendingAudit {
            command,
            summary,
            task_key,
            actor: actor.clone(),
            snapshot,
            use_outcome_task: false,
        };
        let title = |key: &str| {
            self.task(key)
                .map(|task| task.title.clone())
                .unwrap_or_else(|| key.to_owned())
        };
        let list_label = |list: Option<&str>| list.map(list_name).unwrap_or("Inbox").to_owned();
        let checklist_name = |key: &str, checklist_id: &str| {
            self.task(key)
                .and_then(|task| {
                    task.checklists
                        .iter()
                        .find(|checklist| checklist.id == checklist_id)
                })
                .map(|checklist| checklist.name.clone())
                .unwrap_or_else(|| checklist_id.to_owned())
        };
        let checklist_item_text = |key: &str, checklist_id: &str, item_id: &str| {
            self.task(key)
                .and_then(|task| {
                    task.checklists
                        .iter()
                        .find(|checklist| checklist.id == checklist_id)
                })
                .and_then(|checklist| checklist.items.iter().find(|item| item.id == item_id))
                .map(|item| item.text.clone())
                .unwrap_or_else(|| item_id.to_owned())
        };

        match command {
            Command::CreateTask { title, list } => {
                let summary = if list.is_some() {
                    format!(
                        "Created task \"{}\" in {}",
                        title.trim(),
                        list_label(list.as_deref())
                    )
                } else {
                    format!("Created task \"{}\"", title.trim())
                };
                Some(PendingAudit {
                    use_outcome_task: true,
                    ..make("CreateTask", summary, None, AuditSnapshot::Always)
                })
            }
            Command::SaveTaskAsTemplate { key, name } => {
                let title = title(key);
                let name = name.trim();
                let name = if name.is_empty() {
                    title.clone()
                } else {
                    name.to_owned()
                };
                Some(make(
                    "SaveTaskAsTemplate",
                    format!("Saved \"{title}\" as template \"{name}\""),
                    Some(key.clone()),
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::DeleteTaskTemplate { id } => {
                let name = self
                    .config
                    .task_templates
                    .iter()
                    .find(|template| template.id == *id)
                    .map(|template| template.name.clone())
                    .unwrap_or_else(|| id.clone());
                Some(make(
                    "DeleteTaskTemplate",
                    format!("Deleted template \"{name}\""),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::SaveChecklistTemplate {
                key,
                checklist_id,
                name,
            } => {
                let checklist_name = checklist_name(key, checklist_id);
                let name = name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&checklist_name)
                    .to_owned();
                Some(make(
                    "SaveChecklistTemplate",
                    format!("Saved checklist \"{name}\" as a template"),
                    Some(key.clone()),
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::DeleteChecklistTemplate { id } => {
                let name = self
                    .config
                    .checklist_templates
                    .iter()
                    .find(|template| template.id == *id)
                    .map(|template| template.name.clone())
                    .unwrap_or_else(|| id.clone());
                Some(make(
                    "DeleteChecklistTemplate",
                    format!("Deleted checklist template \"{name}\""),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::AddChecklistFromTemplate { key, template } => {
                let name = self
                    .config
                    .checklist_templates
                    .iter()
                    .find(|candidate| candidate.id == *template)
                    .map(|candidate| candidate.name.clone())
                    .unwrap_or_else(|| template.clone());
                Some(make(
                    "AddChecklistFromTemplate",
                    format!("Added checklist \"{name}\" to \"{}\"", title(key)),
                    Some(key.clone()),
                    AuditSnapshot::task(self.task(key).cloned()),
                ))
            }
            Command::CreateTaskFromTemplate {
                template,
                list,
                title,
            } => {
                let name = self
                    .config
                    .task_templates
                    .iter()
                    .find(|candidate| candidate.id == *template)
                    .map(|candidate| candidate.name.clone())
                    .unwrap_or_else(|| template.clone());
                let summary = match title {
                    Some(title) => {
                        format!("Created task \"{}\" from template \"{name}\"", title.trim())
                    }
                    None => format!(
                        "Created a task from template \"{name}\" in {}",
                        list_label(list.as_deref())
                    ),
                };
                Some(PendingAudit {
                    use_outcome_task: true,
                    ..make(
                        "CreateTaskFromTemplate",
                        summary,
                        None,
                        AuditSnapshot::Always,
                    )
                })
            }
            Command::SaveListAsTemplate { list, name, .. } => {
                let name = if name.trim().is_empty() {
                    list_name(list).to_owned()
                } else {
                    name.trim().to_owned()
                };
                Some(make(
                    "SaveListAsTemplate",
                    format!("Saved list \"{}\" as template \"{name}\"", list_name(list)),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::DeleteListTemplate { id } => {
                let name = self
                    .config
                    .list_templates
                    .iter()
                    .find(|template| template.id == *id)
                    .map(|template| template.name.clone())
                    .unwrap_or_else(|| id.clone());
                Some(make(
                    "DeleteListTemplate",
                    format!("Deleted list template \"{name}\""),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::CreateListFromTemplate {
                template,
                space,
                name,
                ..
            } => {
                let template_name = self
                    .config
                    .list_templates
                    .iter()
                    .find(|candidate| candidate.id == *template)
                    .map(|candidate| candidate.name.clone())
                    .unwrap_or_else(|| template.clone());
                let list_name = name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| template_name.clone());
                Some(make(
                    "CreateListFromTemplate",
                    format!(
                        "Created list \"{list_name}\" in {space} from template \"{template_name}\""
                    ),
                    None,
                    AuditSnapshot::Always,
                ))
            }
            Command::SaveFolderAsTemplate { folder, name, .. } => {
                let name = if name.trim().is_empty() {
                    list_name(folder).to_owned()
                } else {
                    name.trim().to_owned()
                };
                Some(make(
                    "SaveFolderAsTemplate",
                    format!(
                        "Saved folder \"{}\" as template \"{name}\"",
                        list_name(folder)
                    ),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::DeleteFolderTemplate { id } => {
                let name = self
                    .config
                    .folder_templates
                    .iter()
                    .find(|template| template.id == *id)
                    .map(|template| template.name.clone())
                    .unwrap_or_else(|| id.clone());
                Some(make(
                    "DeleteFolderTemplate",
                    format!("Deleted folder template \"{name}\""),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::CreateFolderFromTemplate {
                template,
                space,
                name,
                ..
            } => {
                let template_name = self
                    .config
                    .folder_templates
                    .iter()
                    .find(|candidate| candidate.id == *template)
                    .map(|candidate| candidate.name.clone())
                    .unwrap_or_else(|| template.clone());
                let folder_name = name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| template_name.clone());
                Some(make(
                    "CreateFolderFromTemplate",
                    format!(
                        "Created folder \"{folder_name}\" in {space} from template \"{template_name}\""
                    ),
                    None,
                    AuditSnapshot::Always,
                ))
            }
            Command::SaveSpaceAsTemplate { space, name, .. } => {
                let name = if name.trim().is_empty() {
                    space.trim().to_owned()
                } else {
                    name.trim().to_owned()
                };
                Some(make(
                    "SaveSpaceAsTemplate",
                    format!("Saved space \"{}\" as template \"{name}\"", space.trim()),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::DeleteSpaceTemplate { id } => {
                let name = self
                    .config
                    .space_templates
                    .iter()
                    .find(|template| template.id == *id)
                    .map(|template| template.name.clone())
                    .unwrap_or_else(|| id.clone());
                Some(make(
                    "DeleteSpaceTemplate",
                    format!("Deleted space template \"{name}\""),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::CreateSpaceFromTemplate { template, name, .. } => {
                let template_name = self
                    .config
                    .space_templates
                    .iter()
                    .find(|candidate| candidate.id == *template)
                    .map(|candidate| candidate.name.clone())
                    .unwrap_or_else(|| template.clone());
                let space_name = name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| template_name.clone());
                Some(make(
                    "CreateSpaceFromTemplate",
                    format!("Created space \"{space_name}\" from template \"{template_name}\""),
                    None,
                    AuditSnapshot::Always,
                ))
            }
            Command::CreateSubtask { parent, title } => Some(PendingAudit {
                use_outcome_task: true,
                ..make(
                    "CreateSubtask",
                    format!(
                        "Created subtask \"{}\" under \"{}\"",
                        title.trim(),
                        self.task(parent)
                            .map(|task| task.title.clone())
                            .unwrap_or_else(|| parent.clone())
                    ),
                    None,
                    AuditSnapshot::Always,
                )
            }),
            Command::SetDependencies { key, waiting_on } => Some(make(
                "SetDependencies",
                format!(
                    "Updated {} dependencies of \"{}\"",
                    waiting_on.len(),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::SetRelated { key, related } => Some(make(
                "SetRelated",
                format!(
                    "Updated {} related links of \"{}\"",
                    related.len(),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::UndoTaskEdit => Some(make(
                "UndoTaskEdit",
                "Undid the last task edit".to_owned(),
                None,
                AuditSnapshot::Always,
            )),
            Command::RedoTaskEdit => Some(make(
                "RedoTaskEdit",
                "Redid the last task edit".to_owned(),
                None,
                AuditSnapshot::Always,
            )),
            Command::UndoLastCreate => Some(make(
                "UndoLastCreate",
                "Undid the last task creation".to_owned(),
                None,
                AuditSnapshot::Always,
            )),
            Command::RedoLastCreate => Some(make(
                "RedoLastCreate",
                "Redid the last task creation".to_owned(),
                None,
                AuditSnapshot::Always,
            )),
            Command::DuplicateTask { key } => Some(PendingAudit {
                use_outcome_task: true,
                ..make(
                    "DuplicateTask",
                    format!("Duplicated \"{}\"", title(key)),
                    None,
                    AuditSnapshot::Always,
                )
            }),
            Command::DuplicateTaskWithOptions { key, options } => Some(PendingAudit {
                use_outcome_task: true,
                ..make(
                    "DuplicateTaskWithOptions",
                    match &options.destination_list {
                        Some(list) => format!("Duplicated \"{}\" into {list}", title(key)),
                        None => format!("Duplicated \"{}\"", title(key)),
                    },
                    None,
                    AuditSnapshot::Always,
                )
            }),
            Command::MergeTasks { source, target, .. } => Some(make(
                "MergeTasks",
                format!("Merged \"{}\" into \"{}\"", title(source), title(target)),
                Some(target.clone()),
                AuditSnapshot::Always,
            )),
            Command::SetTaskArchived { key, archived } => Some(make(
                "SetTaskArchived",
                if *archived {
                    format!("Archived \"{}\"", title(key))
                } else {
                    format!("Restored \"{}\" from the archive", title(key))
                },
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::SetTaskParent { key, parent } => Some(make(
                "SetTaskParent",
                match parent {
                    Some(parent) => {
                        format!("Nested \"{}\" under \"{}\"", title(key), title(parent))
                    }
                    None => format!("Made \"{}\" top-level", title(key)),
                },
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::AttachFile { key, path } => {
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("a file");
                Some(make(
                    "AttachFile",
                    format!("Attached \"{name}\" to \"{}\"", title(key)),
                    Some(key.clone()),
                    AuditSnapshot::task(self.task(key).cloned()),
                ))
            }
            Command::AttachBytes { key, name, .. } => Some(make(
                "AttachBytes",
                format!(
                    "Attached pasted image \"{}\" to \"{}\"",
                    name.trim(),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::ExportAttachments { key } => Some(make(
                "ExportAttachments",
                format!("Exported attachments of \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::Always,
            )),
            Command::RemoveAttachment { key, .. } => Some(make(
                "RemoveAttachment",
                format!("Removed an attachment from \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::SetCover { key, cover } => Some(make(
                "SetCover",
                if cover.is_some() {
                    format!("Updated the cover for \"{}\"", title(key))
                } else {
                    format!("Removed the cover from \"{}\"", title(key))
                },
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::StartTimer { key } => Some(make(
                "StartTimer",
                format!("Started a timer on \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::StopTimer { key } => Some(make(
                "StopTimer",
                format!("Stopped the timer on \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::AddTimeEntry { key, .. } => Some(make(
                "AddTimeEntry",
                format!("Added tracked time to \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::UpdateTimeEntry { key, .. } => Some(make(
                "UpdateTimeEntry",
                format!("Updated a time entry on \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::DeleteTimeEntry { key, .. } => Some(make(
                "DeleteTimeEntry",
                format!("Deleted a time entry on \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::UpdateTask { key, patch } => Some(make(
                "UpdateTask",
                self.update_audit_summary(key, patch),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::RenameChecklist {
                key,
                checklist_id,
                name,
            } => Some(make(
                "RenameChecklist",
                format!(
                    "Renamed checklist \"{}\" to \"{}\" on \"{}\"",
                    checklist_name(key, checklist_id),
                    name.trim(),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::AddChecklist { key, name } => Some(make(
                "AddChecklist",
                format!("Added checklist \"{}\" to \"{}\"", name.trim(), title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::DeleteChecklist { key, checklist_id } => Some(make(
                "DeleteChecklist",
                format!(
                    "Deleted checklist \"{}\" from \"{}\"",
                    checklist_name(key, checklist_id),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::ReorderChecklist {
                key, checklist_id, ..
            } => Some(make(
                "ReorderChecklist",
                format!(
                    "Reordered checklist \"{}\" on \"{}\"",
                    checklist_name(key, checklist_id),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::AddChecklistItem {
                key,
                checklist_id,
                text,
            } => Some(make(
                "AddChecklistItem",
                format!(
                    "Added checklist item \"{}\" to \"{}\" on \"{}\"",
                    text.trim(),
                    checklist_name(key, checklist_id),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::RenameChecklistItem {
                key,
                checklist_id,
                item_id,
                text,
            } => Some(make(
                "RenameChecklistItem",
                format!(
                    "Renamed checklist item \"{}\" to \"{}\" on \"{}\"",
                    checklist_item_text(key, checklist_id, item_id),
                    text.trim(),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::SetChecklistItemDone {
                key,
                checklist_id,
                item_id,
                done,
            } => Some(make(
                "SetChecklistItemDone",
                format!(
                    "{} checklist item \"{}\" on \"{}\"",
                    if *done { "Completed" } else { "Reopened" },
                    checklist_item_text(key, checklist_id, item_id),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::SetChecklistItemAssignee {
                key,
                checklist_id,
                item_id,
                assignee,
            } => Some(make(
                "SetChecklistItemAssignee",
                match assignee {
                    Some(name) => format!(
                        "Assigned checklist item \"{}\" to {} on \"{}\"",
                        checklist_item_text(key, checklist_id, item_id),
                        name.trim(),
                        title(key)
                    ),
                    None => format!(
                        "Cleared the assignee of checklist item \"{}\" on \"{}\"",
                        checklist_item_text(key, checklist_id, item_id),
                        title(key)
                    ),
                },
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::SetChecklistItemDue {
                key,
                checklist_id,
                item_id,
                due,
            } => Some(make(
                "SetChecklistItemDue",
                match due {
                    Some(date) if !date.trim().is_empty() => format!(
                        "Set checklist item \"{}\" due on \"{}\"",
                        checklist_item_text(key, checklist_id, item_id),
                        title(key)
                    ),
                    _ => format!(
                        "Cleared the due date of checklist item \"{}\" on \"{}\"",
                        checklist_item_text(key, checklist_id, item_id),
                        title(key)
                    ),
                },
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::DeleteChecklistItem {
                key,
                checklist_id,
                item_id,
            } => Some(make(
                "DeleteChecklistItem",
                format!(
                    "Deleted checklist item \"{}\" from \"{}\"",
                    checklist_item_text(key, checklist_id, item_id),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::ReorderChecklistItem {
                key,
                checklist_id,
                item_id,
                ..
            } => Some(make(
                "ReorderChecklistItem",
                format!(
                    "Reordered checklist item \"{}\" on \"{}\"",
                    checklist_item_text(key, checklist_id, item_id),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::ConvertChecklistItemToSubtask {
                key,
                checklist_id,
                item_id,
            } => Some(PendingAudit {
                use_outcome_task: true,
                ..make(
                    "ConvertChecklistItemToSubtask",
                    format!(
                        "Converted checklist item \"{}\" to a subtask under \"{}\"",
                        checklist_item_text(key, checklist_id, item_id),
                        title(key)
                    ),
                    None,
                    AuditSnapshot::tasks(self.tasks.clone()),
                )
            }),
            Command::ConvertSubtaskToChecklistItem {
                parent,
                child,
                checklist_id,
            } => Some(make(
                "ConvertSubtaskToChecklistItem",
                format!(
                    "Moved subtask \"{}\" into {}\"{}\"",
                    title(child),
                    checklist_id
                        .as_deref()
                        .map(|id| format!("checklist \"{}\" on ", checklist_name(parent, id)))
                        .unwrap_or_else(|| "a checklist on ".to_owned()),
                    title(parent)
                ),
                Some(parent.clone()),
                AuditSnapshot::tasks(self.tasks.clone()),
            )),
            Command::ToggleStatus { key } => Some(make(
                "ToggleStatus",
                format!("Changed the status of \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::AdvanceTaskStatus { key } => Some(make(
                "AdvanceTaskStatus",
                format!("Advanced the status of \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::SetTasksStatus { keys, .. } => Some(make(
                "SetTasksStatus",
                format!("Updated the status of {} tasks", keys.len()),
                None,
                AuditSnapshot::tasks(self.tasks.clone()),
            )),
            Command::DeleteTask { key } => Some(make(
                "DeleteTask",
                format!("Moved \"{}\" to the trash", title(key)),
                Some(key.clone()),
                AuditSnapshot::Always,
            )),
            Command::RestoreTask { trash_id } => {
                let entry = self.trash.iter().find(|entry| entry.id == *trash_id);
                let title = entry
                    .map(|entry| entry.title.clone())
                    .unwrap_or_else(|| trash_id.clone());
                Some(PendingAudit {
                    use_outcome_task: true,
                    ..make(
                        "RestoreTask",
                        format!("Restored \"{title}\" from the trash"),
                        entry.map(|entry| entry.key.clone()),
                        AuditSnapshot::Always,
                    )
                })
            }
            Command::UndoLastDelete => Some(make(
                "UndoLastDelete",
                "Restored the newest trashed task".to_owned(),
                None,
                AuditSnapshot::Always,
            )),
            Command::PurgeTask { trash_id } => {
                let entry = self.trash.iter().find(|entry| entry.id == *trash_id);
                let title = entry
                    .map(|entry| entry.title.clone())
                    .unwrap_or_else(|| trash_id.clone());
                Some(make(
                    "PurgeTask",
                    format!("Permanently deleted \"{title}\" from the trash"),
                    entry.map(|entry| entry.key.clone()),
                    AuditSnapshot::trash(self.trash.clone()),
                ))
            }
            Command::EmptyTrash => Some(make(
                "EmptyTrash",
                "Emptied the trash".to_owned(),
                None,
                AuditSnapshot::trash(self.trash.clone()),
            )),
            Command::MoveTaskToList { key, list } => Some(PendingAudit {
                use_outcome_task: true,
                ..make(
                    "MoveTaskToList",
                    format!(
                        "Moved \"{}\" to {}",
                        title(key),
                        list_label(list.as_deref())
                    ),
                    Some(key.clone()),
                    AuditSnapshot::task(self.task(key).cloned()),
                )
            }),
            Command::CreateList {
                space,
                folder,
                name,
            } => {
                let identity = match folder {
                    Some(folder) => format!("{space}/{folder}/{name}"),
                    None => format!("{space}/{name}"),
                };
                Some(make(
                    "CreateList",
                    format!("Created list \"{identity}\""),
                    None,
                    AuditSnapshot::Always,
                ))
            }
            Command::RenameList { from, to } => Some(make(
                "RenameList",
                format!("Renamed list \"{from}\" to \"{to}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::MoveList { from, space, .. } => Some(make(
                "MoveList",
                format!("Moved list \"{from}\" to space \"{space}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::DeleteList { name } => Some(make(
                "DeleteList",
                format!("Deleted list \"{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::SetListMeta { list, .. } => Some(make(
                "SetListMeta",
                format!("Updated List settings for \"{list}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::CreateFolder { space, name } => Some(make(
                "CreateFolder",
                format!("Created folder \"{space}/{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::CreateSubfolder { folder, name } => Some(make(
                "CreateSubfolder",
                format!("Created subfolder \"{folder}/{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::RenameFolder { from, to } => Some(make(
                "RenameFolder",
                format!("Renamed folder \"{from}\" to \"{to}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::MoveFolder { from, space } => Some(make(
                "MoveFolder",
                format!("Moved folder \"{from}\" to space \"{space}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::MoveSubfolder { from, folder } => Some(make(
                "MoveSubfolder",
                format!("Moved subfolder \"{from}\" to \"{folder}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::DeleteFolder { name } => Some(make(
                "DeleteFolder",
                format!("Deleted folder \"{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::ArchiveFolder { folder } => Some(make(
                "ArchiveFolder",
                format!("Archived folder \"{folder}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::DuplicateFolder { folder } => Some(make(
                "DuplicateFolder",
                format!("Duplicated folder \"{folder}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::RestoreFolder { folder } => Some(make(
                "RestoreFolder",
                format!("Restored folder \"{folder}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::CreateSpace { name } => Some(make(
                "CreateSpace",
                format!("Created space \"{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::SetSpaceMeta { space, .. } => Some(make(
                "SetSpaceMeta",
                format!("Updated Space settings for \"{space}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::RenameSpace { from, to } => Some(make(
                "RenameSpace",
                format!("Renamed space \"{from}\" to \"{to}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::DeleteSpace { name } => Some(make(
                "DeleteSpace",
                format!("Deleted space \"{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::ArchiveSpace { name } => Some(make(
                "ArchiveSpace",
                format!("Archived space \"{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::SetSpacePrivate { space, private } => Some(make(
                "SetSpacePrivate",
                format!(
                    "Marked space \"{space}\" as {}",
                    if *private { "private" } else { "shared" }
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::RestoreSpace { name } => Some(make(
                "RestoreSpace",
                format!("Restored space \"{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::DuplicateSpace { space } => Some(make(
                "DuplicateSpace",
                format!("Duplicated space \"{space}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::ExportSpace { space, format, .. } => Some(make(
                "ExportSpace",
                format!("Exported space \"{space}\" as {}", format.label()),
                None,
                AuditSnapshot::Always,
            )),
            Command::ArchiveList { name } => Some(make(
                "ArchiveList",
                format!("Archived list \"{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::DuplicateList { name } => Some(make(
                "DuplicateList",
                format!("Duplicated list \"{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::RestoreList { name } => Some(make(
                "RestoreList",
                format!("Restored list \"{name}\""),
                None,
                AuditSnapshot::Always,
            )),
            Command::SetListPrivate { list, private } => Some(make(
                "SetListPrivate",
                format!(
                    "Marked list \"{list}\" as {}",
                    if *private { "private" } else { "shared" }
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetFolderMeta { folder, .. } => Some(make(
                "SetFolderMeta",
                format!("Updated Folder settings for \"{folder}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetFolderPrivate { folder, private } => Some(make(
                "SetFolderPrivate",
                format!(
                    "Marked folder \"{folder}\" as {}",
                    if *private { "private" } else { "shared" }
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::ToggleFavoriteList { list } => Some(make(
                "ToggleFavoriteList",
                format!("Updated favorite lists for \"{}\"", list_name(list)),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SaveFilter { name } => Some(make(
                "SaveFilter",
                format!("Saved filter \"{}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::RenameSavedFilter { id, name } => {
                let old = self
                    .config
                    .saved_filters
                    .iter()
                    .find(|filter| filter.id == *id)
                    .map(|filter| filter.name.clone())
                    .unwrap_or_else(|| id.clone());
                Some(make(
                    "RenameSavedFilter",
                    format!("Renamed filter \"{old}\" to \"{}\"", name.trim()),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::DeleteSavedFilter { id } => {
                let name = self
                    .config
                    .saved_filters
                    .iter()
                    .find(|filter| filter.id == *id)
                    .map(|filter| filter.name.clone())
                    .unwrap_or_else(|| id.clone());
                Some(make(
                    "DeleteSavedFilter",
                    format!("Deleted filter \"{name}\""),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::SetColumns { .. } => Some(make(
                "SetColumns",
                "Changed the visible columns".to_owned(),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetTitleWidth { width } => Some(make(
                "SetTitleWidth",
                if width.is_some() {
                    "Resized the Name column".to_owned()
                } else {
                    "Let the Name column fill the width".to_owned()
                },
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::AddView { kind, .. } => Some(make(
                "AddView",
                format!("Added a {} view", kind.label()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::RenameView { id, name } => {
                let old = self.audit_view_name(id);
                Some(make(
                    "RenameView",
                    format!("Renamed view \"{old}\" to \"{}\"", name.trim()),
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::DeleteView { id } => Some(make(
                "DeleteView",
                format!("Deleted view \"{}\"", self.audit_view_name(id)),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::DuplicateView { id } => Some(make(
                "DuplicateView",
                format!("Duplicated view \"{}\"", self.audit_view_name(id)),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::MoveView { id, offset } => Some(make(
                "MoveView",
                format!(
                    "Moved view \"{}\" {}",
                    self.audit_view_name(id),
                    if *offset < 0 { "left" } else { "right" }
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::MoveViewBefore { id, before } => Some(make(
                "MoveViewBefore",
                format!(
                    "Moved view \"{}\" before \"{}\"",
                    self.audit_view_name(id),
                    self.audit_view_name(before)
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::MoveViewAfter { id, after } => Some(make(
                "MoveViewAfter",
                format!(
                    "Moved view \"{}\" after \"{}\"",
                    self.audit_view_name(id),
                    self.audit_view_name(after)
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetViewPinned { id, pinned } => Some(make(
                "SetViewPinned",
                format!(
                    "{} view \"{}\"",
                    if *pinned { "Pinned" } else { "Unpinned" },
                    self.audit_view_name(id)
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetViewProtected { id, protected } => Some(make(
                "SetViewProtected",
                format!(
                    "{} view \"{}\"",
                    if *protected {
                        "Protected"
                    } else {
                        "Unprotected"
                    },
                    self.audit_view_name(id)
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetViewPrivate { id, private } => Some(make(
                "SetViewPrivate",
                format!(
                    "Made view \"{}\" {}",
                    self.audit_view_name(id),
                    if *private { "private" } else { "visible" }
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SaveViewSettings { id, .. } => Some(make(
                "SaveViewSettings",
                format!("Saved view \"{}\"", self.audit_view_name(id)),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetSort {
                column, descending, ..
            } => {
                let summary = match column {
                    Some(column) => format!(
                        "Sorted by {column} ({})",
                        if *descending {
                            "descending"
                        } else {
                            "ascending"
                        }
                    ),
                    None => "Restored the default sort order".to_owned(),
                };
                Some(make(
                    "SetSort",
                    summary,
                    None,
                    AuditSnapshot::config(self.config.clone()),
                ))
            }
            Command::SetTaskOrder { keys } => Some(make(
                "SetTaskOrder",
                format!("Reordered {} tasks", keys.len()),
                None,
                AuditSnapshot::tasks(self.tasks.clone()),
            )),
            Command::AddStatus { name, .. } => Some(make(
                "AddStatus",
                format!("Added status \"{}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::UpdateStatus { name, .. } => Some(make(
                "UpdateStatus",
                format!("Updated status \"{}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::DeleteStatus { space, id } => Some(make(
                "DeleteStatus",
                format!(
                    "Deleted status \"{}\"",
                    self.audit_status_name(space.as_deref(), id)
                ),
                None,
                AuditSnapshot::tasks_and_config(self.tasks.clone(), self.config.clone()),
            )),
            Command::ReorderStatus { space, id, .. } => Some(make(
                "ReorderStatus",
                format!(
                    "Reordered status \"{}\"",
                    self.audit_status_name(space.as_deref(), id)
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetDefaultStatus { space, id } => Some(make(
                "SetDefaultStatus",
                format!(
                    "Made \"{}\" the default status",
                    self.audit_status_name(space.as_deref(), id)
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::ResetStatuses { space } => Some(make(
                "ResetStatuses",
                format!("Reset statuses for space \"{space}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::AddListStatus { list, name, .. } => Some(make(
                "AddListStatus",
                format!("Added status \"{}\" to list \"{list}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::UpdateListStatus { list, name, .. } => Some(make(
                "UpdateListStatus",
                format!("Updated status \"{}\" for list \"{list}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::DeleteListStatus { list, id } => Some(make(
                "DeleteListStatus",
                format!("Deleted status \"{id}\" from list \"{list}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::ReorderListStatus { list, id, .. } => Some(make(
                "ReorderListStatus",
                format!("Reordered status \"{id}\" for list \"{list}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetDefaultListStatus { list, id } => Some(make(
                "SetDefaultListStatus",
                format!("Made \"{id}\" the default status for list \"{list}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::ResetListStatuses { list } => Some(make(
                "ResetListStatuses",
                format!("Reset statuses for list \"{list}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::AddFolderStatus { folder, name, .. } => Some(make(
                "AddFolderStatus",
                format!("Added status \"{}\" to folder \"{folder}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::UpdateFolderStatus { folder, name, .. } => Some(make(
                "UpdateFolderStatus",
                format!("Updated status \"{}\" for folder \"{folder}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::DeleteFolderStatus { folder, id } => Some(make(
                "DeleteFolderStatus",
                format!("Deleted status \"{id}\" from folder \"{folder}\""),
                None,
                AuditSnapshot::tasks_and_config(self.tasks.clone(), self.config.clone()),
            )),
            Command::ReorderFolderStatus { folder, id, .. } => Some(make(
                "ReorderFolderStatus",
                format!("Reordered status \"{id}\" for folder \"{folder}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetDefaultFolderStatus { folder, id } => Some(make(
                "SetDefaultFolderStatus",
                format!("Made \"{id}\" the default status for folder \"{folder}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::ResetFolderStatuses { folder } => Some(make(
                "ResetFolderStatuses",
                format!("Reset statuses for folder \"{folder}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SaveStatusTemplate { name, .. } => Some(make(
                "SaveStatusTemplate",
                format!("Saved status template \"{}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::DeleteStatusTemplate { id } => Some(make(
                "DeleteStatusTemplate",
                format!("Deleted status template \"{id}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::ApplyStatusTemplate { id, .. } => Some(make(
                "ApplyStatusTemplate",
                format!("Applied status template \"{id}\""),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::AddTaskType { name, .. } => Some(make(
                "AddTaskType",
                format!("Added task type \"{}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::UpdateTaskType { name, .. } => Some(make(
                "UpdateTaskType",
                format!("Updated task type \"{}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::DeleteTaskType { id } => Some(make(
                "DeleteTaskType",
                format!("Deleted task type \"{}\"", self.audit_task_type_name(id)),
                None,
                AuditSnapshot::tasks_and_config(self.tasks.clone(), self.config.clone()),
            )),
            Command::ReorderTaskType { id, .. } => Some(make(
                "ReorderTaskType",
                format!("Reordered task type \"{}\"", self.audit_task_type_name(id)),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::RenameTag { from, to } => Some(make(
                "RenameTag",
                format!(
                    "Renamed tag #{} to #{}",
                    from.trim().trim_start_matches('#'),
                    to.trim().trim_start_matches('#')
                ),
                None,
                AuditSnapshot::tasks_and_config(self.tasks.clone(), self.config.clone()),
            )),
            Command::DeleteTag { tag } => Some(make(
                "DeleteTag",
                format!("Deleted tag #{}", tag.trim().trim_start_matches('#')),
                None,
                AuditSnapshot::tasks_and_config(self.tasks.clone(), self.config.clone()),
            )),
            Command::MergeTags { from, into } => Some(make(
                "MergeTags",
                format!(
                    "Merged tag #{} into #{}",
                    from.trim().trim_start_matches('#'),
                    into.trim().trim_start_matches('#')
                ),
                None,
                AuditSnapshot::tasks_and_config(self.tasks.clone(), self.config.clone()),
            )),
            Command::AddPerson { name, .. } => Some(make(
                "AddPerson",
                format!("Added person \"{}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::UpdatePerson { name, .. } => Some(make(
                "UpdatePerson",
                format!("Updated person \"{}\"", name.trim()),
                None,
                AuditSnapshot::tasks_and_config(self.tasks.clone(), self.config.clone()),
            )),
            Command::SetPersonActive { id, active } => Some(make(
                "SetPersonActive",
                format!(
                    "{} person \"{}\"",
                    if *active { "Activated" } else { "Deactivated" },
                    self.audit_person_name(id)
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetPersonKind { id, kind } => Some(make(
                "SetPersonKind",
                format!(
                    "Marked \"{}\" as {}",
                    self.audit_person_name(id),
                    if kind.eq_ignore_ascii_case("agent") {
                        "an AI agent"
                    } else {
                        "a person"
                    }
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::DeletePerson { id } => Some(make(
                "DeletePerson",
                format!("Removed person \"{}\"", self.audit_person_name(id)),
                None,
                AuditSnapshot::tasks_and_config(self.tasks.clone(), self.config.clone()),
            )),
            Command::CreateWhiteboard { name } => Some(make(
                "CreateWhiteboard",
                format!("Created whiteboard \"{}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::UpdateWhiteboard { board } => Some(make(
                "UpdateWhiteboard",
                format!("Updated whiteboard \"{}\"", board.name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::DeleteWhiteboard { id } => Some(make(
                "DeleteWhiteboard",
                format!("Deleted whiteboard \"{}\"", self.audit_whiteboard_name(id)),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::AddAutomation { name, .. } => Some(make(
                "AddAutomation",
                format!("Added automation \"{}\"", name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::UpdateAutomation { automation } => Some(make(
                "UpdateAutomation",
                format!("Updated automation \"{}\"", automation.name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::SetAutomationEnabled { id, enabled } => Some(make(
                "SetAutomationEnabled",
                format!(
                    "{} automation \"{}\"",
                    if *enabled { "Enabled" } else { "Paused" },
                    self.audit_automation_name(id)
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::DeleteAutomation { id } => Some(make(
                "DeleteAutomation",
                format!("Deleted automation \"{}\"", self.audit_automation_name(id)),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::ClearAutomationRuns { id } => Some(make(
                "ClearAutomationRuns",
                format!(
                    "Cleared run history for \"{}\"",
                    self.audit_automation_name(id)
                ),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::AddField { field } => Some(make(
                "AddField",
                format!("Added field \"{}\"", field.name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::UpdateField { field, .. } => Some(make(
                "UpdateField",
                format!("Updated field \"{}\"", field.name.trim()),
                None,
                AuditSnapshot::config(self.config.clone()),
            )),
            Command::DeleteField { id } => Some(make(
                "DeleteField",
                format!("Deleted field \"{}\"", self.audit_field_name(id)),
                None,
                AuditSnapshot::tasks_and_config(self.tasks.clone(), self.config.clone()),
            )),
            Command::SetTaskField { key, field, value } => Some(make(
                "SetTaskField",
                format!(
                    "{} {} on \"{}\"",
                    if value.is_some() { "Set" } else { "Cleared" },
                    self.audit_field_name(field),
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::AddComment { key, .. } => Some(make(
                "AddComment",
                format!("Commented on \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::AddReply { key, .. } => Some(make(
                "AddReply",
                format!("Replied on \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::EditComment { key, .. } => Some(make(
                "EditComment",
                format!("Edited a comment on \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::ToggleCommentReaction { key, .. } => Some(make(
                "ToggleCommentReaction",
                format!("Reacted to a comment on \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::AssignComment { key, .. } => Some(make(
                "AssignComment",
                format!("Assigned a comment on \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::ResolveComment { key, resolved, .. } => Some(make(
                "ResolveComment",
                format!(
                    "{} a comment on \"{}\"",
                    if *resolved { "Resolved" } else { "Reopened" },
                    title(key)
                ),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::DeleteComment { key, .. } => Some(make(
                "DeleteComment",
                format!("Deleted a comment on \"{}\"", title(key)),
                Some(key.clone()),
                AuditSnapshot::task(self.task(key).cloned()),
            )),
            Command::CreateBackup => Some(make(
                "CreateBackup",
                "Created a workspace backup".to_owned(),
                None,
                AuditSnapshot::Always,
            )),
            Command::ExportTasks { format, .. } => Some(make(
                "ExportTasks",
                format!("Exported tasks as {}", format.label()),
                None,
                AuditSnapshot::Always,
            )),
            Command::ExportList { list, format, .. } => Some(make(
                "ExportList",
                format!("Exported list \"{list}\" as {}", format.label()),
                None,
                AuditSnapshot::Always,
            )),
            Command::ExportFolder { folder, format, .. } => Some(make(
                "ExportFolder",
                format!("Exported folder \"{folder}\" as {}", format.label()),
                None,
                AuditSnapshot::Always,
            )),
            _ => None,
        }
    }

    fn commit_audit(&mut self, mut pending: PendingAudit, outcome: &Outcome) {
        if pending.use_outcome_task {
            if let Some(key) = outcome.task.clone().or_else(|| outcome.created.clone()) {
                pending.task_key = Some(key);
            }
        }
        if !pending.snapshot.changed(self) {
            return;
        }
        let entry = AuditEntry {
            at: Utc::now(),
            command: pending.command.to_owned(),
            summary: pending.summary,
            task_key: pending.task_key,
            actor: pending.actor,
        };
        #[cfg(target_arch = "wasm32")]
        {
            // The browser build has no local tasks folder to append to. The
            // read API still reports the empty log honestly.
            let _ = &entry;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = self.audit_path() {
                if let Err(err) = audit::append(&path, &entry) {
                    self.audit_errors += 1;
                    self.audit_last_error = Some(err.to_string());
                }
            }
        }
    }

    /// Short, honest summary of a task patch. Bulk edits name the field count
    /// rather than pretending only the first field changed.
    fn update_audit_summary(&self, key: &str, patch: &TaskPatch) -> String {
        let Some(task) = self.task(key) else {
            return "Updated a task".to_owned();
        };
        let title = task.title.clone();
        let count = [
            patch.title.is_some(),
            patch.status.is_some(),
            patch.task_type.is_some(),
            patch.priority.is_some(),
            patch.tags.is_some(),
            patch.assignees.is_some(),
            patch.watchers.is_some(),
            patch.checklists.is_some(),
            patch.due_date.is_some(),
            patch.start_date.is_some(),
            patch.recurrence.is_some(),
            patch.reminders.is_some(),
            patch.body.is_some(),
            patch.time_estimate.is_some(),
            patch.milestone.is_some(),
            patch.private.is_some(),
            patch.cover_position.is_some(),
            patch.order.is_some(),
        ]
        .into_iter()
        .filter(|changed| *changed)
        .count();
        if count > 1 {
            return format!("Updated {count} fields on \"{title}\"");
        }
        if let Some(next) = patch.title.as_deref().map(str::trim) {
            if next != title {
                return format!("Renamed \"{title}\" to \"{next}\"");
            }
            return format!("Updated \"{title}\"");
        }
        if let Some(status) = &patch.status {
            let label = self
                .config
                .statuses_for_list(task.list.as_deref())
                .iter()
                .find(|candidate| {
                    candidate.id == *status
                        || candidate.id.eq_ignore_ascii_case(status)
                        || candidate.name.eq_ignore_ascii_case(status)
                        || candidate.id == crate::model::canonical_status_key(status)
                })
                .map(|candidate| candidate.name.clone())
                .unwrap_or_else(|| status.clone());
            return format!("Changed the status of \"{title}\" to {label}");
        }
        if let Some(priority) = patch.priority {
            return format!(
                "Changed the priority of \"{title}\" to {}",
                priority.label()
            );
        }
        if let Some(due) = patch.due_date {
            return match due {
                Some(date) => format!(
                    "Set the due date of \"{title}\" to {}",
                    date.format("%b %-d, %Y")
                ),
                None => format!("Cleared the due date of \"{title}\""),
            };
        }
        if let Some(start) = patch.start_date {
            return match start {
                Some(date) => format!(
                    "Set the start date of \"{title}\" to {}",
                    date.format("%b %-d, %Y")
                ),
                None => format!("Cleared the start date of \"{title}\""),
            };
        }
        if let Some(task_type) = &patch.task_type {
            return format!(
                "Changed the task type of \"{title}\" to {}",
                self.audit_task_type_name(task_type)
            );
        }
        if patch.body.is_some() {
            return format!("Edited notes on \"{title}\"");
        }
        if patch.tags.is_some() {
            return format!("Updated the tags on \"{title}\"");
        }
        if patch.assignees.is_some() {
            return format!("Updated the assignees on \"{title}\"");
        }
        if patch.watchers.is_some() {
            return format!("Updated the watchers on \"{title}\"");
        }
        if patch.checklists.is_some() {
            return format!("Updated the checklists on \"{title}\"");
        }
        if patch.recurrence.is_some() {
            return format!("Updated the recurrence of \"{title}\"");
        }
        if patch.reminders.is_some() {
            return format!("Updated reminders on \"{title}\"");
        }
        if patch.time_estimate.is_some() {
            return format!("Updated the time estimate for \"{title}\"");
        }
        if patch.milestone.is_some() {
            return format!("Updated the milestone flag on \"{title}\"");
        }
        if patch.private.is_some() {
            return format!("Updated the private flag on \"{title}\"");
        }
        if patch.cover_position.is_some() {
            return format!("Repositioned the cover on \"{title}\"");
        }
        if patch.order.is_some() {
            return format!("Reordered \"{title}\"");
        }
        format!("Updated \"{title}\"")
    }

    fn audit_status_name(&self, space: Option<&str>, id: &str) -> String {
        let statuses = match space {
            Some(space) => self.config.statuses_for_space(space),
            None => &self.config.statuses,
        };
        statuses
            .iter()
            .find(|status| status.id == id)
            .map(|status| status.name.clone())
            .unwrap_or_else(|| id.to_owned())
    }

    fn audit_task_type_name(&self, id: &str) -> String {
        self.config
            .task_types
            .iter()
            .find(|task_type| task_type.id == id)
            .map(|task_type| task_type.name.clone())
            .unwrap_or_else(|| id.to_owned())
    }

    fn audit_field_name(&self, id: &str) -> String {
        self.config
            .fields
            .iter()
            .find(|field| field.id == id)
            .map(|field| field.name.clone())
            .unwrap_or_else(|| id.to_owned())
    }

    fn audit_view_name(&self, id: &str) -> String {
        self.config
            .views
            .iter()
            .find(|view| view.id == id)
            .map(|view| view.name.clone())
            .unwrap_or_else(|| id.to_owned())
    }

    fn audit_person_name(&self, id: &str) -> String {
        self.config
            .people
            .iter()
            .find(|person| person.id == id)
            .map(|person| person.name.clone())
            .unwrap_or_else(|| id.to_owned())
    }

    fn audit_whiteboard_name(&self, id: &str) -> String {
        self.config
            .whiteboards
            .iter()
            .find(|whiteboard| whiteboard.id == id)
            .map(|whiteboard| whiteboard.name.clone())
            .unwrap_or_else(|| id.to_owned())
    }

    fn audit_automation_name(&self, id: &str) -> String {
        self.config
            .automations
            .iter()
            .find(|automation| automation.id == id)
            .map(|automation| automation.name.clone())
            .unwrap_or_else(|| id.to_owned())
    }

    /// Resolves a user-provided list name to the canonical folder name.
    fn canonical_list(&self, list: Option<String>) -> Result<Option<String>, EngineError> {
        let Some(raw) = list else {
            return Ok(None);
        };
        let raw = raw.trim().to_owned();
        if raw.is_empty() {
            return Err(EngineError::InvalidList("A list needs a name".to_owned()));
        }
        if raw.contains('/') {
            let (space, name) = split_list_key(&raw).ok_or_else(|| {
                EngineError::InvalidList(
                    "Use a list name or a 'Space/List' identity without unsafe characters"
                        .to_owned(),
                )
            })?;
            if let Some(space) = space {
                if !self
                    .spaces
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(space))
                {
                    return Err(EngineError::ListNotFound(raw));
                }
            }
            let identity = match space {
                Some(space) => list_key(space, name),
                None => name.to_owned(),
            };
            return self
                .lists
                .iter()
                .find(|existing| existing.eq_ignore_ascii_case(&identity))
                .cloned()
                .map(Some)
                .ok_or(EngineError::ListNotFound(raw));
        }

        let matches: Vec<&String> = self
            .lists
            .iter()
            .filter(|existing| list_name(existing).eq_ignore_ascii_case(&raw))
            .collect();
        match matches.as_slice() {
            [only] => Ok(Some((*only).clone())),
            [] => Err(EngineError::ListNotFound(raw)),
            _ => Err(EngineError::InvalidList(format!(
                "List '{raw}' exists in more than one space; use Space/List"
            ))),
        }
    }

    fn create_task(&mut self, title: String, list: Option<String>) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let list = self.canonical_list(list)?;
        let title = title.trim();
        validate_title(title)?;

        let today = self.today();
        let base = self.task_id_with_prefix(title, list.as_deref(), today);
        let mut id = base.clone();
        let mut suffix = 2;
        while self
            .tasks
            .iter()
            .any(|task| task.list == list && task.id == id)
        {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }

        let mut task = Task::new(id.clone(), title, Utc::now());
        let default_status = self.config.default_status_for_list(list.as_deref()).clone();
        task.status = default_status.id;
        task.status_kind = default_status.kind;
        task.status_name = default_status.name;
        task.status_color = default_status.color;
        if let Some(default_type) = self
            .config
            .default_task_type_for_list(list.as_deref())
            .map(str::to_owned)
        {
            task.task_type = default_type;
        }
        apply_field_defaults(&self.config.fields, &mut task);
        task.tags = Vec::new();
        task.list = list.clone();
        task.activity
            .push(ActivityEntry::new("created", "created this task"));
        self.run_automations(&mut task, &[AutomationEvent::Created])?;
        let key = task.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks.push(task);
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        self.filter = Filter::All;
        self.status_filter = None;
        self.tag_filter = None;
        self.task_type_filter = None;
        self.query.clear();
        if let Some(list) = &list {
            self.list_filter = ListFilter::List(list.clone());
        } else if self.list_filter.is_active() {
            self.list_filter = ListFilter::Inbox;
        }
        self.selected_key = Some(key.clone());
        self.last_created_key = Some(key.clone());
        Ok(Outcome::created(key))
    }

    fn save_task_as_template(&mut self, key: &str, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let source = self
            .tasks
            .iter()
            .find(|task| task.key() == key)
            .cloned()
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let name = name.trim();
        let name = if name.is_empty() {
            source.title.clone()
        } else {
            name.to_owned()
        };
        let mut template = TaskTemplate::from_task(name, &source);
        let mut suffix = 2;
        let base = template.id.clone();
        while self
            .config
            .task_templates
            .iter()
            .any(|existing| existing.id == template.id)
        {
            template.id = format!("{base}-{suffix}");
            suffix += 1;
        }
        self.config.task_templates.push(template);
        self.config.normalize();
        self.save_config()?;
        Ok(Outcome::none())
    }

    fn delete_task_template(&mut self, id: &str) -> Result<Outcome, EngineError> {
        let before = self.config.task_templates.len();
        self.config
            .task_templates
            .retain(|template| template.id != id);
        if self.config.task_templates.len() != before {
            self.save_config()?;
        }
        Ok(Outcome::none())
    }

    fn save_checklist_template(
        &mut self,
        key: &str,
        checklist_id: &str,
        name: Option<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let checklist = self
            .task(key)
            .and_then(|task| {
                task.checklists
                    .iter()
                    .find(|checklist| checklist.id == checklist_id)
            })
            .cloned()
            .ok_or_else(|| EngineError::ChecklistNotFound(checklist_id.to_owned()))?;
        let name = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| checklist.name.clone());
        let mut template = ChecklistTemplate::new(name);
        template.items = checklist
            .items
            .iter()
            .map(|item| item.text.clone())
            .filter(|text| !text.trim().is_empty())
            .collect();
        let id = template.id.clone();
        self.config.checklist_templates.push(template);
        self.save_config()?;
        Ok(Outcome::notice(format!("Checklist template saved ({id})")))
    }

    fn delete_checklist_template(&mut self, id: &str) -> Result<Outcome, EngineError> {
        let before = self.config.checklist_templates.len();
        self.config
            .checklist_templates
            .retain(|template| template.id != id);
        if self.config.checklist_templates.len() == before {
            return Err(EngineError::InvalidTask(format!(
                "Checklist template '{id}' was not found"
            )));
        }
        self.save_config()?;
        Ok(Outcome::notice("Checklist template deleted"))
    }

    fn add_checklist_from_template(
        &mut self,
        key: &str,
        template_id: &str,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let template = self
            .config
            .checklist_templates
            .iter()
            .find(|template| template.id == template_id)
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidTask(format!(
                    "Checklist template '{template_id}' was not found"
                ))
            })?;
        let index = self.task_index(key)?;
        let mut task = self.tasks[index].clone();
        let mut checklist = Checklist::new(template.name);
        for text in template.items {
            checklist.items.push(ChecklistItem::new(text));
        }
        task.checklists.push(checklist);
        task.activity.push(ActivityEntry::new(
            "checklist",
            "added a checklist from a template",
        ));
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn create_task_from_template(
        &mut self,
        template_id: &str,
        list: Option<String>,
        title: Option<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let template = self
            .config
            .task_templates
            .iter()
            .find(|template| template.id == template_id)
            .cloned()
            .ok_or_else(|| EngineError::TaskNotFound(template_id.to_owned()))?;
        let list = self.canonical_list(list)?;
        let title = title
            .map(|title| title.trim().to_owned())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| {
                if template.title.trim().is_empty() {
                    template.name.clone()
                } else {
                    template.title.clone()
                }
            });
        validate_title(&title)?;

        let today = self.today();
        let base = self.task_id_with_prefix(&title, list.as_deref(), today);
        let mut id = base.clone();
        let mut suffix = 2;
        while self
            .tasks
            .iter()
            .any(|task| task.list == list && task.id == id)
        {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }

        let mut task = Task::new(id, &title, Utc::now());
        let default_status = self.config.default_status_for_list(list.as_deref()).clone();
        task.status = default_status.id;
        task.status_kind = default_status.kind;
        task.status_name = default_status.name;
        task.status_color = default_status.color;
        task.priority = template.priority;
        task.tags = crate::model::normalize_tags(template.tags.iter().cloned());
        task.assignees = crate::model::normalize_assignees(template.assignees.iter().cloned());
        task.watchers = crate::model::normalize_assignees(template.watchers.iter().cloned());
        task.body = template.body.clone();
        task.checklists = template.checklists.clone();
        for checklist in &mut task.checklists {
            for item in &mut checklist.items {
                item.done = false;
            }
        }
        task.time_estimate = template.time_estimate;
        apply_field_defaults(&self.config.fields, &mut task);
        task.fields = template.fields.clone();
        task.list = list.clone();
        task.activity.push(ActivityEntry::new(
            "created",
            format!("created from the {} template", template.name),
        ));
        self.run_automations(&mut task, &[AutomationEvent::Created])?;
        let key = task.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks.push(task);
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        self.filter = Filter::All;
        self.status_filter = None;
        self.tag_filter = None;
        self.task_type_filter = None;
        self.query.clear();
        if let Some(list) = &list {
            self.list_filter = ListFilter::List(list.clone());
        } else if self.list_filter.is_active() {
            self.list_filter = ListFilter::Inbox;
        }
        self.selected_key = Some(key.clone());
        self.last_created_key = Some(key.clone());
        Ok(Outcome::created(key))
    }

    /// Snapshots one List and its task tree into the workspace config. Comments,
    /// tracked time, activity, attachments, and links outside the list are not
    /// captured.
    fn save_list_as_template(
        &mut self,
        list: &str,
        name: String,
        description: String,
        shift_dates: bool,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let list = self.canonical_list(Some(list.to_owned()))?.ok_or_else(|| {
            EngineError::InvalidList("List templates need a list, not the inbox".to_owned())
        })?;
        let today = self.today();
        let mut tasks: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| task.list.as_deref() == Some(list.as_str()))
            .cloned()
            .collect();
        tasks.sort_by(compare_tasks);
        let roots = capture_template_tasks(&tasks, today, shift_dates);

        let name = name.trim();
        let name = if name.is_empty() {
            list_name(&list).to_owned()
        } else {
            name.to_owned()
        };
        let mut template = ListTemplate::new(name);
        template.description = description.trim().to_owned();
        template.tasks = roots;
        let captured = template.task_count();
        let id = template.id.clone();
        self.config.list_templates.push(template);
        self.save_config()?;
        Ok(Outcome::notice(format!(
            "List template saved ({captured} tasks, {id})"
        )))
    }

    fn delete_list_template(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let before = self.config.list_templates.len();
        self.config
            .list_templates
            .retain(|template| template.id != id);
        if self.config.list_templates.len() == before {
            return Err(EngineError::InvalidList(format!(
                "List template '{id}' was not found"
            )));
        }
        self.save_config()?;
        Ok(Outcome::notice("List template deleted"))
    }

    fn capture_list_template(
        &self,
        list: &str,
        name: String,
        description: String,
        shift_dates: bool,
    ) -> ListTemplate {
        let today = self.today();
        let mut tasks: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| task.list.as_deref() == Some(list))
            .cloned()
            .collect();
        tasks.sort_by(compare_tasks);
        let mut template = ListTemplate::new(name);
        template.description = description.trim().to_owned();
        template.tasks = capture_template_tasks(&tasks, today, shift_dates);
        template
    }

    fn save_folder_as_template(
        &mut self,
        folder: &str,
        name: String,
        description: String,
        shift_dates: bool,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let folder = self
            .folders
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(folder.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Folder '{folder}' was not found")))?;
        let mut template = FolderTemplate::new(if name.trim().is_empty() {
            list_name(&folder).to_owned()
        } else {
            name.trim().to_owned()
        });
        template.description = description.trim().to_owned();
        let prefix = format!("{folder}/");
        let mut lists: Vec<(String, String)> = self
            .lists
            .iter()
            .filter_map(|list| {
                let relative = list.strip_prefix(&prefix)?;
                (relative.split('/').count() <= 2).then(|| (list.clone(), relative.to_owned()))
            })
            .collect();
        lists.sort_by(|a, b| a.1.cmp(&b.1));
        for (list, relative) in lists {
            template.lists.push(self.capture_list_template(
                &list,
                relative,
                String::new(),
                shift_dates,
            ));
        }
        let captured = template.task_count();
        let list_count = template.lists.len();
        let id = template.id.clone();
        self.config.folder_templates.push(template);
        self.save_config()?;
        Ok(Outcome::notice(format!(
            "Folder template saved ({list_count} lists, {captured} tasks, {id})"
        )))
    }

    fn delete_folder_template(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let before = self.config.folder_templates.len();
        self.config
            .folder_templates
            .retain(|template| template.id != id);
        if self.config.folder_templates.len() == before {
            return Err(EngineError::InvalidList(format!(
                "Folder template '{id}' was not found"
            )));
        }
        self.save_config()?;
        Ok(Outcome::notice("Folder template deleted"))
    }

    fn create_folder_from_template(
        &mut self,
        template_id: &str,
        space: String,
        name: Option<String>,
        shift_dates: bool,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let template = self
            .config
            .folder_templates
            .iter()
            .find(|template| template.id == template_id)
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidList(format!("Folder template '{template_id}' was not found"))
            })?;
        let space = self
            .spaces
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(space.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Space '{space}' was not found")))?;
        let folder = self.apply_folder_snapshot(&template, &space, name, shift_dates)?;
        let count = self
            .lists
            .iter()
            .filter(|list| {
                list_space(list) == list_space(&folder)
                    && list_folder(list) == Some(list_name(&folder))
            })
            .count();
        Ok(Outcome::notice(format!(
            "Folder created from template ({count} lists)"
        )))
    }

    fn apply_folder_snapshot(
        &mut self,
        template: &FolderTemplate,
        space: &str,
        name: Option<String>,
        shift_dates: bool,
    ) -> Result<String, EngineError> {
        let mut name = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| template.name.clone());
        let taken = |candidate: &str| {
            self.folders
                .iter()
                .any(|folder| folder.eq_ignore_ascii_case(&list_key(space, candidate)))
        };
        if taken(&name) {
            let base = name.clone();
            name = format!("{base} copy");
            let mut suffix = 2;
            while taken(&name) {
                name = format!("{base} copy {suffix}");
                suffix += 1;
            }
        }
        let before: std::collections::BTreeSet<String> = self.folders.iter().cloned().collect();
        self.create_folder(space.to_owned(), name)?;
        let folder = self
            .folders
            .iter()
            .find(|folder| !before.contains(*folder))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList("The new folder was not found".to_owned()))?;
        for snapshot in template.lists.iter() {
            let (subfolder, list_name) = snapshot
                .name
                .split_once('/')
                .map_or((None, snapshot.name.as_str()), |(sub, name)| {
                    (Some(sub), name)
                });
            let folder = match subfolder {
                Some(sub) => {
                    let identity = format!("{folder}/{sub}");
                    if !self.folders.iter().any(|existing| existing == &identity) {
                        self.create_subfolder(folder.clone(), sub.to_owned())?;
                    }
                    identity
                }
                None => folder.clone(),
            };
            self.create_list_snapshot(
                snapshot,
                space,
                Some(folder),
                list_name.to_owned(),
                shift_dates,
            )?;
        }
        Ok(folder)
    }

    fn create_list_snapshot(
        &mut self,
        template: &ListTemplate,
        space: &str,
        folder: Option<String>,
        name: String,
        shift_dates: bool,
    ) -> Result<String, EngineError> {
        let before: std::collections::BTreeSet<String> = self.lists.iter().cloned().collect();
        self.create_list(space.to_owned(), folder, name)?;
        let identity = self
            .lists
            .iter()
            .find(|list| !before.contains(*list))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList("The new list was not found".to_owned()))?;
        let today = self.today();
        for task in template.tasks.iter() {
            self.instantiate_template_task(&identity, task, None, shift_dates, today)?;
        }
        Ok(identity)
    }

    fn save_space_as_template(
        &mut self,
        space: &str,
        name: String,
        description: String,
        shift_dates: bool,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let space = self
            .spaces
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(space.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Space '{space}' was not found")))?;
        let mut template = SpaceTemplate::new(if name.trim().is_empty() {
            space.clone()
        } else {
            name.trim().to_owned()
        });
        template.description = description.trim().to_owned();
        template.statuses = self.config.statuses_for_space(&space).to_vec();

        let mut direct: Vec<String> = self
            .lists
            .iter()
            .filter(|list| list_space(list) == Some(space.as_str()) && list_folder(list).is_none())
            .cloned()
            .collect();
        direct.sort();
        for list in direct {
            template.lists.push(self.capture_list_template(
                &list,
                list_name(&list).to_owned(),
                String::new(),
                shift_dates,
            ));
        }

        let mut folders: Vec<String> = self
            .folders
            .iter()
            .filter(|folder| list_space(folder) == Some(space.as_str()))
            .cloned()
            .collect();
        folders.sort();
        for folder in folders {
            let mut folder_template = FolderTemplate::new(list_name(&folder));
            let folder_name = list_name(&folder).to_owned();
            let mut lists: Vec<String> = self
                .lists
                .iter()
                .filter(|list| {
                    list_space(list) == Some(space.as_str())
                        && list_folder(list) == Some(folder_name.as_str())
                })
                .cloned()
                .collect();
            lists.sort();
            for list in lists {
                folder_template.lists.push(self.capture_list_template(
                    &list,
                    list_name(&list).to_owned(),
                    String::new(),
                    shift_dates,
                ));
            }
            template.folders.push(folder_template);
        }

        let lists = template.list_count();
        let tasks = template.task_count();
        let id = template.id.clone();
        self.config.space_templates.push(template);
        self.save_config()?;
        Ok(Outcome::notice(format!(
            "Space template saved ({lists} lists, {tasks} tasks, {id})"
        )))
    }

    fn delete_space_template(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let before = self.config.space_templates.len();
        self.config
            .space_templates
            .retain(|template| template.id != id);
        if self.config.space_templates.len() == before {
            return Err(EngineError::InvalidList(format!(
                "Space template '{id}' was not found"
            )));
        }
        self.save_config()?;
        Ok(Outcome::notice("Space template deleted"))
    }

    fn create_space_from_template(
        &mut self,
        template_id: &str,
        name: Option<String>,
        shift_dates: bool,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let template = self
            .config
            .space_templates
            .iter()
            .find(|template| template.id == template_id)
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidList(format!("Space template '{template_id}' was not found"))
            })?;
        let mut name = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| template.name.clone());
        let taken = |candidate: &str| {
            self.spaces
                .iter()
                .any(|space| space.eq_ignore_ascii_case(candidate))
        };
        if taken(&name) {
            let base = name.clone();
            name = format!("{base} copy");
            let mut suffix = 2;
            while taken(&name) {
                name = format!("{base} copy {suffix}");
                suffix += 1;
            }
        }
        let before: std::collections::BTreeSet<String> = self.spaces.iter().cloned().collect();
        self.create_space(name)?;
        let space = self
            .spaces
            .iter()
            .find(|space| !before.contains(*space))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList("The new space was not found".to_owned()))?;
        if !template.statuses.is_empty() {
            self.config
                .space_statuses
                .insert(space.clone(), template.statuses.clone());
        }
        for snapshot in template.lists.iter() {
            self.create_list_snapshot(snapshot, &space, None, snapshot.name.clone(), shift_dates)?;
        }
        for folder in template.folders.iter() {
            self.apply_folder_snapshot(folder, &space, None, shift_dates)?;
        }
        self.save_config()?;
        let lists = self
            .lists
            .iter()
            .filter(|list| list_space(list) == Some(space.as_str()))
            .count();
        Ok(Outcome::notice(format!(
            "Space created from template ({lists} lists)"
        )))
    }

    fn create_list_from_template(
        &mut self,
        template_id: &str,
        space: String,
        folder: Option<String>,
        name: Option<String>,
        shift_dates: bool,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let template = self
            .config
            .list_templates
            .iter()
            .find(|template| template.id == template_id)
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidList(format!("List template '{template_id}' was not found"))
            })?;
        let name = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| template.name.clone());
        let before: std::collections::BTreeSet<String> = self.lists.iter().cloned().collect();
        self.create_list(space, folder, name)?;
        let identity = self
            .lists
            .iter()
            .find(|list| !before.contains(*list))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList("The new list was not found".to_owned()))?;
        let today = self.today();
        for task in template.tasks.iter() {
            self.instantiate_template_task(&identity, task, None, shift_dates, today)?;
        }
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        let count = self
            .tasks
            .iter()
            .filter(|task| task.list.as_deref() == Some(identity.as_str()))
            .count();
        Ok(Outcome::notice(format!(
            "List created from template ({count} tasks)"
        )))
    }

    fn instantiate_template_task(
        &mut self,
        list: &str,
        template: &TaskTemplate,
        parent: Option<TaskKey>,
        shift_dates: bool,
        today: NaiveDate,
    ) -> Result<TaskKey, EngineError> {
        let title = template.title.trim();
        if title.is_empty() {
            return Err(EngineError::InvalidTask(
                "A list template contains an empty task title".to_owned(),
            ));
        }
        let list_opt = Some(list.to_owned());
        let base = self.task_id_with_prefix(title, Some(list), today);
        let mut id = base.clone();
        let mut suffix = 2;
        while self
            .tasks
            .iter()
            .any(|task| task.list == list_opt && task.id == id)
        {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }

        let mut task = Task::new(id, title, Utc::now());
        task.list = list_opt.clone();
        task.parent = parent;
        let statuses = self.config.statuses_for_list(Some(list));
        let status = statuses
            .iter()
            .find(|status| {
                !template.status_name.is_empty()
                    && status.name.eq_ignore_ascii_case(&template.status_name)
            })
            .cloned()
            .unwrap_or_else(|| self.config.default_status_for_list(Some(list)).clone());
        task.status = status.id;
        task.status_kind = status.kind;
        task.status_name = status.name;
        task.status_color = status.color;
        task.priority = template.priority;
        task.tags = crate::model::normalize_tags(template.tags.iter().cloned());
        task.assignees = crate::model::normalize_assignees(template.assignees.iter().cloned());
        task.watchers = crate::model::normalize_assignees(template.watchers.iter().cloned());
        task.body = template.body.clone();
        task.checklists = template.checklists.clone();
        for checklist in &mut task.checklists {
            for item in &mut checklist.items {
                item.done = false;
            }
        }
        task.time_estimate = template.time_estimate;
        apply_field_defaults(&self.config.fields, &mut task);
        for (field, value) in &template.fields {
            if self.config.fields.iter().any(|def| &def.id == field) {
                task.fields.insert(field.clone(), value.clone());
            }
        }
        if shift_dates {
            task.due_date = template
                .due_offset_days
                .map(|days| today + chrono::Duration::days(days));
            task.start_date = template
                .start_offset_days
                .map(|days| today + chrono::Duration::days(days));
        } else {
            task.due_date = template.due_date;
            task.start_date = template.start_date;
        }
        task.activity.push(ActivityEntry::new(
            "created",
            "created from a list template",
        ));
        let key = task.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks.push(task);
        for child in template.children.iter() {
            self.instantiate_template_task(list, child, Some(key.clone()), shift_dates, today)?;
        }
        Ok(key)
    }

    fn create_doc(
        &mut self,
        title: String,
        parent: Option<String>,
        location: Option<String>,
    ) -> Result<Outcome, EngineError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(EngineError::InvalidTask(
                "A Doc title cannot be empty".to_owned(),
            ));
        }
        let mut doc = Doc::new(doc_id_for(title), title);
        doc.parent = parent.filter(|parent| !parent.trim().is_empty());
        doc.location = location
            .map(|location| location.trim().to_owned())
            .filter(|location| !location.is_empty());
        self.write_doc(&doc)?;
        let id = doc.id.clone();
        self.docs.push(doc);
        self.docs
            .sort_by_key(|doc| std::cmp::Reverse(doc.updated_at));
        Ok(Outcome::doc(id))
    }

    fn update_doc(&mut self, id: &str, patch: DocPatch) -> Result<Outcome, EngineError> {
        let index = self
            .docs
            .iter()
            .position(|doc| doc.id == id)
            .ok_or_else(|| EngineError::TaskNotFound(id.to_owned()))?;
        let mut doc = self.docs[index].clone();
        let previous = doc.clone();
        let changes_content = patch.title.is_some()
            || patch.body.is_some()
            || patch.parent.is_some()
            || patch.favorite.is_some();
        if let Some(title) = patch.title {
            let title = title.trim().to_owned();
            if title.is_empty() {
                return Err(EngineError::InvalidTask(
                    "A Doc title cannot be empty".to_owned(),
                ));
            }
            doc.title = title;
        }
        if let Some(body) = patch.body {
            doc.body = body;
        }
        if let Some(parent) = patch.parent {
            doc.parent = parent.filter(|parent| !parent.trim().is_empty());
        }
        if let Some(location) = patch.location {
            doc.location = location
                .map(|location| location.trim().to_owned())
                .filter(|location| !location.is_empty());
        }
        if let Some(icon) = patch.icon {
            doc.icon = normalize_doc_meta(icon);
        }
        if let Some(cover) = patch.cover {
            doc.cover = normalize_doc_meta(cover);
        }
        if let Some(favorite) = patch.favorite {
            doc.favorite = favorite;
        }
        if let Some(wiki) = patch.wiki {
            doc.wiki = wiki;
        }
        if let Some(tags) = patch.tags {
            doc.tags = crate::model::normalize_tags(tags);
        }
        if changes_content {
            doc.updated_at = Utc::now();
        }
        let content_changed = previous.title != doc.title || previous.body != doc.body;
        self.write_doc(&doc)?;
        if content_changed {
            self.snapshot_doc(&previous);
        }
        self.docs[index] = doc;
        self.docs
            .sort_by_key(|doc| std::cmp::Reverse(doc.updated_at));
        Ok(Outcome::doc(id.to_owned()))
    }

    fn set_doc_archived(&mut self, doc_id: &str, archived: bool) -> Result<Outcome, EngineError> {
        let index = self.doc_index(doc_id)?;
        if self.docs[index].archived == archived {
            return Ok(Outcome::doc(doc_id.to_owned()));
        }
        let mut doc = self.docs[index].clone();
        doc.archived = archived;
        // Archiving is page management, not content: keep history and the
        // sort timestamp untouched.
        self.write_doc(&doc)?;
        self.replace_doc(index, doc);
        Ok(Outcome::doc(doc_id.to_owned()))
    }

    fn duplicate_doc(
        &mut self,
        doc_id: &str,
        parent: Option<String>,
    ) -> Result<Outcome, EngineError> {
        let source = self
            .docs
            .iter()
            .find(|doc| doc.id == doc_id)
            .cloned()
            .ok_or_else(|| EngineError::TaskNotFound(doc_id.to_owned()))?;
        let title = doc_copy_title(
            &source.title,
            self.docs.iter().map(|doc| doc.title.as_str()),
        );
        let base = doc_id_for(&title);
        let mut id = base.clone();
        let mut suffix = 2;
        while self.docs.iter().any(|doc| doc.id == id) {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        let now = Utc::now();
        let mut copy = source;
        copy.id = id.clone();
        copy.title = title;
        copy.parent = parent
            .map(|parent| parent.trim().to_owned())
            .filter(|parent| !parent.is_empty())
            .or_else(|| copy.parent.clone());
        copy.archived = false;
        copy.created_at = now;
        copy.updated_at = now;
        copy.comments.clear();
        self.write_doc(&copy)?;
        self.docs.push(copy);
        self.docs
            .sort_by_key(|doc| std::cmp::Reverse(doc.updated_at));
        Ok(Outcome::doc(id))
    }

    fn add_doc_comment(&mut self, doc_id: &str, body: &str) -> Result<Outcome, EngineError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(EngineError::InvalidTask(
                "A comment cannot be empty".to_owned(),
            ));
        }
        let index = self.doc_index(doc_id)?;
        let mut doc = self.docs[index].clone();
        let author = self.comment_author();
        let mut comment = Comment::new(body);
        comment.author = author;
        doc.comments.push(comment);
        doc.updated_at = Utc::now();
        self.write_doc(&doc)?;
        self.replace_doc(index, doc);
        Ok(Outcome::doc(doc_id.to_owned()))
    }

    fn update_doc_comment(
        &mut self,
        doc_id: &str,
        comment_id: &str,
        body: &str,
    ) -> Result<Outcome, EngineError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(EngineError::InvalidTask(
                "A comment cannot be empty".to_owned(),
            ));
        }
        let index = self.doc_index(doc_id)?;
        let mut doc = self.docs[index].clone();
        let Some(comment) = doc
            .comments
            .iter_mut()
            .find(|comment| comment.id == comment_id)
        else {
            return Err(EngineError::InvalidTask(
                "That comment no longer exists".to_owned(),
            ));
        };
        comment.body = body.to_owned();
        comment.edited_at = Some(Utc::now());
        doc.updated_at = Utc::now();
        self.write_doc(&doc)?;
        self.replace_doc(index, doc);
        Ok(Outcome::doc(doc_id.to_owned()))
    }

    fn delete_doc_comment(
        &mut self,
        doc_id: &str,
        comment_id: &str,
    ) -> Result<Outcome, EngineError> {
        let index = self.doc_index(doc_id)?;
        let mut doc = self.docs[index].clone();
        let before = doc.comments.len();
        doc.comments.retain(|comment| comment.id != comment_id);
        if doc.comments.len() == before {
            return Err(EngineError::InvalidTask(
                "That comment no longer exists".to_owned(),
            ));
        }
        doc.updated_at = Utc::now();
        self.write_doc(&doc)?;
        self.replace_doc(index, doc);
        Ok(Outcome::doc(doc_id.to_owned()))
    }

    fn doc_index(&self, doc_id: &str) -> Result<usize, EngineError> {
        self.docs
            .iter()
            .position(|doc| doc.id == doc_id)
            .ok_or_else(|| EngineError::TaskNotFound(doc_id.to_owned()))
    }

    /// Saves a changed Doc and keeps the docs list ordered by recent activity.
    /// Comment commands use this directly so they never snapshot page history.
    fn replace_doc(&mut self, index: usize, doc: Doc) {
        self.docs[index] = doc;
        self.docs
            .sort_by_key(|doc| std::cmp::Reverse(doc.updated_at));
    }

    fn comment_author(&self) -> String {
        self.current_person()
            .map(|person| person.name.clone())
            .unwrap_or_else(|| "You".to_owned())
    }

    /// Saves the previous page content before replacing it. History is
    /// best-effort: a failure is logged and never blocks the live save.
    #[cfg(not(target_arch = "wasm32"))]
    fn snapshot_doc(&self, doc: &Doc) {
        let Some(dir) = self.docs_root() else {
            return;
        };
        if let Err(err) = crate::doc_history::snapshot(&dir, doc) {
            eprintln!("maham: could not save history for Doc {}: {err}", doc.id);
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn snapshot_doc(&self, _doc: &Doc) {}

    fn list_doc_versions(&self, doc_id: &str) -> Result<Outcome, EngineError> {
        Ok(Outcome {
            doc_versions: Some(self.doc_versions(doc_id)),
            ..Default::default()
        })
    }

    fn restore_doc_version(
        &mut self,
        doc_id: &str,
        version_id: &str,
    ) -> Result<Outcome, EngineError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (doc_id, version_id);
            return Err(EngineError::UnsupportedOnWeb);
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let index = self
                .docs
                .iter()
                .position(|doc| doc.id == doc_id)
                .ok_or_else(|| EngineError::TaskNotFound(doc_id.to_owned()))?;
            let dir = self.docs_root().ok_or(EngineError::NoWorkspace)?;
            let saved = crate::doc_history::read_version(&dir, doc_id, version_id)
                .map_err(EngineError::InvalidTask)?;
            let current = self.docs[index].clone();
            // The pre-restore page becomes a version first, so restoring is
            // itself undoable from the same history drawer.
            crate::doc_history::snapshot(&dir, &current).map_err(|err| {
                EngineError::InvalidTask(format!("Could not save the current Doc version: {err}"))
            })?;
            let mut doc = current;
            if !saved.title.trim().is_empty() {
                doc.title = saved.title.trim().to_owned();
            }
            doc.body = saved.body;
            doc.updated_at = Utc::now();
            self.write_doc(&doc)?;
            self.docs[index] = doc;
            self.docs
                .sort_by_key(|doc| std::cmp::Reverse(doc.updated_at));
            Ok(Outcome {
                doc: Some(doc_id.to_owned()),
                notice: Some("Doc version restored".to_owned()),
                ..Default::default()
            })
        }
    }

    fn clear_doc_history(&self, doc_id: &str) -> Result<Outcome, EngineError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = doc_id;
            return Err(EngineError::UnsupportedOnWeb);
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = self.docs_root().ok_or(EngineError::NoWorkspace)?;
            crate::doc_history::clear(&dir, doc_id).map_err(EngineError::InvalidTask)?;
            Ok(Outcome::notice("Doc history cleared"))
        }
    }

    fn export_doc(
        &self,
        doc_id: &str,
        destination: PathBuf,
        format: DocExportFormat,
    ) -> Result<Outcome, EngineError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (doc_id, destination, format);
            return Err(EngineError::UnsupportedOnWeb);
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            self.local_workspace_root()?;
            let doc = self
                .docs
                .iter()
                .find(|doc| doc.id == doc_id)
                .ok_or_else(|| EngineError::TaskNotFound(doc_id.to_owned()))?;
            let stem = doc_export_stem(&doc.title);
            let mut path = destination.join(format!("{stem}.{}", format.extension()));
            let mut suffix = 2;
            while path.exists() {
                path = destination.join(format!("{stem} ({suffix}).{}", format.extension()));
                suffix += 1;
            }
            let contents = match format {
                DocExportFormat::Markdown => serialize_doc(doc),
                DocExportFormat::Html => crate::markdown::doc_to_html(doc),
            };
            crate::doc_history::write_atomic(&path, &contents)
                .map_err(|err| EngineError::InvalidTask(format!("Could not export Doc: {err}")))?;
            let file = path
                .file_name()
                .map(|file| file.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            Ok(Outcome::notice(format!(
                "Exported Doc to {file} ({})",
                format.label()
            )))
        }
    }

    fn save_doc_as_template(&mut self, doc_id: &str, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let doc = self
            .docs
            .iter()
            .find(|doc| doc.id == doc_id)
            .cloned()
            .ok_or_else(|| EngineError::TaskNotFound(doc_id.to_owned()))?;
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(EngineError::InvalidTask(
                "A Doc template needs a name".to_owned(),
            ));
        }
        let mut next = self.config.clone();
        if let Some(template) = next
            .doc_templates
            .iter_mut()
            .find(|template| template.name.eq_ignore_ascii_case(&name))
        {
            template.name = name.clone();
            template.title = doc.title;
            template.body = doc.body;
            template.tags = doc.tags;
            template.wiki = doc.wiki;
            template.icon = doc.icon;
        } else {
            let base = format!("doc-template-{}", slugify(&name));
            let mut id = base.clone();
            let mut suffix = 2;
            while next.doc_templates.iter().any(|template| template.id == id) {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
            next.doc_templates.push(DocTemplate {
                id,
                name: name.clone(),
                title: doc.title,
                body: doc.body,
                tags: doc.tags,
                wiki: doc.wiki,
                icon: doc.icon,
            });
        }
        self.replace_config(next)?;
        Ok(Outcome::notice(format!("Doc template '{name}' saved")))
    }

    fn delete_doc_template(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let before = self.config.doc_templates.len();
        self.config
            .doc_templates
            .retain(|template| template.id != id);
        if self.config.doc_templates.len() == before {
            return Err(EngineError::InvalidTask(format!(
                "Doc template '{id}' was not found"
            )));
        }
        self.save_config()?;
        Ok(Outcome::notice("Doc template deleted"))
    }

    fn create_doc_from_template(
        &mut self,
        template_id: &str,
        parent: Option<String>,
    ) -> Result<Outcome, EngineError> {
        let template = self
            .config
            .doc_templates
            .iter()
            .find(|template| template.id == template_id)
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidTask(format!("Doc template '{template_id}' was not found"))
            })?;
        let title = if template.title.trim().is_empty() {
            template.name.clone()
        } else {
            template.title.clone()
        };
        let mut id = doc_id_for(&title);
        let mut suffix = 2;
        while self.docs.iter().any(|doc| doc.id == id) {
            id = format!("{}-{suffix}", doc_id_for(&title));
            suffix += 1;
        }
        let mut doc = Doc::new(id, title);
        doc.body = template.body;
        doc.tags = template.tags;
        doc.wiki = template.wiki;
        doc.icon = template.icon;
        doc.parent = parent.filter(|parent| !parent.trim().is_empty());
        self.write_doc(&doc)?;
        let id = doc.id.clone();
        self.docs.push(doc);
        self.docs
            .sort_by_key(|doc| std::cmp::Reverse(doc.updated_at));
        Ok(Outcome::doc(id))
    }

    fn delete_doc(&mut self, id: &str) -> Result<Outcome, EngineError> {
        let Some(index) = self.docs.iter().position(|doc| doc.id == id) else {
            return Ok(Outcome::none());
        };
        self.docs.remove(index);
        let reparented: Vec<Doc> = self
            .docs
            .iter_mut()
            .filter_map(|doc| {
                if doc.parent.as_deref() == Some(id) {
                    doc.parent = None;
                    Some(doc.clone())
                } else {
                    None
                }
            })
            .collect();
        for doc in reparented {
            let _ = self.write_doc(&doc);
        }
        self.delete_doc_file(id)?;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(dir) = self.docs_root() {
            // The page is gone, so its snapshots have nothing left to restore.
            let _ = crate::doc_history::clear(&dir, id);
        }
        Ok(Outcome::notice("Doc deleted"))
    }

    fn write_doc(&self, doc: &Doc) -> Result<(), EngineError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = doc;
            Ok(())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = self.docs_root().ok_or(EngineError::NoWorkspace)?;
            std::fs::create_dir_all(&dir).map_err(|err| {
                EngineError::InvalidTask(format!("Could not create Docs folder: {err}"))
            })?;
            let path = dir.join(format!("{}.md", doc.id));
            crate::doc_history::write_atomic(&path, &serialize_doc(doc))
                .map_err(|err| EngineError::InvalidTask(format!("Could not write Doc: {err}")))
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn docs_root(&self) -> Option<PathBuf> {
        self.workspace
            .as_ref()
            .and_then(|workspace| workspace.root.as_deref())
            .map(|root| root.join("tasks").join(".maham-docs"))
    }

    fn delete_doc_file(&self, id: &str) -> Result<(), EngineError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = id;
            Ok(())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = self
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.root.as_deref())
                .ok_or(EngineError::NoWorkspace)?;
            let path = root
                .join("tasks")
                .join(".maham-docs")
                .join(format!("{id}.md"));
            match std::fs::remove_file(path) {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(EngineError::InvalidTask(format!(
                    "Could not delete Doc: {err}"
                ))),
            }
        }
    }

    fn create_goal(&mut self, name: String) -> Result<Outcome, EngineError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(EngineError::InvalidTask(
                "A Goal name cannot be empty".to_owned(),
            ));
        }
        let id = format!(
            "g{}-{}",
            Utc::now().timestamp_millis(),
            crate::model::slugify(name)
        );
        let goal = Goal::new(id, name);
        self.goals.push(goal.clone());
        self.save_goals()?;
        Ok(Outcome::goal(goal.id))
    }

    fn update_goal(&mut self, id: &str, patch: GoalPatch) -> Result<Outcome, EngineError> {
        let index = self
            .goals
            .iter()
            .position(|goal| goal.id == id)
            .ok_or_else(|| EngineError::TaskNotFound(id.to_owned()))?;
        let mut goal = self.goals[index].clone();
        if let Some(name) = patch.name {
            let name = name.trim().to_owned();
            if name.is_empty() {
                return Err(EngineError::InvalidTask(
                    "A Goal name cannot be empty".to_owned(),
                ));
            }
            goal.name = name;
        }
        if let Some(description) = patch.description {
            goal.description = description;
        }
        if let Some(owner) = patch.owner {
            goal.owner = owner.filter(|owner| !owner.trim().is_empty());
        }
        if let Some(folder) = patch.folder {
            goal.folder = folder
                .map(|folder| folder.trim().to_owned())
                .filter(|folder| !folder.is_empty());
        }
        if let Some(parent) = patch.parent {
            let parent = parent
                .map(|parent| parent.trim().to_owned())
                .filter(|parent| !parent.is_empty());
            if let Some(parent_id) = &parent {
                if parent_id == id {
                    return Err(EngineError::InvalidTask(
                        "A goal cannot be its own parent".to_owned(),
                    ));
                }
                let mut cursor = Some(parent_id.clone());
                let mut depth = 0;
                while let Some(current) = cursor {
                    if current == id {
                        return Err(EngineError::InvalidTask(
                            "A goal cannot be nested inside its own sub-goal".to_owned(),
                        ));
                    }
                    if depth > 64 {
                        break;
                    }
                    cursor = self
                        .goals
                        .iter()
                        .find(|goal| goal.id == current)
                        .and_then(|goal| goal.parent.clone());
                    depth += 1;
                }
            }
            goal.parent = parent;
        }
        if let Some(start) = patch.start_date {
            goal.start_date = start;
        }
        if let Some(due) = patch.due_date {
            goal.due_date = due;
        }
        if let Some(archived) = patch.archived {
            goal.archived = archived;
        }
        goal.updated_at = Utc::now();
        self.goals[index] = goal;
        self.save_goals()?;
        Ok(Outcome::goal(id.to_owned()))
    }

    fn delete_goal(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.goals.retain(|goal| goal.id != id);
        for goal in &mut self.goals {
            if goal.parent.as_deref() == Some(id) {
                goal.parent = None;
            }
        }
        self.save_goals()?;
        Ok(Outcome::notice("Goal deleted"))
    }

    fn add_goal_target(
        &mut self,
        goal_id: &str,
        name: String,
        target: f64,
    ) -> Result<Outcome, EngineError> {
        let index = self
            .goals
            .iter()
            .position(|goal| goal.id == goal_id)
            .ok_or_else(|| EngineError::TaskNotFound(goal_id.to_owned()))?;
        let target = GoalTarget::new(name, target.max(1.0));
        self.goals[index].targets.push(target);
        self.goals[index].updated_at = Utc::now();
        self.save_goals()?;
        Ok(Outcome::goal(goal_id.to_owned()))
    }

    fn set_goal_target(
        &mut self,
        goal_id: &str,
        target_id: &str,
        current: f64,
    ) -> Result<Outcome, EngineError> {
        let index = self
            .goals
            .iter()
            .position(|goal| goal.id == goal_id)
            .ok_or_else(|| EngineError::TaskNotFound(goal_id.to_owned()))?;
        let Some(target) = self.goals[index]
            .targets
            .iter_mut()
            .find(|target| target.id == target_id)
        else {
            return Ok(Outcome::none());
        };
        target.current = current.max(0.0);
        self.goals[index].updated_at = Utc::now();
        self.save_goals()?;
        Ok(Outcome::goal(goal_id.to_owned()))
    }

    fn set_goal_targets(
        &mut self,
        goal_id: &str,
        targets: Vec<GoalTarget>,
    ) -> Result<Outcome, EngineError> {
        let index = self
            .goals
            .iter()
            .position(|goal| goal.id == goal_id)
            .ok_or_else(|| EngineError::TaskNotFound(goal_id.to_owned()))?;
        let mut seen = std::collections::BTreeSet::new();
        let mut normalized = Vec::new();
        for mut target in targets {
            target.name = target.name.trim().to_owned();
            if target.name.is_empty() {
                continue;
            }
            target.target = target.target.max(1.0);
            target.start = if target.start.is_finite() {
                target.start
            } else {
                0.0
            };
            target.current = if target.current.is_finite() {
                target.current.max(0.0)
            } else {
                0.0
            };
            target.linked_list = target
                .linked_list
                .map(|list| list.trim().to_owned())
                .filter(|list| !list.is_empty());
            if target.kind == GoalTargetKind::Boolean {
                target.target = 1.0;
                target.current = if target.current >= 1.0 { 1.0 } else { 0.0 };
            }
            target.id = target.id.trim().to_owned();
            if target.id.is_empty() || !seen.insert(target.id.clone()) {
                target.id = GoalTarget::new(&target.name, target.target).id;
                seen.insert(target.id.clone());
            }
            normalized.push(target);
        }
        self.goals[index].targets = normalized;
        self.goals[index].updated_at = Utc::now();
        self.save_goals()?;
        Ok(Outcome::goal(goal_id.to_owned()))
    }

    fn add_goal_update(&mut self, goal_id: &str, text: String) -> Result<Outcome, EngineError> {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return Err(EngineError::InvalidTask(
                "A goal update cannot be empty".to_owned(),
            ));
        }
        let index = self
            .goals
            .iter()
            .position(|goal| goal.id == goal_id)
            .ok_or_else(|| EngineError::TaskNotFound(goal_id.to_owned()))?;
        let progress = {
            let goal = &self.goals[index];
            self.goal_progress(goal)
        };
        let author = self
            .current_person()
            .map(|person| person.name.clone())
            .unwrap_or_else(|| "You".to_owned());
        let update = GoalUpdate::new(text, author, progress);
        self.goals[index].updates.push(update);
        self.goals[index].updated_at = Utc::now();
        self.save_goals()?;
        Ok(Outcome::goal(goal_id.to_owned()))
    }

    fn delete_goal_update(
        &mut self,
        goal_id: &str,
        update_id: &str,
    ) -> Result<Outcome, EngineError> {
        let index = self
            .goals
            .iter()
            .position(|goal| goal.id == goal_id)
            .ok_or_else(|| EngineError::TaskNotFound(goal_id.to_owned()))?;
        let before = self.goals[index].updates.len();
        self.goals[index]
            .updates
            .retain(|update| update.id != update_id);
        if self.goals[index].updates.len() != before {
            self.goals[index].updated_at = Utc::now();
            self.save_goals()?;
        }
        Ok(Outcome::goal(goal_id.to_owned()))
    }

    fn save_goals(&self) -> Result<(), EngineError> {
        #[cfg(target_arch = "wasm32")]
        {
            Ok(())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = self
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.root.as_deref())
                .ok_or(EngineError::NoWorkspace)?;
            let path = root.join("tasks").join(".maham-goals.yaml");
            let text = serde_yaml_ng::to_string(&self.goals).map_err(|err| {
                EngineError::InvalidTask(format!("Could not serialize Goals: {err}"))
            })?;
            std::fs::write(path, text)
                .map_err(|err| EngineError::InvalidTask(format!("Could not save Goals: {err}")))
        }
    }

    fn create_subtask(&mut self, parent: &str, title: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let parent_task = self
            .tasks
            .iter()
            .find(|task| task.key() == parent)
            .cloned()
            .ok_or_else(|| EngineError::TaskNotFound(parent.to_owned()))?;
        let title = title.trim();
        validate_title(title)?;

        let today = self.today();
        let base = self.task_id_with_prefix(title, parent_task.list.as_deref(), today);
        let mut id = base.clone();
        let mut suffix = 2;
        while self
            .tasks
            .iter()
            .any(|task| task.list == parent_task.list && task.id == id)
        {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }

        let mut task = Task::new(id, title, Utc::now());
        task.status = parent_task.status.clone();
        task.list = parent_task.list.clone();
        task.parent = Some(parent_task.key());
        apply_field_defaults(&self.config.fields, &mut task);
        task.activity
            .push(ActivityEntry::new("created", "created this subtask"));
        let key = task.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks.push(task);
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        Ok(Outcome::created(key))
    }

    fn set_dependencies(
        &mut self,
        key: &str,
        waiting_on: Vec<TaskKey>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut seen = std::collections::BTreeSet::new();
        let mut next = Vec::new();
        for dependency in waiting_on {
            let dependency = dependency.trim().to_owned();
            if dependency.is_empty() {
                continue;
            }
            if dependency == key {
                return Err(EngineError::SelfDependency);
            }
            if !seen.insert(dependency.clone()) {
                continue;
            }
            // Dangling ids are kept: files can be edited outside Maham, and the
            // dependency may reappear when the missing task is restored.
            if self.dependency_chain_reaches(&dependency, key) {
                return Err(EngineError::DependencyCycle(dependency));
            }
            next.push(dependency);
        }
        let mut task = self.tasks[index].clone();
        task.waiting_on = next;
        let key = task.key();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key))
    }

    fn set_related(&mut self, key: &str, related: Vec<TaskKey>) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut seen = std::collections::BTreeSet::new();
        let mut next = Vec::new();
        for related_key in related {
            let related_key = related_key.trim().to_owned();
            if related_key.is_empty() {
                continue;
            }
            if related_key == key {
                return Err(EngineError::InvalidTask(
                    "A task cannot be related to itself".to_owned(),
                ));
            }
            if seen.insert(related_key.clone()) {
                next.push(related_key);
            }
        }
        let mut task = self.tasks[index].clone();
        task.related = next;
        let key = task.key();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key))
    }
    /// Dangling links are skipped, so an imported file cannot fake a cycle.
    fn dependency_chain_reaches(&self, from: &str, target: &str) -> bool {
        let mut pending = vec![from.to_owned()];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(current) = pending.pop() {
            if current == target {
                return true;
            }
            if !seen.insert(current.clone()) {
                continue;
            }
            if let Some(task) = self.task(&current) {
                pending.extend(task.waiting_on.iter().cloned());
            }
        }
        false
    }

    fn duplicate_task(&mut self, key: &str) -> Result<Outcome, EngineError> {
        self.duplicate_task_with_options(key, DuplicateOptions::default())
    }

    fn merge_tasks(
        &mut self,
        source_key: &str,
        target_key: &str,
        options: MergeOptions,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        if source_key == target_key {
            return Err(EngineError::InvalidTask(
                "A task cannot be merged into itself".to_owned(),
            ));
        }
        let source_index = self
            .tasks
            .iter()
            .position(|task| task.key() == source_key)
            .ok_or_else(|| EngineError::TaskNotFound(source_key.to_owned()))?;
        let target_index = self
            .tasks
            .iter()
            .position(|task| task.key() == target_key)
            .ok_or_else(|| EngineError::TaskNotFound(target_key.to_owned()))?;
        let source = self.tasks[source_index].clone();
        let mut target = self.tasks[target_index].clone();

        target.tags =
            crate::model::normalize_tags(target.tags.iter().chain(source.tags.iter()).cloned());
        target.assignees = crate::model::normalize_assignees(
            target
                .assignees
                .iter()
                .chain(source.assignees.iter())
                .cloned(),
        );
        target.watchers = crate::model::normalize_assignees(
            target
                .watchers
                .iter()
                .chain(source.watchers.iter())
                .cloned(),
        );
        if options.comments {
            target.comments.extend(source.comments.iter().cloned());
        }
        if options.attachments {
            for attachment in &source.attachments {
                if !target
                    .attachments
                    .iter()
                    .any(|existing| existing.path == attachment.path)
                {
                    target.attachments.push(attachment.clone());
                }
            }
        }
        if options.checklists {
            target.checklists.extend(source.checklists.iter().cloned());
        }
        for (field, value) in &source.fields {
            if options.source_fields_win || !target.fields.contains_key(field) {
                target.fields.insert(field.clone(), value.clone());
            }
        }
        if options.time {
            target
                .time_entries
                .extend(source.time_entries.iter().cloned());
        }
        if options.body && !source.body.trim().is_empty() {
            if !target.body.trim().is_empty() {
                target.body.push_str("\n\n---\n\n");
            }
            target.body.push_str(source.body.trim_end());
        }
        if target.cover.is_none() {
            target.cover = source.cover.clone();
            target.cover_position = source.cover_position;
        }
        for dependency in source.waiting_on.iter().chain(source.related.iter()) {
            if dependency != source_key && dependency != target_key {
                if source.waiting_on.contains(dependency) {
                    if !target.waiting_on.contains(dependency) {
                        target.waiting_on.push(dependency.clone());
                    }
                } else if !target.related.contains(dependency) {
                    target.related.push(dependency.clone());
                }
            }
        }
        target.activity.push(ActivityEntry::new(
            "merged",
            format!("merged \"{}\" into this task", source.title),
        ));
        let target_key = target.key();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&target)?;
        self.tasks[target_index] = target;

        let children: Vec<String> = self
            .tasks
            .iter()
            .filter(|task| task.parent.as_deref() == Some(source_key))
            .map(|task| task.key())
            .collect();
        for child in children {
            let Some(index) = self.tasks.iter().position(|task| task.key() == child) else {
                continue;
            };
            let mut task = self.tasks[index].clone();
            task.parent = Some(target_key.clone());
            task.activity.push(ActivityEntry::new(
                "parent",
                format!("moved under \"{}\" after a merge", target_key),
            ));
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.write_task(&task)?;
            self.tasks[index] = task;
        }

        self.delete_task(source_key)?;
        Ok(Outcome::updated(target_key))
    }

    fn duplicate_task_with_options(
        &mut self,
        key: &str,
        options: DuplicateOptions,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let source = self
            .tasks
            .iter()
            .find(|task| task.key() == key)
            .cloned()
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let destination = match &options.destination_list {
            Some(list) => self.canonical_list(Some(list.clone()))?,
            None => source.list.clone(),
        };

        // The first entry is always the source task. Descendants are appended
        // breadth-first so every copied parent is already in the set.
        let mut originals = vec![source.clone()];
        if options.include_subtasks {
            let mut seen = std::collections::BTreeSet::new();
            seen.insert(source.key());
            let mut cursor = 0;
            while cursor < originals.len() {
                let parent_key = originals[cursor].key();
                for task in &self.tasks {
                    if task.parent.as_deref() == Some(parent_key.as_str())
                        && seen.insert(task.key())
                    {
                        originals.push(task.clone());
                    }
                }
                cursor += 1;
            }
        }

        let today = self.today();
        let mut used: std::collections::BTreeSet<(Option<String>, String)> = self
            .tasks
            .iter()
            .map(|task| (task.list.clone(), task.id.clone()))
            .collect();
        let mut id_map = BTreeMap::new();
        let mut new_ids = Vec::with_capacity(originals.len());
        for original in &originals {
            let base = self.task_id_with_prefix(&original.title, destination.as_deref(), today);
            let mut id = base.clone();
            let mut suffix = 2;
            while used.contains(&(destination.clone(), id.clone())) {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
            used.insert((destination.clone(), id.clone()));
            id_map.insert(original.key(), task_key(destination.as_deref(), &id));
            new_ids.push(id);
        }

        let mut copies = Vec::with_capacity(originals.len());
        for (index, original) in originals.iter().enumerate() {
            let mut copy = original.clone();
            copy.id = new_ids[index].clone();
            copy.list = destination.clone();
            copy.parent = if index == 0 {
                // A copied child keeps its place under the same parent. Moving
                // the copy to another list makes it top-level there, because
                // the original parent does not live in that list.
                if destination == source.list {
                    original.parent.clone()
                } else {
                    None
                }
            } else {
                original
                    .parent
                    .as_ref()
                    .and_then(|parent| id_map.get(parent))
                    .cloned()
            };
            // Dependencies to tasks outside the copied set are dropped rather
            // than pointing at the originals, which would be surprising for a
            // copy that is meant to stand alone.
            copy.waiting_on = original
                .waiting_on
                .iter()
                .filter_map(|dependency| id_map.get(dependency))
                .cloned()
                .collect();
            copy.created_at = Utc::now();
            copy.archived = false;
            copy.related.clear();
            if !options.include_comments {
                copy.comments.clear();
            }
            if !options.include_checklists {
                copy.checklists.clear();
            }
            if !options.include_fields {
                copy.fields.clear();
            }
            if !options.include_time {
                copy.time_entries.clear();
            }
            if !options.include_attachments {
                copy.attachments.clear();
                copy.cover = None;
            }
            copy.activity.clear();
            copy.activity.push(ActivityEntry::new(
                "created",
                if index == 0 {
                    "created this task"
                } else {
                    "created this subtask"
                },
            ));
            copies.push(copy);
        }

        let mut saved_assets = Vec::new();
        if options.include_attachments {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            for copy in &mut copies {
                if let Err(error) = copy_task_assets(store.as_mut(), copy, &mut saved_assets) {
                    for asset in &saved_assets {
                        let _ = store.delete_asset(asset);
                    }
                    return Err(error);
                }
            }
        }

        // Write subtasks first and the copied task last. If any write fails,
        // remove the files and assets created so far so no partial copy is
        // left behind.
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        let root_key = copies[0].key();
        let mut written = Vec::new();
        let mut write_error = None;
        for copy in copies.iter().skip(1) {
            if let Err(err) = store.write_task(copy) {
                write_error = Some(EngineError::from(err));
                break;
            }
            written.push(copy.key());
        }
        if write_error.is_none() {
            if let Err(err) = store.write_task(&copies[0]) {
                write_error = Some(EngineError::from(err));
            } else {
                written.push(root_key.clone());
            }
        }
        if let Some(error) = write_error {
            for written_key in &written {
                let _ = store.delete_task(written_key);
            }
            for asset in &saved_assets {
                let _ = store.delete_asset(asset);
            }
            return Err(error);
        }

        self.tasks.extend(copies);
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        Ok(Outcome::created(root_key))
    }

    fn spawn_recurring_occurrence(
        &mut self,
        source: &Task,
    ) -> Result<Option<TaskKey>, EngineError> {
        let Some(rule) = source.recurrence.clone() else {
            return Ok(None);
        };
        let Some(due) = source.due_date else {
            return Ok(None);
        };
        let next_due = rule.next_due(due);
        self.require_store()?;
        let base = self.task_id_with_prefix(&source.title, source.list.as_deref(), next_due);
        let mut id = base.clone();
        let mut suffix = 2;
        while self
            .tasks
            .iter()
            .any(|task| task.list == source.list && task.id == id)
        {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }

        let mut copy = source.clone();
        copy.id = id;
        copy.due_date = Some(next_due);
        copy.created_at = Utc::now();
        copy.archived = false;
        copy.order = None;
        copy.comments.clear();
        copy.time_entries.clear();
        copy.waiting_on.clear();
        copy.related.clear();
        copy.activity.clear();
        copy.activity.push(ActivityEntry::new(
            "created",
            format!(
                "created the next occurrence due {}",
                next_due.format("%b %-d, %Y")
            ),
        ));
        for checklist in &mut copy.checklists {
            for item in &mut checklist.items {
                item.done = false;
            }
        }
        for reminder in &mut copy.reminders {
            reminder.fired = false;
        }
        copy.reminders.retain(|reminder| reminder.at.is_none());
        copy.status = self
            .config
            .default_status_for_list(copy.list.as_deref())
            .id
            .clone();
        let key = copy.key();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&copy)?;
        self.tasks.push(copy);
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        Ok(Some(key))
    }

    fn set_task_archived(&mut self, key: &str, archived: bool) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        task.archived = archived;
        let key = task.key();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        Ok(Outcome::updated(key))
    }

    fn set_task_parent(
        &mut self,
        key: &str,
        parent: Option<TaskKey>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        if parent.as_deref() == Some(key) {
            return Err(EngineError::InvalidTask(
                "A task cannot be its own parent".to_owned(),
            ));
        }
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        if let Some(parent_key) = &parent {
            if !self.tasks.iter().any(|task| task.key() == *parent_key) {
                return Err(EngineError::TaskNotFound(parent_key.clone()));
            }
            // Walk up from the chosen parent to reject cycles.
            let mut cursor = Some(parent_key.clone());
            while let Some(current) = cursor {
                if current == key {
                    return Err(EngineError::InvalidTask(
                        "That parent would create a cycle".to_owned(),
                    ));
                }
                cursor = self
                    .tasks
                    .iter()
                    .find(|task| task.key() == current)
                    .and_then(|task| task.parent.clone());
            }
        }
        let mut task = self.tasks[index].clone();
        task.parent = parent;
        let key = task.key();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key))
    }

    fn attach_file(
        &mut self,
        task_key: &str,
        path: &std::path::Path,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (task_key, path);
            return Err(EngineError::UnsupportedOnWeb);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let bytes = std::fs::read(path).map_err(|err| {
                EngineError::InvalidTask(format!("Could not read {}: {err}", path.display()))
            })?;
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("file")
                .to_owned();
            let index = self
                .tasks
                .iter()
                .position(|task| task.key() == task_key)
                .ok_or_else(|| EngineError::TaskNotFound(task_key.to_owned()))?;
            let mut task = self.tasks[index].clone();
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            let stored = store.save_asset(&name, &bytes)?;
            task.attachments
                .push(Attachment::new(name, stored, bytes.len() as u64));
            task.activity
                .push(ActivityEntry::new("attachment", "attached a file"));
            let key = task.key();
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.write_task(&task)?;
            self.tasks[index] = task;
            Ok(Outcome::updated(key))
        }
    }

    fn attach_bytes(
        &mut self,
        task_key: &str,
        name: &str,
        bytes: &[u8],
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim();
        let name = if name.is_empty() {
            "pasted-image.png"
        } else {
            name
        };
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == task_key)
            .ok_or_else(|| EngineError::TaskNotFound(task_key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let previous = task.clone();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        let stored = store.save_asset(name, bytes)?;
        task.attachments
            .push(Attachment::new(name.to_owned(), stored, bytes.len() as u64));
        task.activity
            .push(ActivityEntry::new("attachment", "attached a pasted image"));
        let key = task.key();
        self.remember_undo(previous);
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key))
    }

    fn export_attachments(&mut self, task_key: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = task_key;
            return Err(EngineError::UnsupportedOnWeb);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let task = self
                .task(task_key)
                .cloned()
                .ok_or_else(|| EngineError::TaskNotFound(task_key.to_owned()))?;
            if task.attachments.is_empty() {
                return Err(EngineError::InvalidTask(
                    "This task has no attachments to export".to_owned(),
                ));
            }
            let root = self
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.root.clone())
                .ok_or_else(|| {
                    EngineError::InvalidTask(
                        "Attachment export needs a local workspace folder".to_owned(),
                    )
                })?;
            let folder_name = task.key().replace(['/', '\\'], "-");
            let destination = root.join("exports").join(folder_name);
            std::fs::create_dir_all(&destination).map_err(|err| {
                EngineError::InvalidTask(format!(
                    "Could not create {}: {err}",
                    destination.display()
                ))
            })?;
            let mut written = 0usize;
            for (index, attachment) in task.attachments.iter().enumerate() {
                let bytes = self
                    .store
                    .as_ref()
                    .ok_or(EngineError::NoWorkspace)?
                    .read_asset(&attachment.path)?;
                let file_name = std::path::Path::new(&attachment.name)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .filter(|name| !name.trim().is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("attachment-{}", index + 1));
                let target = destination.join(format!("{:02}-{file_name}", index + 1));
                std::fs::write(&target, bytes).map_err(|err| {
                    EngineError::InvalidTask(format!("Could not write {}: {err}", target.display()))
                })?;
                written += 1;
            }
            Ok(Outcome::notice(format!(
                "Exported {written} attachments to {}",
                destination.display()
            )))
        }
    }

    fn remove_attachment(
        &mut self,
        task_key: &str,
        attachment_id: &str,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == task_key)
            .ok_or_else(|| EngineError::TaskNotFound(task_key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let Some(removed) = task
            .attachments
            .iter()
            .find(|item| item.id == attachment_id)
            .cloned()
        else {
            return Err(EngineError::InvalidTask(
                "Attachment was not found".to_owned(),
            ));
        };
        task.attachments.retain(|item| item.id != attachment_id);
        if task.cover.as_deref() == Some(removed.path.as_str()) {
            task.cover = None;
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        let _ = store.delete_asset(&removed.path);
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::notice("Attachment removed"))
    }

    fn set_cover(&mut self, task_key: &str, cover: Option<String>) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == task_key)
            .ok_or_else(|| EngineError::TaskNotFound(task_key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        task.cover = cover.filter(|cover| !cover.trim().is_empty());
        let key = task.key();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key))
    }

    /// Reads an attachment's bytes for preview/download.
    pub fn read_asset(&self, path: &str) -> Result<Vec<u8>, EngineError> {
        let store = self.store.as_ref().ok_or(EngineError::NoWorkspace)?;
        Ok(store.read_asset(path)?)
    }

    /// Paths of the files stored under `.maham/assets/`, sorted for display.
    pub fn list_assets(&self) -> Result<Vec<String>, EngineError> {
        let store = self.store.as_ref().ok_or(EngineError::NoWorkspace)?;
        Ok(store.list_assets()?)
    }

    /// Size of a stored asset without reading its bytes into memory.
    pub fn asset_size(&self, path: &str) -> Result<u64, EngineError> {
        let store = self.store.as_ref().ok_or(EngineError::NoWorkspace)?;
        Ok(store.asset_size(path)?)
    }

    fn start_timer(&mut self, key: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        if self.tasks[index].running_time_entry().is_some() {
            return Ok(Outcome::notice("The timer is already running"));
        }
        let now = Utc::now();
        // ClickUp allows one running timer at a time across the workspace.
        let running: Vec<usize> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| task.running_time_entry().is_some())
            .map(|(index, _)| index)
            .collect();
        for index in running {
            let mut task = self.tasks[index].clone();
            if let Some(entry) = task
                .time_entries
                .iter_mut()
                .find(|entry| entry.is_running())
            {
                entry.stop(now);
            }
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.write_task(&task)?;
            self.tasks[index] = task;
        }

        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        task.time_entries
            .push(crate::model::TimeEntry::running(now));
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::notice("Timer started"))
    }

    fn stop_timer(&mut self, key: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let Some(entry) = task
            .time_entries
            .iter_mut()
            .find(|entry| entry.is_running())
        else {
            return Err(EngineError::InvalidTask(
                "No timer is running for this task".to_owned(),
            ));
        };
        entry.stop(Utc::now());
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::notice("Timer stopped"))
    }

    fn add_time_entry(
        &mut self,
        key: &str,
        start: DateTime<Utc>,
        duration: u64,
        description: String,
        billable: bool,
        tags: Vec<String>,
    ) -> Result<Outcome, EngineError> {
        if duration == 0 {
            return Err(EngineError::InvalidTask(
                "Tracked time must be longer than zero".to_owned(),
            ));
        }
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let mut entry = crate::model::TimeEntry::manual(start, duration);
        entry.description = description.trim().to_owned();
        entry.billable = billable;
        entry.tags = crate::model::normalize_tags(tags);
        task.time_entries.push(entry);
        task.activity.push(ActivityEntry::new(
            "time",
            format!("logged {}", crate::model::format_duration(duration)),
        ));
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::notice("Time entry added"))
    }

    #[allow(clippy::too_many_arguments)]
    fn update_time_entry(
        &mut self,
        key: &str,
        entry_id: &str,
        start: DateTime<Utc>,
        duration: u64,
        description: String,
        billable: bool,
        tags: Vec<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let Some(entry) = task
            .time_entries
            .iter_mut()
            .find(|entry| entry.id == entry_id)
        else {
            return Err(EngineError::InvalidTask(
                "That time entry no longer exists".to_owned(),
            ));
        };
        entry.description = description.trim().to_owned();
        entry.billable = billable;
        entry.tags = crate::model::normalize_tags(tags);
        if !entry.is_running() && duration > 0 {
            entry.start = start;
            entry.duration = duration;
            entry.end = Some(start + chrono::Duration::seconds(duration as i64));
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::notice("Time entry updated"))
    }

    fn delete_time_entry(&mut self, key: &str, entry_id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let before = task.time_entries.len();
        task.time_entries.retain(|entry| entry.id != entry_id);
        if task.time_entries.len() == before {
            return Err(EngineError::InvalidTask(
                "That time entry no longer exists".to_owned(),
            ));
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::notice("Time entry deleted"))
    }

    /// The task and entry for the single running timer, if any.
    pub fn running_timer(&self) -> Option<(&Task, &crate::model::TimeEntry)> {
        self.tasks
            .iter()
            .find_map(|task| task.running_time_entry().map(|entry| (task, entry)))
    }

    /// Tracked time on a task plus all of its descendants.
    pub fn tracked_seconds_with_subtasks(&self, key: &str) -> u64 {
        let mut total = self.task(key).map_or(0, Task::tracked_seconds);
        for child in self
            .tasks
            .iter()
            .filter(|task| task.parent.as_deref() == Some(key))
        {
            total += self.tracked_seconds_with_subtasks(&child.key());
        }
        total
    }

    /// Tasks that cannot be completed until `key` is done. A dangling key has
    /// no real task, so no dependency can resolve to it.
    pub fn blocking(&self, key: &str) -> Vec<&Task> {
        if self.task(key).is_none() {
            return Vec::new();
        }
        self.tasks
            .iter()
            .filter(|task| task.waiting_on.iter().any(|dependency| dependency == key))
            .collect()
    }

    /// Tasks that directly or transitively wait on `key`.
    ///
    /// The set is derived from `waiting_on` links, so it stays correct when a
    /// file is edited outside Maham. Dangling links are ignored and cycles in
    /// imported files cannot loop forever.
    pub fn dependent_tasks(&self, key: &str) -> Vec<&Task> {
        if self.task(key).is_none() {
            return Vec::new();
        }
        let mut queue: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|task| task.waiting_on.iter().any(|dependency| dependency == key))
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        let mut found = Vec::new();
        let mut cursor = 0;
        while cursor < queue.len() {
            let task = queue[cursor];
            cursor += 1;
            let task_key = task.key();
            if task_key == key || !seen.insert(task_key.clone()) {
                continue;
            }
            found.push(task);
            for candidate in &self.tasks {
                if candidate
                    .waiting_on
                    .iter()
                    .any(|dependency| dependency == &task_key)
                {
                    queue.push(candidate);
                }
            }
        }
        found
    }

    /// Dependents that can be shifted immediately because they have a due
    /// date. Tasks without dates are skipped and stay put.
    pub fn reschedule_targets(&self, key: &str) -> Vec<&Task> {
        self.dependent_tasks(key)
            .into_iter()
            .filter(|task| task.due_date.is_some())
            .collect()
    }

    /// Dependency links whose task no longer exists. These stay in the file so
    /// an externally moved or restored task can reconnect later.
    pub fn unresolved_dependencies(&self, key: &str) -> usize {
        self.task(key).map_or(0, |task| {
            task.waiting_on
                .iter()
                .filter(|dependency| self.task(dependency).is_none())
                .count()
        })
    }

    /// Unresolved work that closing `key` would leave behind.
    pub fn completion_warnings(&self, key: &str) -> CompletionWarnings {
        let Some(task) = self.task(key) else {
            return CompletionWarnings::default();
        };
        let open_subtasks = self
            .tasks
            .iter()
            .filter(|candidate| candidate.parent.as_deref() == Some(key) && !candidate.is_done())
            .count();
        let open_checklist_items = task
            .checklists
            .iter()
            .flat_map(|checklist| &checklist.items)
            .filter(|item| !item.done)
            .count();
        let unfinished_dependencies = task
            .waiting_on
            .iter()
            .filter(|dependency| {
                self.task(dependency)
                    .is_some_and(|dependency| !dependency.is_done())
            })
            .count();
        let missing_fields = self
            .config
            .required_fields_for_list(task.list.as_deref())
            .iter()
            .filter(|field| {
                task.fields.get(**field).is_none_or(|value| match value {
                    FieldValue::Text(text) => text.trim().is_empty(),
                    FieldValue::List(values) => values.is_empty(),
                    FieldValue::Number(_) | FieldValue::Bool(_) => false,
                })
            })
            .count();
        CompletionWarnings {
            open_subtasks,
            open_checklist_items,
            unfinished_dependencies,
            missing_fields,
        }
    }

    /// The status a checkbox toggle would apply, using the same catalogue as
    /// [`Command::ToggleStatus`]. `None` when the task is missing.
    pub fn toggle_target_status(&self, key: &str) -> Option<StatusDef> {
        let task = self.task(key)?;
        let statuses = self.config.statuses_for_list(task.list.as_deref());
        let target = if task.is_done() {
            statuses
                .iter()
                .find(|status| status.kind == Status::Todo)
                .or_else(|| {
                    statuses
                        .iter()
                        .find(|status| status.kind == Status::InProgress)
                })
                .or_else(|| statuses.iter().find(|status| status.id != task.status))
                .unwrap_or_else(|| self.config.default_status_for_list(task.list.as_deref()))
        } else {
            statuses
                .iter()
                .find(|status| status.kind == Status::Done)
                .or_else(|| statuses.iter().find(|status| status.id != task.status))
                .unwrap_or_else(|| self.config.default_status_for_list(task.list.as_deref()))
        };
        Some(target.clone())
    }

    /// Resolves a status id or display name for a task's list catalogue.
    pub fn status_definition(&self, list: Option<&str>, requested: &str) -> Option<&StatusDef> {
        let requested = requested.trim();
        let canonical = crate::model::canonical_status_key(requested);
        self.config.statuses_for_list(list).iter().find(|status| {
            status.id == requested
                || status.id.eq_ignore_ascii_case(requested)
                || status.name.eq_ignore_ascii_case(requested)
                || status.id == canonical
        })
    }

    fn update_task(&mut self, key: &str, patch: TaskPatch) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;

        let mut task = self.tasks[index].clone();
        let previous = task.clone();
        let was_done = task.is_done();
        task.apply_patch(&patch);
        validate_title(&task.title)?;
        if patch.task_type.is_some()
            && !self
                .config
                .task_types
                .iter()
                .any(|task_type| task_type.id.eq_ignore_ascii_case(&task.task_type))
        {
            return Err(EngineError::InvalidTask(format!(
                "Unknown task type \"{}\"",
                task.task_type
            )));
        }
        if patch.assignees.is_some() {
            for person in task.assignees.clone() {
                if !task
                    .watchers
                    .iter()
                    .any(|watcher| watcher.eq_ignore_ascii_case(&person))
                {
                    task.watchers.push(person);
                }
            }
        }
        if patch.status.is_some() {
            let requested = task.status.trim().to_owned();
            let status_def = self
                .status_definition(task.list.as_deref(), &requested)
                .cloned();
            match status_def {
                Some(status) => {
                    task.status = status.id;
                    task.status_kind = status.kind;
                    task.status_name = status.name;
                    task.status_color = status.color;
                }
                None => {
                    return Err(EngineError::InvalidTask(format!(
                        "Unknown status \"{}\"",
                        task.status
                    )))
                }
            }
        }
        let mut events = Vec::new();
        if previous.status != task.status {
            events.push(AutomationEvent::StatusChanged);
        }
        if previous.priority != task.priority {
            events.push(AutomationEvent::PriorityChanged);
        }
        if task.assignees.iter().any(|person| {
            !previous
                .assignees
                .iter()
                .any(|old| old.eq_ignore_ascii_case(person))
        }) {
            events.push(AutomationEvent::AssigneeAdded);
        }
        if previous.due_date.is_none() && task.due_date.is_some() {
            events.push(AutomationEvent::DueDateSet);
        }
        self.run_automations(&mut task, &events)?;
        let key = task.key();
        let recurring_occurrence =
            (!was_done && task.is_done() && task.recurrence.is_some() && task.due_date.is_some())
                .then(|| task.clone());

        self.remember_undo(previous);
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        if let Some(source) = recurring_occurrence {
            self.spawn_recurring_occurrence(&source)?;
        }
        Ok(Outcome::updated(key))
    }

    fn remember_undo(&mut self, task: Task) {
        self.undo_tasks.push(task);
        if self.undo_tasks.len() > 50 {
            self.undo_tasks.remove(0);
        }
        self.redo_tasks.clear();
    }

    fn undo_last_create(&mut self) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let Some(key) = self.last_created_key.take() else {
            return Ok(Outcome::notice("Nothing to undo"));
        };
        if self.task(&key).is_none() {
            self.last_created_trash = None;
            return Ok(Outcome::notice("The last created task is gone"));
        }
        self.delete_task(&key)?;
        self.last_created_trash = self.trash.first().map(|entry| entry.id.clone());
        Ok(Outcome::notice("Moved the last created task to the trash"))
    }

    fn redo_last_create(&mut self) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let Some(trash_id) = self.last_created_trash.take() else {
            return Ok(Outcome::notice("Nothing to redo"));
        };
        let outcome = self.restore_task(&trash_id)?;
        self.last_created_key = outcome.task.clone();
        Ok(outcome)
    }

    fn undo_task_edit(&mut self) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let Some(previous) = self.undo_tasks.pop() else {
            return Ok(Outcome::notice("Nothing to undo"));
        };
        let key = previous.key();
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key || task.id == previous.id)
            .ok_or_else(|| EngineError::TaskNotFound(key.clone()))?;
        let current = self.tasks[index].clone();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        if current.key() != key {
            store.move_task(&current.key(), &previous)?;
        } else {
            store.write_task(&previous)?;
        }
        self.tasks[index] = previous;
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        self.redo_tasks.push(current);
        let _ = self.execute(Command::SelectTask { key: Some(key) });
        Ok(Outcome::notice("Undid the last task edit"))
    }

    fn redo_task_edit(&mut self) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let Some(next) = self.redo_tasks.pop() else {
            return Ok(Outcome::notice("Nothing to redo"));
        };
        let key = next.key();
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key || task.id == next.id)
            .ok_or_else(|| EngineError::TaskNotFound(key.clone()))?;
        let current = self.tasks[index].clone();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        if current.key() != key {
            store.move_task(&current.key(), &next)?;
        } else {
            store.write_task(&next)?;
        }
        self.tasks[index] = next;
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        self.undo_tasks.push(current);
        let _ = self.execute(Command::SelectTask { key: Some(key) });
        Ok(Outcome::notice("Redid the task edit"))
    }

    fn task_index(&self, key: &str) -> Result<usize, EngineError> {
        self.tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))
    }

    /// Applies one edit to a checklist and writes the task back. Closures only
    /// touch the checklist they receive, so no caller can forget validation or
    /// the store write.
    fn edit_checklist<F>(
        &mut self,
        key: &str,
        checklist_id: &str,
        edit: F,
    ) -> Result<Outcome, EngineError>
    where
        F: FnOnce(&mut Checklist) -> Result<(), EngineError>,
    {
        self.require_store()?;
        let index = self.task_index(key)?;
        let mut task = self.tasks[index].clone();
        let previous = task.clone();
        let checklist = task
            .checklists
            .iter_mut()
            .find(|checklist| checklist.id == checklist_id)
            .ok_or_else(|| EngineError::ChecklistNotFound(checklist_id.to_owned()))?;
        edit(checklist)?;
        self.remember_undo(previous);
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    /// Applies one edit to a checklist item and writes the task back.
    fn edit_checklist_item<F>(
        &mut self,
        key: &str,
        checklist_id: &str,
        item_id: &str,
        edit: F,
    ) -> Result<Outcome, EngineError>
    where
        F: FnOnce(&mut ChecklistItem) -> Result<(), EngineError>,
    {
        self.edit_checklist(key, checklist_id, |checklist| {
            let item = checklist
                .items
                .iter_mut()
                .find(|item| item.id == item_id)
                .ok_or_else(|| EngineError::ChecklistItemNotFound(item_id.to_owned()))?;
            edit(item)
        })
    }

    fn rename_checklist(
        &mut self,
        key: &str,
        checklist_id: &str,
        name: String,
    ) -> Result<Outcome, EngineError> {
        let name = validate_checklist_name(name)?;
        self.edit_checklist(key, checklist_id, |checklist| {
            checklist.name = name;
            Ok(())
        })
    }

    fn add_checklist(&mut self, key: &str, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = validate_checklist_name(name)?;
        let index = self.task_index(key)?;
        let mut task = self.tasks[index].clone();
        task.checklists.push(Checklist::new(name));
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn delete_checklist(&mut self, key: &str, checklist_id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self.task_index(key)?;
        let mut task = self.tasks[index].clone();
        let before = task.checklists.len();
        task.checklists
            .retain(|checklist| checklist.id != checklist_id);
        if task.checklists.len() == before {
            return Err(EngineError::ChecklistNotFound(checklist_id.to_owned()));
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn reorder_checklist(
        &mut self,
        key: &str,
        checklist_id: &str,
        offset: isize,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self.task_index(key)?;
        let mut task = self.tasks[index].clone();
        let from = task
            .checklists
            .iter()
            .position(|checklist| checklist.id == checklist_id)
            .ok_or_else(|| EngineError::ChecklistNotFound(checklist_id.to_owned()))?;
        let to = (from as isize + offset).clamp(0, task.checklists.len() as isize - 1) as usize;
        if from == to {
            return Ok(Outcome::updated(key.to_owned()));
        }
        task.checklists.swap(from, to);
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn add_checklist_item(
        &mut self,
        key: &str,
        checklist_id: &str,
        text: String,
    ) -> Result<Outcome, EngineError> {
        let text = validate_checklist_text(text)?;
        self.edit_checklist(key, checklist_id, |checklist| {
            checklist.items.push(ChecklistItem::new(text));
            Ok(())
        })
    }

    fn rename_checklist_item(
        &mut self,
        key: &str,
        checklist_id: &str,
        item_id: &str,
        text: String,
    ) -> Result<Outcome, EngineError> {
        let text = validate_checklist_text(text)?;
        self.edit_checklist_item(key, checklist_id, item_id, |item| {
            item.text = text;
            Ok(())
        })
    }

    fn set_checklist_item_done(
        &mut self,
        key: &str,
        checklist_id: &str,
        item_id: &str,
        done: bool,
    ) -> Result<Outcome, EngineError> {
        self.edit_checklist_item(key, checklist_id, item_id, |item| {
            item.done = done;
            Ok(())
        })
    }

    fn set_checklist_item_assignee(
        &mut self,
        key: &str,
        checklist_id: &str,
        item_id: &str,
        assignee: Option<String>,
    ) -> Result<Outcome, EngineError> {
        let assignee = normalize_checklist_assignee(assignee);
        self.edit_checklist_item(key, checklist_id, item_id, |item| {
            item.assignee = assignee;
            Ok(())
        })
    }

    fn set_checklist_item_due(
        &mut self,
        key: &str,
        checklist_id: &str,
        item_id: &str,
        due: Option<String>,
    ) -> Result<Outcome, EngineError> {
        let due = parse_checklist_due(due)?;
        self.edit_checklist_item(key, checklist_id, item_id, |item| {
            item.due_date = due;
            Ok(())
        })
    }

    fn delete_checklist_item(
        &mut self,
        key: &str,
        checklist_id: &str,
        item_id: &str,
    ) -> Result<Outcome, EngineError> {
        self.edit_checklist(key, checklist_id, |checklist| {
            let index = checklist
                .items
                .iter()
                .position(|item| item.id == item_id)
                .ok_or_else(|| EngineError::ChecklistItemNotFound(item_id.to_owned()))?;
            checklist.items.remove(index);
            Ok(())
        })
    }

    fn reorder_checklist_item(
        &mut self,
        key: &str,
        checklist_id: &str,
        item_id: &str,
        offset: isize,
    ) -> Result<Outcome, EngineError> {
        self.edit_checklist(key, checklist_id, |checklist| {
            let from = checklist
                .items
                .iter()
                .position(|item| item.id == item_id)
                .ok_or_else(|| EngineError::ChecklistItemNotFound(item_id.to_owned()))?;
            let to = (from as isize + offset).clamp(0, checklist.items.len() as isize - 1) as usize;
            if from != to {
                checklist.items.swap(from, to);
            }
            Ok(())
        })
    }

    /// Removes one checklist item and creates a child task in the same list.
    /// The child gets the item text as its title plus the item's assignee and
    /// due date. The child is written before the parent so a failed parent
    /// write leaves the item in place instead of losing work.
    fn convert_checklist_item_to_subtask(
        &mut self,
        key: &str,
        checklist_id: &str,
        item_id: &str,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let parent_index = self.task_index(key)?;
        let parent = self.tasks[parent_index].clone();
        let item = parent
            .checklists
            .iter()
            .find(|checklist| checklist.id == checklist_id)
            .ok_or_else(|| EngineError::ChecklistNotFound(checklist_id.to_owned()))?
            .items
            .iter()
            .find(|item| item.id == item_id)
            .cloned()
            .ok_or_else(|| EngineError::ChecklistItemNotFound(item_id.to_owned()))?;
        let title = item.text.trim().to_owned();
        validate_title(&title)?;

        let today = self.today();
        let base = self.task_id_with_prefix(&title, parent.list.as_deref(), today);
        let mut id = base.clone();
        let mut suffix = 2;
        while self
            .tasks
            .iter()
            .any(|task| task.list == parent.list && task.id == id)
        {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }

        let mut child = Task::new(id, title.clone(), Utc::now());
        child.status = parent.status.clone();
        child.status_kind = parent.status_kind;
        child.status_name = parent.status_name.clone();
        child.status_color = parent.status_color.clone();
        if item.done {
            if let Some(done) = self
                .config
                .statuses_for_list(parent.list.as_deref())
                .iter()
                .find(|status| status.kind == Status::Done)
            {
                child.status = done.id.clone();
                child.status_kind = done.kind;
                child.status_name = done.name.clone();
                child.status_color = done.color.clone();
            }
        }
        child.list = parent.list.clone();
        child.parent = Some(parent.key());
        child.due_date = item.due_date;
        if let Some(assignee) = normalize_checklist_assignee(item.assignee.clone()) {
            child.assignees.push(assignee.clone());
            child.watchers.push(assignee);
        }
        apply_field_defaults(&self.config.fields, &mut child);
        child
            .activity
            .push(ActivityEntry::new("created", "created this subtask"));
        let child_key = child.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&child)?;
        self.tasks.push(child);
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();

        let parent_index = self.task_index(key)?;
        let mut updated_parent = self.tasks[parent_index].clone();
        if let Some(checklist) = updated_parent
            .checklists
            .iter_mut()
            .find(|checklist| checklist.id == checklist_id)
        {
            if let Some(index) = checklist.items.iter().position(|item| item.id == item_id) {
                checklist.items.remove(index);
            }
        }
        updated_parent.activity.push(ActivityEntry::new(
            "checklist",
            format!("converted checklist item \"{title}\" to a subtask"),
        ));
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&updated_parent)?;
        self.tasks[parent_index] = updated_parent;
        Ok(Outcome::created(child_key))
    }

    /// Moves a subtask into one of its parent's checklists and then trashes the
    /// child, matching the app's normal delete behaviour. Nested subtasks are
    /// refused so the conversion never silently discards descendants.
    fn convert_subtask_to_checklist_item(
        &mut self,
        parent_key: &str,
        child_key: &str,
        checklist_id: Option<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let parent_index = self.task_index(parent_key)?;
        let child = self
            .tasks
            .iter()
            .find(|task| task.key() == child_key)
            .cloned()
            .ok_or_else(|| EngineError::TaskNotFound(child_key.to_owned()))?;
        if child.parent.as_deref() != Some(parent_key) {
            return Err(EngineError::InvalidTask(
                "Only a direct subtask can become a checklist item".to_owned(),
            ));
        }
        if self
            .tasks
            .iter()
            .any(|task| task.parent.as_deref() == Some(child_key))
        {
            return Err(EngineError::InvalidTask(
                "Move or delete this subtask's children first".to_owned(),
            ));
        }

        let mut parent = self.tasks[parent_index].clone();
        let checklist_index = match checklist_id {
            Some(id) => parent
                .checklists
                .iter()
                .position(|checklist| checklist.id == id)
                .ok_or(EngineError::ChecklistNotFound(id))?,
            None => match parent.checklists.len() {
                0 => {
                    parent.checklists.push(Checklist::new("Checklist"));
                    0
                }
                1 => 0,
                _ => {
                    return Err(EngineError::InvalidTask(
                        "Choose which checklist should receive this item".to_owned(),
                    ))
                }
            },
        };

        let title = child.title.trim().to_owned();
        validate_checklist_text(title.clone())?;
        let checklist = parent
            .checklists
            .get_mut(checklist_index)
            .ok_or_else(|| EngineError::ChecklistNotFound("Checklist".to_owned()))?;
        let mut item = ChecklistItem::new(title.clone());
        item.assignee = normalize_checklist_assignee(child.assignees.first().cloned());
        item.due_date = child.due_date;
        item.done = child.is_done();
        checklist.items.push(item);
        let checklist_name = checklist.name.clone();
        parent.activity.push(ActivityEntry::new(
            "checklist",
            format!("moved subtask \"{title}\" into checklist \"{checklist_name}\""),
        ));

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&parent)?;
        self.tasks[parent_index] = parent;
        self.delete_task(child_key)?;
        Ok(Outcome::updated(parent_key.to_owned()))
    }

    fn add_comment(&mut self, key: &str, body: &str) -> Result<Outcome, EngineError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(EngineError::InvalidTask(
                "A comment cannot be empty".to_owned(),
            ));
        }
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let author = self
            .current_person()
            .map(|person| person.name.clone())
            .unwrap_or_else(|| "You".to_owned());
        let mut comment = crate::model::Comment::new(body);
        comment.author = author.clone();
        task.comments.push(comment);
        if !task
            .watchers
            .iter()
            .any(|watcher| watcher.eq_ignore_ascii_case(&author))
        {
            task.watchers.push(author);
        }
        task.activity
            .push(ActivityEntry::new("comment", "commented on this task"));
        self.run_automations(&mut task, &[AutomationEvent::CommentAdded])?;
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn add_reply(&mut self, key: &str, parent: &str, body: &str) -> Result<Outcome, EngineError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(EngineError::InvalidTask(
                "A reply cannot be empty".to_owned(),
            ));
        }
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        if !task.comments.iter().any(|comment| comment.id == parent) {
            return Err(EngineError::InvalidTask(
                "The parent comment no longer exists".to_owned(),
            ));
        }
        let author = self
            .current_person()
            .map(|person| person.name.clone())
            .unwrap_or_else(|| "You".to_owned());
        let mut reply = crate::model::Comment::reply(parent, body);
        reply.author = author.clone();
        task.comments.push(reply);
        if !task
            .watchers
            .iter()
            .any(|watcher| watcher.eq_ignore_ascii_case(&author))
        {
            task.watchers.push(author);
        }
        self.run_automations(&mut task, &[AutomationEvent::CommentAdded])?;
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn edit_comment(
        &mut self,
        key: &str,
        comment_id: &str,
        body: &str,
    ) -> Result<Outcome, EngineError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(EngineError::InvalidTask(
                "A comment cannot be empty".to_owned(),
            ));
        }
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let Some(comment) = task
            .comments
            .iter_mut()
            .find(|comment| comment.id == comment_id)
        else {
            return Err(EngineError::InvalidTask(
                "That comment no longer exists".to_owned(),
            ));
        };
        comment.body = body.to_owned();
        comment.edited_at = Some(Utc::now());
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn toggle_comment_reaction(
        &mut self,
        key: &str,
        comment_id: &str,
        emoji: &str,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let Some(comment) = task
            .comments
            .iter_mut()
            .find(|comment| comment.id == comment_id)
        else {
            return Err(EngineError::InvalidTask(
                "That comment no longer exists".to_owned(),
            ));
        };
        let existing = comment
            .reactions
            .iter()
            .position(|reaction| reaction.emoji == emoji && reaction.author == "You");
        if let Some(existing) = existing {
            comment.reactions.remove(existing);
        } else {
            comment.reactions.push(crate::model::Reaction {
                emoji: emoji.to_owned(),
                author: "You".to_owned(),
            });
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn assign_comment(
        &mut self,
        key: &str,
        comment_id: &str,
        assignee: Option<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let Some(comment) = task
            .comments
            .iter_mut()
            .find(|comment| comment.id == comment_id)
        else {
            return Err(EngineError::InvalidTask(
                "That comment no longer exists".to_owned(),
            ));
        };
        comment.assigned_to = assignee.filter(|name| !name.trim().is_empty());
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn resolve_comment(
        &mut self,
        key: &str,
        comment_id: &str,
        resolved: bool,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let Some(comment) = task
            .comments
            .iter_mut()
            .find(|comment| comment.id == comment_id)
        else {
            return Err(EngineError::InvalidTask(
                "That comment no longer exists".to_owned(),
            ));
        };
        comment.resolved = resolved;
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn delete_comment(&mut self, key: &str, comment_id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let before = task.comments.len();
        task.comments.retain(|comment| {
            comment.id != comment_id && comment.parent.as_deref() != Some(comment_id)
        });
        if task.comments.len() == before {
            return Err(EngineError::InvalidTask(
                "That comment no longer exists".to_owned(),
            ));
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key.to_owned()))
    }

    fn toggle_status(&mut self, key: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let was_done = task.is_done();
        let target = self
            .toggle_target_status(&task.key())
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        task.status = target.id.clone();
        task.status_kind = target.kind;
        task.status_name = target.name;
        task.status_color = target.color;
        let key = task.key();
        let recurring_occurrence = (!was_done
            && target.kind == crate::model::Status::Done
            && task.recurrence.is_some()
            && task.due_date.is_some())
        .then(|| task.clone());

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        if let Some(source) = recurring_occurrence {
            self.spawn_recurring_occurrence(&source)?;
        }
        Ok(Outcome::updated(key))
    }

    fn set_tasks_status(
        &mut self,
        keys: Vec<TaskKey>,
        status: String,
        kind: Status,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut updated = 0;
        for key in keys {
            let list = self.task(&key).and_then(|task| task.list.clone());
            let target = {
                let statuses = self.config.statuses_for_list(list.as_deref());
                if statuses.iter().any(|candidate| candidate.id == status) {
                    status.clone()
                } else {
                    statuses
                        .iter()
                        .find(|candidate| candidate.kind == kind)
                        .or_else(|| statuses.iter().find(|candidate| candidate.default))
                        .or_else(|| statuses.first())
                        .map(|candidate| candidate.id.clone())
                        .unwrap_or_else(|| status.clone())
                }
            };
            self.update_task(
                &key,
                TaskPatch {
                    status: Some(target),
                    ..Default::default()
                },
            )?;
            updated += 1;
        }
        Ok(Outcome::notice(format!(
            "Status updated on {updated} task{}",
            if updated == 1 { "" } else { "s" }
        )))
    }

    fn advance_task_status(&mut self, key: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        let statuses = self.config.statuses_for_list(task.list.as_deref());
        if statuses.is_empty() {
            return Err(EngineError::InvalidStatus(
                "A catalogue needs at least one status".to_owned(),
            ));
        }
        let next = statuses
            .iter()
            .position(|status| status.id == task.status)
            .map(|position| (position + 1) % statuses.len())
            .unwrap_or(0);
        let target = statuses[next].clone();
        let was_done = task.is_done();
        task.status = target.id.clone();
        task.status_kind = target.kind;
        task.status_name = target.name.clone();
        task.status_color = target.color.clone();
        let recurring_occurrence = (!was_done
            && target.kind == crate::model::Status::Done
            && task.recurrence.is_some()
            && task.due_date.is_some())
        .then(|| task.clone());

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        if let Some(source) = recurring_occurrence {
            self.spawn_recurring_occurrence(&source)?;
        }
        Ok(Outcome::notice(format!("Status set to '{}'", target.name)))
    }

    fn delete_task(&mut self, key: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        if !self.tasks.iter().any(|task| task.key() == key) {
            return Err(EngineError::TaskNotFound(key.to_owned()));
        }

        // Deleting a parent removes its descendants as well, matching the
        // ClickUp hierarchy.
        let mut keys = vec![key.to_owned()];
        let mut cursor = 0;
        while cursor < keys.len() {
            let current = keys[cursor].clone();
            for task in &self.tasks {
                if task.parent.as_deref() == Some(current.as_str()) {
                    let child = task.key();
                    if !keys.contains(&child) {
                        keys.push(child);
                    }
                }
            }
            cursor += 1;
        }

        for delete_key in &keys {
            if let Some(index) = self.tasks.iter().position(|task| task.key() == *delete_key) {
                let task = self.tasks[index].clone();
                let entry = TrashEntry {
                    id: self.next_trash_id(&task.id),
                    task_id: task.id.clone(),
                    title: task.title.clone(),
                    list: task.list.clone(),
                    key: task.key(),
                    original_path: task.relative_file_path(),
                    deleted_at: Utc::now(),
                };
                let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
                store.trash_task(delete_key, &entry)?;
                self.tasks.remove(index);
                self.trash.push(entry);
            }
        }
        sort_trash(&mut self.trash);

        let mut changed = Vec::new();
        for task in &mut self.tasks {
            let before = task.waiting_on.len() + task.related.len();
            task.waiting_on
                .retain(|dependency| !keys.contains(dependency));
            task.related.retain(|related| !keys.contains(related));
            if task.waiting_on.len() + task.related.len() != before {
                changed.push(task.key());
            }
        }
        for task_key in changed {
            if let Some(task) = self
                .tasks
                .iter()
                .find(|task| task.key() == task_key)
                .cloned()
            {
                let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
                store.write_task(&task)?;
            }
        }

        if self
            .selected_key
            .as_deref()
            .is_some_and(|selected| keys.iter().any(|key| key == selected))
        {
            self.selected_key = self.first_open_task_key();
        }
        Ok(Outcome::notice("Task moved to trash"))
    }

    /// A trash id is the original file stem, with a numeric suffix when an
    /// older copy of the same task is already in the trash. The stem is
    /// shortened first so the suffix never pushes it past the id limit.
    fn next_trash_id(&self, task_id: &str) -> String {
        let base: String = task_id.chars().take(110).collect();
        let mut id = base.clone();
        let mut suffix = 2;
        while self.trash.iter().any(|entry| entry.id == id) {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        id
    }

    fn list_trash(&mut self) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut entries = self
            .store
            .as_ref()
            .ok_or(EngineError::NoWorkspace)?
            .list_trash()?;
        sort_trash(&mut entries);
        self.trash = entries;
        Ok(Outcome::none())
    }

    fn undo_last_delete(&mut self) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let Some(entry) = self.trash.first().cloned() else {
            return Ok(Outcome::notice("Nothing to restore"));
        };
        self.restore_task(&entry.id)
    }

    fn restore_task(&mut self, trash_id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let entry = self
            .trash
            .iter()
            .find(|entry| entry.id == trash_id)
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidTask("That task is no longer in the trash".to_owned())
            })?;
        let list = entry.list.clone();
        let occupied = |id: &str| {
            self.tasks
                .iter()
                .any(|task| task.list == list && task.id == id)
        };
        let mut id = entry.task_id.clone();
        if occupied(&id) {
            // Leave room for both the suffix and the id-length limit.
            let mut base: String = entry.task_id.chars().take(100).collect();
            base.push_str("-restored");
            id = base.clone();
            let mut suffix = 2;
            while occupied(&id) {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
        }

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.restore_trash(&entry, list.as_deref(), &id)?;
        self.reload_from_store(false)?;
        let key = task_key(list.as_deref(), &id);
        self.selected_key = Some(key.clone());
        Ok(Outcome::updated_with_notice(key, "Task restored"))
    }

    fn purge_task(&mut self, trash_id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        if !self.trash.iter().any(|entry| entry.id == trash_id) {
            return Err(EngineError::InvalidTask(
                "That task is no longer in the trash".to_owned(),
            ));
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.purge_trash(trash_id)?;
        self.trash.retain(|entry| entry.id != trash_id);
        Ok(Outcome::notice("Task permanently deleted"))
    }

    fn empty_trash(&mut self) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.empty_trash()?;
        self.trash.clear();
        Ok(Outcome::notice("Trash emptied"))
    }

    fn move_task_to_list(
        &mut self,
        key: &str,
        list: Option<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let target = self.canonical_list(list)?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;

        let mut task = self.tasks[index].clone();
        let previous = task.clone();
        if task.list == target {
            return Ok(Outcome::updated(task.key()));
        }

        let original_id = task.id.clone();
        let mut id = original_id.clone();
        let mut suffix = 2;
        while self.tasks.iter().enumerate().any(|(other_index, other)| {
            other_index != index && other.list == target && other.id == id
        }) {
            id = format!("{original_id}-{suffix}");
            suffix += 1;
        }

        task.id = id;
        task.list = target.clone();
        task.parent = None;
        let new_key = task.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.move_task(key, &task)?;
        self.remember_undo(previous);
        self.tasks[index] = task;
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        if self.selected_key.as_deref() == Some(key) {
            self.selected_key = Some(new_key.clone());
        }

        let label = target.as_deref().map(list_name).unwrap_or("Inbox");
        Ok(Outcome::updated_with_notice(
            new_key,
            format!("Moved to {label}"),
        ))
    }

    /// Resolves a folder argument (`Folder`, `Folder/Subfolder`, or a full
    /// `Space/Folder[/Subfolder]` identity) to its path inside `space`.
    fn resolve_folder_in_space(&self, space: &str, folder: &str) -> Result<String, EngineError> {
        let raw = folder.trim();
        let rest = raw
            .strip_prefix(&format!("{space}/"))
            .or_else(|| {
                self.spaces.iter().find_map(|candidate| {
                    raw.strip_prefix(candidate)
                        .and_then(|rest| rest.strip_prefix('/'))
                })
            })
            .unwrap_or(raw);
        let segments: Vec<&str> = rest.split('/').filter(|part| !part.is_empty()).collect();
        if segments.is_empty() || segments.len() > 2 {
            return Err(EngineError::InvalidList(format!(
                "Folder '{folder}' is not inside space '{space}'"
            )));
        }
        for segment in &segments {
            validate_list_name(segment)?;
        }
        let identity = list_key(space, rest);
        self.folders
            .iter()
            .find(|existing| existing.eq_ignore_ascii_case(&identity))
            .map(|_| rest.to_owned())
            .ok_or_else(|| EngineError::InvalidList(format!("Folder '{folder}' was not found")))
    }

    fn create_list(
        &mut self,
        space: String,
        folder: Option<String>,
        name: String,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let space = space.trim().to_owned();
        let folder = folder
            .map(|folder| folder.trim().to_owned())
            .filter(|folder| !folder.is_empty());
        let name = name.trim().to_owned();
        validate_list_name(&name)?;
        let canonical_space = self
            .spaces
            .iter()
            .find(|existing| existing.eq_ignore_ascii_case(&space))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Space '{space}' was not found")))?;
        let canonical_folder = match folder {
            Some(folder) => Some(self.resolve_folder_in_space(&canonical_space, &folder)?),
            None => None,
        };
        let identity = list_key_in(&canonical_space, canonical_folder.as_deref(), &name);
        if self
            .lists
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&identity))
        {
            return Err(EngineError::ListExists(identity));
        }

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.create_list(&identity)?;
        self.lists.push(identity.clone());
        sort_lists(&mut self.lists);
        self.list_filter = ListFilter::List(identity.clone());
        Ok(Outcome::notice(format!("List '{name}' created")))
    }

    fn rename_list(&mut self, from: String, to: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let from = from.trim().to_owned();
        let to = to.trim().to_owned();
        validate_list_name(&to)?;
        let (space, _) =
            split_list_key(&from).ok_or_else(|| EngineError::InvalidList(from.clone()))?;
        let folder = space.and_then(|space| {
            from.strip_prefix(&format!("{space}/"))
                .and_then(|rest| rest.rsplit_once('/'))
                .map(|(folder, _)| folder.to_owned())
        });
        let target = match space {
            Some(space) => list_key_in(space, folder.as_deref(), &to),
            None => to.clone(),
        };
        if !self.lists.iter().any(|list| list == &from) {
            return Err(EngineError::ListNotFound(from));
        }
        if self
            .lists
            .iter()
            .any(|list| list != &from && list.eq_ignore_ascii_case(&target))
        {
            return Err(EngineError::ListExists(target));
        }

        let remapped_selection = self.selected_key.as_deref().and_then(|key| {
            let (space, list, id) = split_task_key(key)?;
            let list = list?;
            let identity = match space {
                Some(space) => list_key(space, list),
                None => list.to_owned(),
            };
            (identity == from).then(|| task_key(Some(&target), id))
        });

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.rename_list(&from, &target)?;
        self.config.rename_list_meta(&from, &target);
        self.config.rename_list_statuses(&from, &target);
        self.save_config()?;

        if let Some(key) = remapped_selection {
            self.selected_key = Some(key);
        }
        let active_from = matches!(
            &self.list_filter,
            ListFilter::List(active) if active == &from
        );
        if active_from {
            self.list_filter = ListFilter::List(target.clone());
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!("List renamed to '{to}'")))
    }

    fn move_list(
        &mut self,
        from: String,
        space: String,
        folder: Option<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let from = from.trim().to_owned();
        if !self.lists.iter().any(|list| list == &from) {
            return Err(EngineError::ListNotFound(from));
        }
        let space = space.trim().to_owned();
        let canonical_space = self
            .spaces
            .iter()
            .find(|existing| existing.eq_ignore_ascii_case(&space))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Space '{space}' was not found")))?;
        let folder = folder
            .map(|folder| folder.trim().to_owned())
            .filter(|folder| !folder.is_empty());
        let canonical_folder = match folder {
            Some(folder) => Some(self.resolve_folder_in_space(&canonical_space, &folder)?),
            None => None,
        };
        let name = list_name(&from).to_owned();
        let target = list_key_in(&canonical_space, canonical_folder.as_deref(), &name);
        if target.eq_ignore_ascii_case(&from) {
            return Ok(Outcome::none());
        }
        if self
            .lists
            .iter()
            .any(|list| list != &from && list.eq_ignore_ascii_case(&target))
        {
            return Err(EngineError::ListExists(target));
        }

        let remapped_selection = self.selected_key.as_deref().and_then(|key| {
            let (space, list, id) = split_task_key(key)?;
            let list = list?;
            let identity = match space {
                Some(space) => list_key(space, list),
                None => list.to_owned(),
            };
            (identity == from).then(|| task_key(Some(&target), id))
        });

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.rename_list(&from, &target)?;
        self.config.rename_list_meta(&from, &target);
        self.config.rename_list_statuses(&from, &target);
        self.save_config()?;

        if let Some(key) = remapped_selection {
            self.selected_key = Some(key);
        }
        let active_from = matches!(
            &self.list_filter,
            ListFilter::List(active) if active == &from
        );
        if active_from {
            self.list_filter = ListFilter::List(target.clone());
        }
        self.reload_from_store(true)?;
        self.remap_list_statuses(&target)?;
        Ok(Outcome::notice(format!("List moved to '{target}'")))
    }

    /// Keeps tasks valid when a list starts inheriting a different catalogue.
    fn remap_list_statuses(&mut self, list: &str) -> Result<(), EngineError> {
        let statuses = self.config.statuses_for_list(Some(list)).to_vec();
        if statuses.is_empty() {
            return Ok(());
        }
        let mut updates = Vec::new();
        for task in &mut self.tasks {
            if task.list.as_deref() != Some(list)
                || statuses.iter().any(|status| status.id == task.status)
            {
                continue;
            }
            let fallback = statuses
                .iter()
                .find(|status| status.kind == task.status_kind)
                .or_else(|| statuses.iter().find(|status| status.default))
                .or_else(|| statuses.first());
            if let Some(fallback) = fallback {
                task.status = fallback.id.clone();
                task.activity
                    .push(ActivityEntry::new("status", "changed the status"));
                updates.push(task.clone());
            }
        }
        if updates.is_empty() {
            return Ok(());
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        for task in &updates {
            store.write_task(task)?;
        }
        self.apply_status_catalog();
        Ok(())
    }

    fn delete_list(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        if !self.lists.iter().any(|list| list == &name) {
            return Err(EngineError::ListNotFound(name));
        }

        let keys: Vec<TaskKey> = self
            .tasks
            .iter()
            .filter(|task| task.list.as_deref() == Some(name.as_str()))
            .map(Task::key)
            .collect();
        let moved = keys.len();
        for key in keys {
            self.move_task_to_list(&key, None)?;
        }

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.delete_list(&name)?;
        let mut config_changed = self.config.list_meta.remove(&name).is_some();
        config_changed |= self.config.list_statuses.remove(&name).is_some();
        if config_changed {
            self.save_config()?;
        }
        self.lists.retain(|list| list != &name);

        if matches!(&self.list_filter, ListFilter::List(active) if active == &name) {
            self.list_filter = ListFilter::Inbox;
        }

        let noun = if moved == 1 { "task" } else { "tasks" };
        Ok(Outcome::notice(format!(
            "List deleted · {moved} {noun} moved to Inbox"
        )))
    }

    fn set_list_meta(&mut self, list: &str, mut meta: ListMeta) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let list = self
            .lists
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(list.trim()))
            .cloned()
            .ok_or_else(|| EngineError::ListNotFound(list.trim().to_owned()))?;
        meta.description = meta.description.trim().to_owned();
        meta.color = meta.color.trim().to_owned();
        meta.icon = meta.icon.trim().to_owned();
        let mut required = Vec::new();
        for field in meta.required_fields.drain(..) {
            let field = field.trim().to_owned();
            if !field.is_empty()
                && self.config.fields.iter().any(|known| known.id == field)
                && !required.contains(&field)
            {
                required.push(field);
            }
        }
        meta.required_fields = required;
        let known: std::collections::BTreeSet<String> = self
            .config
            .fields
            .iter()
            .map(|field| field.id.clone())
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        meta.field_order
            .retain(|id| known.contains(id) && seen.insert(id.clone()));
        let mut seen = std::collections::BTreeSet::new();
        meta.hidden_fields
            .retain(|id| known.contains(id) && seen.insert(id.clone()));
        meta.default_task_type = meta
            .default_task_type
            .take()
            .map(|value| value.trim().to_owned())
            .filter(|value| {
                !value.is_empty()
                    && self
                        .config
                        .task_types
                        .iter()
                        .any(|task_type| task_type.id == *value)
            });
        meta.default_view = meta
            .default_view
            .take()
            .map(|value| value.trim().to_owned())
            .filter(|value| {
                !value.is_empty() && self.config.views.iter().any(|view| view.id == *value)
            });
        let known_views: std::collections::BTreeSet<String> = self
            .config
            .views
            .iter()
            .map(|view| view.id.clone())
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        meta.view_order
            .retain(|id| known_views.contains(id) && seen.insert(id.clone()));
        let mut seen = std::collections::BTreeSet::new();
        meta.required_views
            .retain(|id| known_views.contains(id) && seen.insert(id.clone()));
        meta.id_prefix = meta
            .id_prefix
            .take()
            .map(|value| value.trim().to_ascii_uppercase())
            .filter(|value| !value.is_empty());
        if let Some(prefix) = &meta.id_prefix {
            if prefix.len() > 10 || !prefix.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                return Err(EngineError::InvalidField(
                    "Task ID prefix must be 1-10 letters or digits".to_owned(),
                ));
            }
        }
        meta.private = self
            .config
            .list_meta
            .get(&list)
            .is_some_and(|existing| existing.private);
        if !meta.color.is_empty()
            && !(meta.color.len() == 7
                && meta.color.starts_with('#')
                && meta.color[1..].chars().all(|ch| ch.is_ascii_hexdigit()))
        {
            return Err(EngineError::InvalidField(
                "List colour must be #RRGGBB".to_owned(),
            ));
        }
        if !meta.icon.is_empty() && !crate::model::is_task_type_icon(&meta.icon) {
            return Err(EngineError::InvalidField(format!(
                "Unknown List icon '{}'",
                meta.icon
            )));
        }
        meta.assignee = meta
            .assignee
            .take()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        if let Some(assignee) = &meta.assignee {
            if !self
                .config
                .people
                .iter()
                .any(|person| person.id == *assignee)
            {
                return Err(EngineError::InvalidField(format!(
                    "Person '{assignee}' was not found"
                )));
            }
        }
        if let (Some(start), Some(due)) = (meta.start_date, meta.due_date) {
            if due < start {
                return Err(EngineError::InvalidField(
                    "List due date cannot be before its start date".to_owned(),
                ));
            }
        }
        if meta == ListMeta::default() {
            self.config.list_meta.remove(&list);
        } else {
            self.config.list_meta.insert(list.clone(), meta);
        }
        self.save_config()?;
        Ok(Outcome::notice(format!("{list} settings saved")))
    }

    fn set_list_private(&mut self, list: &str, private: bool) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let list = self
            .lists
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(list.trim()))
            .cloned()
            .ok_or_else(|| EngineError::ListNotFound(list.trim().to_owned()))?;
        let mut meta = self
            .config
            .list_meta
            .get(&list)
            .cloned()
            .unwrap_or_default();
        meta.private = private;
        if meta == ListMeta::default() {
            self.config.list_meta.remove(&list);
        } else {
            self.config.list_meta.insert(list.clone(), meta);
        }
        self.save_config()?;
        let label = if private { "private" } else { "shared" };
        Ok(Outcome::notice(format!("{list} is marked {label}")))
    }

    #[allow(clippy::too_many_arguments)]
    fn set_space_meta(
        &mut self,
        space: &str,
        description: String,
        color: String,
        icon: String,
        id_prefix: Option<String>,
        default_view: Option<String>,
        view_order: Vec<String>,
        required_views: Vec<String>,
        default_task_type: Option<String>,
        required_fields: Vec<String>,
        field_order: Vec<String>,
        hidden_fields: Vec<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let space = self
            .spaces
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(space.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Space '{space}' was not found")))?;
        let color = color.trim().to_owned();
        if !color.is_empty()
            && !(color.len() == 7
                && color.starts_with('#')
                && color[1..].chars().all(|ch| ch.is_ascii_hexdigit()))
        {
            return Err(EngineError::InvalidField(
                "Space colour must be #RRGGBB".to_owned(),
            ));
        }
        let icon = icon.trim().to_owned();
        if !icon.is_empty() && !crate::model::is_task_type_icon(&icon) {
            return Err(EngineError::InvalidField(format!(
                "Unknown Space icon '{icon}'"
            )));
        }
        let id_prefix = id_prefix
            .map(|value| value.trim().to_ascii_uppercase())
            .filter(|value| !value.is_empty());
        if let Some(prefix) = &id_prefix {
            if prefix.len() > 10 || !prefix.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                return Err(EngineError::InvalidField(
                    "Task ID prefix must be 1-10 letters or digits".to_owned(),
                ));
            }
        }
        let known_views: Vec<String> = self
            .config
            .views
            .iter()
            .map(|view| view.id.clone())
            .collect();
        let default_view = default_view
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty() && known_views.contains(value));
        let mut seen = std::collections::BTreeSet::new();
        let view_order: Vec<String> = view_order
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| known_views.contains(value) && seen.insert(value.clone()))
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        let required_views: Vec<String> = required_views
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| known_views.contains(value) && seen.insert(value.clone()))
            .collect();
        let default_task_type = default_task_type
            .map(|value| value.trim().to_owned())
            .filter(|value| {
                !value.is_empty()
                    && self
                        .config
                        .task_types
                        .iter()
                        .any(|task_type| task_type.id == *value)
            });
        let known_fields: std::collections::BTreeSet<String> = self
            .config
            .fields
            .iter()
            .map(|field| field.id.clone())
            .collect();
        let mut seen_fields = std::collections::BTreeSet::new();
        let required_fields: Vec<String> = required_fields
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| known_fields.contains(value) && seen_fields.insert(value.clone()))
            .collect();
        let mut seen_order = std::collections::BTreeSet::new();
        let field_order: Vec<String> = field_order
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| known_fields.contains(value) && seen_order.insert(value.clone()))
            .collect();
        let mut seen_hidden = std::collections::BTreeSet::new();
        let hidden_fields: Vec<String> = hidden_fields
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| known_fields.contains(value) && seen_hidden.insert(value.clone()))
            .collect();
        let meta = SpaceMeta {
            description: description.trim().to_owned(),
            color,
            icon,
            private: self
                .config
                .space_meta
                .get(&space)
                .is_some_and(|meta| meta.private),
            id_prefix,
            default_view,
            view_order,
            required_views,
            default_task_type,
            required_fields,
            field_order,
            hidden_fields,
        };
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
            self.config.space_meta.remove(&space);
        } else {
            self.config.space_meta.insert(space.clone(), meta);
        }
        self.save_config()?;
        Ok(Outcome::notice(format!("{space} settings saved")))
    }

    fn set_space_private(&mut self, space: &str, private: bool) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let space = self
            .spaces
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(space.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Space '{space}' was not found")))?;
        let mut meta = self
            .config
            .space_meta
            .get(&space)
            .cloned()
            .unwrap_or_default();
        meta.private = private;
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
            && !private
        {
            self.config.space_meta.remove(&space);
        } else {
            self.config.space_meta.insert(space.clone(), meta);
        }
        self.save_config()?;
        let label = if private { "private" } else { "shared" };
        Ok(Outcome::notice(format!("{space} is marked {label}")))
    }

    #[allow(clippy::too_many_arguments)]
    fn set_folder_meta(
        &mut self,
        folder: &str,
        description: String,
        color: String,
        icon: String,
        default_view: Option<String>,
        view_order: Vec<String>,
        required_views: Vec<String>,
        default_task_type: Option<String>,
        required_fields: Vec<String>,
        field_order: Vec<String>,
        hidden_fields: Vec<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let folder = self
            .folders
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(folder.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Folder '{folder}' was not found")))?;
        let color = color.trim().to_owned();
        if !color.is_empty()
            && !(color.len() == 7
                && color.starts_with('#')
                && color[1..].chars().all(|ch| ch.is_ascii_hexdigit()))
        {
            return Err(EngineError::InvalidField(
                "Folder colour must be #RRGGBB".to_owned(),
            ));
        }
        let icon = icon.trim().to_owned();
        if !icon.is_empty() && !crate::model::is_task_type_icon(&icon) {
            return Err(EngineError::InvalidField(format!(
                "Unknown Folder icon '{icon}'"
            )));
        }
        let known_views: Vec<String> = self
            .config
            .views
            .iter()
            .map(|view| view.id.clone())
            .collect();
        let default_view = default_view
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty() && known_views.contains(value));
        let mut seen = std::collections::BTreeSet::new();
        let view_order: Vec<String> = view_order
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| known_views.contains(value) && seen.insert(value.clone()))
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        let required_views: Vec<String> = required_views
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| known_views.contains(value) && seen.insert(value.clone()))
            .collect();
        let default_task_type = default_task_type
            .map(|value| value.trim().to_owned())
            .filter(|value| {
                !value.is_empty()
                    && self
                        .config
                        .task_types
                        .iter()
                        .any(|task_type| task_type.id == *value)
            });
        let known_fields: std::collections::BTreeSet<String> = self
            .config
            .fields
            .iter()
            .map(|field| field.id.clone())
            .collect();
        let mut seen_fields = std::collections::BTreeSet::new();
        let required_fields: Vec<String> = required_fields
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| known_fields.contains(value) && seen_fields.insert(value.clone()))
            .collect();
        let mut seen_order = std::collections::BTreeSet::new();
        let field_order: Vec<String> = field_order
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| known_fields.contains(value) && seen_order.insert(value.clone()))
            .collect();
        let mut seen_hidden = std::collections::BTreeSet::new();
        let hidden_fields: Vec<String> = hidden_fields
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| known_fields.contains(value) && seen_hidden.insert(value.clone()))
            .collect();
        let meta = FolderMeta {
            description: description.trim().to_owned(),
            color,
            icon,
            private: self
                .config
                .folder_meta
                .get(&folder)
                .is_some_and(|meta| meta.private),
            default_view,
            view_order,
            required_views,
            default_task_type,
            required_fields,
            field_order,
            hidden_fields,
        };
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
            self.config.folder_meta.remove(&folder);
        } else {
            self.config.folder_meta.insert(folder.clone(), meta);
        }
        self.save_config()?;
        Ok(Outcome::notice(format!("{folder} settings saved")))
    }

    fn set_folder_private(&mut self, folder: &str, private: bool) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let folder = self
            .folders
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(folder.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Folder '{folder}' was not found")))?;
        let mut meta = self
            .config
            .folder_meta
            .get(&folder)
            .cloned()
            .unwrap_or_default();
        meta.private = private;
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
            && !private
        {
            self.config.folder_meta.remove(&folder);
        } else {
            self.config.folder_meta.insert(folder.clone(), meta);
        }
        self.save_config()?;
        let label = if private { "private" } else { "shared" };
        Ok(Outcome::notice(format!("{folder} is marked {label}")))
    }

    fn create_space(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        validate_space_name(&name)?;
        if self
            .spaces
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            return Err(EngineError::InvalidList(format!(
                "A space named '{name}' already exists"
            )));
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.create_space(&name)?;
        self.spaces.push(name.clone());
        self.spaces.sort_by_key(|name| name.to_lowercase());
        Ok(Outcome::notice(format!("Space '{name}' created")))
    }

    fn rename_space(&mut self, from: String, to: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let from = from.trim().to_owned();
        let to = to.trim().to_owned();
        validate_space_name(&to)?;
        if !self.spaces.iter().any(|space| space == &from) {
            return Err(EngineError::InvalidList(format!(
                "Space '{from}' was not found"
            )));
        }
        if self
            .spaces
            .iter()
            .any(|space| space != &from && space.eq_ignore_ascii_case(&to))
        {
            return Err(EngineError::InvalidList(format!(
                "A space named '{to}' already exists"
            )));
        }

        let remapped_selection = self.selected_key.as_deref().and_then(|key| {
            let (space, list, id) = split_task_key(key)?;
            if space != Some(from.as_str()) {
                return None;
            }
            let list = list?;
            Some(task_key(Some(&list_key(&to, list)), id))
        });

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.rename_space(&from, &to)?;
        self.spaces.retain(|space| space != &from);
        self.spaces.push(to.clone());
        self.spaces.sort_by_key(|name| name.to_lowercase());
        let old_folder_prefix = format!("{from}/");
        let folders: Vec<String> = self
            .folders
            .iter()
            .filter(|folder| folder.starts_with(&old_folder_prefix))
            .cloned()
            .collect();
        for folder in folders {
            if let Some(name) = folder.strip_prefix(&old_folder_prefix) {
                self.folders.retain(|existing| existing != &folder);
                self.folders.push(list_key(&to, name));
            }
        }
        self.folders.sort_by_key(|name| name.to_lowercase());
        if let Some(key) = remapped_selection {
            self.selected_key = Some(key);
        }

        if let ListFilter::List(active) = self.list_filter.clone() {
            if list_space(&active) == Some(from.as_str()) {
                let folder = list_folder(&active).map(str::to_owned);
                let name = list_name(&active).to_owned();
                self.list_filter = ListFilter::List(list_key_in(&to, folder.as_deref(), &name));
            }
        }
        if let ListFilter::Folder { space, folder } = self.list_filter.clone() {
            if space == from {
                self.list_filter = ListFilter::Folder {
                    space: to.clone(),
                    folder,
                };
            }
        }
        if matches!(&self.list_filter, ListFilter::Space(active) if active == &from) {
            self.list_filter = ListFilter::Space(to.clone());
        }
        let mut next = self.config.clone();
        next.rename_space(&from, &to);
        next.normalize();
        self.config = next;
        self.save_config()?;
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!("Space renamed to '{to}'")))
    }

    fn delete_space(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        if !self.spaces.iter().any(|space| space == &name) {
            return Err(EngineError::InvalidList(format!(
                "Space '{name}' was not found"
            )));
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.delete_space(&name)?;
        self.spaces.retain(|space| space != &name);
        self.reload_from_store(true)?;
        let prefix = format!("{name}/");
        let mut next = self.config.clone();
        let mut changed = next.space_meta.remove(&name).is_some();
        changed |= next.clear_space_statuses(&name);
        let folders_before = next.folder_statuses.len();
        next.folder_statuses
            .retain(|key, _| !key.starts_with(&prefix));
        changed |= next.folder_statuses.len() != folders_before;
        let lists_before = next.list_statuses.len();
        next.list_statuses
            .retain(|key, _| !key.starts_with(&prefix));
        changed |= next.list_statuses.len() != lists_before;
        if changed {
            self.replace_config(next)?;
        }
        Ok(Outcome::notice(format!("Space '{name}' deleted")))
    }

    fn archive_space(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        if !self.spaces.iter().any(|space| space == &name) {
            return Err(EngineError::InvalidList(format!(
                "Space '{name}' was not found"
            )));
        }
        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.archive_space(&name)?;
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!("Archived space '{name}'")))
    }

    fn restore_space(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        if !self.archived_spaces.iter().any(|space| space == &name) {
            return Err(EngineError::InvalidList(format!(
                "Archived space '{name}' was not found"
            )));
        }
        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.restore_space(&name)?;
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!("Restored space '{name}'")))
    }

    fn duplicate_space(&mut self, space: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let source = self
            .spaces
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(space.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Space '{space}' was not found")))?;
        let base = format!("{source} copy");
        let mut target_name = base.clone();
        let mut suffix = 2;
        let target = loop {
            let taken = self
                .spaces
                .iter()
                .chain(self.archived_spaces.iter())
                .any(|existing| existing.eq_ignore_ascii_case(&target_name));
            if !taken {
                break target_name.clone();
            }
            target_name = format!("{base} {suffix}");
            suffix += 1;
        };
        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.create_space(&target)?;
        }
        self.spaces.push(target.clone());
        self.spaces.sort_by_key(|name| name.to_lowercase());
        if let Some(meta) = self.config.space_meta.get(&source).cloned() {
            self.config.space_meta.insert(target.clone(), meta);
        }
        if let Some(statuses) = self.config.space_statuses.get(&source).cloned() {
            self.config.space_statuses.insert(target.clone(), statuses);
        }

        let source_folders: Vec<String> = self
            .folders
            .iter()
            .filter(|folder| list_space(folder) == Some(source.as_str()))
            .cloned()
            .collect();
        for folder in &source_folders {
            let target_folder = list_key(&target, list_name(folder));
            {
                let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
                store.create_folder(&target_folder)?;
            }
            self.folders.push(target_folder.clone());
            if let Some(meta) = self.config.folder_meta.get(folder).cloned() {
                self.config.folder_meta.insert(target_folder.clone(), meta);
            }
            if let Some(statuses) = self.config.folder_statuses.get(folder).cloned() {
                self.config
                    .folder_statuses
                    .insert(target_folder.clone(), statuses);
            }
        }
        self.folders.sort_by_key(|name| name.to_lowercase());

        let source_lists: Vec<String> = self
            .lists
            .iter()
            .filter(|list| list_space(list) == Some(source.as_str()))
            .cloned()
            .collect();
        let mut list_pairs = Vec::new();
        for list in &source_lists {
            let target_list = match list_folder(list) {
                Some(folder) => list_key(&list_key(&target, folder), list_name(list)),
                None => list_key(&target, list_name(list)),
            };
            {
                let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
                store.create_list(&target_list)?;
            }
            self.lists.push(target_list.clone());
            if let Some(meta) = self.config.list_meta.get(list).cloned() {
                self.config.list_meta.insert(target_list.clone(), meta);
            }
            if let Some(statuses) = self.config.list_statuses.get(list).cloned() {
                self.config
                    .list_statuses
                    .insert(target_list.clone(), statuses);
            }
            list_pairs.push((list.clone(), target_list));
        }
        self.lists.sort_by_key(|name| name.to_lowercase());
        self.save_config()?;

        for (source_list, target_list) in list_pairs {
            let top_level: Vec<TaskKey> = self
                .tasks
                .iter()
                .filter(|task| {
                    task.list.as_deref() == Some(source_list.as_str()) && task.parent.is_none()
                })
                .map(Task::key)
                .collect();
            for key in top_level {
                self.duplicate_task_with_options(
                    &key,
                    DuplicateOptions {
                        destination_list: Some(target_list.clone()),
                        include_subtasks: true,
                        ..Default::default()
                    },
                )?;
            }
        }

        self.reload_from_store(true)?;
        self.list_filter = ListFilter::Space(target.clone());
        Ok(Outcome::notice(format!("Duplicated space to '{target}'")))
    }

    fn archive_list(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        let list = self
            .lists
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(&name))
            .cloned()
            .ok_or_else(|| EngineError::ListNotFound(name.clone()))?;
        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.archive_list(&list)?;
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!("Archived list '{list}'")))
    }

    fn duplicate_list(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        let source = self
            .lists
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(&name))
            .cloned()
            .ok_or_else(|| EngineError::ListNotFound(name.clone()))?;
        let space = list_space(&source)
            .ok_or_else(|| EngineError::InvalidList("A list must belong to a space".to_owned()))?;
        let folder = source
            .strip_prefix(&format!("{space}/"))
            .and_then(|rest| rest.rsplit_once('/'))
            .map(|(folder, _)| folder.to_owned());
        let base = format!("{} copy", list_name(&source));
        let mut target_name = base.clone();
        let mut suffix = 2;
        let target = loop {
            let candidate = list_key_in(space, folder.as_deref(), &target_name);
            let taken = self
                .lists
                .iter()
                .chain(self.archived_lists.iter())
                .any(|existing| existing.eq_ignore_ascii_case(&candidate));
            if !taken {
                break candidate;
            }
            target_name = format!("{base} {suffix}");
            suffix += 1;
        };
        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.create_list(&target)?;
        }
        self.lists.push(target.clone());
        self.lists.sort_by_key(|name| name.to_lowercase());
        if let Some(meta) = self.config.list_meta.get(&source).cloned() {
            self.config.list_meta.insert(target.clone(), meta);
            self.save_config()?;
        }
        if let Some(statuses) = self.config.list_statuses.get(&source).cloned() {
            self.config.list_statuses.insert(target.clone(), statuses);
            self.save_config()?;
        }

        let top_level: Vec<TaskKey> = self
            .tasks
            .iter()
            .filter(|task| task.list.as_deref() == Some(source.as_str()) && task.parent.is_none())
            .map(Task::key)
            .collect();
        let mut first_copy = None;
        for key in top_level {
            let outcome = self.duplicate_task_with_options(
                &key,
                DuplicateOptions {
                    destination_list: Some(target.clone()),
                    include_subtasks: true,
                    ..Default::default()
                },
            )?;
            if first_copy.is_none() {
                first_copy = outcome.created;
            }
        }

        self.reload_from_store(true)?;
        self.list_filter = ListFilter::List(target.clone());
        if let Some(key) = first_copy {
            self.selected_key = Some(key);
        }
        Ok(Outcome::notice(format!(
            "Duplicated list to '{}'",
            list_name(&target)
        )))
    }

    fn restore_list(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        let list = self
            .archived_lists
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(&name))
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidList(format!("Archived list '{name}' was not found"))
            })?;
        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.restore_list(&list)?;
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!("Restored list '{list}'")))
    }

    fn create_folder(&mut self, space: String, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let space = space.trim().to_owned();
        let name = name.trim().to_owned();
        validate_list_name(&name)?;
        let canonical_space = self
            .spaces
            .iter()
            .find(|existing| existing.eq_ignore_ascii_case(&space))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Space '{space}' was not found")))?;
        let identity = list_key(&canonical_space, &name);
        if self
            .folders
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&identity))
        {
            return Err(EngineError::InvalidList(format!(
                "A folder named '{name}' already exists"
            )));
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.create_folder(&identity)?;
        self.folders.push(identity);
        self.folders.sort_by_key(|name| name.to_lowercase());
        Ok(Outcome::notice(format!("Folder '{name}' created")))
    }

    fn create_subfolder(&mut self, folder: String, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let folder = folder.trim().to_owned();
        let name = name.trim().to_owned();
        validate_list_name(&name)?;
        let parent = self
            .folders
            .iter()
            .find(|existing| existing.eq_ignore_ascii_case(&folder))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Folder '{folder}' was not found")))?;
        let (_, rest) =
            split_list_key(&parent).ok_or_else(|| EngineError::InvalidList(parent.clone()))?;
        if rest.contains('/') {
            return Err(EngineError::InvalidList(
                "Folders can be nested only one level deep".to_owned(),
            ));
        }
        let identity = format!("{parent}/{name}");
        if self
            .folders
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&identity))
            || self
                .lists
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&identity))
        {
            return Err(EngineError::InvalidList(format!(
                "A folder named '{name}' already exists"
            )));
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.create_folder(&identity)?;
        self.folders.push(identity);
        self.folders.sort_by_key(|name| name.to_lowercase());
        Ok(Outcome::notice(format!("Subfolder '{name}' created")))
    }

    fn rename_folder(&mut self, from: String, to: String) -> Result<Outcome, EngineError> {
        self.relocate_folder(from, to, None)
    }

    fn move_folder(&mut self, from: String, space: String) -> Result<Outcome, EngineError> {
        let name = list_name(&from).to_owned();
        self.relocate_folder(from, name, Some(space))
    }

    fn move_subfolder(&mut self, from: String, folder: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let from = self
            .folders
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(from.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Folder '{from}' was not found")))?;
        let (space, rest) =
            split_list_key(&from).ok_or_else(|| EngineError::InvalidList(from.clone()))?;
        let Some(space) = space else {
            return Err(EngineError::InvalidList(
                "A folder must belong to a space".to_owned(),
            ));
        };
        if !rest.contains('/') {
            return Err(EngineError::InvalidList(
                "Only subfolders can move between folders".to_owned(),
            ));
        }
        let target_parent = self
            .folders
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(folder.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Folder '{folder}' was not found")))?;
        if list_space(&target_parent) != Some(space) || list_folder(&target_parent).is_some() {
            return Err(EngineError::InvalidList(
                "Subfolders move between top-level folders in the same Space".to_owned(),
            ));
        }
        let name = list_name(&from);
        let target = format!("{target_parent}/{name}");
        if target.eq_ignore_ascii_case(&from) {
            return Ok(Outcome::none());
        }
        if self
            .folders
            .iter()
            .any(|existing| existing != &from && existing.eq_ignore_ascii_case(&target))
        {
            return Err(EngineError::InvalidList(format!(
                "A folder named '{name}' already exists"
            )));
        }
        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.rename_folder(&from, &target)?;
        }
        self.config.rename_list_meta_prefix(&from, &target);
        self.config.rename_list_statuses_prefix(&from, &target);
        self.config.rename_folder_meta(&from, &target);
        self.save_config()?;
        self.folders.retain(|existing| existing != &from);
        self.folders.push(target.clone());
        self.folders.sort_by_key(|name| name.to_lowercase());
        if let ListFilter::List(active) = self.list_filter.clone() {
            if list_space(&active) == Some(space) {
                if let Some(name) = active.strip_prefix(&format!("{from}/")).map(str::to_owned) {
                    let folder_rel = target.strip_prefix(&format!("{space}/")).unwrap_or(&target);
                    self.list_filter =
                        ListFilter::List(list_key_in(space, Some(folder_rel), &name));
                }
            }
        }
        if let ListFilter::Folder {
            space: active_space,
            folder,
        } = self.list_filter.clone()
        {
            let from_rel = from.strip_prefix(&format!("{space}/")).unwrap_or(&from);
            if active_space == space && folder.eq_ignore_ascii_case(from_rel) {
                let target_rel = target.strip_prefix(&format!("{space}/")).unwrap_or(&target);
                self.list_filter = ListFilter::Folder {
                    space: space.to_owned(),
                    folder: target_rel.to_owned(),
                };
            }
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!(
            "Subfolder moved to '{target_parent}'"
        )))
    }

    /// Renames a folder or moves it into another Space. Both paths keep every
    /// list and task identity in sync and remap the active selection, view, and
    /// saved metadata prefixes.
    fn relocate_folder(
        &mut self,
        from: String,
        to: String,
        target_space: Option<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let from = from.trim().to_owned();
        let to = to.trim().to_owned();
        validate_list_name(&to)?;
        let (space, old_name) =
            split_list_key(&from).ok_or_else(|| EngineError::InvalidList(from.clone()))?;
        let Some(space) = space else {
            return Err(EngineError::InvalidList(
                "A folder must belong to a space".to_owned(),
            ));
        };
        if old_name.split('/').count() > 2 {
            return Err(EngineError::InvalidList(
                "Folders can be nested only one level deep".to_owned(),
            ));
        }
        let parent_rest = old_name.rsplit_once('/').map(|(parent, _)| parent);
        let target_space = match target_space {
            Some(raw) => {
                let raw = raw.trim();
                self.spaces
                    .iter()
                    .find(|existing| existing.eq_ignore_ascii_case(raw))
                    .cloned()
                    .ok_or_else(|| {
                        EngineError::InvalidList(format!("Space '{raw}' was not found"))
                    })?
            }
            None => space.to_owned(),
        };
        if parent_rest.is_some() && !target_space.eq_ignore_ascii_case(space) {
            return Err(EngineError::InvalidList(
                "Subfolders cannot move to another Space".to_owned(),
            ));
        }
        let target_rest = match parent_rest {
            Some(parent) => format!("{parent}/{to}"),
            None => to.clone(),
        };
        let target = list_key(&target_space, &target_rest);
        if target.eq_ignore_ascii_case(&from) {
            return Ok(Outcome::none());
        }
        let moving = !target_space.eq_ignore_ascii_case(space);
        if !self.folders.iter().any(|folder| folder == &from) {
            return Err(EngineError::InvalidList(format!(
                "Folder '{from}' was not found"
            )));
        }
        if self
            .folders
            .iter()
            .any(|folder| folder != &from && folder.eq_ignore_ascii_case(&target))
        {
            return Err(EngineError::InvalidList(format!(
                "A folder named '{to}' already exists"
            )));
        }

        let remapped_selection = self.selected_key.as_deref().and_then(|key| {
            let (task_space, list, id) = split_task_key(key)?;
            if task_space != Some(space) {
                return None;
            }
            let list = list?;
            let old_prefix = format!("{old_name}/");
            let name = list.strip_prefix(&old_prefix)?;
            Some(task_key(
                Some(&list_key_in(&target_space, Some(&target_rest), name)),
                id,
            ))
        });

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.rename_folder(&from, &target)?;
        self.config.rename_list_meta_prefix(&from, &target);
        self.config.rename_list_statuses_prefix(&from, &target);
        self.config.rename_folder_meta(&from, &target);
        self.save_config()?;
        self.folders.retain(|folder| folder != &from);
        self.folders.push(target.clone());
        self.folders.sort_by_key(|name| name.to_lowercase());

        if let ListFilter::List(active) = self.list_filter.clone() {
            if list_space(&active) == Some(space) {
                if let Some(name) = active.strip_prefix(&format!("{from}/")).map(str::to_owned) {
                    self.list_filter =
                        ListFilter::List(list_key_in(&target_space, Some(&target_rest), &name));
                }
            }
        }
        if let ListFilter::Folder {
            space: active_space,
            folder,
        } = self.list_filter.clone()
        {
            if active_space == space && folder == old_name {
                self.list_filter = ListFilter::Folder {
                    space: target_space.clone(),
                    folder: target_rest.clone(),
                };
            }
        }
        if let Some(key) = remapped_selection {
            self.selected_key = Some(key);
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(if moving {
            format!("Folder moved to '{target}'")
        } else {
            format!("Folder renamed to '{to}'")
        }))
    }

    fn delete_folder(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        if !self.folders.iter().any(|folder| folder == &name) {
            return Err(EngineError::InvalidList(format!(
                "Folder '{name}' was not found"
            )));
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.delete_folder(&name)?;
        let removed_meta = self.config.folder_meta.remove(&name).is_some();
        let removed_statuses = self.config.clear_folder_statuses(&name);
        if removed_meta || removed_statuses {
            self.save_config()?;
        }
        self.folders.retain(|folder| folder != &name);
        if matches!(
            &self.list_filter,
            ListFilter::Folder { space, folder }
                if list_key(space, folder).eq_ignore_ascii_case(&name)
        ) {
            self.list_filter = ListFilter::Space(list_space(&name).unwrap_or_default().to_owned());
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!("Folder '{name}' deleted")))
    }

    fn archive_folder(&mut self, folder: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let folder = self
            .folders
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(folder.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Folder '{folder}' was not found")))?;
        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.archive_folder(&folder)?;
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!("Archived folder '{folder}'")))
    }

    fn duplicate_folder(&mut self, folder: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let source = self
            .folders
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(folder.trim()))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Folder '{folder}' was not found")))?;
        let space = list_space(&source)
            .ok_or_else(|| EngineError::InvalidList("A folder must belong to a space".to_owned()))?
            .to_owned();
        let parent = source.rsplit_once('/').map(|(parent, _)| parent.to_owned());
        let target_prefix = parent
            .map(|parent| format!("{parent}/"))
            .unwrap_or_else(|| format!("{space}/"));
        let base = format!("{} copy", list_name(&source));
        let mut target_name = base.clone();
        let mut suffix = 2;
        let target = loop {
            let candidate = format!("{target_prefix}{target_name}");
            let taken = self
                .folders
                .iter()
                .chain(self.archived_folders.iter())
                .any(|existing| existing.eq_ignore_ascii_case(&candidate));
            if !taken {
                break candidate;
            }
            target_name = format!("{base} {suffix}");
            suffix += 1;
        };
        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.create_folder(&target)?;
        }
        self.folders.push(target.clone());
        self.folders.sort_by_key(|name| name.to_lowercase());
        if let Some(meta) = self.config.folder_meta.get(&source).cloned() {
            self.config.folder_meta.insert(target.clone(), meta);
        }

        let source_prefix = format!("{source}/");
        let mut subfolder_pairs = Vec::new();
        for subfolder in self.folders.clone() {
            let Some(relative) = subfolder.strip_prefix(&source_prefix) else {
                continue;
            };
            if relative.contains('/') {
                continue;
            }
            let target_subfolder = format!("{target}/{relative}");
            {
                let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
                store.create_folder(&target_subfolder)?;
            }
            if let Some(meta) = self.config.folder_meta.get(&subfolder).cloned() {
                self.config
                    .folder_meta
                    .insert(target_subfolder.clone(), meta);
            }
            subfolder_pairs.push((subfolder, target_subfolder));
        }

        let mut list_pairs = Vec::new();
        for list in self.lists.clone() {
            let Some(relative) = list.strip_prefix(&source_prefix) else {
                continue;
            };
            let target_list = format!("{target}/{relative}");
            {
                let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
                store.create_list(&target_list)?;
            }
            self.lists.push(target_list.clone());
            if let Some(meta) = self.config.list_meta.get(&list).cloned() {
                self.config.list_meta.insert(target_list.clone(), meta);
            }
            if let Some(statuses) = self.config.list_statuses.get(&list).cloned() {
                self.config
                    .list_statuses
                    .insert(target_list.clone(), statuses);
            }
            list_pairs.push((list, target_list));
        }
        self.folders.sort_by_key(|name| name.to_lowercase());
        self.lists.sort_by_key(|name| name.to_lowercase());
        self.save_config()?;

        for (source_list, target_list) in list_pairs {
            let top_level: Vec<TaskKey> = self
                .tasks
                .iter()
                .filter(|task| {
                    task.list.as_deref() == Some(source_list.as_str()) && task.parent.is_none()
                })
                .map(Task::key)
                .collect();
            for key in top_level {
                self.duplicate_task_with_options(
                    &key,
                    DuplicateOptions {
                        destination_list: Some(target_list.clone()),
                        include_subtasks: true,
                        ..Default::default()
                    },
                )?;
            }
        }

        let target_rel = target
            .strip_prefix(&format!("{space}/"))
            .unwrap_or(&target)
            .to_owned();
        self.reload_from_store(true)?;
        self.list_filter = ListFilter::Folder {
            space,
            folder: target_rel.clone(),
        };
        Ok(Outcome::notice(format!(
            "Duplicated folder to '{target_rel}'"
        )))
    }

    fn restore_folder(&mut self, folder: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let folder = self
            .archived_folders
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(folder.trim()))
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidList(format!("Archived folder '{folder}' was not found"))
            })?;
        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            store.restore_folder(&folder)?;
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!("Restored folder '{folder}'")))
    }

    fn select_task(&mut self, key: Option<TaskKey>) -> Result<Outcome, EngineError> {
        if let Some(key) = &key {
            if !self.tasks.iter().any(|task| &task.key() == key) {
                return Err(EngineError::TaskNotFound(key.clone()));
            }
        }
        self.selected_key = key;
        Ok(Outcome::none())
    }

    fn save_config(&mut self) -> Result<(), EngineError> {
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.save_config(&self.config)?;
        Ok(())
    }

    fn toggle_favorite_list(&mut self, list: &str) -> Result<Outcome, EngineError> {
        let list = list.trim().to_owned();
        if !self.lists.iter().any(|candidate| candidate == &list) {
            return Err(EngineError::TaskNotFound(list));
        }
        if let Some(index) = self
            .config
            .favorite_lists
            .iter()
            .position(|favorite| favorite == &list)
        {
            self.config.favorite_lists.remove(index);
        } else {
            self.config.favorite_lists.push(list);
        }
        self.config.normalize();
        self.save_config()?;
        Ok(Outcome::none())
    }

    fn replace_config(&mut self, next: WorkspaceConfig) -> Result<(), EngineError> {
        let previous = std::mem::replace(&mut self.config, next);
        self.config.normalize();
        if let Err(err) = self.save_config() {
            self.config = previous;
            return Err(err);
        }
        self.config_error = None;
        self.apply_status_catalog();
        Ok(())
    }

    fn set_columns(&mut self, columns: Vec<ColumnConfig>) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        next.columns = columns;
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn set_title_width(&mut self, width: Option<f32>) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        next.title_width = width;
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn save_filter(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(EngineError::InvalidView(
                "A saved filter needs a name".to_owned(),
            ));
        }
        let mut next = self.config.clone();
        let mut index = next.saved_filters.len() + 1;
        let id = loop {
            let candidate = format!("filter-{index}");
            if !next.saved_filters.iter().any(|saved| saved.id == candidate) {
                break candidate;
            }
            index += 1;
        };
        next.saved_filters.push(SavedFilter {
            id,
            name,
            filter: self.filter,
            status_filter: self.status_filter.clone(),
            priority_filter: self.priority_filter,
            due_filter: self.due_filter,
            assignee_filter: self.assignee_filter.clone(),
            tag_filter: self.tag_filter.clone(),
            task_type_filter: self.task_type_filter.clone(),
        });
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn apply_saved_filter(&mut self, id: &str) -> Result<Outcome, EngineError> {
        let saved = self
            .config
            .saved_filters
            .iter()
            .find(|saved| saved.id == id)
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidView("That saved filter no longer exists".to_owned())
            })?;
        self.filter = saved.filter;
        self.status_filter = saved.status_filter;
        self.priority_filter = saved.priority_filter;
        self.due_filter = saved.due_filter;
        self.assignee_filter = saved.assignee_filter;
        self.tag_filter = saved.tag_filter;
        self.task_type_filter = saved.task_type_filter;
        Ok(Outcome::none())
    }

    fn rename_saved_filter(&mut self, id: &str, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(EngineError::InvalidView(
                "A saved filter needs a name".to_owned(),
            ));
        }
        if self
            .config
            .saved_filters
            .iter()
            .any(|saved| saved.id != id && saved.name.eq_ignore_ascii_case(&name))
        {
            return Err(EngineError::InvalidView(format!(
                "A saved filter named '{name}' already exists"
            )));
        }
        let mut next = self.config.clone();
        let saved = next
            .saved_filters
            .iter_mut()
            .find(|saved| saved.id == id)
            .ok_or_else(|| {
                EngineError::InvalidView("That saved filter no longer exists".to_owned())
            })?;
        saved.name = name;
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn delete_saved_filter(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        next.saved_filters.retain(|saved| saved.id != id);
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn add_view(
        &mut self,
        kind: ViewKind,
        pinned: bool,
        private: bool,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let id = next_view_id(&self.config.views, kind);
        let name = next_view_name(&self.config.views, kind);
        let mut view = ViewConfig::new(&id, name, kind);
        view.private = private;
        view.pinned = pinned;
        if kind == ViewKind::Team {
            // Team boxes lead with open work and capacity, so completed tasks
            // start hidden until the view's Show completed toggle is on.
            view.settings.show_closed = false;
        }
        let mut next = self.config.clone();
        if pinned {
            next.views.insert(0, view);
        } else {
            next.views.push(view);
        }
        self.replace_config(next)?;
        Ok(Outcome {
            view: Some(id),
            ..Default::default()
        })
    }

    fn rename_view(&mut self, id: &str, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(EngineError::InvalidView("A view needs a name".to_owned()));
        }
        if self
            .config
            .views
            .iter()
            .find(|view| view.id == id)
            .is_some_and(|view| view.protected)
        {
            return Err(EngineError::InvalidView(
                "This view is protected; unprotect it first".to_owned(),
            ));
        }
        if self
            .config
            .views
            .iter()
            .any(|view| view.id != id && view.name.eq_ignore_ascii_case(&name))
        {
            return Err(EngineError::InvalidView(format!(
                "A view named '{name}' already exists"
            )));
        }
        let mut next = self.config.clone();
        let view = next
            .views
            .iter_mut()
            .find(|view| view.id == id)
            .ok_or_else(|| EngineError::InvalidView("That view no longer exists".to_owned()))?;
        view.name = name;
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn delete_view(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        if self.config.views.len() <= 1 {
            return Err(EngineError::InvalidView(
                "A workspace needs at least one view".to_owned(),
            ));
        }
        if self
            .config
            .views
            .iter()
            .find(|view| view.id == id)
            .is_some_and(|view| view.protected)
        {
            return Err(EngineError::InvalidView(
                "This view is protected; unprotect it first".to_owned(),
            ));
        }
        if let Some((list, _)) = self
            .config
            .list_meta
            .iter()
            .find(|(_, meta)| meta.required_views.iter().any(|view| view == id))
        {
            return Err(EngineError::InvalidView(format!(
                "That view is required by list '{list}'"
            )));
        }
        if let Some((folder, _)) = self
            .config
            .folder_meta
            .iter()
            .find(|(_, meta)| meta.required_views.iter().any(|view| view == id))
        {
            return Err(EngineError::InvalidView(format!(
                "That view is required by folder '{folder}'"
            )));
        }
        if let Some((space, _)) = self
            .config
            .space_meta
            .iter()
            .find(|(_, meta)| meta.required_views.iter().any(|view| view == id))
        {
            return Err(EngineError::InvalidView(format!(
                "That view is required by space '{space}'"
            )));
        }
        let mut next = self.config.clone();
        let before = next.views.len();
        next.views.retain(|view| view.id != id);
        if next.views.len() == before {
            return Err(EngineError::InvalidView(
                "That view no longer exists".to_owned(),
            ));
        }
        for meta in next.list_meta.values_mut() {
            meta.view_order.retain(|view| view != id);
            meta.required_views.retain(|view| view != id);
            if meta.default_view.as_deref() == Some(id) {
                meta.default_view = None;
            }
        }
        for meta in next.folder_meta.values_mut() {
            meta.view_order.retain(|view| view != id);
            meta.required_views.retain(|view| view != id);
            if meta.default_view.as_deref() == Some(id) {
                meta.default_view = None;
            }
        }
        for meta in next.space_meta.values_mut() {
            meta.view_order.retain(|view| view != id);
            meta.required_views.retain(|view| view != id);
            if meta.default_view.as_deref() == Some(id) {
                meta.default_view = None;
            }
        }
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn duplicate_view(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .config
            .views
            .iter()
            .position(|view| view.id == id)
            .ok_or_else(|| EngineError::InvalidView("That view no longer exists".to_owned()))?;
        let mut view = self.config.views[index].clone();
        let new_id = next_view_id(&self.config.views, view.kind);
        let base = view.name.clone();
        let mut name = format!("{base} copy");
        let mut suffix = 2;
        while self
            .config
            .views
            .iter()
            .any(|view| view.name.eq_ignore_ascii_case(&name))
        {
            name = format!("{base} copy {suffix}");
            suffix += 1;
        }
        view.id = new_id.clone();
        view.name = name;
        view.pinned = false;
        view.protected = false;
        let mut next = self.config.clone();
        next.views.insert(index + 1, view);
        self.replace_config(next)?;
        Ok(Outcome {
            view: Some(new_id),
            ..Default::default()
        })
    }

    fn move_view(&mut self, id: &str, offset: isize) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .config
            .views
            .iter()
            .position(|view| view.id == id)
            .ok_or_else(|| EngineError::InvalidView("That view no longer exists".to_owned()))?;
        let target = (index as isize + offset)
            .clamp(0, self.config.views.len().saturating_sub(1) as isize)
            as usize;
        if target == index {
            return Ok(Outcome::none());
        }
        let mut next = self.config.clone();
        let view = next.views.remove(index);
        next.views.insert(target, view);
        let move_in_order = |order: &mut Vec<String>| {
            if let Some(position) = order.iter().position(|view| view == id) {
                let target =
                    (position as isize + offset).clamp(0, order.len() as isize - 1) as usize;
                let view = order.remove(position);
                order.insert(target, view);
            }
        };
        for meta in next.list_meta.values_mut() {
            move_in_order(&mut meta.view_order);
        }
        for meta in next.folder_meta.values_mut() {
            move_in_order(&mut meta.view_order);
        }
        for meta in next.space_meta.values_mut() {
            move_in_order(&mut meta.view_order);
        }
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn move_view_before(&mut self, id: &str, before: &str) -> Result<Outcome, EngineError> {
        if id == before {
            return Ok(Outcome::none());
        }
        self.require_store()?;
        if !self.config.views.iter().any(|view| view.id == before) {
            return Err(EngineError::InvalidView(
                "The target view no longer exists".to_owned(),
            ));
        }
        let mut next = self.config.clone();
        let from = next
            .views
            .iter()
            .position(|view| view.id == id)
            .ok_or_else(|| EngineError::InvalidView("That view no longer exists".to_owned()))?;
        let view = next.views.remove(from);
        let to = next
            .views
            .iter()
            .position(|view| view.id == before)
            .unwrap_or(next.views.len());
        next.views.insert(to, view);
        let reorder = |order: &mut Vec<String>| {
            if let Some(from) = order.iter().position(|view| view == id) {
                let view = order.remove(from);
                if let Some(to) = order.iter().position(|view| view == before) {
                    order.insert(to, view);
                } else {
                    order.push(view);
                }
            }
        };
        for meta in next.list_meta.values_mut() {
            reorder(&mut meta.view_order);
        }
        for meta in next.folder_meta.values_mut() {
            reorder(&mut meta.view_order);
        }
        for meta in next.space_meta.values_mut() {
            reorder(&mut meta.view_order);
        }
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn move_view_after(&mut self, id: &str, after: &str) -> Result<Outcome, EngineError> {
        if id == after {
            return Ok(Outcome::none());
        }
        self.require_store()?;
        if !self.config.views.iter().any(|view| view.id == after) {
            return Err(EngineError::InvalidView(
                "The target view no longer exists".to_owned(),
            ));
        }
        let mut next = self.config.clone();
        let from = next
            .views
            .iter()
            .position(|view| view.id == id)
            .ok_or_else(|| EngineError::InvalidView("That view no longer exists".to_owned()))?;
        let view = next.views.remove(from);
        let to = next
            .views
            .iter()
            .position(|view| view.id == after)
            .map(|index| index + 1)
            .unwrap_or(next.views.len());
        next.views.insert(to, view);
        let reorder = |order: &mut Vec<String>| {
            if let Some(from) = order.iter().position(|view| view == id) {
                let view = order.remove(from);
                if let Some(to) = order.iter().position(|view| view == after) {
                    order.insert(to + 1, view);
                } else {
                    order.push(view);
                }
            }
        };
        for meta in next.list_meta.values_mut() {
            reorder(&mut meta.view_order);
        }
        for meta in next.folder_meta.values_mut() {
            reorder(&mut meta.view_order);
        }
        for meta in next.space_meta.values_mut() {
            reorder(&mut meta.view_order);
        }
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn set_view_pinned(&mut self, id: &str, pinned: bool) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let view = next
            .views
            .iter_mut()
            .find(|view| view.id == id)
            .ok_or_else(|| EngineError::InvalidView("That view no longer exists".to_owned()))?;
        view.pinned = pinned;
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn set_view_protected(&mut self, id: &str, protected: bool) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let view = next
            .views
            .iter_mut()
            .find(|view| view.id == id)
            .ok_or_else(|| EngineError::InvalidView("That view no longer exists".to_owned()))?;
        view.protected = protected;
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn set_view_private(&mut self, id: &str, private: bool) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let view = next
            .views
            .iter_mut()
            .find(|view| view.id == id)
            .ok_or_else(|| EngineError::InvalidView("That view no longer exists".to_owned()))?;
        view.private = private;
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn save_view_settings(
        &mut self,
        id: &str,
        settings: ViewSettings,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let view = next
            .views
            .iter_mut()
            .find(|view| view.id == id)
            .ok_or_else(|| EngineError::InvalidView(format!("View '{id}' was not found")))?;
        if view.settings == settings {
            return Ok(Outcome::none());
        }
        view.settings = settings;
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn canonical_status_space(&self, space: &str) -> Result<String, EngineError> {
        self.spaces
            .iter()
            .find(|name| name.eq_ignore_ascii_case(space))
            .cloned()
            .ok_or_else(|| EngineError::InvalidStatus(format!("Space '{space}' was not found")))
    }

    fn canonical_status_list(&self, list: &str) -> Result<String, EngineError> {
        self.lists
            .iter()
            .find(|name| name.eq_ignore_ascii_case(list))
            .cloned()
            .ok_or_else(|| EngineError::InvalidStatus(format!("List '{list}' was not found")))
    }

    fn canonical_status_folder(&self, folder: &str) -> Result<String, EngineError> {
        self.folders
            .iter()
            .find(|name| name.eq_ignore_ascii_case(folder))
            .cloned()
            .ok_or_else(|| EngineError::InvalidStatus(format!("Folder '{folder}' was not found")))
    }

    fn status_target(
        &self,
        space: Option<&str>,
        folder: Option<&str>,
        list: Option<&str>,
    ) -> Result<StatusTarget, EngineError> {
        match (space, folder, list) {
            (_, _, Some(list)) => Ok(StatusTarget::List(self.canonical_status_list(list)?)),
            (_, Some(folder), None) => {
                Ok(StatusTarget::Folder(self.canonical_status_folder(folder)?))
            }
            (Some(space), None, None) => {
                Ok(StatusTarget::Space(self.canonical_status_space(space)?))
            }
            (None, None, None) => Ok(StatusTarget::Workspace),
        }
    }

    fn add_status(
        &mut self,
        space: Option<String>,
        folder: Option<String>,
        list: Option<String>,
        name: String,
        color: String,
        kind: Status,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let target = self.status_target(space.as_deref(), folder.as_deref(), list.as_deref())?;
        let name = validate_status_name(name)?;
        let mut next = self.config.clone();
        let statuses = status_catalogue_mut(&mut next, &target);
        if statuses
            .iter()
            .any(|status| status.name.eq_ignore_ascii_case(&name))
        {
            return Err(EngineError::InvalidStatus(format!(
                "A status named '{name}' already exists"
            )));
        }
        let mut id = slugify(&name);
        if statuses.iter().any(|status| status.id == id) {
            let base = id.clone();
            let mut suffix = 2;
            while statuses.iter().any(|status| status.id == id) {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
        }
        let order = statuses
            .iter()
            .map(|status| status.order)
            .max()
            .unwrap_or(0)
            + 1;
        let default = statuses.is_empty();
        statuses.push(StatusDef {
            id,
            name: name.clone(),
            color,
            kind,
            order,
            default,
        });
        self.replace_config(next)?;
        Ok(Outcome::notice(format!("Status '{name}' added")))
    }

    #[allow(clippy::too_many_arguments)]
    fn update_status(
        &mut self,
        space: Option<String>,
        folder: Option<String>,
        list: Option<String>,
        id: &str,
        name: String,
        color: String,
        kind: Status,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let target = self.status_target(space.as_deref(), folder.as_deref(), list.as_deref())?;
        let name = validate_status_name(name)?;
        let mut next = self.config.clone();
        let statuses = status_catalogue_mut(&mut next, &target);
        if statuses
            .iter()
            .any(|status| status.id != id && status.name.eq_ignore_ascii_case(&name))
        {
            return Err(EngineError::InvalidStatus(format!(
                "A status named '{name}' already exists"
            )));
        }
        let status = statuses
            .iter_mut()
            .find(|status| status.id == id)
            .ok_or_else(|| EngineError::InvalidStatus(format!("Status '{id}' was not found")))?;
        status.name = name;
        status.color = color;
        status.kind = kind;
        self.replace_config(next)?;
        Ok(Outcome::notice("Status updated"))
    }

    fn delete_status(
        &mut self,
        space: Option<String>,
        folder: Option<String>,
        list: Option<String>,
        id: &str,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let target = self.status_target(space.as_deref(), folder.as_deref(), list.as_deref())?;
        let mut next = self.config.clone();
        let statuses = status_catalogue_mut(&mut next, &target);
        let position = statuses
            .iter()
            .position(|status| status.id == id)
            .ok_or_else(|| EngineError::InvalidStatus(format!("Status '{id}' was not found")))?;
        if statuses.len() <= 1 {
            return Err(EngineError::InvalidStatus(
                "A catalogue needs at least one status".to_owned(),
            ));
        }
        statuses.remove(position);
        let fallback = statuses
            .iter()
            .find(|status| status.default)
            .or_else(|| statuses.first())
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidStatus("A catalogue needs at least one status".to_owned())
            })?;
        if !statuses.iter().any(|status| status.default) {
            if let Some(status) = statuses.first_mut() {
                status.default = true;
            }
        }

        let config = &self.config;
        let in_scope = |task: &Task| task_in_status_scope(config, task, &target);
        let updates: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| task.status == id && in_scope(task))
            .map(|task| {
                let mut task = task.clone();
                task.status = fallback.id.clone();
                task.activity
                    .push(ActivityEntry::new("status", "changed the status"));
                task
            })
            .collect();
        for task in &mut self.tasks {
            if task.status == id && in_scope(task) {
                task.status = fallback.id.clone();
            }
        }
        if self.status_filter.as_deref() == Some(id) {
            self.status_filter = None;
        }
        self.replace_config(next)?;

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        for task in &updates {
            store.write_task(task)?;
        }
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        Ok(Outcome::notice("Status deleted"))
    }

    fn reorder_status(
        &mut self,
        space: Option<String>,
        folder: Option<String>,
        list: Option<String>,
        id: &str,
        offset: isize,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let target = self.status_target(space.as_deref(), folder.as_deref(), list.as_deref())?;
        let mut next = self.config.clone();
        let statuses = status_catalogue_mut(&mut next, &target);
        let index = statuses
            .iter()
            .position(|status| status.id == id)
            .ok_or_else(|| EngineError::InvalidStatus(format!("Status '{id}' was not found")))?;
        let target =
            (index as isize + offset).clamp(0, statuses.len().saturating_sub(1) as isize) as usize;
        if target != index {
            let status = statuses.remove(index);
            statuses.insert(target, status);
            for (order, status) in statuses.iter_mut().enumerate() {
                status.order = order as u32;
            }
        }
        self.replace_config(next)?;
        Ok(Outcome::notice("Status order updated"))
    }

    fn set_default_status(
        &mut self,
        space: Option<String>,
        folder: Option<String>,
        list: Option<String>,
        id: &str,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let target = self.status_target(space.as_deref(), folder.as_deref(), list.as_deref())?;
        let mut next = self.config.clone();
        let statuses = status_catalogue_mut(&mut next, &target);
        if !statuses.iter().any(|status| status.id == id) {
            return Err(EngineError::InvalidStatus(format!(
                "Status '{id}' was not found"
            )));
        }
        for status in statuses {
            status.default = status.id == id;
        }
        self.replace_config(next)?;
        Ok(Outcome::notice("Default status updated"))
    }

    fn reset_statuses(&mut self, space: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let space = self.canonical_status_space(space)?;
        self.reset_status_target(StatusTarget::Space(space))
    }

    fn reset_list_statuses(&mut self, list: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let list = self.canonical_status_list(list)?;
        self.reset_status_target(StatusTarget::List(list))
    }

    fn reset_folder_statuses(&mut self, folder: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let folder = self.canonical_status_folder(folder)?;
        self.reset_status_target(StatusTarget::Folder(folder))
    }

    fn save_status_template(
        &mut self,
        name: String,
        mut statuses: Vec<StatusDef>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = validate_status_name(name)?;
        crate::view::normalize_status_list(&mut statuses);
        if statuses.is_empty() {
            return Err(EngineError::InvalidStatus(
                "A status template needs at least one status".to_owned(),
            ));
        }
        let mut seen_names = std::collections::BTreeSet::new();
        if !statuses
            .iter()
            .all(|status| seen_names.insert(status.name.to_lowercase()))
        {
            return Err(EngineError::InvalidStatus(
                "Status names in a template must be unique".to_owned(),
            ));
        }
        let mut next = self.config.clone();
        if let Some(template) = next
            .status_templates
            .iter_mut()
            .find(|template| template.name.eq_ignore_ascii_case(&name))
        {
            template.name = name.clone();
            template.statuses = statuses;
        } else {
            let base = format!("status-template-{}", slugify(&name));
            let mut id = base.clone();
            let mut suffix = 2;
            while next
                .status_templates
                .iter()
                .any(|template| template.id == id)
            {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
            next.status_templates.push(crate::model::StatusTemplate {
                id,
                name: name.clone(),
                statuses,
            });
        }
        self.replace_config(next)?;
        Ok(Outcome::notice(format!("Status template '{name}' saved")))
    }

    fn delete_status_template(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let before = self.config.status_templates.len();
        self.config
            .status_templates
            .retain(|template| template.id != id);
        if self.config.status_templates.len() == before {
            return Err(EngineError::InvalidStatus(format!(
                "Status template '{id}' was not found"
            )));
        }
        self.save_config()?;
        Ok(Outcome::notice("Status template deleted"))
    }

    fn apply_status_template(
        &mut self,
        id: &str,
        space: Option<String>,
        folder: Option<String>,
        list: Option<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let template = self
            .config
            .status_templates
            .iter()
            .find(|template| template.id == id)
            .cloned()
            .ok_or_else(|| {
                EngineError::InvalidStatus(format!("Status template '{id}' was not found"))
            })?;
        let target = self.status_target(space.as_deref(), folder.as_deref(), list.as_deref())?;
        let mut statuses = template.statuses.clone();
        crate::view::normalize_status_list(&mut statuses);
        if statuses.is_empty() {
            return Err(EngineError::InvalidStatus(
                "A status template needs at least one status".to_owned(),
            ));
        }
        let mut next = self.config.clone();
        match &target {
            StatusTarget::Workspace => next.statuses = statuses.clone(),
            StatusTarget::Space(space) => {
                let key = next
                    .space_statuses
                    .keys()
                    .find(|key| key.eq_ignore_ascii_case(space))
                    .cloned()
                    .unwrap_or_else(|| space.clone());
                next.space_statuses.insert(key, statuses.clone());
            }
            StatusTarget::Folder(folder) => {
                let key = next
                    .folder_statuses
                    .keys()
                    .find(|key| key.eq_ignore_ascii_case(folder))
                    .cloned()
                    .unwrap_or_else(|| folder.clone());
                next.folder_statuses.insert(key, statuses.clone());
            }
            StatusTarget::List(list) => {
                let key = next
                    .list_statuses
                    .keys()
                    .find(|key| key.eq_ignore_ascii_case(list))
                    .cloned()
                    .unwrap_or_else(|| list.clone());
                next.list_statuses.insert(key, statuses.clone());
            }
        }
        let config = self.config.clone();
        let in_scope = |task: &Task| task_in_status_scope(&config, task, &target);
        let updates: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| in_scope(task))
            .filter_map(|task| {
                if statuses.iter().any(|status| status.id == task.status) {
                    return None;
                }
                let fallback = statuses
                    .iter()
                    .find(|status| status.kind == task.status_kind)
                    .or_else(|| statuses.iter().find(|status| status.default))
                    .or_else(|| statuses.first())?;
                let mut task = task.clone();
                task.status = fallback.id.clone();
                task.activity
                    .push(ActivityEntry::new("status", "changed the status"));
                Some(task)
            })
            .collect();
        for task in &mut self.tasks {
            if !in_scope(task) || statuses.iter().any(|status| status.id == task.status) {
                continue;
            }
            if let Some(fallback) = statuses
                .iter()
                .find(|status| status.kind == task.status_kind)
                .or_else(|| statuses.iter().find(|status| status.default))
                .or_else(|| statuses.first())
            {
                task.status = fallback.id.clone();
            }
        }
        if self.status_filter.is_some() {
            self.status_filter = None;
        }
        self.replace_config(next)?;
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        for task in &updates {
            store.write_task(task)?;
        }
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        Ok(Outcome::notice(format!(
            "Applied status template '{}'",
            template.name
        )))
    }

    fn reset_status_target(&mut self, target: StatusTarget) -> Result<Outcome, EngineError> {
        let mut next = self.config.clone();
        let (cleared, label, inherited) = match &target {
            StatusTarget::Workspace => {
                return Err(EngineError::InvalidStatus(
                    "The workspace catalogue cannot be reset".to_owned(),
                ));
            }
            StatusTarget::Space(space) => (
                next.clear_space_statuses(space),
                format!("Space '{space}'"),
                next.statuses_for_space(space).to_vec(),
            ),
            StatusTarget::Folder(folder) => (
                next.clear_folder_statuses(folder),
                format!("Folder '{folder}'"),
                next.statuses_for_folder(folder).to_vec(),
            ),
            StatusTarget::List(list) => (
                next.clear_list_statuses(list),
                format!("List '{list}'"),
                next.statuses_for_list(Some(list)).to_vec(),
            ),
        };
        if !cleared {
            return Err(EngineError::InvalidStatus(format!(
                "{label} already inherits its parent statuses"
            )));
        }
        let in_scope = |task: &Task| task_in_status_scope(&next, task, &target);
        let updates: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| in_scope(task))
            .filter_map(|task| {
                if inherited.iter().any(|status| status.id == task.status) {
                    return None;
                }
                let fallback = inherited
                    .iter()
                    .find(|status| status.kind == task.status_kind)
                    .or_else(|| inherited.iter().find(|status| status.default))
                    .or_else(|| inherited.first())?;
                let mut task = task.clone();
                task.status = fallback.id.clone();
                task.activity
                    .push(ActivityEntry::new("status", "changed the status"));
                Some(task)
            })
            .collect();
        for task in &mut self.tasks {
            if !in_scope(task) || inherited.iter().any(|status| status.id == task.status) {
                continue;
            }
            if let Some(fallback) = inherited
                .iter()
                .find(|status| status.kind == task.status_kind)
                .or_else(|| inherited.iter().find(|status| status.default))
                .or_else(|| inherited.first())
            {
                task.status = fallback.id.clone();
            }
        }
        if self.status_filter.is_some() {
            self.status_filter = None;
        }
        self.replace_config(next)?;

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        for task in &updates {
            store.write_task(task)?;
        }
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        Ok(Outcome::notice(format!(
            "{label} now inherits its parent statuses"
        )))
    }

    fn add_task_type(
        &mut self,
        name: String,
        color: String,
        icon: String,
        space: Option<String>,
        folder: Option<String>,
        list: Option<String>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = validate_task_type_name(name)?;
        let color = validate_task_type_color(color)?;
        let icon = validate_task_type_icon(icon)?;
        let (space, folder, list) =
            self.resolve_definition_scope(space.as_deref(), folder.as_deref(), list.as_deref())?;
        let mut next = self.config.clone();
        if next
            .task_types
            .iter()
            .any(|task_type| task_type.name.eq_ignore_ascii_case(&name))
        {
            return Err(EngineError::InvalidTaskType(format!(
                "A task type named '{name}' already exists"
            )));
        }
        let mut id = slugify(&name);
        if next.task_types.iter().any(|task_type| task_type.id == id) {
            let base = id.clone();
            let mut suffix = 2;
            while next.task_types.iter().any(|task_type| task_type.id == id) {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
        }
        next.task_types.push(TaskTypeDef {
            id,
            name: name.clone(),
            color,
            icon,
            space,
            folder,
            list,
        });
        self.replace_config(next)?;
        Ok(Outcome::notice(format!("Task type '{name}' added")))
    }

    fn update_task_type(
        &mut self,
        id: &str,
        name: String,
        color: String,
        icon: String,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = validate_task_type_name(name)?;
        let color = validate_task_type_color(color)?;
        let icon = validate_task_type_icon(icon)?;
        let mut next = self.config.clone();
        if next
            .task_types
            .iter()
            .any(|task_type| task_type.id != id && task_type.name.eq_ignore_ascii_case(&name))
        {
            return Err(EngineError::InvalidTaskType(format!(
                "A task type named '{name}' already exists"
            )));
        }
        let task_type = next
            .task_types
            .iter_mut()
            .find(|task_type| task_type.id == id)
            .ok_or_else(|| {
                EngineError::InvalidTaskType(format!("Task type '{id}' was not found"))
            })?;
        task_type.name = name;
        task_type.color = color;
        task_type.icon = icon;
        self.replace_config(next)?;
        Ok(Outcome::notice("Task type updated"))
    }

    fn delete_task_type(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let position = next
            .task_types
            .iter()
            .position(|task_type| task_type.id == id)
            .ok_or_else(|| {
                EngineError::InvalidTaskType(format!("Task type '{id}' was not found"))
            })?;
        if id.eq_ignore_ascii_case(&crate::model::default_task_type()) {
            return Err(EngineError::InvalidTaskType(
                "The default task type cannot be deleted".to_owned(),
            ));
        }
        next.task_types.remove(position);
        let fallback = crate::model::default_task_type();
        if !next
            .task_types
            .iter()
            .any(|task_type| task_type.id == fallback)
        {
            next.task_types.insert(
                0,
                TaskTypeDef {
                    id: fallback.clone(),
                    name: "Task".to_owned(),
                    color: crate::model::default_task_type_color(),
                    icon: "list".to_owned(),
                    space: None,
                    folder: None,
                    list: None,
                },
            );
        }
        if self
            .task_type_filter
            .as_deref()
            .is_some_and(|current| current.eq_ignore_ascii_case(id))
        {
            self.task_type_filter = None;
        }
        for saved in &mut next.saved_filters {
            if saved
                .task_type_filter
                .as_deref()
                .is_some_and(|current| current.eq_ignore_ascii_case(id))
            {
                saved.task_type_filter = None;
            }
        }
        for view in &mut next.views {
            if view
                .settings
                .task_type_filter
                .as_deref()
                .is_some_and(|current| current.eq_ignore_ascii_case(id))
            {
                view.settings.task_type_filter = None;
            }
        }

        let updates: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| task.task_type.eq_ignore_ascii_case(id))
            .map(|task| {
                let mut task = task.clone();
                task.task_type = fallback.clone();
                task.activity
                    .push(ActivityEntry::new("task_type", "changed the task type"));
                task
            })
            .collect();
        for task in &mut self.tasks {
            if task.task_type.eq_ignore_ascii_case(id) {
                task.task_type = fallback.clone();
                task.activity
                    .push(ActivityEntry::new("task_type", "changed the task type"));
            }
        }
        self.replace_config(next)?;

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        for task in &updates {
            store.write_task(task)?;
        }
        Ok(Outcome::notice("Task type deleted"))
    }

    fn reorder_task_type(&mut self, id: &str, offset: isize) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let index = next
            .task_types
            .iter()
            .position(|task_type| task_type.id == id)
            .ok_or_else(|| {
                EngineError::InvalidTaskType(format!("Task type '{id}' was not found"))
            })?;
        let target = (index as isize + offset)
            .clamp(0, next.task_types.len().saturating_sub(1) as isize)
            as usize;
        if target != index {
            let task_type = next.task_types.remove(index);
            next.task_types.insert(target, task_type);
        }
        self.replace_config(next)?;
        Ok(Outcome::notice("Task type order updated"))
    }

    fn add_person(
        &mut self,
        name: String,
        email: String,
        title: String,
        color: String,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = validate_person_name(name)?;
        let mut next = self.config.clone();
        if next
            .people
            .iter()
            .any(|person| person.name.eq_ignore_ascii_case(&name))
        {
            return Err(EngineError::InvalidField(format!(
                "A person named '{name}' already exists"
            )));
        }
        let mut id = slugify(&name);
        if next.people.iter().any(|person| person.id == id) {
            let base = id.clone();
            let mut suffix = 2;
            while next.people.iter().any(|person| person.id == id) {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
        }
        next.people.push(Person {
            id,
            name: name.clone(),
            email: email.trim().to_owned(),
            title: title.trim().to_owned(),
            color,
            kind: "person".to_owned(),
            active: true,
            archived: false,
        });
        self.replace_config(next)?;
        Ok(Outcome::notice(format!("Person '{name}' added")))
    }

    fn update_person(
        &mut self,
        id: &str,
        name: String,
        email: String,
        title: String,
        color: String,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = validate_person_name(name)?;
        let mut next = self.config.clone();
        let index = next
            .people
            .iter()
            .position(|person| person.id == id)
            .ok_or_else(|| EngineError::InvalidField(format!("Person '{id}' was not found")))?;
        if next
            .people
            .iter()
            .any(|person| person.id != id && person.name.eq_ignore_ascii_case(&name))
        {
            return Err(EngineError::InvalidField(format!(
                "A person named '{name}' already exists"
            )));
        }
        let old_name = next.people[index].name.clone();
        next.people[index].name = name.clone();
        next.people[index].email = email.trim().to_owned();
        next.people[index].title = title.trim().to_owned();
        next.people[index].color = color;

        let renamed = !old_name.eq_ignore_ascii_case(&name);
        let updates: Vec<Task> = if renamed {
            self.tasks
                .iter()
                .filter(|task| task_references_person(task, &old_name))
                .map(|task| {
                    let mut task = task.clone();
                    task.activity.push(ActivityEntry::new(
                        "assignees",
                        format!("renamed {old_name} to {name}"),
                    ));
                    rename_person_references(&mut task, &old_name, &name);
                    task
                })
                .collect()
        } else {
            Vec::new()
        };
        for updated in &updates {
            if let Some(task) = self
                .tasks
                .iter_mut()
                .find(|task| task.key() == updated.key())
            {
                *task = updated.clone();
            }
        }
        self.replace_config(next)?;
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        for task in &updates {
            store.write_task(task)?;
        }
        Ok(Outcome::notice("Person updated"))
    }

    fn set_person_active(&mut self, id: &str, active: bool) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let index = next
            .people
            .iter()
            .position(|person| person.id == id)
            .ok_or_else(|| EngineError::InvalidField(format!("Person '{id}' was not found")))?;
        if next.people[index].active == active {
            return Ok(Outcome::none());
        }
        next.people[index].active = active;
        let name = next.people[index].name.clone();
        self.replace_config(next)?;
        Ok(Outcome::notice(if active {
            format!("{name} reactivated")
        } else {
            format!("{name} deactivated")
        }))
    }

    fn set_person_kind(&mut self, id: &str, kind: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let kind = if kind.trim().eq_ignore_ascii_case("agent") {
            "agent".to_owned()
        } else {
            "person".to_owned()
        };
        let mut next = self.config.clone();
        let index = next
            .people
            .iter()
            .position(|person| person.id == id)
            .ok_or_else(|| EngineError::InvalidField(format!("Person '{id}' was not found")))?;
        if next.people[index].kind == kind {
            return Ok(Outcome::none());
        }
        next.people[index].kind = kind.clone();
        let name = next.people[index].name.clone();
        self.replace_config(next)?;
        Ok(Outcome::notice(if kind == "agent" {
            format!("{name} is now an AI agent")
        } else {
            format!("{name} is now a person")
        }))
    }

    fn delete_person(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let index = next
            .people
            .iter()
            .position(|person| person.id == id)
            .ok_or_else(|| EngineError::InvalidField(format!("Person '{id}' was not found")))?;
        if next.people.len() <= 1 {
            return Err(EngineError::InvalidField(
                "A workspace needs at least one person".to_owned(),
            ));
        }
        let name = next.people.remove(index).name;
        let updates: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| task_has_assignee(task, &name))
            .map(|task| {
                let mut task = task.clone();
                clear_person_references(&mut task, &name);
                task.activity
                    .push(ActivityEntry::new("assignees", format!("removed {name}")));
                task
            })
            .collect();
        for updated in &updates {
            if let Some(task) = self
                .tasks
                .iter_mut()
                .find(|task| task.key() == updated.key())
            {
                *task = updated.clone();
            }
        }
        self.replace_config(next)?;
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        for task in &updates {
            store.write_task(task)?;
        }
        Ok(Outcome::notice("Person removed"))
    }

    /// Resolves a tag to the spelling used by the tasks, ignoring case and a
    /// leading `#`.
    fn canonical_tag(&self, tag: &str) -> Result<String, EngineError> {
        let needle = tag.trim().trim_start_matches('#').trim();
        let variants: Vec<String> = self.tag_usage().into_iter().map(|(tag, _)| tag).collect();
        variants
            .iter()
            .find(|existing| existing.as_str() == needle)
            .or_else(|| {
                variants
                    .iter()
                    .find(|existing| existing.eq_ignore_ascii_case(needle))
            })
            .cloned()
            .ok_or_else(|| EngineError::InvalidTag(format!("Tag '#{needle}' was not found")))
    }

    fn rename_tag(&mut self, from: &str, to: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let source = self.canonical_tag(from)?;
        let requested = validate_tag_name(to)?;
        // Renaming onto an existing spelling is a merge. Keep the spelling
        // already used by the workspace so no case variant is left behind.
        let target = if requested.eq_ignore_ascii_case(&source) {
            requested
        } else {
            self.canonical_tag(&requested).unwrap_or(requested)
        };
        if target == source {
            return Ok(Outcome::notice(format!("Tag #{source} is unchanged")));
        }
        let count = self.apply_tag_change(&source, Some(&target))?;
        Ok(Outcome::notice(format!(
            "Renamed tag #{source} to #{target} on {count} task{}",
            if count == 1 { "" } else { "s" }
        )))
    }

    fn delete_tag(&mut self, tag: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let source = self.canonical_tag(tag)?;
        let count = self.apply_tag_change(&source, None)?;
        Ok(Outcome::notice(format!(
            "Deleted tag #{source} from {count} task{}",
            if count == 1 { "" } else { "s" }
        )))
    }

    fn merge_tags(&mut self, from: &str, into: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let source = self.canonical_tag(from)?;
        let target = self.canonical_tag(into)?;
        if source == target {
            return Ok(Outcome::notice(format!("Tag #{source} is already merged")));
        }
        let count = self.apply_tag_change(&source, Some(&target))?;
        Ok(Outcome::notice(format!(
            "Merged tag #{source} into #{target} on {count} task{}",
            if count == 1 { "" } else { "s" }
        )))
    }

    /// Applies a rename (`Some`) or delete (`None`) to every task and to the
    /// saved filters, views, and templates that referenced the tag. Writes the
    /// changed task files and persists the updated workspace config.
    fn apply_tag_change(
        &mut self,
        source: &str,
        target: Option<&str>,
    ) -> Result<usize, EngineError> {
        let mut updates: Vec<Task> = Vec::new();
        for task in &self.tasks {
            if !task.tags.iter().any(|tag| tag.eq_ignore_ascii_case(source)) {
                continue;
            }
            let mut changed = task.clone();
            let mut tags: Vec<String> = Vec::new();
            for tag in &changed.tags {
                let next = if tag.eq_ignore_ascii_case(source) {
                    target.map(str::to_owned)
                } else {
                    Some(tag.clone())
                };
                let Some(next) = next else {
                    continue;
                };
                if !tags
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&next))
                {
                    tags.push(next);
                }
            }
            if tags != changed.tags {
                changed.tags = tags;
                changed.activity.push(ActivityEntry::new(
                    "tags",
                    match target {
                        Some(target) => format!("renamed tag #{source} to #{target}"),
                        None => format!("removed tag #{source}"),
                    },
                ));
                updates.push(changed);
            }
        }

        let mut next = self.config.clone();
        let mut config_changed = false;
        for saved in &mut next.saved_filters {
            if saved
                .tag_filter
                .as_ref()
                .is_some_and(|tag| tag.eq_ignore_ascii_case(source))
            {
                saved.tag_filter = target.map(str::to_owned);
                config_changed = true;
            }
        }
        for view in &mut next.views {
            if view
                .settings
                .tag_filter
                .as_ref()
                .is_some_and(|tag| tag.eq_ignore_ascii_case(source))
            {
                view.settings.tag_filter = target.map(str::to_owned);
                config_changed = true;
            }
        }
        for template in &mut next.task_templates {
            if !template
                .tags
                .iter()
                .any(|tag| tag.eq_ignore_ascii_case(source))
            {
                continue;
            }
            let mut tags: Vec<String> = Vec::new();
            for tag in &template.tags {
                let next = if tag.eq_ignore_ascii_case(source) {
                    target.map(str::to_owned)
                } else {
                    Some(tag.clone())
                };
                let Some(next) = next else {
                    continue;
                };
                if !tags
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&next))
                {
                    tags.push(next);
                }
            }
            template.tags = tags;
            config_changed = true;
        }

        {
            let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
            for task in &updates {
                store.write_task(task)?;
            }
        }
        for updated in &updates {
            if let Some(task) = self
                .tasks
                .iter_mut()
                .find(|task| task.key() == updated.key())
            {
                *task = updated.clone();
            }
        }
        if !updates.is_empty() {
            self.tasks.sort_by(compare_tasks);
        }
        if config_changed {
            self.replace_config(next)?;
        }
        if self
            .tag_filter
            .as_ref()
            .is_some_and(|tag| tag.eq_ignore_ascii_case(source))
        {
            self.tag_filter = target.map(str::to_owned);
        }
        Ok(updates.len())
    }

    fn create_whiteboard(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = validate_whiteboard_name(name)?;
        let mut next = self.config.clone();
        let mut id = slugify(&name);
        if id.is_empty() {
            id = "whiteboard".to_owned();
        }
        let base = id.clone();
        let mut suffix = 2;
        while next.whiteboards.iter().any(|board| board.id == id) {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        next.whiteboards
            .push(Whiteboard::new(id.clone(), name.clone()));
        self.replace_config(next)?;
        let mut outcome = Outcome::whiteboard(id);
        outcome.notice = Some(format!("Whiteboard '{name}' created"));
        Ok(outcome)
    }

    fn update_whiteboard(&mut self, board: Whiteboard) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let id = board.id.trim().to_owned();
        let position = self
            .config
            .whiteboards
            .iter()
            .position(|existing| existing.id == id)
            .ok_or_else(|| EngineError::InvalidField(format!("Whiteboard '{id}' was not found")))?;
        let name = validate_whiteboard_name(board.name.clone())?;
        let mut next = self.config.clone();
        let created_at = next.whiteboards[position].created_at;
        let mut board = board;
        board.id = id.clone();
        board.name = name;
        board.created_at = created_at;
        board.updated_at = Utc::now();
        next.whiteboards[position] = board;
        self.replace_config(next)?;
        let mut outcome = Outcome::whiteboard(id);
        outcome.notice = Some("Whiteboard saved".to_owned());
        Ok(outcome)
    }

    fn delete_whiteboard(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let before = next.whiteboards.len();
        next.whiteboards.retain(|board| board.id != id);
        if next.whiteboards.len() == before {
            return Err(EngineError::InvalidField(format!(
                "Whiteboard '{id}' was not found"
            )));
        }
        self.replace_config(next)?;
        Ok(Outcome::notice("Whiteboard deleted"))
    }

    fn add_automation(
        &mut self,
        name: String,
        trigger: AutomationTrigger,
        action: AutomationAction,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = validate_automation_name(name)?;
        let mut next = self.config.clone();
        let mut id = slugify(&name);
        if id.is_empty() {
            id = "automation".to_owned();
        }
        let base = id.clone();
        let mut suffix = 2;
        while next
            .automations
            .iter()
            .any(|automation| automation.id == id)
        {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        next.automations
            .push(Automation::new(id.clone(), name.clone(), trigger, action));
        self.replace_config(next)?;
        let mut outcome = Outcome::automation(id);
        outcome.notice = Some(format!("Automation '{name}' created"));
        Ok(outcome)
    }

    fn update_automation(&mut self, automation: Automation) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let id = automation.id.trim().to_owned();
        let name = validate_automation_name(automation.name.clone())?;
        let mut next = self.config.clone();
        let position = next
            .automations
            .iter()
            .position(|existing| existing.id == id)
            .ok_or_else(|| EngineError::InvalidField(format!("Automation '{id}' was not found")))?;
        let mut automation = automation;
        automation.id = id.clone();
        automation.name = name;
        // Editing a definition never rewrites its run history; that is only
        // cleared explicitly.
        automation.runs = std::mem::take(&mut next.automations[position].runs);
        next.automations[position] = automation;
        self.replace_config(next)?;
        let mut outcome = Outcome::automation(id);
        outcome.notice = Some("Automation updated".to_owned());
        Ok(outcome)
    }

    fn set_automation_enabled(&mut self, id: &str, enabled: bool) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let automation = next
            .automations
            .iter_mut()
            .find(|automation| automation.id == id)
            .ok_or_else(|| EngineError::InvalidField(format!("Automation '{id}' was not found")))?;
        automation.enabled = enabled;
        self.replace_config(next)?;
        Ok(Outcome::notice(if enabled {
            "Automation enabled"
        } else {
            "Automation paused"
        }))
    }

    fn delete_automation(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let before = next.automations.len();
        next.automations.retain(|automation| automation.id != id);
        if next.automations.len() == before {
            return Err(EngineError::InvalidField(format!(
                "Automation '{id}' was not found"
            )));
        }
        self.replace_config(next)?;
        Ok(Outcome::notice("Automation deleted"))
    }

    fn clear_automation_runs(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        let automation = next
            .automations
            .iter_mut()
            .find(|automation| automation.id == id)
            .ok_or_else(|| EngineError::InvalidField(format!("Automation '{id}' was not found")))?;
        automation.runs.clear();
        self.replace_config(next)?;
        Ok(Outcome::notice("Automation history cleared"))
    }

    /// Runs every enabled automation that matches the change and records one
    /// history entry per fired automation. A failed action is recorded but
    /// never stops the remaining automations.
    fn run_automations(
        &mut self,
        task: &mut Task,
        events: &[AutomationEvent],
    ) -> Result<(), EngineError> {
        if events.is_empty() || self.config.automations.is_empty() {
            return Ok(());
        }
        let automations = self.config.automations.clone();
        let mut recorded = Vec::new();
        for automation in automations {
            if !automation.enabled || !automation_matches(&automation, task, events) {
                continue;
            }
            let (applied, error) = match &automation.action {
                AutomationAction::SetStatus { status } => {
                    let next = self
                        .config
                        .statuses_for_list(task.list.as_deref())
                        .iter()
                        .find(|candidate| {
                            candidate.id.eq_ignore_ascii_case(status)
                                || candidate.name.eq_ignore_ascii_case(status)
                        })
                        .cloned();
                    match next {
                        Some(next) if task.status != next.id => {
                            task.status = next.id;
                            task.status_kind = next.kind;
                            task.status_name = next.name;
                            task.status_color = next.color;
                            (true, None)
                        }
                        Some(_) => (false, None),
                        None => (false, Some(format!("Status \"{status}\" was not found"))),
                    }
                }
                AutomationAction::SetPriority { priority } => {
                    if task.priority != *priority {
                        task.priority = *priority;
                        (true, None)
                    } else {
                        (false, None)
                    }
                }
                AutomationAction::AddAssignee { person } => {
                    if !task
                        .assignees
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(person))
                    {
                        task.assignees.push(person.clone());
                        (true, None)
                    } else {
                        (false, None)
                    }
                }
                AutomationAction::AddTag { tag } => {
                    if !task
                        .tags
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(tag))
                    {
                        task.tags.push(tag.clone());
                        (true, None)
                    } else {
                        (false, None)
                    }
                }
                AutomationAction::SetDueDate { offset_days } => {
                    let next = self
                        .today()
                        .checked_add_signed(chrono::Duration::days(*offset_days));
                    match next {
                        Some(next) if task.due_date != Some(next) => {
                            task.due_date = Some(next);
                            (true, None)
                        }
                        Some(_) => (false, None),
                        None => (false, Some("Could not calculate the due date".to_owned())),
                    }
                }
                AutomationAction::AddComment { body } => {
                    let mut comment = crate::model::Comment::new(body);
                    comment.author = "Automation".to_owned();
                    task.comments.push(comment);
                    (true, None)
                }
            };
            if applied {
                task.activity.push(ActivityEntry::new(
                    "automation",
                    format!(
                        "Automation '{}': {}",
                        automation.name,
                        automation.action.label()
                    ),
                ));
            } else if let Some(error) = &error {
                task.activity.push(ActivityEntry::new(
                    "automation",
                    format!("Automation '{}' failed: {error}", automation.name),
                ));
            }
            recorded.push((
                automation.id.clone(),
                AutomationRun {
                    at: Utc::now(),
                    trigger: automation.trigger.label(),
                    task_key: task.key(),
                    task_title: task.title.clone(),
                    action: automation.action.label(),
                    error,
                },
            ));
        }
        if recorded.is_empty() {
            return Ok(());
        }
        for (id, run) in recorded {
            if let Some(automation) = self
                .config
                .automations
                .iter_mut()
                .find(|automation| automation.id == id)
            {
                automation.push_run(run);
            }
        }
        self.save_config()?;
        Ok(())
    }

    fn add_field(&mut self, spec: FieldSpec) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = validate_field_name(spec.name.clone())?;
        let kind = spec.kind;
        let (space, folder, list) = self.resolve_field_scope(&spec)?;
        let id = next_field_id(&self.config.fields, &name);
        let mut field = FieldDef::new(id.clone(), name.clone(), kind);
        field.space = space;
        field.folder = folder;
        field.list = list;
        apply_field_spec(&mut field, spec)?;

        let mut next = self.config.clone();
        next.fields.push(field);
        let column = ColumnConfig::new(column_id_for_field(&id), true, kind.default_width());
        next.columns.push(column.clone());
        for view in &mut next.views {
            if !view.settings.columns.is_empty() {
                view.settings.columns.push(column.clone());
            }
        }
        self.replace_config(next)?;
        Ok(Outcome::notice(format!("Column '{name}' added")))
    }

    fn resolve_field_scope(&self, spec: &FieldSpec) -> Result<DefinitionScope, EngineError> {
        self.resolve_definition_scope(
            spec.space.as_deref(),
            spec.folder.as_deref(),
            spec.list.as_deref(),
        )
    }

    fn resolve_definition_scope(
        &self,
        space: Option<&str>,
        folder: Option<&str>,
        list: Option<&str>,
    ) -> Result<DefinitionScope, EngineError> {
        let clean = |value: Option<&str>| {
            value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        if let Some(list) = clean(list) {
            let canonical = self
                .lists
                .iter()
                .find(|candidate| candidate.eq_ignore_ascii_case(&list))
                .cloned()
                .ok_or_else(|| EngineError::ListNotFound(list.clone()))?;
            return Ok((None, None, Some(canonical)));
        }
        if let Some(folder) = clean(folder) {
            let canonical = self
                .folders
                .iter()
                .find(|candidate| candidate.eq_ignore_ascii_case(&folder))
                .cloned()
                .ok_or_else(|| {
                    EngineError::InvalidList(format!("Folder '{folder}' was not found"))
                })?;
            return Ok((None, Some(canonical), None));
        }
        if let Some(space) = clean(space) {
            let canonical = self
                .spaces
                .iter()
                .find(|candidate| candidate.eq_ignore_ascii_case(&space))
                .cloned()
                .ok_or_else(|| {
                    EngineError::InvalidList(format!("Space '{space}' was not found"))
                })?;
            return Ok((Some(canonical), None, None));
        }
        Ok((None, None, None))
    }

    fn update_field(&mut self, id: &str, spec: FieldSpec) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = validate_field_name(spec.name.clone())?;
        let mut next = self.config.clone();
        let field = next
            .fields
            .iter_mut()
            .find(|field| field.id == id)
            .ok_or_else(|| EngineError::InvalidField(format!("Field '{id}' was not found")))?;
        field.name = name;
        apply_field_spec(field, spec)?;
        self.replace_config(next)?;
        Ok(Outcome::notice("Column updated"))
    }

    fn delete_field(&mut self, id: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        if !self.config.fields.iter().any(|field| field.id == id) {
            return Err(EngineError::InvalidField(format!(
                "Field '{id}' was not found"
            )));
        }

        let mut next = self.config.clone();
        next.fields.retain(|field| field.id != id);
        next.columns
            .retain(|column| crate::view::field_id_from_column(&column.id) != Some(id));
        for view in &mut next.views {
            view.settings
                .columns
                .retain(|column| crate::view::field_id_from_column(&column.id) != Some(id));
        }
        self.replace_config(next)?;

        let updates: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| task.fields.contains_key(id))
            .map(|task| {
                let mut task = task.clone();
                task.fields.remove(id);
                task
            })
            .collect();
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        for task in &updates {
            store.write_task(task)?;
        }
        for task in &mut self.tasks {
            task.fields.remove(id);
        }

        Ok(Outcome::notice("Column removed"))
    }

    fn set_task_field(
        &mut self,
        key: &str,
        field_id: &str,
        value: Option<FieldValue>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let field = self.config.field(field_id).cloned().ok_or_else(|| {
            EngineError::InvalidField(format!("Field '{field_id}' was not found"))
        })?;
        let value = normalize_field_value(&field, value)?;

        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        task.set_field(field_id, value);
        let key = task.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        Ok(Outcome::updated(key))
    }

    fn set_sort(
        &mut self,
        column: Option<String>,
        descending: bool,
        then_by: Vec<SortSpec>,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        next.sort = column.map(|column| {
            let mut sort = SortSpec::new(column, descending);
            sort.then_by = then_by;
            sort
        });
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn add_sort(&mut self, column: String, descending: bool) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let mut next = self.config.clone();
        match &mut next.sort {
            Some(sort) => {
                if sort.column == column {
                    sort.descending = descending;
                } else {
                    sort.then_by.retain(|then| then.column != column);
                    sort.then_by.push(SortSpec::new(column, descending));
                }
            }
            None => next.sort = Some(SortSpec::new(column, descending)),
        }
        self.replace_config(next)?;
        Ok(Outcome::none())
    }

    fn set_task_order(&mut self, keys: Vec<TaskKey>) -> Result<Outcome, EngineError> {
        self.require_store()?;
        if keys.is_empty() {
            return Ok(Outcome::none());
        }
        let mut changed = Vec::new();
        for (index, key) in keys.iter().enumerate() {
            let order = (index + 1) as f64;
            if let Some(task) = self.tasks.iter().find(|task| task.key() == *key) {
                if task.order != Some(order) {
                    let mut task = task.clone();
                    task.order = Some(order);
                    changed.push(task);
                }
            }
        }
        if changed.is_empty() {
            return Ok(Outcome::none());
        }
        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        for task in &changed {
            store.write_task(task)?;
        }
        for task in changed {
            if let Some(slot) = self.tasks.iter_mut().find(|slot| slot.key() == task.key()) {
                *slot = task;
            }
        }
        self.tasks.sort_by(compare_tasks);
        self.apply_status_catalog();
        Ok(Outcome::none())
    }

    fn apply_status_catalog(&mut self) {
        let config = &self.config;
        for task in &mut self.tasks {
            let statuses = config.statuses_for_list(task.list.as_deref());
            let known = statuses
                .iter()
                .find(|status| status.id == task.status)
                .or_else(|| {
                    statuses
                        .iter()
                        .find(|status| status.name.eq_ignore_ascii_case(task.status.trim()))
                });
            if let Some(def) = known {
                task.status = def.id.clone();
                task.status_kind = def.kind;
                task.status_name = def.name.clone();
                task.status_color = def.color.clone();
            } else if !task.status.trim().is_empty() {
                // Keep status strings written by another tool instead of
                // silently changing the file's meaning.
                task.status_kind = Status::Todo;
                task.status_name = task.status.clone();
                task.status_color = "#87909E".to_owned();
            } else {
                let fallback = statuses
                    .iter()
                    .find(|status| status.kind == task.status_kind)
                    .or_else(|| statuses.iter().find(|status| status.default))
                    .or_else(|| statuses.first())
                    .unwrap_or_else(|| config.default_status());
                task.status = fallback.id.clone();
                task.status_kind = fallback.kind;
                task.status_name = fallback.name.clone();
                task.status_color = fallback.color.clone();
            }
        }
    }

    fn refresh(&mut self) -> Result<Outcome, EngineError> {
        self.reload_from_store(true)?;
        Ok(Outcome::notice("Refreshed from disk"))
    }

    /// The hidden backup folder for the open workspace, if it has one.
    pub fn default_backup_dir(&self) -> Option<PathBuf> {
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.workspace
                .as_ref()
                .and_then(|workspace| workspace.root.as_deref())
                .map(backup::default_backup_dir)
        }
    }

    /// Completed workspace backups, newest first.
    pub fn backups(&self) -> Result<Vec<BackupInfo>, EngineError> {
        let root = self.local_workspace_root()?;
        Ok(backup::list_backups(&root)?)
    }

    /// Summarizes files under `tasks/.maham/assets`. The web build has no
    /// filesystem access, so it reports an empty store.
    pub fn attachment_usage(&self) -> AttachmentUsage {
        #[cfg(target_arch = "wasm32")]
        {
            return AttachmentUsage::default();
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(root) = self
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.root.as_ref())
            else {
                return AttachmentUsage::default();
            };
            let assets = root.join("tasks").join(".maham").join("assets");
            let mut files = Vec::new();
            collect_asset_files(&assets, "", &mut files);
            let total_bytes = files.iter().map(|(_, bytes)| *bytes).sum();
            let marks = read_workspace_markdown(&root.join("tasks"));
            let mut unused_files = 0;
            let mut unused_bytes = 0;
            for (path, bytes) in &files {
                if !asset_is_referenced(path, &marks) {
                    unused_files += 1;
                    unused_bytes += *bytes;
                }
            }
            files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let largest = files
                .iter()
                .take(8)
                .map(|(name, bytes)| AttachmentUsageFile {
                    name: name.clone(),
                    bytes: *bytes,
                })
                .collect();
            AttachmentUsage {
                files: files.len(),
                total_bytes,
                unused_files,
                unused_bytes,
                largest,
            }
        }
    }

    /// Deletes assets under `tasks/.maham/assets` that no live task, Doc,
    /// trashed task, or archived page references. Backups keep their own copies,
    /// so removing an asset never changes an existing backup.
    fn cleanup_unused_assets(&mut self) -> Result<Outcome, EngineError> {
        self.require_store()?;
        #[cfg(target_arch = "wasm32")]
        {
            return Ok(Outcome::notice(
                "Attachment cleanup is only available in the desktop app",
            ));
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = self.local_workspace_root()?;
            let marks = read_workspace_markdown(&root.join("tasks"));
            let assets = self
                .store
                .as_ref()
                .ok_or(EngineError::NoWorkspace)?
                .list_assets()?;
            let mut removed = 0;
            let mut removed_bytes = 0_u64;
            for path in assets {
                if asset_is_referenced(&path, &marks) {
                    continue;
                }
                let bytes = self
                    .store
                    .as_ref()
                    .map(|store| store.asset_size(&path).unwrap_or(0))
                    .unwrap_or(0);
                self.store
                    .as_mut()
                    .ok_or(EngineError::NoWorkspace)?
                    .delete_asset(&path)?;
                removed += 1;
                removed_bytes += bytes;
            }
            if removed == 0 {
                return Ok(Outcome::notice("No unused attachments to remove"));
            }
            Ok(Outcome::notice(format!(
                "Removed {removed} unused {} ({})",
                if removed == 1 { "file" } else { "files" },
                format_asset_bytes(removed_bytes)
            )))
        }
    }

    /// Resolves the folder that holds `tasks/`, rejecting stores that only
    /// live in memory or in a browser repository.
    fn local_workspace_root(&self) -> Result<PathBuf, EngineError> {
        #[cfg(target_arch = "wasm32")]
        {
            Err(EngineError::UnsupportedOnWeb)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.workspace
                .as_ref()
                .and_then(|workspace| workspace.root.clone())
                .ok_or_else(|| {
                    EngineError::Store(StoreError::Unsupported(
                        "Backups need a local workspace folder".to_owned(),
                    ))
                })
        }
    }

    fn create_backup(&mut self) -> Result<Outcome, EngineError> {
        let root = self.local_workspace_root()?;
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let backup = backup::create_backup(&root, &stamp)?;
        Ok(Outcome::notice(format!("Backup {} created", backup.name)))
    }

    fn export_tasks(
        &mut self,
        destination: PathBuf,
        format: ExportFormat,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        self.local_workspace_root()?;
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let path = backup::export_tasks(
            &self.tasks,
            &self.config.fields,
            &destination,
            format,
            &stamp,
        )?;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Ok(Outcome::notice(format!(
            "Exported {} tasks to {name}",
            self.tasks.len()
        )))
    }

    fn export_list(
        &mut self,
        name: String,
        destination: PathBuf,
        format: ExportFormat,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        self.local_workspace_root()?;
        let name = name.trim().to_owned();
        let list = self
            .lists
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(&name))
            .cloned()
            .ok_or_else(|| EngineError::ListNotFound(name.clone()))?;
        let tasks: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| task.list.as_deref() == Some(list.as_str()))
            .cloned()
            .collect();
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let path = backup::export_tasks(&tasks, &self.config.fields, &destination, format, &stamp)?;
        let file = path
            .file_name()
            .map(|file| file.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Ok(Outcome::notice(format!(
            "Exported {} {} from {} to {file}",
            tasks.len(),
            if tasks.len() == 1 { "task" } else { "tasks" },
            list_name(&list)
        )))
    }

    fn export_folder(
        &mut self,
        name: String,
        destination: PathBuf,
        format: ExportFormat,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        self.local_workspace_root()?;
        let name = name.trim().to_owned();
        let folder = self
            .folders
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(&name))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Folder '{name}' was not found")))?;
        let space = list_space(&folder).unwrap_or_default();
        let folder_name = list_name(&folder);
        let tasks: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| {
                task.list.as_deref().is_some_and(|list| {
                    list_space(list) == Some(space) && list_folder(list) == Some(folder_name)
                })
            })
            .cloned()
            .collect();
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let path = backup::export_tasks(&tasks, &self.config.fields, &destination, format, &stamp)?;
        let file = path
            .file_name()
            .map(|file| file.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Ok(Outcome::notice(format!(
            "Exported {} {} from {} to {file}",
            tasks.len(),
            if tasks.len() == 1 { "task" } else { "tasks" },
            list_name(&folder)
        )))
    }

    fn export_space(
        &mut self,
        name: String,
        destination: PathBuf,
        format: ExportFormat,
    ) -> Result<Outcome, EngineError> {
        self.require_store()?;
        self.local_workspace_root()?;
        let name = name.trim().to_owned();
        let space = self
            .spaces
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(&name))
            .cloned()
            .ok_or_else(|| EngineError::InvalidList(format!("Space '{name}' was not found")))?;
        let tasks: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| {
                task.list
                    .as_deref()
                    .and_then(list_space)
                    .is_some_and(|owner| owner.eq_ignore_ascii_case(&space))
            })
            .cloned()
            .collect();
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let path = backup::export_tasks(&tasks, &self.config.fields, &destination, format, &stamp)?;
        let file = path
            .file_name()
            .map(|file| file.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Ok(Outcome::notice(format!(
            "Exported {} {} from {} to {file}",
            tasks.len(),
            if tasks.len() == 1 { "task" } else { "tasks" },
            space
        )))
    }

    fn git_sync(&mut self) -> Result<Outcome, EngineError> {
        let root = self
            .workspace
            .as_ref()
            .and_then(|workspace| workspace.root.clone())
            .ok_or_else(|| {
                EngineError::GitUnavailable(
                    "open a local workspace folder to use Git sync".to_owned(),
                )
            })?;

        let message = match self.selected_task() {
            Some(task) => format!("tasks: update '{}'", task.title.replace('\'', "")),
            None => "tasks: sync workspace".to_owned(),
        };
        self.git
            .sync(root, message)
            .map_err(EngineError::GitUnavailable)?;
        Ok(Outcome::notice("Git sync started"))
    }

    fn reload_from_store(&mut self, select_fallback: bool) -> Result<(), EngineError> {
        let (
            mut tasks,
            mut trash,
            mut lists,
            mut folders,
            mut spaces,
            mut archived_spaces,
            mut archived_lists,
            mut archived_folders,
            config,
        ) = {
            let Some(store) = self.store.as_ref() else {
                return Ok(());
            };
            (
                store.list_tasks()?,
                store.list_trash()?,
                store.list_lists()?,
                store.list_folders()?,
                store.list_spaces()?,
                store.list_archived_spaces()?,
                store.list_archived_lists()?,
                store.list_archived_folders()?,
                store.load_config().ok(),
            )
        };
        tasks.sort_by(compare_tasks);
        sort_trash(&mut trash);
        sort_lists(&mut lists);
        folders.sort_by_key(|name| name.to_lowercase());
        spaces.sort_by_key(|name| name.to_lowercase());
        archived_spaces.sort_by_key(|name| name.to_lowercase());
        archived_lists.sort_by_key(|name| name.to_lowercase());
        archived_folders.sort_by_key(|name| name.to_lowercase());
        self.tasks = tasks;
        self.trash = trash;
        self.lists = lists;
        self.folders = folders;
        self.spaces = spaces;
        self.archived_spaces = archived_spaces;
        self.archived_lists = archived_lists;
        self.archived_folders = archived_folders;
        match config {
            Some(mut config) => {
                config.normalize();
                self.config = config;
                self.config_error = None;
            }
            None => {
                self.config_error = Some(
                    "tasks/.maham.yaml could not be read; showing the default columns".to_owned(),
                );
            }
        }

        self.apply_status_catalog();
        if let ListFilter::List(name) = &self.list_filter {
            if !self.lists.iter().any(|list| list == name) {
                self.list_filter = ListFilter::Any;
            }
        }
        if let ListFilter::Space(space) = &self.list_filter {
            if !self.spaces.iter().any(|name| name == space) {
                self.list_filter = ListFilter::Any;
            }
        }
        if let ListFilter::Folder { space, folder } = &self.list_filter {
            let identity = list_key(space, folder);
            if !self
                .folders
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&identity))
            {
                self.list_filter = if self.spaces.iter().any(|name| name == space) {
                    ListFilter::Space(space.clone())
                } else {
                    ListFilter::Any
                };
            }
        }

        match self.selected_key.clone() {
            Some(key) if self.task(&key).is_some() => {}
            _ => {
                if select_fallback {
                    self.selected_key = self.first_open_task_key();
                } else {
                    self.selected_key = None;
                }
            }
        }
        Ok(())
    }

    fn first_open_task_key(&self) -> Option<TaskKey> {
        let visible = self.visible_tasks();
        visible
            .iter()
            .find(|task| !task.is_done())
            .or_else(|| visible.first())
            .map(|task| task.key())
    }

    /// The exact Markdown that would be written for a task. Handy for tests and
    /// for a future “copy as Markdown” action.
    pub fn render_task_markdown(&self, key: &str) -> Option<String> {
        self.task(key).map(serialize_task)
    }
}

/// Copies a task's attachments and cover into fresh asset files. The new
/// paths are recorded in `saved` so a later failure can remove them again.
fn copy_task_assets(
    store: &mut dyn TaskStore,
    task: &mut Task,
    saved: &mut Vec<String>,
) -> Result<(), EngineError> {
    let source_attachments = task.attachments.clone();
    let mut path_map = BTreeMap::new();
    let mut attachments = Vec::with_capacity(source_attachments.len());
    for (index, attachment) in source_attachments.iter().enumerate() {
        let bytes = store.read_asset(&attachment.path)?;
        let stored =
            store.save_asset(&format!("{}-{index}-{}", task.id, attachment.name), &bytes)?;
        saved.push(stored.clone());
        path_map.insert(attachment.path.clone(), stored.clone());
        attachments.push(Attachment::new(
            attachment.name.clone(),
            stored,
            bytes.len() as u64,
        ));
    }
    if let Some(cover) = task.cover.clone() {
        if let Some(stored) = path_map.get(&cover) {
            task.cover = Some(stored.clone());
        } else {
            let bytes = store.read_asset(&cover)?;
            let name = cover.rsplit('/').next().unwrap_or("cover");
            let stored = store.save_asset(&format!("{}-cover-{name}", task.id), &bytes)?;
            saved.push(stored.clone());
            task.cover = Some(stored);
        }
    }
    task.attachments = attachments;
    Ok(())
}

fn validate_list_name(name: &str) -> Result<(), EngineError> {
    if name.is_empty() {
        return Err(EngineError::InvalidList("A list needs a name".to_owned()));
    }
    if !is_valid_list_name(name) {
        return Err(EngineError::InvalidList(
            "Use a short name without / \\ : * ? \" < > | or reserved Windows names".to_owned(),
        ));
    }
    Ok(())
}

fn validate_space_name(name: &str) -> Result<(), EngineError> {
    if name.is_empty() {
        return Err(EngineError::InvalidList("A space needs a name".to_owned()));
    }
    if !is_valid_list_name(name) {
        return Err(EngineError::InvalidList(
            "Use a short space name without / \\ : * ? \" < > | or reserved Windows names"
                .to_owned(),
        ));
    }
    Ok(())
}

fn sort_lists(lists: &mut [String]) {
    lists.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
}

fn sort_trash(trash: &mut [TrashEntry]) {
    trash.sort_by(|a, b| {
        b.deleted_at
            .cmp(&a.deleted_at)
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Snapshots a list's tasks into a nested template tree. Tasks whose parent is
/// not in the set are promoted to roots so filtered Lists still round-trip.
fn capture_template_tasks(
    tasks: &[Task],
    today: NaiveDate,
    shift_dates: bool,
) -> Vec<TaskTemplate> {
    fn build(task: &Task, all: &[Task], today: NaiveDate, shift_dates: bool) -> TaskTemplate {
        let mut template = TaskTemplate::from_task(task.title.clone(), task);
        if shift_dates {
            template.due_offset_days = task.due_date.map(|due| (due - today).num_days());
            template.start_offset_days = task.start_date.map(|start| (start - today).num_days());
        }
        let parent_key = task.key();
        for child in all
            .iter()
            .filter(|candidate| candidate.parent.as_deref() == Some(parent_key.as_str()))
        {
            template
                .children
                .push(build(child, all, today, shift_dates));
        }
        template
    }

    tasks
        .iter()
        .filter(|task| match task.parent.as_deref() {
            Some(parent) => !tasks.iter().any(|candidate| candidate.key() == parent),
            None => true,
        })
        .map(|task| build(task, tasks, today, shift_dates))
        .collect()
}

fn validate_title(title: &str) -> Result<(), EngineError> {
    if title.trim().is_empty() {
        return Err(EngineError::InvalidTask("A task needs a title".to_owned()));
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(EngineError::InvalidTask(format!(
            "Titles are limited to {MAX_TITLE_CHARS} characters"
        )));
    }
    Ok(())
}

fn validate_checklist_name(name: String) -> Result<String, EngineError> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(EngineError::InvalidTask(
            "A checklist needs a name".to_owned(),
        ));
    }
    Ok(name)
}

fn validate_checklist_text(text: String) -> Result<String, EngineError> {
    let text = text.trim().to_owned();
    if text.is_empty() {
        return Err(EngineError::InvalidTask(
            "A checklist item needs text".to_owned(),
        ));
    }
    Ok(text)
}

fn normalize_checklist_assignee(assignee: Option<String>) -> Option<String> {
    assignee
        .map(|name| name.trim().trim_start_matches('@').trim().to_owned())
        .filter(|name| !name.is_empty())
}

/// Parses an ISO `YYYY-MM-DD` date. `None` or an empty string clears it.
fn parse_checklist_due(due: Option<String>) -> Result<Option<NaiveDate>, EngineError> {
    let Some(raw) = due else {
        return Ok(None);
    };
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map(Some)
        .map_err(|_| {
            EngineError::InvalidTask(format!("\"{raw}\" is not an ISO date; use YYYY-MM-DD"))
        })
}

enum StatusTarget {
    Workspace,
    Space(String),
    Folder(String),
    List(String),
}

fn status_catalogue_mut<'a>(
    config: &'a mut WorkspaceConfig,
    target: &StatusTarget,
) -> &'a mut Vec<StatusDef> {
    match target {
        StatusTarget::Workspace => &mut config.statuses,
        StatusTarget::Space(space) => config.ensure_space_statuses(space),
        StatusTarget::Folder(folder) => config.ensure_folder_statuses(folder),
        StatusTarget::List(list) => config.ensure_list_statuses(list),
    }
}

fn task_in_status_scope(config: &WorkspaceConfig, task: &Task, target: &StatusTarget) -> bool {
    match target {
        StatusTarget::Workspace => task_uses_workspace_catalogue(config, task),
        StatusTarget::Space(space) => task
            .list
            .as_deref()
            .and_then(list_space)
            .is_some_and(|name| name.eq_ignore_ascii_case(space)),
        StatusTarget::Folder(folder) => task.list.as_deref().is_some_and(|list| {
            list_space(list)
                .zip(list_folder(list))
                .is_some_and(|(space, name)| list_key(space, name).eq_ignore_ascii_case(folder))
        }),
        StatusTarget::List(list) => task.list.as_deref() == Some(list.as_str()),
    }
}

fn task_uses_workspace_catalogue(config: &WorkspaceConfig, task: &Task) -> bool {
    task.list.as_deref().is_none_or(|list| {
        let space = list_space(list);
        let folder = space
            .zip(list_folder(list))
            .map(|(space, folder)| list_key(space, folder));
        !space.is_some_and(|space| {
            config
                .space_statuses
                .keys()
                .any(|name| name.eq_ignore_ascii_case(space))
        }) && !folder.is_some_and(|folder| {
            config
                .folder_statuses
                .keys()
                .any(|name| name.eq_ignore_ascii_case(&folder))
        })
    })
}

/// Safe filename stem for an exported Doc. Keeps letters, digits, spaces,
/// dashes, and underscores; everything else becomes a dash.
#[cfg(not(target_arch = "wasm32"))]
fn doc_export_stem(title: &str) -> String {
    let mut stem: String = title
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, ' ' | '-' | '_') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    stem = stem.trim().trim_matches('.').trim().to_owned();
    if stem.is_empty() {
        return "Untitled Doc".to_owned();
    }
    let upper = stem.to_ascii_uppercase();
    let reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if reserved {
        stem.push_str(" Doc");
    }
    stem
}

fn validate_status_name(name: String) -> Result<String, EngineError> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(EngineError::InvalidStatus(
            "A status needs a name".to_owned(),
        ));
    }
    if name.chars().count() > 40 {
        return Err(EngineError::InvalidStatus(
            "Status names are limited to 40 characters".to_owned(),
        ));
    }
    Ok(name)
}

fn validate_task_type_name(name: String) -> Result<String, EngineError> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(EngineError::InvalidTaskType(
            "A task type needs a name".to_owned(),
        ));
    }
    if name.chars().count() > 40 {
        return Err(EngineError::InvalidTaskType(
            "Task type names are limited to 40 characters".to_owned(),
        ));
    }
    Ok(name)
}

fn validate_task_type_color(color: String) -> Result<String, EngineError> {
    let color = color.trim().to_owned();
    if !crate::model::is_hex_color(&color) {
        return Err(EngineError::InvalidTaskType(
            "Task type colours need a six-digit hex value like #7B68EE".to_owned(),
        ));
    }
    Ok(color.to_uppercase())
}

fn validate_task_type_icon(icon: String) -> Result<String, EngineError> {
    let icon = icon.trim().to_lowercase();
    if !crate::model::is_task_type_icon(&icon) {
        return Err(EngineError::InvalidTaskType(format!(
            "Unknown task type icon '{icon}'"
        )));
    }
    Ok(icon)
}

fn normalize_doc_meta(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn validate_tag_name(name: &str) -> Result<String, EngineError> {
    let tag = name.trim().trim_start_matches('#').trim();
    if tag.is_empty() {
        return Err(EngineError::InvalidTag("A tag needs a name".to_owned()));
    }
    if tag.chars().any(char::is_whitespace) || tag.contains(',') {
        return Err(EngineError::InvalidTag(
            "Tags cannot contain spaces or commas".to_owned(),
        ));
    }
    Ok(tag.to_owned())
}

fn validate_whiteboard_name(name: String) -> Result<String, EngineError> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(EngineError::InvalidField(
            "A whiteboard needs a name".to_owned(),
        ));
    }
    if name.chars().count() > 80 {
        return Err(EngineError::InvalidField(
            "Whiteboard names are limited to 80 characters".to_owned(),
        ));
    }
    Ok(name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AutomationEvent {
    Created,
    StatusChanged,
    PriorityChanged,
    AssigneeAdded,
    DueDateSet,
    CommentAdded,
}

fn automation_matches(automation: &Automation, task: &Task, events: &[AutomationEvent]) -> bool {
    let contains = |event| events.contains(&event);
    match &automation.trigger {
        AutomationTrigger::TaskCreated => contains(AutomationEvent::Created),
        AutomationTrigger::StatusChanged { status } => {
            contains(AutomationEvent::StatusChanged)
                && status.as_ref().is_none_or(|status| {
                    task.status.eq_ignore_ascii_case(status)
                        || task.status_name.eq_ignore_ascii_case(status)
                })
        }
        AutomationTrigger::PriorityChanged { priority } => {
            contains(AutomationEvent::PriorityChanged)
                && priority.is_none_or(|priority| task.priority == priority)
        }
        AutomationTrigger::AssigneeAdded => contains(AutomationEvent::AssigneeAdded),
        AutomationTrigger::DueDateSet => contains(AutomationEvent::DueDateSet),
        AutomationTrigger::CommentAdded => contains(AutomationEvent::CommentAdded),
    }
}

fn validate_automation_name(name: String) -> Result<String, EngineError> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(EngineError::InvalidField(
            "An automation needs a name".to_owned(),
        ));
    }
    if name.chars().count() > 80 {
        return Err(EngineError::InvalidField(
            "Automation names are limited to 80 characters".to_owned(),
        ));
    }
    Ok(name)
}

fn validate_person_name(name: String) -> Result<String, EngineError> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(EngineError::InvalidField(
            "A person needs a name".to_owned(),
        ));
    }
    if name.chars().count() > 60 {
        return Err(EngineError::InvalidField(
            "Person names are limited to 60 characters".to_owned(),
        ));
    }
    Ok(name)
}

/// True when a rename has to touch this task, including comment authors and
/// reaction authors that display the person's name.
fn task_references_person(task: &Task, name: &str) -> bool {
    task.assignees
        .iter()
        .any(|person| person.eq_ignore_ascii_case(name))
        || task
            .watchers
            .iter()
            .any(|person| person.eq_ignore_ascii_case(name))
        || task.comments.iter().any(|comment| {
            comment.author.eq_ignore_ascii_case(name)
                || comment
                    .assigned_to
                    .as_deref()
                    .is_some_and(|person| person.eq_ignore_ascii_case(name))
                || comment
                    .reactions
                    .iter()
                    .any(|reaction| reaction.author.eq_ignore_ascii_case(name))
        })
        || task
            .activity
            .iter()
            .any(|entry| entry.author.eq_ignore_ascii_case(name))
}

fn task_has_assignee(task: &Task, name: &str) -> bool {
    task.assignees
        .iter()
        .any(|person| person.eq_ignore_ascii_case(name))
        || task
            .watchers
            .iter()
            .any(|person| person.eq_ignore_ascii_case(name))
        || task.comments.iter().any(|comment| {
            comment
                .assigned_to
                .as_deref()
                .is_some_and(|person| person.eq_ignore_ascii_case(name))
        })
}

fn rename_person_references(task: &mut Task, old_name: &str, new_name: &str) {
    for person in &mut task.assignees {
        if person.eq_ignore_ascii_case(old_name) {
            *person = new_name.to_owned();
        }
    }
    for person in &mut task.watchers {
        if person.eq_ignore_ascii_case(old_name) {
            *person = new_name.to_owned();
        }
    }
    for comment in &mut task.comments {
        if comment.author.eq_ignore_ascii_case(old_name) {
            comment.author = new_name.to_owned();
        }
        if comment
            .assigned_to
            .as_deref()
            .is_some_and(|person| person.eq_ignore_ascii_case(old_name))
        {
            comment.assigned_to = Some(new_name.to_owned());
        }
        for reaction in &mut comment.reactions {
            if reaction.author.eq_ignore_ascii_case(old_name) {
                reaction.author = new_name.to_owned();
            }
        }
    }
    for entry in &mut task.activity {
        if entry.author.eq_ignore_ascii_case(old_name) {
            entry.author = new_name.to_owned();
        }
    }
}

fn clear_person_references(task: &mut Task, name: &str) {
    task.assignees
        .retain(|person| !person.eq_ignore_ascii_case(name));
    task.watchers
        .retain(|person| !person.eq_ignore_ascii_case(name));
    for comment in &mut task.comments {
        if comment
            .assigned_to
            .as_deref()
            .is_some_and(|person| person.eq_ignore_ascii_case(name))
        {
            comment.assigned_to = None;
        }
    }
}

fn validate_field_name(name: String) -> Result<String, EngineError> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(EngineError::InvalidField("A field needs a name".to_owned()));
    }
    if name.chars().count() > 60 {
        return Err(EngineError::InvalidField(
            "Field names are limited to 60 characters".to_owned(),
        ));
    }
    Ok(name)
}

fn apply_field_spec(field: &mut FieldDef, spec: FieldSpec) -> Result<(), EngineError> {
    field.kind = spec.kind;
    field.options = normalize_field_options(spec.kind, spec.options);
    field.option_colors = normalize_field_colors(spec.kind, spec.option_colors, &field.options);
    field.description = spec.description.trim().to_owned();
    field.required = spec.required;
    field.default_value = match spec.default_value {
        Some(value) => normalize_field_value(field, Some(value))?,
        None => None,
    };
    Ok(())
}

fn normalize_field_colors(
    kind: FieldKind,
    colors: BTreeMap<String, String>,
    options: &[String],
) -> BTreeMap<String, String> {
    if !kind.uses_options() {
        return BTreeMap::new();
    }
    colors
        .into_iter()
        .filter_map(|(name, color)| {
            options
                .iter()
                .find(|option| option.eq_ignore_ascii_case(name.trim()))
                .map(|option| (option.clone(), color))
        })
        .collect()
}

fn normalize_field_options(kind: FieldKind, options: Vec<String>) -> Vec<String> {
    if !kind.uses_options() {
        return Vec::new();
    }
    let mut seen = std::collections::BTreeSet::new();
    options
        .into_iter()
        .map(|option| option.trim().to_owned())
        .filter(|option| !option.is_empty() && seen.insert(option.to_lowercase()))
        .collect()
}

fn number_text(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        value.to_string()
    }
}

fn apply_field_defaults(fields: &[FieldDef], task: &mut Task) {
    let list = task.list.as_deref();
    let space = list.and_then(list_space);
    let folder = list.and_then(list_folder);
    for field in fields {
        if !field.applies_to(space, folder, list) || task.fields.contains_key(&field.id) {
            continue;
        }
        let Some(default) = &field.default_value else {
            continue;
        };
        if let Ok(Some(value)) = normalize_field_value(field, Some(default.clone())) {
            task.fields.insert(field.id.clone(), value);
        }
    }
}

fn normalize_field_value(
    field: &FieldDef,
    value: Option<FieldValue>,
) -> Result<Option<FieldValue>, EngineError> {
    let Some(value) = value else {
        return Ok(None);
    };

    let normalized = match (field.kind, &value) {
        (kind, FieldValue::Text(text)) if kind.accepts_text() => {
            let text = text.trim();
            if text.is_empty() {
                return Ok(None);
            }
            match kind {
                FieldKind::Date => {
                    NaiveDate::parse_from_str(text, "%Y-%m-%d")
                        .map_err(|_| invalid_field_value(field, &value))?;
                    Some(FieldValue::Text(text.to_owned()))
                }
                FieldKind::Select => {
                    let canonical = field
                        .options
                        .iter()
                        .find(|option| option.eq_ignore_ascii_case(text))
                        .cloned()
                        .unwrap_or_else(|| text.to_owned());
                    if !field.options.is_empty()
                        && !field
                            .options
                            .iter()
                            .any(|option| option.eq_ignore_ascii_case(text))
                    {
                        return Err(invalid_field_value(field, &value));
                    }
                    Some(FieldValue::Text(canonical))
                }
                FieldKind::Email => {
                    if text.contains('@') && !text.chars().any(char::is_whitespace) {
                        Some(FieldValue::Text(text.to_owned()))
                    } else {
                        return Err(invalid_field_value(field, &value));
                    }
                }
                FieldKind::Location => {
                    let location = LocationValue::parse(text)
                        .map_err(|_| invalid_field_value(field, &value))?;
                    Some(FieldValue::Text(location.canonical()))
                }
                _ => Some(FieldValue::Text(text.to_owned())),
            }
        }
        (FieldKind::LongText, FieldValue::Number(number)) => {
            Some(FieldValue::Text(number_text(*number)))
        }
        (FieldKind::LongText, FieldValue::Bool(boolean)) => {
            Some(FieldValue::Text(boolean.to_string()))
        }
        (kind, FieldValue::Number(number)) if kind.is_numeric() => {
            if !number.is_finite() {
                return Err(invalid_field_value(field, &value));
            }
            match kind {
                FieldKind::Rating if !(0.0..=5.0).contains(number) => {
                    return Err(invalid_field_value(field, &value));
                }
                FieldKind::Progress if !(0.0..=100.0).contains(number) => {
                    return Err(invalid_field_value(field, &value));
                }
                _ => {}
            }
            Some(FieldValue::Number(*number))
        }
        (kind, FieldValue::Text(text)) if kind.is_numeric() => {
            let text = text.trim();
            if text.is_empty() {
                None
            } else {
                let number = text
                    .parse::<f64>()
                    .map_err(|_| invalid_field_value(field, &value))?;
                if !number.is_finite() {
                    return Err(invalid_field_value(field, &value));
                }
                match kind {
                    FieldKind::Rating if !(0.0..=5.0).contains(&number) => {
                        return Err(invalid_field_value(field, &value));
                    }
                    FieldKind::Progress if !(0.0..=100.0).contains(&number) => {
                        return Err(invalid_field_value(field, &value));
                    }
                    _ => {}
                }
                Some(FieldValue::Number(number))
            }
        }
        (FieldKind::Checkbox, FieldValue::Bool(boolean)) => Some(FieldValue::Bool(*boolean)),
        (FieldKind::Checkbox, FieldValue::Text(text)) => {
            match text.trim().to_lowercase().as_str() {
                "" => None,
                "true" | "1" | "yes" => Some(FieldValue::Bool(true)),
                "false" | "0" | "no" => Some(FieldValue::Bool(false)),
                _ => return Err(invalid_field_value(field, &value)),
            }
        }
        (FieldKind::Labels, FieldValue::List(values)) => {
            normalize_labels(field, values.iter().map(String::as_str)).map(FieldValue::List)
        }
        (FieldKind::Labels, FieldValue::Text(text)) => normalize_labels(
            field,
            text.split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty()),
        )
        .map(FieldValue::List),
        _ => return Err(invalid_field_value(field, &value)),
    };

    Ok(normalized)
}

fn normalize_labels<'a>(
    field: &FieldDef,
    values: impl IntoIterator<Item = &'a str>,
) -> Option<Vec<String>> {
    let mut labels = Vec::new();
    for value in values {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let canonical = field
            .options
            .iter()
            .find(|option| option.eq_ignore_ascii_case(value))
            .cloned()
            .unwrap_or_else(|| value.to_owned());
        if !field.options.is_empty()
            && !field
                .options
                .iter()
                .any(|option| option.eq_ignore_ascii_case(value))
        {
            continue;
        }
        if !labels
            .iter()
            .any(|label: &String| label.eq_ignore_ascii_case(&canonical))
        {
            labels.push(canonical);
        }
    }
    if labels.is_empty() {
        return None;
    }
    if !field.options.is_empty() {
        labels.sort_by_key(|label| {
            field
                .options
                .iter()
                .position(|option| option.eq_ignore_ascii_case(label))
                .unwrap_or(usize::MAX)
        });
    }
    Some(labels)
}

fn invalid_field_value(field: &FieldDef, value: &FieldValue) -> EngineError {
    let rendered = value.display_text();
    EngineError::InvalidField(format!(
        "'{rendered}' is not a valid {} value for '{}'",
        field.kind.label(),
        field.name
    ))
}

fn compare_single_column(
    a: &Task,
    b: &Task,
    sort: &SortSpec,
    config: &WorkspaceConfig,
) -> std::cmp::Ordering {
    let descending = sort.descending;

    // Optional values (dates and custom fields) keep missing entries last in
    // both directions, so they handle their own direction.
    if sort.column == COL_TIME_ESTIMATE {
        return compare_optional(
            a.time_estimate.as_ref(),
            b.time_estimate.as_ref(),
            |a, b| a.cmp(b),
            descending,
        );
    }
    if sort.column == COL_TRACKED_TIME {
        let ordering = a.tracked_seconds().cmp(&b.tracked_seconds());
        return if descending {
            ordering.reverse()
        } else {
            ordering
        };
    }
    if sort.column == COL_DUE_DATE {
        return compare_optional(
            a.due_date.as_ref(),
            b.due_date.as_ref(),
            |a, b| a.cmp(b),
            descending,
        );
    }
    if let Some(field) =
        crate::view::field_id_from_column(&sort.column).and_then(|id| config.field(id))
    {
        return compare_optional(
            a.field(&field.id),
            b.field(&field.id),
            |a, b| compare_field_value(field.kind, a, b),
            descending,
        );
    }

    let ordering = match sort.column.as_str() {
        COL_TITLE => Some(a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        COL_STATUS => {
            let rank = |task: &Task| {
                config
                    .status(&task.status)
                    .map(|status| status.order)
                    .unwrap_or(u32::MAX)
            };
            Some(rank(a).cmp(&rank(b)))
        }
        COL_PRIORITY => Some(a.priority.rank().cmp(&b.priority.rank())),
        COL_TASK_TYPE => {
            let rank = |task: &Task| {
                config
                    .task_types
                    .iter()
                    .position(|task_type| task_type.id.eq_ignore_ascii_case(&task.task_type))
                    .unwrap_or(usize::MAX)
            };
            Some(
                rank(a)
                    .cmp(&rank(b))
                    .then_with(|| a.task_type.cmp(&b.task_type)),
            )
        }
        COL_TAGS => Some(
            a.tags
                .join(", ")
                .to_lowercase()
                .cmp(&b.tags.join(", ").to_lowercase()),
        ),
        COL_LIST => Some(
            a.list
                .as_deref()
                .unwrap_or("")
                .to_lowercase()
                .cmp(&b.list.as_deref().unwrap_or("").to_lowercase()),
        ),
        COL_CREATED_AT => Some(a.created_at.cmp(&b.created_at)),
        _ => None,
    };

    match ordering {
        Some(ordering) => {
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        }
        None => std::cmp::Ordering::Equal,
    }
}

fn compare_by_column(
    a: &Task,
    b: &Task,
    sort: &SortSpec,
    config: &WorkspaceConfig,
) -> std::cmp::Ordering {
    compare_single_column(a, b, sort, config).then_with(|| {
        for next in &sort.then_by {
            let ordering = compare_single_column(a, b, next, config);
            if ordering != std::cmp::Ordering::Equal {
                return ordering;
            }
        }
        compare_tasks(a, b)
    })
}

fn compare_optional<T>(
    a: Option<&T>,
    b: Option<&T>,
    compare: impl Fn(&T, &T) -> std::cmp::Ordering,
    descending: bool,
) -> std::cmp::Ordering {
    match (a, b) {
        (None, None) => std::cmp::Ordering::Equal,
        // Missing values always sort last, in both directions.
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        (Some(a), Some(b)) => {
            let ordering = compare(a, b);
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        }
    }
}

fn compare_field_value(kind: FieldKind, a: &FieldValue, b: &FieldValue) -> std::cmp::Ordering {
    use std::cmp::Ordering;

    match kind {
        kind if kind.is_numeric() => match (a.as_number(), b.as_number()) {
            (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
            _ => Ordering::Equal,
        },
        FieldKind::Checkbox => a
            .as_bool()
            .unwrap_or(false)
            .cmp(&b.as_bool().unwrap_or(false)),
        _ => a
            .display_text()
            .to_lowercase()
            .cmp(&b.display_text().to_lowercase()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn collect_asset_files(dir: &std::path::Path, prefix: &str, out: &mut Vec<(String, u64)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if path.is_dir() {
            collect_asset_files(&path, &relative, out);
        } else if let Ok(metadata) = entry.metadata() {
            out.push((relative, metadata.len()));
        }
    }
}

/// Concatenates every Markdown file under `tasks/`, including Docs, archived
/// trees, and the trash, so cleanup never removes an asset those files mention.
#[cfg(not(target_arch = "wasm32"))]
fn read_workspace_markdown(dir: &std::path::Path) -> String {
    fn walk(dir: &std::path::Path, out: &mut String) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
            {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    out.push_str(&text);
                    out.push('\n');
                }
            }
        }
    }
    let mut text = String::new();
    walk(dir, &mut text);
    text
}

/// An asset counts as used when its stored file name appears in any workspace
/// Markdown, either raw or percent-encoded the way Docs links write it.
#[cfg(not(target_arch = "wasm32"))]
fn asset_is_referenced(path: &str, marks: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.is_empty() {
        return true;
    }
    if marks.contains(name) {
        return true;
    }
    let encoded = percent_encode_asset_name(name);
    encoded != name && marks.contains(&encoded)
}

#[cfg(not(target_arch = "wasm32"))]
fn percent_encode_asset_name(name: &str) -> String {
    let mut encoded = String::with_capacity(name.len());
    for byte in name.bytes() {
        let keep = byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'~' | b'+');
        if keep {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(not(target_arch = "wasm32"))]
fn format_asset_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn load_goals(root: &std::path::Path) -> Vec<Goal> {
    let path = root.join("tasks").join(".maham-goals.yaml");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_yaml_ng::from_str::<Vec<Goal>>(&text).unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn load_docs(root: &std::path::Path) -> Vec<Doc> {
    let dir = root.join("tasks").join(".maham-docs");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut docs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file()
            || path.extension().and_then(|extension| extension.to_str()) != Some("md")
        {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        match parse_doc(&source, id) {
            Ok(doc) => docs.push(doc),
            Err(err) => eprintln!("maham: skipping Doc {}: {err}", path.display()),
        }
    }
    docs.sort_by_key(|doc| std::cmp::Reverse(doc.updated_at));
    docs
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    use crate::model::{Priority, Recurrence, RecurrenceFrequency, Reminder, Status};

    fn engine_with_temp_workspace() -> (Engine, tempfile::TempDir) {
        let dir = crate::test_support::tempdir();
        let mut engine = Engine::new();
        engine.open_workspace(dir.path().to_path_buf()).unwrap();
        (engine, dir)
    }

    fn task_with_checklist(
        engine: &mut Engine,
        title: &str,
        checklist_name: &str,
    ) -> (String, String) {
        let key = engine
            .execute(Command::CreateTask {
                title: title.to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::AddChecklist {
                key: key.clone(),
                name: checklist_name.to_owned(),
            })
            .unwrap();
        let checklist_id = engine.task(&key).unwrap().checklists[0].id.clone();
        (key, checklist_id)
    }

    #[test]
    fn mounts_a_preloaded_store() {
        let mut store = MemoryTaskStore::new();
        store.create_space("Work").unwrap();
        store.create_list("Work/Projects").unwrap();
        let mut task = Task::new("2026-12-03-github", "From GitHub", Utc::now());
        task.list = Some("Work/Projects".to_owned());
        store.insert(task);

        let engine = Engine::from_store(Box::new(store)).unwrap();
        assert_eq!(engine.workspace().unwrap().kind, StoreKind::Memory);
        assert_eq!(engine.spaces(), ["Work"]);
        assert_eq!(engine.lists(), ["Work/Projects"]);
        assert_eq!(engine.tasks().len(), 1);
        assert_eq!(engine.tasks()[0].title, "From GitHub");
        assert_eq!(
            engine.selected_key(),
            Some("Work/Projects/2026-12-03-github")
        );
    }

    #[test]
    fn views_can_be_added_renamed_and_deleted() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = engine
            .execute(Command::AddView {
                kind: ViewKind::Board,
                pinned: false,
                private: false,
            })
            .unwrap()
            .view
            .unwrap();
        assert!(engine
            .config()
            .views
            .iter()
            .any(|view| view.id == id && view.name == "Board 2"));

        engine
            .execute(Command::RenameView {
                id: id.clone(),
                name: "Sprint".to_owned(),
            })
            .unwrap();
        assert!(engine
            .config()
            .views
            .iter()
            .any(|view| view.id == id && view.name == "Sprint"));

        engine
            .execute(Command::DeleteView { id: id.clone() })
            .unwrap();
        assert!(!engine.config().views.iter().any(|view| view.id == id));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(!reopened.config().views.iter().any(|view| view.id == id));
        assert_eq!(reopened.config().views.len(), 3);
    }

    #[test]
    fn views_can_be_duplicated_moved_pinned_and_protected() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = engine
            .execute(Command::AddView {
                kind: ViewKind::Board,
                pinned: false,
                private: false,
            })
            .unwrap()
            .view
            .unwrap();
        engine
            .execute(Command::RenameView {
                id: id.clone(),
                name: "Sprint".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SaveViewSettings {
                id: id.clone(),
                settings: ViewSettings {
                    subgroup_by: "assignee".to_owned(),
                    ..Default::default()
                },
            })
            .unwrap();

        let copy = engine
            .execute(Command::DuplicateView { id: id.clone() })
            .unwrap()
            .view
            .unwrap();
        assert_ne!(copy, id);
        let copied = engine
            .config()
            .views
            .iter()
            .find(|view| view.id == copy)
            .expect("duplicate view");
        assert_eq!(copied.name, "Sprint copy");
        assert_eq!(copied.settings.subgroup_by, "assignee");

        engine
            .execute(Command::SetViewProtected {
                id: copy.clone(),
                protected: true,
            })
            .unwrap();
        assert!(engine
            .execute(Command::RenameView {
                id: copy.clone(),
                name: "Locked".to_owned(),
            })
            .is_err());
        assert!(engine
            .execute(Command::DeleteView { id: copy.clone() })
            .is_err());
        engine
            .execute(Command::SetViewProtected {
                id: copy.clone(),
                protected: false,
            })
            .unwrap();

        let before = engine
            .config()
            .views
            .iter()
            .position(|view| view.id == id)
            .unwrap();
        engine
            .execute(Command::MoveView {
                id: id.clone(),
                offset: 1,
            })
            .unwrap();
        let after = engine
            .config()
            .views
            .iter()
            .position(|view| view.id == id)
            .unwrap();
        assert_eq!(after, before + 1);

        engine
            .execute(Command::SetViewPinned {
                id: id.clone(),
                pinned: true,
            })
            .unwrap();
        engine
            .execute(Command::SetViewPrivate {
                id: id.clone(),
                private: true,
            })
            .unwrap();
        engine
            .execute(Command::MoveViewBefore {
                id: id.clone(),
                before: copy.clone(),
            })
            .unwrap();
        let id_index = engine
            .config()
            .views
            .iter()
            .position(|view| view.id == id)
            .unwrap();
        let copy_index = engine
            .config()
            .views
            .iter()
            .position(|view| view.id == copy)
            .unwrap();
        assert_eq!(id_index + 1, copy_index);
        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let view = reopened
            .config()
            .views
            .iter()
            .find(|view| view.id == id)
            .unwrap();
        assert!(view.pinned);
        assert!(!view.protected);
        assert!(view.private);
        assert!(reopened.config().views.iter().any(|view| view.id == copy));
    }

    #[test]
    fn gallery_views_create_persist_and_delete_like_other_kinds() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = engine
            .execute(Command::AddView {
                kind: ViewKind::Gallery,
                pinned: true,
                private: true,
            })
            .unwrap()
            .view
            .unwrap();
        assert_eq!(id, "view-gallery");
        assert_eq!(engine.config().views[0].id, id);
        let view = engine
            .config()
            .views
            .iter()
            .find(|view| view.id == id)
            .expect("gallery view");
        assert_eq!(view.kind, ViewKind::Gallery);
        assert_eq!(view.name, "Gallery");
        assert!(view.private);
        assert_eq!(view.settings.gallery_size, "medium");

        engine
            .execute(Command::RenameView {
                id: id.clone(),
                name: "Visual board".to_owned(),
            })
            .unwrap();
        let settings = ViewSettings {
            gallery_size: "large".to_owned(),
            ..ViewSettings::default()
        };
        engine
            .execute(Command::SaveViewSettings {
                id: id.clone(),
                settings,
            })
            .unwrap();

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let view = reopened
            .config()
            .views
            .iter()
            .find(|view| view.id == id)
            .expect("gallery view reloads");
        assert_eq!(view.name, "Visual board");
        assert_eq!(view.settings.gallery_size, "large");

        reopened
            .execute(Command::DeleteView { id: id.clone() })
            .unwrap();
        assert!(!reopened.config().views.iter().any(|view| view.id == id));
    }

    #[test]
    fn team_views_start_with_completed_hidden() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let id = engine
            .execute(Command::AddView {
                kind: ViewKind::Team,
                pinned: false,
                private: false,
            })
            .unwrap()
            .view
            .unwrap();
        let view = engine
            .config()
            .views
            .iter()
            .find(|view| view.id == id)
            .expect("team view");
        assert_eq!(view.name, "Team");
        assert!(!view.settings.show_closed);

        let board_id = engine
            .execute(Command::AddView {
                kind: ViewKind::Board,
                pinned: false,
                private: false,
            })
            .unwrap()
            .view
            .unwrap();
        let board = engine
            .config()
            .views
            .iter()
            .find(|view| view.id == board_id)
            .expect("board view");
        assert!(board.settings.show_closed);
    }

    #[test]
    fn pinned_private_views_are_stored_first_and_persist() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let before = engine.config().views.len();
        let id = engine
            .execute(Command::AddView {
                kind: ViewKind::Board,
                pinned: true,
                private: true,
            })
            .unwrap()
            .view
            .unwrap();
        assert_eq!(engine.config().views.len(), before + 1);
        assert_eq!(engine.config().views[0].id, id);
        assert!(engine.config().views[0].private);

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.config().views[0].id, id);
        let view = reopened
            .config()
            .views
            .iter()
            .find(|view| view.id == id)
            .expect("the pinned view survives a reload");
        assert!(view.private);
    }

    #[test]
    fn view_settings_persist_independently() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let list_id = engine
            .config()
            .views
            .iter()
            .find(|view| view.kind == ViewKind::List)
            .unwrap()
            .id
            .clone();
        let board_id = engine
            .config()
            .views
            .iter()
            .find(|view| view.kind == ViewKind::Board)
            .unwrap()
            .id
            .clone();

        let mut settings = ViewSettings {
            group_by: "priority".to_owned(),
            subgroup_by: "assignee".to_owned(),
            group_order: vec!["HIGH".to_owned(), "NORMAL".to_owned()],
            group_descending: true,
            show_empty_groups: true,
            row_height: "tall".to_owned(),
            board_card_size: "large".to_owned(),
            gallery_size: "small".to_owned(),
            show_subtasks: false,
            show_closed: false,
            filter: "todo".to_owned(),
            status_filter: Some("todo".to_owned()),
            priority_filter: Some(Priority::High),
            due_filter: Some("today".to_owned()),
            assignee_filter: Some("You".to_owned()),
            tag_filter: Some("work".to_owned()),
            task_type_filter: Some("bug".to_owned()),
            sort: Some(SortSpec::new(COL_DUE_DATE, true)),
            columns: engine.config().columns.clone(),
            wip_limits: BTreeMap::from([("todo".to_owned(), 3)]),
        };
        engine
            .execute(Command::SaveViewSettings {
                id: list_id.clone(),
                settings: settings.clone(),
            })
            .unwrap();
        assert_eq!(
            engine
                .config()
                .views
                .iter()
                .find(|view| view.id == board_id)
                .unwrap()
                .settings,
            ViewSettings::default()
        );

        engine
            .execute(Command::AddField {
                field: crate::view::FieldSpec {
                    name: "Score".to_owned(),
                    kind: FieldKind::Number,
                    ..Default::default()
                },
            })
            .unwrap();
        let field_id = engine.fields()[0].id.clone();
        settings.columns = engine.config().columns.clone();

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let list = reopened
            .config()
            .views
            .iter()
            .find(|view| view.id == list_id)
            .unwrap();
        assert_eq!(list.settings, settings);
        assert!(list
            .settings
            .columns
            .iter()
            .any(|column| column.id == column_id_for_field(&field_id)));
        assert_eq!(
            reopened
                .config()
                .views
                .iter()
                .find(|view| view.id == board_id)
                .unwrap()
                .settings,
            ViewSettings::default()
        );
    }

    #[test]
    fn refuses_to_delete_the_last_view() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let views = engine.config().views.clone();
        for view in views.iter().skip(1) {
            engine
                .execute(Command::DeleteView {
                    id: view.id.clone(),
                })
                .unwrap();
        }
        assert!(engine
            .execute(Command::DeleteView {
                id: views[0].id.clone()
            })
            .is_err());
        assert_eq!(engine.config().views.len(), 1);
    }

    #[test]
    fn spaces_contain_lists_and_rename_remaps_keys() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Brief".to_owned(),
                list: Some("Team/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(engine.spaces(), &["Team".to_owned()]);
        assert!(dir.path().join("tasks/Team/Work").is_dir());
        engine
            .execute(Command::SetListFilter {
                list: ListFilter::Space("Team".to_owned()),
            })
            .unwrap();

        assert!(engine
            .execute(Command::DeleteSpace {
                name: "Team".to_owned(),
            })
            .is_err());

        engine
            .execute(Command::RenameSpace {
                from: "Team".to_owned(),
                to: "Crew".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.spaces(), &["Crew".to_owned()]);
        assert_eq!(engine.lists(), &["Crew/Work".to_owned()]);
        assert_eq!(engine.list_filter(), &ListFilter::Space("Crew".to_owned()));
        let selected = engine.selected_task().unwrap();
        assert_eq!(selected.list.as_deref(), Some("Crew/Work"));
        assert_eq!(engine.selected_key(), Some(selected.key().as_str()));
        assert!(!key.starts_with("Crew/"));
        assert!(dir.path().join("tasks/Crew/Work").is_dir());

        engine
            .execute(Command::DeleteList {
                name: "Crew/Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::DeleteSpace {
                name: "Crew".to_owned(),
            })
            .unwrap();
        assert!(engine.spaces().is_empty());
        assert!(engine.lists().is_empty());
        assert!(!dir.path().join("tasks/Crew").exists());
    }

    #[test]
    fn folders_group_lists_and_rename_remaps_keys() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Team".to_owned(),
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: Some("Design".to_owned()),
                name: "Web".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Homepage".to_owned(),
                list: Some("Team/Design/Web".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();

        assert_eq!(engine.folders(), &["Team/Design".to_owned()]);
        assert_eq!(engine.lists(), &["Team/Design/Web".to_owned()]);
        assert!(dir.path().join("tasks/Team/Design/Web").is_dir());
        assert_eq!(
            engine.task(&key).unwrap().list.as_deref(),
            Some("Team/Design/Web")
        );

        assert!(engine
            .execute(Command::DeleteFolder {
                name: "Team/Design".to_owned(),
            })
            .is_err());

        engine
            .execute(Command::RenameFolder {
                from: "Team/Design".to_owned(),
                to: "Product".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.folders(), &["Team/Product".to_owned()]);
        assert_eq!(engine.lists(), &["Team/Product/Web".to_owned()]);
        let selected = engine.selected_task().unwrap();
        assert_eq!(selected.list.as_deref(), Some("Team/Product/Web"));
        assert_eq!(engine.selected_key(), Some(selected.key().as_str()));
        assert!(dir.path().join("tasks/Team/Product/Web").is_dir());
        assert!(!dir.path().join("tasks/Team/Design").exists());

        engine
            .execute(Command::DeleteList {
                name: "Team/Product/Web".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::DeleteFolder {
                name: "Team/Product".to_owned(),
            })
            .unwrap();
        assert!(engine.folders().is_empty());
        assert!(engine.lists().is_empty());
        engine
            .execute(Command::DeleteSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
    }

    #[test]
    fn moves_lists_between_folders_and_spaces() {
        let (mut engine, dir) = engine_with_temp_workspace();
        for space in ["Team", "Personal"] {
            engine
                .execute(Command::CreateSpace {
                    name: space.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::CreateFolder {
                space: "Team".to_owned(),
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateTask {
                title: "Brief".to_owned(),
                list: Some("Team/Work".to_owned()),
            })
            .unwrap();

        engine
            .execute(Command::MoveList {
                from: "Team/Work".to_owned(),
                space: "Team".to_owned(),
                folder: Some("Design".to_owned()),
            })
            .unwrap();
        assert_eq!(engine.lists(), &["Team/Design/Work".to_owned()]);
        assert!(dir.path().join("tasks/Team/Design/Work").is_dir());
        assert!(!dir.path().join("tasks/Team/Work").exists());
        let task = engine.selected_task().unwrap();
        assert_eq!(task.list.as_deref(), Some("Team/Design/Work"));
        assert_eq!(engine.selected_key(), Some(task.key().as_str()));
        assert_eq!(
            engine.list_filter(),
            &ListFilter::List("Team/Design/Work".to_owned())
        );

        engine
            .execute(Command::MoveList {
                from: "Team/Design/Work".to_owned(),
                space: "Personal".to_owned(),
                folder: None,
            })
            .unwrap();
        assert_eq!(engine.lists(), &["Personal/Work".to_owned()]);
        assert!(dir.path().join("tasks/Personal/Work").is_dir());
        let moved = engine.selected_task().unwrap();
        assert_eq!(moved.list.as_deref(), Some("Personal/Work"));
        assert_eq!(engine.selected_key(), Some(moved.key().as_str()));
    }

    #[test]
    fn sample_engine_has_seeded_tasks_and_selection() {
        let engine = Engine::sample();
        assert_eq!(engine.tasks().len(), 4);
        assert!(engine.selected_task().is_some());
        assert!(engine.selected_task().is_some_and(|task| !task.is_done()));
        assert_eq!(engine.counts().all, 4);
        assert!(!engine.tag_counts().is_empty());
        assert_eq!(
            engine.lists(),
            &[
                "Personal/Errands".to_owned(),
                "Work/Projects".to_owned(),
                "Work/Website/Design".to_owned()
            ]
        );
        assert_eq!(engine.folders(), &["Work/Website".to_owned()]);
        assert!(engine
            .tasks()
            .iter()
            .any(|task| task.list.as_deref() == Some("Work/Projects")));
    }

    #[test]
    fn create_update_toggle_delete() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let outcome = engine
            .execute(Command::CreateTask {
                title: "  Write the brief  ".to_owned(),
                list: None,
            })
            .unwrap();
        let key = outcome.created.unwrap();
        assert_eq!(engine.tasks().len(), 1);
        assert_eq!(engine.selected_key(), Some(key.as_str()));
        assert_eq!(engine.task(&key).unwrap().title, "Write the brief");

        let outcome = engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    priority: Some(Priority::High),
                    tags: Some(vec!["#work".to_owned(), "work".to_owned()]),
                    due_date: Some(Some(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap())),
                    body: Some("- [ ] first".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(outcome.task.as_deref(), Some(key.as_str()));
        let task = engine.task(&key).unwrap();
        assert_eq!(task.priority, Priority::High);
        assert_eq!(task.tags, vec!["work"]);
        assert_eq!(task.body, "- [ ] first");

        let outcome = engine
            .execute(Command::ToggleStatus { key: key.clone() })
            .unwrap();
        assert_eq!(outcome.task.as_deref(), Some(key.as_str()));
        assert_eq!(engine.task(&key).unwrap().status, "done");
        engine
            .execute(Command::ToggleStatus { key: key.clone() })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().status, "todo");

        engine
            .execute(Command::DeleteTask { key: key.clone() })
            .unwrap();
        assert!(engine.task(&key).is_none());
    }

    #[test]
    fn advance_status_cycles_through_the_effective_catalogue() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Cycle me".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let statuses = engine.config().statuses_for_list(None).to_vec();
        assert!(statuses.len() >= 3);
        for expected in statuses.iter().skip(1) {
            engine
                .execute(Command::AdvanceTaskStatus { key: key.clone() })
                .unwrap();
            assert_eq!(engine.task(&key).unwrap().status, expected.id);
        }
        engine
            .execute(Command::AdvanceTaskStatus { key: key.clone() })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().status, statuses[0].id);
    }

    #[test]
    fn checklist_names_items_and_order_can_be_edited() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let (key, first_id) = task_with_checklist(&mut engine, "Launch", "First");
        engine
            .execute(Command::AddChecklist {
                key: key.clone(),
                name: "Second".to_owned(),
            })
            .unwrap();
        let second_id = engine.task(&key).unwrap().checklists[1].id.clone();

        engine
            .execute(Command::RenameChecklist {
                key: key.clone(),
                checklist_id: first_id.clone(),
                name: "  Prepare  ".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().checklists[0].name, "Prepare");
        let empty_name = engine.execute(Command::RenameChecklist {
            key: key.clone(),
            checklist_id: first_id.clone(),
            name: "   ".to_owned(),
        });
        assert!(matches!(empty_name, Err(EngineError::InvalidTask(_))));

        for text in ["Write copy", "Take screenshots", "Publish"] {
            engine
                .execute(Command::AddChecklistItem {
                    key: key.clone(),
                    checklist_id: first_id.clone(),
                    text: text.to_owned(),
                })
                .unwrap();
        }
        let items = engine.task(&key).unwrap().checklists[0]
            .items
            .iter()
            .map(|item| item.text.clone())
            .collect::<Vec<_>>();
        assert_eq!(items, ["Write copy", "Take screenshots", "Publish"]);
        let item_id = engine.task(&key).unwrap().checklists[0].items[0].id.clone();

        engine
            .execute(Command::RenameChecklistItem {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: item_id.clone(),
                text: "  Write the copy  ".to_owned(),
            })
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().checklists[0].items[0].text,
            "Write the copy"
        );
        assert!(matches!(
            engine.execute(Command::RenameChecklistItem {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: item_id.clone(),
                text: String::new(),
            }),
            Err(EngineError::InvalidTask(_))
        ));

        engine
            .execute(Command::SetChecklistItemDone {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: item_id.clone(),
                done: true,
            })
            .unwrap();
        engine
            .execute(Command::SetChecklistItemAssignee {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: item_id.clone(),
                assignee: Some("@Layla".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::SetChecklistItemDue {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: item_id.clone(),
                due: Some("2026-12-15".to_owned()),
            })
            .unwrap();
        let item = &engine.task(&key).unwrap().checklists[0].items[0];
        assert!(item.done);
        assert_eq!(item.assignee.as_deref(), Some("Layla"));
        assert_eq!(
            item.due_date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap())
        );
        assert!(matches!(
            engine.execute(Command::SetChecklistItemDue {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: item_id.clone(),
                due: Some("tomorrow".to_owned()),
            }),
            Err(EngineError::InvalidTask(_))
        ));

        // Reordering clamps at both boundaries.
        engine
            .execute(Command::ReorderChecklistItem {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: item_id.clone(),
                offset: 1,
            })
            .unwrap();
        let order = |engine: &Engine| {
            engine
                .task(&key)
                .unwrap()
                .checklists
                .iter()
                .find(|checklist| checklist.id == first_id)
                .unwrap()
                .items
                .iter()
                .map(|item| item.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            order(&engine),
            ["Take screenshots", "Write the copy", "Publish"]
        );
        engine
            .execute(Command::ReorderChecklistItem {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: item_id.clone(),
                offset: -1,
            })
            .unwrap();
        assert_eq!(
            order(&engine),
            ["Write the copy", "Take screenshots", "Publish"]
        );
        engine
            .execute(Command::ReorderChecklistItem {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: item_id.clone(),
                offset: -1,
            })
            .unwrap();
        assert_eq!(
            order(&engine),
            ["Write the copy", "Take screenshots", "Publish"]
        );
        let last_id = engine.task(&key).unwrap().checklists[0].items[2].id.clone();
        engine
            .execute(Command::ReorderChecklistItem {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: last_id,
                offset: 1,
            })
            .unwrap();
        assert_eq!(
            order(&engine),
            ["Write the copy", "Take screenshots", "Publish"]
        );

        engine
            .execute(Command::ReorderChecklist {
                key: key.clone(),
                checklist_id: second_id.clone(),
                offset: -1,
            })
            .unwrap();
        let names = |engine: &Engine| {
            engine
                .task(&key)
                .unwrap()
                .checklists
                .iter()
                .map(|checklist| checklist.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&engine), ["Second", "Prepare"]);
        engine
            .execute(Command::ReorderChecklist {
                key: key.clone(),
                checklist_id: second_id,
                offset: -1,
            })
            .unwrap();
        assert_eq!(names(&engine), ["Second", "Prepare"]);

        engine
            .execute(Command::DeleteChecklistItem {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: item_id.clone(),
            })
            .unwrap();
        assert_eq!(order(&engine), ["Take screenshots", "Publish"]);

        assert!(matches!(
            engine.execute(Command::RenameChecklistItem {
                key: key.clone(),
                checklist_id: first_id.clone(),
                item_id: "missing".to_owned(),
                text: "Nope".to_owned(),
            }),
            Err(EngineError::ChecklistItemNotFound(_))
        ));
        assert!(matches!(
            engine.execute(Command::DeleteChecklist {
                key: key.clone(),
                checklist_id: "missing".to_owned(),
            }),
            Err(EngineError::ChecklistNotFound(_))
        ));
    }

    #[test]
    fn converting_a_checklist_item_creates_a_subtask_with_its_details() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Launch".to_owned(),
                list: Some("Team/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::AddChecklist {
                key: key.clone(),
                name: "Steps".to_owned(),
            })
            .unwrap();
        let checklist_id = engine.task(&key).unwrap().checklists[0].id.clone();
        engine
            .execute(Command::AddChecklistItem {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                text: "Write the copy".to_owned(),
            })
            .unwrap();
        let item_id = engine.task(&key).unwrap().checklists[0].items[0].id.clone();
        engine
            .execute(Command::SetChecklistItemAssignee {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id: item_id.clone(),
                assignee: Some("Layla".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::SetChecklistItemDue {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id: item_id.clone(),
                due: Some("2026-12-15".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::SetChecklistItemDone {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id: item_id.clone(),
                done: true,
            })
            .unwrap();

        let outcome = engine
            .execute(Command::ConvertChecklistItemToSubtask {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id,
            })
            .unwrap();
        let child_key = outcome.created.clone().unwrap();
        assert_eq!(outcome.task.as_deref(), Some(child_key.as_str()));
        let parent = engine.task(&key).unwrap();
        assert!(parent.checklists[0].items.is_empty());
        let child = engine.task(&child_key).unwrap();
        assert_eq!(child.title, "Write the copy");
        assert_eq!(child.list.as_deref(), Some("Team/Work"));
        assert_eq!(child.parent.as_deref(), Some(key.as_str()));
        assert_eq!(child.assignees, ["Layla"]);
        assert_eq!(
            child.due_date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap())
        );
        assert!(child.is_done());

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened
            .task(&key)
            .unwrap()
            .checklists
            .iter()
            .all(|checklist| checklist.items.is_empty()));
        let reloaded = reopened.task(&child_key).unwrap();
        assert_eq!(reloaded.assignees, ["Layla"]);
        assert_eq!(
            reloaded.due_date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap())
        );
    }

    #[test]
    fn converting_a_subtask_moves_it_into_a_checklist() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Launch".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::AddChecklist {
                key: key.clone(),
                name: "Steps".to_owned(),
            })
            .unwrap();
        let checklist_id = engine.task(&key).unwrap().checklists[0].id.clone();
        let child_key = engine
            .execute(Command::CreateSubtask {
                parent: key.clone(),
                title: "Write the copy".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: child_key.clone(),
                patch: TaskPatch {
                    assignees: Some(vec!["Layla".to_owned()]),
                    due_date: Some(Some(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap())),
                    ..Default::default()
                },
            })
            .unwrap();

        engine
            .execute(Command::ConvertSubtaskToChecklistItem {
                parent: key.clone(),
                child: child_key.clone(),
                checklist_id: Some(checklist_id),
            })
            .unwrap();
        assert!(engine.task(&child_key).is_none());
        assert_eq!(engine.trash_entries().len(), 1);
        let parent = engine.task(&key).unwrap();
        let item = &parent.checklists[0].items[0];
        assert_eq!(item.text, "Write the copy");
        assert_eq!(item.assignee.as_deref(), Some("Layla"));
        assert_eq!(
            item.due_date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap())
        );

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.task(&child_key).is_none());
        let parent = reopened.task(&key).unwrap();
        assert_eq!(parent.checklists[0].items[0].text, "Write the copy");
        assert_eq!(
            parent.checklists[0].items[0].assignee.as_deref(),
            Some("Layla")
        );
        assert_eq!(reopened.trash_entries().len(), 1);
    }

    #[test]
    fn subtask_conversion_requires_a_choice_when_checklists_are_ambiguous() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Launch".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        for name in ["First", "Second"] {
            engine
                .execute(Command::AddChecklist {
                    key: key.clone(),
                    name: name.to_owned(),
                })
                .unwrap();
        }
        let child_key = engine
            .execute(Command::CreateSubtask {
                parent: key.clone(),
                title: "Write the copy".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        assert!(matches!(
            engine.execute(Command::ConvertSubtaskToChecklistItem {
                parent: key.clone(),
                child: child_key.clone(),
                checklist_id: None,
            }),
            Err(EngineError::InvalidTask(_))
        ));
        assert!(engine.task(&child_key).is_some());

        // A task with no checklists gets a default one, and the child still
        // exists until the conversion succeeds.
        let bare = engine
            .execute(Command::CreateTask {
                title: "Bare".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let bare_child = engine
            .execute(Command::CreateSubtask {
                parent: bare.clone(),
                title: "Child work".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::ConvertSubtaskToChecklistItem {
                parent: bare.clone(),
                child: bare_child.clone(),
                checklist_id: None,
            })
            .unwrap();
        let bare_task = engine.task(&bare).unwrap();
        assert_eq!(bare_task.checklists.len(), 1);
        assert_eq!(bare_task.checklists[0].name, "Checklist");
        assert_eq!(bare_task.checklists[0].items[0].text, "Child work");
        assert!(engine.task(&bare_child).is_none());
    }

    #[test]
    fn deleting_moves_the_task_file_to_trash_and_persists() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Trash me".to_owned(),
                list: Some("Team/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let task = engine.task(&key).unwrap().clone();
        let original = dir.path().join("tasks").join(task.relative_file_path());
        assert!(original.exists());
        // Opening a workspace does not create a trash folder or migrate
        // anything; the folder appears with the first delete.
        assert!(!dir.path().join("tasks/.maham-trash").exists());

        engine
            .execute(Command::DeleteTask { key: key.clone() })
            .unwrap();
        assert!(engine.task(&key).is_none());
        assert!(engine.tasks().is_empty());
        assert!(!original.exists());

        let entries = engine.trash_entries();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.title, "Trash me");
        assert_eq!(entry.key, key);
        assert_eq!(entry.task_id, task.id);
        assert_eq!(entry.list.as_deref(), Some("Team/Work"));
        assert_eq!(entry.list_label(), "Team/Work");
        assert_eq!(entry.original_path, format!("Team/Work/{}.md", task.id));
        assert!(entry.deleted_at <= Utc::now());
        assert!(entry.deleted_at > Utc::now() - chrono::Duration::minutes(1));

        let trash_dir = dir.path().join("tasks/.maham-trash");
        let trashed_file = trash_dir.join(format!("{}.md", entry.id));
        let sidecar = trash_dir.join(format!("{}.json", entry.id));
        assert!(trashed_file.exists());
        assert!(sidecar.exists());
        let raw = std::fs::read_to_string(&sidecar).unwrap();
        assert!(raw.contains("\"original_path\""));
        assert!(raw.contains(&format!("Team/Work/{}.md", task.id)));

        // The trash folder is hidden from the task scanner and survives a
        // workspace reload.
        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.tasks().is_empty());
        assert_eq!(reopened.trash_entries().len(), 1);
        assert_eq!(reopened.trash_entries()[0].key, key);
        reopened.execute(Command::ListTrash).unwrap();
        assert_eq!(reopened.trash_entries().len(), 1);
    }

    #[test]
    fn restoring_a_trashed_task_returns_it_to_its_list_and_key() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Bring me back".to_owned(),
                list: Some("Team/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let original = dir
            .path()
            .join("tasks")
            .join(engine.task(&key).unwrap().relative_file_path());
        engine
            .execute(Command::DeleteTask { key: key.clone() })
            .unwrap();
        let entry = engine.trash_entries()[0].clone();
        let trashed_file = dir
            .path()
            .join("tasks/.maham-trash")
            .join(format!("{}.md", entry.id));
        let sidecar = dir
            .path()
            .join("tasks/.maham-trash")
            .join(format!("{}.json", entry.id));

        let outcome = engine
            .execute(Command::RestoreTask {
                trash_id: entry.id.clone(),
            })
            .unwrap();
        assert_eq!(outcome.task.as_deref(), Some(key.as_str()));
        assert_eq!(engine.selected_key(), Some(key.as_str()));
        assert_eq!(engine.task(&key).unwrap().title, "Bring me back");
        assert!(original.exists());
        assert!(!trashed_file.exists());
        assert!(!sidecar.exists());
        assert!(engine.trash_entries().is_empty());
        assert_eq!(engine.lists(), &["Team/Work".to_owned()]);
    }

    #[test]
    fn restoring_into_an_occupied_path_uses_a_fresh_id() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Shared name".to_owned(),
                list: Some("Team/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    body: Some("original body".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let original = dir
            .path()
            .join("tasks")
            .join(engine.task(&key).unwrap().relative_file_path());
        engine
            .execute(Command::DeleteTask { key: key.clone() })
            .unwrap();
        let trash_id = engine.trash_entries()[0].id.clone();

        // Creating the same title again reuses the original file stem and
        // occupies the path the trash entry wants.
        let replacement = engine
            .execute(Command::CreateTask {
                title: "Shared name".to_owned(),
                list: Some("Team/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(replacement, key);
        engine
            .execute(Command::UpdateTask {
                key: replacement.clone(),
                patch: TaskPatch {
                    body: Some("replacement body".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();

        let restored = engine
            .execute(Command::RestoreTask { trash_id })
            .unwrap()
            .task
            .unwrap();
        assert_ne!(restored, replacement);
        assert!(restored.contains("-restored"));
        assert_eq!(engine.task(&restored).unwrap().body, "original body");
        assert_eq!(engine.task(&replacement).unwrap().body, "replacement body");
        assert!(original.exists());
        assert!(std::fs::read_to_string(&original)
            .unwrap()
            .contains("replacement body"));
        assert!(engine.trash_entries().is_empty());
    }

    #[test]
    fn restoring_recreates_a_deleted_list_folder() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Team".to_owned(),
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: Some("Design".to_owned()),
                name: "Web".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "A home to return to".to_owned(),
                list: Some("Team/Design/Web".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::DeleteTask { key: key.clone() })
            .unwrap();
        engine
            .execute(Command::DeleteList {
                name: "Team/Design/Web".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::DeleteFolder {
                name: "Team/Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::DeleteSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        assert!(!dir.path().join("tasks/Team").exists());

        let trash_id = engine.trash_entries()[0].id.clone();
        let restored = engine
            .execute(Command::RestoreTask { trash_id })
            .unwrap()
            .task
            .unwrap();
        assert_eq!(restored, key);
        assert!(dir.path().join("tasks/Team/Design/Web").is_dir());
        assert!(dir.path().join("tasks/Team/.maham-space").exists());
        assert!(dir.path().join("tasks/Team/Design/.maham-folder").exists());
        assert!(engine.lists().iter().any(|list| list == "Team/Design/Web"));
        assert!(engine
            .folders()
            .iter()
            .any(|folder| folder == "Team/Design"));
    }

    #[test]
    fn purging_and_emptying_trash_removes_files_and_metadata() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let first = engine
            .execute(Command::CreateTask {
                title: "First to go".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let second = engine
            .execute(Command::CreateTask {
                title: "Second to go".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine.execute(Command::DeleteTask { key: first }).unwrap();
        engine.execute(Command::DeleteTask { key: second }).unwrap();
        assert_eq!(engine.trash_entries().len(), 2);

        let trash_dir = dir.path().join("tasks/.maham-trash");
        let purged = engine.trash_entries()[0].clone();
        let purged_file = trash_dir.join(format!("{}.md", purged.id));
        let purged_meta = trash_dir.join(format!("{}.json", purged.id));
        engine
            .execute(Command::PurgeTask {
                trash_id: purged.id.clone(),
            })
            .unwrap();
        assert!(!purged_file.exists());
        assert!(!purged_meta.exists());
        assert_eq!(engine.trash_entries().len(), 1);

        let remaining = engine.trash_entries()[0].clone();
        let remaining_file = trash_dir.join(format!("{}.md", remaining.id));
        let remaining_meta = trash_dir.join(format!("{}.json", remaining.id));
        engine.execute(Command::EmptyTrash).unwrap();
        assert!(engine.trash_entries().is_empty());
        assert!(!remaining_file.exists());
        assert!(!remaining_meta.exists());
        assert!(!trash_dir.exists());
    }

    #[test]
    fn creates_unique_ids_and_clears_filters() {
        let mut engine = Engine::sample();
        engine
            .execute(Command::SetFilter {
                filter: Filter::Done,
            })
            .unwrap();
        engine
            .execute(Command::SetQuery {
                query: "does not match".to_owned(),
            })
            .unwrap();

        let first = engine
            .execute(Command::CreateTask {
                title: "Same title".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let second = engine
            .execute(Command::CreateTask {
                title: "Same title".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();

        assert_ne!(first, second);
        assert_eq!(engine.filter(), Filter::All);
        assert!(engine.query().is_empty());
        assert!(engine
            .visible_tasks()
            .iter()
            .any(|task| task.key() == second));
    }

    #[test]
    fn lists_are_folders_and_delete_moves_tasks_to_inbox() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.lists(), &["Team/Work".to_owned()]);
        assert_eq!(
            engine.list_filter(),
            &ListFilter::List("Team/Work".to_owned())
        );

        let key = engine
            .execute(Command::CreateTask {
                title: "Deep work".to_owned(),
                list: Some("Team/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.list.as_deref(), Some("Team/Work"));
        assert_eq!(task.key(), key);
        let listed_path = dir
            .path()
            .join("tasks/Team/Work")
            .join(format!("{}.md", task.id));
        assert!(listed_path.exists());

        let outcome = engine
            .execute(Command::MoveTaskToList {
                key: key.clone(),
                list: None,
            })
            .unwrap();
        assert!(engine.task(&key).is_none());
        let moved_key = outcome.task.expect("move reports the new key");
        let moved = engine
            .task(&moved_key)
            .expect("moved task should exist under its new key");
        assert_eq!(moved.title, "Deep work");
        assert!(moved.list.is_none());
        assert!(!listed_path.exists());
        assert!(dir
            .path()
            .join("tasks")
            .join(format!("{}.md", moved.id))
            .exists());

        let kept_key = engine
            .execute(Command::CreateTask {
                title: "Keep me".to_owned(),
                list: Some("Team/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::DeleteList {
                name: "Team/Work".to_owned(),
            })
            .unwrap();
        assert!(engine.lists().is_empty());
        assert!(!dir.path().join("tasks/Team/Work").exists());
        assert!(engine.task(&kept_key).is_none());
        let kept = engine
            .tasks()
            .iter()
            .find(|task| task.title == "Keep me")
            .unwrap();
        assert!(kept.list.is_none());
        assert_eq!(engine.list_filter(), &ListFilter::Inbox);
    }

    #[test]
    fn same_file_stem_can_exist_in_two_lists() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        for name in ["One", "Two"] {
            engine
                .execute(Command::CreateList {
                    space: "Team".to_owned(),
                    folder: None,
                    name: name.to_owned(),
                })
                .unwrap();
        }
        let one = engine
            .execute(Command::CreateTask {
                title: "Shared title".to_owned(),
                list: Some("Team/One".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let two = engine
            .execute(Command::CreateTask {
                title: "Shared title".to_owned(),
                list: Some("Team/Two".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert_ne!(one, two);
        assert_eq!(engine.tasks().len(), 2);
        assert!(engine.task(&one).is_some());
        assert!(engine.task(&two).is_some());
    }

    #[test]
    fn renames_a_list_and_keeps_selection() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Brief".to_owned(),
                list: Some("Team/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();

        engine
            .execute(Command::RenameList {
                from: "Team/Work".to_owned(),
                to: "Job".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.lists(), &["Team/Job".to_owned()]);
        assert_eq!(
            engine.list_filter(),
            &ListFilter::List("Team/Job".to_owned())
        );
        let renamed = engine.selected_task().unwrap();
        assert_eq!(renamed.list.as_deref(), Some("Team/Job"));
        assert_eq!(engine.selected_key(), Some(renamed.key().as_str()));
        assert!(renamed.key().starts_with("Team/Job/"));
        assert!(!key.starts_with("Team/Job/"));
        assert!(dir.path().join("tasks/Team/Job").is_dir());
        assert!(!dir.path().join("tasks/Team/Work").exists());
    }

    #[test]
    fn rejects_invalid_lists() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        assert!(matches!(
            engine.execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: None,
                name: "../escape".to_owned(),
            }),
            Err(EngineError::InvalidList(_))
        ));
        assert!(matches!(
            engine.execute(Command::CreateTask {
                title: "Task".to_owned(),
                list: Some("Missing".to_owned()),
            }),
            Err(EngineError::ListNotFound(_))
        ));
    }

    #[test]
    fn search_tag_and_filter_views() {
        let mut engine = Engine::sample();
        engine
            .execute(Command::SetFilter {
                filter: Filter::Todo,
            })
            .unwrap();
        assert!(engine.visible_tasks().iter().all(|task| !task.is_done()));

        engine
            .execute(Command::SetFilter {
                filter: Filter::All,
            })
            .unwrap();
        engine
            .execute(Command::SetTagFilter {
                tag: Some("work".to_owned()),
            })
            .unwrap();
        let visible = engine.visible_tasks();
        assert!(!visible.is_empty());
        assert!(visible
            .iter()
            .all(|task| task.tags.iter().any(|tag| tag == "work")));

        engine.execute(Command::SetTagFilter { tag: None }).unwrap();
        engine
            .execute(Command::SetFilter {
                filter: Filter::All,
            })
            .unwrap();
        engine
            .execute(Command::SetQuery {
                query: "roadmap".to_owned(),
            })
            .unwrap();
        let visible = engine.visible_tasks();
        assert_eq!(visible.len(), 1);
        assert!(visible[0].title.contains("roadmap"));
    }

    #[test]
    fn attaches_and_removes_files() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "With file".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let source = dir.path().join("note.txt");
        std::fs::write(&source, b"hello attachment").unwrap();
        engine
            .execute(Command::AttachFile {
                key: key.clone(),
                path: source,
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.attachments.len(), 1);
        assert_eq!(
            engine.read_asset(&task.attachments[0].path).unwrap(),
            b"hello attachment"
        );
        assert_eq!(engine.asset_size(&task.attachments[0].path).unwrap(), 16);
        assert!(engine
            .list_assets()
            .unwrap()
            .contains(&task.attachments[0].path));
        let usage = engine.attachment_usage();
        assert_eq!(usage.files, 1);
        assert_eq!(usage.total_bytes, 16);
        assert_eq!(usage.unused_files, 0);
        let attachment = task.attachments[0].id.clone();
        engine
            .execute(Command::RemoveAttachment {
                key: key.clone(),
                attachment,
            })
            .unwrap();
        assert!(engine.task(&key).unwrap().attachments.is_empty());
        assert!(engine.list_assets().unwrap().is_empty());
        let orphan = dir
            .path()
            .join("tasks")
            .join(".maham")
            .join("assets")
            .join("999-orphan.txt");
        std::fs::write(&orphan, b"orphan bytes").unwrap();
        let usage = engine.attachment_usage();
        assert_eq!(usage.files, 1);
        assert_eq!(usage.unused_files, 1);
        assert_eq!(usage.unused_bytes, 12);
        engine.execute(Command::CleanupUnusedAssets).unwrap();
        assert!(engine.list_assets().unwrap().is_empty());
        assert_eq!(engine.attachment_usage().files, 0);
    }

    #[test]
    fn asset_references_match_raw_and_encoded_names() {
        let marks = "A cover: .maham/assets/1-launch plan.png\nA link: [file](.maham/assets/2-report%20final.pdf)";
        assert!(asset_is_referenced("1-launch plan.png", marks));
        assert!(asset_is_referenced("2-report final.pdf", marks));
        assert!(!asset_is_referenced("3-missing.png", marks));
    }

    #[test]
    fn duplicates_and_archives_tasks() {
        let mut engine = Engine::sample();
        let key = engine.tasks()[0].key();
        let copy = engine
            .execute(Command::DuplicateTask { key: key.clone() })
            .unwrap()
            .created
            .unwrap();
        assert!(engine.task(&copy).is_some());
        assert_eq!(
            engine.task(&copy).unwrap().title,
            engine.task(&key).unwrap().title
        );

        engine
            .execute(Command::SetTaskArchived {
                key: key.clone(),
                archived: true,
            })
            .unwrap();
        assert!(engine.visible_tasks().iter().all(|task| task.key() != key));
        engine
            .execute(Command::SetTaskArchived {
                key: key.clone(),
                archived: false,
            })
            .unwrap();
        assert!(engine.visible_tasks().iter().any(|task| task.key() == key));
    }

    fn make_list(engine: &mut Engine, space: &str, name: &str) -> String {
        if !engine.spaces().iter().any(|existing| existing == space) {
            engine
                .execute(Command::CreateSpace {
                    name: space.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::CreateList {
                space: space.to_owned(),
                folder: None,
                name: name.to_owned(),
            })
            .unwrap();
        format!("{space}/{name}")
    }

    #[test]
    fn duplicate_options_defaults_and_serde_are_stable() {
        let defaults = DuplicateOptions::default();
        assert!(!defaults.include_subtasks);
        assert!(!defaults.include_comments);
        assert!(defaults.include_attachments);
        assert!(defaults.include_checklists);
        assert!(defaults.include_fields);
        assert!(!defaults.include_time);
        assert_eq!(defaults.destination_list, None);

        let parsed: DuplicateOptions = serde_json::from_str("{}").unwrap();
        assert_eq!(parsed, defaults);
        let parsed: DuplicateOptions = serde_json::from_str(
            r#"{"include_subtasks":true,"include_comments":true,"include_time":true,"destination_list":"Work/Projects"}"#,
        )
        .unwrap();
        assert!(parsed.include_subtasks);
        assert!(parsed.include_comments);
        assert!(parsed.include_time);
        assert!(
            parsed.include_attachments,
            "unspecified flags keep defaults"
        );
        assert_eq!(parsed.destination_list.as_deref(), Some("Work/Projects"));
        assert!(serde_json::to_string(&defaults)
            .unwrap()
            .contains("\"include_subtasks\":false"));
    }

    #[test]
    fn duplicate_options_include_comments_time_and_fields_on_request() {
        let mut engine = Engine::sample();
        let key = engine.tasks()[0].key();
        let parent = engine
            .execute(Command::CreateSubtask {
                parent: key.clone(),
                title: "Nested child".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::AddComment {
                key: key.clone(),
                body: "Keep this note".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::AddTimeEntry {
                key: key.clone(),
                start: Utc::now(),
                duration: 90,
                description: "tracked".to_owned(),
                billable: false,
                tags: Vec::new(),
            })
            .unwrap();
        engine
            .execute(Command::AddChecklist {
                key: key.clone(),
                name: "Steps".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: "group".to_owned(),
                value: Some(FieldValue::Text("Marketing".to_owned())),
            })
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    priority: Some(Priority::High),
                    tags: Some(vec!["copy".to_owned()]),
                    assignees: Some(vec!["You".to_owned()]),
                    due_date: Some(Some(NaiveDate::from_ymd_opt(2026, 12, 20).unwrap())),
                    start_date: Some(Some(NaiveDate::from_ymd_opt(2026, 12, 10).unwrap())),
                    time_estimate: Some(Some(3600)),
                    ..Default::default()
                },
            })
            .unwrap();

        let before = engine.tasks().len();
        let default_copy = engine
            .execute(Command::DuplicateTaskWithOptions {
                key: key.clone(),
                options: DuplicateOptions::default(),
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(engine.tasks().len(), before + 1, "subtasks stay off");
        assert!(engine.task(&parent).is_some());
        assert!(!engine
            .tasks()
            .iter()
            .any(|task| task.parent == Some(parent.clone()) && task.key() != parent));
        let copy = engine.task(&default_copy).unwrap();
        let source = engine.task(&key).unwrap();
        assert!(copy.comments.is_empty());
        assert!(copy.time_entries.is_empty());
        assert_eq!(copy.checklists, source.checklists);
        assert_eq!(copy.fields, source.fields);
        assert_eq!(copy.time_estimate, source.time_estimate);
        assert_eq!(copy.priority, Priority::High);
        assert_eq!(copy.tags, ["copy"]);
        assert_eq!(copy.assignees, ["You"]);
        assert_eq!(copy.due_date, source.due_date);
        assert_eq!(copy.start_date, source.start_date);
        assert_eq!(copy.activity[0].kind, "created");

        let full_copy = engine
            .execute(Command::DuplicateTaskWithOptions {
                key: key.clone(),
                options: DuplicateOptions {
                    include_subtasks: true,
                    include_comments: true,
                    include_time: true,
                    include_fields: false,
                    include_checklists: false,
                    include_attachments: true,
                    destination_list: None,
                },
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(engine.tasks().len(), before + 1 + 2, "task and child");
        let copy = engine.task(&full_copy).unwrap();
        assert_eq!(copy.comments.len(), 1);
        assert_eq!(copy.comments[0].body, "Keep this note");
        assert_eq!(copy.time_entries.len(), 1);
        assert!(copy.fields.is_empty());
        assert!(copy.checklists.is_empty());
        let child_copy = engine
            .tasks()
            .iter()
            .find(|task| task.parent.as_deref() == Some(full_copy.as_str()))
            .unwrap();
        assert_eq!(child_copy.title, "Nested child");
        assert_eq!(child_copy.list, copy.list);
    }

    #[test]
    fn duplicates_nested_subtasks_and_remaps_links() {
        let mut engine = Engine::sample();
        let list = make_list(&mut engine, "Work", "Duplicates");
        let root = engine
            .execute(Command::CreateTask {
                title: "Launch".to_owned(),
                list: Some(list.clone()),
            })
            .unwrap()
            .created
            .unwrap();
        let child = engine
            .execute(Command::CreateSubtask {
                parent: root.clone(),
                title: "Write copy".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        let grandchild = engine
            .execute(Command::CreateSubtask {
                parent: child.clone(),
                title: "Review copy".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        let external = engine
            .execute(Command::CreateTask {
                title: "External".to_owned(),
                list: Some(list.clone()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::SetDependencies {
                key: child.clone(),
                waiting_on: vec![grandchild.clone(), external.clone()],
            })
            .unwrap();

        let outcome = engine
            .execute(Command::DuplicateTaskWithOptions {
                key: root.clone(),
                options: DuplicateOptions {
                    include_subtasks: true,
                    destination_list: Some(list.clone()),
                    ..Default::default()
                },
            })
            .unwrap();
        let copied_root = outcome.created.clone().unwrap();
        assert!(outcome.task.as_deref() == Some(copied_root.as_str()));
        let copied_child = engine
            .tasks()
            .iter()
            .find(|task| task.parent.as_deref() == Some(copied_root.as_str()))
            .unwrap()
            .key();
        let copied_grandchild = engine
            .tasks()
            .iter()
            .find(|task| task.parent.as_deref() == Some(copied_child.as_str()))
            .unwrap()
            .key();
        assert_eq!(engine.subtasks(&copied_root).len(), 1);
        assert_eq!(engine.subtasks(&copied_child).len(), 1);
        assert_ne!(copied_child, child);
        assert_ne!(copied_grandchild, grandchild);
        assert_eq!(
            engine.task(&copied_child).unwrap().waiting_on,
            vec![copied_grandchild.clone()],
            "internal dependency is remapped; the external one is dropped"
        );
        assert!(engine.task(&copied_root).unwrap().waiting_on.is_empty());
        assert_eq!(
            engine.task(&copied_root).unwrap().list.as_deref(),
            Some(list.as_str())
        );
        for copied in [&copied_root, &copied_child, &copied_grandchild] {
            assert!(engine
                .task(copied)
                .unwrap()
                .activity
                .iter()
                .any(|entry| entry.kind == "created"));
        }
    }

    #[test]
    fn duplicate_destination_is_validated_and_ids_do_not_collide() {
        let mut engine = Engine::sample();
        let source_list = make_list(&mut engine, "Work", "Source");
        let destination = make_list(&mut engine, "Personal", "Destination");
        let key = engine
            .execute(Command::CreateTask {
                title: "Duplicate me".to_owned(),
                list: Some(source_list.clone()),
            })
            .unwrap()
            .created
            .unwrap();
        let existing = engine
            .execute(Command::CreateTask {
                title: "Duplicate me".to_owned(),
                list: Some(destination.clone()),
            })
            .unwrap()
            .created
            .unwrap();
        assert!(engine.task(&existing).is_some());

        let first = engine
            .execute(Command::DuplicateTaskWithOptions {
                key: key.clone(),
                options: DuplicateOptions {
                    destination_list: Some(destination.clone()),
                    ..Default::default()
                },
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(
            engine.task(&first).unwrap().list.as_deref(),
            Some(destination.as_str())
        );
        assert!(
            first.ends_with("-2"),
            "existing stem forces a suffix: {first}"
        );
        let second = engine
            .execute(Command::DuplicateTaskWithOptions {
                key: key.clone(),
                options: DuplicateOptions {
                    destination_list: Some(destination.clone()),
                    ..Default::default()
                },
            })
            .unwrap()
            .created
            .unwrap();
        assert!(
            second.ends_with("-3"),
            "second copy keeps counting: {second}"
        );

        let before = engine.tasks().len();
        let error = engine
            .execute(Command::DuplicateTaskWithOptions {
                key: key.clone(),
                options: DuplicateOptions {
                    destination_list: Some("Missing/List".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap_err();
        assert!(matches!(error, EngineError::ListNotFound(_)));
        assert_eq!(engine.tasks().len(), before);
    }

    #[test]
    fn duplicate_copies_attachments_into_independent_assets() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "With files".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let source_file = dir.path().join("brief.txt");
        std::fs::write(&source_file, b"original bytes").unwrap();
        engine
            .execute(Command::AttachFile {
                key: key.clone(),
                path: source_file,
            })
            .unwrap();
        let source_attachment = engine.task(&key).unwrap().attachments[0].clone();
        engine
            .execute(Command::SetCover {
                key: key.clone(),
                cover: Some(source_attachment.path.clone()),
            })
            .unwrap();

        let copy = engine
            .execute(Command::DuplicateTaskWithOptions {
                key: key.clone(),
                options: DuplicateOptions::default(),
            })
            .unwrap()
            .created
            .unwrap();
        let copied_attachment = engine.task(&copy).unwrap().attachments[0].clone();
        assert_ne!(copied_attachment.path, source_attachment.path);
        assert_eq!(
            engine.read_asset(&copied_attachment.path).unwrap(),
            b"original bytes"
        );
        assert_eq!(
            engine.task(&copy).unwrap().cover.as_deref(),
            Some(copied_attachment.path.as_str())
        );

        let assets_before = engine.list_assets().unwrap().len();
        let without_assets = engine
            .execute(Command::DuplicateTaskWithOptions {
                key: key.clone(),
                options: DuplicateOptions {
                    include_attachments: false,
                    ..Default::default()
                },
            })
            .unwrap()
            .created
            .unwrap();
        assert!(engine.task(&without_assets).unwrap().attachments.is_empty());
        assert!(engine.task(&without_assets).unwrap().cover.is_none());
        assert_eq!(
            engine.list_assets().unwrap().len(),
            assets_before,
            "turning attachments off creates no asset files"
        );

        engine
            .execute(Command::RemoveAttachment {
                key: key.clone(),
                attachment: source_attachment.id.clone(),
            })
            .unwrap();
        assert!(engine.task(&key).unwrap().attachments.is_empty());
        assert_eq!(
            engine.read_asset(&copied_attachment.path).unwrap(),
            b"original bytes",
            "the copy keeps its own asset after the source removes its file"
        );

        let mut reloaded = Engine::new();
        reloaded.open_workspace(dir.path().to_path_buf()).unwrap();
        let reloaded_copy = reloaded.task(&copy).unwrap();
        assert_eq!(reloaded_copy.attachments.len(), 1);
        assert_eq!(
            reloaded
                .read_asset(&reloaded_copy.attachments[0].path)
                .unwrap(),
            b"original bytes"
        );
        assert_eq!(
            reloaded_copy.cover.as_deref(),
            Some(reloaded_copy.attachments[0].path.as_str())
        );
    }

    #[test]
    fn missing_attachment_assets_leave_no_partial_task() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Broken files".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let source_file = dir.path().join("gone.txt");
        std::fs::write(&source_file, b"gone").unwrap();
        engine
            .execute(Command::AttachFile {
                key: key.clone(),
                path: source_file,
            })
            .unwrap();
        let attachment = engine.task(&key).unwrap().attachments[0].clone();
        std::fs::remove_file(dir.path().join("tasks").join(&attachment.path)).unwrap();

        let before: Vec<String> = engine.tasks().iter().map(Task::key).collect();
        let error = engine
            .execute(Command::DuplicateTaskWithOptions {
                key: key.clone(),
                options: DuplicateOptions::default(),
            })
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::Store(_) | EngineError::InvalidTask(_)
        ));
        let after: Vec<String> = engine.tasks().iter().map(Task::key).collect();
        assert_eq!(
            after, before,
            "no copy is visible after a failed asset read"
        );
        let mut reloaded = Engine::new();
        reloaded.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reloaded.tasks().len(), before.len());
        assert_eq!(reloaded.task(&key).unwrap().attachments.len(), 1);
    }

    #[test]
    fn write_failure_removes_subtasks_written_before_the_main_task() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let list = make_list(&mut engine, "Work", "Write failures");
        let root = engine
            .execute(Command::CreateTask {
                title: "Root copy".to_owned(),
                list: Some(list.clone()),
            })
            .unwrap()
            .created
            .unwrap();
        let child = engine
            .execute(Command::CreateSubtask {
                parent: root.clone(),
                title: "Child copy".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        let today = engine.today();
        let root_copy_id = format!("{}-2", task_id_for("Root copy", today));
        let root_copy_path = dir
            .path()
            .join("tasks")
            .join(&list)
            .join(format!("{root_copy_id}.md"));
        std::fs::create_dir_all(&root_copy_path).unwrap();
        let child_copy_id = format!("{}-2", task_id_for("Child copy", today));
        let child_copy_path = dir
            .path()
            .join("tasks")
            .join(&list)
            .join(format!("{child_copy_id}.md"));
        let before: Vec<String> = engine.tasks().iter().map(Task::key).collect();

        let error = engine
            .execute(Command::DuplicateTaskWithOptions {
                key: root.clone(),
                options: DuplicateOptions {
                    include_subtasks: true,
                    ..Default::default()
                },
            })
            .unwrap_err();
        assert!(matches!(error, EngineError::Store(_)));
        let after: Vec<String> = engine.tasks().iter().map(Task::key).collect();
        assert_eq!(after, before);
        assert!(
            !child_copy_path.exists(),
            "the child written before the failure is cleaned up"
        );
        assert!(engine.task(&child).is_some());
    }

    #[test]
    fn dependencies_are_stored_and_cleaned_up() {
        let mut engine = Engine::sample();
        let first = engine.tasks()[0].key();
        let second = engine.tasks()[1].key();
        engine
            .execute(Command::SetDependencies {
                key: second.clone(),
                waiting_on: vec![first.clone()],
            })
            .unwrap();
        assert!(engine
            .blocking(&first)
            .iter()
            .any(|task| task.key() == second));
        engine.execute(Command::DeleteTask { key: first }).unwrap();
        assert!(engine
            .task(&second)
            .is_some_and(|task| task.waiting_on.is_empty()));
    }

    #[test]
    fn rejects_self_dependencies() {
        let mut engine = Engine::sample();
        let key = engine.tasks()[0].key();
        let error = engine
            .execute(Command::SetDependencies {
                key: key.clone(),
                waiting_on: vec![key.clone()],
            })
            .unwrap_err();
        assert!(matches!(error, EngineError::SelfDependency));
        assert!(engine.task(&key).unwrap().waiting_on.is_empty());
    }

    #[test]
    fn rejects_direct_dependency_cycles() {
        let mut engine = Engine::sample();
        let first = engine.tasks()[0].key();
        let second = engine.tasks()[1].key();
        engine
            .execute(Command::SetDependencies {
                key: first.clone(),
                waiting_on: vec![second.clone()],
            })
            .unwrap();
        let error = engine
            .execute(Command::SetDependencies {
                key: second.clone(),
                waiting_on: vec![first.clone()],
            })
            .unwrap_err();
        assert!(matches!(error, EngineError::DependencyCycle(_)));
        assert!(engine.task(&second).unwrap().waiting_on.is_empty());
    }

    #[test]
    fn rejects_transitive_dependency_cycles() {
        let mut engine = Engine::sample();
        let first = engine.tasks()[0].key();
        let second = engine.tasks()[1].key();
        let third = engine.tasks()[2].key();
        engine
            .execute(Command::SetDependencies {
                key: first.clone(),
                waiting_on: vec![second.clone()],
            })
            .unwrap();
        engine
            .execute(Command::SetDependencies {
                key: second.clone(),
                waiting_on: vec![third.clone()],
            })
            .unwrap();
        let error = engine
            .execute(Command::SetDependencies {
                key: third.clone(),
                waiting_on: vec![first.clone()],
            })
            .unwrap_err();
        assert!(matches!(error, EngineError::DependencyCycle(_)));
        assert!(engine.task(&third).unwrap().waiting_on.is_empty());
    }

    #[test]
    fn accepts_valid_dependency_chains() {
        let mut engine = Engine::sample();
        let first = engine.tasks()[0].key();
        let second = engine.tasks()[1].key();
        let third = engine.tasks()[2].key();
        engine
            .execute(Command::SetDependencies {
                key: second.clone(),
                waiting_on: vec![first.clone()],
            })
            .unwrap();
        engine
            .execute(Command::SetDependencies {
                key: third.clone(),
                waiting_on: vec![second.clone()],
            })
            .unwrap();
        assert_eq!(
            engine.task(&third).unwrap().waiting_on,
            vec![second.clone()]
        );
        assert_eq!(
            engine.task(&second).unwrap().waiting_on,
            vec![first.clone()]
        );
        assert_eq!(
            engine
                .dependent_tasks(&first)
                .iter()
                .map(|task| task.key())
                .collect::<Vec<_>>()
                .len(),
            2
        );
    }

    #[test]
    fn keeps_dangling_dependencies_and_ignores_them() {
        let mut engine = Engine::sample();
        let key = engine.tasks()[0].key();
        let dangling = "Archive/Old/missing-task".to_owned();
        engine
            .execute(Command::SetDependencies {
                key: key.clone(),
                waiting_on: vec![dangling.clone()],
            })
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().waiting_on,
            vec![dangling.clone()]
        );
        assert_eq!(engine.unresolved_dependencies(&key), 1);
        assert!(engine.blocking(&dangling).is_empty());
        assert!(engine.dependent_tasks(&dangling).is_empty());
        assert_eq!(engine.completion_warnings(&key).unfinished_dependencies, 0);
    }

    #[test]
    fn completion_warnings_count_unresolved_work() {
        let mut engine = Engine::sample();
        let parent = engine
            .tasks()
            .iter()
            .find(|task| !task.is_done())
            .map(Task::key)
            .expect("an open sample task");
        let blocker = engine
            .tasks()
            .iter()
            .find(|task| !task.is_done() && task.key() != parent)
            .map(Task::key)
            .expect("a second open sample task");
        let clean = engine
            .execute(Command::CreateTask {
                title: "Clean task".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let child = engine
            .execute(Command::CreateSubtask {
                parent: parent.clone(),
                title: "Open subtask".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        let done_child = engine
            .execute(Command::CreateSubtask {
                parent: parent.clone(),
                title: "Done subtask".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: done_child,
                patch: TaskPatch {
                    status: Some(Status::Done.as_str().to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let mut checklist = crate::model::Checklist::new("Launch");
        let mut first = crate::model::ChecklistItem::new("Write copy");
        first.done = true;
        checklist.items.push(first);
        checklist
            .items
            .push(crate::model::ChecklistItem::new("Take screenshots"));
        checklist
            .items
            .push(crate::model::ChecklistItem::new("Publish"));
        engine
            .execute(Command::UpdateTask {
                key: parent.clone(),
                patch: TaskPatch {
                    checklists: Some(vec![checklist]),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::SetDependencies {
                key: parent.clone(),
                waiting_on: vec![blocker.clone()],
            })
            .unwrap();

        let warnings = engine.completion_warnings(&parent);
        assert_eq!(warnings.open_subtasks, 1);
        assert_eq!(warnings.open_checklist_items, 2);
        assert_eq!(warnings.unfinished_dependencies, 1);
        assert_eq!(warnings.total(), 4);
        assert!(!warnings.is_empty());
        let _ = child;

        assert!(engine.completion_warnings(&clean).is_empty());
        engine
            .execute(Command::UpdateTask {
                key: blocker,
                patch: TaskPatch {
                    status: Some(Status::Done.as_str().to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(
            engine.completion_warnings(&parent).unfinished_dependencies,
            0
        );
    }

    #[test]
    fn completion_warnings_ignore_resolved_work() {
        let mut engine = Engine::sample();
        let parent = engine
            .tasks()
            .iter()
            .find(|task| !task.is_done())
            .map(Task::key)
            .expect("an open sample task");
        let child = engine
            .execute(Command::CreateSubtask {
                parent: parent.clone(),
                title: "Done subtask".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: child,
                patch: TaskPatch {
                    status: Some(Status::Done.as_str().to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let mut checklist = crate::model::Checklist::new("Done");
        let mut item = crate::model::ChecklistItem::new("Finished");
        item.done = true;
        checklist.items.push(item);
        engine
            .execute(Command::UpdateTask {
                key: parent.clone(),
                patch: TaskPatch {
                    checklists: Some(vec![checklist]),
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(engine.completion_warnings(&parent).is_empty());
    }

    #[test]
    fn reschedule_targets_are_transitive_and_need_due_dates() {
        let mut engine = Engine::sample();
        let first = engine.tasks()[0].key();
        let second = engine.tasks()[1].key();
        let third = engine.tasks()[2].key();
        let undated = engine
            .execute(Command::CreateTask {
                title: "Undated dependent".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        for (key, year, month, day) in [
            (&first, 2026, 12, 10),
            (&second, 2026, 12, 12),
            (&third, 2026, 12, 15),
        ] {
            engine
                .execute(Command::UpdateTask {
                    key: key.clone(),
                    patch: TaskPatch {
                        due_date: Some(Some(NaiveDate::from_ymd_opt(year, month, day).unwrap())),
                        ..Default::default()
                    },
                })
                .unwrap();
        }
        engine
            .execute(Command::SetDependencies {
                key: second.clone(),
                waiting_on: vec![first.clone()],
            })
            .unwrap();
        engine
            .execute(Command::SetDependencies {
                key: third.clone(),
                waiting_on: vec![second.clone()],
            })
            .unwrap();
        engine
            .execute(Command::SetDependencies {
                key: undated.clone(),
                waiting_on: vec![first.clone()],
            })
            .unwrap();

        let targets = engine.reschedule_targets(&first);
        let keys: Vec<String> = targets.iter().map(|task| task.key()).collect();
        assert_eq!(keys, vec![second.clone(), third.clone()]);
        assert!(!keys.contains(&undated));
        assert_eq!(engine.dependent_tasks(&first).len(), 3);
    }

    #[test]
    fn shift_dates_handles_negative_and_year_boundaries() {
        use crate::model::{day_delta, shift_date};
        let start = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        assert_eq!(
            shift_date(start, -1),
            NaiveDate::from_ymd_opt(2025, 12, 31).unwrap()
        );
        assert_eq!(
            shift_date(start, 31),
            NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()
        );
        assert_eq!(
            shift_date(NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(), -1),
            NaiveDate::from_ymd_opt(2026, 2, 28).unwrap()
        );
        assert_eq!(
            shift_date(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(), 1),
            NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()
        );
        assert_eq!(
            day_delta(
                NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 8).unwrap()
            ),
            -2
        );
        assert_eq!(
            day_delta(
                NaiveDate::from_ymd_opt(2026, 2, 28).unwrap(),
                NaiveDate::from_ymd_opt(2026, 3, 1).unwrap()
            ),
            1
        );
    }

    #[test]
    fn view_task_lists_apply_show_subtasks_for_every_kind() {
        let mut store = MemoryTaskStore::new();
        store.create_space("Work").unwrap();
        store.create_list("Work/Projects").unwrap();
        let now = Utc::now();
        let mut root = Task::new("root", "Root", now);
        root.list = Some("Work/Projects".to_owned());
        let mut child = Task::new("child", "Child", now);
        child.list = root.list.clone();
        child.parent = Some(root.key());
        let mut grandchild = Task::new("grandchild", "Grandchild", now);
        grandchild.list = root.list.clone();
        grandchild.parent = Some(child.key());
        let mut orphan = Task::new("orphan", "Orphan", now);
        orphan.list = root.list.clone();
        orphan.parent = Some("Work/Projects/missing".to_owned());
        let mut archived = Task::new("archived", "Archived", now);
        archived.list = root.list.clone();
        archived.parent = Some(root.key());
        archived.archived = true;
        for task in [root, child, grandchild, orphan, archived] {
            store.insert(task);
        }
        let engine = Engine::from_store(Box::new(store)).unwrap();

        let visible_keys = |kind: ViewKind, show_subtasks: bool| -> BTreeSet<String> {
            engine
                .visible_tasks_for_view(kind, show_subtasks)
                .into_iter()
                .map(|task| task.id.clone())
                .collect()
        };
        let roots = BTreeSet::from(["root".to_owned()]);
        let all_visible = BTreeSet::from([
            "root".to_owned(),
            "child".to_owned(),
            "grandchild".to_owned(),
            "orphan".to_owned(),
        ]);

        for kind in ViewKind::ALL {
            assert_eq!(
                visible_keys(kind, true),
                all_visible,
                "{kind:?} shows every non-archived task"
            );
            let hidden = visible_keys(kind, false);
            if kind == ViewKind::MindMap {
                assert_eq!(hidden, all_visible, "Mind Map keeps the hierarchy");
            } else {
                assert_eq!(hidden, roots, "{kind:?} hides nested tasks");
            }
        }
    }

    #[test]
    fn creates_and_deletes_subtasks_with_the_parent() {
        let mut engine = Engine::sample();
        let parent = engine.tasks()[0].key();
        let child = engine
            .execute(Command::CreateSubtask {
                parent: parent.clone(),
                title: "Child task".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        let grandchild = engine
            .execute(Command::CreateSubtask {
                parent: child.clone(),
                title: "Grandchild task".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(engine.subtasks(&parent).len(), 1);
        assert_eq!(engine.subtasks(&child).len(), 1);
        assert!(engine
            .visible_tasks()
            .iter()
            .all(|task| task.parent.is_none()));
        let all: Vec<String> = engine
            .visible_tasks_with_subtasks()
            .iter()
            .map(|task| task.key())
            .collect();
        assert!(all.contains(&child));
        assert!(all.contains(&grandchild));
        assert_eq!(
            engine.task(&child).unwrap().list,
            engine.task(&parent).unwrap().list
        );

        engine.execute(Command::DeleteTask { key: parent }).unwrap();
        assert!(engine.task(&child).is_none());
        assert!(engine.task(&grandchild).is_none());
    }

    #[test]
    fn renaming_a_tag_updates_tasks_dedupes_and_persists() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let first = engine
            .execute(Command::CreateTask {
                title: "Alpha".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let second = engine
            .execute(Command::CreateTask {
                title: "Beta".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        for (key, tags) in [
            (&first, vec!["work".to_owned(), "office".to_owned()]),
            (&second, vec!["work".to_owned()]),
        ] {
            engine
                .execute(Command::UpdateTask {
                    key: key.clone(),
                    patch: TaskPatch {
                        tags: Some(tags),
                        ..Default::default()
                    },
                })
                .unwrap();
        }

        engine
            .execute(Command::RenameTag {
                from: "  #WORK  ".to_owned(),
                to: "  #office  ".to_owned(),
            })
            .unwrap();

        assert_eq!(engine.task(&first).unwrap().tags, vec!["office"]);
        assert_eq!(engine.task(&second).unwrap().tags, vec!["office"]);
        assert_eq!(engine.tag_usage(), vec![("office".to_owned(), 2)]);
        for invalid in ["", "#", "two words", "work,home"] {
            assert!(matches!(
                engine.execute(Command::RenameTag {
                    from: "office".to_owned(),
                    to: invalid.to_owned(),
                }),
                Err(EngineError::InvalidTag(_))
            ));
        }
        let file = std::fs::read_to_string(dir.path().join("tasks").join(format!("{first}.md")))
            .expect("renamed task file");
        assert!(file.contains("tags: [\"office\"]"));
        assert!(!file.contains("tags: [\"work\""));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.task(&first).unwrap().tags, vec!["office"]);
        assert_eq!(reopened.task(&second).unwrap().tags, vec!["office"]);
        assert_eq!(reopened.tag_usage(), vec![("office".to_owned(), 2)]);
    }

    #[test]
    fn deleting_a_tag_removes_it_and_persists() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Alpha".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    tags: Some(vec!["work".to_owned(), "office".to_owned()]),
                    ..Default::default()
                },
            })
            .unwrap();

        engine
            .execute(Command::DeleteTag {
                tag: "#work".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().tags, vec!["office"]);
        assert!(!engine.tag_usage().iter().any(|(tag, _)| tag == "work"));
        let file = std::fs::read_to_string(dir.path().join("tasks").join(format!("{key}.md")))
            .expect("deleted tag file");
        assert!(file.contains("tags: [\"office\"]"));
        assert!(!file.contains("tags: [\"work\""));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.task(&key).unwrap().tags, vec!["office"]);
        assert!(reopened
            .execute(Command::DeleteTag {
                tag: "work".to_owned()
            })
            .is_err());
    }

    #[test]
    fn tag_renames_and_deletes_clean_up_filters_and_saved_views() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Alpha".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    tags: Some(vec!["work".to_owned()]),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::SetTagFilter {
                tag: Some("work".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::SaveFilter {
                name: "Work tag".to_owned(),
            })
            .unwrap();
        let list_view = engine
            .config()
            .views
            .iter()
            .find(|view| view.kind == ViewKind::List)
            .unwrap()
            .id
            .clone();
        engine
            .execute(Command::SaveViewSettings {
                id: list_view.clone(),
                settings: ViewSettings {
                    tag_filter: Some("work".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();

        engine
            .execute(Command::RenameTag {
                from: "work".to_owned(),
                to: "focus".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.tag_filter(), Some("focus"));
        assert_eq!(engine.visible_tasks().len(), 1);
        assert_eq!(
            engine.config().saved_filters[0].tag_filter.as_deref(),
            Some("focus")
        );
        assert_eq!(
            engine
                .config()
                .views
                .iter()
                .find(|view| view.id == list_view)
                .unwrap()
                .settings
                .tag_filter
                .as_deref(),
            Some("focus")
        );

        engine
            .execute(Command::DeleteTag {
                tag: "focus".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.tag_filter(), None);
        assert_eq!(engine.config().saved_filters[0].tag_filter, None);
        assert_eq!(
            engine
                .config()
                .views
                .iter()
                .find(|view| view.id == list_view)
                .unwrap()
                .settings
                .tag_filter,
            None
        );

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.task(&key).unwrap().tags.is_empty());
        assert_eq!(reopened.tag_filter(), None);
        assert_eq!(reopened.config().saved_filters[0].tag_filter, None);
        assert_eq!(
            reopened
                .config()
                .views
                .iter()
                .find(|view| view.id == list_view)
                .unwrap()
                .settings
                .tag_filter,
            None
        );
    }

    #[test]
    fn merging_case_variants_keeps_one_spelling_and_renames_onto_other_tags() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let first = engine
            .execute(Command::CreateTask {
                title: "Alpha".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let second = engine
            .execute(Command::CreateTask {
                title: "Beta".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let third = engine
            .execute(Command::CreateTask {
                title: "Gamma".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        for (key, tag) in [(&first, "Design"), (&second, "design"), (&third, "office")] {
            engine
                .execute(Command::UpdateTask {
                    key: key.clone(),
                    patch: TaskPatch {
                        tags: Some(vec![tag.to_owned()]),
                        ..Default::default()
                    },
                })
                .unwrap();
        }
        assert_eq!(engine.tag_usage().len(), 3);

        engine
            .execute(Command::MergeTags {
                from: "Design".to_owned(),
                into: "design".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.task(&first).unwrap().tags, vec!["design"]);
        assert_eq!(engine.task(&second).unwrap().tags, vec!["design"]);
        assert_eq!(
            engine
                .tag_usage()
                .into_iter()
                .find(|(tag, _)| tag.eq_ignore_ascii_case("design"))
                .map(|(_, count)| count),
            Some(2)
        );

        engine
            .execute(Command::RenameTag {
                from: "design".to_owned(),
                to: "office".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.task(&first).unwrap().tags, vec!["office"]);
        assert_eq!(engine.task(&second).unwrap().tags, vec!["office"]);
        assert_eq!(engine.tag_usage(), vec![("office".to_owned(), 3)]);
    }

    #[test]
    fn filters_by_priority_and_due_date() {
        let mut engine = Engine::sample();
        let key = engine.tasks()[0].key();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    priority: Some(Priority::High),
                    due_date: Some(Some(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap())),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::SetPriorityFilter {
                priority: Some(Priority::High),
            })
            .unwrap();
        assert!(engine
            .visible_tasks()
            .iter()
            .all(|task| task.priority == Priority::High));
        engine
            .execute(Command::SetPriorityFilter { priority: None })
            .unwrap();
        engine
            .execute(Command::SetDueFilter {
                due: Some(crate::filter::DueFilter::NoDate),
            })
            .unwrap();
        assert!(engine
            .visible_tasks()
            .iter()
            .all(|task| task.due_date.is_none()));
        engine.execute(Command::SetDueFilter { due: None }).unwrap();
    }

    #[test]
    fn saved_filters_round_trip_and_apply() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::SetFilter {
                filter: Filter::Todo,
            })
            .unwrap();
        engine
            .execute(Command::SetPriorityFilter {
                priority: Some(Priority::High),
            })
            .unwrap();
        engine
            .execute(Command::SetTagFilter {
                tag: Some("work".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::SaveFilter {
                name: "My work".to_owned(),
            })
            .unwrap();
        let saved = engine.config().saved_filters.clone();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "My work");
        assert!(saved[0].is_active());

        engine
            .execute(Command::SetFilter {
                filter: Filter::All,
            })
            .unwrap();
        engine
            .execute(Command::SetPriorityFilter { priority: None })
            .unwrap();
        engine.execute(Command::SetTagFilter { tag: None }).unwrap();
        engine
            .execute(Command::ApplySavedFilter {
                id: saved[0].id.clone(),
            })
            .unwrap();
        assert_eq!(engine.filter(), Filter::Todo);
        assert_eq!(engine.priority_filter(), Some(Priority::High));
        assert_eq!(engine.tag_filter(), Some("work"));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.config().saved_filters.len(), 1);
        reopened
            .execute(Command::DeleteSavedFilter {
                id: saved[0].id.clone(),
            })
            .unwrap();
        assert!(reopened.config().saved_filters.is_empty());
    }

    #[test]
    fn saved_filters_can_be_renamed_with_validation() {
        let (mut engine, dir) = engine_with_temp_workspace();
        for name in ["Mine", "Theirs"] {
            engine
                .execute(Command::SaveFilter {
                    name: name.to_owned(),
                })
                .unwrap();
        }
        let saved = engine.config().saved_filters.clone();
        assert_eq!(saved.len(), 2);
        let target = saved[0].id.clone();

        engine
            .execute(Command::RenameSavedFilter {
                id: target.clone(),
                name: "  Renamed  ".to_owned(),
            })
            .unwrap();
        let names: Vec<&str> = engine
            .config()
            .saved_filters
            .iter()
            .map(|saved| saved.name.as_str())
            .collect();
        assert_eq!(names, vec!["Renamed", "Theirs"]);
        assert!(!engine
            .config()
            .saved_filters
            .iter()
            .any(|saved| saved.name == "Mine"));

        let empty = engine
            .execute(Command::RenameSavedFilter {
                id: target.clone(),
                name: "   ".to_owned(),
            })
            .unwrap_err();
        assert_eq!(empty.to_string(), "A saved filter needs a name");

        let duplicate = engine
            .execute(Command::RenameSavedFilter {
                id: target.clone(),
                name: "  THEIRS  ".to_owned(),
            })
            .unwrap_err();
        assert_eq!(
            duplicate.to_string(),
            "A saved filter named 'THEIRS' already exists"
        );
        assert_eq!(
            engine
                .config()
                .saved_filters
                .iter()
                .find(|saved| saved.id == target)
                .map(|saved| saved.name.as_str()),
            Some("Renamed")
        );

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(
            reopened
                .config()
                .saved_filters
                .iter()
                .find(|saved| saved.id == target)
                .map(|saved| saved.name.as_str()),
            Some("Renamed")
        );
    }

    #[test]
    fn filters_by_task_type_and_saves_the_type() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let bug = engine
            .execute(Command::CreateTask {
                title: "Fix crash".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let feature = engine
            .execute(Command::CreateTask {
                title: "Add search".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        for (key, task_type) in [(&bug, "bug"), (&feature, "feature")] {
            engine
                .execute(Command::UpdateTask {
                    key: key.clone(),
                    patch: TaskPatch {
                        task_type: Some(task_type.to_owned()),
                        ..Default::default()
                    },
                })
                .unwrap();
        }

        engine
            .execute(Command::SetTaskTypeFilter {
                task_type: Some("bug".to_owned()),
            })
            .unwrap();
        assert_eq!(engine.task_type_filter(), Some("bug"));
        let visible = engine.visible_tasks();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].key(), bug);
        assert_eq!(visible[0].task_type, "bug");

        engine
            .execute(Command::SaveFilter {
                name: "Bugs".to_owned(),
            })
            .unwrap();
        let saved = engine.config().saved_filters.clone();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].task_type_filter.as_deref(), Some("bug"));

        engine
            .execute(Command::SetTaskTypeFilter { task_type: None })
            .unwrap();
        assert_eq!(engine.visible_tasks().len(), 2);
        engine
            .execute(Command::ApplySavedFilter {
                id: saved[0].id.clone(),
            })
            .unwrap();
        assert_eq!(engine.task_type_filter(), Some("bug"));
        assert_eq!(engine.visible_tasks().len(), 1);
    }

    #[test]
    fn sorts_by_task_type_catalogue_order() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        for (title, task_type) in [
            ("Task one", "task"),
            ("Bug one", "bug"),
            ("Feature one", "feature"),
        ] {
            let key = engine
                .execute(Command::CreateTask {
                    title: title.to_owned(),
                    list: None,
                })
                .unwrap()
                .created
                .unwrap();
            engine
                .execute(Command::UpdateTask {
                    key,
                    patch: TaskPatch {
                        task_type: Some(task_type.to_owned()),
                        ..Default::default()
                    },
                })
                .unwrap();
        }

        let mut columns = engine.config().columns.clone();
        if let Some(column) = columns.iter_mut().find(|column| column.id == COL_TASK_TYPE) {
            column.visible = true;
        }
        engine.execute(Command::SetColumns { columns }).unwrap();

        engine
            .execute(Command::SetSort {
                column: Some(COL_TASK_TYPE.to_owned()),
                descending: false,
                then_by: Vec::new(),
            })
            .unwrap();
        let titles: Vec<String> = engine
            .visible_tasks()
            .iter()
            .map(|task| task.title.clone())
            .collect();
        assert_eq!(titles, vec!["Task one", "Bug one", "Feature one"]);

        engine
            .execute(Command::SetSort {
                column: Some(COL_TASK_TYPE.to_owned()),
                descending: true,
                then_by: Vec::new(),
            })
            .unwrap();
        let titles: Vec<String> = engine
            .visible_tasks()
            .iter()
            .map(|task| task.title.clone())
            .collect();
        assert_eq!(titles, vec!["Feature one", "Bug one", "Task one"]);
    }

    #[test]
    fn sorts_by_secondary_column() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        for (title, priority) in [
            ("Zebra", Priority::High),
            ("Alpha", Priority::High),
            ("Beta", Priority::Low),
        ] {
            let key = engine
                .execute(Command::CreateTask {
                    title: title.to_owned(),
                    list: None,
                })
                .unwrap()
                .created
                .unwrap();
            engine
                .execute(Command::UpdateTask {
                    key,
                    patch: TaskPatch {
                        priority: Some(priority),
                        ..Default::default()
                    },
                })
                .unwrap();
        }
        engine
            .execute(Command::SetSort {
                column: Some(COL_PRIORITY.to_owned()),
                descending: true,
                then_by: vec![SortSpec::new(COL_TITLE, false)],
            })
            .unwrap();
        let titles: Vec<String> = engine
            .visible_tasks()
            .iter()
            .map(|task| task.title.clone())
            .collect();
        assert_eq!(titles, vec!["Alpha", "Zebra", "Beta"]);
    }

    #[test]
    fn filters_by_assignee_and_closed_state() {
        let mut engine = Engine::sample();
        let key = engine.tasks()[0].key();
        engine
            .execute(Command::UpdateTask {
                key,
                patch: TaskPatch {
                    assignees: Some(vec!["Zakher".to_owned()]),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::SetAssigneeFilter {
                assignee: Some("zakher".to_owned()),
            })
            .unwrap();
        let visible = engine.visible_tasks();
        assert!(!visible.is_empty());
        assert!(visible
            .iter()
            .all(|task| task.assignees.iter().any(|person| person == "Zakher")));

        engine
            .execute(Command::SetAssigneeFilter { assignee: None })
            .unwrap();
        engine
            .execute(Command::SetShowClosed { show: false })
            .unwrap();
        assert!(engine.visible_tasks().iter().all(|task| !task.is_done()));
    }

    #[test]
    fn writes_files_and_refreshes_from_disk() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "On disk".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();

        let path = dir.path().join("tasks").join(format!("{key}.md"));
        assert!(path.exists());
        let contents = std::fs::read_to_string(&path).unwrap();
        assert!(contents.contains("title: \"On disk\""));

        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    body: Some("hello from the editor".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let contents = std::fs::read_to_string(&path).unwrap();
        assert!(contents.contains("hello from the editor"));

        std::fs::write(
            dir.path().join("tasks/2026-01-01-external.md"),
            "---\ntitle: \"External note\"\nstatus: done\n---\n",
        )
        .unwrap();
        engine.execute(Command::Refresh).unwrap();
        assert!(engine.task("2026-01-01-external").is_some());

        std::fs::write(
            dir.path().join("tasks/2026-01-02-external.md"),
            "---\ntitle: \"External review\"\nstatus: external-review\n---\n",
        )
        .unwrap();
        engine.execute(Command::Refresh).unwrap();
        let external = engine.task("2026-01-02-external").unwrap();
        assert_eq!(external.status, "external-review");
        assert_eq!(external.status_name, "external-review");
        assert_eq!(external.status_kind, Status::Todo);
        assert_eq!(external.status_color, "#87909E");
    }

    #[test]
    fn sets_an_explicit_theme() {
        let mut engine = Engine::new();
        assert_eq!(engine.theme(), Theme::Dark);
        engine
            .execute(Command::SetTheme {
                theme: Theme::Light,
            })
            .unwrap();
        assert_eq!(engine.theme(), Theme::Light);
        engine
            .execute(Command::SetTheme { theme: Theme::Dark })
            .unwrap();
        assert_eq!(engine.theme(), Theme::Dark);
    }

    #[test]
    fn rejects_empty_titles_and_missing_tasks() {
        let mut engine = Engine::sample();
        assert!(matches!(
            engine.execute(Command::CreateTask {
                title: "   ".to_owned(),
                list: None,
            }),
            Err(EngineError::InvalidTask(_))
        ));
        assert!(matches!(
            engine.execute(Command::ToggleStatus {
                key: "missing".to_owned()
            }),
            Err(EngineError::TaskNotFound(_))
        ));
    }

    #[test]
    fn custom_fields_persist_in_config_and_task_files() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Ship the release".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();

        engine
            .execute(Command::AddField {
                field: crate::view::FieldSpec {
                    name: "Estimate".to_owned(),
                    kind: FieldKind::Number,
                    ..Default::default()
                },
            })
            .unwrap();
        let field_id = engine.fields()[0].id.clone();
        engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: field_id.clone(),
                value: Some(FieldValue::Number(5.0)),
            })
            .unwrap();

        let config = std::fs::read_to_string(dir.path().join("tasks/.maham.yaml")).unwrap();
        assert!(config.contains("estimate"));
        assert!(config.contains("kind: number"));

        let task_file =
            std::fs::read_to_string(dir.path().join("tasks").join(format!("{key}.md"))).unwrap();
        assert!(task_file.contains("fields:\n"));
        assert!(task_file.contains("estimate: 5\n"));

        engine.execute(Command::Refresh).unwrap();
        assert_eq!(
            engine.task(&key).unwrap().field(&field_id),
            Some(&FieldValue::Number(5.0))
        );
    }

    #[test]
    fn location_fields_store_a_canonical_value_and_reject_bad_coordinates() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddField {
                field: FieldSpec {
                    name: "Place".to_owned(),
                    kind: FieldKind::Location,
                    ..Default::default()
                },
            })
            .unwrap();
        let place = engine.fields()[0].id.clone();
        let key = engine
            .execute(Command::CreateTask {
                title: "Mapped".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: place.clone(),
                value: Some(FieldValue::Text(
                    " 51.5074123, -0.1278456, London ".to_owned(),
                )),
            })
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().field(&place),
            Some(&FieldValue::Text("51.507412,-0.127846,London".to_owned()))
        );

        assert!(engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: place.clone(),
                value: Some(FieldValue::Text("91,0".to_owned())),
            })
            .is_err());
        assert!(engine
            .execute(Command::SetTaskField {
                key,
                field: place,
                value: Some(FieldValue::Text("not a place".to_owned())),
            })
            .is_err());
    }

    #[test]
    fn field_definitions_scope_to_space_folder_and_list() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Work".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        for name in ["Design", "Marketing"] {
            engine
                .execute(Command::CreateList {
                    space: "Work".to_owned(),
                    folder: Some("Website".to_owned()),
                    name: name.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: None,
                name: "General".to_owned(),
            })
            .unwrap();

        let add = |engine: &mut Engine,
                   name: &str,
                   space: Option<&str>,
                   folder: Option<&str>,
                   list: Option<&str>| {
            engine
                .execute(Command::AddField {
                    field: FieldSpec {
                        name: name.to_owned(),
                        kind: FieldKind::Text,
                        space: space.map(str::to_owned),
                        folder: folder.map(str::to_owned),
                        list: list.map(str::to_owned),
                        ..Default::default()
                    },
                })
                .unwrap()
        };
        add(&mut engine, "Client", None, None, None);
        add(&mut engine, "Budget", Some("Work"), None, None);
        add(&mut engine, "Stage", None, Some("Work/Website"), None);
        add(
            &mut engine,
            "Sprint",
            None,
            None,
            Some("Work/Website/Design"),
        );

        let names = |engine: &Engine, list: Option<&str>| {
            engine
                .config()
                .fields_for_list(list)
                .into_iter()
                .map(|field| field.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(&engine, Some("Work/Website/Design")),
            vec![
                "Client".to_owned(),
                "Budget".to_owned(),
                "Stage".to_owned(),
                "Sprint".to_owned()
            ]
        );
        assert_eq!(
            names(&engine, Some("Work/Website/Marketing")),
            vec!["Client".to_owned(), "Budget".to_owned(), "Stage".to_owned()]
        );
        assert_eq!(
            names(&engine, Some("Work/General")),
            vec!["Client".to_owned(), "Budget".to_owned()]
        );
        assert_eq!(names(&engine, None), vec!["Client".to_owned()]);

        assert!(engine
            .execute(Command::AddField {
                field: FieldSpec {
                    name: "Missing".to_owned(),
                    kind: FieldKind::Text,
                    list: Some("Work/Missing".to_owned()),
                    ..Default::default()
                },
            })
            .is_err());
    }

    #[test]
    fn extended_fields_validate_labels_and_defaults() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddField {
                field: FieldSpec {
                    name: "Stage".to_owned(),
                    kind: FieldKind::Select,
                    options: vec!["Idea".to_owned(), "Build".to_owned()],
                    option_colors: std::collections::BTreeMap::from([(
                        "Build".to_owned(),
                        "#2ECC71".to_owned(),
                    )]),
                    description: "Where the work sits".to_owned(),
                    required: true,
                    default_value: Some(FieldValue::Text("Idea".to_owned())),
                    space: None,
                    folder: None,
                    list: None,
                },
            })
            .unwrap();
        let stage = engine.fields()[0].id.clone();
        assert_eq!(engine.fields()[0].option_colors["Build"], "#2ECC71");
        assert!(engine.fields()[0].required);

        let key = engine
            .execute(Command::CreateTask {
                title: "Extended".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().field(&stage),
            Some(&FieldValue::Text("Idea".to_owned()))
        );
        engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: stage.clone(),
                value: Some(FieldValue::Text("build".to_owned())),
            })
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().field(&stage),
            Some(&FieldValue::Text("Build".to_owned()))
        );
        assert!(engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: stage.clone(),
                value: Some(FieldValue::Text("Nope".to_owned())),
            })
            .is_err());

        engine
            .execute(Command::AddField {
                field: FieldSpec {
                    name: "Tags".to_owned(),
                    kind: FieldKind::Labels,
                    options: vec!["Alpha".to_owned(), "Beta".to_owned()],
                    default_value: Some(FieldValue::List(vec!["Beta".to_owned()])),
                    ..Default::default()
                },
            })
            .unwrap();
        let tags = engine.fields()[1].id.clone();
        engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: tags.clone(),
                value: Some(FieldValue::List(vec![
                    "Beta".to_owned(),
                    "Alpha".to_owned(),
                ])),
            })
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().field(&tags),
            Some(&FieldValue::List(vec![
                "Alpha".to_owned(),
                "Beta".to_owned()
            ]))
        );

        assert!(engine
            .execute(Command::AddField {
                field: FieldSpec {
                    name: "Done".to_owned(),
                    kind: FieldKind::Progress,
                    default_value: Some(FieldValue::Number(120.0)),
                    ..Default::default()
                },
            })
            .is_err());

        engine
            .execute(Command::AddField {
                field: FieldSpec {
                    name: "Budget".to_owned(),
                    kind: FieldKind::Currency,
                    default_value: Some(FieldValue::Number(12.5)),
                    ..Default::default()
                },
            })
            .unwrap();
        let budget = engine.fields()[2].id.clone();
        let budgeted = engine
            .execute(Command::CreateTask {
                title: "Budgeted".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(
            engine.task(&budgeted).unwrap().field(&budget),
            Some(&FieldValue::Number(12.5))
        );

        engine
            .execute(Command::AddField {
                field: FieldSpec {
                    name: "Email".to_owned(),
                    kind: FieldKind::Email,
                    ..Default::default()
                },
            })
            .unwrap();
        let email = engine.fields()[3].id.clone();
        assert!(engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: email.clone(),
                value: Some(FieldValue::Text("not-an-email".to_owned())),
            })
            .is_err());
        engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: email,
                value: Some(FieldValue::Text("you@example.com".to_owned())),
            })
            .unwrap();
    }

    #[test]
    fn goal_metadata_and_targets_round_trip() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = engine
            .execute(Command::CreateGoal {
                name: "Grow revenue".to_owned(),
            })
            .unwrap()
            .goal
            .unwrap();
        engine
            .execute(Command::UpdateGoal {
                id: id.clone(),
                patch: GoalPatch {
                    name: Some("Grow revenue to 100k".to_owned()),
                    description: Some("Quarterly revenue goal".to_owned()),
                    owner: Some(Some("You".to_owned())),
                    folder: Some(Some("Company".to_owned())),
                    parent: None,
                    start_date: Some(NaiveDate::from_ymd_opt(2026, 10, 1)),
                    due_date: Some(NaiveDate::from_ymd_opt(2026, 12, 31)),
                    archived: None,
                },
            })
            .unwrap();
        let mut first = GoalTarget::new("Revenue", 100_000.0);
        first.current = 25_000.0;
        let mut second = GoalTarget::new("Customers", 40.0);
        second.current = 10.0;
        engine
            .execute(Command::SetGoalTargets {
                goal: id.clone(),
                targets: vec![first, second],
            })
            .unwrap();
        engine
            .execute(Command::AddGoalUpdate {
                goal: id.clone(),
                text: "Quarterly kickoff is complete".to_owned(),
            })
            .unwrap();
        let goal = engine.goal(&id).unwrap();
        assert_eq!(goal.updates.len(), 1);
        assert_eq!(goal.updates[0].author, "You");
        assert!((goal.updates[0].progress - 0.25).abs() < 0.01);
        let update_id = goal.updates[0].id.clone();
        assert_eq!(goal.name, "Grow revenue to 100k");
        assert_eq!(goal.owner.as_deref(), Some("You"));
        assert_eq!(goal.folder.as_deref(), Some("Company"));
        assert_eq!(goal.start_date, NaiveDate::from_ymd_opt(2026, 10, 1));
        assert_eq!(goal.description, "Quarterly revenue goal");
        assert_eq!(goal.targets.len(), 2);
        assert!((goal.progress() - 0.25).abs() < 0.01);

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let goal = reopened.goal(&id).unwrap();
        assert_eq!(goal.targets.len(), 2);
        assert_eq!(goal.folder.as_deref(), Some("Company"));
        assert_eq!(goal.targets[0].current, 25_000.0);
        assert_eq!(goal.updates.len(), 1);
        assert_eq!(goal.updates[0].id, update_id);
        assert_eq!(goal.updates[0].text, "Quarterly kickoff is complete");
    }

    #[test]
    fn goal_sub_goals_roll_up_and_prevent_cycles() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let parent = engine
            .execute(Command::CreateGoal {
                name: "Company goals".to_owned(),
            })
            .unwrap()
            .goal
            .unwrap();
        let child = engine
            .execute(Command::CreateGoal {
                name: "Launch the product".to_owned(),
            })
            .unwrap()
            .goal
            .unwrap();
        engine
            .execute(Command::UpdateGoal {
                id: child.clone(),
                patch: GoalPatch {
                    parent: Some(Some(parent.clone())),
                    ..Default::default()
                },
            })
            .unwrap();
        let mut target = GoalTarget::new("Launch", 100.0);
        target.current = 50.0;
        engine
            .execute(Command::SetGoalTargets {
                goal: child.clone(),
                targets: vec![target],
            })
            .unwrap();

        let parent_goal = engine.goal(&parent).unwrap();
        assert!((engine.goal_progress(parent_goal) - 0.5).abs() < 0.01);
        assert!(engine
            .execute(Command::UpdateGoal {
                id: parent.clone(),
                patch: GoalPatch {
                    parent: Some(Some(child.clone())),
                    ..Default::default()
                },
            })
            .is_err());

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(
            reopened.goal(&child).unwrap().parent.as_deref(),
            Some(parent.as_str())
        );
        reopened
            .execute(Command::DeleteGoal { id: parent })
            .unwrap();
        assert!(reopened.goal(&child).unwrap().parent.is_none());
    }

    #[test]
    fn goal_task_targets_follow_task_completion() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let done = engine
            .execute(Command::CreateTask {
                title: "Ship the release".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let open = engine
            .execute(Command::CreateTask {
                title: "Draft the notes".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: done,
                patch: TaskPatch {
                    status: Some("done".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();

        let id = engine
            .execute(Command::CreateGoal {
                name: "Finish the launch".to_owned(),
            })
            .unwrap()
            .goal
            .unwrap();
        let mut target = GoalTarget::new("Launch tasks", 1.0);
        target.kind = GoalTargetKind::Tasks;
        engine
            .execute(Command::SetGoalTargets {
                goal: id.clone(),
                targets: vec![target],
            })
            .unwrap();
        let goal = engine.goal(&id).unwrap();
        assert_eq!(goal.targets[0].kind, GoalTargetKind::Tasks);
        assert!((engine.goal_progress(goal) - 0.5).abs() < 0.01);

        engine
            .execute(Command::UpdateTask {
                key: open,
                patch: TaskPatch {
                    status: Some("done".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let goal = engine.goal(&id).unwrap();
        assert!((engine.goal_progress(goal) - 1.0).abs() < 0.01);

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let goal = reopened.goal(&id).unwrap();
        assert_eq!(goal.targets[0].kind, GoalTargetKind::Tasks);
        assert!((reopened.goal_progress(goal) - 1.0).abs() < 0.01);
    }

    #[test]
    fn recurring_task_creates_next_occurrence() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Water the plants".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    due_date: Some(NaiveDate::from_ymd_opt(2026, 12, 5)),
                    recurrence: Some(Some(Recurrence::new(RecurrenceFrequency::Weekly))),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::ToggleStatus { key: key.clone() })
            .unwrap();

        assert_eq!(engine.tasks().len(), 2);
        let next = engine
            .tasks()
            .iter()
            .find(|task| task.key() != key)
            .unwrap();
        assert_eq!(next.title, "Water the plants");
        assert_eq!(next.due_date, NaiveDate::from_ymd_opt(2026, 12, 12));
        assert!(!next.is_done());
        assert_eq!(
            next.recurrence,
            Some(Recurrence::new(RecurrenceFrequency::Weekly))
        );
        let next_key = next.key();

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let next = reopened
            .tasks()
            .iter()
            .find(|task| task.key() == next_key)
            .unwrap();
        assert_eq!(next.due_date, NaiveDate::from_ymd_opt(2026, 12, 12));
        assert_eq!(
            next.recurrence,
            Some(Recurrence::new(RecurrenceFrequency::Weekly))
        );

        let monthly = Recurrence::new(RecurrenceFrequency::Monthly);
        assert_eq!(
            monthly.next_due(NaiveDate::from_ymd_opt(2026, 1, 31).unwrap()),
            NaiveDate::from_ymd_opt(2026, 2, 28).unwrap()
        );
    }

    #[test]
    fn absolute_reminders_round_trip_without_a_due_date() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Standup".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let at = chrono::DateTime::parse_from_rfc3339("2026-12-20T14:30:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    reminders: Some(vec![Reminder::absolute(at)]),
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(engine.task(&key).unwrap().due_date.is_none());
        assert!(engine.task(&key).unwrap().reminders[0]
            .fire_at(None)
            .is_some());

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.task(&key).unwrap().reminders[0].at, Some(at));
    }

    #[test]
    fn reminders_round_trip_and_reset_when_due_date_changes() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Call the bank".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let due = NaiveDate::from_ymd_opt(2026, 12, 5);
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    due_date: Some(due),
                    reminders: Some(vec![Reminder::new(1_440)]),
                    ..Default::default()
                },
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.reminders.len(), 1);
        assert!(!task.reminders[0].fired);
        let fire = task.reminders[0].fire_at(due).unwrap();
        assert_eq!(
            fire.date_naive(),
            NaiveDate::from_ymd_opt(2026, 12, 4).unwrap()
        );
        assert_eq!(fire.time().to_string(), "09:00:00");

        let mut reminders = task.reminders.clone();
        reminders[0].fired = true;
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    reminders: Some(reminders),
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(engine.task(&key).unwrap().reminders[0].fired);
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    due_date: Some(NaiveDate::from_ymd_opt(2026, 12, 8)),
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(!engine.task(&key).unwrap().reminders[0].fired);

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let task = reopened.task(&key).unwrap();
        assert_eq!(task.reminders.len(), 1);
        assert_eq!(task.reminders[0].minutes_before, 1_440);
        assert_eq!(task.due_date, NaiveDate::from_ymd_opt(2026, 12, 8));
    }

    #[test]
    fn task_milestone_round_trips() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Beta launch".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    milestone: Some(true),
                    start_date: Some(NaiveDate::from_ymd_opt(2026, 12, 10)),
                    due_date: Some(NaiveDate::from_ymd_opt(2026, 12, 10)),
                    ..Default::default()
                },
            })
            .unwrap();
        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let task = reopened.task(&key).unwrap();
        assert!(task.milestone);
        assert_eq!(task.due_date, NaiveDate::from_ymd_opt(2026, 12, 10));
    }

    #[test]
    fn task_private_round_trips() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Project notes".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        assert!(!engine.task(&key).unwrap().private);

        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    private: Some(true),
                    ..Default::default()
                },
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert!(task.private);
        assert!(task
            .activity
            .iter()
            .any(|entry| entry.message == "made this task private"));

        let path = dir.path().join("tasks").join(format!("{key}.md"));
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("private: true\n"));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.task(&key).unwrap().private);

        reopened
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    private: Some(false),
                    ..Default::default()
                },
            })
            .unwrap();
        let task = reopened.task(&key).unwrap();
        assert!(!task.private);
        assert!(task
            .activity
            .iter()
            .any(|entry| entry.message == "made this task public"));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(!reopened.task(&key).unwrap().private);
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("private: true"));
    }

    #[test]
    fn task_start_date_round_trips() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Plan the launch".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    start_date: Some(NaiveDate::from_ymd_opt(2026, 12, 1)),
                    due_date: Some(NaiveDate::from_ymd_opt(2026, 12, 15)),
                    ..Default::default()
                },
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.start_date, NaiveDate::from_ymd_opt(2026, 12, 1));
        assert_eq!(task.due_date, NaiveDate::from_ymd_opt(2026, 12, 15));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let task = reopened.task(&key).unwrap();
        assert_eq!(task.start_date, NaiveDate::from_ymd_opt(2026, 12, 1));
        assert_eq!(task.due_date, NaiveDate::from_ymd_opt(2026, 12, 15));
    }

    #[test]
    fn task_templates_save_and_apply() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Launch checklist".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let mut checklist = crate::model::Checklist::new("Launch steps");
        let mut item = crate::model::ChecklistItem::new("Write the announcement");
        item.done = true;
        checklist.items.push(item);
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    priority: Some(Priority::High),
                    tags: Some(vec!["launch".to_owned()]),
                    checklists: Some(vec![checklist]),
                    time_estimate: Some(Some(3_600)),
                    body: Some("Use the launch checklist.".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::SaveTaskAsTemplate {
                key: key.clone(),
                name: "Launch template".to_owned(),
            })
            .unwrap();
        let template = engine.config().task_templates[0].clone();
        assert_eq!(template.name, "Launch template");
        assert_eq!(template.tags, vec!["launch"]);

        let created = engine
            .execute(Command::CreateTaskFromTemplate {
                template: template.id.clone(),
                list: None,
                title: Some("Second launch".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let task = engine.task(&created).unwrap();
        assert_eq!(task.title, "Second launch");
        assert_eq!(task.priority, Priority::High);
        assert_eq!(task.tags, vec!["launch"]);
        assert_eq!(task.time_estimate, Some(3_600));
        assert_eq!(task.checklists.len(), 1);
        assert!(!task.checklists[0].items[0].done);

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.config().task_templates.len(), 1);
        assert_eq!(reopened.config().task_templates[0].name, "Launch template");
    }

    #[test]
    fn list_templates_capture_and_apply() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Delivery".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Delivery".to_owned(),
                folder: None,
                name: "Launch".to_owned(),
            })
            .unwrap();
        let root = engine
            .execute(Command::CreateTask {
                title: "Ship the release".to_owned(),
                list: Some("Delivery/Launch".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let due = engine.today() + chrono::Duration::days(3);
        engine
            .execute(Command::UpdateTask {
                key: root.clone(),
                patch: TaskPatch {
                    priority: Some(Priority::High),
                    due_date: Some(Some(due)),
                    tags: Some(vec!["release".to_owned()]),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::CreateSubtask {
                parent: root.clone(),
                title: "Write release notes".to_owned(),
            })
            .unwrap();

        engine
            .execute(Command::SaveListAsTemplate {
                list: "Delivery/Launch".to_owned(),
                name: "Launch plan".to_owned(),
                description: "Ship checklist".to_owned(),
                shift_dates: true,
            })
            .unwrap();
        let template = engine.config().list_templates[0].clone();
        assert_eq!(template.name, "Launch plan");
        assert_eq!(template.description, "Ship checklist");
        assert_eq!(template.task_count(), 2);
        assert_eq!(template.tasks[0].children.len(), 1);
        assert_eq!(template.tasks[0].due_offset_days, Some(3));

        engine
            .execute(Command::CreateListFromTemplate {
                template: template.id.clone(),
                space: "Delivery".to_owned(),
                folder: None,
                name: Some("Launch copy".to_owned()),
                shift_dates: true,
            })
            .unwrap();
        assert!(engine
            .lists()
            .iter()
            .any(|list| list == "Delivery/Launch copy"));
        let copied: Vec<_> = engine
            .tasks()
            .iter()
            .filter(|task| task.list.as_deref() == Some("Delivery/Launch copy"))
            .cloned()
            .collect();
        assert_eq!(copied.len(), 2);
        let copied_root = copied
            .iter()
            .find(|task| task.parent.is_none())
            .expect("copied root");
        let copied_child = copied
            .iter()
            .find(|task| task.parent.is_some())
            .expect("copied child");
        assert_eq!(copied_root.due_date, Some(due));
        assert_eq!(copied_root.priority, Priority::High);
        assert_eq!(
            copied_child.parent.as_deref(),
            Some(copied_root.key().as_str())
        );

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.config().list_templates.len(), 1);
        assert_eq!(reopened.config().list_templates[0].task_count(), 2);
        assert_eq!(
            reopened
                .tasks()
                .iter()
                .filter(|task| task.list.as_deref() == Some("Delivery/Launch copy"))
                .count(),
            2
        );
    }

    #[test]
    fn list_templates_toggle_delete_and_legacy_defaults() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Delivery".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Delivery".to_owned(),
                folder: None,
                name: "Launch".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateTask {
                title: "Ship".to_owned(),
                list: Some("Delivery/Launch".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::SaveListAsTemplate {
                list: "Delivery/Launch".to_owned(),
                name: "Plan".to_owned(),
                description: String::new(),
                shift_dates: false,
            })
            .unwrap();
        let id = engine.config().list_templates[0].id.clone();
        engine
            .execute(Command::DeleteListTemplate { id: id.clone() })
            .unwrap();
        assert!(engine.config().list_templates.is_empty());
        assert!(engine.execute(Command::DeleteListTemplate { id }).is_err());

        // Old configs without list templates still load with an empty list.
        let mut config = std::fs::read_to_string(dir.path().join("tasks/.maham.yaml")).unwrap();
        config = config
            .lines()
            .filter(|line| !line.starts_with("list_templates:"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(dir.path().join("tasks/.maham.yaml"), config).unwrap();
        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.config().list_templates.is_empty());
    }

    #[test]
    fn folder_templates_capture_and_apply() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Delivery".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Delivery".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Delivery".to_owned(),
                folder: Some("Website".to_owned()),
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Delivery".to_owned(),
                folder: Some("Website".to_owned()),
                name: "Build".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateTask {
                title: "Draft the redesign".to_owned(),
                list: Some("Delivery/Website/Design".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::CreateTask {
                title: "Ship the build".to_owned(),
                list: Some("Delivery/Website/Build".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::SaveFolderAsTemplate {
                folder: "Delivery/Website".to_owned(),
                name: "Website folder".to_owned(),
                description: "Two lists".to_owned(),
                shift_dates: true,
            })
            .unwrap();
        let template = engine.config().folder_templates[0].clone();
        assert_eq!(template.name, "Website folder");
        assert_eq!(template.lists.len(), 2);
        assert_eq!(template.task_count(), 2);

        engine
            .execute(Command::CreateSpace {
                name: "Archive".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolderFromTemplate {
                template: template.id.clone(),
                space: "Archive".to_owned(),
                name: Some("Website copy".to_owned()),
                shift_dates: true,
            })
            .unwrap();
        assert!(engine
            .folders()
            .iter()
            .any(|folder| folder == "Archive/Website copy"));
        assert!(engine
            .lists()
            .iter()
            .any(|list| list == "Archive/Website copy/Design"));
        assert!(engine
            .lists()
            .iter()
            .any(|list| list == "Archive/Website copy/Build"));
        assert_eq!(
            engine
                .tasks()
                .iter()
                .filter(|task| task
                    .list
                    .as_deref()
                    .is_some_and(|list| list.starts_with("Archive/Website copy/")))
                .count(),
            2
        );
    }

    #[test]
    fn folder_templates_delete_and_legacy_defaults() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Delivery".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Delivery".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SaveFolderAsTemplate {
                folder: "Delivery/Website".to_owned(),
                name: "Website".to_owned(),
                description: String::new(),
                shift_dates: false,
            })
            .unwrap();
        let id = engine.config().folder_templates[0].id.clone();
        engine
            .execute(Command::DeleteFolderTemplate { id: id.clone() })
            .unwrap();
        assert!(engine.config().folder_templates.is_empty());
        assert!(engine
            .execute(Command::DeleteFolderTemplate { id })
            .is_err());

        let mut config = std::fs::read_to_string(dir.path().join("tasks/.maham.yaml")).unwrap();
        config = config
            .lines()
            .filter(|line| !line.starts_with("folder_templates:"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(dir.path().join("tasks/.maham.yaml"), config).unwrap();
        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.config().folder_templates.is_empty());
    }

    #[test]
    fn space_templates_capture_and_apply() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Delivery".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Delivery".to_owned(),
                folder: None,
                name: "Launch".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Delivery".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Delivery".to_owned(),
                folder: Some("Website".to_owned()),
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateTask {
                title: "Ship the launch".to_owned(),
                list: Some("Delivery/Launch".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::CreateTask {
                title: "Draft the redesign".to_owned(),
                list: Some("Delivery/Website/Design".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::SaveSpaceAsTemplate {
                space: "Delivery".to_owned(),
                name: "Delivery blueprint".to_owned(),
                description: "Launch and site".to_owned(),
                shift_dates: true,
            })
            .unwrap();
        let template = engine.config().space_templates[0].clone();
        assert_eq!(template.name, "Delivery blueprint");
        assert_eq!(template.lists.len(), 1);
        assert_eq!(template.folders.len(), 1);
        assert_eq!(template.list_count(), 2);
        assert_eq!(template.task_count(), 2);
        assert!(!template.statuses.is_empty());

        engine
            .execute(Command::CreateSpaceFromTemplate {
                template: template.id.clone(),
                name: Some("Delivery".to_owned()),
                shift_dates: true,
            })
            .unwrap();
        assert!(engine.spaces().iter().any(|space| space == "Delivery copy"));
        assert!(engine
            .lists()
            .iter()
            .any(|list| list == "Delivery copy/Launch"));
        assert!(engine
            .lists()
            .iter()
            .any(|list| list == "Delivery copy/Website/Design"));
        assert_eq!(
            engine
                .tasks()
                .iter()
                .filter(|task| task
                    .list
                    .as_deref()
                    .is_some_and(|list| list.starts_with("Delivery copy/")))
                .count(),
            2
        );
        assert_eq!(
            engine.config().statuses_for_space("Delivery copy").len(),
            template.statuses.len()
        );

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.config().space_templates.len(), 1);
        assert!(reopened
            .spaces()
            .iter()
            .any(|space| space == "Delivery copy"));
    }

    #[test]
    fn space_templates_delete_and_legacy_defaults() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Delivery".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SaveSpaceAsTemplate {
                space: "Delivery".to_owned(),
                name: "Delivery".to_owned(),
                description: String::new(),
                shift_dates: false,
            })
            .unwrap();
        let id = engine.config().space_templates[0].id.clone();
        engine
            .execute(Command::DeleteSpaceTemplate { id: id.clone() })
            .unwrap();
        assert!(engine.config().space_templates.is_empty());
        assert!(engine.execute(Command::DeleteSpaceTemplate { id }).is_err());

        let mut config = std::fs::read_to_string(dir.path().join("tasks/.maham.yaml")).unwrap();
        config = config
            .lines()
            .filter(|line| !line.starts_with("space_templates:"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(dir.path().join("tasks/.maham.yaml"), config).unwrap();
        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.config().space_templates.is_empty());
    }

    #[test]
    fn related_tasks_persist_and_clean_up() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let a = engine
            .execute(Command::CreateTask {
                title: "Design".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let b = engine
            .execute(Command::CreateTask {
                title: "Build".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let c = engine
            .execute(Command::CreateTask {
                title: "Launch".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::SetRelated {
                key: a.clone(),
                related: vec![b.clone(), c.clone(), b.clone()],
            })
            .unwrap();
        assert_eq!(engine.task(&a).unwrap().related, vec![b.clone(), c.clone()]);
        assert!(engine
            .execute(Command::SetRelated {
                key: a.clone(),
                related: vec![a.clone()],
            })
            .is_err());

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(
            reopened.task(&a).unwrap().related,
            vec![b.clone(), c.clone()]
        );

        // Deleting a linked task removes the stale link from the survivor.
        reopened
            .execute(Command::DeleteTask { key: b.clone() })
            .unwrap();
        assert_eq!(reopened.task(&a).unwrap().related, vec![c.clone()]);

        let copy = reopened
            .execute(Command::DuplicateTask { key: a.clone() })
            .unwrap()
            .created
            .unwrap();
        assert!(reopened.task(&copy).unwrap().related.is_empty());
    }

    #[test]
    fn cover_position_clamps_and_clears() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Cover".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    cover_position: Some(Some(140.0)),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().cover_position, Some(100.0));
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    cover_position: Some(None),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().cover_position, None);
    }

    #[test]
    fn merge_tasks_combines_children_and_content() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let target = engine
            .execute(Command::CreateTask {
                title: "Target".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let source = engine
            .execute(Command::CreateTask {
                title: "Source".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: target.clone(),
                patch: TaskPatch {
                    tags: Some(vec!["target".to_owned()]),
                    body: Some("Target body".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: source.clone(),
                patch: TaskPatch {
                    tags: Some(vec!["source".to_owned()]),
                    body: Some("Source body".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::AddComment {
                key: source.clone(),
                body: "Merged comment".to_owned(),
            })
            .unwrap();
        let child = engine
            .execute(Command::CreateSubtask {
                parent: source.clone(),
                title: "Child".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();

        engine
            .execute(Command::MergeTasks {
                source: source.clone(),
                target: target.clone(),
                options: MergeOptions::default(),
            })
            .unwrap();
        let merged = engine.task(&target).unwrap();
        assert!(merged.tags.contains(&"target".to_owned()));
        assert!(merged.tags.contains(&"source".to_owned()));
        assert!(merged.body.contains("Target body"));
        assert!(merged.body.contains("Source body"));
        assert_eq!(merged.comments.len(), 1);
        assert!(engine.task(&source).is_none());
        assert_eq!(
            engine.task(&child).unwrap().parent.as_deref(),
            Some(target.as_str())
        );
        assert!(engine
            .trash_entries()
            .iter()
            .any(|entry| entry.key == source));

        // Options can keep the target body and skip comments.
        let other = engine
            .execute(Command::CreateTask {
                title: "Other".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: other.clone(),
                patch: TaskPatch {
                    body: Some("Keep me".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::MergeTasks {
                source: target.clone(),
                target: other.clone(),
                options: MergeOptions {
                    comments: false,
                    body: false,
                    ..Default::default()
                },
            })
            .unwrap();
        let kept = engine.task(&other).unwrap();
        assert_eq!(kept.body, "Keep me");
        assert!(kept.comments.is_empty());
    }

    #[test]
    fn checklist_templates_save_apply_and_delete() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Release".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let mut checklist = Checklist::new("Release steps");
        checklist.items.push(ChecklistItem::new("Draft notes"));
        checklist.items.push(ChecklistItem::new("Ship build"));
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    checklists: Some(vec![checklist.clone()]),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::SaveChecklistTemplate {
                key: key.clone(),
                checklist_id: checklist.id.clone(),
                name: None,
            })
            .unwrap();
        let template = engine.config().checklist_templates[0].clone();
        assert_eq!(template.name, "Release steps");
        assert_eq!(template.items, ["Draft notes", "Ship build"]);

        let other = engine
            .execute(Command::CreateTask {
                title: "Next release".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::AddChecklistFromTemplate {
                key: other.clone(),
                template: template.id.clone(),
            })
            .unwrap();
        let task = engine.task(&other).unwrap();
        assert_eq!(task.checklists.len(), 1);
        assert_eq!(task.checklists[0].items.len(), 2);
        assert!(!task.checklists[0].items[0].done);

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.config().checklist_templates.len(), 1);
        reopened
            .execute(Command::DeleteChecklistTemplate {
                id: template.id.clone(),
            })
            .unwrap();
        assert!(reopened.config().checklist_templates.is_empty());
    }

    #[test]
    fn person_kind_marks_ai_agents_and_persists() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddPerson {
                name: "Agent Smith".to_owned(),
                email: "agent@example.com".to_owned(),
                title: "Research agent".to_owned(),
                color: "#4A9EFF".to_owned(),
            })
            .unwrap();
        let id = engine
            .people()
            .iter()
            .find(|person| person.name == "Agent Smith")
            .expect("person added")
            .id
            .clone();
        assert!(!engine
            .people()
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .is_agent());
        engine
            .execute(Command::SetPersonKind {
                id: id.clone(),
                kind: "agent".to_owned(),
            })
            .unwrap();
        assert!(engine
            .people()
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .is_agent());

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened
            .people()
            .iter()
            .find(|person| person.id == id)
            .is_some_and(|person| person.is_agent()));
        reopened
            .execute(Command::SetPersonKind {
                id,
                kind: "person".to_owned(),
            })
            .unwrap();
    }

    #[test]
    fn attach_bytes_links_a_pasted_asset() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Paste".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::AttachBytes {
                key: key.clone(),
                name: "pasted.png".to_owned(),
                bytes: vec![1, 2, 3, 4],
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.attachments.len(), 1);
        assert_eq!(task.attachments[0].name, "pasted.png");
        assert_eq!(task.attachments[0].size, 4);
        assert_eq!(
            engine.read_asset(&task.attachments[0].path).unwrap(),
            vec![1, 2, 3, 4]
        );
        engine.execute(Command::UndoTaskEdit).unwrap();
        assert!(engine.task(&key).unwrap().attachments.is_empty());
        engine.execute(Command::RedoTaskEdit).unwrap();
        assert_eq!(engine.task(&key).unwrap().attachments.len(), 1);
    }

    #[test]
    fn export_attachments_copies_files_to_exports() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Files".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let source = dir.path().join("brief.txt");
        std::fs::write(&source, b"hello").unwrap();
        engine
            .execute(Command::AttachFile {
                key: key.clone(),
                path: source,
            })
            .unwrap();
        engine
            .execute(Command::ExportAttachments { key: key.clone() })
            .unwrap();
        let folder = dir
            .path()
            .join("exports")
            .join(key.replace(['/', '\\'], "-"));
        let exported = std::fs::read(folder.join("01-brief.txt")).unwrap();
        assert_eq!(exported, b"hello");
    }

    #[test]
    fn undo_and_redo_restore_task_snapshots() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "One".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        for title in ["Two", "Three"] {
            engine
                .execute(Command::UpdateTask {
                    key: key.clone(),
                    patch: TaskPatch {
                        title: Some(title.to_owned()),
                        ..Default::default()
                    },
                })
                .unwrap();
        }
        assert_eq!(engine.task(&key).unwrap().title, "Three");
        engine.execute(Command::UndoTaskEdit).unwrap();
        assert_eq!(engine.task(&key).unwrap().title, "Two");
        engine.execute(Command::RedoTaskEdit).unwrap();
        assert_eq!(engine.task(&key).unwrap().title, "Three");
        engine.execute(Command::UndoTaskEdit).unwrap();
        engine.execute(Command::UndoTaskEdit).unwrap();
        assert_eq!(engine.task(&key).unwrap().title, "One");
        assert!(engine.execute(Command::UndoTaskEdit).is_ok());
    }

    #[test]
    fn undo_last_delete_restores_newest_trashed_task() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let first = engine
            .execute(Command::CreateTask {
                title: "First".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let second = engine
            .execute(Command::CreateTask {
                title: "Second".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::DeleteTask { key: first.clone() })
            .unwrap();
        engine
            .execute(Command::DeleteTask {
                key: second.clone(),
            })
            .unwrap();
        engine.execute(Command::UndoLastDelete).unwrap();
        assert!(engine.task(&second).is_some());
        assert!(engine.task(&first).is_none());
        engine.execute(Command::UndoLastDelete).unwrap();
        assert!(engine.task(&first).is_some());
        assert!(engine.execute(Command::UndoLastDelete).is_ok());
    }

    #[test]
    fn undo_restores_checklist_edits() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Checklist".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::AddChecklist {
                key: key.clone(),
                name: "Plan".to_owned(),
            })
            .unwrap();
        let checklist_id = engine.task(&key).unwrap().checklists[0].id.clone();
        engine
            .execute(Command::RenameChecklist {
                key: key.clone(),
                checklist_id,
                name: "Renamed".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().checklists[0].name, "Renamed");
        engine.execute(Command::UndoTaskEdit).unwrap();
        assert_eq!(engine.task(&key).unwrap().checklists[0].name, "Plan");
        engine.execute(Command::RedoTaskEdit).unwrap();
        assert_eq!(engine.task(&key).unwrap().checklists[0].name, "Renamed");
    }

    #[test]
    fn undo_and_redo_move_tasks_between_lists() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "One".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "Two".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Move me".to_owned(),
                list: Some("S/One".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let moved = engine
            .execute(Command::MoveTaskToList {
                key: key.clone(),
                list: Some("S/Two".to_owned()),
            })
            .unwrap()
            .task
            .unwrap();
        assert_eq!(engine.task(&moved).unwrap().list.as_deref(), Some("S/Two"));
        engine.execute(Command::UndoTaskEdit).unwrap();
        assert_eq!(engine.task(&key).unwrap().list.as_deref(), Some("S/One"));
        engine.execute(Command::RedoTaskEdit).unwrap();
        assert_eq!(engine.task(&moved).unwrap().list.as_deref(), Some("S/Two"));
    }

    #[test]
    fn undo_and_redo_task_creation() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Created".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine.execute(Command::UndoLastCreate).unwrap();
        assert!(engine.task(&key).is_none());
        engine.execute(Command::RedoLastCreate).unwrap();
        assert!(engine.task(&key).is_some());
    }

    #[test]
    fn space_meta_persists_and_validates() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SetSpaceMeta {
                space: "Design".to_owned(),
                description: "Product design".to_owned(),
                color: "#4A9EFF".to_owned(),
                icon: "sparkles".to_owned(),
                id_prefix: None,
                default_view: Some("view-calendar".to_owned()),
                view_order: vec!["view-calendar".to_owned(), "view-list".to_owned()],
                required_views: vec!["view-calendar".to_owned()],
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        let meta = engine.config().space_meta.get("Design").unwrap().clone();
        assert_eq!(meta.description, "Product design");
        assert_eq!(meta.color, "#4A9EFF");
        assert_eq!(meta.icon, "sparkles");
        assert_eq!(meta.default_view.as_deref(), Some("view-calendar"));
        assert!(engine
            .execute(Command::DeleteView {
                id: "view-calendar".to_owned(),
            })
            .is_err());
        engine
            .execute(Command::SetSpacePrivate {
                space: "Design".to_owned(),
                private: true,
            })
            .unwrap();
        assert!(engine.config().space_meta.get("Design").unwrap().private);
        assert!(engine
            .execute(Command::SetSpaceMeta {
                space: "Design".to_owned(),
                description: String::new(),
                color: "blue".to_owned(),
                icon: String::new(),
                id_prefix: None,
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .is_err());

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(
            reopened
                .config()
                .space_meta
                .get("Design")
                .unwrap()
                .description,
            "Product design"
        );
        assert!(reopened.config().space_meta.get("Design").unwrap().private);
        reopened
            .execute(Command::SetSpaceMeta {
                space: "Design".to_owned(),
                description: String::new(),
                color: String::new(),
                icon: String::new(),
                id_prefix: None,
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        assert!(reopened.config().space_meta.get("Design").unwrap().private);
        reopened
            .execute(Command::SetSpacePrivate {
                space: "Design".to_owned(),
                private: false,
            })
            .unwrap();
        assert!(!reopened.config().space_meta.contains_key("Design"));
    }

    #[test]
    fn spaces_archive_and_restore_with_tasks() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Design".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Archive me".to_owned(),
                list: Some("Design/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();

        engine
            .execute(Command::ArchiveSpace {
                name: "Design".to_owned(),
            })
            .unwrap();
        assert!(!engine.spaces().iter().any(|space| space == "Design"));
        assert_eq!(engine.archived_spaces(), ["Design"]);
        assert!(engine.task(&key).is_none());
        assert!(dir.path().join("tasks/.maham-archive/Design/Work").is_dir());

        engine
            .execute(Command::RestoreSpace {
                name: "Design".to_owned(),
            })
            .unwrap();
        assert!(engine.spaces().iter().any(|space| space == "Design"));
        assert!(engine.archived_spaces().is_empty());
        assert_eq!(engine.task(&key).unwrap().title, "Archive me");
        assert!(!dir.path().join("tasks/.maham-archive/Design").exists());
    }

    #[test]
    fn list_meta_persists_and_follows_renames() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Design".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let start = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let due = chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        engine
            .execute(Command::SetListMeta {
                list: "Design/Work".to_owned(),
                meta: ListMeta {
                    description: "Client delivery".to_owned(),
                    color: "#4A9EFF".to_owned(),
                    icon: "sparkles".to_owned(),
                    start_date: Some(start),
                    due_date: Some(due),
                    assignee: Some("you".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let meta = engine.config().list_meta.get("Design/Work").unwrap();
        assert_eq!(meta.description, "Client delivery");
        assert_eq!(meta.start_date, Some(start));
        assert_eq!(meta.assignee.as_deref(), Some("you"));

        engine
            .execute(Command::RenameList {
                from: "Design/Work".to_owned(),
                to: "Studio".to_owned(),
            })
            .unwrap();
        assert!(engine.config().list_meta.contains_key("Design/Studio"));
        engine
            .execute(Command::RenameSpace {
                from: "Design".to_owned(),
                to: "Brand".to_owned(),
            })
            .unwrap();
        assert!(engine.config().list_meta.contains_key("Brand/Studio"));
        engine
            .execute(Command::SetListPrivate {
                list: "Brand/Studio".to_owned(),
                private: true,
            })
            .unwrap();
        assert!(
            engine
                .config()
                .list_meta
                .get("Brand/Studio")
                .unwrap()
                .private
        );
        engine
            .execute(Command::SetListMeta {
                list: "Brand/Studio".to_owned(),
                meta: ListMeta {
                    description: "Updated".to_owned(),
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(
            engine
                .config()
                .list_meta
                .get("Brand/Studio")
                .unwrap()
                .private
        );
        engine
            .execute(Command::SetListPrivate {
                list: "Brand/Studio".to_owned(),
                private: false,
            })
            .unwrap();
        assert!(
            !engine
                .config()
                .list_meta
                .get("Brand/Studio")
                .unwrap()
                .private
        );

        assert!(engine
            .execute(Command::SetListMeta {
                list: "Brand/Studio".to_owned(),
                meta: ListMeta {
                    color: "blue".to_owned(),
                    ..Default::default()
                },
            })
            .is_err());
        assert!(engine
            .execute(Command::SetListMeta {
                list: "Brand/Studio".to_owned(),
                meta: ListMeta {
                    start_date: Some(due),
                    due_date: Some(start),
                    ..Default::default()
                },
            })
            .is_err());

        engine
            .execute(Command::DeleteList {
                name: "Brand/Studio".to_owned(),
            })
            .unwrap();
        assert!(!engine.config().list_meta.contains_key("Brand/Studio"));
    }

    #[test]
    fn lists_archive_and_restore_with_tasks() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Design".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Design".to_owned(),
                folder: Some("Website".to_owned()),
                name: "Design".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Archive list task".to_owned(),
                list: Some("Design/Website/Design".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::SetListMeta {
                list: "Design/Website/Design".to_owned(),
                meta: ListMeta {
                    description: "Kept while archived".to_owned(),
                    ..Default::default()
                },
            })
            .unwrap();

        engine
            .execute(Command::ArchiveList {
                name: "Design/Website/Design".to_owned(),
            })
            .unwrap();
        assert!(!engine
            .lists()
            .iter()
            .any(|list| list == "Design/Website/Design"));
        assert_eq!(engine.archived_lists(), ["Design/Website/Design"]);
        assert!(engine.task(&key).is_none());
        assert!(dir
            .path()
            .join("tasks/.maham-list-archive/Design/Website/Design")
            .is_dir());

        engine
            .execute(Command::RestoreList {
                name: "Design/Website/Design".to_owned(),
            })
            .unwrap();
        assert!(engine
            .lists()
            .iter()
            .any(|list| list == "Design/Website/Design"));
        assert!(engine.archived_lists().is_empty());
        assert_eq!(engine.task(&key).unwrap().title, "Archive list task");
        assert_eq!(
            engine
                .config()
                .list_meta
                .get("Design/Website/Design")
                .unwrap()
                .description,
            "Kept while archived"
        );
        assert!(!dir.path().join("tasks/.maham-list-archive/Design").exists());
    }

    #[test]
    fn duplicate_list_copies_tasks_subtasks_and_meta() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Design".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let parent = engine
            .execute(Command::CreateTask {
                title: "Parent task".to_owned(),
                list: Some("Design/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let child = engine
            .execute(Command::CreateSubtask {
                parent: parent.clone(),
                title: "Child task".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::SetListMeta {
                list: "Design/Work".to_owned(),
                meta: ListMeta {
                    description: "Copied with the list".to_owned(),
                    ..Default::default()
                },
            })
            .unwrap();

        engine
            .execute(Command::DuplicateList {
                name: "Design/Work".to_owned(),
            })
            .unwrap();
        assert!(engine.lists().iter().any(|list| list == "Design/Work copy"));
        let copies: Vec<_> = engine
            .tasks()
            .iter()
            .filter(|task| task.list.as_deref() == Some("Design/Work copy"))
            .collect();
        assert_eq!(copies.len(), 2);
        let copied_parent = copies
            .iter()
            .find(|task| task.title == "Parent task")
            .unwrap();
        let copied_child = copies
            .iter()
            .find(|task| task.title == "Child task")
            .unwrap();
        assert_eq!(
            copied_child.parent.as_deref(),
            Some(copied_parent.key().as_str())
        );
        assert_eq!(
            engine
                .config()
                .list_meta
                .get("Design/Work copy")
                .unwrap()
                .description,
            "Copied with the list"
        );
        assert!(engine.task(&parent).is_some());
        assert!(engine.task(&child).is_some());

        engine
            .execute(Command::DuplicateList {
                name: "Design/Work".to_owned(),
            })
            .unwrap();
        assert!(engine
            .lists()
            .iter()
            .any(|list| list == "Design/Work copy 2"));
    }

    #[test]
    fn export_list_writes_only_its_tasks() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "One".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "Two".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateTask {
                title: "List one task".to_owned(),
                list: Some("S/One".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::CreateTask {
                title: "List two task".to_owned(),
                list: Some("S/Two".to_owned()),
            })
            .unwrap();
        let destination = crate::test_support::tempdir();
        engine
            .execute(Command::ExportList {
                list: "S/One".to_owned(),
                destination: destination.path().to_path_buf(),
                format: ExportFormat::Csv,
            })
            .unwrap();
        let export = std::fs::read_dir(destination.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.extension().and_then(|ext| ext.to_str()) == Some("csv"))
            .unwrap();
        let contents = std::fs::read_to_string(export).unwrap();
        assert!(contents.contains("List one task"));
        assert!(!contents.contains("List two task"));
    }

    #[test]
    fn parses_search_operators_against_the_workspace() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Design".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let (query, filters) = engine.parse_search_query("launch assignee:me list:\"design/work\"");
        assert_eq!(query, "launch");
        assert_eq!(filters.assignee.as_deref(), Some("you"));
        assert_eq!(filters.list.as_deref(), Some("Design/Work"));
    }

    #[test]
    fn search_includes_people_and_skips_them_for_task_filters() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddPerson {
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.com".to_owned(),
                title: "Engineer".to_owned(),
                color: "#7B68EE".to_owned(),
            })
            .unwrap();
        let results = engine.search("ada", 20);
        assert!(results.hits.iter().any(
            |hit| hit.kind == crate::search::SearchKind::Person && hit.title == "Ada Lovelace"
        ));
        let filtered = engine.search_filtered(
            "ada",
            &crate::search::SearchFilters {
                assignee: Some("you".to_owned()),
                ..Default::default()
            },
            20,
        );
        assert!(!filtered
            .hits
            .iter()
            .any(|hit| hit.kind == crate::search::SearchKind::Person));
    }

    #[test]
    fn search_includes_saved_views() {
        let (engine, _dir) = engine_with_temp_workspace();
        let results = engine.search("Calendar", 20);
        assert!(results
            .hits
            .iter()
            .any(|hit| { hit.kind == crate::search::SearchKind::View && hit.title == "Calendar" }));
    }

    #[test]
    fn search_includes_the_dashboard_page() {
        let (engine, _dir) = engine_with_temp_workspace();
        let results = engine.search("Dashboard", 20);
        assert!(results
            .hits
            .iter()
            .any(|hit| hit.kind == crate::search::SearchKind::Dashboard));
    }

    #[test]
    fn list_status_catalogues_are_scoped_and_follow_renames() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        for name in ["One", "Two"] {
            engine
                .execute(Command::CreateList {
                    space: "S".to_owned(),
                    folder: None,
                    name: name.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::AddListStatus {
                list: "S/One".to_owned(),
                name: "Review".to_owned(),
                color: "#4A9EFF".to_owned(),
                kind: Status::InProgress,
            })
            .unwrap();
        assert!(engine
            .config()
            .statuses_for_list(Some("S/One"))
            .iter()
            .any(|status| status.id == "review"));
        assert!(!engine
            .config()
            .statuses_for_list(Some("S/Two"))
            .iter()
            .any(|status| status.id == "review"));

        let key = engine
            .execute(Command::CreateTask {
                title: "Review task".to_owned(),
                list: Some("S/Two".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::AddListStatus {
                list: "S/Two".to_owned(),
                name: "Review".to_owned(),
                color: "#4A9EFF".to_owned(),
                kind: Status::InProgress,
            })
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some("review".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::DeleteListStatus {
                list: "S/Two".to_owned(),
                id: "review".to_owned(),
            })
            .unwrap();
        assert_ne!(engine.task(&key).unwrap().status, "review");

        engine
            .execute(Command::RenameList {
                from: "S/One".to_owned(),
                to: "Three".to_owned(),
            })
            .unwrap();
        assert!(engine.config().list_statuses.contains_key("S/Three"));
        engine
            .execute(Command::ResetListStatuses {
                list: "S/Three".to_owned(),
            })
            .unwrap();
        assert!(!engine.config().list_statuses.contains_key("S/Three"));
        assert!(!engine
            .config()
            .statuses_for_list(Some("S/Three"))
            .iter()
            .any(|status| status.id == "review"));
    }

    #[test]
    fn space_and_folder_field_order_and_visibility_inherit() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "S".to_owned(),
                name: "F".to_owned(),
            })
            .unwrap();
        for (folder, name) in [(Some("F"), "One"), (None, "General")] {
            engine
                .execute(Command::CreateList {
                    space: "S".to_owned(),
                    folder: folder.map(str::to_owned),
                    name: name.to_owned(),
                })
                .unwrap();
        }
        for name in ["Client", "Region"] {
            engine
                .execute(Command::AddField {
                    field: FieldSpec {
                        name: name.to_owned(),
                        kind: FieldKind::Text,
                        options: Vec::new(),
                        option_colors: Default::default(),
                        description: String::new(),
                        required: false,
                        default_value: None,
                        space: None,
                        folder: None,
                        list: None,
                    },
                })
                .unwrap();
        }
        let client = engine.fields()[0].id.clone();
        let region = engine.fields()[1].id.clone();
        engine
            .execute(Command::SetSpaceMeta {
                space: "S".to_owned(),
                description: String::new(),
                color: String::new(),
                icon: String::new(),
                id_prefix: None,
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: vec![region.clone(), client.clone()],
                hidden_fields: vec![client.clone()],
            })
            .unwrap();
        engine
            .execute(Command::SetFolderMeta {
                folder: "S/F".to_owned(),
                description: String::new(),
                color: String::new(),
                icon: String::new(),
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: vec![client.clone()],
                hidden_fields: vec![region.clone()],
            })
            .unwrap();
        let config = engine.config();
        assert_eq!(
            config.field_order_for_location(Some("S"), Some("F"), Some("S/F/One")),
            vec![client.as_str()]
        );
        assert_eq!(
            config.field_order_for_location(Some("S"), None, Some("S/General")),
            vec![region.as_str(), client.as_str()]
        );
        assert_eq!(
            config.hidden_fields_for_location(Some("S"), Some("F"), Some("S/F/One")),
            vec![region.as_str(), client.as_str()]
        );
        assert_eq!(
            config.hidden_fields_for_location(Some("S"), None, Some("S/General")),
            vec![client.as_str()]
        );
    }

    #[test]
    fn space_and_folder_required_fields_warn_together() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "S".to_owned(),
                name: "F".to_owned(),
            })
            .unwrap();
        for (folder, name) in [(Some("F"), "One"), (None, "General")] {
            engine
                .execute(Command::CreateList {
                    space: "S".to_owned(),
                    folder: folder.map(str::to_owned),
                    name: name.to_owned(),
                })
                .unwrap();
        }
        for name in ["Client", "Budget"] {
            engine
                .execute(Command::AddField {
                    field: FieldSpec {
                        name: name.to_owned(),
                        kind: FieldKind::Text,
                        options: Vec::new(),
                        option_colors: Default::default(),
                        description: String::new(),
                        required: false,
                        default_value: None,
                        space: None,
                        folder: None,
                        list: None,
                    },
                })
                .unwrap();
        }
        let client = engine.fields()[0].id.clone();
        let budget = engine.fields()[1].id.clone();
        engine
            .execute(Command::SetSpaceMeta {
                space: "S".to_owned(),
                description: String::new(),
                color: String::new(),
                icon: String::new(),
                id_prefix: None,
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: vec![client.clone()],
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        engine
            .execute(Command::SetFolderMeta {
                folder: "S/F".to_owned(),
                description: String::new(),
                color: String::new(),
                icon: String::new(),
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: vec![budget.clone()],
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        let folder_task = engine
            .execute(Command::CreateTask {
                title: "Folder task".to_owned(),
                list: Some("S/F/One".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(engine.completion_warnings(&folder_task).missing_fields, 2);
        engine
            .execute(Command::SetTaskField {
                key: folder_task.clone(),
                field: client,
                value: Some(FieldValue::Text("Acme".to_owned())),
            })
            .unwrap();
        assert_eq!(engine.completion_warnings(&folder_task).missing_fields, 1);
        let space_task = engine
            .execute(Command::CreateTask {
                title: "Space task".to_owned(),
                list: Some("S/General".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(engine.completion_warnings(&space_task).missing_fields, 1);
    }

    #[test]
    fn required_list_fields_warn_until_filled() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "Clients".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::AddField {
                field: FieldSpec {
                    name: "Client".to_owned(),
                    kind: FieldKind::Text,
                    options: Vec::new(),
                    option_colors: Default::default(),
                    description: String::new(),
                    required: false,
                    default_value: None,
                    space: None,
                    folder: None,
                    list: None,
                },
            })
            .unwrap();
        let field = engine.fields()[0].id.clone();
        engine
            .execute(Command::SetListMeta {
                list: "S/Clients".to_owned(),
                meta: ListMeta {
                    required_fields: vec![field.clone(), "missing".to_owned()],
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(
            engine
                .config()
                .list_meta
                .get("S/Clients")
                .unwrap()
                .required_fields,
            vec![field.clone()]
        );
        let key = engine
            .execute(Command::CreateTask {
                title: "Client kickoff".to_owned(),
                list: Some("S/Clients".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(engine.completion_warnings(&key).missing_fields, 1);
        engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: field.clone(),
                value: Some(FieldValue::Text("Acme".to_owned())),
            })
            .unwrap();
        assert_eq!(engine.completion_warnings(&key).missing_fields, 0);
        engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field,
                value: Some(FieldValue::Text("  ".to_owned())),
            })
            .unwrap();
        assert_eq!(engine.completion_warnings(&key).missing_fields, 1);
    }

    #[test]
    fn list_field_order_filters_unknown_fields() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "Clients".to_owned(),
            })
            .unwrap();
        for name in ["Client", "Region"] {
            engine
                .execute(Command::AddField {
                    field: FieldSpec {
                        name: name.to_owned(),
                        kind: FieldKind::Text,
                        options: Vec::new(),
                        option_colors: Default::default(),
                        description: String::new(),
                        required: false,
                        default_value: None,
                        space: None,
                        folder: None,
                        list: None,
                    },
                })
                .unwrap();
        }
        let client = engine.fields()[0].id.clone();
        let region = engine.fields()[1].id.clone();
        engine
            .execute(Command::SetListMeta {
                list: "S/Clients".to_owned(),
                meta: ListMeta {
                    field_order: vec![region.clone(), client.clone(), "missing".to_owned()],
                    hidden_fields: vec![client.clone(), "missing".to_owned()],
                    ..Default::default()
                },
            })
            .unwrap();
        let meta = engine.config().list_meta.get("S/Clients").unwrap();
        assert_eq!(meta.field_order, vec![region, client.clone()]);
        assert_eq!(meta.hidden_fields, vec![client]);
    }

    #[test]
    fn space_and_folder_default_task_types_inherit() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "S".to_owned(),
                name: "F".to_owned(),
            })
            .unwrap();
        for (folder, name) in [(None, "General"), (Some("F"), "One"), (Some("F"), "Two")] {
            engine
                .execute(Command::CreateList {
                    space: "S".to_owned(),
                    folder: folder.map(str::to_owned),
                    name: name.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::SetSpaceMeta {
                space: "S".to_owned(),
                description: String::new(),
                color: String::new(),
                icon: String::new(),
                id_prefix: None,
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: Some("bug".to_owned()),
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        engine
            .execute(Command::SetFolderMeta {
                folder: "S/F".to_owned(),
                description: String::new(),
                color: String::new(),
                icon: String::new(),
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: Some("feature".to_owned()),
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        engine
            .execute(Command::SetListMeta {
                list: "S/F/One".to_owned(),
                meta: ListMeta {
                    default_task_type: Some("idea".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        for (title, list, expected) in [
            ("Space task", "S/General", "bug"),
            ("Folder task", "S/F/Two", "feature"),
            ("List task", "S/F/One", "idea"),
        ] {
            let key = engine
                .execute(Command::CreateTask {
                    title: title.to_owned(),
                    list: Some(list.to_owned()),
                })
                .unwrap()
                .created
                .unwrap();
            assert_eq!(engine.task(&key).unwrap().task_type, expected);
        }
        engine
            .execute(Command::SetSpaceMeta {
                space: "S".to_owned(),
                description: String::new(),
                color: String::new(),
                icon: String::new(),
                id_prefix: None,
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: Some("missing".to_owned()),
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        assert!(engine
            .config()
            .space_meta
            .get("S")
            .is_none_or(|meta| meta.default_task_type.is_none()));
    }

    #[test]
    fn list_default_task_type_applies_to_new_tasks() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "Bugs".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SetListMeta {
                list: "S/Bugs".to_owned(),
                meta: ListMeta {
                    default_task_type: Some("bug".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Crash on launch".to_owned(),
                list: Some("S/Bugs".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().task_type, "bug");

        engine
            .execute(Command::SetListMeta {
                list: "S/Bugs".to_owned(),
                meta: ListMeta {
                    default_task_type: Some("missing".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(engine
            .config()
            .list_meta
            .get("S/Bugs")
            .is_none_or(|meta| meta.default_task_type.is_none()));
    }

    #[test]
    fn list_default_view_filters_unknown_views() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "Planning".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SetListMeta {
                list: "S/Planning".to_owned(),
                meta: ListMeta {
                    default_view: Some("view-calendar".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(
            engine
                .config()
                .list_meta
                .get("S/Planning")
                .unwrap()
                .default_view
                .as_deref(),
            Some("view-calendar")
        );
        engine
            .execute(Command::SetListMeta {
                list: "S/Planning".to_owned(),
                meta: ListMeta {
                    default_view: Some("missing".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(engine
            .config()
            .list_meta
            .get("S/Planning")
            .is_none_or(|meta| meta.default_view.is_none()));
    }

    #[test]
    fn moving_a_list_remaps_task_statuses() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        for name in ["From", "To"] {
            engine
                .execute(Command::CreateSpace {
                    name: name.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::CreateList {
                space: "From".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::AddStatus {
                space: Some("From".to_owned()),
                name: "Review".to_owned(),
                color: "#4A9EFF".to_owned(),
                kind: Status::InProgress,
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Review task".to_owned(),
                list: Some("From/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some("review".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().status, "review");

        engine
            .execute(Command::MoveList {
                from: "From/Work".to_owned(),
                space: "To".to_owned(),
                folder: None,
            })
            .unwrap();
        let moved = engine
            .tasks()
            .iter()
            .find(|task| task.title == "Review task")
            .cloned()
            .expect("moved task");
        assert_eq!(moved.list.as_deref(), Some("To/Work"));
        assert_ne!(moved.status, "review");
        assert!(engine
            .config()
            .statuses_for_list(Some("To/Work"))
            .iter()
            .any(|status| status.id == moved.status));
    }

    #[test]
    fn required_views_block_deletion_and_clean_up() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "Plan".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SetListMeta {
                list: "S/Plan".to_owned(),
                meta: ListMeta {
                    view_order: vec!["view-calendar".to_owned(), "view-list".to_owned()],
                    required_views: vec!["view-calendar".to_owned()],
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(engine
            .execute(Command::DeleteView {
                id: "view-calendar".to_owned(),
            })
            .is_err());
        engine
            .execute(Command::SetListMeta {
                list: "S/Plan".to_owned(),
                meta: ListMeta {
                    view_order: vec!["view-calendar".to_owned(), "view-list".to_owned()],
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::DeleteView {
                id: "view-calendar".to_owned(),
            })
            .unwrap();
        let meta = engine.config().list_meta.get("S/Plan").unwrap();
        assert!(!meta.view_order.iter().any(|view| view == "view-calendar"));
        assert!(meta.required_views.is_empty());
    }

    #[test]
    fn list_id_prefix_applies_to_new_tasks() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "Dev".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SetListMeta {
                list: "S/Dev".to_owned(),
                meta: ListMeta {
                    id_prefix: Some("dev".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(
            engine
                .config()
                .list_meta
                .get("S/Dev")
                .unwrap()
                .id_prefix
                .as_deref(),
            Some("DEV")
        );
        let key = engine
            .execute(Command::CreateTask {
                title: "Fix build".to_owned(),
                list: Some("S/Dev".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert!(task.id.starts_with("DEV-"));
        let child = engine
            .execute(Command::CreateSubtask {
                parent: key,
                title: "Check logs".to_owned(),
            })
            .unwrap()
            .created
            .unwrap();
        assert!(engine.task(&child).unwrap().id.starts_with("DEV-"));
        assert!(engine
            .execute(Command::SetListMeta {
                list: "S/Dev".to_owned(),
                meta: ListMeta {
                    id_prefix: Some("DEV/1".to_owned()),
                    ..Default::default()
                },
            })
            .is_err());
    }

    #[test]
    fn space_id_prefix_is_a_fallback_for_lists() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Ops".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SetSpaceMeta {
                space: "Ops".to_owned(),
                description: String::new(),
                color: String::new(),
                icon: String::new(),
                id_prefix: Some("ops".to_owned()),
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        assert_eq!(
            engine
                .config()
                .space_meta
                .get("Ops")
                .unwrap()
                .id_prefix
                .as_deref(),
            Some("OPS")
        );
        engine
            .execute(Command::CreateList {
                space: "Ops".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let first = engine
            .execute(Command::CreateTask {
                title: "Inherit prefix".to_owned(),
                list: Some("Ops/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert!(engine.task(&first).unwrap().id.starts_with("OPS-"));
        engine
            .execute(Command::SetListMeta {
                list: "Ops/Work".to_owned(),
                meta: ListMeta {
                    id_prefix: Some("dev".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let second = engine
            .execute(Command::CreateTask {
                title: "Override prefix".to_owned(),
                list: Some("Ops/Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert!(engine.task(&second).unwrap().id.starts_with("DEV-"));
    }

    #[test]
    fn folder_meta_persists_and_follows_renames() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "S".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SetFolderMeta {
                folder: "S/Website".to_owned(),
                description: "Public site".to_owned(),
                color: "#4A9EFF".to_owned(),
                icon: "sparkles".to_owned(),
                default_view: Some("view-calendar".to_owned()),
                view_order: vec!["view-calendar".to_owned(), "view-list".to_owned()],
                required_views: vec!["view-calendar".to_owned()],
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        assert_eq!(
            engine
                .config()
                .folder_meta
                .get("S/Website")
                .unwrap()
                .default_view
                .as_deref(),
            Some("view-calendar")
        );
        assert!(engine
            .execute(Command::DeleteView {
                id: "view-calendar".to_owned(),
            })
            .is_err());
        engine
            .execute(Command::SetFolderPrivate {
                folder: "S/Website".to_owned(),
                private: true,
            })
            .unwrap();
        let meta = engine.config().folder_meta.get("S/Website").unwrap();
        assert_eq!(meta.description, "Public site");
        assert!(meta.private);
        assert!(engine
            .execute(Command::SetFolderMeta {
                folder: "S/Website".to_owned(),
                description: String::new(),
                color: "blue".to_owned(),
                icon: String::new(),
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .is_err());
        engine
            .execute(Command::SetFolderMeta {
                folder: "S/Website".to_owned(),
                description: "Public site".to_owned(),
                color: "#4A9EFF".to_owned(),
                icon: "sparkles".to_owned(),
                default_view: None,
                view_order: vec!["view-list".to_owned()],
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        engine
            .execute(Command::DeleteView {
                id: "view-calendar".to_owned(),
            })
            .unwrap();
        let meta = engine.config().folder_meta.get("S/Website").unwrap();
        assert!(meta.default_view.is_none());
        assert!(!meta.view_order.iter().any(|view| view == "view-calendar"));
        assert!(meta.private);

        engine
            .execute(Command::RenameFolder {
                from: "S/Website".to_owned(),
                to: "Site".to_owned(),
            })
            .unwrap();
        assert!(!engine.config().folder_meta.contains_key("S/Website"));
        assert!(engine.config().folder_meta.get("S/Site").unwrap().private);

        engine
            .execute(Command::DeleteFolder {
                name: "S/Site".to_owned(),
            })
            .unwrap();
        assert!(!engine.config().folder_meta.contains_key("S/Site"));
    }

    #[test]
    fn subfolders_group_lists_on_disk_and_in_the_engine() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Work".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateSubfolder {
                folder: "Work/Website".to_owned(),
                name: "Design Team".to_owned(),
            })
            .unwrap();
        assert!(engine
            .folders()
            .contains(&"Work/Website/Design Team".to_owned()));
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: Some("Website/Design Team".to_owned()),
                name: "Sprint".to_owned(),
            })
            .unwrap();
        assert!(engine
            .lists()
            .contains(&"Work/Website/Design Team/Sprint".to_owned()));
        assert!(dir
            .path()
            .join("tasks")
            .join("Work")
            .join("Website")
            .join("Design Team")
            .join("Sprint")
            .is_dir());
        let key = engine
            .execute(Command::CreateTask {
                title: "Nested task".to_owned(),
                list: Some("Work/Website/Design Team/Sprint".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().list.as_deref(),
            Some("Work/Website/Design Team/Sprint")
        );
        engine
            .execute(Command::SetListFilter {
                list: ListFilter::Folder {
                    space: "Work".to_owned(),
                    folder: "Website/Design Team".to_owned(),
                },
            })
            .unwrap();
        assert!(engine.visible_tasks().iter().any(|task| task.key() == key));
        let id = engine.task(&key).unwrap().id.clone();

        engine
            .execute(Command::RenameFolder {
                from: "Work/Website/Design Team".to_owned(),
                to: "Studio".to_owned(),
            })
            .unwrap();
        assert!(engine
            .lists()
            .contains(&"Work/Website/Studio/Sprint".to_owned()));
        assert_eq!(
            engine
                .tasks()
                .iter()
                .find(|task| task.id == id)
                .unwrap()
                .list
                .as_deref(),
            Some("Work/Website/Studio/Sprint")
        );

        engine
            .execute(Command::MoveList {
                from: "Work/Website/Studio/Sprint".to_owned(),
                space: "Work".to_owned(),
                folder: Some("Website".to_owned()),
            })
            .unwrap();
        assert!(engine.lists().contains(&"Work/Website/Sprint".to_owned()));
        assert!(!engine
            .lists()
            .contains(&"Work/Website/Studio/Sprint".to_owned()));

        engine
            .execute(Command::ArchiveFolder {
                folder: "Work/Website/Studio".to_owned(),
            })
            .unwrap();
        assert!(!engine.folders().contains(&"Work/Website/Studio".to_owned()));
        assert!(engine
            .archived_folders()
            .contains(&"Work/Website/Studio".to_owned()));
        engine
            .execute(Command::RestoreFolder {
                folder: "Work/Website/Studio".to_owned(),
            })
            .unwrap();
        assert!(engine.folders().contains(&"Work/Website/Studio".to_owned()));

        engine
            .execute(Command::DeleteFolder {
                name: "Work/Website/Studio".to_owned(),
            })
            .unwrap();
        assert!(!engine.folders().contains(&"Work/Website/Studio".to_owned()));
    }

    #[test]
    fn subfolders_move_between_top_level_folders() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        for name in ["One", "Two"] {
            engine
                .execute(Command::CreateFolder {
                    space: "Work".to_owned(),
                    name: name.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::CreateSubfolder {
                folder: "Work/One".to_owned(),
                name: "Studio".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: Some("One/Studio".to_owned()),
                name: "Sketches".to_owned(),
            })
            .unwrap();
        let _key = engine
            .execute(Command::CreateTask {
                title: "Moved sketch".to_owned(),
                list: Some("Work/One/Studio/Sketches".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::DuplicateFolder {
                folder: "Work/One/Studio".to_owned(),
            })
            .unwrap();
        assert!(engine
            .folders()
            .contains(&"Work/One/Studio copy".to_owned()));
        assert!(engine
            .lists()
            .contains(&"Work/One/Studio copy/Sketches".to_owned()));
        engine
            .execute(Command::MoveSubfolder {
                from: "Work/One/Studio".to_owned(),
                folder: "Work/Two".to_owned(),
            })
            .unwrap();
        assert!(engine.folders().contains(&"Work/Two/Studio".to_owned()));
        assert!(engine
            .lists()
            .contains(&"Work/Two/Studio/Sketches".to_owned()));
        assert_eq!(
            engine
                .tasks()
                .iter()
                .find(|task| {
                    task.title == "Moved sketch"
                        && task.list.as_deref() == Some("Work/Two/Studio/Sketches")
                })
                .unwrap()
                .list
                .as_deref(),
            Some("Work/Two/Studio/Sketches")
        );
        assert!(dir.path().join("tasks/Work/Two/Studio/Sketches").is_dir());
        assert!(!dir.path().join("tasks/Work/One/Studio").exists());
    }

    #[test]
    fn folder_templates_capture_subfolder_lists() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Work".to_owned(),
                name: "One".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateSubfolder {
                folder: "Work/One".to_owned(),
                name: "Studio".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: Some("One/Studio".to_owned()),
                name: "Sketches".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SaveFolderAsTemplate {
                folder: "Work/One".to_owned(),
                name: "One snapshot".to_owned(),
                description: String::new(),
                shift_dates: false,
            })
            .unwrap();
        let template = engine.config().folder_templates.last().unwrap().id.clone();
        engine
            .execute(Command::CreateFolderFromTemplate {
                template,
                space: "Work".to_owned(),
                name: Some("Copy".to_owned()),
                shift_dates: false,
            })
            .unwrap();
        assert!(engine.folders().contains(&"Work/Copy".to_owned()));
        assert!(engine.folders().contains(&"Work/Copy/Studio".to_owned()));
        assert!(engine
            .lists()
            .contains(&"Work/Copy/Studio/Sketches".to_owned()));
    }

    #[test]
    fn moves_a_folder_between_spaces() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Alpha".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateSpace {
                name: "Beta".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Alpha".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Alpha".to_owned(),
                folder: Some("Website".to_owned()),
                name: "Site".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Move with folder".to_owned(),
                list: Some("Alpha/Website/Site".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let id = engine.task(&key).unwrap().id.clone();
        engine
            .execute(Command::SetFolderMeta {
                folder: "Alpha/Website".to_owned(),
                description: "Public site".to_owned(),
                color: String::new(),
                icon: String::new(),
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();

        engine
            .execute(Command::MoveFolder {
                from: "Alpha/Website".to_owned(),
                space: "Beta".to_owned(),
            })
            .unwrap();

        assert!(engine.folders().contains(&"Beta/Website".to_owned()));
        assert!(!engine.folders().contains(&"Alpha/Website".to_owned()));
        assert!(engine.lists().contains(&"Beta/Website/Site".to_owned()));
        assert!(!engine.lists().contains(&"Alpha/Website/Site".to_owned()));
        assert!(engine.config().folder_meta.contains_key("Beta/Website"));
        assert!(!engine.config().folder_meta.contains_key("Alpha/Website"));
        let moved = engine
            .tasks()
            .iter()
            .find(|task| task.id == id)
            .expect("moved task");
        assert_eq!(moved.list.as_deref(), Some("Beta/Website/Site"));
        assert_eq!(moved.key(), format!("Beta/Website/Site/{id}"));
        assert!(dir
            .path()
            .join("tasks")
            .join("Beta")
            .join("Website")
            .join("Site")
            .is_dir());
        assert!(!dir
            .path()
            .join("tasks")
            .join("Alpha")
            .join("Website")
            .exists());

        engine
            .execute(Command::CreateFolder {
                space: "Alpha".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        assert!(engine
            .execute(Command::MoveFolder {
                from: "Alpha/Website".to_owned(),
                space: "Beta".to_owned(),
            })
            .is_err());
    }

    #[test]
    fn folders_archive_and_restore_with_lists_and_tasks() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Work".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: Some("Website".to_owned()),
                name: "Design".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Inside folder".to_owned(),
                list: Some("Work/Website/Design".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::ArchiveFolder {
                folder: "Work/Website".to_owned(),
            })
            .unwrap();
        assert!(!engine
            .folders()
            .iter()
            .any(|folder| folder == "Work/Website"));
        assert_eq!(engine.archived_folders(), ["Work/Website"]);
        assert!(engine.task(&key).is_none());
        assert!(dir
            .path()
            .join("tasks/.maham-folder-archive/Work/Website/Design")
            .is_dir());

        engine
            .execute(Command::RestoreFolder {
                folder: "Work/Website".to_owned(),
            })
            .unwrap();
        assert!(engine
            .folders()
            .iter()
            .any(|folder| folder == "Work/Website"));
        assert!(engine.archived_folders().is_empty());
        assert_eq!(engine.task(&key).unwrap().title, "Inside folder");
    }

    #[test]
    fn duplicate_folder_copies_lists_metadata_and_tasks() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "S".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        for name in ["Design", "Marketing"] {
            engine
                .execute(Command::CreateList {
                    space: "S".to_owned(),
                    folder: Some("Website".to_owned()),
                    name: name.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::SetFolderMeta {
                folder: "S/Website".to_owned(),
                description: "Site work".to_owned(),
                color: String::new(),
                icon: String::new(),
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        engine
            .execute(Command::SetListMeta {
                list: "S/Website/Design".to_owned(),
                meta: ListMeta {
                    description: "Design work".to_owned(),
                    ..Default::default()
                },
            })
            .unwrap();
        let parent = engine
            .execute(Command::CreateTask {
                title: "Homepage".to_owned(),
                list: Some("S/Website/Design".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::CreateSubtask {
                parent,
                title: "Hero".to_owned(),
            })
            .unwrap();

        engine
            .execute(Command::DuplicateFolder {
                folder: "S/Website".to_owned(),
            })
            .unwrap();
        assert!(engine
            .folders()
            .iter()
            .any(|folder| folder == "S/Website copy"));
        assert_eq!(
            engine
                .config()
                .folder_meta
                .get("S/Website copy")
                .unwrap()
                .description,
            "Site work"
        );
        assert_eq!(
            engine
                .config()
                .list_meta
                .get("S/Website copy/Design")
                .unwrap()
                .description,
            "Design work"
        );
        let copies: Vec<_> = engine
            .tasks()
            .iter()
            .filter(|task| task.list.as_deref() == Some("S/Website copy/Design"))
            .collect();
        assert_eq!(copies.len(), 2);
        let copied_parent = copies.iter().find(|task| task.title == "Homepage").unwrap();
        let copied_child = copies.iter().find(|task| task.title == "Hero").unwrap();
        assert_eq!(
            copied_child.parent.as_deref(),
            Some(copied_parent.key().as_str())
        );

        engine
            .execute(Command::DuplicateFolder {
                folder: "S/Website".to_owned(),
            })
            .unwrap();
        assert!(engine
            .folders()
            .iter()
            .any(|folder| folder == "S/Website copy 2"));
    }

    #[test]
    fn export_folder_includes_only_its_tasks() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "S".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: Some("Website".to_owned()),
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "S".to_owned(),
                folder: None,
                name: "General".to_owned(),
            })
            .unwrap();
        for (title, list) in [
            ("Folder task", "S/Website/Design"),
            ("Other task", "S/General"),
        ] {
            engine
                .execute(Command::CreateTask {
                    title: title.to_owned(),
                    list: Some(list.to_owned()),
                })
                .unwrap();
        }
        let destination = crate::test_support::tempdir();
        engine
            .execute(Command::ExportFolder {
                folder: "S/Website".to_owned(),
                destination: destination.path().to_path_buf(),
                format: ExportFormat::Csv,
            })
            .unwrap();
        let export = std::fs::read_dir(destination.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.extension().and_then(|ext| ext.to_str()) == Some("csv"))
            .unwrap();
        let contents = std::fs::read_to_string(export).unwrap();
        assert!(contents.contains("Folder task"));
        assert!(!contents.contains("Other task"));
    }

    #[test]
    fn duplicate_space_copies_folders_lists_and_tasks() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Work".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: Some("Website".to_owned()),
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: None,
                name: "General".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::SetSpaceMeta {
                space: "Work".to_owned(),
                description: "Company work".to_owned(),
                color: String::new(),
                icon: String::new(),
                id_prefix: Some("WRK".to_owned()),
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        engine
            .execute(Command::AddStatus {
                space: Some("Work".to_owned()),
                name: "Shipped".to_owned(),
                color: "#2ECC71".to_owned(),
                kind: Status::Done,
            })
            .unwrap();
        engine
            .execute(Command::SetFolderMeta {
                folder: "Work/Website".to_owned(),
                description: "Public site".to_owned(),
                color: String::new(),
                icon: String::new(),
                default_view: None,
                view_order: Vec::new(),
                required_views: Vec::new(),
                default_task_type: None,
                required_fields: Vec::new(),
                field_order: Vec::new(),
                hidden_fields: Vec::new(),
            })
            .unwrap();
        engine
            .execute(Command::SetListMeta {
                list: "Work/Website/Design".to_owned(),
                meta: ListMeta {
                    description: "Design work".to_owned(),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::AddFolderStatus {
                folder: "Work/Website".to_owned(),
                name: "Review".to_owned(),
                color: "#B36BFF".to_owned(),
                kind: Status::InProgress,
            })
            .unwrap();
        engine
            .execute(Command::AddListStatus {
                list: "Work/General".to_owned(),
                name: "Blocked".to_owned(),
                color: "#E5484D".to_owned(),
                kind: Status::Todo,
            })
            .unwrap();
        let parent = engine
            .execute(Command::CreateTask {
                title: "Homepage".to_owned(),
                list: Some("Work/Website/Design".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::CreateSubtask {
                parent,
                title: "Hero".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateTask {
                title: "Admin".to_owned(),
                list: Some("Work/General".to_owned()),
            })
            .unwrap();

        engine
            .execute(Command::DuplicateSpace {
                space: "Work".to_owned(),
            })
            .unwrap();
        assert!(engine.spaces().iter().any(|space| space == "Work copy"));
        assert_eq!(
            engine
                .config()
                .space_meta
                .get("Work copy")
                .unwrap()
                .description,
            "Company work"
        );
        assert!(engine.config().space_statuses.contains_key("Work copy"));
        assert_eq!(
            engine
                .config()
                .folder_meta
                .get("Work copy/Website")
                .unwrap()
                .description,
            "Public site"
        );
        assert!(engine
            .config()
            .folder_statuses
            .contains_key("Work copy/Website"));
        assert_eq!(
            engine
                .config()
                .list_meta
                .get("Work copy/Website/Design")
                .unwrap()
                .description,
            "Design work"
        );
        assert!(engine
            .config()
            .list_statuses
            .contains_key("Work copy/General"));
        let copies: Vec<_> = engine
            .tasks()
            .iter()
            .filter(|task| {
                task.list
                    .as_deref()
                    .and_then(list_space)
                    .is_some_and(|space| space == "Work copy")
            })
            .collect();
        assert_eq!(copies.len(), 3);
        let copied_parent = copies.iter().find(|task| task.title == "Homepage").unwrap();
        let copied_child = copies.iter().find(|task| task.title == "Hero").unwrap();
        assert_eq!(
            copied_child.parent.as_deref(),
            Some(copied_parent.key().as_str())
        );

        engine
            .execute(Command::DuplicateSpace {
                space: "Work".to_owned(),
            })
            .unwrap();
        assert!(engine.spaces().iter().any(|space| space == "Work copy 2"));
    }

    #[test]
    fn export_space_includes_only_its_tasks() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateSpace {
                name: "Personal".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: None,
                name: "Design".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Personal".to_owned(),
                folder: None,
                name: "Errands".to_owned(),
            })
            .unwrap();
        for (title, list) in [
            ("Work task", "Work/Design"),
            ("Personal task", "Personal/Errands"),
        ] {
            engine
                .execute(Command::CreateTask {
                    title: title.to_owned(),
                    list: Some(list.to_owned()),
                })
                .unwrap();
        }
        let destination = crate::test_support::tempdir();
        engine
            .execute(Command::ExportSpace {
                space: "Work".to_owned(),
                destination: destination.path().to_path_buf(),
                format: ExportFormat::Csv,
            })
            .unwrap();
        let export = std::fs::read_dir(destination.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.extension().and_then(|ext| ext.to_str()) == Some("csv"))
            .unwrap();
        let contents = std::fs::read_to_string(export).unwrap();
        assert!(contents.contains("Work task"));
        assert!(!contents.contains("Personal task"));
    }

    #[test]
    fn favorite_lists_toggle_and_persist() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Team".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Team".to_owned(),
                folder: None,
                name: "Work".to_owned(),
            })
            .unwrap();
        let list = "Team/Work".to_owned();
        assert!(!engine.is_favorite_list(&list));
        engine
            .execute(Command::ToggleFavoriteList { list: list.clone() })
            .unwrap();
        assert!(engine.is_favorite_list(&list));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.is_favorite_list(&list));
        reopened
            .execute(Command::ToggleFavoriteList { list: list.clone() })
            .unwrap();
        assert!(!reopened.is_favorite_list(&list));
    }

    #[test]
    fn automations_run_on_create_status_and_comment() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddAutomation {
                name: "High new tasks".to_owned(),
                trigger: AutomationTrigger::TaskCreated,
                action: AutomationAction::SetPriority {
                    priority: Priority::High,
                },
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Automated task".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().priority, Priority::High);

        engine
            .execute(Command::AddAutomation {
                name: "Tag done".to_owned(),
                trigger: AutomationTrigger::StatusChanged {
                    status: Some("done".to_owned()),
                },
                action: AutomationAction::AddTag {
                    tag: "finished".to_owned(),
                },
            })
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some("done".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(engine
            .task(&key)
            .unwrap()
            .tags
            .iter()
            .any(|tag| tag == "finished"));

        engine
            .execute(Command::AddAutomation {
                name: "Auto triage".to_owned(),
                trigger: AutomationTrigger::CommentAdded,
                action: AutomationAction::AddComment {
                    body: "Triaged".to_owned(),
                },
            })
            .unwrap();
        engine
            .execute(Command::AddComment {
                key: key.clone(),
                body: "Please review".to_owned(),
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.comments.len(), 2);
        assert!(task
            .comments
            .iter()
            .any(|comment| comment.author == "Automation" && comment.body == "Triaged"));
        assert_eq!(engine.automations().len(), 3);

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.automations().len(), 3);
        assert_eq!(reopened.task(&key).unwrap().comments.len(), 2);
    }

    #[test]
    fn automation_runs_are_recorded_capped_and_persisted() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddAutomation {
                name: "High new tasks".to_owned(),
                trigger: AutomationTrigger::TaskCreated,
                action: AutomationAction::SetPriority {
                    priority: Priority::High,
                },
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Automated task".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();

        let automation = engine.automation("high-new-tasks").unwrap();
        assert_eq!(automation.runs.len(), 1);
        let run = &automation.runs[0];
        assert_eq!(run.task_key, key);
        assert_eq!(run.task_title, "Automated task");
        assert_eq!(run.action, "Set priority to High");
        assert_eq!(run.trigger, "Task created");
        assert!(run.error.is_none());

        // Editing the definition keeps the recorded run history.
        let mut definition = automation.clone();
        definition.name = "High priority new tasks".to_owned();
        engine
            .execute(Command::UpdateAutomation {
                automation: definition,
            })
            .unwrap();
        assert_eq!(engine.automation("high-new-tasks").unwrap().runs.len(), 1);

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let automation = reopened.automation("high-new-tasks").unwrap();
        assert_eq!(automation.runs.len(), 1);
        assert_eq!(automation.runs[0].task_key, key);

        // Every new task fires the automation; only the newest runs are kept.
        let extra = crate::model::MAX_AUTOMATION_RUNS + 3;
        for index in 1..=extra {
            reopened
                .execute(Command::CreateTask {
                    title: format!("Run {index}"),
                    list: None,
                })
                .unwrap();
        }
        let automation = reopened.automation("high-new-tasks").unwrap();
        assert_eq!(automation.runs.len(), crate::model::MAX_AUTOMATION_RUNS);
        assert_eq!(automation.runs[0].task_title, format!("Run {extra}"));
        assert_eq!(
            automation.runs.last().unwrap().task_title,
            format!("Run {}", extra - crate::model::MAX_AUTOMATION_RUNS + 1)
        );

        let mut reloaded = Engine::new();
        reloaded.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(
            reloaded.automation("high-new-tasks").unwrap().runs.len(),
            crate::model::MAX_AUTOMATION_RUNS
        );

        reloaded
            .execute(Command::ClearAutomationRuns {
                id: "high-new-tasks".to_owned(),
            })
            .unwrap();
        assert!(reloaded
            .automation("high-new-tasks")
            .unwrap()
            .runs
            .is_empty());

        // A failing action is recorded and does not stop later automations.
        reloaded
            .execute(Command::AddAutomation {
                name: "Broken status".to_owned(),
                trigger: AutomationTrigger::StatusChanged {
                    status: Some("done".to_owned()),
                },
                action: AutomationAction::SetStatus {
                    status: "missing".to_owned(),
                },
            })
            .unwrap();
        reloaded
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some("done".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let failed = reloaded.automation("broken-status").unwrap();
        assert_eq!(failed.runs.len(), 1);
        let error = failed.runs[0]
            .error
            .as_deref()
            .expect("failed action records an error");
        assert!(error.contains("missing"));

        let mut final_engine = Engine::new();
        final_engine
            .open_workspace(dir.path().to_path_buf())
            .unwrap();
        assert_eq!(
            final_engine.automation("broken-status").unwrap().runs.len(),
            1
        );
        assert!(final_engine
            .automation("high-new-tasks")
            .unwrap()
            .runs
            .is_empty());
    }

    #[test]
    fn whiteboards_create_update_and_persist() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = engine
            .execute(Command::CreateWhiteboard {
                name: "Sprint map".to_owned(),
            })
            .unwrap()
            .whiteboard
            .unwrap();
        assert_eq!(engine.whiteboard(&id).unwrap().name, "Sprint map");
        assert_eq!(engine.whiteboards().len(), 1);

        let mut board = engine.whiteboard(&id).unwrap().clone();
        board.name = "Sprint map v2".to_owned();
        board.background = "grid".to_owned();
        let mut node = crate::model::WhiteboardNode::new(
            "n1",
            crate::model::WhiteboardNodeKind::Sticky,
            40.0,
            60.0,
            200.0,
            160.0,
        );
        node.text = "Ship it".to_owned();
        board.nodes.push(node);
        let mut target = crate::model::WhiteboardNode::new(
            "n2",
            crate::model::WhiteboardNodeKind::Rectangle,
            320.0,
            60.0,
            240.0,
            160.0,
        );
        target.text = "Done".to_owned();
        board.nodes.push(target);
        board
            .edges
            .push(crate::model::WhiteboardEdge::new("e1", "n1", "n2"));
        board
            .edges
            .push(crate::model::WhiteboardEdge::new("bad", "n1", "missing"));
        engine.execute(Command::UpdateWhiteboard { board }).unwrap();

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let board = reopened.whiteboard(&id).unwrap();
        assert_eq!(board.name, "Sprint map v2");
        assert_eq!(board.background, "grid");
        assert_eq!(board.nodes.len(), 2);
        assert_eq!(board.nodes[0].text, "Ship it");
        assert_eq!(board.edges.len(), 1);
        assert_eq!(board.edges[0].from, "n1");
        assert_eq!(board.edges[0].to, "n2");

        reopened
            .execute(Command::DeleteWhiteboard { id: id.clone() })
            .unwrap();
        assert!(reopened.whiteboard(&id).is_none());
    }

    #[test]
    fn watchers_persist_and_comments_auto_watch() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Watch this".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    watchers: Some(vec!["Layla".to_owned()]),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().watchers,
            vec!["Layla".to_owned()]
        );
        let file = std::fs::read_to_string(dir.path().join("tasks").join(format!("{key}.md")));
        assert!(file.unwrap().contains("watchers: [\"Layla\"]"));

        engine
            .execute(Command::AddComment {
                key: key.clone(),
                body: "Watching this one".to_owned(),
            })
            .unwrap();
        let watchers = engine.task(&key).unwrap().watchers.clone();
        assert!(watchers.iter().any(|person| person == "You"));
        assert!(watchers.iter().any(|person| person == "Layla"));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.task(&key).unwrap().watchers, watchers);
    }

    #[test]
    fn docs_store_and_update_a_location_scope() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let id = engine
            .execute(Command::CreateDoc {
                title: "Design notes".to_owned(),
                parent: None,
                location: Some("list:Work/Website/Design".to_owned()),
            })
            .unwrap()
            .doc
            .unwrap();
        assert_eq!(
            engine.doc(&id).unwrap().location.as_deref(),
            Some("list:Work/Website/Design")
        );
        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    location: Some(Some("space:Work".to_owned())),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(
            engine.doc(&id).unwrap().location.as_deref(),
            Some("space:Work")
        );
        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    location: Some(None),
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(engine.doc(&id).unwrap().location.is_none());
    }

    #[test]
    fn doc_icon_and_cover_updates_preserve_body_and_timestamps() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = engine
            .execute(Command::CreateDoc {
                title: "Page with style".to_owned(),
                parent: None,
                location: None,
            })
            .unwrap()
            .doc
            .unwrap();
        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    title: Some("Page with style".to_owned()),
                    body: Some("Body stays put.\n".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();

        let before = engine.doc(&id).unwrap().clone();
        let path = dir
            .path()
            .join("tasks")
            .join(".maham-docs")
            .join(format!("{id}.md"));

        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    icon: Some(Some("🚀".to_owned())),
                    ..Default::default()
                },
            })
            .unwrap();
        let after_icon = engine.doc(&id).unwrap().clone();
        assert_eq!(after_icon.icon.as_deref(), Some("🚀"));
        assert_eq!(after_icon.body, before.body);
        assert_eq!(after_icon.created_at, before.created_at);
        assert_eq!(after_icon.updated_at, before.updated_at);
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("icon: \"🚀\""));
        assert!(raw.contains("Body stays put."));

        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    cover: Some(Some("preset:ocean".to_owned())),
                    ..Default::default()
                },
            })
            .unwrap();
        let after_cover = engine.doc(&id).unwrap().clone();
        assert_eq!(after_cover.cover.as_deref(), Some("preset:ocean"));
        assert_eq!(after_cover.body, before.body);
        assert_eq!(after_cover.updated_at, before.updated_at);
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("cover: \"preset:ocean\""));
        assert!(raw.contains("Body stays put."));

        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    icon: Some(Some("   ".to_owned())),
                    cover: Some(Some(String::new())),
                    ..Default::default()
                },
            })
            .unwrap();
        let cleared = engine.doc(&id).unwrap();
        assert_eq!(cleared.icon, None);
        assert_eq!(cleared.cover, None);
        assert_eq!(cleared.updated_at, before.updated_at);

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let reopened_doc = reopened.doc(&id).unwrap();
        assert_eq!(reopened_doc.body, before.body);
        assert_eq!(reopened_doc.updated_at, before.updated_at);
    }

    #[test]
    fn doc_archive_persists_and_round_trips() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Archived page");
        let path = dir
            .path()
            .join("tasks")
            .join(".maham-docs")
            .join(format!("{id}.md"));

        engine
            .execute(Command::SetDocArchived {
                doc_id: id.clone(),
                archived: true,
            })
            .unwrap();
        assert!(engine.doc(&id).unwrap().archived);
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("archived: true"));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.doc(&id).unwrap().archived);
        assert_eq!(reopened.docs().len(), 1);

        reopened
            .execute(Command::SetDocArchived {
                doc_id: id.clone(),
                archived: false,
            })
            .unwrap();
        assert!(!reopened.doc(&id).unwrap().archived);
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("archived:"));

        let mut reopened_again = Engine::new();
        reopened_again
            .open_workspace(dir.path().to_path_buf())
            .unwrap();
        assert!(!reopened_again.doc(&id).unwrap().archived);
    }

    #[test]
    fn export_doc_writes_markdown_with_unique_names() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Launch Plan");
        update_test_doc_body(&mut engine, &id, "# Steps\n\nShip it.\n");
        let out = crate::test_support::tempdir();
        let outcome = engine
            .execute(Command::ExportDoc {
                doc_id: id.clone(),
                destination: out.path().to_path_buf(),
                format: DocExportFormat::Markdown,
            })
            .unwrap();
        assert!(outcome.notice.unwrap().contains("Launch Plan.md"));
        let path = out.path().join("Launch Plan.md");
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("Launch Plan"));
        assert!(raw.contains("Ship it."));
        engine
            .execute(Command::ExportDoc {
                doc_id: id.clone(),
                destination: out.path().to_path_buf(),
                format: DocExportFormat::Html,
            })
            .unwrap();
        let html = std::fs::read_to_string(out.path().join("Launch Plan.html")).unwrap();
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<h1>Steps</h1>"));
        assert!(html.contains("<p>Ship it.</p>"));
        engine
            .execute(Command::ExportDoc {
                doc_id: id,
                destination: out.path().to_path_buf(),
                format: DocExportFormat::Markdown,
            })
            .unwrap();
        assert!(out.path().join("Launch Plan (2).md").exists());
    }

    #[test]
    fn doc_templates_save_create_and_delete() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let source = create_test_doc(&mut engine, "Weekly review");
        engine
            .execute(Command::UpdateDoc {
                id: source.clone(),
                patch: DocPatch {
                    body: Some("What went well\n".to_owned()),
                    icon: Some(Some("📝".to_owned())),
                    tags: Some(vec!["retro".to_owned(), "#team".to_owned()]),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::SaveDocAsTemplate {
                doc_id: source,
                name: "Weekly review template".to_owned(),
            })
            .unwrap();
        let template = engine
            .config()
            .doc_templates
            .iter()
            .find(|template| template.name == "Weekly review template")
            .unwrap()
            .clone();
        assert_eq!(template.title, "Weekly review");
        assert_eq!(template.body, "What went well\n");
        assert_eq!(template.icon.as_deref(), Some("📝"));
        assert_eq!(template.tags, vec!["retro", "team"]);

        let first = engine
            .execute(Command::CreateDocFromTemplate {
                template_id: template.id.clone(),
                parent: None,
            })
            .unwrap()
            .doc
            .unwrap();
        let created = engine.doc(&first).unwrap();
        assert_eq!(created.title, "Weekly review");
        assert_eq!(created.body, "What went well\n");
        assert_eq!(created.tags, vec!["retro", "team"]);
        assert_eq!(created.icon.as_deref(), Some("📝"));
        let second = engine
            .execute(Command::CreateDocFromTemplate {
                template_id: template.id.clone(),
                parent: Some(first.clone()),
            })
            .unwrap()
            .doc
            .unwrap();
        assert_ne!(second, first);
        assert_eq!(
            engine.doc(&second).unwrap().parent.as_deref(),
            Some(first.as_str())
        );

        engine
            .execute(Command::DeleteDocTemplate {
                id: template.id.clone(),
            })
            .unwrap();
        assert!(engine.config().doc_templates.is_empty());
        assert!(engine
            .execute(Command::DeleteDocTemplate { id: template.id })
            .is_err());
    }

    #[test]
    fn duplicating_a_doc_copies_content_without_comments_or_history() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let parent = create_test_doc(&mut engine, "Handbook");
        let source = engine
            .execute(Command::CreateDoc {
                title: "Team page".to_owned(),
                parent: Some(parent.clone()),
                location: None,
            })
            .unwrap()
            .doc
            .unwrap();
        engine
            .execute(Command::UpdateDoc {
                id: source.clone(),
                patch: DocPatch {
                    body: Some("First body\n".to_owned()),
                    icon: Some(Some("📘".to_owned())),
                    cover: Some(Some("preset:ocean".to_owned())),
                    favorite: Some(true),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::AddDocComment {
                doc_id: source.clone(),
                body: "A comment that should not be copied".to_owned(),
            })
            .unwrap();
        update_test_doc_body(&mut engine, &source, "Body to copy\n");
        let source_versions = engine.doc_versions(&source).len();
        assert!(source_versions >= 1);

        let copy_id = engine
            .execute(Command::DuplicateDoc {
                doc_id: source.clone(),
                parent: None,
            })
            .unwrap()
            .doc
            .unwrap();
        assert_ne!(copy_id, source);
        let copy = engine.doc(&copy_id).unwrap().clone();
        assert_eq!(copy.title, "Team page copy");
        assert_eq!(copy.parent.as_deref(), Some(parent.as_str()));
        assert_eq!(copy.icon.as_deref(), Some("📘"));
        assert_eq!(copy.cover.as_deref(), Some("preset:ocean"));
        assert_eq!(copy.body, "Body to copy\n");
        assert!(copy.favorite);
        assert!(!copy.archived);
        assert!(copy.comments.is_empty());
        assert!(engine.doc_versions(&copy_id).is_empty());
        assert_eq!(engine.doc_versions(&source).len(), source_versions);

        let second_id = engine
            .execute(Command::DuplicateDoc {
                doc_id: source.clone(),
                parent: None,
            })
            .unwrap()
            .doc
            .unwrap();
        assert_ne!(second_id, copy_id);
        assert_eq!(engine.doc(&second_id).unwrap().title, "Team page copy 2");
        assert!(engine.doc_versions(&second_id).is_empty());

        let other_parent = create_test_doc(&mut engine, "Other handbook");
        let moved_id = engine
            .execute(Command::DuplicateDoc {
                doc_id: source.clone(),
                parent: Some(other_parent.clone()),
            })
            .unwrap()
            .doc
            .unwrap();
        assert_eq!(
            engine.doc(&moved_id).unwrap().parent.as_deref(),
            Some(other_parent.as_str())
        );

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let reloaded = reopened.doc(&copy_id).unwrap();
        assert_eq!(reloaded.title, "Team page copy");
        assert_eq!(reloaded.body, "Body to copy\n");
        assert_eq!(reloaded.icon.as_deref(), Some("📘"));
        assert_eq!(reloaded.cover.as_deref(), Some("preset:ocean"));
        assert_eq!(reloaded.parent.as_deref(), Some(parent.as_str()));
        assert!(reloaded.comments.is_empty());
        assert!(reopened.doc_versions(&copy_id).is_empty());
    }

    #[test]
    fn doc_comments_add_edit_delete_and_keep_page_content() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Commented page");
        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    body: Some("Page body.\n".to_owned()),
                    icon: Some(Some("📝".to_owned())),
                    cover: Some(Some("preset:ocean".to_owned())),
                    ..Default::default()
                },
            })
            .unwrap();
        let person = engine.current_person().unwrap().clone();
        engine
            .execute(Command::UpdatePerson {
                id: person.id,
                name: "Layla Haddad".to_owned(),
                email: person.email,
                title: person.title,
                color: person.color,
            })
            .unwrap();
        let before = engine.doc(&id).unwrap().clone();
        std::thread::sleep(std::time::Duration::from_millis(2));

        engine
            .execute(Command::AddDocComment {
                doc_id: id.clone(),
                body: "  First comment on the page.  ".to_owned(),
            })
            .unwrap();
        let added = engine.doc(&id).unwrap().clone();
        assert_eq!(added.comments.len(), 1);
        assert_eq!(added.comments[0].author, "Layla Haddad");
        assert_eq!(added.comments[0].body, "First comment on the page.");
        assert!(!added.comments[0].id.is_empty());
        assert!(added.comments[0].created_at >= before.updated_at);
        assert!(added.updated_at > before.updated_at);
        assert_eq!(added.title, before.title);
        assert_eq!(added.body, before.body);
        assert_eq!(added.icon, before.icon);
        assert_eq!(added.cover, before.cover);

        let comment_id = added.comments[0].id.clone();
        let created_at = added.comments[0].created_at;
        let raw = std::fs::read_to_string(
            dir.path()
                .join("tasks/.maham-docs")
                .join(format!("{id}.md")),
        )
        .unwrap();
        assert!(raw.contains("comments:\n"));
        assert!(raw.contains("body: \"First comment on the page.\""));
        assert!(raw.contains("Page body."));

        engine
            .execute(Command::UpdateDocComment {
                doc_id: id.clone(),
                comment_id: comment_id.clone(),
                body: "  Edited comment.  ".to_owned(),
            })
            .unwrap();
        let edited = engine.doc(&id).unwrap().clone();
        assert_eq!(edited.comments[0].body, "Edited comment.");
        assert_eq!(edited.comments[0].created_at, created_at);
        assert!(edited.comments[0].edited_at.is_some());

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let reloaded = reopened.doc(&id).unwrap().clone();
        assert_eq!(reloaded.comments, edited.comments);
        assert_eq!(reloaded.body, before.body);
        assert_eq!(reloaded.icon, before.icon);
        assert_eq!(reloaded.cover, before.cover);

        reopened
            .execute(Command::DeleteDocComment {
                doc_id: id.clone(),
                comment_id,
            })
            .unwrap();
        assert!(reopened.doc(&id).unwrap().comments.is_empty());
        let mut reopened_again = Engine::new();
        reopened_again
            .open_workspace(dir.path().to_path_buf())
            .unwrap();
        assert!(reopened_again.doc(&id).unwrap().comments.is_empty());
    }

    #[test]
    fn doc_comments_reject_empty_bodies_and_missing_comments() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Commented page");

        let empty = engine.execute(Command::AddDocComment {
            doc_id: id.clone(),
            body: "   \n ".to_owned(),
        });
        assert!(empty.is_err());
        assert!(engine.doc(&id).unwrap().comments.is_empty());

        let comment_id = engine
            .execute(Command::AddDocComment {
                doc_id: id.clone(),
                body: "Keep this".to_owned(),
            })
            .map(|_| engine.doc(&id).unwrap().comments[0].id.clone())
            .unwrap();

        assert!(engine
            .execute(Command::UpdateDocComment {
                doc_id: id.clone(),
                comment_id: comment_id.clone(),
                body: String::new(),
            })
            .is_err());
        assert_eq!(engine.doc(&id).unwrap().comments[0].body, "Keep this");

        assert!(engine
            .execute(Command::DeleteDocComment {
                doc_id: id.clone(),
                comment_id: "missing".to_owned(),
            })
            .is_err());
        assert_eq!(engine.doc(&id).unwrap().comments.len(), 1);
    }

    #[test]
    fn doc_comment_changes_do_not_create_history_versions() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Commented page");
        update_test_doc_body(&mut engine, &id, "Body\n");
        assert_eq!(engine.doc_versions(&id).len(), 1);

        engine
            .execute(Command::AddDocComment {
                doc_id: id.clone(),
                body: "A note".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.doc_versions(&id).len(), 1);
        let comment_id = engine.doc(&id).unwrap().comments[0].id.clone();

        engine
            .execute(Command::UpdateDocComment {
                doc_id: id.clone(),
                comment_id: comment_id.clone(),
                body: "An edited note".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.doc_versions(&id).len(), 1);

        engine
            .execute(Command::DeleteDocComment {
                doc_id: id.clone(),
                comment_id,
            })
            .unwrap();
        assert_eq!(engine.doc_versions(&id).len(), 1);

        update_test_doc_body(&mut engine, &id, "Updated body\n");
        assert_eq!(engine.doc_versions(&id).len(), 2);
    }

    fn create_test_doc(engine: &mut Engine, title: &str) -> String {
        engine
            .execute(Command::CreateDoc {
                title: title.to_owned(),
                parent: None,
                location: None,
            })
            .unwrap()
            .doc
            .unwrap()
    }

    fn update_test_doc_body(engine: &mut Engine, id: &str, body: &str) {
        engine
            .execute(Command::UpdateDoc {
                id: id.to_owned(),
                patch: DocPatch {
                    body: Some(body.to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
    }

    fn version_bodies(engine: &Engine, id: &str) -> Vec<String> {
        engine
            .doc_versions(id)
            .into_iter()
            .filter_map(|version| engine.doc_version_content(id, &version.id))
            .map(|content| content.body)
            .collect()
    }

    #[test]
    fn doc_history_snapshots_the_previous_saved_page() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Page");
        assert!(engine.doc_versions(&id).is_empty());

        update_test_doc_body(&mut engine, &id, "First draft\n");
        let versions = engine.doc_versions(&id);
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].title, "Page");
        assert!(versions[0].word_count == 0);
        assert!(versions[0].size_bytes > 0);
        let previous = engine
            .doc_version_content(&id, &versions[0].id)
            .expect("previous version");
        assert_eq!(previous.title, "Page");
        assert_eq!(previous.body, "");

        let raw = std::fs::read_to_string(
            dir.path()
                .join("tasks/.maham-docs/.history")
                .join(&id)
                .join(format!("{}.md", versions[0].id)),
        )
        .unwrap();
        assert!(raw.contains("title: \"Page\""));
        assert!(raw.contains("updated_at:"));
        assert!(raw.contains("created_at:"));

        update_test_doc_body(&mut engine, &id, "Second draft\n");
        let versions = engine.doc_versions(&id);
        assert_eq!(versions.len(), 2);
        let newest = engine
            .doc_version_content(&id, &versions[0].id)
            .expect("newest version");
        assert_eq!(newest.body, "First draft\n");
    }

    #[test]
    fn doc_history_skips_no_op_and_style_only_updates() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Page");
        update_test_doc_body(&mut engine, &id, "Body\n");
        assert_eq!(engine.doc_versions(&id).len(), 1);

        update_test_doc_body(&mut engine, &id, "Body\n");
        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    title: Some("Page".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    icon: Some(Some("🚀".to_owned())),
                    cover: Some(Some("preset:ocean".to_owned())),
                    favorite: Some(true),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(engine.doc_versions(&id).len(), 1);

        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    title: Some("Renamed".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let versions = engine.doc_versions(&id);
        assert_eq!(versions.len(), 2);
        let previous = engine
            .doc_version_content(&id, &versions[0].id)
            .expect("renamed version");
        assert_eq!(previous.title, "Page");
        assert_eq!(previous.body, "Body\n");
    }

    #[test]
    fn doc_history_keeps_the_newest_twenty_versions() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Page");
        for index in 0..25 {
            update_test_doc_body(&mut engine, &id, &format!("Body {index}"));
        }

        let versions = engine.doc_versions(&id);
        assert_eq!(versions.len(), 20);
        let bodies = version_bodies(&engine, &id);
        assert_eq!(bodies.len(), 20);
        assert_eq!(bodies[0], "Body 23");
        assert_eq!(bodies[19], "Body 4");
    }

    #[test]
    fn restoring_a_doc_version_updates_content_and_snapshots_the_restore() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Page");
        update_test_doc_body(&mut engine, &id, "First");
        engine
            .execute(Command::UpdateDoc {
                id: id.clone(),
                patch: DocPatch {
                    title: Some("Renamed".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();

        let target = engine.doc_versions(&id)[0].clone();
        let before = engine.doc(&id).unwrap().clone();
        assert_eq!(before.title, "Renamed");
        std::thread::sleep(std::time::Duration::from_millis(2));
        let outcome = engine
            .execute(Command::RestoreDocVersion {
                doc_id: id.clone(),
                version_id: target.id.clone(),
            })
            .unwrap();
        assert_eq!(outcome.doc.as_deref(), Some(id.as_str()));
        assert!(outcome.notice.is_some());

        let restored = engine.doc(&id).unwrap();
        assert_eq!(restored.title, "Page");
        assert_eq!(restored.body, "First");
        assert!(restored.updated_at > before.updated_at);
        assert_eq!(restored.icon, before.icon);
        assert_eq!(restored.cover, before.cover);
        assert_eq!(restored.favorite, before.favorite);
        assert_eq!(restored.parent, before.parent);

        let versions = engine.doc_versions(&id);
        assert_eq!(versions.len(), 3);
        let pre_restore = engine
            .doc_version_content(&id, &versions[0].id)
            .expect("pre-restore version");
        assert_eq!(pre_restore.title, "Renamed");
        assert_eq!(pre_restore.body, "First");
    }

    #[test]
    fn doc_versions_survive_a_workspace_reload() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Page");
        update_test_doc_body(&mut engine, &id, "First");
        update_test_doc_body(&mut engine, &id, "Second");
        let versions = engine.doc_versions(&id);
        assert_eq!(versions.len(), 2);

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.docs().len(), 1);
        assert_eq!(reopened.doc_versions(&id), versions);
        let newest = reopened.doc_version_content(&id, &versions[0].id).unwrap();
        assert_eq!(newest.body, "First");
        assert_eq!(reopened.doc(&id).unwrap().body, "Second");
    }

    #[test]
    fn clearing_doc_history_keeps_the_page() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Page");
        update_test_doc_body(&mut engine, &id, "First");
        update_test_doc_body(&mut engine, &id, "Second");
        assert!(!engine.doc_versions(&id).is_empty());

        engine
            .execute(Command::ClearDocHistory { doc_id: id.clone() })
            .unwrap();
        assert!(engine.doc_versions(&id).is_empty());
        assert_eq!(engine.doc(&id).unwrap().body, "Second");
        assert!(!dir
            .path()
            .join("tasks/.maham-docs/.history")
            .join(&id)
            .exists());

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.doc_versions(&id).is_empty());
        assert_eq!(reopened.doc(&id).unwrap().body, "Second");
    }

    #[test]
    fn deleting_a_doc_removes_its_history() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let id = create_test_doc(&mut engine, "Page");
        update_test_doc_body(&mut engine, &id, "First");
        update_test_doc_body(&mut engine, &id, "Second");
        assert!(!engine.doc_versions(&id).is_empty());

        engine
            .execute(Command::DeleteDoc { id: id.clone() })
            .unwrap();
        assert!(engine.doc(&id).is_none());
        assert!(!dir
            .path()
            .join("tasks/.maham-docs/.history")
            .join(&id)
            .exists());
    }

    #[test]
    fn doc_history_failures_do_not_block_saving() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let docs = dir.path().join("tasks/.maham-docs");
        std::fs::create_dir_all(&docs).unwrap();
        let id = create_test_doc(&mut engine, "Page");
        std::fs::write(docs.join(".history"), "not a folder").unwrap();

        update_test_doc_body(&mut engine, &id, "First");
        assert_eq!(engine.doc(&id).unwrap().body, "First");
        assert!(engine.doc_versions(&id).is_empty());

        std::fs::remove_file(docs.join(".history")).unwrap();
        update_test_doc_body(&mut engine, &id, "Second");
        let versions = engine.doc_versions(&id);
        assert_eq!(versions.len(), 1);
        assert_eq!(version_bodies(&engine, &id), ["First"]);
    }

    #[test]
    fn task_types_persist_and_validate() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Crashing on launch".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().task_type, "task");
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    task_type: Some("bug".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().task_type, "bug");
        let raw =
            std::fs::read_to_string(dir.path().join("tasks").join(format!("{key}.md"))).unwrap();
        assert!(raw.contains("task_type: \"bug\""));
        assert!(raw.contains("changed the task type to bug"));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.task(&key).unwrap().task_type, "bug");

        let error = engine
            .execute(Command::UpdateTask {
                key,
                patch: TaskPatch {
                    task_type: Some("not-a-type".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap_err();
        assert!(error.to_string().contains("Unknown task type"));
    }

    #[test]
    fn task_type_definitions_scope_to_space_folder_and_list() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Work".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        for name in ["Design", "Marketing"] {
            engine
                .execute(Command::CreateList {
                    space: "Work".to_owned(),
                    folder: Some("Website".to_owned()),
                    name: name.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: None,
                name: "General".to_owned(),
            })
            .unwrap();

        let add = |engine: &mut Engine,
                   name: &str,
                   space: Option<&str>,
                   folder: Option<&str>,
                   list: Option<&str>| {
            engine
                .execute(Command::AddTaskType {
                    name: name.to_owned(),
                    color: "#00C2A8".to_owned(),
                    icon: "flask".to_owned(),
                    space: space.map(str::to_owned),
                    folder: folder.map(str::to_owned),
                    list: list.map(str::to_owned),
                })
                .unwrap()
        };
        add(&mut engine, "Research", None, None, None);
        add(&mut engine, "Initiative", Some("Work"), None, None);
        add(&mut engine, "Page", None, Some("Work/Website"), None);
        add(
            &mut engine,
            "Design task",
            None,
            None,
            Some("Work/Website/Design"),
        );

        let names = |engine: &Engine, list: Option<&str>| {
            engine
                .config()
                .task_types_for_list(list)
                .into_iter()
                .map(|task_type| task_type.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(&engine, Some("Work/Website/Design")),
            vec![
                "Task".to_owned(),
                "Bug".to_owned(),
                "Feature".to_owned(),
                "Idea".to_owned(),
                "Research".to_owned(),
                "Initiative".to_owned(),
                "Page".to_owned(),
                "Design task".to_owned()
            ]
        );
        assert!(names(&engine, Some("Work/Website/Marketing")).contains(&"Page".to_owned()));
        assert!(!names(&engine, Some("Work/Website/Marketing")).contains(&"Design task".to_owned()));
        assert!(names(&engine, Some("Work/General")).contains(&"Initiative".to_owned()));
        assert!(!names(&engine, Some("Work/General")).contains(&"Page".to_owned()));
        assert_eq!(names(&engine, None).len(), 5);

        assert!(engine
            .execute(Command::AddTaskType {
                name: "Missing".to_owned(),
                color: "#00C2A8".to_owned(),
                icon: "flask".to_owned(),
                space: None,
                folder: None,
                list: Some("Work/Missing".to_owned()),
            })
            .is_err());
    }

    #[test]
    fn task_types_can_be_added_and_updated() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddTaskType {
                name: "Research".to_owned(),
                color: "#00c2a8".to_owned(),
                icon: "flask".to_owned(),
                space: None,
                folder: None,
                list: None,
            })
            .unwrap();
        let research = engine
            .config()
            .task_type("research")
            .cloned()
            .expect("the generated slug is the stable id");
        assert_eq!(research.name, "Research");
        assert_eq!(research.color, "#00C2A8");
        assert_eq!(research.icon, "flask");

        let key = engine
            .execute(Command::CreateTask {
                title: "Interview customers".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    task_type: Some("research".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();

        engine
            .execute(Command::UpdateTaskType {
                id: "research".to_owned(),
                name: "Discovery".to_owned(),
                color: "#b36bff".to_owned(),
                icon: "sparkles".to_owned(),
            })
            .unwrap();
        let discovery = engine
            .config()
            .task_type("research")
            .cloned()
            .expect("the id stays stable across renames");
        assert_eq!(discovery.name, "Discovery");
        assert_eq!(discovery.color, "#B36BFF");
        assert_eq!(discovery.icon, "sparkles");
        assert_eq!(engine.task(&key).unwrap().task_type, "research");

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let reopened_type = reopened
            .config()
            .task_type("research")
            .expect("the updated type survives a reload");
        assert_eq!(reopened_type.name, "Discovery");
        assert_eq!(reopened_type.icon, "sparkles");
    }

    #[test]
    fn deleting_a_task_type_reassigns_tasks_and_reloads() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddTaskType {
                name: "Research".to_owned(),
                color: "#00C2A8".to_owned(),
                icon: "flask".to_owned(),
                space: None,
                folder: None,
                list: None,
            })
            .unwrap();
        let research = engine
            .execute(Command::CreateTask {
                title: "Interview customers".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let bug = engine
            .execute(Command::CreateTask {
                title: "Crashing on launch".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        for (key, task_type) in [(&research, "research"), (&bug, "bug")] {
            engine
                .execute(Command::UpdateTask {
                    key: key.clone(),
                    patch: TaskPatch {
                        task_type: Some(task_type.to_owned()),
                        ..Default::default()
                    },
                })
                .unwrap();
        }
        engine
            .execute(Command::SetTaskTypeFilter {
                task_type: Some("research".to_owned()),
            })
            .unwrap();

        engine
            .execute(Command::DeleteTaskType {
                id: "research".to_owned(),
            })
            .unwrap();
        assert!(engine.config().task_type("research").is_none());
        assert_eq!(engine.task(&research).unwrap().task_type, "task");
        assert_eq!(engine.task(&bug).unwrap().task_type, "bug");
        assert_eq!(engine.task_type_filter(), None);
        assert!(engine
            .task(&research)
            .unwrap()
            .activity
            .iter()
            .any(|entry| entry.kind == "task_type"));

        let raw = std::fs::read_to_string(dir.path().join("tasks").join(format!("{research}.md")))
            .unwrap();
        assert!(!raw.contains("task_type: \"research\""));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(reopened.config().task_type("research").is_none());
        assert_eq!(reopened.task(&research).unwrap().task_type, "task");

        let error = engine
            .execute(Command::DeleteTaskType {
                id: "task".to_owned(),
            })
            .unwrap_err();
        assert!(error.to_string().contains("default task type"));
    }

    #[test]
    fn task_type_validation_rejects_duplicates_colors_and_icons() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        let duplicate = engine
            .execute(Command::AddTaskType {
                name: "bug".to_owned(),
                color: "#E93D82".to_owned(),
                icon: "bug".to_owned(),
                space: None,
                folder: None,
                list: None,
            })
            .unwrap_err();
        assert!(duplicate.to_string().contains("already exists"));

        let color = engine
            .execute(Command::AddTaskType {
                name: "Research".to_owned(),
                color: "teal".to_owned(),
                icon: "flask".to_owned(),
                space: None,
                folder: None,
                list: None,
            })
            .unwrap_err();
        assert!(color.to_string().contains("six-digit hex"));

        let icon = engine
            .execute(Command::AddTaskType {
                name: "Research".to_owned(),
                color: "#00C2A8".to_owned(),
                icon: "rocket".to_owned(),
                space: None,
                folder: None,
                list: None,
            })
            .unwrap_err();
        assert!(icon.to_string().contains("Unknown task type icon"));

        let empty = engine
            .execute(Command::AddTaskType {
                name: "   ".to_owned(),
                color: "#00C2A8".to_owned(),
                icon: "flask".to_owned(),
                space: None,
                folder: None,
                list: None,
            })
            .unwrap_err();
        assert!(empty.to_string().contains("needs a name"));
        assert_eq!(
            engine.config().task_types,
            crate::view::default_task_types()
        );
    }

    #[test]
    fn task_types_reorder_in_the_catalogue() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddTaskType {
                name: "Research".to_owned(),
                color: "#00C2A8".to_owned(),
                icon: "flask".to_owned(),
                space: None,
                folder: None,
                list: None,
            })
            .unwrap();
        engine
            .execute(Command::ReorderTaskType {
                id: "research".to_owned(),
                offset: -1,
            })
            .unwrap();
        let ids: Vec<&str> = engine
            .config()
            .task_types
            .iter()
            .map(|task_type| task_type.id.as_str())
            .collect();
        assert_eq!(ids, ["task", "bug", "feature", "research", "idea"]);

        engine
            .execute(Command::ReorderTaskType {
                id: "research".to_owned(),
                offset: 1,
            })
            .unwrap();
        let ids: Vec<&str> = engine
            .config()
            .task_types
            .iter()
            .map(|task_type| task_type.id.as_str())
            .collect();
        assert_eq!(ids, ["task", "bug", "feature", "idea", "research"]);
    }

    #[test]
    fn task_type_config_normalization_repairs_hand_edits() {
        let dir = crate::test_support::tempdir();
        std::fs::create_dir_all(dir.path().join("tasks")).unwrap();
        std::fs::write(
            dir.path().join("tasks/.maham.yaml"),
            "version: 1\n\
             task_types:\n\
             \x20 - id: \" Bug \"\n\
             \x20   name: \" Bug \"\n\
             \x20   color: \"#12abef\"\n\
             \x20   icon: \"rocket\"\n\
             \x20 - id: \"\"\n\
             \x20   name: \"Missing id\"\n\
             \x20 - id: \"bug\"\n\
             \x20   name: \"Duplicate bug\"\n",
        )
        .unwrap();

        let mut engine = Engine::new();
        engine.open_workspace(dir.path().to_path_buf()).unwrap();
        let types: Vec<(String, String, String, String)> = engine
            .config()
            .task_types
            .iter()
            .map(|task_type| {
                (
                    task_type.id.clone(),
                    task_type.name.clone(),
                    task_type.color.clone(),
                    task_type.icon.clone(),
                )
            })
            .collect();
        assert_eq!(
            types,
            [
                (
                    "task".to_owned(),
                    "Task".to_owned(),
                    "#7B68EE".to_owned(),
                    "list".to_owned()
                ),
                (
                    "bug".to_owned(),
                    "Bug".to_owned(),
                    "#12ABEF".to_owned(),
                    "list".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn empty_task_type_config_falls_back_to_defaults() {
        let dir = crate::test_support::tempdir();
        std::fs::create_dir_all(dir.path().join("tasks")).unwrap();
        std::fs::write(
            dir.path().join("tasks/.maham.yaml"),
            "version: 1\ntask_types: []\n",
        )
        .unwrap();

        let mut engine = Engine::new();
        engine.open_workspace(dir.path().to_path_buf()).unwrap();
        assert_eq!(
            engine.config().task_types,
            crate::view::default_task_types()
        );
    }

    #[test]
    fn people_registry_renames_and_clears_assignments() {
        let (mut engine, dir) = engine_with_temp_workspace();
        assert_eq!(engine.people().len(), 1);
        assert_eq!(engine.people()[0].name, "You");

        engine
            .execute(Command::AddPerson {
                name: "Layla".to_owned(),
                email: "layla@example.com".to_owned(),
                title: "Designer".to_owned(),
                color: "#B36BFF".to_owned(),
            })
            .unwrap();
        let person = engine
            .people()
            .iter()
            .find(|person| person.name == "Layla")
            .cloned()
            .unwrap();
        let person_id = person.id.clone();

        let key = engine
            .execute(Command::CreateTask {
                title: "Review the design".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    assignees: Some(vec!["layla".to_owned()]),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().assignees,
            vec!["layla".to_owned()]
        );

        engine
            .execute(Command::UpdatePerson {
                id: person.id.clone(),
                name: "Layla Haddad".to_owned(),
                email: person.email.clone(),
                title: person.title.clone(),
                color: person.color.clone(),
            })
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().assignees,
            vec!["Layla Haddad".to_owned()]
        );
        let file = std::fs::read_to_string(dir.path().join("tasks").join(format!("{key}.md")));
        assert!(file.unwrap().contains("Layla Haddad"));

        engine
            .execute(Command::AddComment {
                key: key.clone(),
                body: "Please review the spacing".to_owned(),
            })
            .unwrap();
        let comment_id = engine.task(&key).unwrap().comments[0].id.clone();
        engine
            .execute(Command::AssignComment {
                key: key.clone(),
                comment: comment_id,
                assignee: Some("Layla Haddad".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::UpdatePerson {
                id: person.id.clone(),
                name: "Layla H.".to_owned(),
                email: person.email.clone(),
                title: person.title.clone(),
                color: person.color.clone(),
            })
            .unwrap();
        assert_eq!(
            engine.task(&key).unwrap().comments[0]
                .assigned_to
                .as_deref(),
            Some("Layla H.")
        );
        assert_eq!(
            engine.task(&key).unwrap().assignees,
            vec!["Layla H.".to_owned()]
        );

        engine
            .execute(Command::DeletePerson {
                id: person_id.clone(),
            })
            .unwrap();
        assert!(engine.task(&key).unwrap().assignees.is_empty());
        assert_eq!(engine.task(&key).unwrap().comments[0].assigned_to, None);
        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        assert!(!reopened
            .people()
            .iter()
            .any(|candidate| candidate.id == person_id));
        assert_eq!(reopened.people()[0].name, "You");
        assert_eq!(reopened.task(&key).unwrap().comments[0].assigned_to, None);
    }

    #[test]
    fn deactivating_a_person_keeps_task_names_and_persists() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddPerson {
                name: "Layla".to_owned(),
                email: "layla@example.com".to_owned(),
                title: "Designer".to_owned(),
                color: "#B36BFF".to_owned(),
            })
            .unwrap();
        let id = engine
            .people()
            .iter()
            .find(|person| person.name == "Layla")
            .map(|person| person.id.clone())
            .expect("person was added");
        let key = engine
            .execute(Command::CreateTask {
                title: "Review the design".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    assignees: Some(vec!["Layla".to_owned()]),
                    ..Default::default()
                },
            })
            .unwrap();

        engine
            .execute(Command::SetPersonActive {
                id: id.clone(),
                active: false,
            })
            .unwrap();
        let person = engine
            .people()
            .iter()
            .find(|person| person.id == id)
            .expect("person stays in the registry");
        assert!(!person.active);
        assert!(!engine.assignees().iter().any(|name| name == "Layla"));
        assert!(engine.all_assignees().iter().any(|name| name == "Layla"));
        assert_eq!(
            engine.task(&key).unwrap().assignees,
            vec!["Layla".to_owned()]
        );

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let person = reopened
            .people()
            .iter()
            .find(|person| person.id == id)
            .expect("person survives reload");
        assert!(!person.active);
        assert_eq!(
            reopened.task(&key).unwrap().assignees,
            vec!["Layla".to_owned()]
        );

        reopened
            .execute(Command::SetPersonActive {
                id: id.clone(),
                active: true,
            })
            .unwrap();
        assert!(reopened
            .people()
            .iter()
            .find(|person| person.id == id)
            .is_some_and(|person| person.active));
        assert!(reopened.assignees().iter().any(|name| name == "Layla"));

        let mut reopened_again = Engine::new();
        reopened_again
            .open_workspace(dir.path().to_path_buf())
            .unwrap();
        assert!(reopened_again
            .people()
            .iter()
            .find(|person| person.id == id)
            .is_some_and(|person| person.active));
    }

    #[test]
    fn adds_and_deletes_comments() {
        let mut engine = Engine::sample();
        let key = engine.tasks()[0].key();
        engine
            .execute(Command::AddComment {
                key: key.clone(),
                body: "Looks good to me".to_owned(),
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.comments.len(), 1);
        let comment = task.comments[0].id.clone();
        assert_eq!(task.comments[0].author, "You");

        engine
            .execute(Command::DeleteComment {
                key: key.clone(),
                comment,
            })
            .unwrap();
        assert!(engine.task(&key).unwrap().comments.is_empty());
    }

    #[test]
    fn tracks_time_with_one_running_timer() {
        let mut engine = Engine::sample();
        let first = engine.tasks()[0].key();
        let second = engine.tasks()[1].key();

        engine
            .execute(Command::StartTimer { key: first.clone() })
            .unwrap();
        assert_eq!(
            engine.running_timer().map(|(task, _)| task.key()),
            Some(first.clone())
        );

        // Starting another timer stops the first one.
        engine
            .execute(Command::StartTimer {
                key: second.clone(),
            })
            .unwrap();
        assert!(engine.task(&first).unwrap().running_time_entry().is_none());
        assert_eq!(
            engine.running_timer().map(|(task, _)| task.key()),
            Some(second.clone())
        );

        engine
            .execute(Command::StopTimer {
                key: second.clone(),
            })
            .unwrap();
        assert!(engine.running_timer().is_none());

        let start = Utc::now() - chrono::Duration::hours(2);
        engine
            .execute(Command::AddTimeEntry {
                key: second.clone(),
                start,
                duration: 5400,
                description: "Review".to_owned(),
                billable: true,
                tags: vec!["billable".to_owned()],
            })
            .unwrap();
        let task = engine.task(&second).unwrap();
        assert_eq!(task.time_entries.len(), 2);
        assert!(task.time_entries.iter().any(|entry| entry.billable));
        assert!(task.tracked_seconds() >= 5400);

        let manual = task.time_entries[1].id.clone();
        engine
            .execute(Command::UpdateTimeEntry {
                key: second.clone(),
                entry: manual.clone(),
                start,
                duration: 3600,
                description: "Reviewed".to_owned(),
                billable: false,
                tags: Vec::new(),
            })
            .unwrap();
        let task = engine.task(&second).unwrap();
        assert_eq!(task.time_entries[1].duration, 3600);
        assert_eq!(task.time_entries[1].description, "Reviewed");

        engine
            .execute(Command::DeleteTimeEntry {
                key: second.clone(),
                entry: manual,
            })
            .unwrap();
        assert_eq!(engine.task(&second).unwrap().time_entries.len(), 1);

        engine
            .execute(Command::UpdateTask {
                key: second.clone(),
                patch: TaskPatch {
                    time_estimate: Some(Some(7200)),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(engine.task(&second).unwrap().time_estimate, Some(7200));
    }

    #[test]
    fn rolls_up_subtask_time() {
        let mut engine = Engine::sample();
        let parent = engine.tasks()[0].key();
        let child = engine
            .execute(Command::CreateTask {
                title: "Child work".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::SetTaskParent {
                key: child.clone(),
                parent: Some(parent.clone()),
            })
            .unwrap();
        engine
            .execute(Command::AddTimeEntry {
                key: child.clone(),
                start: Utc::now() - chrono::Duration::minutes(30),
                duration: 1800,
                description: "Child time".to_owned(),
                billable: false,
                tags: Vec::new(),
            })
            .unwrap();
        assert!(engine.tracked_seconds_with_subtasks(&parent) >= 1800);
        assert_eq!(engine.tracked_seconds_with_subtasks(&child), 1800);
    }

    #[test]
    fn threads_reactions_and_resolution() {
        let mut engine = Engine::sample();
        let key = engine.tasks()[0].key();
        engine
            .execute(Command::AddComment {
                key: key.clone(),
                body: "Parent".to_owned(),
            })
            .unwrap();
        let parent = engine.task(&key).unwrap().comments[0].id.clone();
        engine
            .execute(Command::AddReply {
                key: key.clone(),
                parent: parent.clone(),
                body: "Reply".to_owned(),
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.comments.len(), 2);
        assert_eq!(task.comments[1].parent.as_deref(), Some(parent.as_str()));

        engine
            .execute(Command::ToggleCommentReaction {
                key: key.clone(),
                comment: parent.clone(),
                emoji: "👍".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::ToggleCommentReaction {
                key: key.clone(),
                comment: parent.clone(),
                emoji: "👍".to_owned(),
            })
            .unwrap();
        assert!(engine.task(&key).unwrap().comments[0].reactions.is_empty());

        engine
            .execute(Command::EditComment {
                key: key.clone(),
                comment: parent.clone(),
                body: "Edited parent".to_owned(),
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.comments[0].body, "Edited parent");
        assert!(task.comments[0].edited_at.is_some());

        engine
            .execute(Command::AssignComment {
                key: key.clone(),
                comment: parent.clone(),
                assignee: Some("You".to_owned()),
            })
            .unwrap();
        engine
            .execute(Command::ResolveComment {
                key: key.clone(),
                comment: parent.clone(),
                resolved: true,
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.comments[0].assigned_to.as_deref(), Some("You"));
        assert!(task.comments[0].resolved);

        engine
            .execute(Command::DeleteComment {
                key: key.clone(),
                comment: parent,
            })
            .unwrap();
        assert!(engine.task(&key).unwrap().comments.is_empty());
    }

    #[test]
    fn sorts_by_custom_field_and_keeps_missing_values_last() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddField {
                field: crate::view::FieldSpec {
                    name: "Score".to_owned(),
                    kind: FieldKind::Number,
                    ..Default::default()
                },
            })
            .unwrap();
        let field_id = engine.fields()[0].id.clone();
        let column = crate::view::column_id_for_field(&field_id);

        let low = engine
            .execute(Command::CreateTask {
                title: "Low".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let high = engine
            .execute(Command::CreateTask {
                title: "High".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        let missing = engine
            .execute(Command::CreateTask {
                title: "Missing".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();

        for (key, score) in [(&low, 1.0), (&high, 9.0)] {
            engine
                .execute(Command::SetTaskField {
                    key: key.clone(),
                    field: field_id.clone(),
                    value: Some(FieldValue::Number(score)),
                })
                .unwrap();
        }

        engine
            .execute(Command::SetSort {
                column: Some(column.clone()),
                descending: false,
                then_by: Vec::new(),
            })
            .unwrap();
        let titles: Vec<String> = engine
            .visible_tasks()
            .iter()
            .map(|task| task.title.clone())
            .collect();
        assert_eq!(titles, vec!["Low", "High", "Missing"]);

        engine
            .execute(Command::SetSort {
                column: Some(column),
                descending: true,
                then_by: Vec::new(),
            })
            .unwrap();
        let titles: Vec<String> = engine
            .visible_tasks()
            .iter()
            .map(|task| task.title.clone())
            .collect();
        assert_eq!(titles, vec!["High", "Low", "Missing"]);
        assert!(engine.task(&missing).is_some());
    }

    #[test]
    fn deleting_a_field_clears_values_and_columns() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Clear me".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::AddField {
                field: crate::view::FieldSpec {
                    name: "Estimate".to_owned(),
                    kind: FieldKind::Number,
                    ..Default::default()
                },
            })
            .unwrap();
        let field_id = engine.fields()[0].id.clone();
        engine
            .execute(Command::SetTaskField {
                key: key.clone(),
                field: field_id.clone(),
                value: Some(FieldValue::Number(3.0)),
            })
            .unwrap();

        engine
            .execute(Command::DeleteField {
                id: field_id.clone(),
            })
            .unwrap();
        assert!(engine.fields().is_empty());
        assert!(engine.task(&key).unwrap().field(&field_id).is_none());
        assert!(engine
            .config()
            .column(&crate::view::column_id_for_field(&field_id))
            .is_none());

        let task_file =
            std::fs::read_to_string(dir.path().join("tasks").join(format!("{key}.md"))).unwrap();
        assert!(!task_file.contains("fields:\n"));
        let config = std::fs::read_to_string(dir.path().join("tasks/.maham.yaml")).unwrap();
        assert!(!config.contains("field:estimate"));
    }

    #[test]
    fn custom_statuses_resolve_and_survive_reload() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::AddStatus {
                space: None,
                name: "In review".to_owned(),
                color: "#B36BFF".to_owned(),
                kind: Status::InProgress,
            })
            .unwrap();
        let review = engine
            .config()
            .statuses
            .iter()
            .find(|status| status.name == "In review")
            .cloned()
            .unwrap();
        assert_eq!(review.id, "in-review");

        let key = engine
            .execute(Command::CreateTask {
                title: "Review the build".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some("In review".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.status, "in-review");
        assert_eq!(task.status_kind, Status::InProgress);
        assert_eq!(task.status_name, "In review");
        assert_eq!(task.status_color, "#B36BFF");

        let file = std::fs::read_to_string(dir.path().join("tasks").join(format!("{key}.md")));
        assert!(file.unwrap().contains("status: \"in-review\""));

        let mut reopened = Engine::new();
        reopened.open_workspace(dir.path().to_path_buf()).unwrap();
        let task = reopened.task(&key).unwrap();
        assert_eq!(task.status_name, "In review");
        assert_eq!(task.status_color, "#B36BFF");
        reopened
            .execute(Command::SetStatusFilter {
                status: Some("in-review".to_owned()),
            })
            .unwrap();
        assert_eq!(reopened.visible_tasks().len(), 1);
        assert_eq!(reopened.visible_tasks()[0].key(), key);
        reopened
            .execute(Command::SetStatusFilter { status: None })
            .unwrap();
        reopened
            .execute(Command::ToggleStatus { key: key.clone() })
            .unwrap();
        assert_eq!(reopened.task(&key).unwrap().status, "done");
        reopened
            .execute(Command::ToggleStatus { key: key.clone() })
            .unwrap();
        assert_eq!(reopened.task(&key).unwrap().status, "todo");

        reopened
            .execute(Command::DeleteStatus {
                space: None,
                id: review.id.clone(),
            })
            .unwrap();
        let task = reopened.task(&key).unwrap();
        assert_eq!(task.status, "todo");
        assert_eq!(task.status_name, "To do");
    }

    #[test]
    fn bulk_status_maps_across_list_catalogues() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "S".to_owned(),
            })
            .unwrap();
        for name in ["A", "B"] {
            engine
                .execute(Command::CreateList {
                    space: "S".to_owned(),
                    folder: None,
                    name: name.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::SaveStatusTemplate {
                name: "Delivery".to_owned(),
                statuses: vec![
                    StatusDef {
                        id: "backlog".to_owned(),
                        name: "Backlog".to_owned(),
                        color: "#87909E".to_owned(),
                        kind: Status::Todo,
                        order: 0,
                        default: true,
                    },
                    StatusDef {
                        id: "review".to_owned(),
                        name: "Review".to_owned(),
                        color: "#B36BFF".to_owned(),
                        kind: Status::InProgress,
                        order: 1,
                        default: false,
                    },
                    StatusDef {
                        id: "shipped".to_owned(),
                        name: "Shipped".to_owned(),
                        color: "#2ECC71".to_owned(),
                        kind: Status::Done,
                        order: 2,
                        default: false,
                    },
                ],
            })
            .unwrap();
        let template = engine.config().status_templates[0].id.clone();
        engine
            .execute(Command::ApplyStatusTemplate {
                id: template,
                space: None,
                folder: None,
                list: Some("S/B".to_owned()),
            })
            .unwrap();
        let a = engine
            .execute(Command::CreateTask {
                title: "A task".to_owned(),
                list: Some("S/A".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let b = engine
            .execute(Command::CreateTask {
                title: "B task".to_owned(),
                list: Some("S/B".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::SetTasksStatus {
                keys: vec![a.clone(), b.clone()],
                status: "done".to_owned(),
                kind: Status::Done,
            })
            .unwrap();
        assert_eq!(engine.task(&a).unwrap().status, "done");
        assert_eq!(engine.task(&b).unwrap().status, "shipped");
        engine
            .execute(Command::SetTasksStatus {
                keys: vec![a.clone(), b.clone()],
                status: "in_progress".to_owned(),
                kind: Status::InProgress,
            })
            .unwrap();
        assert_eq!(engine.task(&a).unwrap().status, "in_progress");
        assert_eq!(engine.task(&b).unwrap().status, "review");
    }

    #[test]
    fn status_templates_save_apply_and_delete() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: None,
                name: "Projects".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Review me".to_owned(),
                list: Some("Work/Projects".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some("in_progress".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let template_statuses = vec![
            StatusDef {
                id: "backlog".to_owned(),
                name: "Backlog".to_owned(),
                color: "#87909E".to_owned(),
                kind: Status::Todo,
                order: 0,
                default: true,
            },
            StatusDef {
                id: "review".to_owned(),
                name: "Review".to_owned(),
                color: "#B36BFF".to_owned(),
                kind: Status::InProgress,
                order: 1,
                default: false,
            },
            StatusDef {
                id: "shipped".to_owned(),
                name: "Shipped".to_owned(),
                color: "#2ECC71".to_owned(),
                kind: Status::Done,
                order: 2,
                default: false,
            },
        ];
        engine
            .execute(Command::SaveStatusTemplate {
                name: "Delivery".to_owned(),
                statuses: template_statuses,
            })
            .unwrap();
        let template = engine
            .config()
            .status_templates
            .iter()
            .find(|template| template.name == "Delivery")
            .unwrap()
            .clone();
        assert_eq!(template.statuses.len(), 3);

        engine
            .execute(Command::ApplyStatusTemplate {
                id: template.id.clone(),
                space: Some("Work".to_owned()),
                folder: None,
                list: None,
            })
            .unwrap();
        assert_eq!(
            engine
                .config()
                .statuses_for_space("Work")
                .iter()
                .map(|status| status.id.as_str())
                .collect::<Vec<_>>(),
            vec!["backlog", "review", "shipped"]
        );
        assert_eq!(engine.task(&key).unwrap().status, "review");
        assert_eq!(engine.task(&key).unwrap().status_name, "Review");

        engine
            .execute(Command::DeleteStatusTemplate {
                id: template.id.clone(),
            })
            .unwrap();
        assert!(engine.config().status_templates.is_empty());
        assert!(engine
            .execute(Command::ApplyStatusTemplate {
                id: template.id,
                space: Some("Work".to_owned()),
                folder: None,
                list: None,
            })
            .is_err());
    }

    #[test]
    fn space_statuses_override_and_inherit() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        assert!(engine
            .execute(Command::AddStatus {
                space: Some("Ghost".to_owned()),
                name: "Blocked".to_owned(),
                color: "#E5484D".to_owned(),
                kind: Status::Todo,
            })
            .is_err());
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: None,
                name: "Projects".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::AddStatus {
                space: Some("Work".to_owned()),
                name: "Review".to_owned(),
                color: "#B36BFF".to_owned(),
                kind: Status::InProgress,
            })
            .unwrap();

        engine
            .execute(Command::CreateTask {
                title: "Scoped task".to_owned(),
                list: Some("Work/Projects".to_owned()),
            })
            .unwrap();
        let key = engine
            .tasks()
            .iter()
            .find(|task| task.title == "Scoped task")
            .unwrap()
            .key();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some("Review".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.status, "review");
        assert_eq!(task.status_name, "Review");
        assert_eq!(task.status_color, "#B36BFF");

        let inbox = engine
            .execute(Command::CreateTask {
                title: "Inbox task".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();
        assert!(engine
            .execute(Command::UpdateTask {
                key: inbox,
                patch: TaskPatch {
                    status: Some("Review".to_owned()),
                    ..Default::default()
                },
            })
            .is_err());

        engine
            .execute(Command::RenameSpace {
                from: "Work".to_owned(),
                to: "Team".to_owned(),
            })
            .unwrap();
        let key = engine
            .tasks()
            .iter()
            .find(|task| task.title == "Scoped task")
            .unwrap()
            .key();
        assert!(key.starts_with("Team/Projects/"));
        let task = engine.task(&key).unwrap();
        assert_eq!(task.status_name, "Review");
        assert_eq!(task.status_color, "#B36BFF");

        engine
            .execute(Command::ResetStatuses {
                space: "Team".to_owned(),
            })
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.status, "in_progress");
        assert_eq!(task.status_name, "In progress");
    }

    #[test]
    fn folder_statuses_override_and_inherit() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateSpace {
                name: "Work".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::CreateFolder {
                space: "Work".to_owned(),
                name: "Website".to_owned(),
            })
            .unwrap();
        for name in ["Design", "Marketing"] {
            engine
                .execute(Command::CreateList {
                    space: "Work".to_owned(),
                    folder: Some("Website".to_owned()),
                    name: name.to_owned(),
                })
                .unwrap();
        }
        engine
            .execute(Command::CreateList {
                space: "Work".to_owned(),
                folder: None,
                name: "General".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::AddFolderStatus {
                folder: "Work/Website".to_owned(),
                name: "Review".to_owned(),
                color: "#B36BFF".to_owned(),
                kind: Status::InProgress,
            })
            .unwrap();
        assert!(engine.config().folder_statuses.contains_key("Work/Website"));
        let key = engine
            .execute(Command::CreateTask {
                title: "Folder task".to_owned(),
                list: Some("Work/Website/Design".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::UpdateTask {
                key: key.clone(),
                patch: TaskPatch {
                    status: Some("Review".to_owned()),
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().status_name, "Review");

        let general = engine
            .execute(Command::CreateTask {
                title: "General task".to_owned(),
                list: Some("Work/General".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        assert!(engine
            .execute(Command::UpdateTask {
                key: general,
                patch: TaskPatch {
                    status: Some("Review".to_owned()),
                    ..Default::default()
                },
            })
            .is_err());

        engine
            .execute(Command::RenameFolder {
                from: "Work/Website".to_owned(),
                to: "Site".to_owned(),
            })
            .unwrap();
        assert!(!engine.config().folder_statuses.contains_key("Work/Website"));
        assert!(engine.config().folder_statuses.contains_key("Work/Site"));
        let key = engine
            .tasks()
            .iter()
            .find(|task| task.title == "Folder task")
            .unwrap()
            .key();
        assert_eq!(engine.task(&key).unwrap().status_name, "Review");

        engine
            .execute(Command::ResetFolderStatuses {
                folder: "Work/Site".to_owned(),
            })
            .unwrap();
        assert!(!engine.config().folder_statuses.contains_key("Work/Site"));
        let task = engine.task(&key).unwrap();
        assert_eq!(task.status, "in_progress");
        assert_eq!(task.status_name, "In progress");

        engine
            .execute(Command::CreateFolder {
                space: "Work".to_owned(),
                name: "Empty".to_owned(),
            })
            .unwrap();
        engine
            .execute(Command::AddFolderStatus {
                folder: "Work/Empty".to_owned(),
                name: "Blocked".to_owned(),
                color: "#E5484D".to_owned(),
                kind: Status::Todo,
            })
            .unwrap();
        engine
            .execute(Command::DeleteFolder {
                name: "Work/Empty".to_owned(),
            })
            .unwrap();
        assert!(!engine.config().folder_statuses.contains_key("Work/Empty"));
    }

    #[test]
    fn creates_and_lists_backups_through_commands() {
        let (mut engine, dir) = engine_with_temp_workspace();
        let key = engine
            .execute(Command::CreateTask {
                title: "Back up this task".to_owned(),
                list: None,
            })
            .unwrap()
            .created
            .unwrap();

        let outcome = engine.execute(Command::CreateBackup).unwrap();
        assert!(outcome
            .notice
            .as_deref()
            .is_some_and(|notice| notice.starts_with("Backup ")));
        let backups = engine.backups().unwrap();
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].task_count, 1);
        let id = key.rsplit('/').next().unwrap();
        assert!(backups[0]
            .path
            .join("tasks")
            .join(format!("{id}.md"))
            .is_file());
        assert_eq!(
            engine.default_backup_dir().unwrap(),
            std::fs::canonicalize(dir.path())
                .unwrap()
                .join(".maham-backups")
        );
    }

    #[test]
    fn exports_tasks_through_commands() {
        let (mut engine, dir) = engine_with_temp_workspace();
        engine
            .execute(Command::CreateTask {
                title: "Quarterly, review".to_owned(),
                list: None,
            })
            .unwrap();
        let destination = dir.path().join("export");
        let outcome = engine
            .execute(Command::ExportTasks {
                destination: destination.clone(),
                format: ExportFormat::Json,
            })
            .unwrap();
        assert!(outcome
            .notice
            .as_deref()
            .is_some_and(|notice| notice.starts_with("Exported 1 tasks to maham-tasks-")));
        let files: Vec<_> = std::fs::read_dir(&destination)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        assert_eq!(files.len(), 1);
        let raw = std::fs::read_to_string(&files[0]).unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["title"], "Quarterly, review");
    }
}
