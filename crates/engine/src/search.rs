//! Workspace-wide search across tasks, Docs, lists, Spaces, and Goals.
//!
//! Search is deliberately local and deterministic: it scans the in-memory
//! workspace, ranks title matches above metadata and body matches, and returns
//! plain hit records that any front end can render.

use crate::model::{Doc, Goal, Task};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SearchKind {
    Task,
    Doc,
    List,
    Space,
    Goal,
}

impl SearchKind {
    pub fn label(self) -> &'static str {
        match self {
            SearchKind::Task => "Task",
            SearchKind::Doc => "Doc",
            SearchKind::List => "List",
            SearchKind::Space => "Space",
            SearchKind::Goal => "Goal",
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchResults {
    pub hits: Vec<SearchHit>,
}

impl SearchResults {
    pub fn count(&self, kind: SearchKind) -> usize {
        self.hits.iter().filter(|hit| hit.kind == kind).count()
    }
}

pub fn search_workspace(
    query: &str,
    tasks: &[Task],
    docs: &[Doc],
    lists: &[String],
    spaces: &[String],
    goals: &[Goal],
    limit: usize,
) -> SearchResults {
    let query = query.trim().to_lowercase();
    if query.is_empty() || limit == 0 {
        return SearchResults::default();
    }
    let terms: Vec<&str> = query.split_whitespace().collect();
    let mut hits = Vec::new();

    for task in tasks {
        let title = task.title.to_lowercase();
        let body_haystack = task_haystack(task);
        if !terms
            .iter()
            .all(|term| title.contains(term) || body_haystack.contains(term))
        {
            continue;
        }
        let (score, snippet) = if title == query {
            (120, task.body.clone())
        } else if title.starts_with(&query) {
            (100, task.body.clone())
        } else if title.contains(&query) {
            (85, task.body.clone())
        } else {
            (45, snippet(&body_haystack, &query, &task.body))
        };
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
    }

    for doc in docs {
        let title = doc.title.to_lowercase();
        let body = doc.body.to_lowercase();
        if !terms
            .iter()
            .all(|term| title.contains(term) || body.contains(term))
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
            subtitle: String::new(),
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
        if !terms
            .iter()
            .all(|term| title.contains(term) || description.contains(term))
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
            subtitle: format!("{}% complete", (goal.progress() * 100.0).round() as i32),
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

fn task_haystack(task: &Task) -> String {
    let mut text = String::new();
    text.push_str(&task.title);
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
        text.push('\n');
        text.push_str(&value.display_text());
    }
    if !task.status_name.is_empty() {
        text.push('\n');
        text.push_str(&task.status_name);
    }
    text.push('\n');
    text.push_str(task.priority.label());
    text.to_lowercase()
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
    let char_index = haystack[..byte_index].chars().count();
    let chars: Vec<char> = original.chars().collect();
    let start = char_index.saturating_sub(45);
    let end = (char_index + query.chars().count() + 80).min(chars.len());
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
            10,
        );
        let titles: Vec<&str> = results.hits.iter().map(|hit| hit.title.as_str()).collect();
        assert!(titles.contains(&"Buy groceries"));
        assert!(titles.contains(&"Groceries every week"));
        let metadata = search_workspace("errands", &[tagged], &[], &[], &[], &[], 10);
        assert_eq!(metadata.count(SearchKind::Task), 1);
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
            10,
        );
        assert_eq!(results.count(SearchKind::List), 1);
        assert_eq!(results.count(SearchKind::Space), 1);
        assert!(results
            .hits
            .iter()
            .all(|hit| hit.subtitle.contains("Design") || hit.title.contains("Design")));
    }
}
