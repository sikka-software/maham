//! Workspace-wide search across tasks, Docs, lists, Spaces, Goals, and attached
//! files.
//!
//! Search is deliberately local and deterministic: it scans the in-memory
//! workspace, ranks title matches above metadata and body matches, and returns
//! plain hit records that any front end can render.

use crate::model::{Doc, Goal, GoalTarget, GoalTargetKind, Person, Task, Whiteboard};
use crate::view::ViewConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SearchKind {
    Task,
    Doc,
    List,
    Space,
    Goal,
    Whiteboard,
    Person,
    View,
    Dashboard,
    File,
}

impl SearchKind {
    pub fn label(self) -> &'static str {
        match self {
            SearchKind::Task => "Task",
            SearchKind::Doc => "Doc",
            SearchKind::List => "List",
            SearchKind::Space => "Space",
            SearchKind::Goal => "Goal",
            SearchKind::Whiteboard => "Whiteboard",
            SearchKind::Person => "Person",
            SearchKind::View => "View",
            SearchKind::Dashboard => "Dashboard",
            SearchKind::File => "File",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub kind: SearchKind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub snippet: String,
    pub score: u32,
}

/// A Doc page that links to another page with `[[Title]]` or `[[Title|alias]]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocBacklink {
    pub doc_id: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchResults {
    pub hits: Vec<SearchHit>,
}

impl SearchResults {
    pub fn count(&self, kind: SearchKind) -> usize {
        self.hits.iter().filter(|hit| hit.kind == kind).count()
    }
}

/// Relative date windows used by `due:` and `created:` search operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateWindow {
    Today,
    Tomorrow,
    Overdue,
    Week,
    Month,
    Year,
}

/// Task-level filters for workspace search. Empty fields mean "any".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFilters {
    pub assignee: Option<String>,
    /// A status id or display name.
    pub status: Option<String>,
    pub tag: Option<String>,
    /// Exact list key, such as `Work/Design`.
    pub list: Option<String>,
    pub due: Option<DateWindow>,
    pub created: Option<DateWindow>,
}

impl SearchFilters {
    pub fn is_empty(&self) -> bool {
        self.assignee.is_none()
            && self.status.is_none()
            && self.tag.is_none()
            && self.list.is_none()
            && self.due.is_none()
            && self.created.is_none()
    }

    /// Copies set fields from `other`, so query operators override chips.
    pub fn overlay(&mut self, other: &Self) {
        if other.assignee.is_some() {
            self.assignee = other.assignee.clone();
        }
        if other.status.is_some() {
            self.status = other.status.clone();
        }
        if other.tag.is_some() {
            self.tag = other.tag.clone();
        }
        if other.list.is_some() {
            self.list = other.list.clone();
        }
        if other.due.is_some() {
            self.due = other.due;
        }
        if other.created.is_some() {
            self.created = other.created;
        }
    }

    fn matches_task(&self, task: &Task) -> bool {
        if let Some(assignee) = &self.assignee {
            if !task
                .assignees
                .iter()
                .any(|person| person.eq_ignore_ascii_case(assignee))
            {
                return false;
            }
        }
        if let Some(status) = &self.status {
            if !task.status.eq_ignore_ascii_case(status)
                && !task.status_name.eq_ignore_ascii_case(status)
            {
                return false;
            }
        }
        if let Some(tag) = &self.tag {
            if !task
                .tags
                .iter()
                .any(|value| value.eq_ignore_ascii_case(tag))
            {
                return false;
            }
        }
        if let Some(list) = &self.list {
            if task.list.as_deref() != Some(list.as_str()) {
                return false;
            }
        }
        let today = chrono::Local::now().date_naive();
        if let Some(window) = self.due {
            let Some(due) = task.due_date else {
                return false;
            };
            if !matches_due(
                window,
                due,
                today,
                task.status_kind != crate::model::Status::Done,
            ) {
                return false;
            }
        }
        if let Some(window) = self.created {
            if !matches_created(window, task.created_at.date_naive(), today) {
                return false;
            }
        }
        true
    }
}

fn matches_due(
    window: DateWindow,
    due: chrono::NaiveDate,
    today: chrono::NaiveDate,
    open: bool,
) -> bool {
    use chrono::Duration;
    match window {
        DateWindow::Today => due == today,
        DateWindow::Tomorrow => due == today + Duration::days(1),
        DateWindow::Overdue => open && due < today,
        DateWindow::Week => due >= today && due <= today + Duration::days(6),
        DateWindow::Month => due >= today && due <= today + Duration::days(29),
        DateWindow::Year => due >= today,
    }
}

fn matches_created(
    window: DateWindow,
    created: chrono::NaiveDate,
    today: chrono::NaiveDate,
) -> bool {
    use chrono::Duration;
    match window {
        DateWindow::Today => created == today,
        DateWindow::Week => created >= today - Duration::days(6) && created <= today,
        DateWindow::Month => created >= today - Duration::days(29) && created <= today,
        DateWindow::Year => created >= today - Duration::days(364) && created <= today,
        DateWindow::Tomorrow | DateWindow::Overdue => false,
    }
}

/// Splits `assignee:`, `status:`, `tag:`, `list:`, `due:`, and `created:`
/// operators out of a search string. Unknown `key:value` tokens stay in the
/// text query.
pub fn parse_filters(raw: &str) -> (String, SearchFilters) {
    let mut filters = SearchFilters::default();
    let mut text = Vec::new();
    for token in split_query_tokens(raw) {
        let Some((key, value)) = token.split_once(':') else {
            text.push(token);
            continue;
        };
        let value = value.trim_matches('"').trim();
        if value.is_empty() {
            text.push(token);
            continue;
        }
        match key.to_ascii_lowercase().as_str() {
            "assignee" => filters.assignee = Some(value.to_owned()),
            "status" => filters.status = Some(value.to_owned()),
            "tag" => filters.tag = Some(value.to_owned()),
            "list" => filters.list = Some(value.to_owned()),
            "due" => match value.to_ascii_lowercase().as_str() {
                "today" => filters.due = Some(DateWindow::Today),
                "tomorrow" => filters.due = Some(DateWindow::Tomorrow),
                "overdue" => filters.due = Some(DateWindow::Overdue),
                "week" => filters.due = Some(DateWindow::Week),
                "month" => filters.due = Some(DateWindow::Month),
                "year" => filters.due = Some(DateWindow::Year),
                _ => text.push(token),
            },
            "created" => match value.to_ascii_lowercase().as_str() {
                "today" => filters.created = Some(DateWindow::Today),
                "week" => filters.created = Some(DateWindow::Week),
                "month" => filters.created = Some(DateWindow::Month),
                "year" => filters.created = Some(DateWindow::Year),
                _ => text.push(token),
            },
            _ => text.push(token),
        }
    }
    (text.join(" "), filters)
}

/// Splits on whitespace while keeping quoted values together.
fn split_query_tokens(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in raw.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            value if value.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            value => current.push(value),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Matches people by name, email, or title. Archived people are skipped.
pub fn search_people(query: &str, people: &[Person], limit: usize) -> Vec<SearchHit> {
    let query = query.trim().to_lowercase();
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let terms: Vec<&str> = query.split_whitespace().collect();
    let mut hits = Vec::new();
    for person in people.iter().filter(|person| !person.archived) {
        let name = person.name.to_lowercase();
        let haystack = format!("{} {} {}", name, person.email, person.title).to_lowercase();
        if !terms.iter().all(|term| haystack.contains(term)) {
            continue;
        }
        let score = if name == query {
            115
        } else if name.starts_with(&query) {
            95
        } else if name.contains(&query) {
            80
        } else {
            45
        };
        let snippet = [person.title.trim(), person.email.trim()]
            .into_iter()
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        hits.push(SearchHit {
            kind: SearchKind::Person,
            id: person.id.clone(),
            title: person.name.clone(),
            subtitle: if person.kind == "agent" {
                "AI agent".to_owned()
            } else {
                "Person".to_owned()
            },
            snippet,
            score,
        });
    }
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    hits.truncate(limit);
    hits
}

/// Matches saved views by name.
/// Files attached to tasks, matched by stored name. The hit id is the task key
/// so opening a result can reveal the task's Files tab.
pub fn search_attachments(query: &str, tasks: &[Task], limit: usize) -> Vec<SearchHit> {
    let query = query.trim().to_lowercase();
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let terms: Vec<&str> = query.split_whitespace().collect();
    let mut seen = std::collections::HashSet::new();
    let mut hits = Vec::new();
    for task in tasks {
        for attachment in &task.attachments {
            if !seen.insert((task.key(), attachment.name.to_lowercase())) {
                continue;
            }
            let name = attachment.name.to_lowercase();
            let haystack = format!("{} {}", name, attachment.path.to_lowercase());
            if !terms.iter().all(|term| haystack.contains(term)) {
                continue;
            }
            let score = if name == query {
                120
            } else if name.starts_with(&query) {
                100
            } else if name.contains(&query) {
                85
            } else {
                50
            };
            hits.push(SearchHit {
                kind: SearchKind::File,
                id: task.key(),
                title: attachment.name.clone(),
                subtitle: task
                    .list
                    .as_deref()
                    .map(display_list)
                    .unwrap_or_else(|| "Inbox".to_owned()),
                snippet: format!(
                    "{}{}",
                    task.title,
                    if attachment.size > 0 {
                        format!(" · {}", format_file_size(attachment.size))
                    } else {
                        String::new()
                    }
                ),
                score,
            });
        }
    }
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    hits.truncate(limit);
    hits
}

fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let bytes = bytes as f64;
    if bytes >= MB {
        format!("{:.1} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{:.0} KB", bytes / KB)
    } else {
        format!("{} B", bytes as u64)
    }
}

pub fn search_views(query: &str, views: &[ViewConfig], limit: usize) -> Vec<SearchHit> {
    let query = query.trim().to_lowercase();
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for view in views {
        let name = view.name.to_lowercase();
        if !name.contains(&query) {
            continue;
        }
        let score = if name == query {
            110
        } else if name.starts_with(&query) {
            90
        } else {
            70
        };
        hits.push(SearchHit {
            kind: SearchKind::View,
            id: view.id.clone(),
            title: view.name.clone(),
            subtitle: format!("{} view", view.kind.label()),
            snippet: if view.private {
                "Private view".to_owned()
            } else {
                "Saved workspace view".to_owned()
            },
            score,
        });
    }
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    hits.truncate(limit);
    hits
}

/// Matches the built-in Dashboard page by name.
pub fn search_dashboard(query: &str, limit: usize) -> Vec<SearchHit> {
    let query = query.trim().to_lowercase();
    if limit == 0 || query.is_empty() || !"dashboard".contains(&query) {
        return Vec::new();
    }
    vec![SearchHit {
        kind: SearchKind::Dashboard,
        id: "dashboard".to_owned(),
        title: "Dashboard".to_owned(),
        subtitle: "Workspace page".to_owned(),
        snippet: "Totals, charts, and status breakdown".to_owned(),
        score: if query == "dashboard" { 108 } else { 65 },
    }]
}

fn goal_live_progress(goals: &[Goal], tasks: &[Task], goal: &Goal, depth: usize) -> f32 {
    if depth > 16 {
        return 0.0;
    }
    if !goal.targets.is_empty() {
        return goal
            .targets
            .iter()
            .map(|target| goal_target_live_progress(tasks, target))
            .sum::<f32>()
            / goal.targets.len() as f32;
    }
    let children: Vec<&Goal> = goals
        .iter()
        .filter(|candidate| {
            candidate.parent.as_deref() == Some(goal.id.as_str())
                && !candidate.archived
                && candidate.id != goal.id
        })
        .collect();
    if children.is_empty() {
        return 0.0;
    }
    children
        .iter()
        .map(|child| goal_live_progress(goals, tasks, child, depth + 1))
        .sum::<f32>()
        / children.len() as f32
}

fn goal_target_live_progress(tasks: &[Task], target: &GoalTarget) -> f32 {
    if target.kind != GoalTargetKind::Tasks {
        return target.progress();
    }
    let mut counted: Vec<&Task> = Vec::new();
    if let Some(task_key) = target.linked_task.as_deref() {
        let Some(parent) = tasks.iter().find(|task| task.key() == task_key) else {
            return 0.0;
        };
        if target.include_subtasks {
            let mut visited = std::collections::HashSet::new();
            visited.insert(task_key.to_owned());
            let mut frontier = vec![task_key.to_owned()];
            while !frontier.is_empty() {
                let mut next = Vec::new();
                for task in tasks {
                    if task.archived {
                        continue;
                    }
                    let Some(parent_key) = task.parent.as_deref() else {
                        continue;
                    };
                    if !frontier.iter().any(|key| key == parent_key) {
                        continue;
                    }
                    let key = task.key();
                    if visited.insert(key.clone()) {
                        counted.push(task);
                        next.push(key);
                    }
                }
                if next.is_empty() {
                    break;
                }
                frontier = next;
            }
        } else {
            counted.extend(
                tasks
                    .iter()
                    .filter(|task| !task.archived && task.parent.as_deref() == Some(task_key)),
            );
        }
        if counted.is_empty() {
            counted.push(parent);
        }
    } else {
        counted.extend(
            tasks
                .iter()
                .filter(|task| !task.archived)
                .filter(|task| target.include_subtasks || task.parent.is_none())
                .filter(|task| {
                    target
                        .linked_list
                        .as_deref()
                        .is_none_or(|list| task.list.as_deref() == Some(list))
                }),
        );
    }
    if counted.is_empty() {
        0.0
    } else {
        counted.iter().filter(|task| task.is_done()).count() as f32 / counted.len() as f32
    }
}

#[allow(clippy::too_many_arguments)]
pub fn search_workspace(
    query: &str,
    tasks: &[Task],
    docs: &[Doc],
    lists: &[String],
    spaces: &[String],
    goals: &[Goal],
    whiteboards: &[Whiteboard],
    filters: &SearchFilters,
    limit: usize,
) -> SearchResults {
    search_workspace_inner(
        query,
        tasks,
        docs,
        lists,
        spaces,
        goals,
        whiteboards,
        filters,
        limit,
        None,
    )
}

/// Like [`search_workspace`], but task title, body, and haystack texts come
/// from a precomputed `(lowercase title, lowercase body, lowercase haystack)`
/// corpus parallel to `tasks`, avoiding per-query re-lowercasing at scale.
#[allow(clippy::too_many_arguments)]
pub fn search_workspace_cached(
    query: &str,
    tasks: &[Task],
    docs: &[Doc],
    lists: &[String],
    spaces: &[String],
    goals: &[Goal],
    whiteboards: &[Whiteboard],
    filters: &SearchFilters,
    limit: usize,
    haystacks: &[(String, String, String)],
) -> SearchResults {
    search_workspace_inner(
        query,
        tasks,
        docs,
        lists,
        spaces,
        goals,
        whiteboards,
        filters,
        limit,
        Some(haystacks),
    )
}

#[allow(clippy::too_many_arguments)]
fn search_workspace_inner(
    query: &str,
    tasks: &[Task],
    docs: &[Doc],
    lists: &[String],
    spaces: &[String],
    goals: &[Goal],
    whiteboards: &[Whiteboard],
    filters: &SearchFilters,
    limit: usize,
    haystacks: Option<&[(String, String, String)]>,
) -> SearchResults {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        if filters.is_empty() || limit == 0 {
            return SearchResults::default();
        }
        let mut hits: Vec<SearchHit> = tasks
            .iter()
            .filter(|task| filters.matches_task(task))
            .map(|task| SearchHit {
                kind: SearchKind::Task,
                id: task.key(),
                title: task.title.clone(),
                subtitle: task
                    .list
                    .as_deref()
                    .map(display_list)
                    .unwrap_or_else(|| "Inbox".to_owned()),
                snippet: task.body.clone(),
                score: 20,
            })
            .collect();
        hits.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        hits.truncate(limit);
        return SearchResults { hits };
    }
    if limit == 0 {
        return SearchResults::default();
    }
    let terms: Vec<&str> = query.split_whitespace().collect();
    let mut hits = Vec::new();
    // Bounded retention: once enough hits are collected, prune to the limit
    // and skip later hits that cannot displace them. This keeps all-match
    // queries at 100k tasks from cloning/sorting every hit.
    let mut threshold: Option<u32> = None;

    for (index, task) in tasks.iter().enumerate() {
        if !filters.matches_task(task) {
            continue;
        }
        let (title, body_haystack, full_haystack): (
            std::borrow::Cow<'_, str>,
            std::borrow::Cow<'_, str>,
            std::borrow::Cow<'_, str>,
        ) = match haystacks {
            Some(entries) if index < entries.len() => (
                std::borrow::Cow::Borrowed(&entries[index].0),
                std::borrow::Cow::Borrowed(&entries[index].1),
                std::borrow::Cow::Borrowed(&entries[index].2),
            ),
            _ => (
                std::borrow::Cow::Owned(task.title.to_lowercase()),
                std::borrow::Cow::Owned(task.body.to_lowercase()),
                std::borrow::Cow::Owned(task_haystack(task)),
            ),
        };
        if !terms
            .iter()
            .all(|term| title.contains(term) || full_haystack.contains(term))
        {
            continue;
        }
        let (score, snippet) = if task.custom_id.eq_ignore_ascii_case(&query)
            || task.id.eq_ignore_ascii_case(&query)
        {
            (130, task.body.clone())
        } else if title == query {
            (120, task.body.clone())
        } else if title.starts_with(&query) {
            (100, task.body.clone())
        } else if title.contains(&query) {
            (85, task.body.clone())
        } else {
            (45, snippet(&body_haystack, &query, &task.body))
        };
        if let Some(min_score) = threshold {
            if score < min_score || (score == min_score && hits.len() >= limit) {
                continue;
            }
        }
        hits.push(SearchHit {
            kind: SearchKind::Task,
            id: task.key(),
            title: task.title.clone(),
            subtitle: task
                .list
                .as_deref()
                .map(display_list)
                .unwrap_or_else(|| "Inbox".to_owned()),
            snippet,
            score,
        });
        if limit > 0 && hits.len() >= limit.saturating_mul(4) {
            hits.sort_by(|a, b| {
                b.score
                    .cmp(&a.score)
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            });
            hits.truncate(limit);
            threshold = hits.last().map(|hit| hit.score);
        }
    }

    // Assignee, status, tag, and list are task filters; other result types
    // have no equivalent metadata, so filtered searches return tasks only.
    if !filters.is_empty() {
        hits.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        hits.truncate(limit);
        return SearchResults { hits };
    }

    for doc in docs {
        let title = doc.title.to_lowercase();
        let body = doc.body.to_lowercase();
        let tags = doc
            .tags
            .iter()
            .map(|tag| tag.to_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        if !terms
            .iter()
            .all(|term| title.contains(term) || body.contains(term) || tags.contains(term))
        {
            continue;
        }
        let (score, snippet) = if title.starts_with(&query) {
            (105, doc.body.clone())
        } else if title.contains(&query) {
            (90, doc.body.clone())
        } else {
            (40, snippet(&body, &query, &doc.body))
        };
        hits.push(SearchHit {
            kind: SearchKind::Doc,
            id: doc.id.clone(),
            title: doc.title.clone(),
            subtitle: doc
                .tags
                .iter()
                .map(|tag| format!("#{tag}"))
                .collect::<Vec<_>>()
                .join(" "),
            snippet,
            score,
        });
    }

    for list in lists {
        let label = display_list(list);
        let lower = label.to_lowercase();
        let key = list.to_lowercase();
        if !terms
            .iter()
            .all(|term| lower.contains(term) || key.contains(term))
        {
            continue;
        }
        hits.push(SearchHit {
            kind: SearchKind::List,
            id: list.clone(),
            title: label,
            subtitle: list
                .rsplit_once('/')
                .map(|(parent, _)| display_list(parent))
                .unwrap_or_default(),
            snippet: String::new(),
            score: 95,
        });
    }

    for space in spaces {
        let lower = space.to_lowercase();
        if !terms.iter().all(|term| lower.contains(term)) {
            continue;
        }
        hits.push(SearchHit {
            kind: SearchKind::Space,
            id: space.clone(),
            title: space.clone(),
            subtitle: String::new(),
            snippet: String::new(),
            score: 100,
        });
    }

    for goal in goals {
        if goal.archived {
            continue;
        }
        let title = goal.name.to_lowercase();
        let description = goal.description.to_lowercase();
        let folder = goal.folder.as_deref().unwrap_or_default().to_lowercase();
        if !terms
            .iter()
            .all(|term| title.contains(term) || description.contains(term) || folder.contains(term))
        {
            continue;
        }
        let (score, snippet) = if title.starts_with(&query) {
            (105, goal.description.clone())
        } else if title.contains(&query) {
            (90, goal.description.clone())
        } else {
            (40, snippet(&description, &query, &goal.description))
        };
        hits.push(SearchHit {
            kind: SearchKind::Goal,
            id: goal.id.clone(),
            title: goal.name.clone(),
            subtitle: format!(
                "{}% complete",
                (goal_live_progress(goals, tasks, goal, 0) * 100.0).round() as i32
            ),
            snippet,
            score,
        });
    }

    for board in whiteboards {
        let title = board.name.to_lowercase();
        let mut body = String::new();
        for node in &board.nodes {
            body.push('\n');
            body.push_str(&node.text);
        }
        let body_lower = body.to_lowercase();
        if !terms
            .iter()
            .all(|term| title.contains(term) || body_lower.contains(term))
        {
            continue;
        }
        let (score, snippet) = if title.starts_with(&query) {
            (100, body.trim().to_owned())
        } else if title.contains(&query) {
            (88, body.trim().to_owned())
        } else {
            (42, snippet(&body_lower, &query, &body))
        };
        let items = match board.nodes.len() {
            0 => "Empty board".to_owned(),
            1 => "1 item".to_owned(),
            count => format!("{count} items"),
        };
        hits.push(SearchHit {
            kind: SearchKind::Whiteboard,
            id: board.id.clone(),
            title: board.name.clone(),
            subtitle: items,
            snippet,
            score,
        });
    }

    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    hits.truncate(limit);
    SearchResults { hits }
}

pub(crate) fn task_haystack(task: &Task) -> String {
    let mut text = String::new();
    text.push_str(&task.title);
    text.push('\n');
    text.push_str(&task.custom_id);
    text.push('\n');
    text.push_str(&task.id);
    text.push('\n');
    text.push_str(&task.body);
    for tag in &task.tags {
        text.push('\n');
        text.push_str(tag);
    }
    for assignee in &task.assignees {
        text.push('\n');
        text.push_str(assignee);
    }
    for watcher in &task.watchers {
        text.push('\n');
        text.push_str(watcher);
    }
    for comment in &task.comments {
        text.push('\n');
        text.push_str(&comment.body);
    }
    for checklist in &task.checklists {
        text.push('\n');
        text.push_str(&checklist.name);
        for item in &checklist.items {
            text.push('\n');
            text.push_str(&item.text);
        }
    }
    for value in task.fields.values() {
        let rendered = value.display_text();
        text.push('\n');
        text.push_str(&rendered);
        if let Some(location) = crate::location::LocationValue::from_field(value) {
            text.push('\n');
            text.push_str(&location.display());
        }
    }
    if !task.status_name.is_empty() {
        text.push('\n');
        text.push_str(&task.status_name);
    }
    text.push('\n');
    text.push_str(task.priority.label());
    text.to_lowercase()
}

/// Finds non-archived Docs whose body links to `target_id` with a wiki link.
/// The first link in each page is reported so a page appears once.
pub fn doc_backlinks(docs: &[Doc], target_id: &str) -> Vec<DocBacklink> {
    let Some(target) = docs.iter().find(|doc| doc.id == target_id) else {
        return Vec::new();
    };
    let target_title = target.title.trim();
    if target_title.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for doc in docs {
        if doc.id == target.id || doc.archived || !links_to(doc, target_title) {
            continue;
        }
        hits.push(DocBacklink {
            doc_id: doc.id.clone(),
            title: doc.title.clone(),
            snippet: snippet(
                &doc.body.to_lowercase(),
                &target_title.to_lowercase(),
                &doc.body,
            ),
        });
    }
    hits.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.doc_id.cmp(&b.doc_id))
    });
    hits
}

/// Pages that mention the title in plain text without a wiki link.
pub fn doc_unlinked_references(docs: &[Doc], target_id: &str) -> Vec<DocBacklink> {
    let Some(target) = docs.iter().find(|doc| doc.id == target_id) else {
        return Vec::new();
    };
    let target_title = target.title.trim();
    if target_title.is_empty() {
        return Vec::new();
    }
    let needle = target_title.to_lowercase();
    let mut hits = Vec::new();
    for doc in docs {
        if doc.id == target.id || doc.archived || links_to(doc, target_title) {
            continue;
        }
        let body = doc.body.to_lowercase();
        if !body.contains(&needle) {
            continue;
        }
        hits.push(DocBacklink {
            doc_id: doc.id.clone(),
            title: doc.title.clone(),
            snippet: snippet(&body, &needle, &doc.body),
        });
    }
    hits.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.doc_id.cmp(&b.doc_id))
    });
    hits
}

fn links_to(doc: &Doc, target_title: &str) -> bool {
    let mut search_from = 0;
    while let Some(relative) = doc.body[search_from..].find("[[") {
        let start = search_from + relative;
        let rest = &doc.body[start + 2..];
        let Some(end) = rest.find("]]") else {
            break;
        };
        let inside = &rest[..end];
        let title = inside.split('|').next().unwrap_or_default().trim();
        if title.eq_ignore_ascii_case(target_title) {
            return true;
        }
        search_from = start + 2 + end + 2;
    }
    false
}

fn display_list(key: &str) -> String {
    let mut parts = key.rsplitn(3, '/').collect::<Vec<_>>();
    parts.reverse();
    parts.join(" / ")
}

fn snippet(haystack: &str, query: &str, original: &str) -> String {
    let Some(byte_index) = haystack.find(query) else {
        return truncate(original, 140);
    };
    let match_index = haystack[..byte_index].chars().count();
    let chars: Vec<char> = original.chars().collect();
    // `haystack` is the lowercased form of `original`. Lowercasing can turn one
    // original character into several (`İ` becomes `i` plus a combining dot), so
    // walk the original characters to map the match back to its original index
    // before slicing.
    let mut original_index = 0usize;
    let mut lowered = 0usize;
    for (index, ch) in chars.iter().enumerate() {
        if lowered >= match_index {
            break;
        }
        lowered += ch.to_lowercase().count();
        original_index = index + 1;
    }
    let match_chars = query.chars().count();
    let start = original_index.saturating_sub(45).min(chars.len());
    let end = (original_index + match_chars + 80)
        .min(chars.len())
        .max(start);
    let mut text: String = chars[start..end].iter().collect();
    text = text.replace('\n', " ");
    if start > 0 {
        text.insert(0, '…');
    }
    if end < chars.len() {
        text.push('…');
    }
    text
}

fn truncate(text: &str, limit: usize) -> String {
    let mut chars: Vec<char> = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        chars.push('…');
    }
    chars.iter().collect::<String>().replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn parses_search_operators_and_keeps_plain_text() {
        let (text, filters) = parse_filters(
            "bug assignee:me status:\"In progress\" tag:ui list:\"Work/Design\" due:today created:week unknown:value",
        );
        assert_eq!(text, "bug unknown:value");
        assert_eq!(filters.assignee.as_deref(), Some("me"));
        assert_eq!(filters.status.as_deref(), Some("In progress"));
        assert_eq!(filters.tag.as_deref(), Some("ui"));
        assert_eq!(filters.list.as_deref(), Some("Work/Design"));
        assert_eq!(filters.due, Some(DateWindow::Today));
        assert_eq!(filters.created, Some(DateWindow::Week));
    }

    #[test]
    fn date_windows_match_expected_days() {
        let today = chrono::Local::now().date_naive();
        let yesterday = today - chrono::Duration::days(1);
        assert!(matches_due(DateWindow::Today, today, today, true));
        assert!(!matches_due(DateWindow::Today, yesterday, today, true));
        assert!(matches_due(DateWindow::Overdue, yesterday, today, true));
        assert!(!matches_due(DateWindow::Overdue, yesterday, today, false));
        assert!(matches_due(
            DateWindow::Week,
            today + chrono::Duration::days(6),
            today,
            true
        ));
        assert!(!matches_due(
            DateWindow::Week,
            today + chrono::Duration::days(7),
            today,
            true
        ));
        assert!(matches_created(
            DateWindow::Week,
            today - chrono::Duration::days(6),
            today
        ));
        assert!(!matches_created(
            DateWindow::Week,
            today - chrono::Duration::days(7),
            today
        ));
        assert!(!matches_created(DateWindow::Tomorrow, today, today));
    }

    #[test]
    fn filters_only_search_returns_matching_tasks() {
        let mut mine = Task::new("2026-12-04-mine", "Mine", Utc::now());
        mine.assignees = vec!["you".to_owned()];
        let other = Task::new("2026-12-04-other", "Other", Utc::now());
        let filters = SearchFilters {
            assignee: Some("you".to_owned()),
            ..Default::default()
        };
        let results = search_workspace("", &[mine, other], &[], &[], &[], &[], &[], &filters, 10);
        assert_eq!(results.hits.len(), 1);
        assert_eq!(results.hits[0].title, "Mine");
    }

    #[test]
    fn ranks_titles_and_searches_metadata() {
        let mut task = Task::new("2026-12-04-buy-groceries", "Buy groceries", Utc::now());
        task.body = "Milk, bread, and coffee".to_owned();
        task.tags = vec!["errands".to_owned()];
        let tagged = task.clone();
        let mut other = Task::new("2026-12-04-write-plan", "Write the plan", Utc::now());
        other.body = "Groceries are part of the plan".to_owned();
        let doc = Doc::new("design-notes", "Design notes");
        let goals = vec![Goal::new("grocery-goal", "Groceries every week")];
        let results = search_workspace(
            "groceries",
            &[task, other],
            &[doc],
            &["Work/Design".to_owned()],
            &["Work".to_owned()],
            &goals,
            &[],
            &SearchFilters::default(),
            10,
        );
        let titles: Vec<&str> = results.hits.iter().map(|hit| hit.title.as_str()).collect();
        assert!(titles.contains(&"Buy groceries"));
        assert!(titles.contains(&"Groceries every week"));
        let metadata = search_workspace(
            "errands",
            &[tagged],
            &[],
            &[],
            &[],
            &[],
            &[],
            &SearchFilters::default(),
            10,
        );
        assert_eq!(metadata.count(SearchKind::Task), 1);
    }

    #[test]
    fn filters_tasks_by_assignee_status_tag_and_list() {
        let mut design = Task::new("2026-12-04-review-design", "Review the design", Utc::now());
        design.assignees = vec!["Layla".to_owned()];
        design.tags = vec!["review".to_owned()];
        design.status = "in_progress".to_owned();
        design.status_name = "in progress".to_owned();
        design.list = Some("Work/Design".to_owned());
        let mut plan = Task::new("2026-12-04-review-plan", "Review the plan", Utc::now());
        plan.assignees = vec!["You".to_owned()];
        plan.tags = vec!["planning".to_owned()];
        plan.status = "to_do".to_owned();
        plan.status_name = "to do".to_owned();
        plan.list = Some("Work/Planning".to_owned());
        let tasks = [design, plan];

        let all = search_workspace(
            "review",
            &tasks,
            &[],
            &[],
            &[],
            &[],
            &[],
            &SearchFilters::default(),
            10,
        );
        assert_eq!(all.count(SearchKind::Task), 2);

        for filters in [
            SearchFilters {
                assignee: Some("layla".to_owned()),
                ..Default::default()
            },
            SearchFilters {
                status: Some("IN PROGRESS".to_owned()),
                ..Default::default()
            },
            SearchFilters {
                tag: Some("Review".to_owned()),
                ..Default::default()
            },
            SearchFilters {
                list: Some("Work/Design".to_owned()),
                ..Default::default()
            },
        ] {
            let results = search_workspace("review", &tasks, &[], &[], &[], &[], &[], &filters, 10);
            assert_eq!(results.count(SearchKind::Task), 1);
            assert_eq!(results.hits[0].title, "Review the design");
        }
    }

    #[test]
    fn finds_whiteboards_by_name_and_node_text() {
        let mut board = Whiteboard::new("sprint-map", "Sprint map");
        let mut node = crate::model::WhiteboardNode::new(
            "n1",
            crate::model::WhiteboardNodeKind::Sticky,
            0.0,
            0.0,
            200.0,
            160.0,
        );
        node.text = "Risk review".to_owned();
        board.nodes.push(node);
        let results = search_workspace(
            "risk",
            &[],
            &[],
            &[],
            &[],
            &[],
            &[board],
            &SearchFilters::default(),
            10,
        );
        assert_eq!(results.count(SearchKind::Whiteboard), 1);
        assert_eq!(results.hits[0].title, "Sprint map");
    }

    #[test]
    fn list_and_space_matches_are_included() {
        let results = search_workspace(
            "design",
            &[],
            &[],
            &["Work/Design".to_owned()],
            &["Design".to_owned()],
            &[],
            &[],
            &SearchFilters::default(),
            10,
        );
        assert_eq!(results.count(SearchKind::List), 1);
        assert_eq!(results.count(SearchKind::Space), 1);
        assert!(results
            .hits
            .iter()
            .all(|hit| hit.subtitle.contains("Design") || hit.title.contains("Design")));
    }

    #[test]
    fn location_fields_search_by_label_and_display_coordinates() {
        let mut task = Task::new("paris", "Partner visit", Utc::now());
        task.fields.insert(
            "place".to_owned(),
            crate::model::FieldValue::Text("48.8566,2.3522,Paris".to_owned()),
        );
        let label = search_workspace(
            "paris",
            std::slice::from_ref(&task),
            &[],
            &[],
            &[],
            &[],
            &[],
            &SearchFilters::default(),
            10,
        );
        assert_eq!(label.count(SearchKind::Task), 1);
        let coordinates = search_workspace(
            "48.8566, 2.3522",
            std::slice::from_ref(&task),
            &[],
            &[],
            &[],
            &[],
            &[],
            &SearchFilters::default(),
            10,
        );
        assert_eq!(coordinates.count(SearchKind::Task), 1);
    }

    #[test]
    fn attachments_search_by_file_name_and_open_their_task() {
        let mut task = Task::new("report", "Quarterly report", Utc::now());
        task.list = Some("Work/Finance".to_owned());
        task.attachments.push(crate::model::Attachment::new(
            "Q4 budget.xlsx",
            ".maham/assets/1-q4-budget.xlsx",
            4096,
        ));
        let mut other = Task::new("photo", "Brand shoot", Utc::now());
        other.attachments.push(crate::model::Attachment::new(
            "cover.png",
            ".maham/assets/2-cover.png",
            1024,
        ));

        let hits = search_attachments("budget", &[task, other.clone()], 10);

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, SearchKind::File);
        assert_eq!(hits[0].title, "Q4 budget.xlsx");
        assert_eq!(hits[0].id, "Work/Finance/report");
        assert!(hits[0].subtitle.contains("Finance"));
        assert!(hits[0].snippet.contains("Quarterly report"));
        assert!(search_attachments("missing", &[other], 10).is_empty());
    }

    #[test]
    fn doc_backlinks_match_wiki_links_and_aliases() {
        let mut target = Doc::new("target", "Launch plan");
        target.body = "Ship it.".to_owned();
        let mut source = Doc::new("source", "Weekly notes");
        source.body = "See [[launch plan|the plan]] for details.".to_owned();
        let mut other = Doc::new("other", "Reference");
        other.body = "See [[Launch Plan]] and again [[Launch Plan]].".to_owned();
        let mut unrelated = Doc::new("unrelated", "Elsewhere");
        unrelated.body = "Nothing links here.".to_owned();
        let mut mention = Doc::new("mention", "Planning notes");
        mention.body = "The launch plan is coming together.".to_owned();
        let mut archived = Doc::new("archived", "Old notes");
        archived.body = "[[Launch Plan]]".to_owned();
        archived.archived = true;
        let docs = vec![target.clone(), source, other, unrelated, mention, archived];

        let hits = doc_backlinks(&docs, "target");

        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "Reference");
        assert_eq!(hits[1].title, "Weekly notes");
        assert!(hits[0].snippet.contains("Launch Plan"));
        assert!(doc_backlinks(&docs, "missing").is_empty());
        let mentions = doc_unlinked_references(&docs, "target");
        assert_eq!(mentions.len(), 1);
        assert_eq!(mentions[0].title, "Planning notes");
        assert!(mentions[0].snippet.contains("launch plan"));
    }

    #[test]
    fn metadata_matches_keep_task_snippets_in_body_bounds() {
        let mut task = Task::new("2026-12-19-general-notes", "General notes", Utc::now());
        task.body = "a".repeat(162);
        task.comments
            .push(crate::model::Comment::new("x".repeat(100)));
        task.comments.push(crate::model::Comment::new("task"));
        let results = search_workspace(
            "task",
            std::slice::from_ref(&task),
            &[],
            &[],
            &[],
            &[],
            &[],
            &SearchFilters::default(),
            10,
        );
        assert_eq!(results.count(SearchKind::Task), 1);
        assert!(results.hits[0].snippet.chars().count() <= 141);
    }

    #[test]
    fn snippets_survive_lowercase_character_expansion() {
        let mut doc = Doc::new("unicode-notes", "Notes");
        doc.body = format!("{}task", "İ".repeat(162));
        let results = search_workspace(
            "task",
            &[],
            &[doc],
            &[],
            &[],
            &[],
            &[],
            &SearchFilters::default(),
            10,
        );
        assert_eq!(results.count(SearchKind::Doc), 1);
        assert!(results.hits[0].snippet.contains("task"));
    }
}
