//! Maham's headless engine.
//!
//! This crate owns the domain model, Markdown persistence, command dispatch,
//! and background Git sync. It deliberately has **no UI dependencies**, so the
//! exact same engine powers the desktop app and the browser build.

pub mod audit;
pub mod backup;
pub mod command;
#[cfg(not(target_arch = "wasm32"))]
mod doc_history;
pub mod engine;
pub mod error;
pub mod filter;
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
pub use backup::{BackupInfo, ExportFormat};
pub use command::{Command, Outcome};
pub use engine::{AttachmentUsage, AttachmentUsageFile, Engine, Theme, WorkspaceInfo};
pub use error::EngineError;
pub use filter::{Counts, DueFilter, Filter, ListFilter};
pub use git::{GitRepoInfo, GitService, GitStatus, SyncReport};
pub use location::{field_display as location_display, LocationError, LocationValue};
pub use markdown::{parse_doc, parse_task, serialize_doc, serialize_task, MarkdownError};
pub use model::{
    canonical_status_key, day_delta, default_status_id, doc_copy_title, doc_id_for,
    format_duration, is_valid_list_key, is_valid_list_name, is_valid_task_id, list_folder,
    list_key, list_key_in, list_name, list_space, list_subfolder, normalize_assignees,
    normalize_tags, parse_duration, shift_date, slugify, split_list_key, split_task_key,
    task_id_for, task_key, title_from_id, ActivityEntry, Attachment, Automation, AutomationAction,
    AutomationRun, AutomationTrigger, Checklist, ChecklistItem, Comment, CompletionWarnings, Doc,
    DocExportFormat, DocPatch, DocTemplate, DocVersion, DocVersionContent, DuplicateOptions,
    FieldValue, Goal, GoalPatch, GoalTarget, GoalTargetKind, GoalUpdate, MergeOptions, Person,
    Priority, Reaction, Recurrence, RecurrenceFrequency, Reminder, Status, StatusDef,
    StatusTemplate, Task, TaskId, TaskKey, TaskPatch, TaskTemplate, TaskTypeDef, TimeEntry,
    TrashEntry, Whiteboard, WhiteboardEdge, WhiteboardNode, WhiteboardNodeKind, TASK_TYPE_ICONS,
};
pub use rollup::{
    direct_subtask_rollup, nested_subtask_rollup, parent_breadcrumb, BreadcrumbEntry,
    ParentBreadcrumb, SubtaskRollup,
};
pub use search::{search_workspace, SearchFilters, SearchHit, SearchKind, SearchResults};
#[cfg(not(target_arch = "wasm32"))]
pub use store::FsTaskStore;
pub use store::{MemoryTaskStore, StoreError, StoreKind, TaskStore};
pub use view::{
    column_id_for_field, default_views, field_id_from_column, is_builtin_column, next_field_id,
    next_view_id, next_view_name, ChecklistTemplate, ColumnConfig, FieldDef, FieldKind, FieldSpec,
    FolderMeta, FolderTemplate, ListMeta, ListTemplate, SavedFilter, SortSpec, SpaceMeta,
    SpaceTemplate, ViewConfig, ViewKind, ViewSettings, WorkspaceConfig, COL_ASSIGNEE, COL_COMMENTS,
    COL_CREATED_AT, COL_DUE_DATE, COL_LIST, COL_PRIORITY, COL_STATUS, COL_TAGS, COL_TASK_TYPE,
    COL_TIME_ESTIMATE, COL_TITLE, COL_TRACKED_TIME, COL_WATCHERS,
};
