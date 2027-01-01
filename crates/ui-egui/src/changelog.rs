//! Release notes embedded in the app for the What's new window.
//!
//! The list is checked in with the source so the window works offline and in
//! the browser build. Newest releases come first; [`CURRENT_VERSION`] must have
//! an entry so the automatic window can describe the build the user is running.

/// Version compiled from the workspace package metadata.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// One shipped release, newest first in [`RELEASES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Release {
    /// Version without a leading `v`.
    pub version: &'static str,
    /// Release date shown under the version.
    pub date: &'static str,
    /// Short, user-facing highlights.
    pub items: &'static [&'static str],
}

/// Releases shown by the What's new window.
pub const RELEASES: &[Release] = &[
    Release {
        version: "0.9.1",
        date: "December 21, 2026",
        items: &[
            "Fixed overall lag in large workspaces: sidebar badges and Inbox counts are cached per revision instead of rebuilding the full notification feed every frame",
            "Home caches assigned work, the task inspector only reloads when data changes, and the Inbox feed renders only visible rows",
            "Removed repeated per-frame scans of tasks, comments, and activity across navigation, sidebar, and list views",
        ],
    },
    Release {
        version: "0.9.0",
        date: "December 20, 2026",
        items: &[
            "New numeric Rank field for every task: higher numbers mean higher importance or earlier action order",
            "Set Rank in the task panel or table, and read or update it from the CLI and MCP tools",
            "Rank is stored as rank: in task frontmatter, included in CLI/MCP JSON, and supports sorting by rank",
        ],
    },
    Release {
        version: "0.8.0",
        date: "December 20, 2026",
        items: &[
            "Grouping by Status now works in List and Table views, and saved views linked to another List no longer stick when you switch Lists",
            "Task IDs are visible by default in a new ID column right after Name",
            "Large workspaces stay smooth: cached rollups and lookups, viewport-only list/table rendering, and scrollable Home cards that only paint visible rows",
            "The current Maham version is shown in the title bar and About",
        ],
    },
    Release {
        version: "0.7.0",
        date: "December 17, 2026",
        items: &[
            "Goals track linked Lists and tasks with live progress, search, filters, and richer goal cards",
            "New task dialog matches ClickUp with tabs, property pills, custom fields, attachments, and a split Create button",
            "List, Folder, and Space settings open in place without leaving the current workspace page",
            "Always-visible Favorites bar keeps starred Lists, Docs, and tasks in a stable order for one-click access",
            "Customize navigation lets you hide and restore buttons in the sidebar and navigation rail",
            "Empty List states center the New task action, and the browser build can check for and install updates",
        ],
    },
    Release {
        version: "0.6.0",
        date: "December 10, 2026",
        items: &[
            "ClickUp-parity views: Gantt, Timeline, Workload, Map, Mind Map, Gallery, and Team",
            "Docs hub with Pages, Notepads, Sheets, synced blocks, and embedded live views",
            "Whiteboards with pen, frames, images, layers, and a minimap",
            "Forms, local Chat channels, and Sprints over your Lists",
            "Importers for Excel, Todoist, Trello, Asana, HTML, and Word documents",
            "Inbox Mentions and Reminders tabs, personal reminders, and focus mode",
            "Desktop polish: system tray, launch at login, Ctrl+Shift+M quick-add, deep links",
            "Stronger data safety: atomic writes with backup recovery, workspace locking, schema migration",
        ],
    },
    Release {
        version: "0.5.0",
        date: "December 6, 2026",
        items: &[
            "Keyboard shortcuts you can rebind, with conflict checks",
            "Notification settings, quiet hours, and an in-app inbox",
            "Workspace backups and CSV or JSON export",
            "A trash browser with restore and permanent delete",
            "Task types, tags, and workspace profiles",
            "In-app help, What's new notes, and local bug reports",
        ],
    },
    Release {
        version: "0.4.0",
        date: "December 4, 2026",
        items: &[
            "Goals with targets, folders, updates, and task-derived progress",
            "A Markdown Docs hub with a formatting toolbar and preview",
            "Dashboard cards you can configure, filter, and drill into",
            "Calendar week and day views with drag rescheduling",
            "Comment replies, assigned comment pages, and task activity tabs",
            "Richer board cards and per-column task creation",
        ],
    },
    Release {
        version: "0.3.0",
        date: "December 3, 2026",
        items: &[
            "List view parity with grouped rows and inline subtasks",
            "More table layout and grouping preferences",
            "File attachments, subtask display, and time tracking",
            "A GitHub-backed web build for the same Markdown workspace",
        ],
    },
];

/// The newest `limit` releases, newest first.
pub fn recent_releases(limit: usize) -> &'static [Release] {
    let end = RELEASES.len().min(limit);
    &RELEASES[..end]
}

/// Reads `major.minor.patch`, tolerating a leading `v`, a missing patch, and a
/// pre-release or build suffix. Returns `None` when there is no leading number.
fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
    let raw = raw.trim().trim_start_matches(['v', 'V']);
    let core = raw.split(['-', '+']).next().unwrap_or_default();
    let mut parts = core.split('.');
    let major = parts.next()?.trim().parse().ok()?;
    let read = |part: Option<&str>| -> u64 {
        part.and_then(|value| value.trim().parse().ok())
            .unwrap_or(0)
    };
    let minor = read(parts.next());
    let patch = read(parts.next());
    Some((major, minor, patch))
}

/// Whether `current` is newer than `seen`.
///
/// A missing or unreadable stored version counts as older, so a fresh install
/// still sees the current release notes. A version equal to or older than the
/// stored one is not newer.
pub fn version_is_newer(current: &str, seen: &str) -> bool {
    let Some(current) = parse_version(current) else {
        return false;
    };
    match parse_version(seen) {
        Some(seen) => current > seen,
        None => true,
    }
}

/// Whether the automatic What's new window should appear for this build.
pub fn should_show_whats_new(seen_version: &str) -> bool {
    version_is_newer(CURRENT_VERSION, seen_version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically_not_lexicographically() {
        assert!(version_is_newer("0.5.1", "0.5.0"));
        assert!(version_is_newer("0.10.0", "0.9.9"));
        assert!(version_is_newer("1.0", "0.9.9"));
        assert!(version_is_newer("v0.6.0", "0.5.9"));
        assert!(!version_is_newer("0.5.0", "0.5.0"));
        assert!(!version_is_newer("0.5.0", "0.5.1"));
        assert!(!version_is_newer("0.5.0", "1.0.0"));
    }

    #[test]
    fn an_empty_or_unreadable_seen_version_counts_as_never_seen() {
        assert!(version_is_newer("0.5.0", ""));
        assert!(version_is_newer("0.5.0", "not a version"));
    }

    #[test]
    fn releases_are_newest_first_and_include_the_current_version() {
        assert_eq!(
            RELEASES.first().map(|release| release.version),
            Some(CURRENT_VERSION)
        );
        for pair in RELEASES.windows(2) {
            assert!(
                version_is_newer(pair[0].version, pair[1].version),
                "{} should be newer than {}",
                pair[0].version,
                pair[1].version
            );
        }
        for release in RELEASES {
            assert!(!release.items.is_empty());
            assert!(!release.date.is_empty());
        }
        assert_eq!(recent_releases(2), &RELEASES[..2]);
        assert_eq!(recent_releases(999), RELEASES);
    }

    #[test]
    fn what_s_new_is_dismissed_once_the_current_version_is_seen() {
        assert!(!should_show_whats_new(CURRENT_VERSION));
        assert!(should_show_whats_new(""));
        assert!(should_show_whats_new("0.0.1"));
    }
}
