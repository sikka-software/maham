//! Local version history for Docs pages.
//!
//! Every successful content change moves the previous saved page into
//! `tasks/.maham-docs/.history/<doc-id>/` as a complete Markdown file, so a
//! restore is lossless. History failures are reported to the caller and never
//! block saving the live page. The folder is hidden and lives below
//! `.maham-docs`, so neither the task scanner nor the Docs listing sees it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, NaiveDateTime, TimeZone, Utc};

use crate::markdown::{parse_doc, serialize_doc};
use crate::model::Doc;

/// Number of snapshots kept per page. Older files are removed afterwards.
pub const MAX_DOC_VERSIONS: usize = 20;
/// Hidden folder under `tasks/.maham-docs/`.
const HISTORY_DIR: &str = ".history";
/// Fixed-width UTC stamp used as the version id prefix.
const STAMP_FORMAT: &str = "%Y%m%dT%H%M%S%9fZ";

/// Metadata for one saved Docs page version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotInfo {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub title: String,
    pub size_bytes: u64,
    pub word_count: usize,
}

/// Reads every saved version for a page, newest first.
pub fn list_versions(docs_dir: &Path, doc_id: &str) -> Vec<SnapshotInfo> {
    let Some(dir) = history_dir(docs_dir, doc_id) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut versions = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("md")
            || !path.is_file()
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(doc) = parse_doc(&source, doc_id) else {
            continue;
        };
        let created_at = version_timestamp(stem)
            .or_else(|| modified_at(&path))
            .unwrap_or_else(Utc::now);
        let size_bytes = fs::metadata(&path)
            .map(|metadata| metadata.len())
            .unwrap_or(source.len() as u64);
        versions.push(SnapshotInfo {
            id: stem.to_owned(),
            created_at,
            title: doc.title,
            size_bytes,
            word_count: doc.body.split_whitespace().count(),
        });
    }
    versions.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    versions
}

/// Reads one saved version as a Doc. The page identity comes from the file's
/// frontmatter; the caller only restores the title and body.
pub fn read_version(docs_dir: &Path, doc_id: &str, version_id: &str) -> Result<Doc, String> {
    let Some(dir) = history_dir(docs_dir, doc_id) else {
        return Err("That Doc version is not available".to_owned());
    };
    if !is_safe_id(version_id) {
        return Err("That Doc version is not available".to_owned());
    }
    let path = dir.join(format!("{version_id}.md"));
    let source = fs::read_to_string(&path)
        .map_err(|err| format!("Could not read that Doc version: {err}"))?;
    parse_doc(&source, doc_id).map_err(|err| format!("Could not read that Doc version: {err}"))
}

/// Writes a snapshot of `doc` and prunes the oldest versions.
pub fn snapshot(docs_dir: &Path, doc: &Doc) -> Result<SnapshotInfo, String> {
    let Some(dir) = history_dir(docs_dir, doc.id.as_str()) else {
        return Err("The Doc id cannot be used for history".to_owned());
    };
    fs::create_dir_all(&dir)
        .map_err(|err| format!("Could not create the Doc history folder: {err}"))?;

    let existing = version_stems(&dir);
    let latest = existing
        .iter()
        .filter_map(|stem| version_timestamp(stem))
        .max();
    // Keep versions strictly ordered even when the system clock stalls, moves
    // backwards, or two saves share the same instant.
    let mut at = latest
        .map(|latest| latest + Duration::microseconds(1))
        .map_or(doc.updated_at, |next| doc.updated_at.max(next));
    let contents = serialize_doc(doc);
    let hash = short_hash(&contents);
    let mut version_id = String::new();
    for _ in 0..10_000 {
        let stamp = at.format(STAMP_FORMAT).to_string();
        if !existing.iter().any(|stem| stem.starts_with(&stamp)) {
            version_id = format!("{stamp}-{hash}");
            break;
        }
        at += Duration::microseconds(1);
    }
    if version_id.is_empty() {
        return Err("Could not allocate a name for the Doc version".to_owned());
    }

    let path = dir.join(format!("{version_id}.md"));
    write_atomic(&path, &contents)
        .map_err(|err| format!("Could not write that Doc version: {err}"))?;
    prune(&dir);
    Ok(SnapshotInfo {
        id: version_id,
        created_at: at,
        title: doc.title.clone(),
        size_bytes: contents.len() as u64,
        word_count: doc.body.split_whitespace().count(),
    })
}

/// Deletes every saved version for a page.
pub fn clear(docs_dir: &Path, doc_id: &str) -> Result<(), String> {
    let Some(dir) = history_dir(docs_dir, doc_id) else {
        return Err("The Doc id cannot be used for history".to_owned());
    };
    match fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("Could not clear the Doc history: {err}")),
    }
}

/// Writes through a hidden temporary file so a crash never leaves a partial
/// page or snapshot behind.
pub(crate) fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "The file has no parent folder")
    })?;
    fs::create_dir_all(parent)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("doc");
    let temp = parent.join(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&temp, contents)?;
    match fs::rename(&temp, path) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&temp);
            Err(err)
        }
    }
}

fn history_dir(docs_dir: &Path, doc_id: &str) -> Option<PathBuf> {
    is_safe_id(doc_id).then(|| docs_dir.join(HISTORY_DIR).join(doc_id))
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '_')
}

fn version_stems(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file()
                || path.extension().and_then(|extension| extension.to_str()) != Some("md")
            {
                return None;
            }
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_owned)
        })
        .collect()
}

fn prune(dir: &Path) {
    let mut versions: Vec<(DateTime<Utc>, String)> = version_stems(dir)
        .into_iter()
        .filter_map(|stem| {
            let at = version_timestamp(&stem)?;
            Some((at, stem))
        })
        .collect();
    if versions.len() <= MAX_DOC_VERSIONS {
        return;
    }
    versions.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, stem) in versions.into_iter().skip(MAX_DOC_VERSIONS) {
        let _ = fs::remove_file(dir.join(format!("{stem}.md")));
    }
}

fn version_timestamp(stem: &str) -> Option<DateTime<Utc>> {
    let (stamp, _) = stem.split_once('-')?;
    let at = NaiveDateTime::parse_from_str(stamp, STAMP_FORMAT).ok()?;
    Some(Utc.from_utc_datetime(&at))
}

fn modified_at(path: &Path) -> Option<DateTime<Utc>> {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .map(DateTime::<Utc>::from)
}

/// FNV-1a over the snapshot, folded to eight hexadecimal characters.
fn short_hash(contents: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in contents.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:08x}", (hash ^ (hash >> 32)) as u32)
}
