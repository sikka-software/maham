//! Native filesystem store: one `.md` file per task plus a filesystem watcher.
//!
//! Lists are folders directly inside `<workspace>/tasks/`. A task filed in
//! `Work` lives at `<workspace>/tasks/Work/<task-id>.md`; unfiled tasks live
//! at the root of `tasks/`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::SystemTime;

use notify::{RecursiveMode, Watcher};

use crate::markdown::parse_task;
use crate::model::{
    is_valid_list_name, is_valid_task_id, list_key, split_list_key, split_task_key, Task,
    TrashEntry,
};
use crate::view::WorkspaceConfig;

use super::{StoreError, StoreKind, TaskStore};

/// Hidden marker written inside a space folder. It distinguishes a space from
/// a legacy flat list folder and keeps empty spaces alive across restarts.
const SPACE_MARKER: &str = ".maham-space";
/// Hidden marker written inside a folder that groups lists. It distinguishes a
/// folder from an empty list.
const FOLDER_MARKER: &str = ".maham-folder";
/// Hidden folder holding deleted task files and their restore metadata. It is
/// created on the first delete, so workspaces without a trash stay untouched.
const TRASH_DIR: &str = ".maham-trash";
/// Hidden folder holding archived space trees. Its contents are not scanned,
/// so archived spaces disappear from lists, search, and rollups until restored.
const ARCHIVE_DIR: &str = ".maham-archive";
/// Hidden folder holding archived list trees. Kept separate from archived
/// Spaces so a whole-Space archive and single-List archive never collide.
const ARCHIVED_LISTS_DIR: &str = ".maham-list-archive";
/// Hidden folder holding archived folder trees (their lists and tasks).
const ARCHIVED_FOLDERS_DIR: &str = ".maham-folder-archive";
/// Advisory lock file: `"<pid> <epoch-seconds>"`, refreshed on writes. A lock
/// from another process younger than the TTL blocks opening the workspace.
const LOCK_FILE: &str = ".maham-lock";
const LOCK_TTL_SECS: i64 = 30;

/// Writes `bytes` to `path` atomically via a sibling temp file + rename, so
/// a crash mid-write never leaves a torn task/config file.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQUENCE: AtomicU64 = AtomicU64::new(1);
    let temp_name = format!(
        ".tmp-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    let temp = path.with_file_name(temp_name);
    fs::write(&temp, bytes).map_err(|err| StoreError::io(temp.display().to_string(), err))?;
    // Backup-on-write: keep the previous version as `<name>.bak` so a bad
    // write (or a hand edit gone wrong) can be recovered from.
    if path.exists() {
        let backup = path.with_file_name(format!(
            "{}.bak",
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        ));
        let _ = fs::copy(path, backup);
    }
    if let Err(err) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(StoreError::io(path.display().to_string(), err));
    }
    Ok(())
}

fn lock_contents() -> String {
    let epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    format!("{} {epoch}\n", std::process::id())
}

/// Acquires the workspace lock, refusing when another live process holds a
/// fresh lock. Stale locks (crashed processes) are taken over.
fn acquire_lock(tasks_dir: &Path) -> Result<(), StoreError> {
    let lock_path = tasks_dir.join(LOCK_FILE);
    if let Ok(contents) = fs::read_to_string(&lock_path) {
        let mut parts = contents.split_whitespace();
        if let (Some(pid), Some(epoch)) = (parts.next(), parts.next()) {
            if let (Ok(pid), Ok(epoch)) = (pid.parse::<u32>(), epoch.parse::<i64>()) {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_secs() as i64)
                    .unwrap_or(0);
                if pid != std::process::id() && now - epoch < LOCK_TTL_SECS && now >= epoch {
                    return Err(StoreError::Unsupported(format!(
                        "This workspace is open in another Maham window (process {pid}). Close it first, or wait a moment if it crashed."
                    )));
                }
            }
        }
    }
    fs::write(&lock_path, lock_contents())
        .map_err(|err| StoreError::io(lock_path.display().to_string(), err))
}

pub struct FsTaskStore {
    root: PathBuf,
    tasks_dir: PathBuf,
    label: String,
    // Kept alive for as long as the store exists; dropping it stops watching.
    _watcher: Option<notify::RecommendedWatcher>,
    watch_rx: Option<Receiver<()>>,
    /// Only an exclusive store checks, writes, and releases the advisory lock.
    owns_lock: bool,
    /// File stamp -> parsed task. A watcher-triggered reload usually follows a
    /// single external write, but the store still walks the whole workspace:
    /// without this cache every reload re-read and re-parsed every note
    /// (~9k files), which is what made large workspaces feel laggy.
    task_cache: RefCell<HashMap<PathBuf, CachedTask>>,
    /// Paths touched by the current `list_tasks` walk (for cache eviction).
    cache_seen: RefCell<std::collections::HashSet<PathBuf>>,
}

/// A parsed task plus the file stamp it was parsed from.
struct CachedTask {
    modified: Option<SystemTime>,
    len: u64,
    task: Task,
}

impl FsTaskStore {
    /// Opens (and creates, when needed) a workspace folder and its `tasks/`
    /// subdirectory.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, StoreError> {
        Self::open_with_lock(root, true)
    }

    /// Opens a workspace without taking the exclusive advisory lock. Intended
    /// for long-lived adapters that refresh from disk before each operation
    /// and may run alongside the desktop app; a shared store neither checks
    /// nor writes the workspace lock file.
    pub fn open_shared(root: impl Into<PathBuf>) -> Result<Self, StoreError> {
        Self::open_with_lock(root, false)
    }

    fn open_with_lock(root: impl Into<PathBuf>, owns_lock: bool) -> Result<Self, StoreError> {
        let root = root.into();
        if !root.exists() {
            fs::create_dir_all(&root)
                .map_err(|err| StoreError::io(root.display().to_string(), err))?;
        }
        let root = fs::canonicalize(&root).unwrap_or(root);
        let tasks_dir = root.join("tasks");
        fs::create_dir_all(&tasks_dir)
            .map_err(|err| StoreError::io(tasks_dir.display().to_string(), err))?;
        migrate_legacy_lists(&tasks_dir);
        if owns_lock {
            acquire_lock(&tasks_dir)?;
        }

        let (tx, watch_rx) = mpsc::channel();
        let mut watcher =
            notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
                if let Ok(event) = result {
                    use notify::EventKind;
                    if !matches!(
                        event.kind,
                        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                    ) {
                        return;
                    }
                    // Only task notes matter. Every task write also rewrites the
                    // advisory lock file and atomic writes leave temp files next
                    // to the note; waking the app for those made it re-scan the
                    // whole workspace for nothing.
                    let relevant = event.paths.is_empty()
                        || event.paths.iter().any(|path| {
                            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                            !name.starts_with('.')
                                && (path.is_dir()
                                    || path
                                        .extension()
                                        .and_then(|ext| ext.to_str())
                                        .is_some_and(|ext| ext.eq_ignore_ascii_case("md")))
                        });
                    if relevant {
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
            owns_lock,
            task_cache: RefCell::new(HashMap::new()),
            cache_seen: RefCell::new(std::collections::HashSet::new()),
        })
    }

    pub fn root_path(&self) -> &Path {
        &self.root
    }

    /// Releases the advisory lock on clean shutdown so reopening the workspace
    /// right away never reports that another Maham window still owns it.
    fn release_lock(&self) {
        let lock_path = self.tasks_dir.join(LOCK_FILE);
        if let Ok(contents) = fs::read_to_string(&lock_path) {
            let owner = contents
                .split_whitespace()
                .next()
                .and_then(|pid| pid.parse::<u32>().ok());
            if owner == Some(std::process::id()) {
                let _ = fs::remove_file(lock_path);
            }
        }
    }

    pub fn tasks_dir(&self) -> &Path {
        &self.tasks_dir
    }

    fn task_path(&self, key: &str) -> Result<PathBuf, StoreError> {
        let (space, list, id) =
            split_task_key(key).ok_or_else(|| StoreError::InvalidId(key.to_owned()))?;
        let identity = match (space, list) {
            (Some(space), Some(list)) => Some(list_key(space, list)),
            (None, Some(list)) => Some(list.to_owned()),
            _ => None,
        };
        self.task_path_for(identity.as_deref(), id)
    }

    fn task_path_for(&self, list: Option<&str>, id: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_task_id(id) {
            return Err(StoreError::InvalidId(id.to_owned()));
        }
        let mut path = match list {
            Some(list) => self.list_dir(list)?,
            None => self.tasks_dir.clone(),
        };
        path.push(format!("{id}.md"));
        Ok(path)
    }

    fn list_dir(&self, list: &str) -> Result<PathBuf, StoreError> {
        let (space, rest) =
            split_list_key(list).ok_or_else(|| StoreError::InvalidList(list.to_owned()))?;
        let mut path = self.tasks_dir.clone();
        if let Some(space) = space {
            path.push(space);
        }
        for segment in rest.split('/') {
            path.push(segment);
        }
        Ok(path)
    }

    fn folder_dir(&self, folder: &str) -> Result<PathBuf, StoreError> {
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
        Ok(self.tasks_dir.join(space).join(rest))
    }

    fn space_dir(&self, name: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_list_name(name) {
            return Err(StoreError::InvalidSpace(name.to_owned()));
        }
        Ok(self.tasks_dir.join(name))
    }

    fn archive_dir(&self) -> PathBuf {
        self.tasks_dir.join(ARCHIVE_DIR)
    }

    fn archived_lists_dir(&self) -> PathBuf {
        self.tasks_dir.join(ARCHIVED_LISTS_DIR)
    }

    fn archived_folders_dir(&self) -> PathBuf {
        self.tasks_dir.join(ARCHIVED_FOLDERS_DIR)
    }

    fn archived_folder_dir(&self, folder: &str) -> Result<PathBuf, StoreError> {
        let (space, rest) = split_list_key(folder)
            .filter(|(space, _)| space.is_some())
            .ok_or_else(|| StoreError::InvalidList(folder.to_owned()))?;
        let mut path = self.archived_folders_dir();
        path.push(space.unwrap_or_default());
        for segment in rest.split('/') {
            path.push(segment);
        }
        Ok(path)
    }

    fn archived_list_dir(&self, list: &str) -> Result<PathBuf, StoreError> {
        let (space, rest) = split_list_key(list)
            .filter(|(space, _)| space.is_some())
            .ok_or_else(|| StoreError::InvalidList(list.to_owned()))?;
        let mut path = self.archived_lists_dir();
        path.push(space.unwrap_or_default());
        for segment in rest.split('/') {
            path.push(segment);
        }
        Ok(path)
    }

    fn config_path(&self) -> PathBuf {
        self.tasks_dir.join(".maham.yaml")
    }

    fn trash_dir(&self) -> PathBuf {
        self.tasks_dir.join(TRASH_DIR)
    }

    /// Path of a trashed file. `trash_id` comes back from persisted metadata,
    /// so validate it before joining it onto the workspace path.
    fn trash_path(&self, trash_id: &str, extension: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_task_id(trash_id) {
            return Err(StoreError::InvalidId(trash_id.to_owned()));
        }
        Ok(self.trash_dir().join(format!("{trash_id}.{extension}")))
    }

    fn remove_trash_file(path: &Path) -> Result<(), StoreError> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(StoreError::io(path.display().to_string(), err)),
        }
    }

    /// Forgets a cached parse after this store changed the file itself, so a
    /// same-tick write can never be served from the previous parse.
    fn invalidate_task_cache(&self, path: &Path) {
        self.task_cache.borrow_mut().remove(path);
    }

    /// Parses a task file, reusing the previous parse when the file's stamp
    /// (mtime + length) is unchanged. A path that moved lists is a new key, and
    /// `list` is always re-applied because it comes from the location.
    fn load_task_cached(
        &self,
        path: &Path,
        id: &str,
        list: Option<&str>,
    ) -> Result<Task, StoreError> {
        let meta =
            fs::metadata(path).map_err(|err| StoreError::io(path.display().to_string(), err))?;
        let modified = meta.modified().ok();
        let len = meta.len();
        self.cache_seen.borrow_mut().insert(path.to_path_buf());
        let stamp_matches = self.task_cache.borrow().get(path).is_some_and(|cached| {
            cached.len == len && cached.modified == modified && cached.task.id == id
        });
        if stamp_matches {
            let mut task = self
                .task_cache
                .borrow()
                .get(path)
                .map(|cached| cached.task.clone())
                .expect("checked above");
            task.list = list.map(str::to_owned);
            return Ok(task);
        }
        match read_task_file(path, id, list) {
            Ok(task) => {
                self.task_cache.borrow_mut().insert(
                    path.to_path_buf(),
                    CachedTask {
                        modified,
                        len,
                        task: task.clone(),
                    },
                );
                Ok(task)
            }
            Err(err) => {
                // Drop the stale entry so a later edit can be picked up.
                self.task_cache.borrow_mut().remove(path);
                Err(err)
            }
        }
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
            match self.load_task_cached(&path, id, list) {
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

impl Drop for FsTaskStore {
    fn drop(&mut self) {
        if self.owns_lock {
            self.release_lock();
        }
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
        self.cache_seen.borrow_mut().clear();
        self.read_tasks_in_dir(&self.tasks_dir, None, &mut tasks, false)?;
        for list in self.list_lists()? {
            let dir = self.list_dir(&list)?;
            self.read_tasks_in_dir(&dir, Some(&list), &mut tasks, true)?;
        }
        // Forget notes that disappeared so the cache cannot grow without bound.
        let seen = self.cache_seen.borrow();
        self.task_cache
            .borrow_mut()
            .retain(|path, _| seen.contains(path));
        tasks.sort_by_key(|task| task.key());
        Ok(tasks)
    }

    fn read_task(&self, key: &str) -> Result<Task, StoreError> {
        let (space, list, id) =
            split_task_key(key).ok_or_else(|| StoreError::InvalidId(key.to_owned()))?;
        let identity = match (space, list) {
            (Some(space), Some(list)) => Some(list_key(space, list)),
            (None, Some(list)) => Some(list.to_owned()),
            _ => None,
        };
        let path = self.task_path_for(identity.as_deref(), id)?;
        if !path.exists() {
            return Err(StoreError::NotFound(key.to_owned()));
        }
        read_task_file(&path, id, identity.as_deref())
    }

    fn write_task(&mut self, task: &Task) -> Result<(), StoreError> {
        let path = self.task_path_for(task.list.as_deref(), &task.id)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| StoreError::io(parent.display().to_string(), err))?;
        }
        let contents = crate::markdown::serialize_task(task);
        write_atomic(&path, contents.as_bytes())?;
        self.invalidate_task_cache(&path);
        if self.owns_lock {
            let _ = fs::write(self.tasks_dir.join(LOCK_FILE), lock_contents());
        }
        Ok(())
    }

    fn delete_task(&mut self, key: &str) -> Result<(), StoreError> {
        let path = self.task_path(key)?;
        if !path.exists() {
            return Err(StoreError::NotFound(key.to_owned()));
        }
        let removed =
            fs::remove_file(&path).map_err(|err| StoreError::io(path.display().to_string(), err));
        if removed.is_ok() {
            self.invalidate_task_cache(&path);
        }
        removed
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
        let renamed =
            fs::rename(&from, &to).map_err(|err| StoreError::io(from.display().to_string(), err));
        if renamed.is_ok() {
            self.invalidate_task_cache(&from);
            self.invalidate_task_cache(&to);
        }
        renamed
    }

    fn list_trash(&self) -> Result<Vec<TrashEntry>, StoreError> {
        let dir = self.trash_dir();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(StoreError::io(dir.display().to_string(), err)),
        };

        let mut trash = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_metadata = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
            if !is_metadata {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if !is_valid_task_id(stem) {
                continue;
            }
            // A sidecar without its Markdown file has nothing to restore.
            if !dir.join(format!("{stem}.md")).is_file() {
                continue;
            }
            let raw = match fs::read_to_string(&path) {
                Ok(raw) => raw,
                Err(err) => {
                    eprintln!("maham: skipping {}: {err}", path.display());
                    continue;
                }
            };
            let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
            match serde_json::from_str::<TrashEntry>(raw) {
                Ok(mut entry) => {
                    // The file stem is the identity used by restore and purge;
                    // ignore an id that was edited inside the sidecar.
                    entry.id = stem.to_owned();
                    trash.push(entry);
                }
                Err(err) => eprintln!("maham: skipping {}: {err}", path.display()),
            }
        }
        trash.sort_by(|a, b| {
            b.deleted_at
                .cmp(&a.deleted_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(trash)
    }

    fn trash_task(&mut self, key: &str, entry: &TrashEntry) -> Result<(), StoreError> {
        let source = self.task_path(key)?;
        if !source.exists() {
            return Err(StoreError::NotFound(key.to_owned()));
        }
        let dir = self.trash_dir();
        fs::create_dir_all(&dir).map_err(|err| StoreError::io(dir.display().to_string(), err))?;
        let target = self.trash_path(&entry.id, "md")?;
        let metadata = self.trash_path(&entry.id, "json")?;
        if target.exists() {
            return Err(StoreError::TaskExists(target.display().to_string()));
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))?;

        let json = serde_json::to_string_pretty(entry).map_err(|err| StoreError::Parse {
            path: metadata.display().to_string(),
            message: err.to_string(),
        })?;
        if let Err(err) = fs::write(&metadata, json) {
            // Keep the task in its original place if its metadata cannot be
            // written, so a failed delete never strands the file in the trash.
            let _ = fs::rename(&target, &source);
            return Err(StoreError::io(metadata.display().to_string(), err));
        }
        Ok(())
    }

    fn restore_trash(
        &mut self,
        entry: &TrashEntry,
        list: Option<&str>,
        id: &str,
    ) -> Result<(), StoreError> {
        let source = self.trash_path(&entry.id, "md")?;
        let metadata = self.trash_path(&entry.id, "json")?;
        if !source.exists() {
            return Err(StoreError::TrashNotFound(entry.id.clone()));
        }
        let target = self.task_path_for(list, id)?;
        if target.exists() {
            return Err(StoreError::TaskExists(target.display().to_string()));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| StoreError::io(parent.display().to_string(), err))?;
        }
        // Recreate the markers that distinguish a space and a folder from a
        // legacy flat list, so a restored folder-nested list is scanned as the
        // same identity it had before deletion.
        if let Some((Some(space), rest)) = list.and_then(split_list_key) {
            let space_dir = self.tasks_dir.join(space);
            let space_marker = space_dir.join(SPACE_MARKER);
            if !space_marker.exists() {
                fs::write(&space_marker, "Maham space\n")
                    .map_err(|err| StoreError::io(space_marker.display().to_string(), err))?;
            }
            if let Some((folder, _)) = rest.split_once('/') {
                let folder_marker = space_dir.join(folder).join(FOLDER_MARKER);
                if !folder_marker.exists() {
                    fs::write(&folder_marker, "Maham folder\n")
                        .map_err(|err| StoreError::io(folder_marker.display().to_string(), err))?;
                }
            }
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))?;
        Self::remove_trash_file(&metadata)?;
        let _ = fs::remove_dir(self.trash_dir());
        Ok(())
    }

    fn purge_trash(&mut self, trash_id: &str) -> Result<(), StoreError> {
        let file = self.trash_path(trash_id, "md")?;
        let metadata = self.trash_path(trash_id, "json")?;
        Self::remove_trash_file(&file)?;
        Self::remove_trash_file(&metadata)?;
        let _ = fs::remove_dir(self.trash_dir());
        Ok(())
    }

    fn empty_trash(&mut self) -> Result<(), StoreError> {
        let dir = self.trash_dir();
        match fs::remove_dir_all(&dir) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(StoreError::io(dir.display().to_string(), err)),
        }
    }

    fn list_spaces(&self) -> Result<Vec<String>, StoreError> {
        let entries = fs::read_dir(&self.tasks_dir)
            .map_err(|err| StoreError::io(self.tasks_dir.display().to_string(), err))?;
        let mut spaces = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
            if !is_dir {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !is_valid_list_name(name) || name.starts_with('.') {
                continue;
            }
            let has_marker = path.join(SPACE_MARKER).exists();
            let has_markdown = dir_has_markdown(&path);
            // A legacy flat list has Markdown files directly in it. Everything
            // else (a marker or child list folders) is a space.
            if has_marker || !has_markdown {
                spaces.push(name.to_owned());
            }
        }
        spaces.sort_by_key(|name| name.to_lowercase());
        Ok(spaces)
    }

    fn create_space(&mut self, name: &str) -> Result<(), StoreError> {
        let path = self.space_dir(name)?;
        if path.exists() {
            return Err(StoreError::SpaceExists(name.to_owned()));
        }
        fs::create_dir(&path).map_err(|err| StoreError::io(path.display().to_string(), err))?;
        let marker = path.join(SPACE_MARKER);
        fs::write(&marker, "Maham space\n")
            .map_err(|err| StoreError::io(marker.display().to_string(), err))
    }

    fn rename_space(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        let source = self.space_dir(from)?;
        let target = self.space_dir(to)?;
        if !source.is_dir() || !is_space_dir(&source) {
            return Err(StoreError::SpaceNotFound(from.to_owned()));
        }
        if target.exists() && !from.eq_ignore_ascii_case(to) {
            return Err(StoreError::SpaceExists(to.to_owned()));
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))
    }

    fn delete_space(&mut self, name: &str) -> Result<(), StoreError> {
        let path = self.space_dir(name)?;
        if !path.is_dir() || !is_space_dir(&path) {
            return Err(StoreError::SpaceNotFound(name.to_owned()));
        }
        let mut entries =
            fs::read_dir(&path).map_err(|err| StoreError::io(path.display().to_string(), err))?;
        if entries.any(|entry| {
            entry
                .ok()
                .and_then(|entry| entry.file_name().into_string().ok())
                .is_some_and(|name| name != SPACE_MARKER)
        }) {
            return Err(StoreError::SpaceNotEmpty(name.to_owned()));
        }
        fs::remove_dir_all(&path).map_err(|err| StoreError::io(path.display().to_string(), err))
    }

    fn list_archived_spaces(&self) -> Result<Vec<String>, StoreError> {
        let dir = self.archive_dir();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(StoreError::io(dir.display().to_string(), err)),
        };
        let mut spaces = Vec::new();
        for entry in entries.flatten() {
            let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if is_dir && is_valid_list_name(&name) {
                spaces.push(name);
            }
        }
        spaces.sort_by_key(|name| name.to_lowercase());
        Ok(spaces)
    }

    fn archive_space(&mut self, name: &str) -> Result<(), StoreError> {
        let source = self.space_dir(name)?;
        if !source.is_dir() || !is_space_dir(&source) {
            return Err(StoreError::SpaceNotFound(name.to_owned()));
        }
        let archive = self.archive_dir();
        fs::create_dir_all(&archive)
            .map_err(|err| StoreError::io(archive.display().to_string(), err))?;
        let target = archive.join(name);
        if target.exists() {
            return Err(StoreError::SpaceExists(name.to_owned()));
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))
    }

    fn restore_space(&mut self, name: &str) -> Result<(), StoreError> {
        let source = self.archive_dir().join(name);
        if !source.is_dir() {
            return Err(StoreError::SpaceNotFound(name.to_owned()));
        }
        let target = self.space_dir(name)?;
        if target.exists() {
            return Err(StoreError::SpaceExists(name.to_owned()));
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))
    }

    fn list_archived_lists(&self) -> Result<Vec<String>, StoreError> {
        let root = self.archived_lists_dir();
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(StoreError::io(root.display().to_string(), err)),
        };
        let mut lists = Vec::new();
        for space_entry in entries.flatten() {
            if !space_entry
                .file_type()
                .map(|kind| kind.is_dir())
                .unwrap_or(false)
            {
                continue;
            }
            let Some(space) = space_entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !is_valid_list_name(&space) || space.starts_with('.') {
                continue;
            }
            let Ok(children) = fs::read_dir(space_entry.path()) else {
                continue;
            };
            for child in children.flatten() {
                if !child.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                    continue;
                }
                let Some(child_name) = child.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if !is_valid_list_name(&child_name) || child_name.starts_with('.') {
                    continue;
                }
                if child.path().join(FOLDER_MARKER).exists() {
                    let Ok(grandchildren) = fs::read_dir(child.path()) else {
                        continue;
                    };
                    for grandchild in grandchildren.flatten() {
                        let is_list = grandchild
                            .file_type()
                            .map(|kind| kind.is_dir())
                            .unwrap_or(false);
                        let Some(list_name) = grandchild.file_name().to_str().map(str::to_owned)
                        else {
                            continue;
                        };
                        if is_list && is_valid_list_name(&list_name) && !list_name.starts_with('.')
                        {
                            lists.push(format!("{space}/{child_name}/{list_name}"));
                        }
                    }
                } else {
                    lists.push(format!("{space}/{child_name}"));
                }
            }
        }
        lists.sort_by_key(|name| name.to_lowercase());
        Ok(lists)
    }

    fn archive_list(&mut self, list: &str) -> Result<(), StoreError> {
        if !self.list_lists()?.iter().any(|existing| existing == list) {
            return Err(StoreError::ListNotFound(list.to_owned()));
        }
        let source = self.list_dir(list)?;
        let target = self.archived_list_dir(list)?;
        if target.exists() {
            return Err(StoreError::ListExists(list.to_owned()));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| StoreError::io(parent.display().to_string(), err))?;
            // Nested lists need the folder marker so the archive scanner can
            // tell a folder level from a list level.
            let (_, rest) =
                split_list_key(list).ok_or_else(|| StoreError::InvalidList(list.to_owned()))?;
            if rest.contains('/') {
                let marker = parent.join(FOLDER_MARKER);
                if !marker.exists() {
                    fs::write(&marker, "Maham folder\n")
                        .map_err(|err| StoreError::io(marker.display().to_string(), err))?;
                }
            }
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))
    }

    fn restore_list(&mut self, list: &str) -> Result<(), StoreError> {
        let source = self.archived_list_dir(list)?;
        if !source.is_dir() {
            return Err(StoreError::ListNotFound(list.to_owned()));
        }
        let target = self.list_dir(list)?;
        if target.exists() {
            return Err(StoreError::ListExists(list.to_owned()));
        }
        let (space, rest) = split_list_key(list)
            .filter(|(space, _)| space.is_some())
            .ok_or_else(|| StoreError::InvalidList(list.to_owned()))?;
        let space_dir = self.space_dir(space.unwrap_or_default())?;
        fs::create_dir_all(&space_dir)
            .map_err(|err| StoreError::io(space_dir.display().to_string(), err))?;
        let space_marker = space_dir.join(SPACE_MARKER);
        if !space_marker.exists() {
            fs::write(&space_marker, "Maham space\n")
                .map_err(|err| StoreError::io(space_marker.display().to_string(), err))?;
        }
        if let Some((folder, _)) = rest.split_once('/') {
            let folder_dir = space_dir.join(folder);
            fs::create_dir_all(&folder_dir)
                .map_err(|err| StoreError::io(folder_dir.display().to_string(), err))?;
            let folder_marker = folder_dir.join(FOLDER_MARKER);
            if !folder_marker.exists() {
                fs::write(&folder_marker, "Maham folder\n")
                    .map_err(|err| StoreError::io(folder_marker.display().to_string(), err))?;
            }
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))?;
        if let Some(parent) = source.parent() {
            let archive_root = self.archived_lists_dir();
            let mut current = parent.to_path_buf();
            while current != archive_root {
                let only_marker = fs::read_dir(&current)
                    .map(|entries| {
                        entries
                            .flatten()
                            .all(|entry| entry.file_name() == FOLDER_MARKER)
                    })
                    .unwrap_or(false);
                if only_marker {
                    let _ = fs::remove_file(current.join(FOLDER_MARKER));
                }
                if fs::remove_dir(&current).is_err() {
                    break;
                }
                let Some(next) = current.parent() else {
                    break;
                };
                current = next.to_path_buf();
            }
        }
        Ok(())
    }

    fn list_archived_folders(&self) -> Result<Vec<String>, StoreError> {
        let root = self.archived_folders_dir();
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(StoreError::io(root.display().to_string(), err)),
        };
        let mut folders = Vec::new();
        for space_entry in entries.flatten() {
            if !space_entry
                .file_type()
                .map(|kind| kind.is_dir())
                .unwrap_or(false)
            {
                continue;
            }
            let Some(space) = space_entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !is_valid_list_name(&space) || space.starts_with('.') {
                continue;
            }
            let Ok(children) = fs::read_dir(space_entry.path()) else {
                continue;
            };
            for child in children.flatten() {
                if !child.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                    continue;
                }
                let Some(name) = child.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if is_valid_list_name(&name) && !name.starts_with('.') {
                    if child.path().join(FOLDER_MARKER).exists() {
                        folders.push(format!("{space}/{name}"));
                    }
                    let Ok(nested) = fs::read_dir(child.path()) else {
                        continue;
                    };
                    for subfolder in nested.flatten() {
                        if !subfolder
                            .file_type()
                            .map(|kind| kind.is_dir())
                            .unwrap_or(false)
                            || !subfolder.path().join(FOLDER_MARKER).exists()
                        {
                            continue;
                        }
                        let Some(sub_name) = subfolder.file_name().to_str().map(str::to_owned)
                        else {
                            continue;
                        };
                        if is_valid_list_name(&sub_name) && !sub_name.starts_with('.') {
                            folders.push(format!("{space}/{name}/{sub_name}"));
                        }
                    }
                }
            }
        }
        folders.sort_by_key(|name| name.to_lowercase());
        Ok(folders)
    }

    fn archive_folder(&mut self, folder: &str) -> Result<(), StoreError> {
        if !self
            .list_folders()?
            .iter()
            .any(|existing| existing == folder)
        {
            return Err(StoreError::FolderNotFound(folder.to_owned()));
        }
        let source = self.folder_dir(folder)?;
        let target = self.archived_folder_dir(folder)?;
        if target.exists() {
            return Err(StoreError::FolderExists(folder.to_owned()));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| StoreError::io(parent.display().to_string(), err))?;
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))
    }

    fn restore_folder(&mut self, folder: &str) -> Result<(), StoreError> {
        let source = self.archived_folder_dir(folder)?;
        if !source.is_dir() {
            return Err(StoreError::FolderNotFound(folder.to_owned()));
        }
        let target = self.folder_dir(folder)?;
        if target.exists() {
            return Err(StoreError::FolderExists(folder.to_owned()));
        }
        let (space, _) = split_list_key(folder)
            .filter(|(space, _)| space.is_some())
            .ok_or_else(|| StoreError::InvalidList(folder.to_owned()))?;
        let space_dir = self.space_dir(space.unwrap_or_default())?;
        fs::create_dir_all(&space_dir)
            .map_err(|err| StoreError::io(space_dir.display().to_string(), err))?;
        let space_marker = space_dir.join(SPACE_MARKER);
        if !space_marker.exists() {
            fs::write(&space_marker, "Maham space\n")
                .map_err(|err| StoreError::io(space_marker.display().to_string(), err))?;
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))?;
        if let Some(parent) = source.parent() {
            let archive_root = self.archived_folders_dir();
            let mut current = parent.to_path_buf();
            while current != archive_root {
                if fs::remove_dir(&current).is_err() {
                    break;
                }
                let Some(next) = current.parent() else {
                    break;
                };
                current = next.to_path_buf();
            }
        }
        Ok(())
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
            if !is_valid_list_name(name) || name.starts_with('.') {
                continue;
            }
            if dir_has_markdown(&path) {
                // Legacy flat list.
                lists.push(name.to_owned());
                continue;
            }
            let Ok(children) = fs::read_dir(&path) else {
                continue;
            };
            for child in children.flatten() {
                let child_path = child.path();
                let is_child_dir = child.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
                if !is_child_dir {
                    continue;
                }
                let Some(child_name) = child_path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                if !is_valid_list_name(child_name) || child_name.starts_with('.') {
                    continue;
                }
                if child_path.join(FOLDER_MARKER).exists() {
                    collect_list_dirs(&child_path, name, child_name, &mut lists);
                } else {
                    lists.push(list_key(name, child_name));
                }
            }
        }
        lists.sort_by_key(|name| name.to_lowercase());
        Ok(lists)
    }

    fn list_folders(&self) -> Result<Vec<String>, StoreError> {
        let entries = fs::read_dir(&self.tasks_dir)
            .map_err(|err| StoreError::io(self.tasks_dir.display().to_string(), err))?;
        let mut folders = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
            if !is_dir {
                continue;
            }
            let Some(space) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !is_valid_list_name(space) || space.starts_with('.') {
                continue;
            }
            // Only spaces can hold folders. Legacy flat lists have Markdown
            // directly inside them.
            if dir_has_markdown(&path) {
                continue;
            }
            let Ok(children) = fs::read_dir(&path) else {
                continue;
            };
            for child in children.flatten() {
                let child_path = child.path();
                let is_child_dir = child.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
                if !is_child_dir || !child_path.join(FOLDER_MARKER).exists() {
                    continue;
                }
                let Some(name) = child_path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                if is_valid_list_name(name) && !name.starts_with('.') {
                    folders.push(list_key(space, name));
                    let Ok(nested) = fs::read_dir(&child_path) else {
                        continue;
                    };
                    for subfolder in nested.flatten() {
                        let subfolder_path = subfolder.path();
                        if !subfolder
                            .file_type()
                            .map(|kind| kind.is_dir())
                            .unwrap_or(false)
                            || !subfolder_path.join(FOLDER_MARKER).exists()
                        {
                            continue;
                        }
                        let Some(subfolder_name) =
                            subfolder_path.file_name().and_then(|name| name.to_str())
                        else {
                            continue;
                        };
                        if is_valid_list_name(subfolder_name) && !subfolder_name.starts_with('.') {
                            folders.push(list_key(space, &format!("{name}/{subfolder_name}")));
                        }
                    }
                }
            }
        }
        folders.sort_by_key(|name| name.to_lowercase());
        Ok(folders)
    }

    fn create_folder(&mut self, folder: &str) -> Result<(), StoreError> {
        let path = self.folder_dir(folder)?;
        let (space, _) =
            split_list_key(folder).ok_or_else(|| StoreError::InvalidList(folder.to_owned()))?;
        let Some(space) = space else {
            return Err(StoreError::InvalidList(
                "A folder must belong to a space".to_owned(),
            ));
        };
        if !self.space_dir(space)?.is_dir() {
            return Err(StoreError::SpaceNotFound(space.to_owned()));
        }
        if path.exists() {
            return Err(StoreError::FolderExists(folder.to_owned()));
        }
        fs::create_dir(&path).map_err(|err| StoreError::io(path.display().to_string(), err))?;
        let marker = path.join(FOLDER_MARKER);
        fs::write(&marker, "Maham folder\n")
            .map_err(|err| StoreError::io(marker.display().to_string(), err))
    }

    fn rename_folder(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        let source = self.folder_dir(from)?;
        let target = self.folder_dir(to)?;
        if !source.is_dir() || !source.join(FOLDER_MARKER).exists() {
            return Err(StoreError::FolderNotFound(from.to_owned()));
        }
        if target.exists() && !from.eq_ignore_ascii_case(to) {
            return Err(StoreError::FolderExists(to.to_owned()));
        }
        if let Some((Some(space), _)) = split_list_key(to) {
            if !self.space_dir(space)?.is_dir() {
                return Err(StoreError::SpaceNotFound(space.to_owned()));
            }
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))
    }

    fn delete_folder(&mut self, folder: &str) -> Result<(), StoreError> {
        let path = self.folder_dir(folder)?;
        if !path.is_dir() || !path.join(FOLDER_MARKER).exists() {
            return Err(StoreError::FolderNotFound(folder.to_owned()));
        }
        let mut entries =
            fs::read_dir(&path).map_err(|err| StoreError::io(path.display().to_string(), err))?;
        if entries.any(|entry| {
            entry
                .ok()
                .and_then(|entry| entry.file_name().into_string().ok())
                .is_some_and(|name| name != FOLDER_MARKER)
        }) {
            return Err(StoreError::FolderNotEmpty(folder.to_owned()));
        }
        fs::remove_dir_all(&path).map_err(|err| StoreError::io(path.display().to_string(), err))
    }

    fn create_list(&mut self, list: &str) -> Result<(), StoreError> {
        let (space, rest) =
            split_list_key(list).ok_or_else(|| StoreError::InvalidList(list.to_owned()))?;
        let Some(space) = space else {
            return Err(StoreError::InvalidList(
                "A list must belong to a space".to_owned(),
            ));
        };
        let space_path = self.space_dir(space)?;
        if !space_path.is_dir() {
            return Err(StoreError::SpaceNotFound(space.to_owned()));
        }
        let mut path = space_path;
        let mut segments: Vec<&str> = rest.split('/').collect();
        let list_name = segments
            .pop()
            .ok_or_else(|| StoreError::InvalidList("A list needs a name".to_owned()))?;
        for folder in &segments {
            path.push(folder);
            if !path.join(FOLDER_MARKER).exists() {
                return Err(StoreError::FolderNotFound(list_key(space, folder)));
            }
        }
        path.push(list_name);
        if path.exists() {
            return Err(StoreError::ListExists(list.to_owned()));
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
        if let Some((Some(space), rest)) = split_list_key(to) {
            let mut target_parent = self.space_dir(space)?;
            if !target_parent.is_dir() {
                return Err(StoreError::SpaceNotFound(space.to_owned()));
            }
            if let Some((folder, _)) = rest.split_once('/') {
                target_parent = target_parent.join(folder);
                if !target_parent.join(FOLDER_MARKER).exists() {
                    return Err(StoreError::FolderNotFound(list_key(space, folder)));
                }
            }
        }
        fs::rename(&source, &target)
            .map_err(|err| StoreError::io(source.display().to_string(), err))
    }

    fn delete_list(&mut self, list: &str) -> Result<(), StoreError> {
        let path = self.list_dir(list)?;
        if !path.is_dir() {
            return Err(StoreError::ListNotFound(list.to_owned()));
        }
        let mut entries =
            fs::read_dir(&path).map_err(|err| StoreError::io(path.display().to_string(), err))?;
        if entries.next().is_some() {
            return Err(StoreError::ListNotEmpty(list.to_owned()));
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
        match serde_yaml_ng::from_str(raw) {
            Ok(config) => Ok(config),
            Err(err) => {
                // Recovery from the backup-on-write copy.
                let backup = backup_path_for(&path);
                fs::read_to_string(&backup)
                    .ok()
                    .and_then(|text| serde_yaml_ng::from_str(&text).ok())
                    .ok_or(StoreError::Parse {
                        path: path.display().to_string(),
                        message: err.to_string(),
                    })
            }
        }
    }

    fn save_config(&mut self, config: &WorkspaceConfig) -> Result<(), StoreError> {
        let path = self.config_path();
        let raw = serde_yaml_ng::to_string(config).map_err(|err| StoreError::Parse {
            path: path.display().to_string(),
            message: err.to_string(),
        })?;
        write_atomic(&path, raw.as_bytes())?;
        if self.owns_lock {
            let _ = fs::write(self.tasks_dir.join(LOCK_FILE), lock_contents());
        }
        Ok(())
    }

    fn take_watch_events(&mut self) -> Option<Receiver<()>> {
        self.watch_rx.take()
    }

    fn save_asset(&mut self, name: &str, bytes: &[u8]) -> Result<String, StoreError> {
        let dir = self.tasks_dir.join(".maham").join("assets");
        fs::create_dir_all(&dir).map_err(|err| StoreError::io(dir.display().to_string(), err))?;
        let safe = name
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or("file");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let stored = format!("{stamp}-{safe}");
        let path = dir.join(&stored);
        fs::write(&path, bytes).map_err(|err| StoreError::io(path.display().to_string(), err))?;
        Ok(format!(".maham/assets/{stored}"))
    }

    fn read_asset(&self, path: &str) -> Result<Vec<u8>, StoreError> {
        if !path.starts_with(".maham/assets/") || path.contains("..") {
            return Err(StoreError::Unsupported(
                "Attachment path is outside the asset store".to_owned(),
            ));
        }
        let full = self.tasks_dir.join(path);
        fs::read(&full).map_err(|err| StoreError::io(full.display().to_string(), err))
    }

    fn asset_size(&self, path: &str) -> Result<u64, StoreError> {
        if !path.starts_with(".maham/assets/") || path.contains("..") {
            return Err(StoreError::Unsupported(
                "Attachment path is outside the asset store".to_owned(),
            ));
        }
        let full = self.tasks_dir.join(path);
        let metadata =
            fs::metadata(&full).map_err(|err| StoreError::io(full.display().to_string(), err))?;
        Ok(metadata.len())
    }

    fn list_assets(&self) -> Result<Vec<String>, StoreError> {
        let dir = self.tasks_dir.join(".maham").join("assets");
        let Ok(entries) = fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        let mut assets = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            assets.push(format!(".maham/assets/{name}"));
        }
        assets.sort();
        Ok(assets)
    }

    fn delete_asset(&mut self, path: &str) -> Result<(), StoreError> {
        if !path.starts_with(".maham/assets/") || path.contains("..") {
            return Err(StoreError::Unsupported(
                "Attachment path is outside the asset store".to_owned(),
            ));
        }
        let full = self.tasks_dir.join(path);
        match fs::remove_file(&full) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(StoreError::io(full.display().to_string(), err)),
        }
    }
}

fn collect_list_dirs(dir: &Path, space: &str, prefix: &str, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !is_valid_list_name(name) || name.starts_with('.') {
            continue;
        }
        if path.join(FOLDER_MARKER).exists() {
            // One nested folder level only.
            if !prefix.contains('/') {
                collect_list_dirs(&path, space, &format!("{prefix}/{name}"), out);
            }
        } else {
            out.push(list_key(space, &format!("{prefix}/{name}")));
        }
    }
}

fn dir_has_markdown(path: &Path) -> bool {
    fs::read_dir(path)
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            })
        })
        .unwrap_or(false)
}

fn is_space_dir(path: &Path) -> bool {
    path.join(SPACE_MARKER).exists() || !dir_has_markdown(path)
}

/// One-time upgrade from `tasks/<List>/` to `tasks/<Space>/<List>/`.
///
/// Only runs when the workspace is still entirely flat: if any nested space or
/// marker already exists, legacy lists stay in place and keep working.
fn migrate_legacy_lists(tasks_dir: &Path) {
    let Ok(entries) = fs::read_dir(tasks_dir) else {
        return;
    };
    let mut candidates = Vec::new();
    let mut has_spaces = false;
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !is_valid_list_name(name) || name.starts_with('.') {
            continue;
        }
        let has_marker = path.join(SPACE_MARKER).exists();
        let has_markdown = dir_has_markdown(&path);
        let has_children = fs::read_dir(&path)
            .map(|children| {
                children
                    .flatten()
                    .any(|child| child.file_type().map(|kind| kind.is_dir()).unwrap_or(false))
            })
            .unwrap_or(false);
        if has_marker || has_children {
            has_spaces = true;
            break;
        }
        if has_markdown || !has_children {
            candidates.push((name.to_owned(), path));
        }
    }
    if has_spaces || candidates.is_empty() {
        return;
    }

    let mut space = "My Space".to_owned();
    let mut suffix = 2;
    while candidates
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(&space))
    {
        space = format!("My Space {suffix}");
        suffix += 1;
    }
    let space_path = tasks_dir.join(&space);
    if fs::create_dir(&space_path).is_err() {
        return;
    }
    let marker = space_path.join(SPACE_MARKER);
    if fs::write(&marker, "Maham space\n").is_err() {
        return;
    }
    for (name, path) in candidates {
        let target = space_path.join(&name);
        if let Err(err) = fs::rename(&path, &target) {
            eprintln!(
                "maham: could not move list '{}' into '{}': {err}",
                name, space
            );
        }
    }
}

fn backup_path_for(path: &Path) -> PathBuf {
    path.with_file_name(format!(
        "{}.bak",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    ))
}

fn read_task_file(path: &Path, id: &str, list: Option<&str>) -> Result<Task, StoreError> {
    let source =
        fs::read_to_string(path).map_err(|err| StoreError::io(path.display().to_string(), err))?;
    let mut task = match parse_task(&source, id) {
        Ok(task) => task,
        Err(err) => {
            // Recovery: fall back to the backup-on-write copy.
            let backup = backup_path_for(path);
            let recovered = fs::read_to_string(&backup)
                .ok()
                .and_then(|text| parse_task(&text, id).ok());
            match recovered {
                Some(task) => task,
                None => {
                    return Err(StoreError::Parse {
                        path: path.display().to_string(),
                        message: err.to_string(),
                    })
                }
            }
        }
    };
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
    fn backup_on_write_recovers_corrupt_task_and_config() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        let mut task = sample("t1", "Original");
        store.write_task(&task).unwrap();
        task.title = "Updated".to_owned();
        store.write_task(&task).unwrap();
        let path = dir.path().join("tasks/t1.md");
        assert!(dir.path().join("tasks/t1.md.bak").exists());
        // Corrupt the live file; the backup (previous version) reads back.
        fs::write(&path, "---\ntitle: [unclosed\n---\nbody").unwrap();
        let recovered = store.read_task("t1").unwrap();
        assert_eq!(recovered.title, "Original");

        let mut config = store.load_config().unwrap();
        config.version = 2;
        store.save_config(&config).unwrap();
        config.version = 2;
        store.save_config(&config).unwrap();
        let config_path = dir.path().join("tasks/.maham.yaml");
        fs::write(&config_path, "::: not yaml [").unwrap();
        let recovered = store.load_config().unwrap();
        assert_eq!(recovered.version, crate::view::SCHEMA_VERSION);
    }

    #[test]
    fn serialization_is_deterministic_and_round_trips() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        let mut task = sample("t-rich", "Rich \"quoted\" task");
        task.priority = Priority::Urgent;
        task.tags = vec!["alpha".to_owned(), "beta".to_owned()];
        task.assignees = vec!["Layla".to_owned(), "Omar".to_owned()];
        task.body = "# Notes\n\n- [ ] one\n- [x] two\n".to_owned();
        task.fields
            .insert("score".to_owned(), crate::model::FieldValue::Number(42.5));
        store.write_task(&task).unwrap();
        let first = fs::read_to_string(dir.path().join("tasks/t-rich.md")).unwrap();
        let parsed = store.read_task("t-rich").unwrap();
        store.write_task(&parsed).unwrap();
        let second = fs::read_to_string(dir.path().join("tasks/t-rich.md")).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn crud_round_trip() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        assert!(store.list_tasks().unwrap().is_empty());

        let mut task = sample("2026-11-27-buy-groceries", "Buy groceries");
        task.status = "in_progress".to_owned();
        task.status_kind = Status::InProgress;
        task.status_name = Status::InProgress.label().to_owned();
        task.status_color = Status::InProgress.default_color().to_owned();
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
        store.create_space("Team").unwrap();
        store.create_list("Team/Work").unwrap();
        assert_eq!(store.list_lists().unwrap(), vec!["Team/Work".to_owned()]);
        assert_eq!(store.list_spaces().unwrap(), vec!["Team".to_owned()]);

        let mut task = sample("2026-11-27-design-brief", "Design brief");
        task.list = Some("Team/Work".to_owned());
        store.write_task(&task).unwrap();
        assert!(dir
            .path()
            .join("tasks/Team/Work/2026-11-27-design-brief.md")
            .exists());

        let loaded = store.list_tasks().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].list.as_deref(), Some("Team/Work"));
        assert_eq!(loaded[0].key(), "Team/Work/2026-11-27-design-brief");

        let mut moved = loaded[0].clone();
        moved.list = None;
        store.move_task(&loaded[0].key(), &moved).unwrap();
        assert!(!dir
            .path()
            .join("tasks/Team/Work/2026-11-27-design-brief.md")
            .exists());
        assert!(dir.path().join("tasks/2026-11-27-design-brief.md").exists());

        store.delete_list("Team/Work").unwrap();
        assert!(store.list_lists().unwrap().is_empty());
    }

    #[test]
    fn deleting_a_list_requires_it_to_be_empty() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        store.create_space("Team").unwrap();
        store.create_list("Team/Work").unwrap();
        fs::write(dir.path().join("tasks/Team/Work/attachment.png"), "png").unwrap();
        assert!(matches!(
            store.delete_list("Team/Work"),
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
            .find(|task| task.list.as_deref() == Some("My Space/Work"))
            .unwrap();
        assert_eq!(listed.title, "A listed note");
        assert_eq!(listed.key(), "My Space/Work/2026-01-02-listed");
        assert_eq!(
            store.list_lists().unwrap(),
            vec!["My Space/Work".to_owned()]
        );
        assert_eq!(store.list_spaces().unwrap(), vec!["My Space".to_owned()]);
    }

    #[test]
    fn renames_lists() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        store.create_space("Team").unwrap();
        store.create_list("Team/Work").unwrap();
        store.rename_list("Team/Work", "Team/Job").unwrap();
        assert_eq!(store.list_lists().unwrap(), vec!["Team/Job".to_owned()]);
    }

    #[test]
    fn spaces_can_be_created_renamed_and_deleted() {
        let dir = crate::test_support::tempdir();
        let mut store = FsTaskStore::open(dir.path()).unwrap();
        store.create_space("Team").unwrap();
        assert!(dir.path().join("tasks/Team/.maham-space").exists());
        store.rename_space("Team", "Crew").unwrap();
        assert!(dir.path().join("tasks/Crew/.maham-space").exists());
        assert_eq!(store.list_spaces().unwrap(), vec!["Crew".to_owned()]);
        store.create_list("Crew/Work").unwrap();
        assert!(matches!(
            store.delete_space("Crew"),
            Err(StoreError::SpaceNotEmpty(_))
        ));
        store.delete_list("Crew/Work").unwrap();
        store.delete_space("Crew").unwrap();
        assert!(store.list_spaces().unwrap().is_empty());
    }

    #[test]
    fn shared_open_ignores_the_advisory_lock_and_leaves_it_untouched() {
        let dir = crate::test_support::tempdir();
        let tasks_dir = dir.path().join("tasks");
        fs::create_dir_all(&tasks_dir).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let lock_path = tasks_dir.join(LOCK_FILE);
        let lock_contents = format!("999999 {now}\n");
        fs::write(&lock_path, &lock_contents).unwrap();

        // An exclusive open is refused while the fresh lock belongs to another
        // process, but a shared open succeeds and never rewrites the lock.
        assert!(FsTaskStore::open(dir.path()).is_err());
        let mut store = FsTaskStore::open_shared(dir.path()).unwrap();
        assert!(store.list_tasks().unwrap().is_empty());
        let task = Task::new("task-1", "Shared task", chrono::Utc::now());
        store.write_task(&task).unwrap();
        drop(store);
        assert_eq!(fs::read_to_string(&lock_path).unwrap(), lock_contents);
        assert_eq!(
            FsTaskStore::open_shared(dir.path())
                .unwrap()
                .list_tasks()
                .unwrap()
                .len(),
            1
        );
    }
}
