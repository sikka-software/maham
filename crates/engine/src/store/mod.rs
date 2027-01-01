//! Storage abstraction and implementations.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use crate::model::{Task, TrashEntry};
use crate::view::WorkspaceConfig;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod fs;
mod memory;

#[cfg(not(target_arch = "wasm32"))]
pub use fs::FsTaskStore;
pub use memory::MemoryTaskStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreKind {
    Filesystem,
    Memory,
    GitHub,
}

impl StoreKind {
    pub fn label(self) -> &'static str {
        match self {
            StoreKind::Filesystem => "Local folder",
            StoreKind::Memory => "In-browser demo",
            StoreKind::GitHub => "GitHub repository",
        }
    }
}

#[derive(Debug)]
pub enum StoreError {
    NotFound(String),
    TrashNotFound(String),
    TaskExists(String),
    InvalidId(String),
    InvalidList(String),
    InvalidSpace(String),
    SpaceNotFound(String),
    SpaceExists(String),
    SpaceNotEmpty(String),
    ListNotFound(String),
    ListExists(String),
    ListNotEmpty(String),
    FolderNotFound(String),
    FolderExists(String),
    FolderNotEmpty(String),
    Io {
        path: String,
        source: std::io::Error,
    },
    Parse {
        path: String,
        message: String,
    },
    Unsupported(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::NotFound(id) => write!(f, "task '{id}' was not found"),
            StoreError::TrashNotFound(id) => write!(f, "trash entry '{id}' was not found"),
            StoreError::TaskExists(path) => write!(f, "a task file already exists at {path}"),
            StoreError::InvalidId(id) => write!(f, "'{id}' is not a valid task id"),
            StoreError::InvalidList(name) => write!(f, "'{name}' is not a valid list name"),
            StoreError::InvalidSpace(name) => write!(f, "'{name}' is not a valid space name"),
            StoreError::SpaceNotFound(name) => write!(f, "space '{name}' was not found"),
            StoreError::SpaceExists(name) => write!(f, "a space named '{name}' already exists"),
            StoreError::SpaceNotEmpty(name) => write!(f, "space '{name}' still contains lists"),
            StoreError::ListNotFound(name) => write!(f, "list '{name}' was not found"),
            StoreError::ListExists(name) => write!(f, "a list named '{name}' already exists"),
            StoreError::ListNotEmpty(name) => {
                write!(
                    f,
                    "list '{name}' still contains files that Maham does not manage"
                )
            }
            StoreError::FolderNotFound(name) => write!(f, "folder '{name}' was not found"),
            StoreError::FolderExists(name) => write!(f, "a folder named '{name}' already exists"),
            StoreError::FolderNotEmpty(name) => write!(f, "folder '{name}' still contains lists"),
            StoreError::Io { path, source } => {
                write!(f, "could not access {path}: {source}")?;
                #[cfg(windows)]
                if source.kind() == std::io::ErrorKind::PermissionDenied {
                    write!(
                        f,
                        ". Windows denied write access. If Maham runs in a Low-integrity process, grant Low integrity Modify on the workspace tasks folder (icacls \"<tasks-folder>\" /setintegritylevel \"(OI)(CI)Low\") or run the write through a medium-integrity helper."
                    )?;
                }
                Ok(())
            }
            StoreError::Parse { path, message } => {
                write!(f, "could not parse {path}: {message}")
            }
            StoreError::Unsupported(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StoreError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl StoreError {
    pub(crate) fn io(path: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// Persistence boundary for tasks.
///
/// Implementations must not interpret domain rules; they only read and write
/// complete, already-validated [`Task`] values.
pub trait TaskStore: Send {
    fn kind(&self) -> StoreKind;
    /// Short human-readable workspace name, e.g. the folder name.
    fn label(&self) -> String;
    fn root(&self) -> Option<PathBuf>;
    fn list_tasks(&self) -> Result<Vec<Task>, StoreError>;
    fn read_task(&self, key: &str) -> Result<Task, StoreError>;
    fn write_task(&mut self, task: &Task) -> Result<(), StoreError>;
    /// Permanently removes a task file. User-facing deletion goes through
    /// [`TaskStore::trash_task`] instead.
    fn delete_task(&mut self, key: &str) -> Result<(), StoreError>;

    /// Moves a task file from `from_key` to the location implied by
    /// `task.list` and `task.id`. The caller is responsible for picking a
    /// non-colliding id.
    fn move_task(&mut self, from_key: &str, task: &Task) -> Result<(), StoreError>;

    /// Deleted tasks waiting in the workspace trash, newest first.
    fn list_trash(&self) -> Result<Vec<TrashEntry>, StoreError>;

    /// Moves a task file into the trash and writes `entry` as restore metadata.
    fn trash_task(&mut self, key: &str, entry: &TrashEntry) -> Result<(), StoreError>;

    /// Restores a trashed task file to `list`/`id`, recreating folders. The
    /// caller picks a non-colliding id; stores must never overwrite a live file.
    fn restore_trash(
        &mut self,
        entry: &TrashEntry,
        list: Option<&str>,
        id: &str,
    ) -> Result<(), StoreError>;

    /// Permanently removes one trashed task and its metadata.
    fn purge_trash(&mut self, trash_id: &str) -> Result<(), StoreError>;

    /// Permanently removes every trashed task and its metadata.
    fn empty_trash(&mut self) -> Result<(), StoreError>;

    /// Names of the spaces (top-level folders inside `tasks/`), sorted.
    fn list_spaces(&self) -> Result<Vec<String>, StoreError>;
    fn create_space(&mut self, name: &str) -> Result<(), StoreError>;
    fn rename_space(&mut self, from: &str, to: &str) -> Result<(), StoreError>;
    /// Removes an empty space folder. Callers delete or move its lists first.
    fn delete_space(&mut self, name: &str) -> Result<(), StoreError>;

    /// Names of archived spaces (kept outside the live space tree), sorted.
    /// Stores that cannot move whole space trees leave this empty.
    fn list_archived_spaces(&self) -> Result<Vec<String>, StoreError> {
        Ok(Vec::new())
    }
    /// Moves a whole space out of the live tree without deleting its files.
    fn archive_space(&mut self, _name: &str) -> Result<(), StoreError> {
        Err(StoreError::Unsupported(
            "Space archive is only available in the desktop app".to_owned(),
        ))
    }
    /// Moves an archived space back into the live tree.
    fn restore_space(&mut self, _name: &str) -> Result<(), StoreError> {
        Err(StoreError::Unsupported(
            "Space archive is only available in the desktop app".to_owned(),
        ))
    }

    /// Identities of archived lists, sorted for display.
    fn list_archived_lists(&self) -> Result<Vec<String>, StoreError> {
        Ok(Vec::new())
    }
    /// Hides one list, keeping its task files under the workspace archive.
    fn archive_list(&mut self, _list: &str) -> Result<(), StoreError> {
        Err(StoreError::Unsupported(
            "List archive is only available in the desktop app".to_owned(),
        ))
    }
    /// Moves an archived list back into its Space or Folder.
    fn restore_list(&mut self, _list: &str) -> Result<(), StoreError> {
        Err(StoreError::Unsupported(
            "List archive is only available in the desktop app".to_owned(),
        ))
    }

    /// Identities of the list folders (`Space/List` or `Space/Folder/List`),
    /// sorted for display.
    fn list_lists(&self) -> Result<Vec<String>, StoreError>;
    /// Creates a list folder. `list` is a `Space/List` or
    /// `Space/Folder/List` identity.
    fn create_list(&mut self, list: &str) -> Result<(), StoreError>;
    fn rename_list(&mut self, from: &str, to: &str) -> Result<(), StoreError>;
    /// Removes an empty list folder. Callers move tasks out first.
    fn delete_list(&mut self, list: &str) -> Result<(), StoreError>;

    /// Identities of folders (`Space/Folder`), sorted for display.
    fn list_folders(&self) -> Result<Vec<String>, StoreError>;
    /// Creates a folder inside an existing space.
    fn create_folder(&mut self, folder: &str) -> Result<(), StoreError>;
    fn rename_folder(&mut self, from: &str, to: &str) -> Result<(), StoreError>;
    /// Removes an empty folder. Callers delete or move its lists first.
    fn delete_folder(&mut self, folder: &str) -> Result<(), StoreError>;

    /// Identities of archived folders, sorted for display.
    fn list_archived_folders(&self) -> Result<Vec<String>, StoreError> {
        Ok(Vec::new())
    }
    /// Moves a whole folder and its lists out of the live tree.
    fn archive_folder(&mut self, _folder: &str) -> Result<(), StoreError> {
        Err(StoreError::Unsupported(
            "Folder archive is only available in the desktop app".to_owned(),
        ))
    }
    /// Moves an archived folder back into its Space.
    fn restore_folder(&mut self, _folder: &str) -> Result<(), StoreError> {
        Err(StoreError::Unsupported(
            "Folder archive is only available in the desktop app".to_owned(),
        ))
    }

    /// Loads the workspace's custom fields and list-view configuration.
    ///
    /// Stores without a persistent configuration return the defaults.
    fn load_config(&self) -> Result<WorkspaceConfig, StoreError> {
        Ok(WorkspaceConfig::default())
    }

    /// Persists the workspace's custom fields and list-view configuration.
    fn save_config(&mut self, _config: &WorkspaceConfig) -> Result<(), StoreError> {
        Ok(())
    }

    /// Hands the engine a channel that fires when files change externally.
    /// Returns `None` for stores without an external change source.
    fn take_watch_events(&mut self) -> Option<Receiver<()>> {
        None
    }

    /// Stores attachment bytes and returns a path relative to `tasks/`.
    fn save_asset(&mut self, _name: &str, _bytes: &[u8]) -> Result<String, StoreError> {
        Err(StoreError::Unsupported(
            "This store does not support attachments".to_owned(),
        ))
    }

    fn read_asset(&self, _path: &str) -> Result<Vec<u8>, StoreError> {
        Err(StoreError::Unsupported(
            "This store does not support attachments".to_owned(),
        ))
    }

    /// Paths of the files stored under `.maham/assets/`, sorted for display.
    fn list_assets(&self) -> Result<Vec<String>, StoreError> {
        Ok(Vec::new())
    }

    /// Size of one stored asset, used by Docs file cards without reading the
    /// bytes into the UI.
    fn asset_size(&self, path: &str) -> Result<u64, StoreError> {
        Ok(self.read_asset(path)?.len() as u64)
    }

    fn delete_asset(&mut self, _path: &str) -> Result<(), StoreError> {
        Err(StoreError::Unsupported(
            "This store does not support attachments".to_owned(),
        ))
    }
}

#[cfg(test)]
mod conformance_tests {
    use super::*;
    use crate::model::{Task, TrashEntry};

    /// The same operations must behave identically on every store.
    fn run_conformance(store: &mut dyn TaskStore) {
        store.create_space("Work").unwrap();
        store.create_list("Work/Design").unwrap();
        assert_eq!(store.list_spaces().unwrap(), vec!["Work".to_owned()]);
        assert_eq!(store.list_lists().unwrap(), vec!["Work/Design".to_owned()]);

        let mut task = Task::new("t1", "Hello", chrono::Utc::now());
        task.list = Some("Work/Design".to_owned());
        store.write_task(&task).unwrap();
        assert_eq!(store.read_task("Work/Design/t1").unwrap().title, "Hello");
        assert_eq!(store.list_tasks().unwrap().len(), 1);

        let mut moved = task.clone();
        moved.list = None;
        store.move_task("Work/Design/t1", &moved).unwrap();
        assert!(store.read_task("t1").is_ok());
        assert!(store.read_task("Work/Design/t1").is_err());

        let entry = TrashEntry {
            id: "t1".to_owned(),
            task_id: "t1".to_owned(),
            title: "Hello".to_owned(),
            list: None,
            key: "t1".to_owned(),
            original_path: "t1.md".to_owned(),
            deleted_at: chrono::Utc::now(),
            kind: "task".to_owned(),
            deleted_by: "You".to_owned(),
        };
        store.trash_task("t1", &entry).unwrap();
        assert_eq!(store.list_trash().unwrap().len(), 1);
        store.restore_trash(&entry, None, "t1").unwrap();
        assert!(store.read_task("t1").is_ok());

        store.trash_task("t1", &entry).unwrap();
        store.purge_trash("t1").unwrap();
        assert!(store.list_trash().unwrap().is_empty());

        let config = store.load_config().unwrap();
        store.save_config(&config).unwrap();
        assert_eq!(store.load_config().unwrap().version, config.version);
    }

    #[test]
    fn memory_store_conformance() {
        run_conformance(&mut MemoryTaskStore::new());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn fs_store_conformance() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        run_conformance(&mut store);
    }
}
