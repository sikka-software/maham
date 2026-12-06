//! GitHub-backed task storage for the browser build.
//!
//! The engine's [`TaskStore`] trait is synchronous, so this store keeps a
//! [`MemoryTaskStore`] cache and marks it dirty. The web shell periodically
//! flushes the cache to GitHub through the Git Data API. Reads are local after
//! the initial tree fetch; writes become normal Git commits.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use web_time::Instant;

use base64::Engine as _;
use gloo_net::http::Request;
use maham_engine::{
    parse_task, serialize_task, MemoryTaskStore, StoreError, StoreKind, Task, TaskStore,
    TrashEntry, WorkspaceConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

const API: &str = "https://api.github.com";

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = window, js_name = mahamSyncStatus, catch)]
    fn js_sync_status(status: &str, message: &str) -> Result<(), JsValue>;
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Auth {
    pub token: String,
    #[serde(default)]
    pub login: String,
    #[serde(default)]
    pub avatar: String,
    pub owner: String,
    pub repo: String,
    #[serde(default = "default_branch")]
    pub branch: String,
}

fn default_branch() -> String {
    "main".to_owned()
}

#[derive(Debug)]
pub struct GitHubState {
    inner: MemoryTaskStore,
    owner: String,
    repo: String,
    branch: String,
    /// The last known remote contents for every file Maham manages. The next
    /// flush diffs the live store against this map.
    files: BTreeMap<String, String>,
    dirty: bool,
    generation: u64,
}

impl GitHubState {
    fn mark_dirty(&mut self) {
        self.dirty = true;
        self.generation = self.generation.wrapping_add(1);
    }

    /// Generates the complete `tasks/` tree from the live engine store.
    fn snapshot(&self) -> BTreeMap<String, String> {
        let mut files = BTreeMap::new();

        for space in self.inner.list_spaces().unwrap_or_default() {
            files.insert(
                format!("tasks/{space}/.maham-space"),
                "Maham space\n".to_owned(),
            );
        }

        for folder in self.inner.list_folders().unwrap_or_default() {
            files.insert(
                format!("tasks/{folder}/.maham-folder"),
                "Maham folder\n".to_owned(),
            );
        }

        let mut lists_with_tasks = BTreeSet::new();
        for task in self.inner.list_tasks().unwrap_or_default() {
            if let Some(list) = &task.list {
                lists_with_tasks.insert(list.clone());
            }
            files.insert(format!("tasks/{}.md", task.key()), serialize_task(&task));
        }

        for list in self.inner.list_lists().unwrap_or_default() {
            if !lists_with_tasks.contains(&list) {
                files.insert(format!("tasks/{list}/.gitkeep"), String::new());
            }
        }

        if let Ok(config) = self.inner.load_config() {
            if let Ok(raw) = serde_yaml_ng::to_string(&config) {
                files.insert("tasks/.maham.yaml".to_owned(), raw);
            }
        }

        files
    }
}

#[derive(Clone)]
pub struct GitHubTaskStore {
    state: Arc<Mutex<GitHubState>>,
}

impl GitHubTaskStore {
    pub fn new(state: Arc<Mutex<GitHubState>>) -> Self {
        Self { state }
    }
}

impl TaskStore for GitHubTaskStore {
    fn kind(&self) -> StoreKind {
        StoreKind::GitHub
    }

    fn label(&self) -> String {
        let state = self.state.lock().unwrap();
        if state.repo.is_empty() {
            "GitHub repository".to_owned()
        } else {
            format!("{}/{}", state.owner, state.repo)
        }
    }

    fn root(&self) -> Option<std::path::PathBuf> {
        None
    }

    fn list_tasks(&self) -> Result<Vec<Task>, StoreError> {
        self.state.lock().unwrap().inner.list_tasks()
    }

    fn read_task(&self, key: &str) -> Result<Task, StoreError> {
        self.state.lock().unwrap().inner.read_task(key)
    }

    fn write_task(&mut self, task: &Task) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.write_task(task)?;
        state.mark_dirty();
        Ok(())
    }

    fn delete_task(&mut self, key: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.delete_task(key)?;
        state.mark_dirty();
        Ok(())
    }

    fn move_task(&mut self, from_key: &str, task: &Task) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.move_task(from_key, task)?;
        state.mark_dirty();
        Ok(())
    }

    fn list_trash(&self) -> Result<Vec<TrashEntry>, StoreError> {
        self.state.lock().unwrap().inner.list_trash()
    }

    fn trash_task(&mut self, key: &str, entry: &TrashEntry) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.trash_task(key, entry)?;
        state.mark_dirty();
        Ok(())
    }

    fn restore_trash(
        &mut self,
        entry: &TrashEntry,
        list: Option<&str>,
        id: &str,
    ) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.restore_trash(entry, list, id)?;
        state.mark_dirty();
        Ok(())
    }

    fn purge_trash(&mut self, trash_id: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.purge_trash(trash_id)?;
        state.mark_dirty();
        Ok(())
    }

    fn empty_trash(&mut self) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.empty_trash()?;
        state.mark_dirty();
        Ok(())
    }

    fn list_spaces(&self) -> Result<Vec<String>, StoreError> {
        self.state.lock().unwrap().inner.list_spaces()
    }

    fn create_space(&mut self, name: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.create_space(name)?;
        state.mark_dirty();
        Ok(())
    }

    fn rename_space(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.rename_space(from, to)?;
        state.mark_dirty();
        Ok(())
    }

    fn delete_space(&mut self, name: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.delete_space(name)?;
        state.mark_dirty();
        Ok(())
    }

    fn list_lists(&self) -> Result<Vec<String>, StoreError> {
        self.state.lock().unwrap().inner.list_lists()
    }

    fn create_list(&mut self, list: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.create_list(list)?;
        state.mark_dirty();
        Ok(())
    }

    fn rename_list(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.rename_list(from, to)?;
        state.mark_dirty();
        Ok(())
    }

    fn delete_list(&mut self, list: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.delete_list(list)?;
        state.mark_dirty();
        Ok(())
    }

    fn list_folders(&self) -> Result<Vec<String>, StoreError> {
        self.state.lock().unwrap().inner.list_folders()
    }

    fn create_folder(&mut self, folder: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.create_folder(folder)?;
        state.mark_dirty();
        Ok(())
    }

    fn rename_folder(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.rename_folder(from, to)?;
        state.mark_dirty();
        Ok(())
    }

    fn delete_folder(&mut self, folder: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.delete_folder(folder)?;
        state.mark_dirty();
        Ok(())
    }

    fn load_config(&self) -> Result<WorkspaceConfig, StoreError> {
        self.state.lock().unwrap().inner.load_config()
    }

    fn save_config(&mut self, config: &WorkspaceConfig) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.inner.save_config(config)?;
        state.mark_dirty();
        Ok(())
    }
}

/// Fetches `tasks/` from a repository and builds the in-memory cache.
pub async fn load(auth: &Auth) -> Result<Arc<Mutex<GitHubState>>, String> {
    let branch = if auth.branch.trim().is_empty() {
        "main"
    } else {
        auth.branch.trim()
    };
    let tree_path = format!(
        "/repos/{}/{}/git/trees/{}?recursive=1",
        auth.owner,
        auth.repo,
        encode_component(branch)
    );
    let tree = api_get_optional(auth, &tree_path).await?;

    if tree
        .as_ref()
        .and_then(|tree| tree.get("truncated"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Err(
            "This repository is too large for the web app to read in one pass. Use the desktop app for it."
                .to_owned(),
        );
    }

    let entries = tree
        .as_ref()
        .and_then(|tree| tree.get("tree"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut managed = Vec::new();
    for entry in entries {
        if entry.get("type").and_then(Value::as_str) != Some("blob") {
            continue;
        }
        let Some(path) = entry.get("path").and_then(Value::as_str) else {
            continue;
        };
        if !is_managed(path) {
            continue;
        }
        let sha = entry
            .get("sha")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        managed.push((path.to_owned(), sha));
    }

    let mut spaces = BTreeSet::new();
    let mut folders = BTreeSet::new();
    let mut lists = BTreeSet::new();
    for (path, _) in &managed {
        collect_structure(path, &mut spaces, &mut folders, &mut lists);
    }

    let mut store = MemoryTaskStore::new();
    for space in &spaces {
        let _ = store.create_space(space);
    }
    for folder in &folders {
        let _ = store.create_folder(folder);
    }
    for list in &lists {
        let _ = store.create_list(list);
    }

    let mut files = BTreeMap::new();
    let mut config = WorkspaceConfig::default();
    let mut config_seen = false;

    for (path, sha) in &managed {
        if path == "tasks/.maham.yaml" {
            let raw = fetch_blob(auth, sha).await?;
            let yaml = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
            let mut parsed = serde_yaml_ng::from_str::<WorkspaceConfig>(yaml).map_err(|err| {
                format!("tasks/.maham.yaml could not be read: {err}. Fix it in GitHub and reload.")
            })?;
            parsed.normalize();
            config = parsed;
            config_seen = true;
            files.insert(path.clone(), raw);
            continue;
        }

        if path.ends_with(".md") {
            let Some(placement) = task_placement(path) else {
                // A task directly inside a space (the legacy layout) is left
                // untouched rather than being silently moved.
                continue;
            };

            let raw = fetch_blob(auth, sha).await?;
            let id = path
                .rsplit('/')
                .next()
                .and_then(|name| name.strip_suffix(".md"))
                .unwrap_or("task");
            let mut task = match parse_task(&raw, id) {
                Ok(task) => task,
                Err(err) => {
                    web_sys::console::warn_1(&format!("maham: skipping {path}: {err}").into());
                    continue;
                }
            };
            task.list = placement;
            files.insert(path.clone(), serialize_task(&task));
            store.insert(task);
            continue;
        }

        files.insert(path.clone(), marker_content(path));
    }

    if config_seen {
        let _ = store.save_config(&config);
    } else {
        let _ = store.save_config(&config);
    }

    Ok(Arc::new(Mutex::new(GitHubState {
        inner: store,
        owner: auth.owner.clone(),
        repo: auth.repo.clone(),
        branch: branch.to_owned(),
        files,
        dirty: false,
        generation: 0,
    })))
}

fn is_managed(path: &str) -> bool {
    if path == "tasks/.maham.yaml" {
        return true;
    }
    let Some(rest) = path.strip_prefix("tasks/") else {
        return false;
    };
    let Some(name) = rest.rsplit('/').next() else {
        return false;
    };
    name.ends_with(".md") || name == ".maham-space" || name == ".maham-folder" || name == ".gitkeep"
}

fn collect_structure(
    path: &str,
    spaces: &mut BTreeSet<String>,
    folders: &mut BTreeSet<String>,
    lists: &mut BTreeSet<String>,
) {
    let Some(rest) = path.strip_prefix("tasks/") else {
        return;
    };
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 2 || parts[0].starts_with('.') {
        return;
    }

    let space = parts[0];
    spaces.insert(space.to_owned());

    match parts.as_slice() {
        [_, ".maham-space"] => {}
        [_, folder, ".maham-folder"] => {
            folders.insert(format!("{space}/{folder}"));
        }
        [_, list, ".gitkeep"] => {
            lists.insert(format!("{space}/{list}"));
        }
        [_, folder, list, ".gitkeep"] => {
            folders.insert(format!("{space}/{folder}"));
            lists.insert(format!("{space}/{folder}/{list}"));
        }
        [_, list, file] if file.ends_with(".md") => {
            lists.insert(format!("{space}/{list}"));
        }
        [_, folder, list, file] if file.ends_with(".md") => {
            folders.insert(format!("{space}/{folder}"));
            lists.insert(format!("{space}/{folder}/{list}"));
        }
        _ => {}
    }
}

/// Returns `Some(None)` for inbox tasks, `Some(Some(list))` for list tasks, and
/// `None` for layouts the web store does not manage.
fn task_placement(path: &str) -> Option<Option<String>> {
    let rest = path.strip_prefix("tasks/")?.strip_suffix(".md")?;
    let mut parts: Vec<&str> = rest.split('/').collect();
    if parts.is_empty() {
        return None;
    }
    parts.pop();
    match parts.len() {
        0 => Some(None),
        2 => Some(Some(format!("{}/{}", parts[0], parts[1]))),
        3 => Some(Some(format!("{}/{}/{}", parts[0], parts[1], parts[2]))),
        _ => None,
    }
}

fn marker_content(path: &str) -> String {
    if path.ends_with(".maham-space") {
        "Maham space\n".to_owned()
    } else if path.ends_with(".maham-folder") {
        "Maham folder\n".to_owned()
    } else {
        String::new()
    }
}

async fn fetch_blob(auth: &Auth, sha: &str) -> Result<String, String> {
    if sha.is_empty() {
        return Ok(String::new());
    }
    let value = api_get(
        auth,
        &format!("/repos/{}/{}/git/blobs/{sha}", auth.owner, auth.repo),
    )
    .await?;
    let encoding = value
        .get("encoding")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let content = value
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if encoding == "base64" {
        let compact: String = content.chars().filter(|ch| !ch.is_whitespace()).collect();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(compact.as_bytes())
            .map_err(|err| format!("GitHub returned an invalid file: {err}"))?;
        String::from_utf8(bytes).map_err(|err| format!("GitHub returned invalid UTF-8: {err}"))
    } else {
        Ok(content.to_owned())
    }
}

async fn api_get(auth: &Auth, path: &str) -> Result<Value, String> {
    let response = Request::get(&format!("{API}{path}"))
        .header("Authorization", &format!("Bearer {}", auth.token))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|err| format!("Could not reach GitHub: {err}"))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|err| format!("Could not read GitHub's response: {err}"))?;
    if !(200..300).contains(&status) {
        return Err(api_error(status, &text));
    }
    serde_json::from_str(&text)
        .map_err(|err| format!("GitHub returned an unexpected response: {err}"))
}

async fn api_get_optional(auth: &Auth, path: &str) -> Result<Option<Value>, String> {
    let response = Request::get(&format!("{API}{path}"))
        .header("Authorization", &format!("Bearer {}", auth.token))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|err| format!("Could not reach GitHub: {err}"))?;
    let status = response.status();
    if status == 404 {
        return Ok(None);
    }
    let text = response
        .text()
        .await
        .map_err(|err| format!("Could not read GitHub's response: {err}"))?;
    if !(200..300).contains(&status) {
        return Err(api_error(status, &text));
    }
    let value = serde_json::from_str(&text)
        .map_err(|err| format!("GitHub returned an unexpected response: {err}"))?;
    Ok(Some(value))
}

async fn api_post(auth: &Auth, path: &str, body: &Value) -> Result<Value, String> {
    let request = Request::post(&format!("{API}{path}"))
        .header("Authorization", &format!("Bearer {}", auth.token))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .json(body)
        .map_err(|err| format!("Could not build the GitHub request: {err}"))?;
    send_json(request).await
}

async fn api_patch(auth: &Auth, path: &str, body: &Value) -> Result<Value, String> {
    let request = Request::patch(&format!("{API}{path}"))
        .header("Authorization", &format!("Bearer {}", auth.token))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .json(body)
        .map_err(|err| format!("Could not build the GitHub request: {err}"))?;
    send_json(request).await
}

async fn send_json(request: Request) -> Result<Value, String> {
    let response = request
        .send()
        .await
        .map_err(|err| format!("Could not reach GitHub: {err}"))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|err| format!("Could not read GitHub's response: {err}"))?;
    if !(200..300).contains(&status) {
        return Err(api_error(status, &text));
    }
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&text)
        .map_err(|err| format!("GitHub returned an unexpected response: {err}"))
}

fn api_error(status: u16, body: &str) -> String {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| body.trim().chars().take(200).collect());
    match status {
        401 => "GitHub rejected the token. Sign in again.".to_owned(),
        403 => format!("GitHub denied the request: {detail}"),
        404 => {
            "GitHub could not find the repository or branch. Check the token's access.".to_owned()
        }
        409 | 422 => format!("GitHub could not update the branch: {detail}"),
        _ => format!("GitHub request failed ({status}): {detail}"),
    }
}

/// Sends every changed file to GitHub as one commit.
pub async fn flush(auth: &Auth, state: Arc<Mutex<GitHubState>>) -> Result<usize, String> {
    let (snapshot, baseline, generation, branch) = {
        let state = state.lock().unwrap();
        (
            state.snapshot(),
            state.files.clone(),
            state.generation,
            state.branch.clone(),
        )
    };
    let branch = if branch.trim().is_empty() {
        auth.branch.clone()
    } else {
        branch
    };
    let branch = if branch.trim().is_empty() {
        "main".to_owned()
    } else {
        branch
    };

    let changes = diff(&baseline, &snapshot);
    if changes.is_empty() {
        let mut state = state.lock().unwrap();
        if state.generation == generation {
            state.dirty = false;
        }
        return Ok(0);
    }

    let ref_path = format!(
        "/repos/{}/{}/git/ref/heads/{}",
        auth.owner,
        auth.repo,
        encode_component(&branch)
    );
    let head = api_get_optional(auth, &ref_path).await?;

    let (base_tree, parent) = match head {
        Some(value) => {
            let commit_sha = value
                .pointer("/object/sha")
                .and_then(Value::as_str)
                .ok_or_else(|| "GitHub returned an invalid branch reference.".to_owned())?
                .to_owned();
            let commit = api_get(
                auth,
                &format!(
                    "/repos/{}/{}/git/commits/{commit_sha}",
                    auth.owner, auth.repo
                ),
            )
            .await?;
            let tree_sha = commit
                .pointer("/tree/sha")
                .and_then(Value::as_str)
                .ok_or_else(|| "GitHub returned an invalid commit tree.".to_owned())?
                .to_owned();
            (Some(tree_sha), Some(commit_sha))
        }
        None => (None, None),
    };

    let mut tree_entries = Vec::with_capacity(changes.len());
    for (path, content) in &changes {
        match content {
            Some(content) => {
                let blob = api_post(
                    auth,
                    &format!("/repos/{}/{}/git/blobs", auth.owner, auth.repo),
                    &json!({ "content": content, "encoding": "utf-8" }),
                )
                .await?;
                let sha = blob
                    .get("sha")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "GitHub did not return a blob id.".to_owned())?;
                tree_entries.push(json!({
                    "path": path,
                    "mode": "100644",
                    "type": "blob",
                    "sha": sha,
                }));
            }
            None => tree_entries.push(json!({
                "path": path,
                "mode": "100644",
                "type": "blob",
                "sha": Value::Null,
            })),
        }
    }

    let tree_body = match base_tree {
        Some(tree) => json!({ "base_tree": tree, "tree": tree_entries }),
        None => json!({ "tree": tree_entries }),
    };
    let tree = api_post(
        auth,
        &format!("/repos/{}/{}/git/trees", auth.owner, auth.repo),
        &tree_body,
    )
    .await?;
    let tree_sha = tree
        .get("sha")
        .and_then(Value::as_str)
        .ok_or_else(|| "GitHub did not return a tree id.".to_owned())?;

    let count = changes.len();
    let message = format!(
        "Maham: sync {count} file{}",
        if count == 1 { "" } else { "s" }
    );
    let mut commit_body = json!({ "message": message, "tree": tree_sha });
    if let Some(parent) = &parent {
        commit_body["parents"] = json!([parent]);
    }
    let commit = api_post(
        auth,
        &format!("/repos/{}/{}/git/commits", auth.owner, auth.repo),
        &commit_body,
    )
    .await?;
    let commit_sha = commit
        .get("sha")
        .and_then(Value::as_str)
        .ok_or_else(|| "GitHub did not return a commit id.".to_owned())?;

    if parent.is_some() {
        api_patch(
            auth,
            &format!(
                "/repos/{}/{}/git/refs/heads/{}",
                auth.owner,
                auth.repo,
                encode_component(&branch)
            ),
            &json!({ "sha": commit_sha, "force": false }),
        )
        .await?;
    } else {
        api_post(
            auth,
            &format!("/repos/{}/{}/git/refs", auth.owner, auth.repo),
            &json!({
                "ref": format!("refs/heads/{branch}"),
                "sha": commit_sha,
            }),
        )
        .await?;
    }

    let mut state = state.lock().unwrap();
    for (path, content) in &changes {
        match content {
            Some(content) => {
                state.files.insert(path.clone(), content.clone());
            }
            None => {
                state.files.remove(path);
            }
        }
    }
    if state.generation == generation {
        state.dirty = false;
    }
    Ok(count)
}

fn diff(
    baseline: &BTreeMap<String, String>,
    snapshot: &BTreeMap<String, String>,
) -> BTreeMap<String, Option<String>> {
    let mut changes = BTreeMap::new();
    for (path, content) in snapshot {
        if baseline.get(path) != Some(content) {
            changes.insert(path.clone(), Some(content.clone()));
        }
    }
    for path in baseline.keys() {
        if !snapshot.contains_key(path) {
            changes.insert(path.clone(), None);
        }
    }
    changes
}

fn encode_component(value: &str) -> String {
    js_sys::encode_uri_component(value)
        .as_string()
        .unwrap_or_else(|| value.to_owned())
}

/// Keeps the engine store and the GitHub commit loop in sync while eframe runs.
pub struct GitHubRuntime {
    auth: Auth,
    state: Arc<Mutex<GitHubState>>,
    status: Arc<Mutex<RuntimeStatus>>,
    last_attempt: Option<Instant>,
}

#[derive(Default)]
struct RuntimeStatus {
    syncing: bool,
    error: Option<String>,
}

impl GitHubRuntime {
    pub fn new(auth: Auth, state: Arc<Mutex<GitHubState>>) -> Self {
        Self {
            auth,
            state,
            status: Arc::new(Mutex::new(RuntimeStatus::default())),
            last_attempt: None,
        }
    }

    pub fn has_pending(&self) -> bool {
        self.state.lock().unwrap().dirty
    }

    pub fn poll(&mut self) {
        let (dirty, error) = {
            let state = self.state.lock().unwrap();
            let status = self.status.lock().unwrap();
            (state.dirty, status.error.clone())
        };
        if !dirty || self.status.lock().unwrap().syncing {
            return;
        }

        let delay = if error.is_some() {
            Duration::from_secs(12)
        } else {
            Duration::from_millis(1400)
        };
        if let Some(last) = self.last_attempt {
            if last.elapsed() < delay {
                return;
            }
        }

        self.last_attempt = Some(Instant::now());
        self.status.lock().unwrap().syncing = true;
        let _ = js_sync_status("syncing", "Syncing to GitHub…");

        let had_error = error.is_some();
        let auth = self.auth.clone();
        let state = self.state.clone();
        let status = self.status.clone();

        wasm_bindgen_futures::spawn_local(async move {
            match flush(&auth, state).await {
                Ok(count) => {
                    let mut status = status.lock().unwrap();
                    status.syncing = false;
                    status.error = None;
                    drop(status);
                    if count > 0 {
                        let message = format!(
                            "Synced {count} file{} to GitHub",
                            if count == 1 { "" } else { "s" }
                        );
                        let _ = js_sync_status("synced", &message);
                    } else if had_error {
                        let _ = js_sync_status("synced", "Synced to GitHub");
                    }
                }
                Err(err) => {
                    let mut status = status.lock().unwrap();
                    status.syncing = false;
                    status.error = Some(err.clone());
                    drop(status);
                    let _ = js_sync_status("error", &err);
                }
            }
        });
    }
}
