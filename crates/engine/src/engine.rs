//! Headless application engine.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::command::{Command, Outcome};
use crate::error::EngineError;
use crate::filter::{compare_tasks, Counts, Filter, ListFilter};
use crate::git::{GitRepoInfo, GitService, GitStatus};
use crate::markdown::serialize_task;
use crate::model::{
    is_valid_list_name, split_task_key, task_id_for, task_key, Task, TaskKey, TaskPatch,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::store::FsTaskStore;
use crate::store::{MemoryTaskStore, StoreKind, TaskStore};

const WATCH_DEBOUNCE: Duration = Duration::from_millis(300);
const MAX_TITLE_CHARS: usize = 300;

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

pub struct Engine {
    store: Option<Box<dyn TaskStore>>,
    workspace: Option<WorkspaceInfo>,
    tasks: Vec<Task>,
    lists: Vec<String>,
    filter: Filter,
    list_filter: ListFilter,
    tag_filter: Option<String>,
    query: String,
    selected_key: Option<TaskKey>,
    theme: Theme,
    git: GitService,
    watch_rx: Option<Receiver<()>>,
    watch_pending: Option<Instant>,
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
            lists: Vec::new(),
            filter: Filter::All,
            list_filter: ListFilter::Any,
            tag_filter: None,
            query: String::new(),
            selected_key: None,
            theme: Theme::Dark,
            git: GitService::new(),
            watch_rx: None,
            watch_pending: None,
        }
    }

    /// The browser demo, backed by [`MemoryTaskStore`].
    pub fn sample() -> Self {
        let store = MemoryTaskStore::seeded();
        let mut tasks = store.list_tasks().unwrap_or_default();
        tasks.sort_by(compare_tasks);
        let mut lists = store.list_lists().unwrap_or_default();
        sort_lists(&mut lists);
        let mut engine = Self {
            store: Some(Box::new(store)),
            workspace: Some(WorkspaceInfo {
                label: "Demo workspace".to_owned(),
                kind: StoreKind::Memory,
                root: None,
            }),
            tasks,
            lists,
            filter: Filter::All,
            list_filter: ListFilter::Any,
            tag_filter: None,
            query: String::new(),
            selected_key: None,
            theme: Theme::Dark,
            git: GitService::new(),
            watch_rx: None,
            watch_pending: None,
        };
        engine.selected_key = engine.first_open_task_key();
        engine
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

    pub fn lists(&self) -> &[String] {
        &self.lists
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

    pub fn list_filter(&self) -> &ListFilter {
        &self.list_filter
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn tag_filter(&self) -> Option<&str> {
        self.tag_filter.as_deref()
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

    /// All tasks matching the current filter, tag, and search, in UI order.
    pub fn visible_tasks(&self) -> Vec<&Task> {
        let today = self.today();
        let mut tasks: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|task| self.filter.matches(task, today))
            .filter(|task| self.list_filter.matches(task))
            .filter(|task| match self.tag_filter.as_deref() {
                Some(tag) => task
                    .tags
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(tag)),
                None => true,
            })
            .filter(|task| task.matches_query(&self.query))
            .collect();
        tasks.sort_by(|a, b| compare_tasks(a, b));
        tasks
    }

    pub fn counts(&self) -> Counts {
        Counts::from_tasks(&self.tasks, self.today())
    }

    /// Counts restricted to the active list scope, for headers.
    pub fn scoped_counts(&self) -> Counts {
        if matches!(self.list_filter, ListFilter::Any) {
            return self.counts();
        }
        let tasks: Vec<Task> = self
            .tasks
            .iter()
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
            let mut lists = store.list_lists()?;
            let watch_rx = store.take_watch_events();
            let root = store.root();
            let workspace = WorkspaceInfo {
                label: store.label(),
                kind: store.kind(),
                root: root.clone(),
            };
            let git_info = root.as_deref().map(GitService::detect).unwrap_or_default();

            tasks.sort_by(compare_tasks);
            sort_lists(&mut lists);

            self.store = Some(Box::new(store));
            self.workspace = Some(workspace);
            self.tasks = tasks;
            self.lists = lists;
            self.filter = Filter::All;
            self.list_filter = ListFilter::Any;
            self.tag_filter = None;
            self.query.clear();
            self.git.reset(git_info);
            self.watch_rx = watch_rx;
            self.watch_pending = None;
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

    pub fn execute(&mut self, command: Command) -> Result<Outcome, EngineError> {
        match command {
            Command::CreateTask { title, list } => self.create_task(title, list),
            Command::UpdateTask { key, patch } => self.update_task(&key, patch),
            Command::ToggleStatus { key } => self.toggle_status(&key),
            Command::DeleteTask { key } => self.delete_task(&key),
            Command::MoveTaskToList { key, list } => self.move_task_to_list(&key, list),
            Command::CreateList { name } => self.create_list(name),
            Command::RenameList { from, to } => self.rename_list(from, to),
            Command::DeleteList { name } => self.delete_list(name),
            Command::SelectTask { key } => self.select_task(key),
            Command::SetFilter { filter } => {
                self.filter = filter;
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
            Command::OpenWorkspace { path } => self.open_workspace(path),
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

    /// Resolves a user-provided list name to the canonical folder name.
    fn canonical_list(&self, list: Option<String>) -> Result<Option<String>, EngineError> {
        let Some(raw) = list else {
            return Ok(None);
        };
        let name = raw.trim().to_owned();
        validate_list_name(&name)?;
        self.lists
            .iter()
            .find(|existing| existing.eq_ignore_ascii_case(&name))
            .cloned()
            .map(Some)
            .ok_or(EngineError::ListNotFound(name))
    }

    fn create_task(&mut self, title: String, list: Option<String>) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let list = self.canonical_list(list)?;
        let title = title.trim();
        validate_title(title)?;

        let today = self.today();
        let base = task_id_for(title, today);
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
        task.tags = Vec::new();
        task.list = list.clone();
        let key = task.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks.push(task);
        self.tasks.sort_by(compare_tasks);
        self.filter = Filter::All;
        self.tag_filter = None;
        self.query.clear();
        if let Some(list) = &list {
            self.list_filter = ListFilter::List(list.clone());
        } else if self.list_filter.name().is_some() {
            self.list_filter = ListFilter::Inbox;
        }
        self.selected_key = Some(key.clone());
        Ok(Outcome::created(key))
    }

    fn update_task(&mut self, key: &str, patch: TaskPatch) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;

        let mut task = self.tasks[index].clone();
        task.apply_patch(&patch);
        validate_title(&task.title)?;
        let key = task.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        self.tasks.sort_by(compare_tasks);
        Ok(Outcome::updated(key))
    }

    fn toggle_status(&mut self, key: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;
        let mut task = self.tasks[index].clone();
        task.status = task.status.toggled();
        let key = task.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.write_task(&task)?;
        self.tasks[index] = task;
        self.tasks.sort_by(compare_tasks);
        Ok(Outcome::updated(key))
    }

    fn delete_task(&mut self, key: &str) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let index = self
            .tasks
            .iter()
            .position(|task| task.key() == key)
            .ok_or_else(|| EngineError::TaskNotFound(key.to_owned()))?;

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.delete_task(key)?;
        self.tasks.remove(index);
        if self.selected_key.as_deref() == Some(key) {
            self.selected_key = self.first_open_task_key();
        }
        Ok(Outcome::notice("Task deleted"))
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
        let new_key = task.key();

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.move_task(key, &task)?;
        self.tasks[index] = task;
        self.tasks.sort_by(compare_tasks);
        if self.selected_key.as_deref() == Some(key) {
            self.selected_key = Some(new_key.clone());
        }

        let label = target.as_deref().unwrap_or("Inbox");
        Ok(Outcome::updated_with_notice(
            new_key,
            format!("Moved to {label}"),
        ))
    }

    fn create_list(&mut self, name: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let name = name.trim().to_owned();
        validate_list_name(&name)?;
        if self
            .lists
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            return Err(EngineError::ListExists(name));
        }

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.create_list(&name)?;
        self.lists.push(name.clone());
        sort_lists(&mut self.lists);
        self.list_filter = ListFilter::List(name.clone());
        Ok(Outcome::notice(format!("List '{name}' created")))
    }

    fn rename_list(&mut self, from: String, to: String) -> Result<Outcome, EngineError> {
        self.require_store()?;
        let from = from.trim().to_owned();
        let to = to.trim().to_owned();
        validate_list_name(&to)?;
        if !self.lists.iter().any(|list| list == &from) {
            return Err(EngineError::ListNotFound(from));
        }
        if self
            .lists
            .iter()
            .any(|list| list != &from && list.eq_ignore_ascii_case(&to))
        {
            return Err(EngineError::ListExists(to));
        }

        let remapped_selection = self.selected_key.as_deref().and_then(|key| {
            let (list, id) = split_task_key(key)?;
            (list == Some(from.as_str())).then(|| task_key(Some(&to), id))
        });

        let store = self.store.as_mut().ok_or(EngineError::NoWorkspace)?;
        store.rename_list(&from, &to)?;

        if let Some(key) = remapped_selection {
            self.selected_key = Some(key);
        }
        let active_from = matches!(
            &self.list_filter,
            ListFilter::List(active) if active == &from
        );
        if active_from {
            self.list_filter = ListFilter::List(to.clone());
        }
        self.reload_from_store(true)?;
        Ok(Outcome::notice(format!("List renamed to '{to}'")))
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
        self.lists.retain(|list| list != &name);

        if matches!(&self.list_filter, ListFilter::List(active) if active == &name) {
            self.list_filter = ListFilter::Inbox;
        }

        let noun = if moved == 1 { "task" } else { "tasks" };
        Ok(Outcome::notice(format!(
            "List deleted · {moved} {noun} moved to Inbox"
        )))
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

    fn refresh(&mut self) -> Result<Outcome, EngineError> {
        self.reload_from_store(true)?;
        Ok(Outcome::notice("Refreshed from disk"))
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
        let (mut tasks, mut lists) = {
            let Some(store) = self.store.as_ref() else {
                return Ok(());
            };
            (store.list_tasks()?, store.list_lists()?)
        };
        tasks.sort_by(compare_tasks);
        sort_lists(&mut lists);
        self.tasks = tasks;
        self.lists = lists;

        if let ListFilter::List(name) = &self.list_filter {
            if !self.lists.iter().any(|list| list == name) {
                self.list_filter = ListFilter::Any;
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

fn sort_lists(lists: &mut [String]) {
    lists.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Priority, Status};

    fn engine_with_temp_workspace() -> (Engine, tempfile::TempDir) {
        let dir = crate::test_support::tempdir();
        let mut engine = Engine::new();
        engine.open_workspace(dir.path().to_path_buf()).unwrap();
        (engine, dir)
    }

    #[test]
    fn sample_engine_has_seeded_tasks_and_selection() {
        let engine = Engine::sample();
        assert_eq!(engine.tasks().len(), 3);
        assert!(engine.selected_task().is_some());
        assert!(engine.selected_task().is_some_and(|task| !task.is_done()));
        assert_eq!(engine.counts().all, 3);
        assert!(!engine.tag_counts().is_empty());
        assert_eq!(engine.lists(), &["Personal".to_owned(), "Work".to_owned()]);
        assert!(engine
            .tasks()
            .iter()
            .any(|task| task.list.as_deref() == Some("Work")));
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
        assert_eq!(engine.task(&key).unwrap().status, Status::Done);
        engine
            .execute(Command::ToggleStatus { key: key.clone() })
            .unwrap();
        assert_eq!(engine.task(&key).unwrap().status, Status::Todo);

        engine
            .execute(Command::DeleteTask { key: key.clone() })
            .unwrap();
        assert!(engine.task(&key).is_none());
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
            .execute(Command::CreateList {
                name: "Work".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.lists(), &["Work".to_owned()]);
        assert_eq!(engine.list_filter(), &ListFilter::List("Work".to_owned()));

        let key = engine
            .execute(Command::CreateTask {
                title: "Deep work".to_owned(),
                list: Some("Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let task = engine.task(&key).unwrap();
        assert_eq!(task.list.as_deref(), Some("Work"));
        assert_eq!(task.key(), key);
        let listed_path = dir
            .path()
            .join("tasks/Work")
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
                list: Some("Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        engine
            .execute(Command::DeleteList {
                name: "Work".to_owned(),
            })
            .unwrap();
        assert!(engine.lists().is_empty());
        assert!(!dir.path().join("tasks/Work").exists());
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
        for name in ["One", "Two"] {
            engine
                .execute(Command::CreateList {
                    name: name.to_owned(),
                })
                .unwrap();
        }
        let one = engine
            .execute(Command::CreateTask {
                title: "Shared title".to_owned(),
                list: Some("One".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();
        let two = engine
            .execute(Command::CreateTask {
                title: "Shared title".to_owned(),
                list: Some("Two".to_owned()),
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
            .execute(Command::CreateList {
                name: "Work".to_owned(),
            })
            .unwrap();
        let key = engine
            .execute(Command::CreateTask {
                title: "Brief".to_owned(),
                list: Some("Work".to_owned()),
            })
            .unwrap()
            .created
            .unwrap();

        engine
            .execute(Command::RenameList {
                from: "Work".to_owned(),
                to: "Job".to_owned(),
            })
            .unwrap();
        assert_eq!(engine.lists(), &["Job".to_owned()]);
        assert_eq!(engine.list_filter(), &ListFilter::List("Job".to_owned()));
        let renamed = engine.selected_task().unwrap();
        assert_eq!(renamed.list.as_deref(), Some("Job"));
        assert_eq!(engine.selected_key(), Some(renamed.key().as_str()));
        assert!(renamed.key().starts_with("Job/"));
        assert!(!key.starts_with("Job/"));
        assert!(dir.path().join("tasks/Job").is_dir());
        assert!(!dir.path().join("tasks/Work").exists());
    }

    #[test]
    fn rejects_invalid_lists() {
        let (mut engine, _dir) = engine_with_temp_workspace();
        assert!(matches!(
            engine.execute(Command::CreateList {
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
}
