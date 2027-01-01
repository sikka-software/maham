//! Maham's headless engine.
//!
//! This crate owns the domain model, Markdown persistence, command dispatch,
//! and background Git sync. It deliberately has **no UI dependencies**, so the
//! exact same engine powers the desktop app and the browser build.

pub mod audit;
pub mod backup;
pub mod command;
pub mod date_range;
#[cfg(not(target_arch = "wasm32"))]
mod doc_history;
pub mod engine;
pub mod error;
pub mod filter;
pub mod formula;
pub mod git;
pub mod location;
pub mod markdown;
pub mod model;
pub mod rollup;
pub mod search;
pub mod store;
pub mod view;

#[cfg(test)]
mod test_support;

pub use audit::{AuditEntry, AuditFilter, AuditStatus, MAX_AUDIT_ENTRIES};
pub use backup::{BackupInfo, ExportFormat, ImportFormat};
pub use command::{Command, Outcome};
pub use date_range::{DateRangeError, DateRangeValue};
pub use engine::{AttachmentUsage, AttachmentUsageFile, Engine, Theme, WorkspaceInfo};
pub use error::EngineError;
pub use filter::{
    conditions_and_groups_match, conditions_match, query_tasks, Counts, DueFilter, Filter,
    FilterCondition, ListFilter, QuerySort, TaskQuery,
};
pub use formula::{
    evaluate as evaluate_formula, references as formula_references, validate as validate_formula,
    FormulaError,
};
pub use git::{GitRepoInfo, GitService, GitStatus, SyncReport};
pub use location::{field_display as location_display, LocationError, LocationValue};
pub use markdown::{parse_doc, parse_task, serialize_doc, serialize_task, MarkdownError};
pub use model::{
    canonical_status_key, comment_mentions_person, day_delta, default_status_id, doc_copy_title,
    doc_id_for, format_duration, format_rank, is_valid_list_key, is_valid_list_name,
    is_valid_task_id, list_folder, list_key, list_key_in, list_name, list_space, list_subfolder,
    normalize_assignee_estimates, normalize_assignee_points, normalize_assignees, normalize_tags,
    parse_duration, resolved_field_value, shift_date, slugify, split_list_key, split_task_key,
    task_id_for, task_key, title_from_id, ActivityEntry, AssigneeEstimate, AssigneePoints,
    Attachment, Automation, AutomationAction, AutomationCondition, AutomationRun,
    AutomationTrigger, ChatChannel, ChatMessage, Checklist, ChecklistItem, Comment,
    CompletionWarnings, Doc, DocExportFormat, DocKind, DocPatch, DocTemplate, DocVersion,
    DocVersionContent, DuplicateOptions, FieldValue, Form, FormField, FormSubmission, Goal,
    GoalPatch, GoalTarget, GoalTargetKind, GoalUpdate, MergeOptions, PendingAutomationRun, Person,
    PersonalReminder, Priority, Reaction, Recurrence, RecurrenceFrequency, Reminder, Sprint,
    SprintReport, Status, StatusDef, StatusTemplate, Task, TaskId, TaskKey, TaskPatch,
    TaskTemplate, TaskTypeDef, TimeEntry, TrashEntry, Whiteboard, WhiteboardEdge, WhiteboardNode,
    WhiteboardNodeKind, MAX_AUTOMATION_ACTIONS, MAX_AUTOMATION_CONDITIONS, MAX_PENDING_AUTOMATIONS,
    TASK_TYPE_ICONS, WEEKDAY_LONG, WEEKDAY_SHORT,
};
pub use rollup::{
    direct_subtask_rollup, estimate_with_subtasks, nested_subtask_rollup, parent_breadcrumb,
    points_with_subtasks, tracked_seconds_with_subtasks, BreadcrumbEntry, ParentBreadcrumb,
    SubtaskRollup,
};
pub use search::{search_workspace, SearchFilters, SearchHit, SearchKind, SearchResults};
#[cfg(not(target_arch = "wasm32"))]
pub use store::FsTaskStore;
pub use store::{MemoryTaskStore, StoreError, StoreKind, TaskStore};
pub use view::{
    column_id_for_field, default_views, field_id_from_column, is_builtin_column, next_field_id,
    next_view_id, next_view_name, ChecklistTemplate, ColumnConfig, FieldDef, FieldKind, FieldSpec,
    FolderMeta, FolderTemplate, ListMeta, ListTemplate, SavedFilter, SortSpec, SpaceMeta,
    SpaceTemplate, ViewConfig, ViewKind, ViewSettings, WorkspaceConfig, COL_ASSIGNEE,
    COL_CLOSED_AT, COL_COMMENTS, COL_CREATED_AT, COL_CREATED_BY, COL_CUSTOM_ID, COL_DUE_DATE,
    COL_LIST, COL_PRIORITY, COL_RANK, COL_SPRINT_POINTS, COL_STATUS, COL_TAGS, COL_TASK_TYPE,
    COL_TIME_ESTIMATE, COL_TITLE, COL_TRACKED_TIME, COL_UPDATED_AT, COL_WATCHERS,
};
