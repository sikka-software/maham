use crate::store::StoreError;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("No workspace is open")]
    NoWorkspace,
    #[error("Task '{0}' was not found")]
    TaskNotFound(String),
    #[error("Checklist '{0}' was not found")]
    ChecklistNotFound(String),
    #[error("Checklist item '{0}' was not found")]
    ChecklistItemNotFound(String),
    #[error("A task cannot depend on itself")]
    SelfDependency,
    #[error("This dependency would create a cycle through '{0}'")]
    DependencyCycle(String),
    #[error("{0}")]
    InvalidTask(String),
    #[error("{0}")]
    InvalidList(String),
    #[error("{0}")]
    InvalidField(String),
    #[error("{0}")]
    InvalidStatus(String),
    #[error("{0}")]
    InvalidTaskType(String),
    #[error("{0}")]
    InvalidTag(String),
    #[error("{0}")]
    InvalidView(String),
    #[error("List '{0}' was not found")]
    ListNotFound(String),
    #[error("A list named '{0}' already exists")]
    ListExists(String),
    #[error("Storage error: {0}")]
    Store(#[from] StoreError),
    #[error("Git sync is unavailable: {0}")]
    GitUnavailable(String),
    #[error("This action is not available in the web build")]
    UnsupportedOnWeb,
}

impl EngineError {
    /// True when the operating system rejected filesystem access.
    pub fn is_permission_denied(&self) -> bool {
        matches!(
            self,
            EngineError::Store(StoreError::Io { source, .. })
                if source.kind() == std::io::ErrorKind::PermissionDenied
        )
    }
}
