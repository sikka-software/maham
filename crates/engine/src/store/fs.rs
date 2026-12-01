//! Native filesystem store: one `.md` file per task plus a filesystem watcher.
//!
//! Lists are folders directly inside `<workspace>/tasks/`. A task filed in
//! `Work` lives at `<workspace>/tasks/Work/<task-id>.md`; unfiled tasks live
//! at the root of `tasks/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use notify::{RecursiveMode, Watcher};

use crate::markdown::parse_task;
use crate::model::{is_valid_list_name, is_valid_task_id, split_task_key, Task};
use crate::view::WorkspaceConfig;

use super::{StoreError, StoreKind, TaskStore};

pub struct FsTaskStore {
    root: PathBuf,
    tasks_dir: PathBuf,
    label: String,
    // Kept alive for as long as the store exists; dropping it stops watching.
    _watcher: Option<notify::RecommendedWatcher>,
    watch_rx: Option<Receiver<()>>,
}

impl FsTaskStore {
    /// Opens (and creates, when needed) a workspace folder and its `tasks/`
    /// subdirectory.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let root = root.into();
        if !root.exists() {
            fs::create_dir_all(&root)
                .map_err(|err| StoreError::io(root.display().to_string(), err))?;
        }
        let root = fs::canonicalize(&root).unwrap_or(root);
        let tasks_dir = root.join("tasks");
        fs::create_dir_all(&tasks_dir)
            .map_err(|err| StoreError::io(tasks_dir.display().to_string(), err))?;

        let (tx, watch_rx) = mpsc::channel();
        let mut watcher =
            notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
                if let Ok(event) = result {
                    use notify::EventKind;
                    if matches!(
                        event.kind,
                        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                    ) {
                        let _ = tx.send(());
                    }
                }
            })
            .ok();

        let watching = match watcher.as_mut() {
            Some(watcher) => watcher.watch(&tasks_dir, RecursiveMode::Recursive).is_ok(),
            None => false,
        };
        if !watching {
            watcher = None;
        }

        let label = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| root.display().to_string());

        Ok(Self {
            root,
            tasks_dir,
            label,
            watch_rx: watcher.is_some().then_some(watch_rx),
            _watcher: watcher,
        })
    }

    pub fn root_path(&self) -> &Path {
        &self.root
    }

    pub fn tasks_dir(&self) -> &Path {
        &self.tasks_dir
    }

    fn task_path(&self, key: &str) -> Result<PathBuf, StoreError> {
        let (list, id) =
            split_task_key(key).ok_or_else(|| StoreError::InvalidId(key.to_owned()))?;
        self.task_path_for(list, id)
    }

    fn task_path_for(&self, list: Option<&str>, id: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_task_id(id) {
            return Err(StoreError::InvalidId(id.to_owned()));
        }
        let mut path = self.tasks_dir.clone();
        if let Some(list) = list {
            if !is_valid_list_name(list) {
                return Err(StoreError::InvalidList(list.to_owned()));
            }
            path.push(list);
        }
        path.push(format!("{id}.md"));
        Ok(path)
    }

    fn list_dir(&self, name: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_list_name(name) {
            return Err(StoreError::InvalidList(name.to_owned()));
        }
        Ok(self.tasks_dir.join(name))
    }

    fn config_path(&self) -> PathBuf {
        self.tasks_dir.join(".maham.yaml")
    }

    fn read_tasks_in_dir(
        &self,
        dir: &Path,
        list: Option<&str>,
        tasks: &mut Vec<Task>,
        ignore_missing: bool,
    ) -> Result<(), StoreError> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(err) if ignore_missing && err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(());
            }
            Err(err) => return Err(StoreError::io(dir.display().to_string(), err)),
        };

        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => continue,
            };
            let path = entry.path();
            let is_markdown = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
            let is_hidden = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with('.'));
            if !is_markdown || is_hidden {
                continue;
            }

            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            match read_task_file(&path, id, list) {
                Ok(task) => tasks.push(task),
                Err(err) => {
                    // One malformed note must not take the whole workspace down.
                    eprintln!("maham: skipping {}: {err}", path.display());
                }
            }
        }
        Ok(())
    }
}

impl TaskStore for FsTaskStore {
    fn kind(&self) -> StoreKind {
        StoreKind::Filesystem
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    fn root(&self) -> Option<PathBuf> {
        Some(self.root.clone())
    }

    fn list_tasks(&self) -> Result<Vec<Task>, StoreError> {
        let mut tasks = Vec::new();
        self.read_tasks_in_dir(&self.tasks_dir, None, &mut tasks, false)?;
        for list in self.list_lists()? {
            self.read_tasks_in_dir(&self.tasks_dir.join(&list), Some(&list), &mut tasks, true)?;
        }
        tasks.sort_by_key(|task| task.key());
        Ok(tasks)
    }

    fn read_task(&self, key: &str) -> Result<Task, StoreError> {
        let (list, id) =
            split_task_key(key).ok_or_else(|| StoreError::InvalidId(key.to_owned()))?;
        let path = self.task_path_for(list, id)?;
        if !path.exists() {
            return Err(StoreError::NotFound(key.to_owned()));
        }
        read_task_file(&path, id, list)
    }

    fn write_task(&mut self, task: &Task) -> Result<(), StoreError> {
        let path = self.task_path_for(task.list.as_deref(), &task.id)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| StoreError::io(parent.display().to_string(), err))?;
        }
        let contents = crate::markdown::serialize_task(task);
        fs::write(&path, contents).map_err(|err| StoreError::io(path.display().to_string(), err))
    }

    fn delete_task(&mut self, key: &str) -> Result<(), StoreError> {
        let path = self.task_path(key)?;
        if !path.exists() {
            return Err(StoreError::NotFound(key.to_owned()));
        }
        fs::remove_file(&path).map_err(|err| StoreError::io(path.display().to_string(), err))
    }

    fn move_task(&mut self, from_key: &str, task: &Task) -> Result<(), StoreError> {
        let from = self.task_path(from_key)?;
        let to = self.task_path_for(task.list.as_deref(), &task.id)?;
        if from == to {
            return Ok(());
        }
        if !from.exists() {
            return Err(StoreError::NotFound(from_key.to_owned()));
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| StoreError::io(parent.display().to_string(), err))?;
        }
        fs::rename(&from, &to).map_err(|err| StoreError::io(from.display().to_string(), err))
    }

    fn list_lists(&self) -> Result<Vec<String>, StoreError> {
        let entries = fs::read_dir(&self.tasks_dir)
            .map_err(|err| StoreError::io(self.tasks_dir.display().to_string(), err))?;
        let mut lists = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
            if !is_dir {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if is_valid_list_name(name) {
                lists.push(name.to_owned());
            }
        }
        lists.sort_by_key(|name| name.to_lowercase());
        Ok(lists)
    }

    fn create_list(&mut self, name: &str) -> Result<(), StoreError> {
        let path = self.list_dir(name)?;
        if path.exists() {
            return Err(StoreError::ListExists(name.to_owned()));
        }
        fs::create_dir(&path).map_err(|err| StoreError::io(path.display().to_string(), err))
    }

    fn rename_list(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        let source = self.list_dir(from)?;
        let target = self.list_dir(to)?;
        if !source.is_dir() {
            return Err(StoreError::ListNotFound(from.to_owned()));
        }
        if target.exists() && !from.eq_ignore_ascii_case(to) {
            return Err(StoreError::ListExists(to.to_owned()));
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))
    }

    fn delete_list(&mut self, name: &str) -> Result<(), StoreError> {
        let path = self.list_dir(name)?;
        if !path.is_dir() {
            return Err(StoreError::ListNotFound(name.to_owned()));
        }
        let mut entries =
            fs::read_dir(&path).map_err(|err| StoreError::io(path.display().to_string(), err))?;
        if entries.next().is_some() {
            return Err(StoreError::ListNotEmpty(name.to_owned()));
        }
        fs::remove_dir(&path).map_err(|err| StoreError::io(path.display().to_string(), err))
    }

    fn load_config(&self) -> Result<WorkspaceConfig, StoreError> {
        let path = self.config_path();
        if !path.exists() {
            return Ok(WorkspaceConfig::default());
        }
        let raw = fs::read_to_string(&path)
            .map_err(|err| StoreError::io(path.display().to_string(), err))?;
        let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        serde_yaml_ng::from_str(raw).map_err(|err| StoreError::Parse {
            path: path.display().to_string(),
            message: err.to_string(),
        })
    }

    fn save_config(&mut self, config: &WorkspaceConfig) -> Result<(), StoreError> {
        let path = self.config_path();
        let raw = serde_yaml_ng::to_string(config).map_err(|err| StoreError::Parse {
            path: path.display().to_string(),
            message: err.to_string(),
        })?;
        fs::write(&path, raw).map_err(|err| StoreError::io(path.display().to_string(), err))
    }

    fn take_watch_events(&mut self) -> Option<Receiver<()>> {
        self.watch_rx.take()
    }
}

fn read_task_file(path: &Path, id: &str, list: Option<&str>) -> Result<Task, StoreError> {
    let source =
        fs::read_to_string(path).map_err(|err| StoreError::io(path.display().to_string(), err))?;
    let mut task = parse_task(&source, id).map_err(|err| StoreError::Parse {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    // The file's location is the storage identity. If somebody edits the id
    // inside the frontmatter, keep working with the file we actually found.
    task.id = id.to_owned();
    task.list = list.map(str::to_owned);
    Ok(task)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Priority, Status};
    use crate::view::{column_id_for_field, FieldDef, FieldKind};

    fn sample(id: &str, title: &str) -> Task {
        Task::new(id, title, chrono::Utc::now())
    }

    #[test]
    fn crud_round_trip() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        assert!(store.list_tasks().unwrap().is_empty());

        let mut task = sample("2026-11-27-buy-groceries", "Buy groceries");
        task.status = Status::InProgress;
        task.priority = Priority::High;
        task.tags = vec!["errands".to_owned()];
        task.body = "- [ ] milk".to_owned();
        store.write_task(&task).unwrap();

        let path = dir.path().join("tasks/2026-11-27-buy-groceries.md");
        assert!(path.exists());
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.starts_with("---\n"));
        assert!(raw.contains("title: \"Buy groceries\""));

        let loaded = store.list_tasks().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0], task);
        assert_eq!(store.read_task(&task.key()).unwrap(), task);

        store.delete_task(&task.key()).unwrap();
        assert!(store.list_tasks().unwrap().is_empty());
        assert!(matches!(
            store.read_task(&task.key()),
            Err(StoreError::NotFound(_))
        ));
    }

    #[test]
    fn lists_are_folders() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        store.create_list("Work").unwrap();
        assert_eq!(store.list_lists().unwrap(), vec!["Work".to_owned()]);

        let mut task = sample("2026-11-27-design-brief", "Design brief");
        task.list = Some("Work".to_owned());
        store.write_task(&task).unwrap();
        assert!(dir
            .path()
            .join("tasks/Work/2026-11-27-design-brief.md")
            .exists());

        let loaded = store.list_tasks().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].list.as_deref(), Some("Work"));
        assert_eq!(loaded[0].key(), "Work/2026-11-27-design-brief");

        let mut moved = loaded[0].clone();
        moved.list = None;
        store.move_task(&loaded[0].key(), &moved).unwrap();
        assert!(!dir
            .path()
            .join("tasks/Work/2026-11-27-design-brief.md")
            .exists());
        assert!(dir.path().join("tasks/2026-11-27-design-brief.md").exists());

        store.delete_list("Work").unwrap();
        assert!(store.list_lists().unwrap().is_empty());
    }

    #[test]
    fn deleting_a_list_requires_it_to_be_empty() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        store.create_list("Work").unwrap();
        fs::write(dir.path().join("tasks/Work/attachment.png"), "png").unwrap();
        assert!(matches!(
            store.delete_list("Work"),
            Err(StoreError::ListNotEmpty(_))
        ));
    }

    #[test]
    fn rejects_path_traversal() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        let task = sample("../escape", "Escape");
        assert!(matches!(
            store.write_task(&task),
            Err(StoreError::InvalidId(_))
        ));
        assert!(matches!(
            store.create_list("../escape"),
            Err(StoreError::InvalidList(_))
        ));

        let mut listed = sample("safe", "Safe");
        listed.list = Some("../escape".to_owned());
        assert!(matches!(
            store.write_task(&listed),
            Err(StoreError::InvalidList(_))
        ));
    }

    #[test]
    fn loads_config_with_utf8_bom() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        let mut config = WorkspaceConfig::default();
        config
            .fields
            .push(FieldDef::new("estimate", "Estimate", FieldKind::Number));
        config.columns.push(crate::view::ColumnConfig::new(
            column_id_for_field("estimate"),
            true,
            90.0,
        ));
        store.save_config(&config).unwrap();

        let path = dir.path().join("tasks/.maham.yaml");
        let raw = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("\u{feff}{raw}")).unwrap();

        let loaded = store.load_config().unwrap();
        assert_eq!(loaded.fields.len(), 1);
        assert_eq!(loaded.fields[0].id, "estimate");
        assert!(loaded.column(&column_id_for_field("estimate")).is_some());
    }

    #[test]
    fn picks_up_hand_written_files() {
        let dir = crate::test_support::tempdir();
        let tasks_dir = dir.path().join("tasks");
        fs::create_dir_all(tasks_dir.join("Work")).unwrap();
        fs::write(
            tasks_dir.join("2026-01-01-new-note.md"),
            "---\ntitle: \"A hand written note\"\nstatus: todo\n---\nbody\n",
        )
        .unwrap();
        fs::write(
            tasks_dir.join("Work/2026-01-02-listed.md"),
            "---\ntitle: \"A listed note\"\nstatus: todo\n---\nbody\n",
        )
        .unwrap();

        let store = FsTaskStore::open(dir.path()).unwrap();
        let tasks = store.list_tasks().unwrap();
        assert_eq!(tasks.len(), 2);
        let listed = tasks
            .iter()
            .find(|task| task.list.as_deref() == Some("Work"))
            .unwrap();
        assert_eq!(listed.title, "A listed note");
        assert_eq!(listed.key(), "Work/2026-01-02-listed");
        assert_eq!(store.list_lists().unwrap(), vec!["Work".to_owned()]);
    }

    #[test]
    fn renames_lists() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        store.create_list("Work").unwrap();
        store.rename_list("Work", "Job").unwrap();
        assert_eq!(store.list_lists().unwrap(), vec!["Job".to_owned()]);
    }
}
