//! In-memory task store used by the web build and tests.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use chrono::{Duration, Local, Utc};

use crate::model::{
    is_valid_list_key, is_valid_list_name, list_key, split_list_key, Task, TaskKey, TrashEntry,
};
use crate::view::WorkspaceConfig;

use super::{StoreError, StoreKind, TaskStore};

#[derive(Debug, Clone)]
struct TrashedTask {
    entry: TrashEntry,
    task: Task,
}

#[derive(Debug, Default, Clone)]
struct ArchivedSpace {
    folders: BTreeSet<String>,
    lists: BTreeSet<String>,
    tasks: BTreeMap<TaskKey, Task>,
}

#[derive(Debug, Default, Clone)]
struct ArchivedList {
    tasks: BTreeMap<TaskKey, Task>,
}

#[derive(Debug, Default, Clone)]
struct ArchivedFolder {
    lists: BTreeSet<String>,
    tasks: BTreeMap<TaskKey, Task>,
}

#[derive(Debug, Default, Clone)]
pub struct MemoryTaskStore {
    tasks: BTreeMap<TaskKey, Task>,
    spaces: BTreeSet<String>,
    folders: BTreeSet<String>,
    lists: BTreeSet<String>,
    config: WorkspaceConfig,
    assets: BTreeMap<String, Vec<u8>>,
    trash: BTreeMap<String, TrashedTask>,
    archived: BTreeMap<String, ArchivedSpace>,
    archived_lists: BTreeMap<String, ArchivedList>,
    archived_folders: BTreeMap<String, ArchivedFolder>,
}

impl MemoryTaskStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Four sample tasks so the browser build is useful immediately.
    pub fn seeded() -> Self {
        let now = Utc::now();
        let today = Local::now().date_naive();

        let mut welcome = Task::new(
            format!("{}-welcome-to-maham", today.format("%Y-%m-%d")),
            "Welcome to Maham",
            now - Duration::hours(3),
        );
        welcome.status = "done".to_owned();
        welcome.priority = crate::model::Priority::Normal;
        welcome.tags = vec!["maham".to_owned(), "guide".to_owned()];
        welcome.due_date = Some(today);
        welcome.fields.insert(
            "group".to_owned(),
            crate::model::FieldValue::Text("Design".to_owned()),
        );
        welcome.body = "Maham keeps every task as a plain Markdown file.\n\n- [x] Open the demo workspace\n- [x] Look around\n- [ ] Press Ctrl/Cmd + K to open the command palette\n- [ ] Create your first task from the sidebar".to_owned();

        let mut roadmap = Task::new(
            format!("{}-draft-the-q4-roadmap", today.format("%Y-%m-%d")),
            "Draft the Q4 roadmap",
            now - Duration::hours(2),
        );
        roadmap.list = Some("Work/Projects".to_owned());
        roadmap.status = "in_progress".to_owned();
        roadmap.priority = crate::model::Priority::High;
        roadmap.tags = vec!["work".to_owned(), "planning".to_owned()];
        roadmap.due_date = Some(today);
        roadmap.fields.insert(
            "group".to_owned(),
            crate::model::FieldValue::Text("Marketing".to_owned()),
        );
        roadmap.body = "A tight, one-page narrative beats a slide deck.\n\n- [x] Gather team input\n- [ ] Write the one-page brief\n- [ ] Share with leads".to_owned();

        let mut groceries = Task::new(
            format!("{}-buy-groceries", today.format("%Y-%m-%d")),
            "Buy groceries",
            now - Duration::hours(1),
        );
        groceries.list = Some("Personal/Errands".to_owned());
        groceries.priority = crate::model::Priority::Low;
        groceries.tags = vec!["personal".to_owned()];
        groceries.due_date = Some(today + Duration::days(1));
        groceries.fields.insert(
            "group".to_owned(),
            crate::model::FieldValue::Text("Administration".to_owned()),
        );
        groceries.body = "- [ ] Oat milk\n- [ ] Coffee beans\n- [ ] Sourdough".to_owned();

        let mut landing = Task::new(
            format!("{}-polish-the-landing-page", today.format("%Y-%m-%d")),
            "Polish the landing page",
            now - Duration::minutes(30),
        );
        landing.list = Some("Work/Website/Design".to_owned());
        landing.priority = crate::model::Priority::High;
        landing.tags = vec!["work".to_owned(), "design".to_owned()];
        landing.due_date = Some(today + Duration::days(2));
        landing.fields.insert(
            "group".to_owned(),
            crate::model::FieldValue::Text("Design".to_owned()),
        );
        landing.body = "- [ ] Tighten the hero copy\n- [ ] Swap the screenshots".to_owned();

        let mut store = Self::new();
        store.spaces.insert("Work".to_owned());
        store.spaces.insert("Personal".to_owned());
        store.folders.insert("Work/Website".to_owned());
        store.lists.insert("Work/Projects".to_owned());
        store.lists.insert("Work/Website/Design".to_owned());
        store.lists.insert("Personal/Errands".to_owned());
        store.insert(welcome);
        store.insert(roadmap);
        store.insert(groceries);
        store.insert(landing);
        store
    }

    pub fn insert(&mut self, task: Task) {
        self.tasks.insert(task.key(), task);
    }

    fn has_list(&self, name: &str) -> bool {
        self.lists
            .iter()
            .chain(self.archived_lists.keys())
            .any(|existing| existing.eq_ignore_ascii_case(name))
    }

    fn has_folder(&self, name: &str) -> bool {
        self.folders
            .iter()
            .chain(self.archived_folders.keys())
            .any(|existing| existing.eq_ignore_ascii_case(name))
    }

    fn has_space(&self, name: &str) -> bool {
        self.spaces
            .iter()
            .chain(self.archived.keys())
            .any(|existing| existing.eq_ignore_ascii_case(name))
    }

    /// Recreates the list, folder, and space bookkeeping needed when a
    /// restored task returns to a list that was deleted in the meantime.
    fn ensure_list(&mut self, list: &str) {
        self.lists.insert(list.to_owned());
        if let Some((Some(space), rest)) = split_list_key(list) {
            self.spaces.insert(space.to_owned());
            if let Some((folder, _)) = rest.split_once('/') {
                self.folders.insert(list_key(space, folder));
            }
        }
    }
}

impl TaskStore for MemoryTaskStore {
    fn kind(&self) -> StoreKind {
        StoreKind::Memory
    }

    fn label(&self) -> String {
        "Demo workspace".to_owned()
    }

    fn root(&self) -> Option<PathBuf> {
        None
    }

    fn list_tasks(&self) -> Result<Vec<Task>, StoreError> {
        Ok(self.tasks.values().cloned().collect())
    }

    fn read_task(&self, key: &str) -> Result<Task, StoreError> {
        self.tasks
            .get(key)
            .cloned()
            .ok_or_else(|| StoreError::NotFound(key.to_owned()))
    }

    fn write_task(&mut self, task: &Task) -> Result<(), StoreError> {
        self.tasks.insert(task.key(), task.clone());
        Ok(())
    }

    fn delete_task(&mut self, key: &str) -> Result<(), StoreError> {
        if self.tasks.remove(key).is_none() {
            return Err(StoreError::NotFound(key.to_owned()));
        }
        Ok(())
    }

    fn move_task(&mut self, from_key: &str, task: &Task) -> Result<(), StoreError> {
        if self.tasks.remove(from_key).is_none() {
            return Err(StoreError::NotFound(from_key.to_owned()));
        }
        self.tasks.insert(task.key(), task.clone());
        Ok(())
    }

    fn list_trash(&self) -> Result<Vec<TrashEntry>, StoreError> {
        let mut entries: Vec<TrashEntry> = self
            .trash
            .values()
            .map(|trashed| trashed.entry.clone())
            .collect();
        entries.sort_by(|a, b| {
            b.deleted_at
                .cmp(&a.deleted_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(entries)
    }

    fn trash_task(&mut self, key: &str, entry: &TrashEntry) -> Result<(), StoreError> {
        if self.trash.contains_key(&entry.id) {
            return Err(StoreError::TaskExists(entry.id.clone()));
        }
        let task = self
            .tasks
            .remove(key)
            .ok_or_else(|| StoreError::NotFound(key.to_owned()))?;
        self.trash.insert(
            entry.id.clone(),
            TrashedTask {
                entry: entry.clone(),
                task,
            },
        );
        Ok(())
    }

    fn restore_trash(
        &mut self,
        entry: &TrashEntry,
        list: Option<&str>,
        id: &str,
    ) -> Result<(), StoreError> {
        let Some(mut trashed) = self.trash.remove(&entry.id) else {
            return Err(StoreError::TrashNotFound(entry.id.clone()));
        };
        trashed.task.id = id.to_owned();
        trashed.task.list = list.map(str::to_owned);
        let key = trashed.task.key();
        if self.tasks.contains_key(&key) {
            self.trash.insert(entry.id.clone(), trashed);
            return Err(StoreError::TaskExists(key));
        }
        if let Some(list) = list {
            self.ensure_list(list);
        }
        self.tasks.insert(key, trashed.task);
        Ok(())
    }

    fn purge_trash(&mut self, trash_id: &str) -> Result<(), StoreError> {
        if self.trash.remove(trash_id).is_none() {
            return Err(StoreError::TrashNotFound(trash_id.to_owned()));
        }
        Ok(())
    }

    fn empty_trash(&mut self) -> Result<(), StoreError> {
        self.trash.clear();
        Ok(())
    }

    fn list_spaces(&self) -> Result<Vec<String>, StoreError> {
        let mut spaces: Vec<String> = self.spaces.iter().cloned().collect();
        spaces.sort_by_key(|name| name.to_lowercase());
        Ok(spaces)
    }

    fn create_space(&mut self, name: &str) -> Result<(), StoreError> {
        if !is_valid_list_name(name) {
            return Err(StoreError::InvalidSpace(name.to_owned()));
        }
        if self.has_space(name) {
            return Err(StoreError::SpaceExists(name.to_owned()));
        }
        self.spaces.insert(name.to_owned());
        Ok(())
    }

    fn rename_space(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        if !is_valid_list_name(to) {
            return Err(StoreError::InvalidSpace(to.to_owned()));
        }
        if !self.spaces.contains(from) {
            return Err(StoreError::SpaceNotFound(from.to_owned()));
        }
        if self.has_space(to) && !to.eq_ignore_ascii_case(from) {
            return Err(StoreError::SpaceExists(to.to_owned()));
        }
        if !from.eq_ignore_ascii_case(to) {
            self.spaces.remove(from);
            self.spaces.insert(to.to_owned());
            let old_folders: Vec<String> = self
                .folders
                .iter()
                .filter(|key| split_list_key(key).and_then(|(space, _)| space) == Some(from))
                .cloned()
                .collect();
            for old in old_folders {
                if let Some((_, name)) = split_list_key(&old) {
                    self.folders.remove(&old);
                    self.folders.insert(list_key(to, name));
                }
            }
            let old_lists: Vec<String> = self
                .lists
                .iter()
                .filter(|key| split_list_key(key).and_then(|(space, _)| space) == Some(from))
                .cloned()
                .collect();
            for old in old_lists {
                if let Some((_, name)) = split_list_key(&old) {
                    let new = list_key(to, name);
                    self.lists.remove(&old);
                    self.lists.insert(new.clone());
                    let keys: Vec<TaskKey> = self
                        .tasks
                        .values()
                        .filter(|task| task.list.as_deref() == Some(old.as_str()))
                        .map(Task::key)
                        .collect();
                    for key in keys {
                        if let Some(mut task) = self.tasks.remove(&key) {
                            task.list = Some(new.clone());
                            self.tasks.insert(task.key(), task);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn delete_space(&mut self, name: &str) -> Result<(), StoreError> {
        if !self.spaces.contains(name) {
            return Err(StoreError::SpaceNotFound(name.to_owned()));
        }
        if self
            .lists
            .iter()
            .any(|key| split_list_key(key).and_then(|(space, _)| space) == Some(name))
            || self
                .folders
                .iter()
                .any(|key| split_list_key(key).and_then(|(space, _)| space) == Some(name))
        {
            return Err(StoreError::SpaceNotEmpty(name.to_owned()));
        }
        self.spaces.remove(name);
        Ok(())
    }

    fn list_archived_spaces(&self) -> Result<Vec<String>, StoreError> {
        let mut spaces: Vec<String> = self.archived.keys().cloned().collect();
        spaces.sort_by_key(|name| name.to_lowercase());
        Ok(spaces)
    }

    fn archive_space(&mut self, name: &str) -> Result<(), StoreError> {
        if !self.spaces.contains(name) {
            return Err(StoreError::SpaceNotFound(name.to_owned()));
        }
        if self.archived.contains_key(name) {
            return Err(StoreError::SpaceExists(name.to_owned()));
        }
        let mut archived = ArchivedSpace::default();
        let folders: Vec<String> = self
            .folders
            .iter()
            .filter(|key| split_list_key(key).and_then(|(space, _)| space) == Some(name))
            .cloned()
            .collect();
        for folder in folders {
            self.folders.remove(&folder);
            archived.folders.insert(folder);
        }
        let lists: Vec<String> = self
            .lists
            .iter()
            .filter(|key| split_list_key(key).and_then(|(space, _)| space) == Some(name))
            .cloned()
            .collect();
        for list in lists {
            self.lists.remove(&list);
            archived.lists.insert(list);
        }
        let tasks: Vec<TaskKey> = self
            .tasks
            .iter()
            .filter(|(_, task)| {
                task.list
                    .as_deref()
                    .and_then(split_list_key)
                    .and_then(|(space, _)| space)
                    == Some(name)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in tasks {
            if let Some(task) = self.tasks.remove(&key) {
                archived.tasks.insert(key, task);
            }
        }
        self.spaces.remove(name);
        self.archived.insert(name.to_owned(), archived);
        Ok(())
    }

    fn restore_space(&mut self, name: &str) -> Result<(), StoreError> {
        let Some(archived) = self.archived.remove(name) else {
            return Err(StoreError::SpaceNotFound(name.to_owned()));
        };
        if self.spaces.contains(name) {
            self.archived.insert(name.to_owned(), archived);
            return Err(StoreError::SpaceExists(name.to_owned()));
        }
        self.spaces.insert(name.to_owned());
        self.folders.extend(archived.folders);
        self.lists.extend(archived.lists);
        self.tasks.extend(archived.tasks);
        Ok(())
    }

    fn list_archived_lists(&self) -> Result<Vec<String>, StoreError> {
        let mut lists: Vec<String> = self.archived_lists.keys().cloned().collect();
        lists.sort_by_key(|name| name.to_lowercase());
        Ok(lists)
    }

    fn archive_list(&mut self, list: &str) -> Result<(), StoreError> {
        if !self.lists.contains(list) {
            return Err(StoreError::ListNotFound(list.to_owned()));
        }
        if self.archived_lists.contains_key(list) {
            return Err(StoreError::ListExists(list.to_owned()));
        }
        let keys: Vec<TaskKey> = self
            .tasks
            .iter()
            .filter(|(_, task)| task.list.as_deref() == Some(list))
            .map(|(key, _)| key.clone())
            .collect();
        let mut archived = ArchivedList::default();
        for key in keys {
            if let Some(task) = self.tasks.remove(&key) {
                archived.tasks.insert(key, task);
            }
        }
        self.lists.remove(list);
        self.archived_lists.insert(list.to_owned(), archived);
        Ok(())
    }

    fn restore_list(&mut self, list: &str) -> Result<(), StoreError> {
        let Some(archived) = self.archived_lists.remove(list) else {
            return Err(StoreError::ListNotFound(list.to_owned()));
        };
        if self.lists.contains(list) {
            self.archived_lists.insert(list.to_owned(), archived);
            return Err(StoreError::ListExists(list.to_owned()));
        }
        let Some((Some(space), rest)) = split_list_key(list) else {
            self.archived_lists.insert(list.to_owned(), archived);
            return Err(StoreError::InvalidList(list.to_owned()));
        };
        self.spaces.insert(space.to_owned());
        if let Some((folder, _)) = rest.split_once('/') {
            self.folders.insert(list_key(space, folder));
        }
        self.lists.insert(list.to_owned());
        self.tasks.extend(archived.tasks);
        Ok(())
    }

    fn list_archived_folders(&self) -> Result<Vec<String>, StoreError> {
        let mut folders: Vec<String> = self.archived_folders.keys().cloned().collect();
        folders.sort_by_key(|name| name.to_lowercase());
        Ok(folders)
    }

    fn archive_folder(&mut self, folder: &str) -> Result<(), StoreError> {
        if !self.folders.contains(folder) {
            return Err(StoreError::FolderNotFound(folder.to_owned()));
        }
        if self.archived_folders.contains_key(folder) {
            return Err(StoreError::FolderExists(folder.to_owned()));
        }
        let prefix = format!("{folder}/");
        let lists: Vec<String> = self
            .lists
            .iter()
            .filter(|list| list.starts_with(&prefix))
            .cloned()
            .collect();
        let tasks: Vec<TaskKey> = self
            .tasks
            .iter()
            .filter(|(_, task)| {
                task.list
                    .as_deref()
                    .is_some_and(|list| list.starts_with(&prefix))
            })
            .map(|(key, _)| key.clone())
            .collect();
        let mut archived = ArchivedFolder::default();
        self.folders.remove(folder);
        for list in lists {
            self.lists.remove(&list);
            archived.lists.insert(list);
        }
        for key in tasks {
            if let Some(task) = self.tasks.remove(&key) {
                archived.tasks.insert(key, task);
            }
        }
        self.archived_folders.insert(folder.to_owned(), archived);
        Ok(())
    }

    fn restore_folder(&mut self, folder: &str) -> Result<(), StoreError> {
        let Some(archived) = self.archived_folders.remove(folder) else {
            return Err(StoreError::FolderNotFound(folder.to_owned()));
        };
        if self.folders.contains(folder) {
            self.archived_folders.insert(folder.to_owned(), archived);
            return Err(StoreError::FolderExists(folder.to_owned()));
        }
        let Some((Some(space), _)) = split_list_key(folder) else {
            self.archived_folders.insert(folder.to_owned(), archived);
            return Err(StoreError::InvalidList(folder.to_owned()));
        };
        self.spaces.insert(space.to_owned());
        self.folders.insert(folder.to_owned());
        self.lists.extend(archived.lists);
        self.tasks.extend(archived.tasks);
        Ok(())
    }

    fn list_lists(&self) -> Result<Vec<String>, StoreError> {
        let mut lists: Vec<String> = self.lists.iter().cloned().collect();
        lists.sort_by_key(|name| name.to_lowercase());
        Ok(lists)
    }

    fn create_list(&mut self, list: &str) -> Result<(), StoreError> {
        let (space, rest) =
            split_list_key(list).ok_or_else(|| StoreError::InvalidList(list.to_owned()))?;
        let Some(space) = space else {
            return Err(StoreError::InvalidList(
                "A list must belong to a space".to_owned(),
            ));
        };
        if !self.spaces.contains(space) {
            return Err(StoreError::SpaceNotFound(space.to_owned()));
        }
        if let Some((folder, _)) = rest.split_once('/') {
            if !self.has_folder(&list_key(space, folder)) {
                return Err(StoreError::FolderNotFound(list_key(space, folder)));
            }
        }
        if self.has_list(list) {
            return Err(StoreError::ListExists(list.to_owned()));
        }
        self.lists.insert(list.to_owned());
        Ok(())
    }

    fn rename_list(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        if !is_valid_list_key(to) {
            return Err(StoreError::InvalidList(to.to_owned()));
        }
        if !self.lists.contains(from) {
            return Err(StoreError::ListNotFound(from.to_owned()));
        }
        if self.has_list(to) && !to.eq_ignore_ascii_case(from) {
            return Err(StoreError::ListExists(to.to_owned()));
        }
        if let Some((Some(space), rest)) = split_list_key(to) {
            if !self.spaces.contains(space) {
                return Err(StoreError::SpaceNotFound(space.to_owned()));
            }
            if let Some((folder, _)) = rest.split_once('/') {
                if !self.has_folder(&list_key(space, folder)) {
                    return Err(StoreError::FolderNotFound(list_key(space, folder)));
                }
            }
        }

        self.lists.remove(from);
        self.lists.insert(to.to_owned());

        let keys: Vec<TaskKey> = self
            .tasks
            .values()
            .filter(|task| task.list.as_deref() == Some(from))
            .map(Task::key)
            .collect();
        for key in keys {
            if let Some(mut task) = self.tasks.remove(&key) {
                task.list = Some(to.to_owned());
                self.tasks.insert(task.key(), task);
            }
        }
        Ok(())
    }

    fn delete_list(&mut self, list: &str) -> Result<(), StoreError> {
        if !self.lists.contains(list) {
            return Err(StoreError::ListNotFound(list.to_owned()));
        }
        if self
            .tasks
            .values()
            .any(|task| task.list.as_deref() == Some(list))
        {
            return Err(StoreError::ListNotEmpty(list.to_owned()));
        }
        self.lists.remove(list);
        Ok(())
    }

    fn list_folders(&self) -> Result<Vec<String>, StoreError> {
        let mut folders: Vec<String> = self.folders.iter().cloned().collect();
        folders.sort_by_key(|name| name.to_lowercase());
        Ok(folders)
    }

    fn create_folder(&mut self, folder: &str) -> Result<(), StoreError> {
        let (space, rest) =
            split_list_key(folder).ok_or_else(|| StoreError::InvalidList(folder.to_owned()))?;
        let Some(space) = space else {
            return Err(StoreError::InvalidList(
                "A folder must belong to a space".to_owned(),
            ));
        };
        if rest.split('/').count() > 2 {
            return Err(StoreError::InvalidList(
                "Folders can be nested only one level deep".to_owned(),
            ));
        }
        if let Some((parent, _)) = rest.rsplit_once('/') {
            let parent = format!("{space}/{parent}");
            if !self.folders.contains(&parent) {
                return Err(StoreError::FolderNotFound(parent));
            }
        }
        if !self.spaces.contains(space) {
            return Err(StoreError::SpaceNotFound(space.to_owned()));
        }
        if self.has_folder(folder) || self.has_list(folder) {
            return Err(StoreError::FolderExists(folder.to_owned()));
        }
        self.folders.insert(folder.to_owned());
        Ok(())
    }

    fn rename_folder(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        let (Some(_space), old_name) =
            split_list_key(from).ok_or_else(|| StoreError::InvalidList(from.to_owned()))?
        else {
            return Err(StoreError::InvalidList(
                "A folder must belong to a space".to_owned(),
            ));
        };
        let (Some(target_space), new_name) =
            split_list_key(to).ok_or_else(|| StoreError::InvalidList(to.to_owned()))?
        else {
            return Err(StoreError::InvalidList(
                "A folder must belong to a space".to_owned(),
            ));
        };
        if old_name.contains('/') || new_name.contains('/') {
            return Err(StoreError::InvalidList(
                "Folders cannot be nested inside folders".to_owned(),
            ));
        }
        if !self.folders.contains(from) {
            return Err(StoreError::FolderNotFound(from.to_owned()));
        }
        if !self.spaces.contains(target_space) {
            return Err(StoreError::SpaceNotFound(target_space.to_owned()));
        }
        if self.has_folder(to) && !to.eq_ignore_ascii_case(from) {
            return Err(StoreError::FolderExists(to.to_owned()));
        }

        self.folders.remove(from);
        self.folders.insert(to.to_owned());

        let old_list_prefix = format!("{from}/");
        let old_lists: Vec<String> = self
            .lists
            .iter()
            .filter(|list| list.starts_with(&old_list_prefix))
            .cloned()
            .collect();
        for old in old_lists {
            if let Some(name) = old.strip_prefix(&old_list_prefix) {
                let new = list_key(target_space, &format!("{new_name}/{name}"));
                self.lists.remove(&old);
                self.lists.insert(new.clone());
                let keys: Vec<TaskKey> = self
                    .tasks
                    .values()
                    .filter(|task| task.list.as_deref() == Some(old.as_str()))
                    .map(Task::key)
                    .collect();
                for key in keys {
                    if let Some(mut task) = self.tasks.remove(&key) {
                        task.list = Some(new.clone());
                        self.tasks.insert(task.key(), task);
                    }
                }
            }
        }
        Ok(())
    }

    fn delete_folder(&mut self, folder: &str) -> Result<(), StoreError> {
        if !self.folders.contains(folder) {
            return Err(StoreError::FolderNotFound(folder.to_owned()));
        }
        let prefix = format!("{folder}/");
        if self.lists.iter().any(|list| list.starts_with(&prefix)) {
            return Err(StoreError::FolderNotEmpty(folder.to_owned()));
        }
        self.folders.remove(folder);
        Ok(())
    }

    fn load_config(&self) -> Result<WorkspaceConfig, StoreError> {
        Ok(self.config.clone())
    }

    fn save_config(&mut self, config: &WorkspaceConfig) -> Result<(), StoreError> {
        self.config = config.clone();
        Ok(())
    }

    fn take_watch_events(&mut self) -> Option<Receiver<()>> {
        None
    }

    fn save_asset(&mut self, name: &str, bytes: &[u8]) -> Result<String, StoreError> {
        let safe = name
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or("file");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let path = format!(".maham/assets/{stamp}-{safe}");
        self.assets.insert(path.clone(), bytes.to_vec());
        Ok(path)
    }

    fn read_asset(&self, path: &str) -> Result<Vec<u8>, StoreError> {
        self.assets
            .get(path)
            .cloned()
            .ok_or_else(|| StoreError::Unsupported(format!("Attachment '{path}' was not found")))
    }

    fn list_assets(&self) -> Result<Vec<String>, StoreError> {
        Ok(self.assets.keys().cloned().collect())
    }

    fn asset_size(&self, path: &str) -> Result<u64, StoreError> {
        self.assets
            .get(path)
            .map(|bytes| bytes.len() as u64)
            .ok_or_else(|| StoreError::Unsupported(format!("Attachment '{path}' was not found")))
    }

    fn delete_asset(&mut self, path: &str) -> Result<(), StoreError> {
        self.assets.remove(path);
        Ok(())
    }
}
