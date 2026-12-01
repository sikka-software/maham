//! Maham's headless engine.
//!
//! This crate owns the domain model, Markdown persistence, command dispatch,
//! and background Git sync. It deliberately has **no UI dependencies**, so the
//! exact same engine powers the desktop app and the browser build.

pub mod command;
pub mod engine;
pub mod error;
pub mod filter;
pub mod git;
pub mod markdown;
pub mod model;
pub mod store;
pub mod view;

#[cfg(test)]
mod test_support;

pub use command::{Command, Outcome};
pub use engine::{Engine, Theme, WorkspaceInfo};
pub use error::EngineError;
pub use filter::{Counts, Filter, ListFilter};
pub use git::{GitRepoInfo, GitService, GitStatus, SyncReport};
pub use markdown::{parse_task, serialize_task, MarkdownError};
pub use model::{
    is_valid_list_name, is_valid_task_id, normalize_tags, slugify, split_task_key, task_id_for,
    task_key, title_from_id, Comment, FieldValue, Priority, Status, Task, TaskId, TaskKey,
    TaskPatch,
};
#[cfg(not(target_arch = "wasm32"))]
pub use store::FsTaskStore;
pub use store::{MemoryTaskStore, StoreError, StoreKind, TaskStore};
pub use view::{
    column_id_for_field, field_id_from_column, is_builtin_column, next_field_id, ColumnConfig,
    FieldDef, FieldKind, SortSpec, WorkspaceConfig, COL_ASSIGNEE, COL_COMMENTS, COL_CREATED_AT,
    COL_DUE_DATE, COL_LIST, COL_PRIORITY, COL_STATUS, COL_TAGS, COL_TITLE,
};
