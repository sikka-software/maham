//! Markdown + YAML frontmatter parsing and serialization.
//!
//! The writer is intentionally hand-rolled. It gives us stable, readable files
//! that look exactly like the documented format, while the reader stays
//! tolerant of files produced by Obsidian or edited by hand (CRLF line endings,
//! aliases for status values, unquoted tags, missing fields, no frontmatter).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use chrono::{DateTime, NaiveDate, NaiveTime, SecondsFormat, TimeZone, Utc};
use serde::{Deserialize, Deserializer};

use crate::model::{
    default_status_id, is_valid_task_id, normalize_assignees, normalize_tags, title_from_id,
    Comment, Doc, FieldValue, Priority, Recurrence, Reminder, Status, Task,
};

#[derive(Debug, thiserror::Error)]
pub enum MarkdownError {
    #[error("invalid YAML frontmatter: {0}")]
    Yaml(String),
}

#[derive(Debug, Default, Deserialize)]
struct Frontmatter {
    id: Option<String>,
    parent: Option<String>,
    #[serde(default)]
    waiting_on: Vec<String>,
    #[serde(default)]
    related: Vec<String>,
    #[serde(default)]
    linked_docs: Vec<String>,
    title: Option<String>,
    #[serde(default = "default_status_id")]
    status: String,
    #[serde(default = "crate::model::default_task_type")]
    task_type: String,
    #[serde(default)]
    priority: Priority,
    #[serde(default)]
    rank: Option<f64>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    assignees: Vec<String>,
    #[serde(default)]
    watchers: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_due_date")]
    due_date: Option<NaiveDate>,
    #[serde(default, deserialize_with = "deserialize_due_date")]
    start_date: Option<NaiveDate>,
    #[serde(default, deserialize_with = "deserialize_due_time")]
    due_time: Option<NaiveTime>,
    #[serde(default, deserialize_with = "deserialize_due_time")]
    start_time: Option<NaiveTime>,
    #[serde(default)]
    sprint: Option<String>,
    #[serde(default)]
    recurrence: Option<Recurrence>,
    #[serde(default)]
    reminders: Vec<Reminder>,
    #[serde(default, deserialize_with = "deserialize_created_at")]
    created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    created_by: Option<String>,
    #[serde(default)]
    custom_id: Option<String>,
    #[serde(default, deserialize_with = "deserialize_created_at")]
    closed_at: Option<DateTime<Utc>>,
    #[serde(default)]
    order: Option<f64>,
    #[serde(default)]
    fields: BTreeMap<String, FieldValue>,
    #[serde(default)]
    comments: Vec<crate::model::Comment>,
    #[serde(default)]
    activity: Vec<crate::model::ActivityEntry>,
    #[serde(default)]
    checklists: Vec<crate::model::Checklist>,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    favorite: bool,
    #[serde(default)]
    milestone: bool,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    attachments: Vec<crate::model::Attachment>,
    #[serde(default)]
    cover: Option<String>,
    #[serde(default)]
    cover_position: Option<f32>,
    #[serde(default)]
    time_estimate: Option<u64>,
    #[serde(default)]
    assignee_estimates: Vec<crate::model::AssigneeEstimate>,
    #[serde(default)]
    sprint_points: Option<u32>,
    #[serde(default)]
    assignee_points: Vec<crate::model::AssigneePoints>,
    #[serde(default)]
    time_entries: Vec<crate::model::TimeEntry>,
}

fn deserialize_due_date<'de, D>(deserializer: D) -> Result<Option<NaiveDate>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_yaml_ng::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| match value {
        serde_yaml_ng::Value::String(raw) => parse_date(&raw),
        _ => None,
    }))
}

fn deserialize_due_time<'de, D>(deserializer: D) -> Result<Option<NaiveTime>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_yaml_ng::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| match value {
        serde_yaml_ng::Value::String(raw) => NaiveTime::parse_from_str(raw.trim(), "%H:%M")
            .ok()
            .or_else(|| NaiveTime::parse_from_str(raw.trim(), "%H:%M:%S").ok()),
        _ => None,
    }))
}

fn deserialize_created_at<'de, D>(deserializer: D) -> Result<Option<DateTime<Utc>>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_yaml_ng::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| match value {
        serde_yaml_ng::Value::String(raw) => parse_timestamp(&raw),
        _ => None,
    }))
}

fn parse_date(raw: &str) -> Option<NaiveDate> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok()
}

fn parse_timestamp(raw: &str) -> Option<DateTime<Utc>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
        return Some(parsed.with_timezone(&Utc));
    }
    if let Ok(parsed) = chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S") {
        return Some(Utc.from_utc_datetime(&parsed));
    }
    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return Some(Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0)?));
    }
    None
}

/// Parses a `.md` file into a task.
///
/// `fallback_id` is normally the file stem. Frontmatter id wins when present.
/// A file without frontmatter is still treated as a task, using the Markdown
/// body as its notes.
#[derive(Debug, Default, Deserialize)]
struct DocFrontmatter {
    id: Option<String>,
    title: Option<String>,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    cover: Option<String>,
    #[serde(default)]
    favorite: bool,
    #[serde(default)]
    wiki: bool,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_created_at")]
    created_at: Option<DateTime<Utc>>,
    #[serde(default, deserialize_with = "deserialize_created_at")]
    updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    comments: Vec<Comment>,
    #[serde(default)]
    watchers: Vec<String>,
}

fn normalize_doc_value(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Parses a Docs-hub Markdown file.
pub fn parse_doc(source: &str, fallback_id: &str) -> Result<Doc, MarkdownError> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let normalized = source.replace("\r\n", "\n");
    let (frontmatter, body) = match split_frontmatter(&normalized) {
        Some((yaml, body)) => {
            let parsed = if yaml.trim().is_empty() {
                DocFrontmatter::default()
            } else {
                serde_yaml_ng::from_str::<DocFrontmatter>(yaml)
                    .map_err(|err| MarkdownError::Yaml(err.to_string()))?
            };
            (parsed, body)
        }
        None => (DocFrontmatter::default(), normalized.as_str()),
    };
    let id = frontmatter
        .id
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| fallback_id.to_owned());
    let title = frontmatter
        .title
        .map(|title| title.trim().to_owned())
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| title_from_id(&id));
    Ok(Doc {
        id,
        title,
        parent: frontmatter
            .parent
            .filter(|parent| !parent.trim().is_empty()),
        location: normalize_doc_value(frontmatter.location),
        icon: normalize_doc_value(frontmatter.icon),
        cover: normalize_doc_value(frontmatter.cover),
        favorite: frontmatter.favorite,
        wiki: frontmatter.wiki,
        kind: crate::model::DocKind::parse(frontmatter.kind.as_deref().unwrap_or("page")),
        archived: frontmatter.archived,
        created_at: frontmatter.created_at.unwrap_or_else(Utc::now),
        updated_at: frontmatter
            .updated_at
            .or(frontmatter.created_at)
            .unwrap_or_else(Utc::now),
        body: body.to_owned(),
        tags: normalize_tags(frontmatter.tags),
        comments: frontmatter.comments,
        watchers: normalize_assignees(frontmatter.watchers),
    })
}

/// Serializes a Doc as YAML frontmatter followed by its Markdown body.
pub fn serialize_doc(doc: &Doc) -> String {
    let mut out = String::with_capacity(doc.body.len() + 256);
    out.push_str("---\n");
    let _ = writeln!(out, "id: {}", yaml_string(&doc.id));
    let _ = writeln!(out, "title: {}", yaml_string(&doc.title));
    if let Some(parent) = &doc.parent {
        let _ = writeln!(out, "parent: {}", yaml_string(parent));
    }
    if let Some(location) = &doc.location {
        let _ = writeln!(out, "location: {}", yaml_string(location));
    }
    if let Some(icon) = doc.icon.as_deref().filter(|icon| !icon.trim().is_empty()) {
        let _ = writeln!(out, "icon: {}", yaml_string(icon));
    }
    if let Some(cover) = doc
        .cover
        .as_deref()
        .filter(|cover| !cover.trim().is_empty())
    {
        let _ = writeln!(out, "cover: {}", yaml_string(cover));
    }
    if doc.favorite {
        out.push_str("favorite: true\n");
    }
    if doc.wiki {
        out.push_str("wiki: true\n");
    }
    if !doc.kind.is_page() {
        let _ = writeln!(out, "kind: {}", yaml_string(doc.kind.as_str()));
    }
    if doc.archived {
        out.push_str("archived: true\n");
    }
    if !doc.tags.is_empty() {
        out.push_str("tags: [");
        for (index, tag) in doc.tags.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            out.push_str(&yaml_string(tag));
        }
        out.push_str("]\n");
    }
    let _ = writeln!(
        out,
        "created_at: {}",
        yaml_string(&doc.created_at.to_rfc3339_opts(SecondsFormat::AutoSi, true))
    );
    let _ = writeln!(
        out,
        "updated_at: {}",
        yaml_string(&doc.updated_at.to_rfc3339_opts(SecondsFormat::AutoSi, true))
    );
    if !doc.watchers.is_empty() {
        out.push_str("watchers: [");
        for (index, person) in doc.watchers.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            out.push_str(&yaml_string(person));
        }
        out.push_str("]\n");
    }
    write_comments(&mut out, &doc.comments);
    out.push_str("---\n");
    out.push_str(&doc.body);
    out
}

/// Renders a Doc as a standalone HTML document.
pub fn doc_to_html(doc: &Doc) -> String {
    let title = escape_html(&doc.title);
    let mut out = String::new();
    out.push_str("<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    let _ = writeln!(out, "<title>{title}</title>");
    if !doc.tags.is_empty() {
        let tags = doc
            .tags
            .iter()
            .map(|tag| escape_html(tag))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(out, "<meta name=\"tags\" content=\"{tags}\">");
    }
    out.push_str(
        "<style>\
         :root{color-scheme:light dark}\
         body{margin:0;background:#fff;color:#1f2933;font:16px/1.65 system-ui,-apple-system,\"Segoe UI\",sans-serif}\
         main{max-width:760px;margin:0 auto;padding:48px 24px}\
         h1,h2,h3,h4,h5,h6{line-height:1.25;margin:1.6em 0 .6em}\
         h1{font-size:2rem}h2{font-size:1.5rem}h3{font-size:1.25rem}\
         p{margin:.8em 0}a{color:#3b6fd4}\
         pre{background:#f4f6f8;padding:12px 14px;border-radius:6px;overflow:auto}\
         code{font-family:ui-monospace,SFMono-Regular,Consolas,monospace;font-size:.92em}\
         :not(pre)>code{background:#f4f6f8;padding:2px 5px;border-radius:4px}\
         blockquote{border-left:3px solid #d9e2ec;margin:1em 0;padding:.1em 0 .1em 16px;color:#52606d}\
         table{border-collapse:collapse;width:100%;margin:1em 0}\
         th,td{border:1px solid #d9e2ec;padding:6px 10px;text-align:left;vertical-align:top}\
         img{max-width:100%;border-radius:6px}\
         hr{border:0;border-top:1px solid #d9e2ec;margin:1.6em 0}\
         li{margin:.2em 0}\
         input[type=checkbox]{margin-right:6px}\
         @media (prefers-color-scheme:dark){body{background:#121417;color:#e4e7eb}\
         pre,:not(pre)>code{background:#1f2429}blockquote{border-color:#3e4c59;color:#9aa5b1}\
         th,td{border-color:#3e4c59}hr{border-color:#3e4c59}a{color:#7aa7ff}}\
         </style>\n</head>\n<body>\n<main>\n",
    );
    if !doc.body.trim_start().starts_with("# ") {
        let _ = writeln!(out, "<h1>{title}</h1>");
    }
    out.push_str(&markdown_to_html(&doc.body));
    out.push_str("</main>\n</body>\n</html>\n");
    out
}

/// Renders the Markdown subset used by Docs as HTML.
pub fn markdown_to_html(source: &str) -> String {
    let normalized = source.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut out = String::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            index += 1;
            continue;
        }
        if trimmed.starts_with("```") {
            let language = trimmed.trim_start_matches('`').trim();
            index += 1;
            let mut code = Vec::new();
            while index < lines.len() && !lines[index].trim().starts_with("```") {
                code.push(lines[index]);
                index += 1;
            }
            index += usize::from(index < lines.len());
            let class = if language.is_empty() {
                String::new()
            } else {
                format!(" class=\"language-{}\"", escape_html(language))
            };
            let _ = writeln!(
                out,
                "<pre><code{class}>{}</code></pre>",
                escape_html(&code.join("\n"))
            );
            continue;
        }
        if let Some((level, text)) = heading(trimmed) {
            let _ = writeln!(out, "<h{level}>{}</h{level}>", inline_html(text));
            index += 1;
            continue;
        }
        if is_rule(trimmed) {
            out.push_str("<hr>\n");
            index += 1;
            continue;
        }
        if trimmed.starts_with('>') {
            let mut quote = Vec::new();
            while index < lines.len() && lines[index].trim_start().starts_with('>') {
                quote.push(
                    lines[index]
                        .trim_start()
                        .trim_start_matches('>')
                        .trim_start(),
                );
                index += 1;
            }
            out.push_str("<blockquote>\n");
            for line in quote {
                if line.is_empty() {
                    out.push_str("<br>");
                } else {
                    let _ = writeln!(out, "<p>{}</p>", inline_html(line));
                }
            }
            out.push_str("</blockquote>\n");
            continue;
        }
        if let Some((ordered, _)) = list_marker(line) {
            let tag = if ordered { "ol" } else { "ul" };
            let _ = writeln!(out, "<{tag}>");
            while index < lines.len() {
                let Some((item_ordered, item)) = list_marker(lines[index]) else {
                    break;
                };
                if item_ordered != ordered {
                    break;
                }
                let (checkbox, text) = task_item(&item);
                match checkbox {
                    Some(checked) => {
                        let _ = writeln!(
                            out,
                            "<li><input type=\"checkbox\" disabled{}> {}</li>",
                            if checked { " checked" } else { "" },
                            inline_html(&text)
                        );
                    }
                    None => {
                        let _ = writeln!(out, "<li>{}</li>", inline_html(&text));
                    }
                }
                index += 1;
            }
            let _ = writeln!(out, "</{tag}>");
            continue;
        }
        if is_table_start(&lines, index) {
            let headers = table_cells(lines[index]);
            index += 2;
            let _ = writeln!(out, "<table>\n<thead><tr>");
            for header in &headers {
                let _ = writeln!(out, "<th>{}</th>", inline_html(header));
            }
            out.push_str("</tr></thead>\n<tbody>\n");
            while index < lines.len()
                && lines[index].contains('|')
                && !lines[index].trim().is_empty()
            {
                let cells = table_cells(lines[index]);
                out.push_str("<tr>");
                for cell in &cells {
                    let _ = writeln!(out, "<td>{}</td>", inline_html(cell));
                }
                out.push_str("</tr>\n");
                index += 1;
            }
            out.push_str("</tbody>\n</table>\n");
            continue;
        }
        let mut paragraph = Vec::new();
        while index < lines.len() {
            let line = lines[index];
            let trimmed = line.trim();
            if trimmed.is_empty()
                || trimmed.starts_with("```")
                || trimmed.starts_with('>')
                || heading(trimmed).is_some()
                || is_rule(trimmed)
                || list_marker(line).is_some()
                || is_table_start(&lines, index)
            {
                break;
            }
            paragraph.push(trimmed);
            index += 1;
        }
        let _ = writeln!(out, "<p>{}</p>", inline_html(&paragraph.join(" ")));
    }
    out
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let hashes = line.chars().take_while(|ch| *ch == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = line[hashes..].strip_prefix(' ')?;
    Some((hashes, rest.trim()))
}

fn is_rule(line: &str) -> bool {
    matches!(line, "---" | "***" | "___")
        || (line.len() >= 3 && line.chars().all(|ch| ch == '-'))
        || (line.len() >= 3 && line.chars().all(|ch| ch == '*'))
}

fn list_marker(line: &str) -> Option<(bool, String)> {
    let trimmed = line.trim_start();
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(marker) {
            return Some((false, rest.to_owned()));
        }
    }
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && trimmed[digits..].starts_with(". ") {
        return Some((true, trimmed[digits + 2..].to_owned()));
    }
    None
}

fn task_item(item: &str) -> (Option<bool>, String) {
    let trimmed = item.trim_start();
    if let Some(rest) = trimmed.strip_prefix("[ ] ") {
        return (Some(false), rest.to_owned());
    }
    if let Some(rest) = trimmed
        .strip_prefix("[x] ")
        .or_else(|| trimmed.strip_prefix("[X] "))
    {
        return (Some(true), rest.to_owned());
    }
    (None, item.to_owned())
}

fn is_table_start(lines: &[&str], index: usize) -> bool {
    index + 1 < lines.len()
        && lines[index].contains('|')
        && lines[index + 1].contains('-')
        && lines[index + 1]
            .trim()
            .chars()
            .all(|ch| matches!(ch, '|' | '-' | ':' | ' '))
}

fn table_cells(line: &str) -> Vec<String> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(|cell| cell.trim().to_owned())
        .collect()
}

fn inline_html(text: &str) -> String {
    let escaped = escape_html(text);
    let mut out = replace_pair(&escaped, "**", "<strong>", "</strong>");
    out = replace_pair(&out, "~~", "<del>", "</del>");
    out = replace_pair(&out, "`", "<code>", "</code>");
    out = replace_pair(&out, "*", "<em>", "</em>");
    out = render_images(&out);
    out = render_links(&out);
    out.replace("&lt;u&gt;", "<u>")
        .replace("&lt;/u&gt;", "</u>")
}

fn replace_pair(text: &str, marker: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(marker) {
        let after = &rest[start + marker.len()..];
        let Some(end) = after.find(marker) else {
            break;
        };
        out.push_str(&rest[..start]);
        out.push_str(open);
        out.push_str(&after[..end]);
        out.push_str(close);
        rest = &after[end + marker.len()..];
    }
    out.push_str(rest);
    out
}

fn render_images(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        let Some(mid) = rest[start + 2..].find("](") else {
            break;
        };
        let mid = start + 2 + mid;
        let Some(end) = rest[mid + 2..].find(')') else {
            break;
        };
        let end = mid + 2 + end;
        let alt = &rest[start + 2..mid];
        let src = &rest[mid + 2..end];
        out.push_str(&rest[..start]);
        if safe_media_url(src) {
            let _ = write!(out, "<img src=\"{src}\" alt=\"{alt}\" loading=\"lazy\">");
        } else {
            out.push_str(alt);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn render_links(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let Some(mid) = rest[start + 1..].find("](") else {
            break;
        };
        let mid = start + 1 + mid;
        let Some(end) = rest[mid + 2..].find(')') else {
            break;
        };
        let end = mid + 2 + end;
        let label = &rest[start + 1..mid];
        let url = &rest[mid + 2..end];
        out.push_str(&rest[..start]);
        if safe_link_url(url) {
            let _ = write!(
                out,
                "<a href=\"{url}\" rel=\"noopener noreferrer\">{label}</a>"
            );
        } else {
            out.push_str(label);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn safe_link_url(url: &str) -> bool {
    url.starts_with("http://")
        || url.starts_with("https://")
        || url.starts_with("mailto:")
        || url.starts_with('/')
        || url.starts_with("./")
        || url.starts_with("../")
}

fn safe_media_url(url: &str) -> bool {
    url.starts_with("http://")
        || url.starts_with("https://")
        || url.starts_with('/')
        || url.starts_with("./")
        || url.starts_with("../")
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Writes the shared task/Doc comment block into YAML frontmatter.
fn write_comments(out: &mut String, comments: &[Comment]) {
    if comments.is_empty() {
        return;
    }
    out.push_str("comments:\n");
    for comment in comments {
        let _ = writeln!(out, "  - id: {}", yaml_string(&comment.id));
        if let Some(parent) = &comment.parent {
            let _ = writeln!(out, "    parent: {}", yaml_string(parent));
        }
        let _ = writeln!(out, "    author: {}", yaml_string(&comment.author));
        let _ = writeln!(
            out,
            "    created_at: {}",
            yaml_string(
                &comment
                    .created_at
                    .to_rfc3339_opts(SecondsFormat::AutoSi, true)
            )
        );
        if let Some(scheduled) = &comment.scheduled_at {
            let _ = writeln!(
                out,
                "    scheduled_at: {}",
                yaml_string(&scheduled.to_rfc3339_opts(SecondsFormat::AutoSi, true))
            );
        }
        if let Some(edited) = &comment.edited_at {
            let _ = writeln!(
                out,
                "    edited_at: {}",
                yaml_string(&edited.to_rfc3339_opts(SecondsFormat::AutoSi, true))
            );
        }
        if !comment.reactions.is_empty() {
            out.push_str("    reactions:\n");
            for reaction in &comment.reactions {
                let _ = writeln!(out, "      - emoji: {}", yaml_string(&reaction.emoji));
                let _ = writeln!(out, "        author: {}", yaml_string(&reaction.author));
            }
        }
        if let Some(assignee) = &comment.assigned_to {
            let _ = writeln!(out, "    assigned_to: {}", yaml_string(assignee));
        }
        if comment.resolved {
            out.push_str("    resolved: true\n");
        }
        if !comment.attachments.is_empty() {
            out.push_str("    attachments:\n");
            for attachment in &comment.attachments {
                let _ = writeln!(out, "      - id: {}", yaml_string(&attachment.id));
                let _ = writeln!(out, "        name: {}", yaml_string(&attachment.name));
                let _ = writeln!(out, "        path: {}", yaml_string(&attachment.path));
                let _ = writeln!(out, "        size: {}", attachment.size);
            }
        }
        if let (Some(start), Some(end)) = (comment.anchor_start, comment.anchor_end) {
            let _ = writeln!(out, "    anchor_start: {start}");
            let _ = writeln!(out, "    anchor_end: {end}");
        }
        let _ = writeln!(out, "    body: {}", yaml_string(&comment.body));
    }
}

/// Map legacy or hand-written status values to the built-in canonical ids.
/// Custom ids pass through unchanged; the workspace catalogue resolves them
/// once the task is loaded into an engine.
fn canonical_status_id(raw: &str) -> String {
    crate::model::canonical_status_key(raw)
}

fn status_display_name(id: &str) -> String {
    match id {
        value if value == Status::Todo.as_str() => Status::Todo.label().to_owned(),
        value if value == Status::InProgress.as_str() => Status::InProgress.label().to_owned(),
        value if value == Status::Done.as_str() => Status::Done.label().to_owned(),
        value => value.replace('_', " "),
    }
}

pub fn parse_task(source: &str, fallback_id: &str) -> Result<Task, MarkdownError> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");

    let (frontmatter, body) = match split_frontmatter(&normalized) {
        Some((yaml, body)) => {
            let parsed = if yaml.trim().is_empty() {
                Frontmatter::default()
            } else {
                serde_yaml_ng::from_str::<Frontmatter>(yaml)
                    .map_err(|err| MarkdownError::Yaml(err.to_string()))?
            };
            (parsed, body)
        }
        None => (Frontmatter::default(), normalized.as_str()),
    };

    let id = frontmatter
        .id
        .filter(|id| is_valid_task_id(id))
        .unwrap_or_else(|| {
            if is_valid_task_id(fallback_id) {
                fallback_id.to_owned()
            } else {
                "task".to_owned()
            }
        });

    let title = frontmatter
        .title
        .map(|title| title.trim().to_owned())
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| title_from_id(&id));

    let body = body
        .trim_start_matches('\n')
        .trim_end_matches('\n')
        .to_owned();

    let status = canonical_status_id(&frontmatter.status);
    let status_kind = match status.as_str() {
        value if value == Status::Done.as_str() => Status::Done,
        value if value == Status::InProgress.as_str() => Status::InProgress,
        _ => Status::Todo,
    };
    let (status_name, status_color) = match status_kind {
        kind if status == kind.as_str() => {
            (kind.label().to_owned(), kind.default_color().to_owned())
        }
        _ => (status_display_name(&status), String::new()),
    };

    Ok(Task {
        id,
        // The store fills this in from the file's folder; the Markdown file
        // itself carries no list metadata.
        list: None,
        parent: frontmatter
            .parent
            .filter(|parent| !parent.trim().is_empty()),
        waiting_on: frontmatter
            .waiting_on
            .into_iter()
            .filter(|key| !key.trim().is_empty())
            .collect(),
        related: frontmatter
            .related
            .into_iter()
            .filter(|key| !key.trim().is_empty())
            .collect(),
        linked_docs: frontmatter
            .linked_docs
            .into_iter()
            .filter(|id| !id.trim().is_empty())
            .collect(),
        title,
        status,
        status_kind,
        status_name,
        status_color,
        task_type: frontmatter.task_type,
        priority: frontmatter.priority,
        rank: frontmatter.rank.filter(|value| value.is_finite()),
        tags: normalize_tags(frontmatter.tags),
        assignees: normalize_assignees(frontmatter.assignees),
        watchers: normalize_assignees(frontmatter.watchers),
        due_date: frontmatter.due_date,
        start_date: frontmatter.start_date,
        due_time: frontmatter.due_time,
        start_time: frontmatter.start_time,
        sprint: frontmatter
            .sprint
            .filter(|sprint| !sprint.trim().is_empty()),
        recurrence: frontmatter.recurrence.map(Recurrence::normalized),
        reminders: frontmatter.reminders,
        created_at: frontmatter.created_at.unwrap_or_else(Utc::now),
        created_by: frontmatter
            .created_by
            .filter(|creator| !creator.trim().is_empty())
            .unwrap_or_default(),
        custom_id: frontmatter
            .custom_id
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_default(),
        closed_at: frontmatter.closed_at,
        order: frontmatter.order,
        archived: frontmatter.archived,
        favorite: frontmatter.favorite,
        milestone: frontmatter.milestone,
        private: frontmatter.private,
        body,
        fields: frontmatter.fields,
        comments: frontmatter.comments,
        activity: frontmatter.activity,
        checklists: frontmatter.checklists,
        attachments: frontmatter.attachments,
        cover: frontmatter.cover.filter(|cover| !cover.trim().is_empty()),
        cover_position: frontmatter
            .cover_position
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(0.0, 100.0)),
        time_estimate: frontmatter.time_estimate.filter(|seconds| *seconds > 0),
        assignee_estimates: crate::model::normalize_assignee_estimates(
            frontmatter.assignee_estimates,
        ),
        sprint_points: frontmatter.sprint_points,
        assignee_points: crate::model::normalize_assignee_points(frontmatter.assignee_points),
        time_entries: frontmatter.time_entries,
    })
}

/// Serializes a task as YAML frontmatter followed by its Markdown body.
///
/// Missing optional fields are omitted, which keeps diffs small and the files
/// pleasant to read in Obsidian.
pub fn serialize_task(task: &Task) -> String {
    let mut out = String::with_capacity(task.body.len() + 512);
    out.push_str("---\n");
    let _ = writeln!(out, "id: {}", yaml_string(&task.id));
    if let Some(parent) = &task.parent {
        let _ = writeln!(out, "parent: {}", yaml_string(parent));
    }
    if !task.waiting_on.is_empty() {
        out.push_str("waiting_on: [");
        for (index, key) in task.waiting_on.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            out.push_str(&yaml_string(key));
        }
        out.push_str("]\n");
    }
    if !task.related.is_empty() {
        out.push_str("related: [");
        for (index, key) in task.related.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            out.push_str(&yaml_string(key));
        }
        out.push_str("]\n");
    }
    if !task.linked_docs.is_empty() {
        out.push_str("linked_docs: [");
        for (index, id) in task.linked_docs.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            out.push_str(&yaml_string(id));
        }
        out.push_str("]\n");
    }
    let _ = writeln!(out, "title: {}", yaml_string(task.title.trim()));
    let _ = writeln!(out, "status: {}", yaml_string(&task.status));
    if task.task_type != crate::model::default_task_type() {
        let _ = writeln!(out, "task_type: {}", yaml_string(&task.task_type));
    }
    let _ = writeln!(out, "priority: {}", yaml_string(task.priority.as_str()));
    if let Some(rank) = task.rank.filter(|value| value.is_finite()) {
        let _ = writeln!(out, "rank: {}", crate::model::format_rank(rank));
    }
    if task.archived {
        out.push_str("archived: true\n");
    }
    if task.favorite {
        out.push_str("favorite: true\n");
    }
    if task.milestone {
        out.push_str("milestone: true\n");
    }
    if task.private {
        out.push_str("private: true\n");
    }

    out.push_str("tags: [");
    for (index, tag) in task.tags.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&yaml_string(tag));
    }
    out.push_str("]\n");
    if !task.assignees.is_empty() {
        out.push_str("assignees: [");
        for (index, person) in task.assignees.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            out.push_str(&yaml_string(person));
        }
        out.push_str("]\n");
    }
    if !task.watchers.is_empty() {
        out.push_str("watchers: [");
        for (index, person) in task.watchers.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            out.push_str(&yaml_string(person));
        }
        out.push_str("]\n");
    }

    if let Some(due) = task.due_date {
        let _ = writeln!(
            out,
            "due_date: {}",
            yaml_string(&due.format("%Y-%m-%d").to_string())
        );
    }
    if let Some(start) = task.start_date {
        let _ = writeln!(
            out,
            "start_date: {}",
            yaml_string(&start.format("%Y-%m-%d").to_string())
        );
    }
    if let Some(due_time) = task.due_time {
        if task.due_date.is_some() {
            let _ = writeln!(
                out,
                "due_time: {}",
                yaml_string(&due_time.format("%H:%M").to_string())
            );
        }
    }
    if let Some(start_time) = task.start_time {
        if task.start_date.is_some() {
            let _ = writeln!(
                out,
                "start_time: {}",
                yaml_string(&start_time.format("%H:%M").to_string())
            );
        }
    }
    if let Some(sprint) = &task.sprint {
        if !sprint.trim().is_empty() {
            let _ = writeln!(out, "sprint: {}", yaml_string(sprint));
        }
    }
    if let Some(recurrence) = &task.recurrence {
        out.push_str("recurrence:\n");
        let _ = writeln!(
            out,
            "  frequency: {}",
            yaml_string(recurrence.frequency.as_str())
        );
        let _ = writeln!(out, "  interval: {}", recurrence.interval.max(1));
        if !recurrence.weekdays.is_empty() {
            let days: Vec<String> = recurrence.weekdays.iter().map(u32::to_string).collect();
            let _ = writeln!(out, "  weekdays: [{}]", days.join(", "));
        }
        if recurrence.monthly_week > 0 {
            let _ = writeln!(out, "  monthly_week: {}", recurrence.monthly_week);
            let _ = writeln!(out, "  monthly_weekday: {}", recurrence.monthly_weekday);
        }
        if let Some(ends_on) = recurrence.ends_on {
            let _ = writeln!(
                out,
                "  ends_on: {}",
                yaml_string(&ends_on.format("%Y-%m-%d").to_string())
            );
        }
        if let Some(left) = recurrence.occurrences_left {
            let _ = writeln!(out, "  occurrences_left: {left}");
        }
        if let Some(series) = &recurrence.series {
            let _ = writeln!(out, "  series: {}", yaml_string(series));
        }
    }
    if !task.reminders.is_empty() {
        out.push_str("reminders:\n");
        for reminder in &task.reminders {
            let _ = writeln!(out, "  - id: {}", yaml_string(&reminder.id));
            let _ = writeln!(
                out,
                "    minutes_before: {}",
                reminder.minutes_before.max(0)
            );
            if let Some(at) = reminder.at {
                let _ = writeln!(
                    out,
                    "    at: {}",
                    yaml_string(&at.to_rfc3339_opts(SecondsFormat::AutoSi, true))
                );
            }
            if reminder.fired {
                out.push_str("    fired: true\n");
            }
        }
    }
    let _ = writeln!(
        out,
        "created_at: {}",
        yaml_string(&task.created_at.to_rfc3339_opts(SecondsFormat::AutoSi, true))
    );
    if !task.created_by.trim().is_empty() {
        let _ = writeln!(out, "created_by: {}", yaml_string(&task.created_by));
    }
    if !task.custom_id.trim().is_empty() {
        let _ = writeln!(out, "custom_id: {}", yaml_string(&task.custom_id));
    }
    if let Some(closed_at) = task.closed_at {
        let _ = writeln!(
            out,
            "closed_at: {}",
            yaml_string(&closed_at.to_rfc3339_opts(SecondsFormat::AutoSi, true))
        );
    }
    if let Some(order) = task.order {
        let _ = writeln!(out, "order: {order}");
    }
    if !task.fields.is_empty() {
        out.push_str("fields:\n");
        for (key, value) in &task.fields {
            let _ = writeln!(out, "  {}: {}", yaml_key(key), yaml_field_value(value));
        }
    }
    if !task.activity.is_empty() {
        out.push_str("activity:\n");
        for entry in &task.activity {
            let _ = writeln!(out, "  - id: {}", yaml_string(&entry.id));
            let _ = writeln!(
                out,
                "    created_at: {}",
                yaml_string(
                    &entry
                        .created_at
                        .to_rfc3339_opts(SecondsFormat::AutoSi, true)
                )
            );
            let _ = writeln!(out, "    author: {}", yaml_string(&entry.author));
            let _ = writeln!(out, "    kind: {}", yaml_string(&entry.kind));
            let _ = writeln!(out, "    message: {}", yaml_string(&entry.message));
        }
    }
    if !task.comments.is_empty() {
        write_comments(&mut out, &task.comments);
    }
    if !task.checklists.is_empty() {
        out.push_str("checklists:\n");
        for checklist in &task.checklists {
            let _ = writeln!(out, "  - id: {}", yaml_string(&checklist.id));
            let _ = writeln!(out, "    name: {}", yaml_string(&checklist.name));
            if !checklist.items.is_empty() {
                out.push_str("    items:\n");
                for item in &checklist.items {
                    let _ = writeln!(out, "      - id: {}", yaml_string(&item.id));
                    let _ = writeln!(out, "        text: {}", yaml_string(&item.text));
                    let _ = writeln!(out, "        done: {}", item.done);
                    if let Some(assignee) = &item.assignee {
                        let _ = writeln!(out, "        assignee: {}", yaml_string(assignee));
                    }
                    if let Some(due) = item.due_date {
                        let _ = writeln!(out, "        due_date: \"{}\"", due.format("%Y-%m-%d"));
                    }
                }
            }
        }
    }
    if !task.attachments.is_empty() {
        out.push_str("attachments:\n");
        for attachment in &task.attachments {
            let _ = writeln!(out, "  - id: {}", yaml_string(&attachment.id));
            let _ = writeln!(out, "    name: {}", yaml_string(&attachment.name));
            let _ = writeln!(out, "    path: {}", yaml_string(&attachment.path));
            let _ = writeln!(out, "    size: {}", attachment.size);
        }
    }
    if let Some(cover) = &task.cover {
        let _ = writeln!(out, "cover: {}", yaml_string(cover));
    }
    if let Some(position) = task.cover_position {
        let _ = writeln!(
            out,
            "cover_position: {}",
            (position.clamp(0.0, 100.0) * 10.0).round() / 10.0
        );
    }
    if let Some(estimate) = task.time_estimate {
        let _ = writeln!(out, "time_estimate: {estimate}");
    }
    if !task.assignee_estimates.is_empty() {
        out.push_str("assignee_estimates:\n");
        for share in &task.assignee_estimates {
            let _ = writeln!(out, "  - person: {}", yaml_string(&share.person));
            let _ = writeln!(out, "    seconds: {}", share.seconds);
        }
    }
    if let Some(points) = task.sprint_points {
        let _ = writeln!(out, "sprint_points: {points}");
    }
    if !task.assignee_points.is_empty() {
        out.push_str("assignee_points:\n");
        for share in &task.assignee_points {
            let _ = writeln!(out, "  - person: {}", yaml_string(&share.person));
            let _ = writeln!(out, "    points: {}", share.points);
        }
    }
    if !task.time_entries.is_empty() {
        out.push_str("time_entries:\n");
        for entry in &task.time_entries {
            let _ = writeln!(out, "  - id: {}", yaml_string(&entry.id));
            let _ = writeln!(
                out,
                "    start: {}",
                yaml_string(&entry.start.to_rfc3339_opts(SecondsFormat::AutoSi, true))
            );
            if let Some(end) = &entry.end {
                let _ = writeln!(
                    out,
                    "    end: {}",
                    yaml_string(&end.to_rfc3339_opts(SecondsFormat::AutoSi, true))
                );
            }
            let _ = writeln!(out, "    duration: {}", entry.duration);
            if !entry.description.is_empty() {
                let _ = writeln!(out, "    description: {}", yaml_string(&entry.description));
            }
            if entry.billable {
                out.push_str("    billable: true\n");
            }
            if !entry.tags.is_empty() {
                out.push_str("    tags:\n");
                for tag in &entry.tags {
                    let _ = writeln!(out, "      - {}", yaml_string(tag));
                }
            }
        }
    }
    out.push_str("---\n");

    let body = task.body.trim_start_matches('\n').trim_end_matches('\n');
    if !body.is_empty() {
        out.push_str(body);
        out.push('\n');
    }
    out
}

/// Escapes a string for a YAML double-quoted scalar.
fn yaml_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => {
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Writes a frontmatter key plainly when safe, otherwise as a quoted scalar.
fn yaml_key(raw: &str) -> String {
    if !raw.is_empty()
        && raw
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_'))
    {
        raw.to_owned()
    } else {
        yaml_string(raw)
    }
}

fn yaml_field_value(value: &FieldValue) -> String {
    match value {
        FieldValue::List(values) => {
            let items: Vec<String> = values.iter().map(|value| yaml_string(value)).collect();
            format!("[{}]", items.join(", "))
        }
        FieldValue::Text(value) => yaml_string(value),
        FieldValue::Bool(value) => value.to_string(),
        FieldValue::Number(value) if value.is_finite() => {
            if value.fract() == 0.0 && value.abs() < 1e15 {
                format!("{}", *value as i64)
            } else {
                value.to_string()
            }
        }
        FieldValue::Number(value) => yaml_string(&value.to_string()),
    }
}

/// Returns `(yaml, body)` only when the source starts with a complete,
/// closing `---` delimiter. An unclosed leading rule is treated as Markdown.
fn split_frontmatter(source: &str) -> Option<(&str, &str)> {
    let mut pos = 0;
    let mut yaml_start = None;

    while pos < source.len() {
        let line_end = source[pos..]
            .find('\n')
            .map(|offset| pos + offset)
            .unwrap_or(source.len());
        let line = source[pos..line_end].trim_end_matches('\r');
        let next = (line_end + 1).min(source.len());

        match yaml_start {
            None => {
                if line.trim() != "---" {
                    return None;
                }
                yaml_start = Some(next);
            }
            Some(start) => {
                if line.trim_end() == "---" {
                    return Some((&source[start..pos], &source[next..]));
                }
            }
        }

        if line_end >= source.len() {
            break;
        }
        pos = next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Priority, Status};
    use chrono::NaiveDate;

    fn sample() -> Task {
        let mut task = Task::new(
            "2026-11-27-buy-groceries",
            "Buy groceries",
            parse_timestamp("2026-11-27T16:00:00Z").unwrap(),
        );
        task.status = "in_progress".to_owned();
        task.status_kind = Status::InProgress;
        task.status_name = Status::InProgress.label().to_owned();
        task.status_color = Status::InProgress.default_color().to_owned();
        task.priority = Priority::High;
        task.tags = vec!["work".to_owned(), "mvp".to_owned()];
        task.assignees = vec!["Zakher".to_owned(), "Layla".to_owned()];
        task.watchers = vec!["Zakher".to_owned(), "Layla".to_owned()];
        task.linked_docs = vec!["doc-launch".to_owned()];
        task.assignee_estimates = vec![crate::model::AssigneeEstimate {
            person: "Ada".to_owned(),
            seconds: 3600,
        }];
        task.sprint_points = Some(5);
        task.assignee_points = vec![crate::model::AssigneePoints {
            person: "Ada".to_owned(),
            points: 2,
        }];
        let mut checklist = crate::model::Checklist::new("Launch");
        let mut item = crate::model::ChecklistItem::new("Ship the build");
        item.assignee = Some("Layla".to_owned());
        item.due_date = Some(NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
        checklist.items.push(item);
        task.checklists.push(checklist);
        task.due_date = Some(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        task.body = "Pick up milk.\n\n- [ ] eggs\n- [x] bread".to_owned();
        task
    }

    #[test]
    fn serializes_the_documented_format() {
        let text = serialize_task(&sample());
        assert!(text.starts_with("---\n"));
        assert!(text.contains("id: \"2026-11-27-buy-groceries\""));
        assert!(text.contains("title: \"Buy groceries\""));
        assert!(text.contains("status: \"in_progress\""));
        assert!(text.contains("priority: \"high\""));
        assert!(text.contains("tags: [\"work\", \"mvp\"]"));
        assert!(text.contains("assignees: [\"Zakher\", \"Layla\"]"));
        assert!(text.contains("watchers: [\"Zakher\", \"Layla\"]"));
        assert!(text.contains("linked_docs: [\"doc-launch\"]"));
        assert!(text.contains("checklists:\n"));
        assert!(text.contains("text: \"Ship the build\""));
        assert!(text.contains("assignee: \"Layla\""));
        assert!(text.contains("due_date: \"2026-11-30\""));
        assert!(text.contains("due_date: \"2026-12-01\""));
        assert!(text.contains("created_at: \"2026-11-27T16:00:00Z\""));
        assert!(text.contains("created_by: \"You\""));
        assert!(text.contains("assignee_estimates:\n"));
        assert!(text.contains("  - person: \"Ada\"\n"));
        assert!(text.contains("    seconds: 3600\n"));
        assert!(text.contains("sprint_points: 5\n"));
        assert!(text.contains("assignee_points:\n"));
        assert!(text.contains("  - person: \"Ada\"\n"));
        assert!(text.contains("    points: 2\n"));
        assert!(text.ends_with("---\nPick up milk.\n\n- [ ] eggs\n- [x] bread\n"));
    }

    #[test]
    fn round_trips_a_doc_with_a_parent() {
        let mut doc = crate::model::Doc::new("d-child", "Child page");
        doc.parent = Some("d-parent".to_owned());
        doc.favorite = true;
        doc.archived = true;
        doc.watchers = vec!["Ada".to_owned(), "Lin".to_owned()];
        doc.created_at = parse_timestamp("2026-12-06T09:00:00Z").unwrap();
        doc.updated_at = parse_timestamp("2026-12-06T10:00:00Z").unwrap();
        doc.body = "## Nested\n\nChild content.\n".to_owned();

        let text = serialize_doc(&doc);
        assert!(text.contains("parent: \"d-parent\""));
        assert!(text.contains("favorite: true"));
        assert!(text.contains("archived: true"));
        assert!(text.contains("watchers: [\"Ada\", \"Lin\"]"));

        let parsed = parse_doc(&text, "fallback-id").unwrap();
        assert_eq!(parsed, doc);
    }

    #[test]
    fn round_trips_doc_icon_and_cover() {
        let mut doc = crate::model::Doc::new("d-cover", "Covered page");
        doc.icon = Some("🚀".to_owned());
        doc.cover = Some("preset:ocean".to_owned());
        doc.created_at = parse_timestamp("2026-12-06T09:00:00Z").unwrap();
        doc.updated_at = parse_timestamp("2026-12-06T10:00:00Z").unwrap();
        doc.body = "Body stays untouched.\n".to_owned();

        let text = serialize_doc(&doc);
        assert!(text.contains("icon: \"🚀\""));
        assert!(text.contains("cover: \"preset:ocean\""));

        let parsed = parse_doc(&text, "fallback-id").unwrap();
        assert_eq!(parsed, doc);
    }

    #[test]
    fn legacy_docs_default_icon_and_cover_to_none() {
        let parsed = parse_doc(
            "---\nid: \"legacy\"\ntitle: \"Legacy page\"\ncreated_at: \"2026-12-06T09:00:00Z\"\nupdated_at: \"2026-12-06T10:00:00Z\"\n---\nOld notes.\n",
            "fallback-id",
        )
        .unwrap();

        assert_eq!(parsed.icon, None);
        assert_eq!(parsed.cover, None);
        assert!(!parsed.archived);
        assert_eq!(parsed.body, "Old notes.\n");
    }

    #[test]
    fn empty_doc_icon_and_cover_normalize_to_none() {
        let parsed = parse_doc(
            "---\nid: \"empty\"\ntitle: \"Empty metadata\"\nicon: \"  \"\ncover: \"\"\n---\n",
            "fallback-id",
        )
        .unwrap();

        assert_eq!(parsed.icon, None);
        assert_eq!(parsed.cover, None);
        assert!(!serialize_doc(&parsed).contains("icon:"));
        assert!(!serialize_doc(&parsed).contains("cover:"));
    }

    #[test]
    fn round_trips_doc_comments() {
        let mut doc = crate::model::Doc::new("d-comments", "Commented page");
        doc.created_at = parse_timestamp("2026-12-06T09:00:00Z").unwrap();
        doc.updated_at = parse_timestamp("2026-12-06T10:00:00Z").unwrap();
        doc.body = "Page body.\n".to_owned();
        let mut comment = crate::model::Comment::new("Looks good @Layla.");
        comment.id = "c-1".to_owned();
        comment.author = "Layla".to_owned();
        comment.created_at = parse_timestamp("2026-12-06T11:00:00Z").unwrap();
        doc.comments.push(comment);
        let mut edited = crate::model::Comment::new("Edited note.");
        edited.id = "c-2".to_owned();
        edited.created_at = parse_timestamp("2026-12-06T12:00:00Z").unwrap();
        edited.edited_at = Some(parse_timestamp("2026-12-06T12:30:00Z").unwrap());
        doc.comments.push(edited);

        let text = serialize_doc(&doc);
        assert!(text.contains("comments:\n"));
        assert!(text.contains("body: \"Looks good @Layla.\""));
        let parsed = parse_doc(&text, "fallback-id").unwrap();
        assert_eq!(parsed.comments.len(), 2);
        assert_eq!(parsed.comments[0].author, "Layla");
        assert_eq!(parsed.comments[1].edited_at, doc.comments[1].edited_at);
        assert_eq!(parsed, doc);
    }

    #[test]
    fn legacy_docs_default_comments_to_empty() {
        let parsed = parse_doc(
            "---\nid: \"legacy\"\ntitle: \"Legacy page\"\n---\nOld notes.\n",
            "fallback-id",
        )
        .unwrap();
        assert!(parsed.comments.is_empty());
        assert!(!serialize_doc(&parsed).contains("comments:"));
    }

    #[test]
    fn round_trips_doc_tags() {
        let mut doc = Doc::new("page", "Tagged page");
        doc.tags = vec!["work".to_owned(), "retro".to_owned()];
        let text = serialize_doc(&doc);
        assert!(text.contains("tags: [\"work\", \"retro\"]"));
        let parsed = parse_doc(&text, "fallback-id").unwrap();
        assert_eq!(parsed.tags, doc.tags);
        assert_eq!(parsed, doc);
    }

    #[test]
    fn renders_doc_markdown_as_html() {
        let mut doc = Doc::new("page", "Tagged page");
        doc.tags = vec!["work".to_owned()];
        doc.body = "# Heading\n\n**Bold** and [link](https://example.com).\n\n- [x] Done\n- [ ] Todo\n\n```rust\nfn main() {}\n```\n\n| Name | Value |\n| --- | --- |\n| A | <B> |\n".to_owned();
        let html = doc_to_html(&doc);
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<title>Tagged page</title>"));
        assert!(html.contains("name=\"tags\" content=\"work\""));
        assert!(html.contains("<h1>Heading</h1>"));
        assert!(html.contains("<strong>Bold</strong>"));
        assert!(html.contains("<a href=\"https://example.com\""));
        assert!(html.contains("type=\"checkbox\" disabled checked"));
        assert!(html.contains("language-rust"));
        assert!(html.contains("<table>"));
        assert!(html.contains("&lt;B&gt;"));
    }

    #[test]
    fn round_trips_doc_wiki_flag() {
        let mut doc = Doc::new("page", "Wiki page");
        doc.wiki = true;
        doc.location = Some("list:Work/Website/Design".to_owned());
        let text = serialize_doc(&doc);
        assert!(text.contains("wiki: true"));
        assert!(text.contains("location: \"list:Work/Website/Design\""));
        let parsed = parse_doc(&text, "fallback-id").unwrap();
        assert!(parsed.wiki);
        assert_eq!(parsed, doc);
    }

    #[test]
    fn round_trips_a_task() {
        let original = sample();
        let parsed = parse_task(&serialize_task(&original), &original.id).unwrap();
        assert_eq!(parsed, original);
    }

    /// Deterministic pseudo-random round-trip fuzz: serialize → parse must
    /// reproduce the task exactly across varied titles, bodies, and fields.
    #[test]
    fn fuzz_round_trip_varied_tasks() {
        let fragments = [
            "plain",
            "with \"quotes\"",
            "café ☕",
            "colon: value",
            "#hashtag",
            "[bracket]",
            "back\\slash",
            "emoji 🚀",
            "a/b/c",
            "trailing spaces   ",
        ];
        let mut state: u64 = 0x1234_5678_9abc_def0;
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as usize
        };
        for iteration in 0..30 {
            let mut task = sample();
            task.id = format!("fuzz-{iteration}");
            let title = format!(
                "{} {}",
                fragments[next() % fragments.len()],
                fragments[next() % fragments.len()]
            );
            task.title = title.trim().to_owned();
            task.body = format!(
                "# Heading {iteration}\n\n{}\n\n- [ ] item {}",
                fragments[next() % fragments.len()],
                fragments[next() % fragments.len()]
            );
            task.tags = vec![
                format!("tag{}", next() % 5),
                format!("tag{}", 5 + next() % 5),
            ];
            task.tags.sort();
            task.tags.dedup();
            task.assignees = vec![fragments[next() % fragments.len()].trim().to_owned()];
            task.due_date =
                NaiveDate::from_ymd_opt(2026, 1 + (next() % 12) as u32, 1 + (next() % 28) as u32);
            task.due_time = (next() % 3 == 0).then(|| {
                chrono::NaiveTime::from_hms_opt((next() % 24) as u32, (next() % 60) as u32, 0)
                    .unwrap()
            });
            task.fields.insert(
                "note".to_owned(),
                crate::model::FieldValue::Text(fragments[next() % fragments.len()].to_owned()),
            );
            task.fields.insert(
                "score".to_owned(),
                crate::model::FieldValue::Number((next() % 1000) as f64 / 8.0),
            );
            task.fields.insert(
                "flag".to_owned(),
                crate::model::FieldValue::Bool(next() % 2 == 0),
            );
            task.fields.insert(
                "labels".to_owned(),
                crate::model::FieldValue::List(
                    vec![fragments[next() % fragments.len()].to_owned()],
                ),
            );
            let text = serialize_task(&task);
            let parsed = parse_task(&text, &task.id).unwrap_or_else(|err| {
                panic!("iteration {iteration} failed to parse: {err}\n{text}")
            });
            assert_eq!(parsed, task, "iteration {iteration}\n{text}");
        }
    }

    #[test]
    fn round_trips_full_recurrence_rule() {
        let mut task = sample();
        let mut rule = crate::model::Recurrence::new(crate::model::RecurrenceFrequency::Monthly);
        rule.interval = 2;
        rule.weekdays = vec![1, 3];
        rule.monthly_week = 1;
        rule.monthly_weekday = 1;
        rule.ends_on = NaiveDate::from_ymd_opt(2027, 6, 30);
        rule.occurrences_left = Some(4);
        rule.series = Some("weekly-report-123".to_owned());
        task.recurrence = Some(rule);
        let text = serialize_task(&task);
        assert!(text.contains("weekdays: [1, 3]"), "{text}");
        assert!(text.contains("monthly_week: 1"), "{text}");
        assert!(text.contains("ends_on: \"2027-06-30\""), "{text}");
        assert!(text.contains("occurrences_left: 4"), "{text}");
        assert!(text.contains("series: \"weekly-report-123\""), "{text}");
        let parsed = parse_task(&text, &task.id).unwrap();
        assert_eq!(parsed.recurrence, task.recurrence);
    }

    #[test]
    fn legacy_checklist_items_default_assignee_and_due() {
        let parsed = parse_task(
            "---\nid: \"legacy-checklist\"\ntitle: \"Legacy checklist\"\nchecklists:\n  - id: \"c1\"\n    name: \"Steps\"\n    items:\n      - id: \"i1\"\n        text: \"Old item\"\n        done: true\n---\n",
            "fallback",
        )
        .unwrap();
        let item = &parsed.checklists[0].items[0];
        assert_eq!(item.assignee, None);
        assert_eq!(item.due_date, None);
        assert!(item.done);
        let text = serialize_task(&parsed);
        assert!(!text.contains("assignee:"));
        assert!(!text.contains("due_date: \"2026"));
    }

    #[test]
    fn round_trips_activity_feed() {
        let mut task = sample();
        task.activity
            .push(crate::model::ActivityEntry::new("status", "changed status"));
        let text = serialize_task(&task);
        assert!(text.contains("activity:\n"));
        assert!(text.contains("message: \"changed status\""));
        let parsed = parse_task(&text, &task.id).unwrap();
        assert_eq!(parsed.activity.len(), 1);
        assert_eq!(parsed.activity[0].kind, "status");
        assert_eq!(parsed.activity[0].message, "changed status");
    }

    #[test]
    fn round_trips_numeric_rank() {
        let mut task = sample();
        task.rank = Some(12.5);
        let text = serialize_task(&task);
        assert!(text.contains("rank: 12.5"));
        let parsed = parse_task(&text, &task.id).unwrap();
        assert_eq!(parsed.rank, Some(12.5));

        task.rank = Some(42.0);
        let text = serialize_task(&task);
        assert!(text.contains("rank: 42"));
        let parsed = parse_task(&text, &task.id).unwrap();
        assert_eq!(parsed.rank, Some(42.0));
    }

    #[test]
    fn round_trips_manual_order() {
        let mut task = sample();
        task.order = Some(42.0);
        let text = serialize_task(&task);
        assert!(text.contains("order: 42"));
        let parsed = parse_task(&text, &task.id).unwrap();
        assert_eq!(parsed.order, Some(42.0));
    }

    #[test]
    fn round_trips_custom_fields() {
        let mut task = sample();
        task.fields
            .insert("estimate".to_owned(), FieldValue::Number(3.0));
        task.fields
            .insert("client".to_owned(), FieldValue::Text("Acme".to_owned()));
        task.fields
            .insert("reviewed".to_owned(), FieldValue::Bool(true));
        task.fields.insert(
            "labels".to_owned(),
            FieldValue::List(vec!["Alpha".to_owned(), "Beta".to_owned()]),
        );

        let text = serialize_task(&task);
        assert!(text.contains("fields:\n"));
        assert!(text.contains("estimate: 3\n"));

        let parsed = parse_task(&text, &task.id).unwrap();
        assert_eq!(parsed.fields, task.fields);
    }

    #[test]
    fn round_trips_comments() {
        let mut task = sample();
        let mut comment = crate::model::Comment::new("First pass looks good.");
        comment.reactions.push(crate::model::Reaction {
            emoji: "👍".to_owned(),
            author: "You".to_owned(),
        });
        comment.assigned_to = Some("You".to_owned());
        comment.resolved = true;
        let parent = comment.id.clone();
        task.comments.push(comment);
        task.comments
            .push(crate::model::Comment::reply(parent, "Done."));
        let text = serialize_task(&task);
        assert!(text.contains("comments:\n"));
        assert!(text.contains("body: \"First pass looks good.\""));

        let parsed = parse_task(&text, &task.id).unwrap();
        assert_eq!(parsed.comments.len(), 2);
        assert_eq!(parsed.comments[0].author, "You");
        assert_eq!(parsed.comments[0].body, "First pass looks good.");
        assert_eq!(parsed.comments[0].reactions.len(), 1);
        assert_eq!(parsed.comments[0].reactions[0].emoji, "👍");
        assert_eq!(parsed.comments[0].assigned_to.as_deref(), Some("You"));
        assert!(parsed.comments[0].resolved);
        assert_eq!(
            parsed.comments[1].parent.as_deref(),
            Some(parsed.comments[0].id.as_str())
        );
    }

    #[test]
    fn round_trips_attachments_and_cover() {
        let mut task = sample();
        task.attachments.push(crate::model::Attachment::new(
            "notes.txt",
            ".maham/assets/1-notes.txt",
            12,
        ));
        task.cover = Some(".maham/assets/1-notes.txt".to_owned());
        task.cover_position = Some(35.0);
        let text = serialize_task(&task);
        let parsed = parse_task(&text, &task.id).unwrap();
        assert_eq!(parsed.attachments, task.attachments);
        assert_eq!(parsed.cover, task.cover);
        assert_eq!(parsed.cover_position, task.cover_position);
    }

    #[test]
    fn round_trips_time_tracking() {
        let mut task = sample();
        task.time_estimate = Some(7200);
        let start = Utc::now() - chrono::Duration::hours(1);
        let mut entry = crate::model::TimeEntry::manual(start, 1800);
        entry.description = "Design pass".to_owned();
        entry.billable = true;
        entry.tags = vec!["client".to_owned()];
        task.time_entries.push(entry);
        task.time_entries
            .push(crate::model::TimeEntry::running(Utc::now()));

        let text = serialize_task(&task);
        assert!(text.contains("time_estimate: 7200\n"));
        assert!(text.contains("time_entries:\n"));

        let parsed = parse_task(&text, &task.id).unwrap();
        assert_eq!(parsed.time_estimate, Some(7200));
        assert_eq!(parsed.time_entries.len(), 2);
        assert_eq!(parsed.time_entries[0].duration, 1800);
        assert_eq!(parsed.time_entries[0].description, "Design pass");
        assert!(parsed.time_entries[0].billable);
        assert_eq!(parsed.time_entries[0].tags, vec!["client".to_owned()]);
        assert!(parsed.time_entries[1].is_running());
    }

    #[test]
    fn round_trip_is_stable() {
        let once = serialize_task(&sample());
        let twice = serialize_task(&parse_task(&once, "fallback").unwrap());
        assert_eq!(once, twice);
    }

    #[test]
    fn parses_crlf_and_aliases() {
        let source = "---\r\nid: \"external\"\r\ntitle: \"Hand edited\"\r\nstatus: in-progress\r\npriority: urgent\r\ntags: [work, \"#mvp\"]\r\ndue_date: 2026-12-01\r\ncreated_at: 2026-11-27T16:00:00Z\r\n---\r\nHello\r\n";
        let task = parse_task(source, "file-stem").unwrap();
        assert_eq!(task.id, "external");
        assert_eq!(task.status, "in_progress");
        assert_eq!(task.priority, Priority::Urgent);
        assert_eq!(task.tags, vec!["work", "mvp"]);
        assert_eq!(task.body, "Hello");
        assert_eq!(
            task.due_date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap())
        );
    }

    #[test]
    fn tolerates_missing_fields_and_frontmatter() {
        let task = parse_task("Just some notes", "2026-01-02-groceries").unwrap();
        assert_eq!(task.id, "2026-01-02-groceries");
        assert_eq!(task.title, "Groceries");
        assert_eq!(task.body, "Just some notes");
        assert_eq!(task.status, "todo");
        assert_eq!(task.priority, Priority::None);
    }

    #[test]
    fn unknown_dates_become_none() {
        let source = "---\ntitle: \"x\"\ndue_date: \"not-a-date\"\n---\n";
        let task = parse_task(source, "x").unwrap();
        assert_eq!(task.due_date, None);
    }

    #[test]
    fn invalid_yaml_is_reported() {
        let source = "---\ntitle: [unclosed\n---\n";
        assert!(parse_task(source, "x").is_err());
    }

    #[test]
    fn titles_with_quotes_round_trip() {
        let mut task = sample();
        task.title = "Say \"hello\" \\ now".to_owned();
        let parsed = parse_task(&serialize_task(&task), &task.id).unwrap();
        assert_eq!(parsed.title, task.title);
    }
}
