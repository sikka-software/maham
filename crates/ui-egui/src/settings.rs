//! Persisted presentation preferences and the settings page.
//!
//! Preferences are pure presentation state: they change how the UI looks and
//! behaves but never touch task files. The host shell stores them through
//! [`crate::Platform`], so this module stays free of file I/O.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike, Utc};
use egui::{
    os::OperatingSystem, vec2, Align, Align2, CentralPanel, Checkbox, Color32, ComboBox,
    CornerRadius, Event, Frame, Grid, Key, Label, Layout, Margin, Modal, Modifiers, Rect, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui,
};
use maham_engine::{
    slugify, AttachmentUsage, AuditEntry, AuditFilter, AuditStatus, BackupInfo, Engine,
    ExportFormat, FieldDef, ImportFormat, ListMeta, Person, StoreKind, TaskTypeDef, Theme,
    MAX_AUDIT_ENTRIES,
};
use serde::{Deserialize, Serialize};

use crate::changelog::{self, CURRENT_VERSION};
use crate::fonts;
use crate::formats::{self, Currency, DateFormat, Formats, TimeFormat, TimeZone};
use crate::shortcuts::{self, Binding, ShortcutAction};
use crate::theme::{
    AccentScheme, Tokens, CONTROL_HEIGHT, RADIUS_LG, RADIUS_SM, RADIUS_XL, SPACE_1, SPACE_2,
    SPACE_3, SPACE_4, SPACE_5,
};
use crate::widgets::{self, ButtonStyle, Icon};

const CONTENT_WIDTH: f32 = 760.0;
const SETTINGS_NAV_WIDTH: f32 = 214.0;

/// Documentation and release pages opened from Settings.
pub const USER_GUIDE_URL: &str = "https://github.com/sikka-software/maham#readme";
pub const RELEASE_NOTES_URL: &str = "https://github.com/sikka-software/maham/releases";

const SCALES: [(f32, &str); 6] = [
    (0.9, "90%"),
    (1.0, "100%"),
    (1.1, "110%"),
    (1.25, "125%"),
    (1.5, "150%"),
    (2.0, "200%"),
];

/// Avatar colours shared by the workspace and personal profiles.
const PROFILE_COLORS: [&str; 12] = [
    "#7B68EE", "#4A9EFF", "#2ECC71", "#F5B700", "#FF7A45", "#E5484D", "#B36BFF", "#00C2A8",
    "#FF66C4", "#7C828D", "#26A4FF", "#A8D600",
];

/// Longest stored workspace slug; keeps the local identifier readable.
const MAX_WORKSPACE_SLUG_LEN: usize = 48;

/// How many queries the search overlay remembers.
const MAX_RECENT_SEARCHES: usize = 8;

/// How many Lists the recent strip remembers.
const MAX_RECENT_LISTS: usize = 8;

/// How many named searches the user can keep.
const MAX_SAVED_SEARCHES: usize = 20;

/// Default start of the optional local quiet window.
const DEFAULT_QUIET_START: &str = "22:00";

/// Default end of the optional local quiet window.
const DEFAULT_QUIET_END: &str = "07:00";

/// A saved link shown on the Dashboard.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DashboardBookmark {
    /// Label shown above the link.
    pub title: String,
    /// Absolute http or https URL.
    pub url: String,
}

/// Which day a calendar week begins on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WeekStart {
    #[default]
    Sunday,
    Monday,
}

impl WeekStart {
    pub const ALL: [Self; 2] = [Self::Sunday, Self::Monday];

    /// Reads the stored preference. Anything but `"monday"` starts on Sunday.
    pub fn from_preference(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("monday") {
            Self::Monday
        } else {
            Self::Sunday
        }
    }

    /// The stable value stored in [`Preferences::week_start`].
    pub fn preference(self) -> &'static str {
        match self {
            Self::Sunday => "sunday",
            Self::Monday => "monday",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sunday => "Sunday",
            Self::Monday => "Monday",
        }
    }

    /// First day of the week that contains `date`.
    pub fn start_of_week(self, date: NaiveDate) -> NaiveDate {
        let leading = match self {
            Self::Sunday => date.weekday().num_days_from_sunday(),
            Self::Monday => date.weekday().num_days_from_monday(),
        };
        date - chrono::Duration::days(leading as i64)
    }

    /// Last day (inclusive) of the week that contains `date`.
    pub fn end_of_week(self, date: NaiveDate) -> NaiveDate {
        self.start_of_week(date) + chrono::Duration::days(6)
    }
}

/// A named query pinned in the global search overlay.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSearch {
    /// Stable key used to delete the entry.
    pub id: String,
    /// Label shown in the empty search overlay.
    pub name: String,
    /// Query applied when the entry is chosen.
    pub query: String,
}

/// What a custom command palette entry does when chosen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomCommandKind {
    /// Opens `value` in the system browser.
    #[default]
    OpenLink,
    /// Copies `value` to the clipboard.
    CopyText,
}

impl CustomCommandKind {
    pub const ALL: [Self; 2] = [Self::OpenLink, Self::CopyText];

    pub fn label(self) -> &'static str {
        match self {
            Self::OpenLink => "Open link",
            Self::CopyText => "Copy text",
        }
    }
}

/// One user-defined command shown in the command palette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomCommand {
    /// Stable key used to delete the entry.
    pub id: String,
    pub name: String,
    pub action: CustomCommandKind,
    pub value: String,
}

/// One recently opened task, Doc, view, or Dashboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentItem {
    pub kind: String,
    pub id: String,
    pub title: String,
}

/// One Dashboard card instance: a card kind plus its own filter, height,
/// and span. Several instances of the same kind may appear on one
/// dashboard with different filters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DashboardCardConfig {
    /// Stable instance id; migration assigns one when missing.
    #[serde(default)]
    pub id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Priority key (`urgent`, `high`, `normal`, `low`, `none`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    /// Encoded list scope: `inbox`, `space:<name>`, `list:<key>`, or
    /// `folder:<space>/<folder>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
    /// Minimum card height in points, set by dragging the card grip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    /// Span both grid columns instead of pairing with a neighbour.
    #[serde(default, skip_serializing_if = "is_dashboard_false")]
    pub wide: bool,
    /// Saved view id for `view_embed` cards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_id: Option<String>,
}

fn is_dashboard_false(value: &bool) -> bool {
    !*value
}

impl DashboardCardConfig {
    pub fn new(kind: &str) -> Self {
        Self {
            id: format!("{}-{}", kind, chrono::Utc::now().timestamp_millis()),
            kind: kind.to_owned(),
            status: None,
            priority: None,
            assignee: None,
            list: None,
            height: None,
            wide: false,
            view_id: None,
        }
    }

    pub fn has_filter(&self) -> bool {
        self.status.is_some()
            || self.priority.is_some()
            || self.assignee.is_some()
            || self.list.is_some()
    }
}

/// Legacy preferences stored plain kind strings; accept both shapes.
fn deserialize_dashboard_cards<'de, D>(
    deserializer: D,
) -> Result<Vec<DashboardCardConfig>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Legacy(String),
        Current(DashboardCardConfig),
    }
    let stored = Vec::<Stored>::deserialize(deserializer)?;
    Ok(stored
        .into_iter()
        .map(|entry| match entry {
            Stored::Legacy(kind) => DashboardCardConfig::new(&kind),
            Stored::Current(config) => config,
        })
        .collect())
}

/// One delivered (or muted) notification, kept in the local log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationLogEntry {
    pub at_ms: i64,
    pub title: String,
    /// "In-app", "Desktop", or "Muted (focus)".
    pub channel: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_key: Option<String>,
}

/// One item pinned to the sidebar Tray. `kind` is `"task"` or `"doc"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayEntry {
    pub kind: String,
    pub id: String,
}

/// One item inside a custom sidebar section. `kind` is `"task"`, `"doc"`, or
/// `"list"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidebarSectionItem {
    pub kind: String,
    pub id: String,
    #[serde(default)]
    pub title: String,
}

/// A user-created sidebar section. Items can be dragged in from the sidebar,
/// task rows, and Doc tree; hidden sections keep their items for later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomSidebarSection {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub items: Vec<SidebarSectionItem>,
}

/// The top-bar quick actions in default left-to-right order.
pub fn default_quick_actions() -> Vec<String> {
    vec![
        "Create".to_owned(),
        "Inbox".to_owned(),
        "Calendar".to_owned(),
        "Record a Clip".to_owned(),
        "Talk to Text".to_owned(),
        "Reminders".to_owned(),
    ]
}

pub const QUICK_ACTION_IDS: [&str; 6] = [
    "Create",
    "Inbox",
    "Calendar",
    "Record a Clip",
    "Talk to Text",
    "Reminders",
];

const MAX_RECENT_WORKSPACES: usize = 8;

/// User-configurable presentation settings, stored by the host shell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: Theme,
    pub accent: AccentScheme,
    /// egui zoom factor, clamped to a safe range.
    pub scale: f32,
    /// Open the workspace in the board view.
    pub board_view: bool,
    /// Open the workspace in the calendar view.
    pub calendar_view: bool,
    /// Open the workspace in the workload view.
    #[serde(default)]
    pub workload_view: bool,
    /// Open the workspace in the gantt view.
    #[serde(default)]
    pub gantt_view: bool,
    /// Open the workspace in the timeline view.
    #[serde(default)]
    pub timeline_view: bool,
    /// Open the workspace in the activity view.
    #[serde(default)]
    pub activity_view: bool,
    /// Open the workspace in the gallery view.
    #[serde(default)]
    pub gallery_view: bool,
    /// Open the workspace in the mind map view.
    #[serde(default)]
    pub mind_map_view: bool,
    /// Open the workspace in the team view.
    #[serde(default)]
    pub team_view: bool,
    /// Open the workspace in the map view.
    #[serde(default)]
    pub map_view: bool,
    /// Id of the saved view tab the user last selected.
    pub active_view: String,
    /// Show completed tasks under their own heading.
    pub group_completed: bool,
    /// Current list grouping: status, assignee, priority, due, tags, field id, or none.
    pub group_by: String,
    /// Secondary grouping inside each primary group, or none.
    #[serde(default = "default_subgroup_by")]
    pub subgroup_by: String,
    /// Custom primary group order, by stable group key.
    #[serde(default)]
    pub group_order: Vec<String>,
    /// Reverse the order of groups in the list.
    pub group_descending: bool,
    /// Keep groups with no matching tasks visible.
    pub show_empty_groups: bool,
    /// List row density: compact, medium, or tall.
    pub row_height: String,
    /// Board card density: compact, medium, or large.
    #[serde(default = "default_board_card_size")]
    pub board_card_size: String,
    /// Board subgroups within each status column: none, assignee, priority,
    /// tag, or task_type.
    #[serde(default = "default_board_swimlane")]
    pub board_swimlane: String,
    /// Gallery card size: small, medium, or large.
    #[serde(default = "default_gallery_size")]
    pub gallery_size: String,
    /// Strengthen text, borders, and selection outlines in either theme.
    #[serde(default)]
    pub high_contrast: bool,
    /// Disable non-essential UI animation for motion sensitivity.
    #[serde(default)]
    pub reduce_motion: bool,
    /// Keep the app running in the system tray when the window is closed
    /// (desktop only; no-op where the shell has no tray).
    #[serde(default)]
    pub close_to_tray: bool,
    /// Local presence shown on the workspace avatar: online, away, or focus.
    #[serde(default = "default_presence")]
    pub presence: String,
    /// Show subtasks nested under their parent in the list.
    pub show_subtasks: bool,
    /// Pre-fill the new-task dialog with the list currently being viewed.
    pub new_tasks_in_current_list: bool,
    /// Show absolute due dates instead of Today, Tomorrow, and weekdays.
    #[serde(default)]
    pub absolute_dates: bool,
    /// Absolute date order: `"mdy"`, `"dmy"`, or `"iso"`.
    #[serde(default = "default_date_format")]
    pub date_format: String,
    /// Clock style: `"12h"` or `"24h"`.
    #[serde(default = "default_time_format")]
    pub time_format: String,
    /// Display zone: empty for the system zone, or a curated IANA-ish name.
    #[serde(default)]
    pub timezone: String,
    /// Currency used by currency fields, goals, and billable time.
    #[serde(default = "default_currency")]
    pub currency: String,
    /// Hourly rate applied to billable time entries. Zero hides the amount.
    #[serde(default = "default_billable_rate")]
    pub billable_rate: f64,
    /// First day of the week: `"sunday"` or `"monday"`.
    #[serde(default = "default_week_start")]
    pub week_start: String,
    /// Spaces the user has collapsed in the sidebar.
    pub collapsed_spaces: Vec<String>,
    /// Folders the user has collapsed in the sidebar.
    pub collapsed_folders: Vec<String>,
    /// Spaces hidden from the sidebar from the Spaces Home page.
    #[serde(default)]
    pub hidden_spaces: Vec<String>,
    /// Built-in sidebar rows and sections hidden by the Customize sidebar dialog.
    #[serde(default)]
    pub hidden_sidebar_items: Vec<String>,
    /// Show the hierarchy-only Spaces sidebar instead of the Home sidebar.
    pub spaces_sidebar: bool,
    /// Millisecond timestamp of the last time the Inbox was marked read.
    pub last_inbox_seen: i64,
    /// Activity entry ids the user marked read individually.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inbox_read_entries: Vec<String>,
    /// Activity entry ids cleared from the Inbox (hidden, not deleted).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inbox_cleared_entries: Vec<String>,
    /// Activity entry id → millisecond timestamp until which it is snoozed
    /// (hidden from the Inbox until then).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub inbox_snoozed_entries: std::collections::BTreeMap<String, i64>,
    /// Activity entry ids marked high priority in the Inbox. Entries not
    /// listed are normal priority; high priority entries sort first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inbox_high_priority_entries: Vec<String>,
    /// Root comment ids the user explicitly follows for thread updates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub followed_comment_threads: Vec<String>,
    /// Last-seen millisecond timestamps by followed comment thread root id.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub comment_thread_last_seen: std::collections::BTreeMap<String, i64>,
    /// Show task activity in the Inbox and count unread updates.
    #[serde(default = "default_true")]
    pub notify_inapp: bool,
    /// Inbox entries for assignments and unassignments.
    #[serde(default = "default_true")]
    pub notify_assignments: bool,
    /// Inbox entries for new comments.
    #[serde(default = "default_true")]
    pub notify_comments: bool,
    /// Inbox entries for status changes.
    #[serde(default = "default_true")]
    pub notify_status_changes: bool,
    /// Inbox entries for due dates and reminders.
    #[serde(default = "default_true")]
    pub notify_due_soon: bool,
    /// Hide comments that do not mention the current person.
    #[serde(default)]
    pub notify_only_mentions: bool,
    /// Deliver reminder alerts through the native desktop shell when the
    /// platform supports notifications.
    #[serde(default)]
    pub notify_desktop: bool,
    /// Focus mode until this millisecond timestamp (0 = off). While active,
    /// reminder toasts/native alerts are muted (but logged) and only
    /// mentions keep the Inbox badge.
    #[serde(default)]
    pub focus_until_ms: i64,
    /// Recent delivered/muted notification records, newest last (capped).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notification_log: Vec<NotificationLogEntry>,
    /// Pause unread emphasis during a daily local-time window.
    #[serde(default)]
    pub quiet_hours_enabled: bool,
    /// Local-time start of the quiet window, normalized to `HH:MM`.
    #[serde(default = "default_quiet_start")]
    pub quiet_start: String,
    /// Local-time end of the quiet window, normalized to `HH:MM`.
    #[serde(default = "default_quiet_end")]
    pub quiet_end: String,
    /// Enabled Home cards in display order.
    pub home_cards: Vec<String>,
    /// Custom Home card heights in points, keyed by card id.
    #[serde(default)]
    pub home_card_heights: BTreeMap<String, f32>,
    /// Enabled Dashboard card instances in display order.
    #[serde(
        default = "default_dashboard_cards",
        deserialize_with = "deserialize_dashboard_cards"
    )]
    pub dashboard_cards: Vec<DashboardCardConfig>,
    /// Per-status board WIP limits keyed by status id.
    #[serde(default)]
    pub wip_limits: BTreeMap<String, usize>,
    /// Free-form note shown on the Dashboard, saved with preferences.
    #[serde(default)]
    pub dashboard_note: String,
    /// Title and URL shown by the Dashboard bookmark card.
    #[serde(default)]
    pub dashboard_bookmark: DashboardBookmark,
    /// Queries opened from the global search overlay, newest first.
    #[serde(default)]
    pub recent_searches: Vec<String>,
    /// List identities opened recently, newest first.
    #[serde(default)]
    pub recent_lists: Vec<String>,
    /// Recently opened tasks, Docs, views, and Dashboards, newest first.
    #[serde(default)]
    pub recent_items: Vec<RecentItem>,
    /// Task keys in the local person's priority order.
    #[serde(default)]
    pub priority_tasks: Vec<String>,
    /// List identities pinned in the recent strip, newest first.
    #[serde(default)]
    pub pinned_recents: Vec<String>,
    /// Named queries pinned in the global search overlay, newest first.
    #[serde(default)]
    pub saved_searches: Vec<SavedSearch>,
    /// Recent command palette entries by label, newest first.
    #[serde(default)]
    pub recent_commands: Vec<String>,
    /// User-defined command palette entries that open links or copy text.
    #[serde(default)]
    pub custom_commands: Vec<CustomCommand>,
    /// Overrides the folder name shown in the switcher, title bar, and Settings.
    #[serde(default)]
    pub workspace_display_name: String,
    /// Optional description shown in the workspace profile.
    #[serde(default)]
    pub workspace_description: String,
    /// Local-only identifier: lowercase letters, numbers, and hyphens.
    #[serde(default)]
    pub workspace_slug: String,
    /// Workspace avatar colour as `#RRGGBB`; empty follows the accent.
    #[serde(default)]
    pub workspace_color: String,
    /// Keyboard shortcut overrides keyed by action id. An absent action uses
    /// its default; an empty value leaves the action unbound.
    #[serde(default)]
    pub shortcuts: BTreeMap<String, String>,
    /// Last version whose What's new window was acknowledged. Empty means the
    /// user has never dismissed one, so the current release notes are shown.
    #[serde(default)]
    pub whats_new_seen_version: String,
    /// Latest release tag whose update banner was dismissed. The banner
    /// returns when a newer release than this one is found.
    #[serde(default)]
    pub dismissed_update_version: String,
    /// Whether the local lock screen is enabled. A stored passcode is required.
    #[serde(default)]
    pub app_lock_enabled: bool,
    /// Lowercase hex SHA-256 hash of the passcode and salt. Never the passcode.
    #[serde(default)]
    pub app_lock_hash: String,
    /// Lowercase hex random salt used with `app_lock_hash`.
    #[serde(default)]
    pub app_lock_salt: String,
    /// Minutes without input before the lock screen appears. Zero is off.
    #[serde(default = "default_app_lock_idle_minutes")]
    pub app_lock_idle_minutes: u32,
    /// Show the lock screen when Maham starts.
    #[serde(default)]
    pub app_lock_on_startup: bool,
    /// Reopen the task inspector in its full-screen layout.
    #[serde(default)]
    pub task_panel_expanded: bool,
    /// Experimental: accept words like tomorrow or +3d in the Dates field.
    #[serde(default)]
    pub labs_natural_language_dates: bool,
    /// Experimental: open the task inspector at a wider default width.
    #[serde(default)]
    pub labs_wide_task_panel: bool,
    /// Experimental: tint weekend columns in the calendar week view.
    #[serde(default)]
    pub labs_highlight_weekends: bool,
    /// Unsent new-task draft kept across launches (crash recovery).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub new_task_draft_title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub new_task_draft_notes: String,
    /// Comment drafts saved for later from the composer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_comments: Vec<String>,
    /// Tasks and Docs pinned to the bottom-of-sidebar Tray.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tray_items: Vec<TrayEntry>,
    /// User-created sidebar sections shown after the built-in Favorites.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sidebar_sections: Vec<CustomSidebarSection>,
    /// Recently opened workspace roots, newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_workspaces: Vec<String>,
    /// Enabled top-bar quick actions, in left-to-right order.
    #[serde(default = "default_quick_actions")]
    pub quick_actions: Vec<String>,
}

fn default_dashboard_cards() -> Vec<DashboardCardConfig> {
    [
        "stats",
        "status_donut",
        "priority_bars",
        "assignee_stack",
        "status_timeline",
        "time_tracked",
        "goals",
    ]
    .into_iter()
    .map(DashboardCardConfig::new)
    .collect()
}

fn default_true() -> bool {
    true
}

fn default_quiet_start() -> String {
    DEFAULT_QUIET_START.to_owned()
}

fn default_quiet_end() -> String {
    DEFAULT_QUIET_END.to_owned()
}

fn default_subgroup_by() -> String {
    "none".to_owned()
}

fn default_board_card_size() -> String {
    "medium".to_owned()
}

fn default_board_swimlane() -> String {
    "none".to_owned()
}

fn default_presence() -> String {
    "online".to_owned()
}

fn default_gallery_size() -> String {
    "medium".to_owned()
}

fn default_week_start() -> String {
    WeekStart::Sunday.preference().to_owned()
}

fn default_date_format() -> String {
    DateFormat::Mdy.preference().to_owned()
}

fn default_time_format() -> String {
    TimeFormat::H12.preference().to_owned()
}

fn default_currency() -> String {
    Currency::Usd.preference().to_owned()
}

fn default_billable_rate() -> f64 {
    75.0
}

fn default_app_lock_idle_minutes() -> u32 {
    15
}

/// Trims text into a workspace slug of lowercase letters, numbers, and
/// single hyphens. Empty input stays empty, meaning "no identifier".
fn normalize_workspace_slug(raw: &str) -> String {
    let mut slug = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    slug.truncate(MAX_WORKSPACE_SLUG_LEN);
    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// Whether a non-empty slug is already in its canonical form.
fn is_valid_workspace_slug(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= MAX_WORKSPACE_SLUG_LEN
        && !raw.starts_with('-')
        && !raw.ends_with('-')
        && !raw.contains("--")
        && raw
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

/// A workspace path without Windows' verbatim prefix, which is an internal
/// detail and makes diagnostics harder to read.
pub(crate) fn display_local_path(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(stripped) => stripped.to_owned(),
        None => text,
    }
}

/// Canonical `#RRGGBB` form of a profile colour, or `None` for invalid input.
fn normalize_hex_color(raw: &str) -> Option<String> {
    let color = crate::theme::parse_color(raw)?;
    Some(format!(
        "#{:02X}{:02X}{:02X}",
        color.r(),
        color.g(),
        color.b()
    ))
}

/// Reads `H`, `HH`, `H:MM`, `HH:MM`, `HMM`, or `HHMM` as a wall-clock time.
///
/// Values outside a day are rejected, so a stored `24:00` never becomes
/// midnight by accident.
fn parse_clock_time(raw: &str) -> Option<(u32, u32)> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let (hour, minute) = match raw.split_once(':') {
        Some((hour, minute)) => (parse_clock_piece(hour)?, parse_clock_piece(minute)?),
        None => {
            if !raw.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            match raw.len() {
                1 | 2 => (parse_clock_piece(raw)?, 0),
                3 | 4 => {
                    let split = raw.len() - 2;
                    let (hour, minute) = raw.split_at(split);
                    (parse_clock_piece(hour)?, parse_clock_piece(minute)?)
                }
                _ => return None,
            }
        }
    };
    if hour > 23 || minute > 59 {
        return None;
    }
    Some((hour, minute))
}

fn parse_clock_piece(raw: &str) -> Option<u32> {
    let raw = raw.trim();
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

/// Canonical `HH:MM` form of a stored quiet-hours time, or `None` when invalid.
fn normalize_clock_time(raw: &str) -> Option<String> {
    parse_clock_time(raw).map(|(hour, minute)| format!("{hour:02}:{minute:02}"))
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            accent: AccentScheme::Violet,
            scale: 1.0,
            board_view: false,
            calendar_view: false,
            workload_view: false,
            gantt_view: false,
            timeline_view: false,
            activity_view: false,
            gallery_view: false,
            mind_map_view: false,
            team_view: false,
            map_view: false,
            active_view: String::new(),
            group_completed: true,
            group_by: "status".to_owned(),
            subgroup_by: default_subgroup_by(),
            group_order: Vec::new(),
            group_descending: false,
            show_empty_groups: false,
            row_height: "medium".to_owned(),
            board_card_size: default_board_card_size(),
            board_swimlane: default_board_swimlane(),
            gallery_size: default_gallery_size(),
            high_contrast: false,
            reduce_motion: false,
            close_to_tray: false,
            presence: default_presence(),
            show_subtasks: true,
            new_tasks_in_current_list: true,
            absolute_dates: false,
            date_format: default_date_format(),
            time_format: default_time_format(),
            timezone: String::new(),
            currency: default_currency(),
            billable_rate: default_billable_rate(),
            week_start: default_week_start(),
            collapsed_spaces: Vec::new(),
            collapsed_folders: Vec::new(),
            hidden_spaces: Vec::new(),
            hidden_sidebar_items: Vec::new(),
            spaces_sidebar: false,
            last_inbox_seen: 0,
            inbox_read_entries: Vec::new(),
            inbox_cleared_entries: Vec::new(),
            inbox_snoozed_entries: std::collections::BTreeMap::new(),
            inbox_high_priority_entries: Vec::new(),
            followed_comment_threads: Vec::new(),
            comment_thread_last_seen: std::collections::BTreeMap::new(),
            notify_inapp: true,
            notify_assignments: true,
            notify_comments: true,
            notify_status_changes: true,
            notify_due_soon: true,
            notify_only_mentions: false,
            notify_desktop: false,
            focus_until_ms: 0,
            notification_log: Vec::new(),
            quiet_hours_enabled: false,
            quiet_start: default_quiet_start(),
            quiet_end: default_quiet_end(),
            home_cards: vec![
                "recents".to_owned(),
                "agenda".to_owned(),
                "my_work".to_owned(),
                "assigned".to_owned(),
            ],
            home_card_heights: BTreeMap::new(),
            dashboard_cards: default_dashboard_cards(),
            wip_limits: BTreeMap::new(),
            dashboard_note: String::new(),
            dashboard_bookmark: DashboardBookmark::default(),
            recent_searches: Vec::new(),
            recent_lists: Vec::new(),
            recent_items: Vec::new(),
            priority_tasks: Vec::new(),
            pinned_recents: Vec::new(),
            saved_searches: Vec::new(),
            recent_commands: Vec::new(),
            custom_commands: Vec::new(),
            workspace_display_name: String::new(),
            workspace_description: String::new(),
            workspace_slug: String::new(),
            workspace_color: String::new(),
            shortcuts: BTreeMap::new(),
            whats_new_seen_version: String::new(),
            dismissed_update_version: String::new(),
            app_lock_enabled: false,
            app_lock_hash: String::new(),
            app_lock_salt: String::new(),
            app_lock_idle_minutes: default_app_lock_idle_minutes(),
            app_lock_on_startup: false,
            task_panel_expanded: false,
            labs_natural_language_dates: false,
            labs_wide_task_panel: false,
            labs_highlight_weekends: false,
            new_task_draft_title: String::new(),
            new_task_draft_notes: String::new(),
            saved_comments: Vec::new(),
            tray_items: Vec::new(),
            sidebar_sections: Vec::new(),
            recent_workspaces: Vec::new(),
            quick_actions: default_quick_actions(),
        }
    }
}

impl Preferences {
    pub fn from_json(raw: &str) -> Option<Self> {
        serde_json::from_str::<Self>(raw).ok().map(Self::sanitized)
    }

    pub fn to_json(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// The first day of the week chosen in Settings.
    pub fn week_start_day(&self) -> WeekStart {
        WeekStart::from_preference(&self.week_start)
    }

    /// The shared date, time, zone, and currency formatters for this profile.
    pub fn formats(&self) -> Formats {
        Formats {
            date_format: DateFormat::from_preference(&self.date_format),
            time_format: TimeFormat::from_preference(&self.time_format),
            time_zone: TimeZone::from_preference(&self.timezone),
            currency: Currency::from_preference(&self.currency),
            absolute_dates: self.absolute_dates,
        }
    }

    /// Whether a wall-clock time falls inside the optional quiet window.
    ///
    /// Windows that start later than they end wrap across midnight. Equal
    /// start and end times describe an empty window, not a full day.
    pub fn quiet_hours_active_at(&self, hour: u32, minute: u32) -> bool {
        if !self.quiet_hours_enabled || hour > 23 || minute > 59 {
            return false;
        }
        let (Some((start_hour, start_minute)), Some((end_hour, end_minute))) = (
            parse_clock_time(&self.quiet_start),
            parse_clock_time(&self.quiet_end),
        ) else {
            return false;
        };
        let start = start_hour * 60 + start_minute;
        let end = end_hour * 60 + end_minute;
        if start == end {
            return false;
        }
        let now = hour * 60 + minute;
        if start < end {
            now >= start && now < end
        } else {
            now >= start || now < end
        }
    }

    /// Whether the local clock is currently inside the quiet window.
    pub fn quiet_hours_active_now(&self) -> bool {
        let now = Local::now();
        self.quiet_hours_active_at(now.hour(), now.minute())
    }

    /// Whether focus mode is active at `now_ms` (epoch milliseconds).
    pub fn focus_active_at(&self, now_ms: i64) -> bool {
        self.focus_until_ms > now_ms
    }

    pub fn focus_active_now(&self) -> bool {
        self.focus_active_at(chrono::Utc::now().timestamp_millis())
    }

    /// Records a delivered/muted notification, keeping the newest 200.
    pub fn record_notification(&mut self, entry: NotificationLogEntry) {
        self.notification_log.push(entry);
        if self.notification_log.len() > 200 {
            let excess = self.notification_log.len() - 200;
            self.notification_log.drain(..excess);
        }
    }

    /// Whether one Inbox activity kind should be visible.
    ///
    /// Event toggles only cover the categories they name; every other activity
    /// type stays in the Updates tab. Mentions refine comments only.
    pub fn inbox_event_visible(&self, kind: &str, mentions_me: bool) -> bool {
        if !self.notify_inapp {
            return false;
        }
        match kind {
            "assignees" => self.notify_assignments,
            "comment" => self.notify_comments && (!self.notify_only_mentions || mentions_me),
            "status" => self.notify_status_changes,
            "due" | "reminder" => self.notify_due_soon,
            _ => true,
        }
    }

    /// The workspace name shown in chrome: the saved display name when set,
    /// otherwise the label derived from the opened folder.
    pub fn workspace_name(&self, folder_label: &str) -> String {
        let display_name = self.workspace_display_name.trim();
        if display_name.is_empty() {
            folder_label.to_owned()
        } else {
            display_name.to_owned()
        }
    }

    fn sanitized(mut self) -> Self {
        if !self.scale.is_finite() {
            self.scale = 1.0;
        }
        self.scale = self.scale.clamp(0.8, 2.0);
        self.row_height = match self.row_height.trim() {
            "compact" => "compact".to_owned(),
            "tall" => "tall".to_owned(),
            _ => "medium".to_owned(),
        };
        self.board_card_size = match self.board_card_size.trim() {
            "compact" => "compact".to_owned(),
            "large" => "large".to_owned(),
            _ => "medium".to_owned(),
        };
        self.board_swimlane = match self.board_swimlane.trim() {
            "assignee" => "assignee".to_owned(),
            "priority" => "priority".to_owned(),
            "tag" => "tag".to_owned(),
            "task_type" => "task_type".to_owned(),
            _ => "none".to_owned(),
        };
        self.presence = match self.presence.trim() {
            "away" => "away".to_owned(),
            "focus" => "focus".to_owned(),
            _ => "online".to_owned(),
        };
        self.gallery_size = match self.gallery_size.trim() {
            "small" => "small".to_owned(),
            "large" => "large".to_owned(),
            _ => "medium".to_owned(),
        };
        self.week_start = WeekStart::from_preference(&self.week_start)
            .preference()
            .to_owned();
        self.date_format = DateFormat::from_preference(&self.date_format)
            .preference()
            .to_owned();
        self.time_format = TimeFormat::from_preference(&self.time_format)
            .preference()
            .to_owned();
        self.timezone = TimeZone::from_preference(&self.timezone)
            .preference()
            .to_owned();
        self.currency = Currency::from_preference(&self.currency)
            .preference()
            .to_owned();
        if !self.billable_rate.is_finite() {
            self.billable_rate = default_billable_rate();
        }
        self.billable_rate = self.billable_rate.clamp(0.0, 10_000.0);
        self.quiet_start =
            normalize_clock_time(&self.quiet_start).unwrap_or_else(default_quiet_start);
        self.quiet_end = normalize_clock_time(&self.quiet_end).unwrap_or_else(default_quiet_end);
        // Expired focus windows clear themselves; the log keeps the newest 200.
        let now_ms = chrono::Utc::now().timestamp_millis();
        if self.focus_until_ms <= now_ms {
            self.focus_until_ms = 0;
        }
        if self.notification_log.len() > 200 {
            let excess = self.notification_log.len() - 200;
            self.notification_log.drain(..excess);
        }
        fn normalize_inbox_ids(ids: &mut Vec<String>) {
            let mut seen = std::collections::BTreeSet::new();
            ids.retain_mut(|id| {
                *id = id.trim().to_owned();
                !id.is_empty() && seen.insert(id.clone())
            });
        }
        normalize_inbox_ids(&mut self.inbox_read_entries);
        normalize_inbox_ids(&mut self.inbox_cleared_entries);
        normalize_inbox_ids(&mut self.inbox_high_priority_entries);
        normalize_inbox_ids(&mut self.followed_comment_threads);
        let followed: std::collections::BTreeSet<String> =
            self.followed_comment_threads.iter().cloned().collect();
        self.comment_thread_last_seen
            .retain(|id, seen| !id.trim().is_empty() && *seen > 0 && followed.contains(id));
        let cleared: std::collections::BTreeSet<String> =
            self.inbox_cleared_entries.iter().cloned().collect();
        self.inbox_snoozed_entries
            .retain(|id, until| !id.trim().is_empty() && *until > 0 && !cleared.contains(id));
        self.inbox_read_entries.retain(|id| !cleared.contains(id));
        self.workspace_display_name = self.workspace_display_name.trim().to_owned();
        self.workspace_description = self.workspace_description.trim().to_owned();
        if !self.workspace_slug.is_empty() && !is_valid_workspace_slug(&self.workspace_slug) {
            self.workspace_slug = normalize_workspace_slug(&self.workspace_slug);
        }
        self.workspace_color = normalize_hex_color(&self.workspace_color).unwrap_or_default();
        self.shortcuts = shortcuts::normalize_overrides(&self.shortcuts);
        self.whats_new_seen_version = self.whats_new_seen_version.trim().to_owned();
        self.dismissed_update_version = self.dismissed_update_version.trim().to_owned();
        let mut seen_items = std::collections::BTreeSet::new();
        self.hidden_sidebar_items = self
            .hidden_sidebar_items
            .into_iter()
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty() && seen_items.insert(item.clone()))
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        self.home_cards = self
            .home_cards
            .into_iter()
            .map(|card| card.trim().to_owned())
            .filter(|card| !card.is_empty() && seen.insert(card.clone()))
            .collect();
        if self.home_cards.is_empty() {
            self.home_cards = Self::default().home_cards;
        }
        let mut seen = std::collections::BTreeSet::new();
        for (index, card) in self.dashboard_cards.iter_mut().enumerate() {
            card.kind = card.kind.trim().to_owned();
            card.status = card
                .status
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            card.priority = card
                .priority
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            card.assignee = card
                .assignee
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            card.list = card
                .list
                .take()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            if let Some(height) = card.height {
                card.height = Some(height.clamp(120.0, 900.0));
            }
            if card.id.trim().is_empty() {
                card.id = format!("{}-{}", card.kind, index + 1);
            }
            let base = card.id.clone();
            let mut suffix = 2;
            while !seen.insert(card.id.clone()) {
                card.id = format!("{base}-{suffix}");
                suffix += 1;
            }
        }
        self.dashboard_cards.retain(|card| !card.kind.is_empty());
        self.recent_searches = normalize_recent_searches(self.recent_searches);
        self.recent_lists = normalize_recent_lists(self.recent_lists, MAX_RECENT_LISTS);
        self.pinned_recents = normalize_recent_lists(self.pinned_recents, MAX_RECENT_LISTS);
        self.saved_searches = normalize_saved_searches(self.saved_searches);
        self.recent_workspaces = normalize_recent_workspaces(self.recent_workspaces);
        let mut tray_seen = std::collections::BTreeSet::new();
        self.tray_items.retain_mut(|entry| {
            entry.kind = match entry.kind.trim().to_ascii_lowercase().as_str() {
                "task" => "task".to_owned(),
                "doc" => "doc".to_owned(),
                _ => return false,
            };
            entry.id = entry.id.trim().to_owned();
            !entry.id.is_empty() && tray_seen.insert((entry.kind.clone(), entry.id.clone()))
        });
        let mut section_ids = std::collections::BTreeSet::new();
        let existing_sections = self.sidebar_sections.len();
        self.sidebar_sections.retain_mut(|section| {
            section.id = section.id.trim().to_owned();
            if section.id.is_empty() {
                section.id = format!("section-{}", section_ids.len() + 1);
            }
            let base = section.id.clone();
            let mut suffix = 2;
            while !section_ids.insert(section.id.clone()) {
                section.id = format!("{base}-{suffix}");
                suffix += 1;
            }
            section.name = section.name.trim().to_owned();
            if section.name.is_empty() {
                section.name = "New section".to_owned();
            }
            let mut item_seen = std::collections::BTreeSet::new();
            section.items.retain_mut(|item| {
                item.kind = match item.kind.trim().to_ascii_lowercase().as_str() {
                    "task" => "task".to_owned(),
                    "doc" => "doc".to_owned(),
                    "list" => "list".to_owned(),
                    _ => return false,
                };
                item.id = item.id.trim().to_owned();
                item.title = item.title.trim().to_owned();
                !item.id.is_empty() && item_seen.insert((item.kind.clone(), item.id.clone()))
            });
            !section.name.is_empty() || existing_sections == 0
        });
        let mut valid_actions: Vec<String> = Vec::new();
        for action in self.quick_actions.drain(..) {
            let action = action.trim().to_owned();
            if QUICK_ACTION_IDS.iter().any(|known| *known == action)
                && !valid_actions.iter().any(|existing| existing == &action)
            {
                valid_actions.push(action);
            }
        }
        self.quick_actions = valid_actions;

        // A lock needs both a valid salt and hash. Corrupt or missing
        // credentials disable the lock instead of trapping the user behind a
        // screen that can never accept any passcode.
        let hash = self.app_lock_hash.trim().to_ascii_lowercase();
        let salt = self.app_lock_salt.trim().to_ascii_lowercase();
        if !self.app_lock_enabled
            || !crate::app_lock::is_valid_hash(&hash)
            || !crate::app_lock::is_valid_salt(&salt)
        {
            self.app_lock_enabled = false;
            self.app_lock_hash.clear();
            self.app_lock_salt.clear();
            self.app_lock_on_startup = false;
        } else {
            self.app_lock_hash = hash;
            self.app_lock_salt = salt;
        }
        self.app_lock_idle_minutes = self
            .app_lock_idle_minutes
            .min(crate::app_lock::MAX_IDLE_MINUTES);
        self
    }

    /// Remembers a search query, newest first.
    ///
    /// Empty queries are ignored and a repeat moves the existing entry to the
    /// front instead of adding a duplicate.
    pub fn push_recent_search(&mut self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        self.recent_searches
            .retain(|existing| !existing.eq_ignore_ascii_case(query));
        self.recent_searches.insert(0, query.to_owned());
        self.recent_searches.truncate(MAX_RECENT_SEARCHES);
    }

    /// Records a recently opened workspace root, newest first.
    pub fn push_recent_workspace(&mut self, path: &str) {
        let path = path.trim();
        if path.is_empty() {
            return;
        }
        self.recent_workspaces
            .retain(|existing| !existing.eq_ignore_ascii_case(path));
        self.recent_workspaces.insert(0, path.to_owned());
        self.recent_workspaces.truncate(MAX_RECENT_WORKSPACES);
    }

    /// Whether a task or Doc is pinned to the Tray.
    pub fn in_tray(&self, kind: &str, id: &str) -> bool {
        self.tray_items
            .iter()
            .any(|entry| entry.kind == kind && entry.id == id)
    }

    /// Adds or removes a task or Doc from the Tray. Returns true when pinned.
    pub fn toggle_tray(&mut self, kind: &str, id: &str) -> bool {
        if self.in_tray(kind, id) {
            self.tray_items
                .retain(|entry| !(entry.kind == kind && entry.id == id));
            false
        } else {
            self.tray_items.insert(
                0,
                TrayEntry {
                    kind: kind.to_owned(),
                    id: id.to_owned(),
                },
            );
            true
        }
    }

    /// Creates a new custom sidebar section with a unique id and returns it.
    pub fn add_sidebar_section(&mut self, name: &str) -> String {
        let mut index = self.sidebar_sections.len() + 1;
        let id = loop {
            let candidate = format!("section-{index}");
            if !self
                .sidebar_sections
                .iter()
                .any(|section| section.id == candidate)
            {
                break candidate;
            }
            index += 1;
        };
        let name = name.trim();
        self.sidebar_sections.push(CustomSidebarSection {
            id: id.clone(),
            name: if name.is_empty() {
                format!("Section {index}")
            } else {
                name.to_owned()
            },
            collapsed: false,
            hidden: false,
            items: Vec::new(),
        });
        id
    }

    /// Adds an item to a custom sidebar section, returning true when added.
    pub fn add_to_sidebar_section(
        &mut self,
        section_id: &str,
        kind: &str,
        id: &str,
        title: &str,
    ) -> bool {
        let Some(section) = self
            .sidebar_sections
            .iter_mut()
            .find(|section| section.id == section_id)
        else {
            return false;
        };
        if section
            .items
            .iter()
            .any(|item| item.kind == kind && item.id == id)
        {
            return false;
        }
        section.items.push(SidebarSectionItem {
            kind: kind.to_owned(),
            id: id.to_owned(),
            title: title.trim().to_owned(),
        });
        true
    }

    /// Moves a custom sidebar section up or down by one step.
    pub fn move_sidebar_section(&mut self, id: &str, offset: isize) {
        let Some(index) = self
            .sidebar_sections
            .iter()
            .position(|section| section.id == id)
        else {
            return;
        };
        let target = index as isize + offset;
        if target < 0 || target >= self.sidebar_sections.len() as isize {
            return;
        }
        let section = self.sidebar_sections.remove(index);
        self.sidebar_sections.insert(target as usize, section);
    }

    /// Records a List opened from the sidebar or a recent chip.
    pub fn push_recent_list(&mut self, list: impl AsRef<str>) {
        let list = list.as_ref().trim();
        if list.is_empty() {
            return;
        }
        self.recent_lists
            .retain(|existing| !existing.eq_ignore_ascii_case(list));
        self.recent_lists.insert(0, list.to_owned());
        self.recent_lists.truncate(MAX_RECENT_LISTS);
    }

    /// Records a recently opened task, Doc, view, or Dashboard.
    pub fn push_recent_item(&mut self, kind: &str, id: &str, title: &str) {
        let id = id.trim();
        let title = title.trim();
        if id.is_empty() || title.is_empty() {
            return;
        }
        self.recent_items
            .retain(|item| !(item.kind == kind && item.id == id));
        self.recent_items.insert(
            0,
            RecentItem {
                kind: kind.to_owned(),
                id: id.to_owned(),
                title: title.to_owned(),
            },
        );
        self.recent_items.truncate(12);
    }

    /// Pins a List in the recent strip.
    pub fn pin_recent_list(&mut self, list: &str) {
        if !self
            .pinned_recents
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(list))
        {
            self.pinned_recents.insert(0, list.to_owned());
            self.pinned_recents.truncate(MAX_RECENT_LISTS);
        }
    }

    pub fn unpin_recent_list(&mut self, list: &str) {
        self.pinned_recents
            .retain(|existing| !existing.eq_ignore_ascii_case(list));
    }

    pub fn remove_recent_list(&mut self, list: &str) {
        self.recent_lists
            .retain(|existing| !existing.eq_ignore_ascii_case(list));
        self.unpin_recent_list(list);
    }

    /// Pins a query in the global search overlay.
    ///
    /// The trimmed query becomes the default name. Empty queries and queries
    /// already saved (case-insensitively) are ignored; the return value says
    /// whether a new entry was added.
    pub fn save_search(&mut self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty()
            || self
                .saved_searches
                .iter()
                .any(|saved| saved.query.eq_ignore_ascii_case(query))
        {
            return false;
        }
        let id = saved_search_id(query, &self.saved_searches);
        self.saved_searches.insert(
            0,
            SavedSearch {
                id,
                name: query.to_owned(),
                query: query.to_owned(),
            },
        );
        self.saved_searches.truncate(MAX_SAVED_SEARCHES);
        true
    }

    /// Removes a pinned query by id.
    pub fn remove_saved_search(&mut self, id: &str) {
        self.saved_searches.retain(|saved| saved.id != id);
    }

    /// Whether a stored salt and hash have the expected shape.
    ///
    /// This does not prove the passcode is known; it only means the lock is
    /// configured and can be verified.
    pub fn has_app_lock_passcode(&self) -> bool {
        crate::app_lock::is_valid_salt(&self.app_lock_salt)
            && crate::app_lock::is_valid_hash(&self.app_lock_hash)
    }

    /// Whether the enabled lock screen has credentials to check.
    pub fn app_lock_active(&self) -> bool {
        self.app_lock_enabled && self.has_app_lock_passcode()
    }

    /// Verifies a passcode against the saved salt and hash.
    pub fn verify_app_lock_passcode(&self, passcode: &str) -> bool {
        self.app_lock_active()
            && crate::app_lock::verify_passcode(&self.app_lock_salt, &self.app_lock_hash, passcode)
    }

    /// Stores a new random salt and hash, enabling the lock.
    ///
    /// Returns false for a passcode shorter than four characters. The passcode
    /// itself is never written to preferences.
    pub fn set_app_lock_passcode(&mut self, passcode: &str) -> bool {
        if passcode.chars().count() < crate::app_lock::MIN_PASSCODE_CHARS {
            return false;
        }
        let salt = crate::app_lock::generate_salt();
        let hash = crate::app_lock::hash_passcode(&salt, passcode);
        self.app_lock_salt = salt;
        self.app_lock_hash = hash;
        self.app_lock_enabled = true;
        true
    }

    /// Turns the lock off and removes the stored salt and hash.
    pub fn clear_app_lock(&mut self) {
        self.app_lock_enabled = false;
        self.app_lock_hash.clear();
        self.app_lock_salt.clear();
        self.app_lock_on_startup = false;
    }
}

/// Trims, de-duplicates case-insensitively, and caps stored saved searches.
fn normalize_saved_searches(searches: Vec<SavedSearch>) -> Vec<SavedSearch> {
    let mut normalized: Vec<SavedSearch> = Vec::new();
    for search in searches {
        let name = search.name.trim();
        let query = search.query.trim();
        if name.is_empty()
            || query.is_empty()
            || normalized
                .iter()
                .any(|existing| existing.query.eq_ignore_ascii_case(query))
        {
            continue;
        }
        let id = search.id.trim();
        let id = if id.is_empty() || normalized.iter().any(|existing| existing.id == id) {
            saved_search_id(query, &normalized)
        } else {
            id.to_owned()
        };
        normalized.push(SavedSearch {
            id,
            name: name.to_owned(),
            query: query.to_owned(),
        });
        if normalized.len() == MAX_SAVED_SEARCHES {
            break;
        }
    }
    normalized
}

/// Builds an id from the query, adding a numeric suffix if it is taken.
fn saved_search_id(query: &str, saved: &[SavedSearch]) -> String {
    let base = query.to_lowercase();
    if !saved.iter().any(|existing| existing.id == base) {
        return base;
    }
    let mut suffix = 2;
    loop {
        let candidate = format!("{base}-{suffix}");
        if !saved.iter().any(|existing| existing.id == candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

/// Trims, de-duplicates case-insensitively, and caps a stored search history.
fn normalize_recent_workspaces(values: Vec<String>) -> Vec<String> {
    let mut normalized = Vec::new();
    for value in values {
        let value = value.trim();
        if value.is_empty()
            || normalized
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(value))
        {
            continue;
        }
        normalized.push(value.to_owned());
        if normalized.len() == MAX_RECENT_WORKSPACES {
            break;
        }
    }
    normalized
}

fn normalize_recent_lists(values: Vec<String>, limit: usize) -> Vec<String> {
    let mut normalized = Vec::new();
    for value in values {
        let value = value.trim();
        if value.is_empty()
            || normalized
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(value))
            || !maham_engine::is_valid_list_key(value)
        {
            continue;
        }
        normalized.push(value.to_owned());
        if normalized.len() == limit {
            break;
        }
    }
    normalized
}

fn normalize_recent_searches(searches: Vec<String>) -> Vec<String> {
    let mut normalized = Vec::new();
    for search in searches {
        let search = search.trim();
        if search.is_empty()
            || normalized
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(search))
        {
            continue;
        }
        normalized.push(search.to_owned());
        if normalized.len() == MAX_RECENT_SEARCHES {
            break;
        }
    }
    normalized
}

/// Host-shell abilities the settings page can offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsCapabilities {
    /// A native folder picker is available.
    pub can_pick_folder: bool,
    /// Task export can write to a local folder.
    pub can_export: bool,
    /// Generated text can be saved to a local file.
    pub can_save_text: bool,
    /// Where the shell stores `preferences.json`, when it has a file.
    pub preferences_path: Option<PathBuf>,
    /// The shell has a system tray (close-to-tray is offered).
    pub can_close_to_tray: bool,
    /// Current launch-at-login state, when the shell manages autostart.
    pub launch_at_login: Option<bool>,
}

/// Actions the settings page asks the app to perform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsAction {
    Close,
    /// Registers or removes login autostart (desktop shell).
    SetLaunchAtLogin(bool),
    /// Asks the shell to check the release channel for a newer version.
    CheckForUpdates,
    OpenWorkspace,
    Refresh,
    SyncGit,
    ResetDefaults,
    DeleteTaskTemplate(String),
    /// Opens the List template save form.
    OpenSaveListTemplate,
    /// Opens the List template apply form with this template.
    OpenUseListTemplate(String),
    DeleteListTemplate(String),
    /// Opens the Folder template save form.
    OpenSaveFolderTemplate,
    /// Opens the Folder template apply form with this template.
    OpenUseFolderTemplate(String),
    DeleteFolderTemplate(String),
    /// Opens the Space template save form.
    OpenSaveSpaceTemplate,
    /// Opens the Space template apply form with this template.
    OpenUseSpaceTemplate(String),
    DeleteSpaceTemplate(String),
    /// Opens the dedicated task type manager.
    OpenTaskTypeManager,
    /// Opens the dedicated tag manager.
    OpenTagManager,
    /// Saves the current person's profile to the local people registry.
    UpdatePerson {
        id: String,
        name: String,
        email: String,
        title: String,
        color: String,
    },
    /// Restores one trashed task to its original list.
    RestoreTask(String),
    /// Permanently deletes one trashed task.
    PurgeTask(String),
    /// Permanently deletes everything in the trash.
    EmptyTrash,
    /// Restores every item in the trash.
    RestoreAllTrash,
    /// Sets the trash retention window in days (`None` keeps items forever).
    SetTrashRetention(Option<u32>),
    /// Creates a timestamped copy of the workspace tasks.
    CreateBackup,
    /// Deletes stored attachments that no task or Doc references.
    CleanupAttachments,
    /// Opens a completed backup in the operating system's file manager.
    RevealBackup(PathBuf),
    /// Picks a destination and exports tasks in the chosen format.
    ExportTasks(ExportFormat),
    /// Picks a CSV/JSON file and imports its tasks.
    ImportTasks(ImportFormat),
    /// Picks Markdown files and imports them as tasks.
    ImportMarkdownFiles,
    /// Exports the calendar as an `.ics` file.
    ExportCalendarIcs,
    /// Picks an `.ics` file and imports its events as tasks.
    ImportCalendarIcs,
    /// Exports the whole workspace as a ZIP archive.
    ExportWorkspaceZip,
    /// Restores a named backup over the workspace (safety backup first).
    RestoreBackup(String),
    /// Picks an `.xlsx` file and imports its first worksheet as tasks.
    ImportXlsx,
    /// Picks a Todoist/Trello/Asana export and imports its tasks.
    ImportTasksNamed(String),
    /// Picks HTML documents and imports them as Docs pages.
    ImportHtmlDocs,
    /// Picks Word `.docx` documents and imports them as Docs pages.
    ImportDocxFiles,
    /// Picks a workspace ZIP archive and imports it over this workspace.
    ImportWorkspaceZip,
    /// Empties the local audit log after confirmation.
    ClearAuditLog,
    /// Saves the local audit log as JSONL through the host shell.
    ExportAudit,
    /// Selects a task referenced by an audit entry.
    OpenAuditTask(String),
    /// The workspace profile was written to preferences.
    WorkspaceProfileSaved,
    /// Opens the user guide in the host browser.
    OpenUserGuide,
    /// Opens the GitHub releases page in the host browser.
    OpenReleaseNotes,
    /// Shows the What's new window.
    OpenWhatsNew,
    /// Saves a generated diagnostic report through the host shell.
    SaveDiagnostics(String),
    /// Covers the window with the local lock screen.
    LockNow,
    /// Saves local Space description, colour, and icon.
    SetSpaceMeta {
        space: String,
        description: String,
        color: String,
        icon: String,
        id_prefix: Option<String>,
        default_view: Option<String>,
        view_order: Vec<String>,
        required_views: Vec<String>,
        default_task_type: Option<String>,
        required_fields: Vec<String>,
        field_order: Vec<String>,
        hidden_fields: Vec<String>,
    },
    /// Opens the status manager for one Space.
    ManageSpaceStatuses(String),
    /// Hides a Space and its tasks without deleting files.
    ArchiveSpace(String),
    /// Returns an archived Space to the live workspace.
    RestoreSpace(String),
    /// Copies a Space with its folders, lists, metadata, and tasks.
    DuplicateSpace(String),
    /// Picks a folder and exports one Space's tasks.
    ExportSpace {
        space: String,
        format: ExportFormat,
    },
    /// Sets the local-only private label on a Space.
    SetSpacePrivate {
        space: String,
        private: bool,
    },
    /// Saves local List Info metadata.
    SetListMeta {
        list: String,
        meta: Box<ListMeta>,
    },
    /// Hides a List and its tasks without deleting files.
    ArchiveList(String),
    /// Returns an archived List to its Space or Folder.
    RestoreList(String),
    /// Picks a folder and exports one List's tasks.
    ExportList {
        list: String,
        format: ExportFormat,
    },
    /// Sets the local-only private label on a List.
    SetListPrivate {
        list: String,
        private: bool,
    },
    /// Saves local Folder description, colour, and icon.
    SetFolderMeta {
        folder: String,
        description: String,
        color: String,
        icon: String,
        default_view: Option<String>,
        view_order: Vec<String>,
        required_views: Vec<String>,
        default_task_type: Option<String>,
        required_fields: Vec<String>,
        field_order: Vec<String>,
        hidden_fields: Vec<String>,
    },
    /// Sets the local-only private label on a Folder.
    SetFolderPrivate {
        folder: String,
        private: bool,
    },
    /// Picks a folder and exports one Folder's tasks.
    ExportFolder {
        folder: String,
        format: ExportFormat,
    },
    /// Hides a Folder and its lists without deleting files.
    ArchiveFolder(String),
    /// Returns an archived Folder to its Space.
    RestoreFolder(String),
    /// Opens the status manager for one List.
    ManageListStatuses(String),
    /// Opens the status manager for one Folder.
    ManageFolderStatuses(String),
}

/// Unsaved workspace profile text, committed to preferences by Save.
#[derive(Debug, Clone, PartialEq, Eq)]
struct WorkspaceProfileDraft {
    display_name: String,
    description: String,
    slug: String,
    color: String,
}

impl WorkspaceProfileDraft {
    fn from_preferences(prefs: &Preferences) -> Self {
        Self {
            display_name: prefs.workspace_display_name.clone(),
            description: prefs.workspace_description.clone(),
            slug: prefs.workspace_slug.clone(),
            color: prefs.workspace_color.clone(),
        }
    }
}

/// Unsaved personal profile text, dispatched as `Command::UpdatePerson`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PersonProfileDraft {
    id: String,
    name: String,
    title: String,
    email: String,
    color: String,
}

impl PersonProfileDraft {
    fn from_person(person: &Person) -> Self {
        Self {
            id: person.id.clone(),
            name: person.name.clone(),
            title: person.title.clone(),
            email: person.email.clone(),
            color: person.color.clone(),
        }
    }
}

/// Cached backup list and the export controls' transient state.
#[derive(Debug, Default)]
struct BackupPanel {
    backups: Vec<BackupInfo>,
    usage: AttachmentUsage,
    loaded: bool,
    error: Option<String>,
    format: ExportFormat,
}

/// Cached audit entries, filter text, and destructive-action confirmation.
#[derive(Debug)]
struct AuditPanel {
    entries: Vec<AuditEntry>,
    loaded: bool,
    filter: String,
    /// How many matching entries the table shows before Load more.
    limit: usize,
    status: AuditStatus,
    confirm_clear: bool,
    copied_example: bool,
}

impl Default for AuditPanel {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            loaded: false,
            filter: String::new(),
            limit: 50,
            status: AuditStatus::default(),
            confirm_clear: false,
            copied_example: false,
        }
    }
}

/// Build facts shown in About and written into local diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppDiagnostics {
    pub version: &'static str,
    pub build: &'static str,
    pub os: &'static str,
    pub arch: &'static str,
}

impl AppDiagnostics {
    pub fn current() -> Self {
        Self {
            version: CURRENT_VERSION,
            build: if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            },
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
        }
    }

    /// Human-readable build profile for the About facts.
    pub fn build_label(&self) -> &'static str {
        if self.build == "release" {
            "Release"
        } else {
            "Debug"
        }
    }

    /// Target platform, with a clearer label for the browser build.
    pub fn platform_label(&self) -> String {
        if cfg!(target_arch = "wasm32") || self.os == "unknown" {
            format!("Web ({})", self.arch)
        } else {
            format!("{} {}", self.os, self.arch)
        }
    }
}

/// What a generated diagnostic report may include.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiagnosticOptions {
    /// Include the local workspace path. Off by default.
    pub include_workspace: bool,
    /// Ask for recent app log lines. Off by default; this build keeps no log
    /// buffer, so the report says so instead of inventing entries.
    pub include_logs: bool,
}

/// Version, platform, and storage facts. The report never reads the person
/// registry, so a user's name and email cannot leak into it.
pub fn build_diagnostics(
    app: &AppDiagnostics,
    workspace: Option<&Path>,
    options: DiagnosticOptions,
) -> String {
    let mut text = String::new();
    text.push_str("Maham diagnostics\n");
    text.push_str(&format!("Version: {}\n", app.version));
    text.push_str(&format!("Build: {}\n", app.build));
    text.push_str(&format!("Platform: {}\n", app.platform_label()));
    match workspace {
        Some(path) if options.include_workspace => {
            text.push_str(&format!("Workspace: {}\n", display_local_path(path)));
        }
        Some(_) => text.push_str("Workspace: hidden (not included)\n"),
        None => text.push_str("Workspace: no workspace open\n"),
    }
    text.push_str(
        "Storage: local-first; tasks are plain Markdown files in the opened workspace. No telemetry or Maham server.\n",
    );
    if options.include_logs {
        text.push_str(
            "\nApp log lines\n-------------\nThis build keeps no log buffer, so there are no log lines to include.\n",
        );
    } else {
        text.push_str("\nApp logs: not collected by this build.\n");
    }
    text
}

/// A local bug report preview. It is only copied or saved when the user asks;
/// nothing here is sent over the network.
pub fn build_bug_report(
    app: &AppDiagnostics,
    workspace: Option<&Path>,
    summary: &str,
    details: &str,
    options: DiagnosticOptions,
) -> String {
    let summary = summary.trim();
    let details = details.trim();
    let mut text = String::new();
    text.push_str("Maham bug report\n");
    text.push_str("================\n\n");
    text.push_str("Summary\n-------\n");
    text.push_str(if summary.is_empty() {
        "(not provided)\n"
    } else {
        summary
    });
    if !summary.is_empty() {
        text.push('\n');
    }
    text.push_str("\nDetails\n-------\n");
    text.push_str(if details.is_empty() {
        "(not provided)\n"
    } else {
        details
    });
    if !details.is_empty() {
        text.push('\n');
    }
    text.push_str(&format!(
        "\nGenerated: {}\n\n",
        Utc::now().format("%Y-%m-%d %H:%M UTC")
    ));
    text.push_str(&build_diagnostics(app, workspace, options));
    text
}

/// Unsaved bug report form. It stays transient and is cleared when Settings
/// closes so a half-written report is not left in memory.
#[derive(Debug, Default)]
struct BugReportDraft {
    summary: String,
    details: String,
    include_workspace: bool,
    include_logs: bool,
    copied: bool,
}

/// Unsaved app-lock controls: passcode entry and confirmation state.
#[derive(Debug, Default)]
struct AppLockDraft {
    passcode: String,
    confirm: String,
    editing: bool,
    notice: Option<String>,
    error: Option<String>,
    disable_confirm: bool,
}

/// One-time release notes window. It is non-blocking: the rest of the app
/// stays usable while it is open.
#[derive(Debug, Default)]
pub struct WhatsNewDialog {
    open: bool,
    dont_show_again: bool,
}

impl WhatsNewDialog {
    /// Opens automatically only when the build is newer than the stored
    /// dismissal and the caller allows it (the UI lab opts out).
    pub fn new(prefs: &Preferences, auto_open: bool) -> Self {
        Self {
            open: auto_open && changelog::should_show_whats_new(&prefs.whats_new_seen_version),
            dont_show_again: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.dont_show_again = false;
    }

    /// Records this version as seen and closes the window.
    pub fn dismiss(&mut self, prefs: &mut Preferences) {
        prefs.whats_new_seen_version = CURRENT_VERSION.to_owned();
        self.open = false;
        self.dont_show_again = false;
    }

    pub fn show(&mut self, ctx: &egui::Context, tokens: &Tokens, prefs: &mut Preferences) {
        if !self.open {
            return;
        }

        let mut window_open = true;
        let mut got_it = false;
        egui::Window::new("What's new")
            .id(egui::Id::unique("whats-new-window"))
            .open(&mut window_open)
            .collapsible(false)
            .resizable(false)
            .default_width(540.0)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(540.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Version {CURRENT_VERSION}"))
                            .font(fonts::semibold(14.0))
                            .color(tokens.text),
                    );
                    ui.label(
                        RichText::new("Release notes")
                            .font(fonts::regular(11.5))
                            .color(tokens.text_faint),
                    );
                });
                ui.add_space(SPACE_3);

                let releases = changelog::recent_releases(3);
                for (index, release) in releases.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Version {}", release.version))
                                .font(fonts::medium(12.5))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new(release.date)
                                .font(fonts::regular(11.0))
                                .color(tokens.text_faint),
                        );
                    });
                    ui.add_space(SPACE_1);
                    for item in release.items {
                        whats_new_bullet(ui, tokens, item);
                    }
                    if index + 1 < releases.len() {
                        ui.add_space(SPACE_3);
                        ui.separator();
                        ui.add_space(SPACE_2);
                    }
                }

                ui.add_space(SPACE_4);
                widgets::checkbox(
                    ui,
                    tokens,
                    "Don't show again for this version",
                    &mut self.dont_show_again,
                );
                if self.dont_show_again {
                    prefs.whats_new_seen_version = CURRENT_VERSION.to_owned();
                }

                ui.add_space(SPACE_3);
                ui.horizontal(|ui| {
                    if widgets::button(ui, tokens, "Got it", ButtonStyle::Primary, false).clicked()
                    {
                        got_it = true;
                    }
                });
            });

        if got_it || !window_open {
            self.dismiss(prefs);
        }
    }
}

fn whats_new_bullet(ui: &mut Ui, tokens: &Tokens, text: &str) {
    ui.horizontal_top(|ui| {
        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
        ui.painter().circle_filled(
            egui::pos2(dot.center().x - 3.0, dot.center().y),
            2.0,
            tokens.accent,
        );
        ui.add(
            Label::new(
                RichText::new(text)
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
            )
            .wrap(),
        );
    });
    ui.add_space(2.0);
}

#[derive(Debug, Default)]
struct SpaceMetaDraft {
    space: Option<String>,
    loaded_for: Option<String>,
    description: String,
    color: String,
    icon: String,
    id_prefix: String,
    default_view: Option<String>,
    view_order: Vec<String>,
    required_views: Vec<String>,
    default_task_type: Option<String>,
    required_fields: Vec<String>,
    field_order: Vec<String>,
    hidden_fields: Vec<String>,
    export_format: ExportFormat,
}

#[derive(Debug, Default)]
struct FolderMetaDraft {
    folder: Option<String>,
    loaded_for: Option<String>,
    description: String,
    color: String,
    icon: String,
    default_view: Option<String>,
    view_order: Vec<String>,
    required_views: Vec<String>,
    default_task_type: Option<String>,
    required_fields: Vec<String>,
    field_order: Vec<String>,
    hidden_fields: Vec<String>,
    export_format: ExportFormat,
}

#[derive(Debug, Default)]
struct ListMetaDraft {
    list: Option<String>,
    loaded_for: Option<String>,
    description: String,
    color: String,
    icon: String,
    start: String,
    due: String,
    assignee: Option<String>,
    required_fields: Vec<String>,
    field_order: Vec<String>,
    hidden_fields: Vec<String>,
    default_task_type: Option<String>,
    default_view: Option<String>,
    view_order: Vec<String>,
    required_views: Vec<String>,
    id_prefix: String,
    export_format: ExportFormat,
    error: Option<String>,
}

#[derive(Debug, Default)]
struct CustomCommandDraft {
    name: String,
    kind: CustomCommandKind,
    value: String,
    error: Option<String>,
}

/// Sidebar pages inside Settings. Each page holds a small group of sections so
/// the page stays short instead of requiring one long scroll through everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SettingsSection {
    #[default]
    General,
    Appearance,
    Spaces,
    Folders,
    Lists,
    Shortcuts,
    DateTime,
    Tasks,
    Notifications,
    TypesAndTags,
    Templates,
    Storage,
    Backups,
    Security,
    Audit,
    Labs,
    Help,
    About,
}

impl SettingsSection {
    const ALL: [SettingsSection; 18] = [
        SettingsSection::General,
        SettingsSection::Appearance,
        SettingsSection::Spaces,
        SettingsSection::Folders,
        SettingsSection::Lists,
        SettingsSection::Shortcuts,
        SettingsSection::DateTime,
        SettingsSection::Tasks,
        SettingsSection::Notifications,
        SettingsSection::TypesAndTags,
        SettingsSection::Templates,
        SettingsSection::Security,
        SettingsSection::Storage,
        SettingsSection::Backups,
        SettingsSection::Audit,
        SettingsSection::Labs,
        SettingsSection::Help,
        SettingsSection::About,
    ];

    fn label(self) -> &'static str {
        match self {
            SettingsSection::General => "General",
            SettingsSection::Appearance => "Appearance",
            SettingsSection::Spaces => "Spaces",
            SettingsSection::Folders => "Folders",
            SettingsSection::Lists => "Lists",
            SettingsSection::Shortcuts => "Shortcuts & commands",
            SettingsSection::DateTime => "Date & time",
            SettingsSection::Tasks => "Tasks",
            SettingsSection::Notifications => "Notifications",
            SettingsSection::TypesAndTags => "Task types & tags",
            SettingsSection::Templates => "Templates",
            SettingsSection::Storage => "Trash & storage",
            SettingsSection::Backups => "Backups & export",
            SettingsSection::Security => "Security",
            SettingsSection::Audit => "Audit log & API",
            SettingsSection::Labs => "Labs",
            SettingsSection::Help => "Help",
            SettingsSection::About => "About",
        }
    }

    fn description(self) -> &'static str {
        match self {
            SettingsSection::General => {
                "Workspace and profile details, plus the open workspace folder."
            }
            SettingsSection::Appearance => "Theme, accent colour, density, and motion.",
            SettingsSection::Spaces => "Space details, fields, statuses, and archives.",
            SettingsSection::Folders => "Folder details, fields, statuses, and archives.",
            SettingsSection::Lists => "List details, fields, statuses, and archives.",
            SettingsSection::Shortcuts => "Keyboard bindings and custom commands.",
            SettingsSection::DateTime => "Date, time zone, currency, and week start.",
            SettingsSection::Tasks => "Defaults for new tasks and how tasks behave.",
            SettingsSection::Notifications => {
                "Quiet hours, inbox alerts, and desktop notifications."
            }
            SettingsSection::TypesAndTags => "Manage task types and workspace tags.",
            SettingsSection::Templates => "Task, List, Folder, and Space templates.",
            SettingsSection::Storage => "Trash retention, attachments, and local storage.",
            SettingsSection::Backups => "Workspace backups and import/export.",
            SettingsSection::Security => "Local app lock and passcode.",
            SettingsSection::Audit => "History of changes and local API notes.",
            SettingsSection::Labs => "Experimental features that may change.",
            SettingsSection::Help => "Quick answers, user guide, and bug reports.",
            SettingsSection::About => "Version, build, and local-first details.",
        }
    }

    fn group(self) -> &'static str {
        match self {
            SettingsSection::General
            | SettingsSection::Appearance
            | SettingsSection::Spaces
            | SettingsSection::Folders
            | SettingsSection::Lists => "Workspace",
            SettingsSection::Shortcuts
            | SettingsSection::DateTime
            | SettingsSection::Tasks
            | SettingsSection::Notifications
            | SettingsSection::TypesAndTags
            | SettingsSection::Templates
            | SettingsSection::Security => "Preferences",
            SettingsSection::Storage | SettingsSection::Backups | SettingsSection::Audit => "Data",
            SettingsSection::Labs | SettingsSection::Help | SettingsSection::About => "More",
        }
    }
}

#[derive(Debug, Default)]
pub struct SettingsPage {
    open: bool,
    section: SettingsSection,
    custom_command: CustomCommandDraft,
    space_meta: SpaceMetaDraft,
    folder_meta: FolderMetaDraft,
    list_meta: ListMetaDraft,
    /// Space awaiting an archive confirmation.
    space_archive_confirm: Option<String>,
    /// List awaiting an archive confirmation.
    list_archive_confirm: Option<String>,
    /// Folder awaiting an archive confirmation.
    folder_archive_confirm: Option<String>,
    /// Search text for the archived Space/Folder/List sections.
    archive_search: String,
    workspace_draft: Option<WorkspaceProfileDraft>,
    person_draft: Option<PersonProfileDraft>,
    /// Unsaved quiet-hours text, committed to preferences on blur.
    quiet_start_draft: Option<String>,
    quiet_end_draft: Option<String>,
    /// Trash entry awaiting a permanent-delete confirmation.
    trash_confirm: Option<String>,
    /// Whether the Empty trash action is awaiting confirmation.
    trash_confirm_empty: bool,
    /// Completed backups and export choices shown in Settings.
    backups: BackupPanel,
    /// Local audit entries and their filter state.
    audit: AuditPanel,
    /// Shortcut row currently listening for a key combination.
    shortcut_capture: Option<ShortcutAction>,
    /// Why the last attempted shortcut was not saved.
    shortcut_warning: Option<String>,
    /// Whether Reset all is waiting for confirmation.
    shortcuts_reset_confirm: bool,
    /// A Help card asked to scroll back to the shortcut editor.
    scroll_to_shortcuts: bool,
    /// A Space menu asked to scroll to the Spaces section.
    scroll_to_spaces: bool,
    /// A Folder menu asked to scroll to the Folders section.
    scroll_to_folders: bool,
    /// A List menu asked to scroll to the Lists section.
    scroll_to_lists: bool,
    /// Unsaved local bug report fields and preview state.
    bug_report: BugReportDraft,
    /// Whether the About diagnostics copy button was pressed this session.
    about_copied: bool,
    /// Unsaved passcode fields for the local app lock.
    app_lock: AppLockDraft,
}

impl SettingsPage {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.backups.loaded = false;
        self.audit.loaded = false;
        self.audit.confirm_clear = false;
        self.audit.copied_example = false;
    }

    /// Opens Settings on the keyboard shortcuts page.
    pub fn open_shortcuts(&mut self) {
        self.open();
        self.section = SettingsSection::Shortcuts;
        self.scroll_to_shortcuts = true;
    }

    /// Opens Settings on the Labs page (the rail's Labs item).
    pub fn open_labs(&mut self) {
        self.open();
        self.section = SettingsSection::Labs;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.reset_profile_drafts();
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open();
        }
    }

    /// Drops unsaved profile edits so the next frame reloads them from the
    /// saved preferences and the people registry.
    pub fn reset_profile_drafts(&mut self) {
        self.workspace_draft = None;
        self.person_draft = None;
        self.quiet_start_draft = None;
        self.quiet_end_draft = None;
        self.trash_confirm = None;
        self.space_archive_confirm = None;
        self.list_archive_confirm = None;
        self.folder_archive_confirm = None;
        self.trash_confirm_empty = false;
        self.audit.confirm_clear = false;
        self.audit.copied_example = false;
        self.shortcut_capture = None;
        self.shortcut_warning = None;
        self.shortcuts_reset_confirm = false;
        self.scroll_to_shortcuts = false;
        self.scroll_to_spaces = false;
        self.scroll_to_lists = false;
        self.scroll_to_folders = false;
        self.bug_report = BugReportDraft::default();
        self.about_copied = false;
        self.app_lock = AppLockDraft::default();
    }

    /// Whether a shortcut row is listening for keys. The app skips global
    /// shortcuts while this is true, so the next combination can be captured.
    pub fn is_capturing_shortcut(&self) -> bool {
        self.shortcut_capture.is_some()
    }

    /// Reloads the backup list from the workspace. Called after a backup is
    /// created so the new folder appears without waiting for a reopen.
    pub fn refresh_backups(&mut self, engine: &Engine) {
        self.backups.loaded = false;
        self.load_backups(engine);
    }

    fn load_backups(&mut self, engine: &Engine) {
        if self.backups.loaded {
            return;
        }
        self.backups.loaded = true;
        self.backups.usage = engine.attachment_usage();
        if engine.default_backup_dir().is_none() {
            self.backups.backups.clear();
            self.backups.error = None;
            return;
        }
        match engine.backups() {
            Ok(backups) => {
                self.backups.backups = backups;
                self.backups.error = None;
            }
            Err(err) => {
                self.backups.backups.clear();
                self.backups.error = Some(err.to_string());
            }
        }
    }

    /// Reloads the audit log after a clear or from a manual refresh.
    pub fn refresh_audit(&mut self, engine: &Engine) {
        self.audit.loaded = false;
        self.load_audit(engine);
    }

    fn load_audit(&mut self, engine: &Engine) {
        if self.audit.loaded {
            return;
        }
        self.audit.loaded = true;
        self.audit.status = engine.audit_status();
        self.audit.entries = engine.audit_entries(MAX_AUDIT_ENTRIES, None);
    }

    /// Keeps the drafts aligned with the saved workspace and current person.
    fn prepare_drafts(&mut self, engine: &Engine, prefs: &Preferences) {
        if self.workspace_draft.is_none() {
            self.workspace_draft = Some(WorkspaceProfileDraft::from_preferences(prefs));
        }
        match engine.current_person() {
            Some(person) => {
                let stale = self
                    .person_draft
                    .as_ref()
                    .is_none_or(|draft| draft.id != person.id);
                if stale {
                    self.person_draft = Some(PersonProfileDraft::from_person(person));
                }
            }
            None => self.person_draft = None,
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &Engine,
        prefs: &mut Preferences,
        capabilities: SettingsCapabilities,
    ) -> Option<SettingsAction> {
        let SettingsCapabilities {
            can_pick_folder,
            can_export,
            can_save_text,
            preferences_path,
            can_close_to_tray,
            launch_at_login,
        } = capabilities;
        let mut action = None;
        self.load_backups(engine);
        self.load_audit(engine);
        self.prepare_drafts(engine, prefs);
        let workspace_root = engine
            .workspace()
            .and_then(|workspace| workspace.root.clone());
        let mut workspace_draft = self
            .workspace_draft
            .clone()
            .unwrap_or_else(|| WorkspaceProfileDraft::from_preferences(prefs));
        let mut person_draft = self.person_draft.clone();

        let folder_label = engine
            .workspace()
            .map(|workspace| workspace.label.as_str())
            .unwrap_or("Maham");
        let workspace_name = prefs.workspace_name(folder_label);
        let workspace_color = crate::theme::parse_color(&prefs.workspace_color);
        let mut section = self.section;

        CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(tokens.bg)
                    .inner_margin(Margin::symmetric(32, 22)),
            )
            .show(ui, |ui| {
                let width = (CONTENT_WIDTH + SETTINGS_NAV_WIDTH + 18.0).min(ui.available_width());
                centered_column(ui, width, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Settings")
                                        .font(fonts::semibold(26.0))
                                        .color(tokens.text),
                                );
                                if engine.workspace().is_some() {
                                    ui.add_space(SPACE_2);
                                    workspace_badge(ui, tokens, &workspace_name, workspace_color);
                                }
                            });
                            ui.add_space(SPACE_1);
                            ui.label(
                                RichText::new("Make Maham work the way you do.")
                                    .font(fonts::regular(12.5))
                                    .color(tokens.text_muted),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(ui, tokens, "Done", ButtonStyle::Primary, false)
                                .clicked()
                            {
                                action = Some(SettingsAction::Close);
                            }
                        });
                    });
                    ui.add_space(SPACE_4);
                    let body_height = ui.available_height().max(240.0);
                    let mut switch_to: Option<SettingsSection> = None;
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(SETTINGS_NAV_WIDTH, body_height),
                            Layout::top_down(Align::Min),
                            |ui| {
                                settings_nav_sidebar(ui, tokens, &mut section);
                            },
                        );
                        ui.add_space(18.0);
                        let content_width = (width - SETTINGS_NAV_WIDTH - 18.0).max(320.0);
                        ui.allocate_ui_with_layout(
                            vec2(content_width, body_height),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(content_width);
                                let active_section = section;
                                ui.label(
                                    RichText::new(active_section.label())
                                        .font(fonts::semibold(20.0))
                                        .color(tokens.text),
                                );
                                ui.add_space(SPACE_1);
                                ui.label(
                                    RichText::new(active_section.description())
                                        .font(fonts::regular(12.0))
                                        .color(tokens.text_muted),
                                );
                                ui.add_space(SPACE_4);
                                ScrollArea::vertical()
                                    .id_salt(("settings-page", active_section.label()))
                                    .max_height(ui.available_height())
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        match active_section {
                                            SettingsSection::General => {
                                                workspace_profile(
                                                    ui,
                                                    tokens,
                                                    prefs,
                                                    &mut workspace_draft,
                                                    &mut action,
                                                );
                                                personal_profile(
                                                    ui,
                                                    tokens,
                                                    person_draft.as_mut(),
                                                    &mut action,
                                                );
                                                workspace(
                                                    ui,
                                                    tokens,
                                                    engine,
                                                    can_pick_folder,
                                                    &mut action,
                                                );
                                            }
                                            SettingsSection::Appearance => {
                                                appearance(
                                                    ui,
                                                    tokens,
                                                    prefs,
                                                    can_close_to_tray,
                                                    launch_at_login,
                                                    &mut action,
                                                );
                                            }
                                            SettingsSection::Spaces => {
                                                let spaces_response = space_meta(
                                                    ui,
                                                    tokens,
                                                    engine,
                                                    can_export,
                                                    &mut self.space_meta,
                                                    &mut self.archive_search,
                                                    &mut self.space_archive_confirm,
                                                    &mut action,
                                                );
                                                if self.scroll_to_spaces {
                                                    spaces_response.scroll_to_me(Some(Align::TOP));
                                                    ui.ctx().request_repaint();
                                                    self.scroll_to_spaces = false;
                                                }
                                            }
                                            SettingsSection::Folders => {
                                                let folders_response = folder_meta(
                                                    ui,
                                                    tokens,
                                                    engine,
                                                    can_export,
                                                    &mut self.folder_meta,
                                                    &mut self.archive_search,
                                                    &mut self.folder_archive_confirm,
                                                    &mut action,
                                                );
                                                if self.scroll_to_folders {
                                                    folders_response.scroll_to_me(Some(Align::TOP));
                                                    ui.ctx().request_repaint();
                                                    self.scroll_to_folders = false;
                                                }
                                            }
                                            SettingsSection::Lists => {
                                                let lists_response = list_settings(
                                                    ui,
                                                    tokens,
                                                    engine,
                                                    prefs,
                                                    can_export,
                                                    &mut self.list_meta,
                                                    &mut self.archive_search,
                                                    &mut self.list_archive_confirm,
                                                    &mut action,
                                                );
                                                if self.scroll_to_lists {
                                                    lists_response.scroll_to_me(Some(Align::TOP));
                                                    ui.ctx().request_repaint();
                                                    self.scroll_to_lists = false;
                                                }
                                            }
                                            SettingsSection::Shortcuts => {
                                                let shortcuts_response = keyboard_shortcuts(
                                                    ui,
                                                    tokens,
                                                    prefs,
                                                    &mut self.shortcut_capture,
                                                    &mut self.shortcut_warning,
                                                    &mut self.shortcuts_reset_confirm,
                                                );
                                                custom_commands(
                                                    ui,
                                                    tokens,
                                                    prefs,
                                                    &mut self.custom_command,
                                                );
                                                if self.scroll_to_shortcuts {
                                                    shortcuts_response
                                                        .scroll_to_me(Some(Align::TOP));
                                                    ui.ctx().request_repaint();
                                                    self.scroll_to_shortcuts = false;
                                                }
                                            }
                                            SettingsSection::DateTime => {
                                                date_time(ui, tokens, prefs);
                                            }
                                            SettingsSection::Tasks => {
                                                tasks(ui, tokens, prefs);
                                            }
                                            SettingsSection::Notifications => {
                                                notifications(
                                                    ui,
                                                    tokens,
                                                    prefs,
                                                    &mut self.quiet_start_draft,
                                                    &mut self.quiet_end_draft,
                                                );
                                            }
                                            SettingsSection::TypesAndTags => {
                                                task_types(ui, tokens, engine, &mut action);
                                                tags(ui, tokens, engine, &mut action);
                                            }
                                            SettingsSection::Templates => {
                                                task_templates(ui, tokens, engine, &mut action);
                                                list_templates(ui, tokens, engine, &mut action);
                                                folder_templates(ui, tokens, engine, &mut action);
                                                space_templates(ui, tokens, engine, &mut action);
                                            }
                                            SettingsSection::Storage => {
                                                trash(
                                                    ui,
                                                    tokens,
                                                    engine,
                                                    &mut self.trash_confirm,
                                                    &mut self.trash_confirm_empty,
                                                    &mut action,
                                                );
                                                storage(
                                                    ui,
                                                    tokens,
                                                    engine,
                                                    &self.backups.usage,
                                                    &mut action,
                                                );
                                            }
                                            SettingsSection::Backups => {
                                                backups_and_export(
                                                    ui,
                                                    tokens,
                                                    engine,
                                                    can_export,
                                                    &mut self.backups,
                                                    &mut action,
                                                );
                                            }
                                            SettingsSection::Security => {
                                                app_lock(
                                                    ui,
                                                    tokens,
                                                    prefs,
                                                    &mut self.app_lock,
                                                    preferences_path.as_deref(),
                                                    &mut action,
                                                );
                                            }
                                            SettingsSection::Audit => {
                                                audit_log(
                                                    ui,
                                                    tokens,
                                                    engine,
                                                    can_save_text,
                                                    &mut self.audit,
                                                    &mut action,
                                                );
                                                api_and_webhooks(ui, tokens, &mut self.audit);
                                            }
                                            SettingsSection::Labs => {
                                                labs(ui, tokens, prefs);
                                            }
                                            SettingsSection::Help => {
                                                let mut jump_to_shortcuts = false;
                                                help(
                                                    ui,
                                                    tokens,
                                                    prefs,
                                                    &mut jump_to_shortcuts,
                                                    &mut action,
                                                );
                                                if jump_to_shortcuts {
                                                    switch_to = Some(SettingsSection::Shortcuts);
                                                    self.scroll_to_shortcuts = true;
                                                }
                                                bug_report(
                                                    ui,
                                                    tokens,
                                                    workspace_root.as_deref(),
                                                    can_save_text,
                                                    &mut self.bug_report,
                                                    &mut action,
                                                );
                                            }
                                            SettingsSection::About => {
                                                about(
                                                    ui,
                                                    tokens,
                                                    workspace_root.as_deref(),
                                                    preferences_path.as_deref(),
                                                    &mut self.about_copied,
                                                    &mut action,
                                                );
                                            }
                                        }
                                        ui.add_space(SPACE_5);
                                    });
                            },
                        );
                    });
                    if let Some(next) = switch_to {
                        section = next;
                    }
                });
            });

        self.section = section;
        self.workspace_draft = Some(workspace_draft);
        self.person_draft = person_draft;
        action
    }
}
/// In-place List settings modal opened from a List menu or List overview.
/// Mirrors ClickUp's List settings dialog instead of navigating to app Settings.
#[derive(Debug, Default)]
pub struct ListSettingsDialog {
    open: bool,
    draft: ListMetaDraft,
    archive_search: String,
    archive_confirm: Option<String>,
}

impl ListSettingsDialog {
    pub fn open(&mut self, list: &str) {
        self.open = true;
        self.draft = ListMetaDraft::default();
        self.draft.list = Some(list.to_owned());
        self.draft.loaded_for = None;
        self.archive_search.clear();
        self.archive_confirm = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.draft.error = None;
        self.archive_confirm = None;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &Engine,
        prefs: &Preferences,
        can_export: bool,
    ) -> Option<SettingsAction> {
        if !self.open {
            return None;
        }
        let Some(list) = self.draft.list.clone() else {
            self.open = false;
            return None;
        };
        if !engine.lists().iter().any(|existing| existing == &list)
            && !engine
                .archived_lists()
                .iter()
                .any(|existing| existing == &list)
        {
            self.open = false;
            return None;
        }
        let mut close = false;
        let mut action: Option<SettingsAction> = None;
        let modal = Modal::new(egui::Id::unique("list-settings-dialog"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_XL))
                    .inner_margin(Margin::same(20))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                Modal::default_area(egui::Id::unique("list-settings-dialog"))
                    .default_size(vec2(780.0, 860.0))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        let response = modal.show(ctx, |ui| {
            ui.set_width(720.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("List settings")
                            .font(fonts::semibold(18.0))
                            .color(tokens.text),
                    );
                    let mut breadcrumb = Vec::new();
                    if let Some(space) = maham_engine::list_space(&list) {
                        breadcrumb.push(space.to_owned());
                    }
                    if let Some(folder) = maham_engine::list_folder(&list) {
                        breadcrumb.push(folder.to_owned());
                    }
                    breadcrumb.push(maham_engine::list_name(&list).to_owned());
                    ui.label(
                        RichText::new(breadcrumb.join(" / "))
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, tokens, "Done", ButtonStyle::Primary, false).clicked() {
                        close = true;
                    }
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close list settings", false)
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
            ui.add_space(10.0);
            let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().hline(
                rule.x_range(),
                rule.center().y,
                Stroke::new(1.0, tokens.border),
            );
            ui.add_space(10.0);
            egui::ScrollArea::vertical()
                .id_salt(("list-settings-dialog-scroll", list.clone()))
                .max_height(560.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    list_settings_body(
                        ui,
                        tokens,
                        engine,
                        prefs,
                        can_export,
                        Some(&list),
                        false,
                        &mut self.draft,
                        &mut self.archive_search,
                        &mut self.archive_confirm,
                        &mut action,
                    );
                });
        });
        if response.should_close() {
            close = true;
        }
        if let Some(action) = action {
            return Some(action);
        }
        if close {
            self.open = false;
        }
        None
    }
}

/// Shared modal shell for in-place List, Folder, and Space settings dialogs.
fn settings_dialog_shell(
    ctx: &egui::Context,
    tokens: &Tokens,
    id_salt: &str,
    scroll_salt: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    breadcrumb: &str,
    close_label: &str,
    body: impl FnOnce(&mut Ui, &mut Option<SettingsAction>),
) -> (bool, Option<SettingsAction>) {
    let mut close = false;
    let mut action: Option<SettingsAction> = None;
    let modal_id = egui::Id::unique(id_salt);
    let modal = Modal::new(modal_id)
        .backdrop_color(tokens.overlay)
        .frame(
            Frame::NONE
                .fill(tokens.card)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(CornerRadius::same(RADIUS_XL))
                .inner_margin(Margin::same(20))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 16],
                    blur: 48,
                    spread: 0,
                    color: tokens.shadow,
                }),
        )
        .area(
            Modal::default_area(modal_id)
                .default_size(vec2(780.0, 860.0))
                .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
        );
    let response = modal.show(ctx, |ui| {
        ui.set_width(720.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(title)
                        .font(fonts::semibold(18.0))
                        .color(tokens.text),
                );
                ui.label(
                    RichText::new(breadcrumb)
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, tokens, "Done", ButtonStyle::Primary, false).clicked() {
                    close = true;
                }
                if widgets::icon_button(ui, tokens, Icon::Close, close_label, false).clicked() {
                    close = true;
                }
            });
        });
        ui.add_space(10.0);
        let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().hline(
            rule.x_range(),
            rule.center().y,
            Stroke::new(1.0, tokens.border),
        );
        ui.add_space(10.0);
        egui::ScrollArea::vertical()
            .id_salt(scroll_salt)
            .max_height(560.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                body(ui, &mut action);
            });
    });
    if response.should_close() {
        close = true;
    }
    (close, action)
}

/// In-place Space settings modal opened from a Space menu, overview, or the
/// Spaces browser. Mirrors ClickUp's Space settings dialog.
#[derive(Debug, Default)]
pub struct SpaceSettingsDialog {
    open: bool,
    draft: SpaceMetaDraft,
    archive_search: String,
    archive_confirm: Option<String>,
}

impl SpaceSettingsDialog {
    pub fn open(&mut self, space: &str) {
        self.open = true;
        self.draft = SpaceMetaDraft::default();
        self.draft.space = Some(space.to_owned());
        self.draft.loaded_for = None;
        self.archive_search.clear();
        self.archive_confirm = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.archive_confirm = None;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &Engine,
        can_export: bool,
    ) -> Option<SettingsAction> {
        if !self.open {
            return None;
        }
        let Some(space) = self.draft.space.clone() else {
            self.open = false;
            return None;
        };
        if !engine.spaces().iter().any(|existing| existing == &space)
            && !engine
                .archived_spaces()
                .iter()
                .any(|existing| existing == &space)
        {
            self.open = false;
            return None;
        }
        let (close, action) = settings_dialog_shell(
            ctx,
            tokens,
            "space-settings-dialog",
            ("space-settings-dialog-scroll", space.clone()),
            "Space settings",
            &space,
            "Close space settings",
            |ui, action| {
                space_settings_body(
                    ui,
                    tokens,
                    engine,
                    can_export,
                    Some(&space),
                    false,
                    &mut self.draft,
                    &mut self.archive_search,
                    &mut self.archive_confirm,
                    action,
                );
            },
        );
        if let Some(action) = action {
            return Some(action);
        }
        if close {
            self.open = false;
        }
        None
    }
}

/// In-place Folder settings modal opened from a Folder menu or overview.
#[derive(Debug, Default)]
pub struct FolderSettingsDialog {
    open: bool,
    draft: FolderMetaDraft,
    archive_search: String,
    archive_confirm: Option<String>,
}

impl FolderSettingsDialog {
    pub fn open(&mut self, folder: &str) {
        self.open = true;
        self.draft = FolderMetaDraft::default();
        self.draft.folder = Some(folder.to_owned());
        self.draft.loaded_for = None;
        self.archive_search.clear();
        self.archive_confirm = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.archive_confirm = None;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &Engine,
        can_export: bool,
    ) -> Option<SettingsAction> {
        if !self.open {
            return None;
        }
        let Some(folder) = self.draft.folder.clone() else {
            self.open = false;
            return None;
        };
        if !engine.folders().iter().any(|existing| existing == &folder)
            && !engine
                .archived_folders()
                .iter()
                .any(|existing| existing == &folder)
        {
            self.open = false;
            return None;
        }
        let breadcrumb = folder.replace('/', " / ");
        let (close, action) = settings_dialog_shell(
            ctx,
            tokens,
            "folder-settings-dialog",
            ("folder-settings-dialog-scroll", folder.clone()),
            "Folder settings",
            &breadcrumb,
            "Close folder settings",
            |ui, action| {
                folder_settings_body(
                    ui,
                    tokens,
                    engine,
                    can_export,
                    Some(&folder),
                    false,
                    &mut self.draft,
                    &mut self.archive_search,
                    &mut self.archive_confirm,
                    action,
                );
            },
        );
        if let Some(action) = action {
            return Some(action);
        }
        if close {
            self.open = false;
        }
        None
    }
}

/// Left-hand page list for Settings. Pages are grouped so the user can jump
/// straight to a section instead of scrolling through one long column.
fn settings_nav_sidebar(ui: &mut Ui, tokens: &Tokens, section: &mut SettingsSection) {
    let height = ui.available_height();
    Frame::NONE
        .fill(tokens.panel)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(SETTINGS_NAV_WIDTH - 20.0);
            ui.set_min_height((height - 20.0).max(200.0));
            ScrollArea::vertical()
                .id_salt("settings-nav-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let mut last_group = "";
                    for page in SettingsSection::ALL {
                        if page.group() != last_group {
                            if !last_group.is_empty() {
                                ui.add_space(6.0);
                            }
                            last_group = page.group();
                            ui.horizontal(|ui| {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(last_group)
                                        .font(fonts::medium(10.5))
                                        .color(tokens.text_faint),
                                );
                            });
                            ui.add_space(2.0);
                        }
                        if settings_nav_row(ui, tokens, page.label(), *section == page) {
                            *section = page;
                        }
                    }
                });
        });
}

fn settings_nav_row(ui: &mut Ui, tokens: &Tokens, label: &str, selected: bool) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 27.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let hovered = response.hovered();
    if selected || hovered {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            if selected {
                tokens.accent_soft
            } else {
                tokens.panel_hover
            },
        );
    }
    if selected {
        let marker =
            Rect::from_min_size(rect.min + vec2(0.0, 5.0), vec2(3.0, rect.height() - 10.0));
        ui.painter()
            .rect_filled(marker, CornerRadius::same(2), tokens.accent);
    }
    let color = if selected {
        tokens.text
    } else {
        tokens.text_muted
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::medium(12.5), color);
    ui.painter().galley(
        egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Centers a fixed-width column in the available space.
///
/// The height is captured before entering the horizontal row: inside a
/// horizontal layout `Ui::available_height` reports the current row height
/// (about 20px), not the height left in the page.
fn centered_column(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    let content_height = ui.available_height();
    let left = ((ui.available_width() - width) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(left);
        ui.allocate_ui_with_layout(
            vec2(width, content_height),
            Layout::top_down(Align::Min),
            add,
        );
    });
}

fn workspace_badge(ui: &mut Ui, tokens: &Tokens, name: &str, color: Option<Color32>) {
    Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot.center(), 3.5, color.unwrap_or(tokens.accent));
                ui.label(
                    RichText::new(name)
                        .font(fonts::medium(11.0))
                        .color(tokens.text_muted),
                );
            });
        });
}

struct FieldSettingsContext<'a> {
    hint: &'a str,
    space: Option<&'a str>,
    folder: Option<&'a str>,
    list: Option<&'a str>,
}

fn custom_field_settings(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    required: &mut Vec<String>,
    order: &mut Vec<String>,
    hidden: &mut Vec<String>,
    context: FieldSettingsContext<'_>,
) {
    let custom_fields: Vec<FieldDef> = engine
        .config()
        .fields_for_location(context.space, context.folder, context.list)
        .into_iter()
        .cloned()
        .collect();
    if custom_fields.is_empty() {
        return;
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Required fields")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.horizontal_wrapped(|ui| {
        for field in &custom_fields {
            let mut checked = required.contains(&field.id);
            if ui.checkbox(&mut checked, &field.name).changed() {
                if checked {
                    required.push(field.id.clone());
                } else {
                    required.retain(|id| id != &field.id);
                }
            }
        }
    });
    ui.label(
        RichText::new(context.hint)
            .font(fonts::regular(10.5))
            .color(tokens.text_faint),
    );
    order.retain(|id| custom_fields.iter().any(|field| &field.id == id));
    hidden.retain(|id| custom_fields.iter().any(|field| &field.id == id));
    for field in &custom_fields {
        if !order.contains(&field.id) {
            order.push(field.id.clone());
        }
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Field order and visibility")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    let ordered: Vec<_> = order
        .iter()
        .filter_map(|id| custom_fields.iter().find(|field| &field.id == id))
        .collect();
    for (index, field) in ordered.iter().enumerate() {
        ui.horizontal(|ui| {
            let mut visible = !hidden.contains(&field.id);
            if ui
                .checkbox(&mut visible, format!("Show {}", field.name))
                .changed()
            {
                if visible {
                    hidden.retain(|id| id != &field.id);
                } else {
                    hidden.push(field.id.clone());
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if index + 1 < ordered.len()
                    && widgets::icon_button(
                        ui,
                        tokens,
                        Icon::ChevronDown,
                        &format!("Move {} down", field.name),
                        false,
                    )
                    .clicked()
                {
                    order.swap(index, index + 1);
                }
                if index > 0
                    && widgets::icon_button(
                        ui,
                        tokens,
                        Icon::ChevronUp,
                        &format!("Move {} up", field.name),
                        false,
                    )
                    .clicked()
                {
                    order.swap(index, index - 1);
                }
            });
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn space_meta(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    can_export: bool,
    draft: &mut SpaceMetaDraft,
    archive_search: &mut String,
    archive_confirm: &mut Option<String>,
    action: &mut Option<SettingsAction>,
) -> egui::Response {
    section(
        ui,
        tokens,
        "Spaces",
        "Local description, colour, and icon for each Space.",
        |ui| {
            space_settings_body(
                ui,
                tokens,
                engine,
                can_export,
                None,
                true,
                draft,
                archive_search,
                archive_confirm,
                action,
            );
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn space_settings_body(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    can_export: bool,
    locked_space: Option<&str>,
    show_picker: bool,
    draft: &mut SpaceMetaDraft,
    archive_search: &mut String,
    archive_confirm: &mut Option<String>,
    action: &mut Option<SettingsAction>,
) {
    let spaces = engine.spaces().to_vec();
    let can_archive = !matches!(
        engine.workspace().map(|workspace| workspace.kind),
        Some(StoreKind::GitHub)
    );
    if spaces.is_empty() {
        ui.label(
            RichText::new("No Spaces yet.")
                .font(fonts::regular(11.5))
                .color(tokens.text_faint),
        );
        ui.add_space(SPACE_4);
        archived_spaces(ui, tokens, engine, archive_search, action);
        return;
    }
    let selected = locked_space
        .filter(|space| spaces.iter().any(|candidate| candidate == space))
        .map(str::to_owned)
        .or_else(|| {
            draft
                .space
                .clone()
                .filter(|space| spaces.iter().any(|candidate| candidate == space))
        })
        .unwrap_or_else(|| spaces[0].clone());
    if draft.loaded_for.as_deref() != Some(selected.as_str()) {
        draft.space = Some(selected.clone());
        draft.loaded_for = Some(selected.clone());
        let meta = engine.config().space_meta.get(&selected).cloned();
        draft.description = meta
            .as_ref()
            .map(|m| m.description.clone())
            .unwrap_or_default();
        draft.color = meta.as_ref().map(|m| m.color.clone()).unwrap_or_default();
        draft.icon = meta.as_ref().map(|m| m.icon.clone()).unwrap_or_default();
        draft.id_prefix = meta
            .as_ref()
            .and_then(|m| m.id_prefix.clone())
            .unwrap_or_default();
        draft.default_view = meta.as_ref().and_then(|m| m.default_view.clone());
        draft.view_order = meta
            .as_ref()
            .map(|m| m.view_order.clone())
            .unwrap_or_default();
        draft.required_views = meta
            .as_ref()
            .map(|m| m.required_views.clone())
            .unwrap_or_default();
        draft.default_task_type = meta.as_ref().and_then(|m| m.default_task_type.clone());
        draft.required_fields = meta
            .as_ref()
            .map(|m| m.required_fields.clone())
            .unwrap_or_default();
        draft.field_order = meta
            .as_ref()
            .map(|m| m.field_order.clone())
            .unwrap_or_default();
        draft.hidden_fields = meta
            .as_ref()
            .map(|m| m.hidden_fields.clone())
            .unwrap_or_default();
    }
    if show_picker {
        ui.horizontal_wrapped(|ui| {
            for space in &spaces {
                if ui
                    .selectable_label(draft.space.as_deref() == Some(space.as_str()), space)
                    .clicked()
                    && draft.space.as_deref() != Some(space.as_str())
                {
                    draft.space = Some(space.clone());
                }
            }
        });
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Description")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add(
        TextEdit::multiline(&mut draft.description)
            .desired_rows(2)
            .desired_width(380.0)
            .hint_text("What this Space is for"),
    )
    .accessible_name("Space description");
    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Colour")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add(
                TextEdit::singleline(&mut draft.color)
                    .desired_width(120.0)
                    .hint_text("#RRGGBB"),
            )
            .accessible_name("Space colour");
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Icon")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add(
                TextEdit::singleline(&mut draft.icon)
                    .desired_width(160.0)
                    .hint_text("sparkles"),
            )
            .accessible_name("Space icon");
        });
    });
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Task ID prefix")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut draft.id_prefix)
                .desired_width(100.0)
                .hint_text("OPS"),
        )
        .accessible_name("Space task ID prefix");
        ui.label(
            RichText::new("Default for lists without their own prefix.")
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
        );
    });
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Default view")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    let views = engine.config().views.clone();
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(draft.default_view.is_none(), "Default")
            .clicked()
        {
            draft.default_view = None;
        }
        for view in &views {
            if ui
                .selectable_label(
                    draft.default_view.as_deref() == Some(view.id.as_str()),
                    format!("{} view", view.name),
                )
                .clicked()
            {
                draft.default_view = Some(view.id.clone());
            }
        }
    });
    draft
        .view_order
        .retain(|id| views.iter().any(|view| &view.id == id));
    draft
        .required_views
        .retain(|id| views.iter().any(|view| &view.id == id));
    for view in &views {
        if !draft.view_order.contains(&view.id) {
            draft.view_order.push(view.id.clone());
        }
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("View order and required views")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    let ordered: Vec<_> = draft
        .view_order
        .iter()
        .filter_map(|id| views.iter().find(|view| &view.id == id))
        .collect();
    for (index, view) in ordered.iter().enumerate() {
        ui.horizontal(|ui| {
            let mut required = draft.required_views.contains(&view.id);
            if ui
                .checkbox(&mut required, format!("Require {}", view.name))
                .changed()
            {
                if required {
                    draft.required_views.push(view.id.clone());
                } else {
                    draft.required_views.retain(|id| id != &view.id);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if index + 1 < ordered.len()
                    && widgets::icon_button(
                        ui,
                        tokens,
                        Icon::ChevronDown,
                        &format!("Move {} view down", view.name),
                        false,
                    )
                    .clicked()
                {
                    draft.view_order.swap(index, index + 1);
                }
                if index > 0
                    && widgets::icon_button(
                        ui,
                        tokens,
                        Icon::ChevronUp,
                        &format!("Move {} view up", view.name),
                        false,
                    )
                    .clicked()
                {
                    draft.view_order.swap(index, index - 1);
                }
            });
        });
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Default task type")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    let task_types: Vec<TaskTypeDef> = engine
        .config()
        .task_types_for_location(draft.space.as_deref(), None, None)
        .into_iter()
        .cloned()
        .collect();
    let mut options: Vec<(&str, Option<Color32>)> = vec![("Default", None)];
    options.extend(task_types.iter().map(|task_type| {
        (
            task_type.name.as_str(),
            Some(crate::theme::parse_color(&task_type.color).unwrap_or(tokens.text_muted)),
        )
    }));
    let selected_index = draft
        .default_task_type
        .as_deref()
        .and_then(|id| task_types.iter().position(|task_type| task_type.id == id))
        .map_or(0, |index| index + 1);
    if let Some(index) = widgets::segmented(
        ui,
        tokens,
        "space-default-task-type",
        &options,
        Some(selected_index),
    ) {
        draft.default_task_type = if index == 0 {
            None
        } else {
            Some(task_types[index - 1].id.clone())
        };
    }
    custom_field_settings(
        ui,
        tokens,
        engine,
        &mut draft.required_fields,
        &mut draft.field_order,
        &mut draft.hidden_fields,
        FieldSettingsContext {
            hint: "Completing a task in this Space warns when these fields are empty.",
            space: draft.space.as_deref(),
            folder: None,
            list: None,
        },
    );
    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Statuses")
                .font(fonts::medium(11.0))
                .color(tokens.text_muted),
        );
        if widgets::button(ui, tokens, "Manage statuses", ButtonStyle::Ghost, false).clicked() {
            *action = Some(SettingsAction::ManageSpaceStatuses(selected.clone()));
        }
    });
    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        if widgets::button(ui, tokens, "Save Space", ButtonStyle::Secondary, false).clicked() {
            *action = Some(SettingsAction::SetSpaceMeta {
                space: selected.clone(),
                description: draft.description.clone(),
                color: draft.color.clone(),
                icon: draft.icon.clone(),
                id_prefix: (!draft.id_prefix.trim().is_empty()).then(|| draft.id_prefix.clone()),
                default_view: draft.default_view.clone(),
                view_order: draft.view_order.clone(),
                required_views: draft.required_views.clone(),
                default_task_type: draft.default_task_type.clone(),
                required_fields: draft.required_fields.clone(),
                field_order: draft.field_order.clone(),
                hidden_fields: draft.hidden_fields.clone(),
            });
        }
        ui.add_space(SPACE_2);
        if widgets::button(ui, tokens, "Duplicate Space", ButtonStyle::Ghost, false).clicked() {
            *action = Some(SettingsAction::DuplicateSpace(selected.clone()));
        }
        ui.add_space(SPACE_2);
        if can_archive {
            if archive_confirm.as_deref() == Some(selected.as_str()) {
                if widgets::button(ui, tokens, "Confirm archive", ButtonStyle::Danger, false)
                    .clicked()
                {
                    *archive_confirm = None;
                    *action = Some(SettingsAction::ArchiveSpace(selected.clone()));
                }
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    *archive_confirm = None;
                }
            } else if widgets::button(ui, tokens, "Archive Space", ButtonStyle::Ghost, false)
                .clicked()
            {
                *archive_confirm = Some(selected.clone());
            }
        }
    });
    ui.add_space(SPACE_2);
    let mut private = engine
        .config()
        .space_meta
        .get(&selected)
        .is_some_and(|meta| meta.private);
    if ui
        .checkbox(&mut private, "Private Space")
        .on_hover_text("Local label only; there are no accounts or access rules.")
        .changed()
    {
        *action = Some(SettingsAction::SetSpacePrivate {
            space: selected.clone(),
            private,
        });
    }
    ui.label(
        RichText::new(
            "Local label only. Maham has no accounts or access control, so files stay readable on disk.",
        )
        .font(fonts::regular(10.5))
        .color(tokens.text_faint),
    );
    if can_export {
        ui.add_space(SPACE_2);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Export")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ComboBox::from_id_salt("space-export-format")
                .selected_text(draft.export_format.label())
                .width(90.0)
                .show_ui(ui, |ui| {
                    for format in ExportFormat::ALL {
                        ui.selectable_value(&mut draft.export_format, format, format.label());
                    }
                });
            if widgets::button(ui, tokens, "Export Space", ButtonStyle::Ghost, false).clicked() {
                *action = Some(SettingsAction::ExportSpace {
                    space: selected.clone(),
                    format: draft.export_format,
                });
            }
        });
    }
    ui.add_space(SPACE_4);
    archived_spaces(ui, tokens, engine, archive_search, action);
}

#[allow(clippy::too_many_arguments)]
fn folder_meta(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    can_export: bool,
    draft: &mut FolderMetaDraft,
    archive_search: &mut String,
    archive_confirm: &mut Option<String>,
    action: &mut Option<SettingsAction>,
) -> egui::Response {
    section(
        ui,
        tokens,
        "Folders",
        "Local description, colour, icon, and privacy for each Folder.",
        |ui| {
            folder_settings_body(
                ui,
                tokens,
                engine,
                can_export,
                None,
                true,
                draft,
                archive_search,
                archive_confirm,
                action,
            );
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn folder_settings_body(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    can_export: bool,
    locked_folder: Option<&str>,
    show_picker: bool,
    draft: &mut FolderMetaDraft,
    archive_search: &mut String,
    archive_confirm: &mut Option<String>,
    action: &mut Option<SettingsAction>,
) {
    let can_archive = !matches!(
        engine.workspace().map(|workspace| workspace.kind),
        Some(StoreKind::GitHub)
    );
    let folders = engine.folders().to_vec();
    if folders.is_empty() {
        ui.label(
            RichText::new("No Folders yet.")
                .font(fonts::regular(11.5))
                .color(tokens.text_faint),
        );
        ui.add_space(SPACE_4);
        archived_folders(ui, tokens, engine, archive_search, action);
        return;
    }
    let selected = locked_folder
        .filter(|folder| folders.iter().any(|candidate| candidate == folder))
        .map(str::to_owned)
        .or_else(|| {
            draft
                .folder
                .clone()
                .filter(|folder| folders.iter().any(|candidate| candidate == folder))
        })
        .unwrap_or_else(|| folders[0].clone());
    if draft.loaded_for.as_deref() != Some(selected.as_str()) {
        draft.folder = Some(selected.clone());
        draft.loaded_for = Some(selected.clone());
        let meta = engine
            .config()
            .folder_meta
            .get(&selected)
            .cloned()
            .unwrap_or_default();
        draft.description = meta.description;
        draft.color = meta.color;
        draft.icon = meta.icon;
        draft.default_view = meta.default_view;
        draft.view_order = meta.view_order;
        draft.required_views = meta.required_views;
        draft.default_task_type = meta.default_task_type;
        draft.required_fields = meta.required_fields;
        draft.field_order = meta.field_order;
        draft.hidden_fields = meta.hidden_fields;
    }
    if show_picker {
        ui.horizontal_wrapped(|ui| {
            for folder in &folders {
                let label = maham_engine::list_space(folder)
                    .and_then(|space| folder.strip_prefix(&format!("{space}/")))
                    .unwrap_or(folder);
                if ui
                    .selectable_label(draft.folder.as_deref() == Some(folder.as_str()), label)
                    .clicked()
                {
                    draft.folder = Some(folder.clone());
                }
            }
        });
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Description")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add(
        TextEdit::multiline(&mut draft.description)
            .desired_rows(2)
            .desired_width(380.0)
            .hint_text("What this Folder holds"),
    )
    .accessible_name("Folder description");
    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Colour")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add(
                TextEdit::singleline(&mut draft.color)
                    .desired_width(120.0)
                    .hint_text("#RRGGBB"),
            )
            .accessible_name("Folder colour");
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Icon")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add(
                TextEdit::singleline(&mut draft.icon)
                    .desired_width(160.0)
                    .hint_text("sparkles"),
            )
            .accessible_name("Folder icon");
        });
    });
    ui.add_space(SPACE_2);
    let mut private = engine
        .config()
        .folder_meta
        .get(&selected)
        .is_some_and(|meta| meta.private);
    if ui
        .checkbox(&mut private, "Private Folder")
        .on_hover_text("Local label only; there are no accounts or access rules.")
        .changed()
    {
        *action = Some(SettingsAction::SetFolderPrivate {
            folder: selected.clone(),
            private,
        });
    }
    ui.label(
        RichText::new(
            "Local label only. Maham has no accounts or access control, so files stay readable on disk.",
        )
        .font(fonts::regular(10.5))
        .color(tokens.text_faint),
    );
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Default view")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    let views = engine.config().views.clone();
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(draft.default_view.is_none(), "Default")
            .clicked()
        {
            draft.default_view = None;
        }
        for view in &views {
            if ui
                .selectable_label(
                    draft.default_view.as_deref() == Some(view.id.as_str()),
                    format!("{} view", view.name),
                )
                .clicked()
            {
                draft.default_view = Some(view.id.clone());
            }
        }
    });
    draft
        .view_order
        .retain(|id| views.iter().any(|view| &view.id == id));
    draft
        .required_views
        .retain(|id| views.iter().any(|view| &view.id == id));
    for view in &views {
        if !draft.view_order.contains(&view.id) {
            draft.view_order.push(view.id.clone());
        }
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("View order and required views")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    let ordered: Vec<_> = draft
        .view_order
        .iter()
        .filter_map(|id| views.iter().find(|view| &view.id == id))
        .collect();
    for (index, view) in ordered.iter().enumerate() {
        ui.horizontal(|ui| {
            let mut required = draft.required_views.contains(&view.id);
            if ui
                .checkbox(&mut required, format!("Require {}", view.name))
                .changed()
            {
                if required {
                    draft.required_views.push(view.id.clone());
                } else {
                    draft.required_views.retain(|id| id != &view.id);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if index + 1 < ordered.len()
                    && widgets::icon_button(
                        ui,
                        tokens,
                        Icon::ChevronDown,
                        &format!("Move {} view down", view.name),
                        false,
                    )
                    .clicked()
                {
                    draft.view_order.swap(index, index + 1);
                }
                if index > 0
                    && widgets::icon_button(
                        ui,
                        tokens,
                        Icon::ChevronUp,
                        &format!("Move {} view up", view.name),
                        false,
                    )
                    .clicked()
                {
                    draft.view_order.swap(index, index - 1);
                }
            });
        });
    }
    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Statuses")
                .font(fonts::medium(11.0))
                .color(tokens.text_muted),
        );
        if widgets::button(ui, tokens, "Manage statuses", ButtonStyle::Ghost, false).clicked() {
            *action = Some(SettingsAction::ManageFolderStatuses(selected.clone()));
        }
    });
    if can_export {
        ui.add_space(SPACE_2);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Export")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ComboBox::from_id_salt("folder-export-format")
                .selected_text(draft.export_format.label())
                .width(90.0)
                .show_ui(ui, |ui| {
                    for format in ExportFormat::ALL {
                        ui.selectable_value(&mut draft.export_format, format, format.label());
                    }
                });
            if widgets::button(ui, tokens, "Export Folder", ButtonStyle::Ghost, false).clicked() {
                *action = Some(SettingsAction::ExportFolder {
                    folder: selected.clone(),
                    format: draft.export_format,
                });
            }
        });
    }
    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        if widgets::button(ui, tokens, "Save Folder", ButtonStyle::Secondary, false).clicked() {
            *action = Some(SettingsAction::SetFolderMeta {
                folder: selected.clone(),
                description: draft.description.clone(),
                color: draft.color.clone(),
                icon: draft.icon.clone(),
                default_view: draft.default_view.clone(),
                view_order: draft.view_order.clone(),
                required_views: draft.required_views.clone(),
                default_task_type: draft.default_task_type.clone(),
                required_fields: draft.required_fields.clone(),
                field_order: draft.field_order.clone(),
                hidden_fields: draft.hidden_fields.clone(),
            });
        }
        ui.add_space(SPACE_2);
        if can_archive {
            if archive_confirm.as_deref() == Some(selected.as_str()) {
                if widgets::button(ui, tokens, "Confirm archive", ButtonStyle::Danger, false)
                    .clicked()
                {
                    *archive_confirm = None;
                    *action = Some(SettingsAction::ArchiveFolder(selected.clone()));
                }
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    *archive_confirm = None;
                }
            } else if widgets::button(ui, tokens, "Archive Folder", ButtonStyle::Ghost, false)
                .clicked()
            {
                *archive_confirm = Some(selected.clone());
            }
        }
    });
    ui.add_space(SPACE_4);
    archived_folders(ui, tokens, engine, archive_search, action);
}

fn archive_search_field(ui: &mut Ui, search: &mut String, hint: &str, salt: &str) {
    ui.add(
        egui::TextEdit::singleline(search)
            .hint_text(hint)
            .font(fonts::regular(11.5))
            .desired_width(220.0)
            .id_salt(salt),
    )
    .accessible_name(hint);
    ui.add_space(SPACE_1);
}

fn archived_folders(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    search: &mut String,
    action: &mut Option<SettingsAction>,
) {
    let archived = engine.archived_folders();
    if archived.is_empty() {
        return;
    }
    ui.label(
        RichText::new("Archived folders")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add_space(SPACE_1);
    archive_search_field(
        ui,
        search,
        "Search archived folders",
        "archive-search-folders",
    );
    let query = search.trim().to_lowercase();
    let filtered: Vec<String> = archived
        .iter()
        .filter(|folder| query.is_empty() || folder.to_lowercase().contains(&query))
        .cloned()
        .collect();
    if filtered.is_empty() {
        ui.label(
            RichText::new("No archived folders match.")
                .font(fonts::regular(11.0))
                .color(tokens.text_faint),
        );
        return;
    }
    for folder in filtered {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&folder)
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
            );
            ui.add_space(SPACE_2);
            if widgets::button(ui, tokens, "Restore", ButtonStyle::Secondary, false).clicked() {
                *action = Some(SettingsAction::RestoreFolder(folder.clone()));
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn list_settings(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    prefs: &Preferences,
    can_export: bool,
    draft: &mut ListMetaDraft,
    archive_search: &mut String,
    archive_confirm: &mut Option<String>,
    action: &mut Option<SettingsAction>,
) -> egui::Response {
    section(
        ui,
        tokens,
        "Lists",
        "Local List Info: description, colour, icon, dates, and owner. Stays in tasks/.maham.yaml.",
        |ui| {
            list_settings_body(
                ui,
                tokens,
                engine,
                prefs,
                can_export,
                None,
                true,
                draft,
                archive_search,
                archive_confirm,
                action,
            );
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn list_settings_body(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    prefs: &Preferences,
    can_export: bool,
    locked_list: Option<&str>,
    show_picker: bool,
    draft: &mut ListMetaDraft,
    archive_search: &mut String,
    archive_confirm: &mut Option<String>,
    action: &mut Option<SettingsAction>,
) {
    let lists = engine.lists().to_vec();
    let can_archive = !matches!(
        engine.workspace().map(|workspace| workspace.kind),
        Some(StoreKind::GitHub)
    );
    if lists.is_empty() {
        ui.label(
            RichText::new("No lists yet.")
                .font(fonts::regular(11.5))
                .color(tokens.text_faint),
        );
        ui.add_space(SPACE_4);
        archived_lists(ui, tokens, engine, archive_search, action);
        return;
    }
    let selected = locked_list
        .filter(|list| lists.iter().any(|candidate| candidate == list))
        .map(str::to_owned)
        .or_else(|| {
            draft
                .list
                .clone()
                .filter(|list| lists.iter().any(|candidate| candidate == list))
        })
        .unwrap_or_else(|| lists[0].clone());
    if draft.loaded_for.as_deref() != Some(selected.as_str()) {
        draft.list = Some(selected.clone());
        draft.loaded_for = Some(selected.clone());
        let meta = engine
            .config()
            .list_meta
            .get(&selected)
            .cloned()
            .unwrap_or_default();
        let formats = prefs.formats();
        draft.description = meta.description;
        draft.color = meta.color;
        draft.icon = meta.icon;
        draft.start = meta
            .start_date
            .map(|date| formats.date(date))
            .unwrap_or_default();
        draft.due = meta
            .due_date
            .map(|date| formats.date(date))
            .unwrap_or_default();
        draft.assignee = meta.assignee;
        draft.required_fields = meta.required_fields;
        draft.field_order = meta.field_order;
        draft.hidden_fields = meta.hidden_fields;
        draft.default_task_type = meta.default_task_type;
        draft.default_view = meta.default_view;
        draft.view_order = meta.view_order;
        draft.required_views = meta.required_views;
        draft.id_prefix = meta.id_prefix.unwrap_or_default();
        draft.error = None;
    }
    if show_picker {
        ui.horizontal_wrapped(|ui| {
            for list in &lists {
                if ui
                    .selectable_label(draft.list.as_deref() == Some(list.as_str()), list)
                    .clicked()
                {
                    draft.list = Some(list.clone());
                }
            }
        });
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Description")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add(
        TextEdit::multiline(&mut draft.description)
            .desired_rows(2)
            .desired_width(380.0)
            .hint_text("What this list is for"),
    )
    .accessible_name("List description");
    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Colour")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add(
                TextEdit::singleline(&mut draft.color)
                    .desired_width(120.0)
                    .hint_text("#RRGGBB"),
            )
            .accessible_name("List colour");
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Icon")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add(
                TextEdit::singleline(&mut draft.icon)
                    .desired_width(160.0)
                    .hint_text("sparkles"),
            )
            .accessible_name("List icon");
        });
    });
    ui.add_space(SPACE_2);
    let formats = prefs.formats();
    let hint = formats.date_format.input_hint();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Start date")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add(
                TextEdit::singleline(&mut draft.start)
                    .desired_width(160.0)
                    .hint_text(hint),
            )
            .accessible_name("List start date");
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Due date")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add(
                TextEdit::singleline(&mut draft.due)
                    .desired_width(160.0)
                    .hint_text(hint),
            )
            .accessible_name("List due date");
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Owner")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            let name = draft
                .assignee
                .as_deref()
                .and_then(|id| {
                    engine
                        .config()
                        .people
                        .iter()
                        .find(|person| person.id == id)
                        .map(|person| person.name.as_str())
                })
                .unwrap_or("Unassigned");
            ComboBox::from_id_salt("list-meta-assignee")
                .selected_text(name)
                .width(160.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(draft.assignee.is_none(), "Unassigned")
                        .clicked()
                    {
                        draft.assignee = None;
                    }
                    for person in engine
                        .config()
                        .people
                        .iter()
                        .filter(|person| !person.archived)
                    {
                        if ui
                            .selectable_label(
                                draft.assignee.as_deref() == Some(person.id.as_str()),
                                &person.name,
                            )
                            .clicked()
                        {
                            draft.assignee = Some(person.id.clone());
                        }
                    }
                });
        });
    });
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Default task type")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    let task_types: Vec<TaskTypeDef> = engine.task_types_for_list(Some(&selected));
    let mut options: Vec<(&str, Option<Color32>)> = vec![("Default", None)];
    options.extend(task_types.iter().map(|task_type| {
        (
            task_type.name.as_str(),
            Some(crate::theme::parse_color(&task_type.color).unwrap_or(tokens.text_muted)),
        )
    }));
    let selected_index = draft
        .default_task_type
        .as_deref()
        .and_then(|id| task_types.iter().position(|task_type| task_type.id == id))
        .map_or(0, |index| index + 1);
    if let Some(index) = widgets::segmented(
        ui,
        tokens,
        "list-default-task-type",
        &options,
        Some(selected_index),
    ) {
        draft.default_task_type = if index == 0 {
            None
        } else {
            Some(task_types[index - 1].id.clone())
        };
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Default view")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    let views = engine.config().views.clone();
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(draft.default_view.is_none(), "Default")
            .clicked()
        {
            draft.default_view = None;
        }
        for view in &views {
            if ui
                .selectable_label(
                    draft.default_view.as_deref() == Some(view.id.as_str()),
                    format!("{} view", view.name),
                )
                .clicked()
            {
                draft.default_view = Some(view.id.clone());
            }
        }
    });
    draft
        .view_order
        .retain(|id| views.iter().any(|view| &view.id == id));
    draft
        .required_views
        .retain(|id| views.iter().any(|view| &view.id == id));
    for view in &views {
        if !draft.view_order.contains(&view.id) {
            draft.view_order.push(view.id.clone());
        }
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("View order and required views")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    let ordered: Vec<_> = draft
        .view_order
        .iter()
        .filter_map(|id| views.iter().find(|view| &view.id == id))
        .collect();
    for (index, view) in ordered.iter().enumerate() {
        ui.horizontal(|ui| {
            let mut required = draft.required_views.contains(&view.id);
            if ui
                .checkbox(&mut required, format!("Require {}", view.name))
                .changed()
            {
                if required {
                    draft.required_views.push(view.id.clone());
                } else {
                    draft.required_views.retain(|id| id != &view.id);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if index + 1 < ordered.len()
                    && widgets::icon_button(
                        ui,
                        tokens,
                        Icon::ChevronDown,
                        &format!("Move {} view down", view.name),
                        false,
                    )
                    .clicked()
                {
                    draft.view_order.swap(index, index + 1);
                }
                if index > 0
                    && widgets::icon_button(
                        ui,
                        tokens,
                        Icon::ChevronUp,
                        &format!("Move {} view up", view.name),
                        false,
                    )
                    .clicked()
                {
                    draft.view_order.swap(index, index - 1);
                }
            });
        });
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new("Task ID prefix")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut draft.id_prefix)
                .desired_width(100.0)
                .hint_text("DEV"),
        )
        .accessible_name("Task ID prefix");
        ui.label(
            RichText::new("New task IDs look like DEV-2026-12-08-title.")
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
        );
    });
    let custom_fields = engine
        .config()
        .fields_for_list(Some(selected.as_str()))
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    if !custom_fields.is_empty() {
        ui.add_space(SPACE_2);
        ui.label(
            RichText::new("Required fields")
                .font(fonts::medium(11.0))
                .color(tokens.text_muted),
        );
        ui.horizontal_wrapped(|ui| {
            for field in &custom_fields {
                let mut required = draft.required_fields.contains(&field.id);
                if ui.checkbox(&mut required, &field.name).changed() {
                    if required {
                        draft.required_fields.push(field.id.clone());
                    } else {
                        draft.required_fields.retain(|id| id != &field.id);
                    }
                }
            }
        });
        ui.label(
            RichText::new("Completing a task in this list warns when these fields are empty.")
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
        );
        draft
            .field_order
            .retain(|id| custom_fields.iter().any(|field| &field.id == id));
        draft
            .hidden_fields
            .retain(|id| custom_fields.iter().any(|field| &field.id == id));
        for field in &custom_fields {
            if !draft.field_order.contains(&field.id) {
                draft.field_order.push(field.id.clone());
            }
        }
        ui.add_space(SPACE_2);
        ui.label(
            RichText::new("Field order and visibility")
                .font(fonts::medium(11.0))
                .color(tokens.text_muted),
        );
        let ordered: Vec<_> = draft
            .field_order
            .iter()
            .filter_map(|id| custom_fields.iter().find(|field| &field.id == id))
            .collect();
        for (index, field) in ordered.iter().enumerate() {
            ui.horizontal(|ui| {
                let mut visible = !draft.hidden_fields.contains(&field.id);
                if ui
                    .checkbox(&mut visible, format!("Show {}", field.name))
                    .changed()
                {
                    if visible {
                        draft.hidden_fields.retain(|id| id != &field.id);
                    } else {
                        draft.hidden_fields.push(field.id.clone());
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if index + 1 < ordered.len()
                        && widgets::icon_button(
                            ui,
                            tokens,
                            Icon::ChevronDown,
                            &format!("Move {} down", field.name),
                            false,
                        )
                        .clicked()
                    {
                        draft.field_order.swap(index, index + 1);
                    }
                    if index > 0
                        && widgets::icon_button(
                            ui,
                            tokens,
                            Icon::ChevronUp,
                            &format!("Move {} up", field.name),
                            false,
                        )
                        .clicked()
                    {
                        draft.field_order.swap(index, index - 1);
                    }
                });
            });
        }
    }
    if let Some(error) = &draft.error {
        ui.add_space(SPACE_1);
        ui.label(
            RichText::new(error)
                .font(fonts::regular(10.5))
                .color(tokens.danger),
        );
    }
    ui.add_space(SPACE_2);
    let mut private = engine
        .config()
        .list_meta
        .get(&selected)
        .is_some_and(|meta| meta.private);
    if ui
        .checkbox(&mut private, "Private List")
        .on_hover_text("Local label only; there are no accounts or access rules.")
        .changed()
    {
        *action = Some(SettingsAction::SetListPrivate {
            list: selected.clone(),
            private,
        });
    }
    ui.label(
        RichText::new(
            "Local label only. Maham has no accounts or access control, so files stay readable on disk.",
        )
        .font(fonts::regular(10.5))
        .color(tokens.text_faint),
    );
    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        if widgets::button(ui, tokens, "Save List", ButtonStyle::Secondary, false).clicked() {
            let start = if draft.start.trim().is_empty() {
                None
            } else {
                formats.date_format.parse_date(&draft.start)
            };
            let due = if draft.due.trim().is_empty() {
                None
            } else {
                formats.date_format.parse_date(&draft.due)
            };
            if !draft.start.trim().is_empty() && start.is_none() {
                draft.error = Some(format!("Start date should look like {hint}"));
            } else if !draft.due.trim().is_empty() && due.is_none() {
                draft.error = Some(format!("Due date should look like {hint}"));
            } else if let (Some(start), Some(due)) = (start, due) {
                if due < start {
                    draft.error = Some("Due date cannot be before the start date".to_owned());
                } else {
                    draft.error = None;
                    *action = Some(SettingsAction::SetListMeta {
                        list: selected.clone(),
                        meta: Box::new(ListMeta {
                            description: draft.description.clone(),
                            color: draft.color.clone(),
                            icon: draft.icon.clone(),
                            start_date: Some(start),
                            due_date: Some(due),
                            assignee: draft.assignee.clone(),
                            required_fields: draft.required_fields.clone(),
                            field_order: draft.field_order.clone(),
                            hidden_fields: draft.hidden_fields.clone(),
                            default_task_type: draft.default_task_type.clone(),
                            default_view: draft.default_view.clone(),
                            view_order: draft.view_order.clone(),
                            required_views: draft.required_views.clone(),
                            id_prefix: (!draft.id_prefix.trim().is_empty())
                                .then(|| draft.id_prefix.clone()),
                            ..Default::default()
                        }),
                    });
                }
            } else {
                draft.error = None;
                *action = Some(SettingsAction::SetListMeta {
                    list: selected.clone(),
                    meta: Box::new(ListMeta {
                        description: draft.description.clone(),
                        color: draft.color.clone(),
                        icon: draft.icon.clone(),
                        start_date: start,
                        due_date: due,
                        assignee: draft.assignee.clone(),
                        required_fields: draft.required_fields.clone(),
                        field_order: draft.field_order.clone(),
                        hidden_fields: draft.hidden_fields.clone(),
                        default_task_type: draft.default_task_type.clone(),
                        default_view: draft.default_view.clone(),
                        view_order: draft.view_order.clone(),
                        required_views: draft.required_views.clone(),
                        id_prefix: (!draft.id_prefix.trim().is_empty())
                            .then(|| draft.id_prefix.clone()),
                        ..Default::default()
                    }),
                });
            }
        }
        ui.add_space(SPACE_2);
        if can_archive {
            if archive_confirm.as_deref() == Some(selected.as_str()) {
                if widgets::button(ui, tokens, "Confirm archive", ButtonStyle::Danger, false)
                    .clicked()
                {
                    *archive_confirm = None;
                    *action = Some(SettingsAction::ArchiveList(selected.clone()));
                }
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    *archive_confirm = None;
                }
            } else if widgets::button(ui, tokens, "Archive List", ButtonStyle::Ghost, false)
                .clicked()
            {
                *archive_confirm = Some(selected.clone());
            }
        }
        if widgets::button(ui, tokens, "Manage statuses", ButtonStyle::Ghost, false).clicked() {
            *action = Some(SettingsAction::ManageListStatuses(selected.clone()));
        }
    });
    if can_export {
        ui.add_space(SPACE_2);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Export")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ComboBox::from_id_salt("list-export-format")
                .selected_text(draft.export_format.label())
                .width(90.0)
                .show_ui(ui, |ui| {
                    for format in ExportFormat::ALL {
                        ui.selectable_value(&mut draft.export_format, format, format.label());
                    }
                });
            if widgets::button(ui, tokens, "Export List", ButtonStyle::Ghost, false).clicked() {
                *action = Some(SettingsAction::ExportList {
                    list: selected.clone(),
                    format: draft.export_format,
                });
            }
        });
    }
    ui.add_space(SPACE_4);
    archived_lists(ui, tokens, engine, archive_search, action);
}

/// Archived Lists with a restore action; files stay on disk while hidden.
fn archived_lists(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    search: &mut String,
    action: &mut Option<SettingsAction>,
) {
    let archived = engine.archived_lists();
    if archived.is_empty() {
        return;
    }
    ui.label(
        RichText::new("Archived lists")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add_space(SPACE_1);
    archive_search_field(ui, search, "Search archived lists", "archive-search-lists");
    let query = search.trim().to_lowercase();
    let filtered: Vec<String> = archived
        .iter()
        .filter(|list| query.is_empty() || list.to_lowercase().contains(&query))
        .cloned()
        .collect();
    if filtered.is_empty() {
        ui.label(
            RichText::new("No archived lists match.")
                .font(fonts::regular(11.0))
                .color(tokens.text_faint),
        );
        return;
    }
    for list in filtered {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&list)
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
            );
            ui.add_space(SPACE_2);
            if widgets::button(ui, tokens, "Restore", ButtonStyle::Secondary, false).clicked() {
                *action = Some(SettingsAction::RestoreList(list.clone()));
            }
        });
    }
}

/// Archived Spaces with a restore action; files stay on disk while hidden.
fn archived_spaces(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    search: &mut String,
    action: &mut Option<SettingsAction>,
) {
    let archived = engine.archived_spaces();
    if archived.is_empty() {
        return;
    }
    ui.label(
        RichText::new("Archived")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add_space(SPACE_1);
    archive_search_field(
        ui,
        search,
        "Search archived Spaces",
        "archive-search-spaces",
    );
    let query = search.trim().to_lowercase();
    let filtered: Vec<String> = archived
        .iter()
        .filter(|space| query.is_empty() || space.to_lowercase().contains(&query))
        .cloned()
        .collect();
    if filtered.is_empty() {
        ui.label(
            RichText::new("No archived Spaces match.")
                .font(fonts::regular(11.0))
                .color(tokens.text_faint),
        );
        return;
    }
    for space in filtered {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&space)
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
            );
            ui.add_space(SPACE_2);
            if widgets::button(ui, tokens, "Restore", ButtonStyle::Secondary, false).clicked() {
                *action = Some(SettingsAction::RestoreSpace(space.clone()));
            }
        });
    }
}

fn workspace_profile(
    ui: &mut Ui,
    tokens: &Tokens,
    prefs: &mut Preferences,
    draft: &mut WorkspaceProfileDraft,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Workspace profile",
        "Name and describe this workspace. Everything stays in the folder you chose.",
        |ui| {
            profile_text_field(
                ui,
                tokens,
                "Display name",
                "Shown in the switcher, window title, and Settings. Leave empty to use the folder name.",
                "Folder name",
                &mut draft.display_name,
                "Workspace display name",
            );

            setting_label(
                ui,
                tokens,
                "Description",
                "A short note about what this workspace is for.",
            );
            ui.add_space(SPACE_2);
            ui.add(
                TextEdit::multiline(&mut draft.description)
                    .font(fonts::regular(13.0))
                    .hint_text("What is this workspace for?")
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 8))
                    .id_salt("workspace-description"),
            )
            .accessible_name("Workspace description");
            ui.add_space(SPACE_4);

            setting_label(
                ui,
                tokens,
                "Slug",
                "Lowercase letters, numbers, and hyphens. A local identifier only; Maham does not create a URL.",
            );
            ui.add_space(SPACE_2);
            let slug_response = ui
                .add(
                    TextEdit::singleline(&mut draft.slug)
                        .font(fonts::mono(12.5))
                        .hint_text("maham-studio")
                        .margin(Margin::symmetric(10, 8))
                        .desired_width(260.0)
                        .id_salt("workspace-slug"),
                )
                .accessible_name("Workspace slug");
            let slug = draft.slug.trim();
            if !slug.is_empty() && !is_valid_workspace_slug(slug) {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(
                        "Save will convert this to lowercase letters, numbers, and single hyphens.",
                    )
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
                );
            }
            if slug_response.lost_focus() {
                draft.slug = normalize_workspace_slug(&draft.slug);
            }
            ui.add_space(SPACE_4);

            setting_label(
                ui,
                tokens,
                "Colour",
                "Used for the workspace avatar and switcher. Leave empty to follow the accent colour.",
            );
            ui.add_space(SPACE_2);
            profile_color_picker(
                ui,
                tokens,
                &mut draft.color,
                "Workspace colour",
                "Workspace colour hex",
                "Leave empty to use the accent colour.",
            );
            ui.add_space(SPACE_4);

            let color_valid =
                draft.color.trim().is_empty() || normalize_hex_color(&draft.color).is_some();
            ui.horizontal(|ui| {
                ui.add_enabled_ui(color_valid, |ui| {
                    if widgets::button(ui, tokens, "Save workspace", ButtonStyle::Primary, false)
                        .clicked()
                    {
                        let slug = normalize_workspace_slug(&draft.slug);
                        let color = normalize_hex_color(&draft.color).unwrap_or_default();
                        draft.display_name = draft.display_name.trim().to_owned();
                        draft.description = draft.description.trim().to_owned();
                        draft.slug = slug.clone();
                        draft.color = color.clone();
                        prefs.workspace_display_name = draft.display_name.clone();
                        prefs.workspace_description = draft.description.clone();
                        prefs.workspace_slug = slug;
                        prefs.workspace_color = color;
                        *action = Some(SettingsAction::WorkspaceProfileSaved);
                    }
                });
                if widgets::button(ui, tokens, "Reset", ButtonStyle::Secondary, false).clicked() {
                    *draft = WorkspaceProfileDraft::from_preferences(prefs);
                }
            });
            if !color_valid {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new("Use a six-digit hex colour like #7B68EE to save.")
                        .font(fonts::regular(10.5))
                        .color(tokens.danger),
                );
            }
        },
    );
}

fn personal_profile(
    ui: &mut Ui,
    tokens: &Tokens,
    draft: Option<&mut PersonProfileDraft>,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Personal profile",
        "Your name, title, and contact details in this workspace.",
        |ui| {
            let Some(draft) = draft else {
                ui.label(
                    RichText::new(
                        "No local person is available yet. Open a workspace to create the default profile.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
                );
                return;
            };
            let color = crate::theme::parse_color(&draft.color).unwrap_or(tokens.accent);
            ui.horizontal_top(|ui| {
                profile_avatar(ui, &draft.name, color, 52.0);
                ui.add_space(SPACE_3);
                ui.vertical(|ui| {
                    profile_text_field(
                        ui,
                        tokens,
                        "Name",
                        "",
                        "Your name",
                        &mut draft.name,
                        "Profile name",
                    );
                    profile_text_field(
                        ui,
                        tokens,
                        "Title",
                        "",
                        "Role or title",
                        &mut draft.title,
                        "Profile title",
                    );
                    profile_text_field(
                        ui,
                        tokens,
                        "Email",
                        "",
                        "name@example.com",
                        &mut draft.email,
                        "Profile email",
                    );
                });
            });

            setting_label(
                ui,
                tokens,
                "Colour",
                "Used for your avatar beside tasks, comments, and assignments.",
            );
            ui.add_space(SPACE_2);
            profile_color_picker(
                ui,
                tokens,
                &mut draft.color,
                "Profile colour",
                "Profile colour hex",
                "Profile colours need a six-digit hex value.",
            );
            ui.add_space(SPACE_3);
            ui.label(
                RichText::new(
                    "People are local to this workspace and stored with your tasks. Maham has no cloud account, so nothing is uploaded.",
                )
                .font(fonts::regular(11.0))
                .color(tokens.text_faint),
            );
            ui.add_space(SPACE_3);

            let name_valid = !draft.name.trim().is_empty();
            let color_valid = normalize_hex_color(&draft.color).is_some();
            ui.horizontal(|ui| {
                ui.add_enabled_ui(name_valid && color_valid, |ui| {
                    if widgets::button(ui, tokens, "Save profile", ButtonStyle::Primary, false)
                        .clicked()
                    {
                        if let Some(color) = normalize_hex_color(&draft.color) {
                            draft.name = draft.name.trim().to_owned();
                            draft.title = draft.title.trim().to_owned();
                            draft.email = draft.email.trim().to_owned();
                            draft.color = color.clone();
                            *action = Some(SettingsAction::UpdatePerson {
                                id: draft.id.clone(),
                                name: draft.name.clone(),
                                email: draft.email.clone(),
                                title: draft.title.clone(),
                                color,
                            });
                        }
                    }
                });
                if !name_valid {
                    ui.label(
                        RichText::new("Enter a name to save this profile.")
                            .font(fonts::regular(10.5))
                            .color(tokens.danger),
                    );
                }
            });
        },
    );
}

fn profile_text_field(
    ui: &mut Ui,
    tokens: &Tokens,
    title: &str,
    description: &str,
    hint: &str,
    value: &mut String,
    accessible_name: &str,
) -> egui::Response {
    setting_label(ui, tokens, title, description);
    ui.add_space(SPACE_2);
    let response = ui
        .add(
            TextEdit::singleline(value)
                .font(fonts::regular(13.0))
                .hint_text(hint)
                .margin(Margin::symmetric(10, 8))
                .desired_width(f32::INFINITY)
                .id_salt(accessible_name),
        )
        .accessible_name(accessible_name);
    ui.add_space(SPACE_4);
    response
}

fn profile_color_picker(
    ui: &mut Ui,
    tokens: &Tokens,
    value: &mut String,
    swatch_prefix: &str,
    hex_name: &str,
    empty_hint: &str,
) {
    for row in 0..2 {
        ui.horizontal(|ui| {
            for column in 0..6 {
                let index = row * 6 + column;
                let Some(hex) = PROFILE_COLORS.get(index) else {
                    continue;
                };
                let color = crate::theme::parse_color(hex).unwrap_or(tokens.accent);
                let (rect, swatch) = ui.allocate_exact_size(vec2(30.0, 24.0), Sense::click());
                swatch.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("{swatch_prefix} {hex}"),
                    )
                });
                if *hex == value.as_str() {
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(RADIUS_SM),
                        Stroke::new(2.0, tokens.text),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.painter()
                    .rect_filled(rect.shrink(5.0), CornerRadius::same(3), color);
                if swatch.clicked() {
                    *value = (*hex).to_owned();
                }
            }
        });
        ui.add_space(SPACE_1);
    }
    ui.horizontal(|ui| {
        let response = ui
            .add(
                TextEdit::singleline(value)
                    .font(fonts::mono(12.5))
                    .hint_text("#RRGGBB")
                    .margin(Margin::symmetric(10, 8))
                    .desired_width(110.0)
                    .id_salt(hex_name),
            )
            .accessible_name(hex_name);
        if response.lost_focus() {
            if let Some(normalized) = normalize_hex_color(value) {
                *value = normalized;
            }
        }
        if let Some(color) = crate::theme::parse_color(value) {
            let (preview, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            ui.painter().circle_filled(preview.center(), 9.0, color);
            ui.label(
                RichText::new("Six-digit hex")
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
        } else if value.trim().is_empty() {
            ui.label(
                RichText::new(empty_hint)
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
        } else {
            ui.label(
                RichText::new("Use a six-digit hex colour like #7B68EE.")
                    .font(fonts::regular(10.5))
                    .color(tokens.danger),
            );
        }
    });
}

fn profile_avatar(ui: &mut Ui, name: &str, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, color);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        name.chars()
            .find(|ch| ch.is_alphanumeric())
            .unwrap_or('M')
            .to_uppercase()
            .to_string(),
        fonts::semibold(size * 0.34),
        Color32::WHITE,
    );
}

/// One choice in a density segmented control and its explanatory legend.
struct DensityOption {
    value: &'static str,
    label: &'static str,
    description: &'static str,
}

const LIST_DENSITY: [DensityOption; 3] = [
    DensityOption {
        value: "compact",
        label: "Compact",
        description: "32 px rows. Fits the most tasks on screen.",
    },
    DensityOption {
        value: "medium",
        label: "Medium",
        description: "36 px rows. The balanced default.",
    },
    DensityOption {
        value: "tall",
        label: "Tall",
        description: "44 px rows. Roomier and easier to scan.",
    },
];

const BOARD_DENSITY: [DensityOption; 3] = [
    DensityOption {
        value: "compact",
        label: "Compact",
        description: "Tight padding and small text. Fits more cards.",
    },
    DensityOption {
        value: "medium",
        label: "Medium",
        description: "Balanced padding and text. The default.",
    },
    DensityOption {
        value: "large",
        label: "Large",
        description: "Roomy padding and larger text. Easiest to read.",
    },
];

/// Renders a segmented density control and a short description of every option.
fn density_control(
    ui: &mut Ui,
    tokens: &Tokens,
    salt: &str,
    options: &[DensityOption; 3],
    value: &str,
) -> Option<&'static str> {
    let selected = options.iter().position(|option| option.value == value);
    let labels: Vec<(&str, Option<Color32>)> =
        options.iter().map(|option| (option.label, None)).collect();
    let mut clicked = None;
    ui.allocate_ui_with_layout(
        vec2(360.0, CONTROL_HEIGHT),
        Layout::left_to_right(Align::Center),
        |ui| {
            clicked = widgets::segmented(ui, tokens, salt, &labels, selected);
        },
    );
    ui.add_space(SPACE_2);
    ui.columns(options.len(), |columns| {
        for (index, (column, option)) in columns.iter_mut().zip(options).enumerate() {
            let current = selected == Some(index);
            column.label(
                RichText::new(option.label)
                    .font(fonts::medium(11.0))
                    .color(if current {
                        tokens.text
                    } else {
                        tokens.text_muted
                    }),
            );
            column.label(
                RichText::new(option.description)
                    .font(fonts::regular(10.5))
                    .color(if current {
                        tokens.text_muted
                    } else {
                        tokens.text_faint
                    }),
            );
        }
    });
    clicked.map(|index| options[index].value)
}

fn custom_commands(
    ui: &mut Ui,
    tokens: &Tokens,
    prefs: &mut Preferences,
    draft: &mut CustomCommandDraft,
) {
    section(
        ui,
        tokens,
        "Custom commands",
        "Add your own command palette entries that open a link or copy saved text.",
        |ui| {
            if prefs.custom_commands.is_empty() {
                ui.label(
                    RichText::new("No custom commands yet.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
            } else {
                for command in prefs.custom_commands.clone() {
                    ui.horizontal(|ui| {
                        widgets::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                ui.cursor().min + vec2(9.0, 8.0),
                                vec2(13.0, 13.0),
                            ),
                            match command.action {
                                CustomCommandKind::OpenLink => Icon::ExternalLink,
                                CustomCommandKind::CopyText => Icon::Doc,
                            },
                            tokens.text_muted,
                            Color32::TRANSPARENT,
                        );
                        ui.add_space(24.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(&command.name)
                                    .font(fonts::medium(11.5))
                                    .color(tokens.text),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} · {}",
                                    command.action.label(),
                                    command.value.chars().take(64).collect::<String>()
                                ))
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::icon_button_sized(
                                ui,
                                tokens,
                                Icon::Trash,
                                &format!("Delete custom command {}", command.name),
                                false,
                                24.0,
                            )
                            .clicked()
                            {
                                prefs
                                    .custom_commands
                                    .retain(|existing| existing.id != command.id);
                            }
                        });
                    });
                    ui.add_space(SPACE_1);
                }
            }
            ui.add_space(SPACE_2);
            ui.label(
                RichText::new("Name")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            ui.add(
                TextEdit::singleline(&mut draft.name)
                    .desired_width(260.0)
                    .hint_text("Open the design system"),
            )
            .accessible_name("Custom command name");
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Action")
                            .font(fonts::medium(11.0))
                            .color(tokens.text_muted),
                    );
                    ui.horizontal(|ui| {
                        for kind in CustomCommandKind::ALL {
                            if ui
                                .selectable_label(draft.kind == kind, kind.label())
                                .clicked()
                            {
                                draft.kind = kind;
                            }
                        }
                    });
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(match draft.kind {
                            CustomCommandKind::OpenLink => "Link",
                            CustomCommandKind::CopyText => "Text",
                        })
                        .font(fonts::medium(11.0))
                        .color(tokens.text_muted),
                    );
                    ui.add(
                        TextEdit::singleline(&mut draft.value)
                            .desired_width(320.0)
                            .hint_text(match draft.kind {
                                CustomCommandKind::OpenLink => "https://example.com",
                                CustomCommandKind::CopyText => "Text to copy",
                            }),
                    )
                    .accessible_name("Custom command value");
                });
            });
            if let Some(error) = &draft.error {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(error)
                        .font(fonts::regular(10.5))
                        .color(tokens.danger),
                );
            }
            ui.add_space(SPACE_2);
            if widgets::button(ui, tokens, "Add command", ButtonStyle::Secondary, false).clicked() {
                let name = draft.name.trim().to_owned();
                let value = draft.value.trim().to_owned();
                if name.is_empty() {
                    draft.error = Some("Give the command a name".to_owned());
                } else if value.is_empty() {
                    draft.error = Some("Add a link or some text".to_owned());
                } else if prefs
                    .custom_commands
                    .iter()
                    .any(|command| command.name.eq_ignore_ascii_case(&name))
                {
                    draft.error = Some("A command with that name already exists".to_owned());
                } else if prefs.custom_commands.len() >= 20 {
                    draft.error = Some("Custom commands are capped at 20".to_owned());
                } else if draft.kind == CustomCommandKind::OpenLink
                    && !(value.starts_with("https://")
                        || value.starts_with("http://")
                        || value.starts_with("mailto:"))
                {
                    draft.error =
                        Some("Links should start with https://, http://, or mailto:".to_owned());
                } else {
                    let base = format!("cmd-{}", slugify(&name));
                    let mut id = base.clone();
                    let mut suffix = 2;
                    while prefs.custom_commands.iter().any(|command| command.id == id) {
                        id = format!("{base}-{suffix}");
                        suffix += 1;
                    }
                    prefs.custom_commands.push(CustomCommand {
                        id,
                        name,
                        action: draft.kind,
                        value,
                    });
                    draft.name.clear();
                    draft.value.clear();
                    draft.error = None;
                }
            }
        },
    );
}

fn appearance(
    ui: &mut Ui,
    tokens: &Tokens,
    prefs: &mut Preferences,
    can_close_to_tray: bool,
    launch_at_login: Option<bool>,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Appearance",
        "Choose how Maham looks and feels.",
        |ui| {
            setting_label(
                ui,
                tokens,
                "Theme",
                "Switch between the dark and light interface.",
            );
            ui.add_space(SPACE_2);
            let theme_selected = match prefs.theme {
                Theme::Dark => 0,
                Theme::Light => 1,
            };
            ui.allocate_ui_with_layout(
                vec2(220.0, CONTROL_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if let Some(index) = widgets::segmented(
                        ui,
                        tokens,
                        "settings-theme",
                        &[("Dark", None), ("Light", None)],
                        Some(theme_selected),
                    ) {
                        prefs.theme = if index == 0 {
                            Theme::Dark
                        } else {
                            Theme::Light
                        };
                    }
                },
            );

            ui.add_space(SPACE_4);
            toggle_row(
                ui,
                tokens,
                "High contrast",
                "Strengthen text, borders, and focus and selection outlines. Works with both themes.",
                &mut prefs.high_contrast,
            );
            ui.add_space(SPACE_4);
            toggle_row(
                ui,
                tokens,
                "Reduce motion",
                "Disable non-essential menu, popover, and panel animation.",
                &mut prefs.reduce_motion,
            );
            if can_close_to_tray {
                ui.add_space(SPACE_4);
                toggle_row(
                    ui,
                    tokens,
                    "Close to tray",
                    "Keep Maham running in the system tray when the window is closed. Use the tray icon to reopen or quit.",
                    &mut prefs.close_to_tray,
                );
            }
            match launch_at_login {
                Some(enabled) => {
                    ui.add_space(SPACE_4);
                    setting_label(
                        ui,
                        tokens,
                        "Launch at login",
                        "Start Maham automatically when you sign in.",
                    );
                    ui.add_space(SPACE_2);
                    let mut value = enabled;
                    if ui
                        .checkbox(&mut value, "Launch at login")
                        .accessible_name("Launch at login")
                        .changed()
                    {
                        *action = Some(SettingsAction::SetLaunchAtLogin(value));
                    }
                }
                None => {
                    ui.add_space(SPACE_4);
                    ui.label(
                        RichText::new(
                            "Launch at login and the Ctrl+Shift+M quick-add shortcut are available in the desktop app.",
                        )
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                    );
                }
            }
            ui.add_space(SPACE_4);
            if widgets::button(
                ui,
                tokens,
                "Check for updates",
                ButtonStyle::Secondary,
                false,
            )
            .accessible_name("Check for updates")
            .clicked()
            {
                *action = Some(SettingsAction::CheckForUpdates);
            }

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Accent color",
                "Used for primary actions, selections, and highlights.",
            );
            ui.add_space(SPACE_2);
            ui.horizontal_wrapped(|ui| {
                for scheme in AccentScheme::ALL {
                    let selected = prefs.accent == scheme;
                    if widgets::selectable_pill(
                        ui,
                        tokens,
                        scheme.label(),
                        selected,
                        scheme.color(tokens.dark),
                    )
                    .clicked()
                    {
                        prefs.accent = scheme;
                    }
                }
            });

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "List density",
                "Controls how much vertical space each list and table row uses.",
            );
            ui.add_space(SPACE_2);
            let list_density = prefs.row_height.clone();
            if let Some(value) = density_control(
                ui,
                tokens,
                "settings-list-density",
                &LIST_DENSITY,
                &list_density,
            ) {
                prefs.row_height = value.to_owned();
            }

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Board card density",
                "Controls the padding and text size of cards on the board.",
            );
            ui.add_space(SPACE_2);
            let board_density = prefs.board_card_size.clone();
            if let Some(value) = density_control(
                ui,
                tokens,
                "settings-board-density",
                &BOARD_DENSITY,
                &board_density,
            ) {
                prefs.board_card_size = value.to_owned();
            }

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Interface scale",
                "Make text and controls larger or smaller.",
            );
            ui.add_space(SPACE_2);
            let scale_selected = SCALES
                .iter()
                .position(|(value, _)| (value - prefs.scale).abs() < 0.01);
            let options: Vec<(&str, Option<Color32>)> =
                SCALES.iter().map(|(_, label)| (*label, None)).collect();
            ui.allocate_ui_with_layout(
                vec2(360.0, CONTROL_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if let Some(index) =
                        widgets::segmented(ui, tokens, "settings-scale", &options, scale_selected)
                    {
                        prefs.scale = SCALES[index].0;
                    }
                },
            );

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Week starts on",
                "Used by the calendar, dashboard, and weekly time totals.",
            );
            ui.add_space(SPACE_2);
            let week_start = prefs.week_start_day();
            let week_start_selected = WeekStart::ALL
                .iter()
                .position(|option| *option == week_start);
            let week_start_options: Vec<(&str, Option<Color32>)> = WeekStart::ALL
                .iter()
                .map(|day| (day.label(), None))
                .collect();
            ui.allocate_ui_with_layout(
                vec2(220.0, CONTROL_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if let Some(index) = widgets::segmented(
                        ui,
                        tokens,
                        "settings-week-start",
                        &week_start_options,
                        week_start_selected,
                    ) {
                        prefs.week_start = WeekStart::ALL[index].preference().to_owned();
                    }
                },
            );

            ui.add_space(SPACE_4);
            toggle_row(
                ui,
                tokens,
                "Use absolute due dates",
                "Always show Dec 8 instead of Today/Tomorrow.",
                &mut prefs.absolute_dates,
            );
        },
    );
}

fn app_lock(
    ui: &mut Ui,
    tokens: &Tokens,
    prefs: &mut Preferences,
    draft: &mut AppLockDraft,
    preferences_path: Option<&Path>,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "App lock",
        "Deter casual access with a passcode that stays on this device.",
        |ui| {
            let configured = prefs.has_app_lock_passcode();
            let active = prefs.app_lock_active();

            // Turning the lock off removes the passcode, so it always asks
            // first. Turning it on is immediate once a passcode exists.
            let mut switch_on = active;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 60.0).max(160.0));
                    ui.label(
                        RichText::new("Enable app lock")
                            .font(fonts::medium(12.5))
                            .color(tokens.text),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(
                            "Cover the workspace with a passcode screen on startup or after idle time.",
                        )
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(configured, |ui| {
                        let response =
                            widgets::switch(ui, tokens, "Turn on app lock", &mut switch_on);
                        if response.clicked() {
                            if switch_on {
                                prefs.app_lock_enabled = true;
                                draft.disable_confirm = false;
                                draft.notice = None;
                            } else {
                                draft.disable_confirm = true;
                            }
                        }
                    });
                });
            });
            if !configured {
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new("Set a passcode below to turn on the lock.")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
            }

            ui.add_space(SPACE_4);
            if configured && !draft.editing {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                    ui.painter()
                        .circle_filled(dot.center(), 3.5, tokens.success);
                    ui.label(
                        RichText::new("Passcode set")
                            .font(fonts::medium(12.0))
                            .color(tokens.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(
                            ui,
                            tokens,
                            "Change passcode",
                            ButtonStyle::Secondary,
                            false,
                        )
                        .clicked()
                        {
                            draft.editing = true;
                            draft.error = None;
                            draft.notice = None;
                            draft.disable_confirm = false;
                        }
                    });
                });
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(
                        "The passcode itself is never stored. Preferences keep a random salt and a SHA-256 hash.",
                    )
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
                );
            }

            if !configured || draft.editing {
                setting_label(
                    ui,
                    tokens,
                    "New passcode",
                    "Use at least 4 characters. Spaces count and are case-sensitive.",
                );
                ui.add_space(SPACE_2);
                let passcode_response = ui
                    .add(
                        TextEdit::singleline(&mut draft.passcode)
                            .password(true)
                            .font(fonts::regular(13.0))
                            .hint_text("At least 4 characters")
                            .margin(Margin::symmetric(10, 8))
                            .desired_width(260.0)
                            .id_salt("app-lock-passcode"),
                    )
                    .accessible_name("New app lock passcode");
                ui.add_space(SPACE_3);
                setting_label(ui, tokens, "Confirm passcode", "");
                ui.add_space(SPACE_2);
                let confirm_response = ui
                    .add(
                        TextEdit::singleline(&mut draft.confirm)
                            .password(true)
                            .font(fonts::regular(13.0))
                            .hint_text("Type it again")
                            .margin(Margin::symmetric(10, 8))
                            .desired_width(260.0)
                            .id_salt("app-lock-confirm"),
                    )
                    .accessible_name("Confirm app lock passcode");
                if passcode_response.changed() || confirm_response.changed() {
                    draft.error = None;
                    draft.notice = None;
                }

                let too_short = !draft.passcode.is_empty()
                    && draft.passcode.chars().count() < crate::app_lock::MIN_PASSCODE_CHARS;
                let mismatch = !draft.confirm.is_empty() && draft.passcode != draft.confirm;
                if too_short {
                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new("Use at least 4 characters.")
                            .font(fonts::regular(10.5))
                            .color(tokens.danger),
                    );
                } else if mismatch {
                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new("The two passcodes don't match.")
                            .font(fonts::regular(10.5))
                            .color(tokens.danger),
                    );
                } else if let Some(error) = draft.error.as_deref() {
                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new(error)
                            .font(fonts::regular(10.5))
                            .color(tokens.danger),
                    );
                }

                ui.add_space(SPACE_3);
                ui.horizontal(|ui| {
                    let label = if configured {
                        "Change passcode"
                    } else {
                        "Set passcode"
                    };
                    if widgets::button(ui, tokens, label, ButtonStyle::Primary, false).clicked() {
                        if draft.passcode.chars().count() < crate::app_lock::MIN_PASSCODE_CHARS {
                            draft.error = Some("Use at least 4 characters.".to_owned());
                        } else if draft.passcode != draft.confirm {
                            draft.error = Some("The two passcodes don't match.".to_owned());
                        } else if prefs.set_app_lock_passcode(&draft.passcode) {
                            draft.passcode.clear();
                            draft.confirm.clear();
                            draft.editing = false;
                            draft.error = None;
                            draft.disable_confirm = false;
                            draft.notice = Some(
                                "Passcode set. The app lock is on and can be used now.".to_owned(),
                            );
                        }
                    }
                    if configured
                        && widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                            .clicked()
                    {
                        draft.editing = false;
                        draft.passcode.clear();
                        draft.confirm.clear();
                        draft.error = None;
                    }
                });
            }

            if let Some(notice) = draft.notice.as_deref() {
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new(notice)
                        .font(fonts::regular(11.0))
                        .color(tokens.success),
                );
            }

            ui.add_space(SPACE_4);
            ui.add_enabled_ui(active, |ui| {
                toggle_row(
                    ui,
                    tokens,
                    "Lock on startup",
                    "Show the lock screen whenever Maham opens.",
                    &mut prefs.app_lock_on_startup,
                );
                ui.add_space(SPACE_3);
                setting_label(
                    ui,
                    tokens,
                    "Lock after inactivity",
                    "Show the lock screen after this long without keyboard or pointer input. Open dialogs are covered too, so they cannot postpone the lock.",
                );
                ui.add_space(SPACE_2);
                let combo = ComboBox::from_id_salt("settings-app-lock-idle")
                    .selected_text(idle_minutes_label(prefs.app_lock_idle_minutes))
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for minutes in APP_LOCK_IDLE_OPTIONS {
                            if ui
                                .selectable_label(
                                    prefs.app_lock_idle_minutes == minutes,
                                    idle_minutes_label(minutes),
                                )
                                .clicked()
                            {
                                prefs.app_lock_idle_minutes = minutes;
                            }
                        }
                    });
                combo.response.accessible_name("Lock after inactivity");
            });
            if !active {
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new("Turn on the app lock to use startup and inactivity options.")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
            }

            ui.add_space(SPACE_4);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(active, |ui| {
                    if widgets::button(ui, tokens, "Lock now", ButtonStyle::Secondary, false)
                        .clicked()
                    {
                        *action = Some(SettingsAction::LockNow);
                    }
                });
            });

            if configured {
                ui.add_space(SPACE_3);
                if draft.disable_confirm {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Turn off the app lock and remove the saved passcode?")
                                .font(fonts::regular(11.5))
                                .color(tokens.danger),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(
                                ui,
                                tokens,
                                "Turn off app lock",
                                ButtonStyle::Danger,
                                false,
                            )
                            .clicked()
                            {
                                prefs.clear_app_lock();
                                draft.disable_confirm = false;
                                draft.editing = false;
                                draft.passcode.clear();
                                draft.confirm.clear();
                                draft.error = None;
                                draft.notice = Some(
                                    "App lock turned off. The passcode was removed.".to_owned(),
                                );
                            }
                            if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                                .clicked()
                            {
                                draft.disable_confirm = false;
                            }
                        });
                    });
                } else if widgets::button(
                    ui,
                    tokens,
                    "Turn off app lock",
                    ButtonStyle::Ghost,
                    false,
                )
                .clicked()
                {
                    draft.disable_confirm = true;
                    draft.notice = None;
                }
            }

            ui.add_space(SPACE_4);
            Frame::NONE
                .fill(tokens.panel_alt)
                .corner_radius(CornerRadius::same(RADIUS_SM))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("A local screen, not file encryption")
                            .font(fonts::medium(12.0))
                            .color(tokens.text),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(
                            "The app lock hides the workspace until the passcode is entered. It does not encrypt your Markdown files, so anyone with access to the workspace folder can still read them.",
                        )
                        .font(fonts::regular(11.0))
                        .color(tokens.text_muted),
                    );
                    ui.add_space(SPACE_3);
                    ui.label(
                        RichText::new("Forgot your passcode?")
                            .font(fonts::medium(11.5))
                            .color(tokens.text),
                    );
                    ui.add_space(2.0);
                    match preferences_path {
                        Some(path) => {
                            ui.label(
                                RichText::new(
                                    "Quit Maham, then remove app_lock_enabled, app_lock_hash, app_lock_salt, app_lock_idle_minutes, and app_lock_on_startup from this file:",
                                )
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                            );
                            ui.add_space(2.0);
                            ui.add(
                                Label::new(
                                    RichText::new(display_local_path(path))
                                        .font(fonts::mono(10.5))
                                        .color(tokens.text),
                                )
                                .wrap(),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(
                                    "The app deliberately has no passcode reset or bypass screen.",
                                )
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                            );
                        }
                        None => {
                            ui.label(
                                RichText::new(
                                    "This build does not keep a preferences file, so closing the app clears the lock. The desktop app stores preferences in preferences.json next to workspace.txt; remove the app_lock keys there if a passcode is lost.",
                                )
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                            );
                        }
                    }
                });
        },
    );
}

const APP_LOCK_IDLE_OPTIONS: [u32; 5] = [0, 5, 15, 30, 60];

fn idle_minutes_label(minutes: u32) -> String {
    match minutes {
        0 => "Off".to_owned(),
        1 => "1 minute".to_owned(),
        _ => format!("{minutes} minutes"),
    }
}

fn keyboard_shortcuts(
    ui: &mut Ui,
    tokens: &Tokens,
    prefs: &mut Preferences,
    capture: &mut Option<ShortcutAction>,
    warning: &mut Option<String>,
    reset_confirm: &mut bool,
) -> egui::Response {
    // Bindings write into preferences as soon as they change. The existing
    // preference sync persists them, so there is no Save button to forget.
    let os = ui.ctx().os();
    section(
        ui,
        tokens,
        "Keyboard shortcuts",
        "Click a shortcut, then press the keys you want. A combination already used by another action is not saved. Esc cancels and Backspace clears a binding.",
        |ui| {
            handle_shortcut_capture(ui, prefs, capture, warning, os);

            Grid::new("settings-shortcuts")
                .num_columns(3)
                .spacing([SPACE_4, SPACE_2])
                .show(ui, |ui| {
                    for action in ShortcutAction::ALL {
                        ui.label(
                            RichText::new(action.label())
                                .font(fonts::medium(12.5))
                                .color(tokens.text),
                        );

                        ui.vertical(|ui| {
                            let capturing = *capture == Some(action);
                            let current = shortcuts::primary_binding(action, &prefs.shortcuts);
                            let label = if capturing {
                                "Press keys…".to_owned()
                            } else {
                                current
                                    .map(|binding| binding.display_for(os))
                                    .unwrap_or_else(|| "Unassigned".to_owned())
                            };
                            let response = widgets::button(
                                ui,
                                tokens,
                                &label,
                                if capturing {
                                    ButtonStyle::Primary
                                } else {
                                    ButtonStyle::Secondary
                                },
                                false,
                            )
                            .accessible_name(format!("Shortcut for {}", action.label()));
                            if response.clicked() {
                                if capturing {
                                    *capture = None;
                                } else {
                                    *capture = Some(action);
                                }
                                *warning = None;
                                *reset_confirm = false;
                            }

                            let aliases = shortcuts::alias_bindings(action, &prefs.shortcuts);
                            if !aliases.is_empty() {
                                let names = aliases
                                    .into_iter()
                                    .map(|binding| binding.display_for(os))
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                ui.label(
                                    RichText::new(format!("Also {names}"))
                                        .font(fonts::regular(10.5))
                                        .color(tokens.text_faint),
                                );
                            }
                        });

                        let overridden = prefs.shortcuts.contains_key(action.id());
                        let reset = ui
                            .add_enabled_ui(overridden, |ui| {
                                widgets::button(ui, tokens, "Reset", ButtonStyle::Ghost, false)
                            })
                            .inner
                            .accessible_name(format!("Reset {}", action.label()));
                        if reset.clicked() && overridden {
                            prefs.shortcuts.remove(action.id());
                            if *capture == Some(action) {
                                *capture = None;
                            }
                            *warning = None;
                            *reset_confirm = false;
                        }
                        ui.end_row();
                    }
                });

            if capture.is_some() {
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new("Press keys… Esc cancels, Backspace clears to unbound.")
                        .font(fonts::regular(10.5))
                        .color(tokens.text_muted),
                );
            }
            if let Some(warning) = warning.as_deref() {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(warning)
                        .font(fonts::regular(11.0))
                        .color(tokens.danger),
                );
            }

            ui.add_space(SPACE_4);
            if *reset_confirm {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Reset every shortcut to its default?")
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                    );
                    if widgets::button(ui, tokens, "Reset all", ButtonStyle::Primary, false)
                        .clicked()
                    {
                        prefs.shortcuts.clear();
                        *capture = None;
                        *warning = None;
                        *reset_confirm = false;
                    }
                    if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        *reset_confirm = false;
                    }
                });
            } else if widgets::button(ui, tokens, "Reset all", ButtonStyle::Secondary, false)
                .clicked()
            {
                *reset_confirm = true;
                *warning = None;
            }
        },
    )
}

/// Reads the next key combination while a row is capturing.
///
/// A duplicate is reported below the table and leaves the current binding in
/// place, so nothing invalid is written to preferences.
fn handle_shortcut_capture(
    ui: &mut Ui,
    prefs: &mut Preferences,
    capture: &mut Option<ShortcutAction>,
    warning: &mut Option<String>,
    os: OperatingSystem,
) {
    let Some(action) = *capture else {
        return;
    };

    let mut cancel = false;
    let mut clear = false;
    let mut chosen = None;
    let mut unsupported = false;
    ui.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::Escape) {
            cancel = true;
            return;
        }
        if input.consume_key(Modifiers::NONE, Key::Backspace) {
            clear = true;
            return;
        }
        input.events.retain(|event| {
            if let Event::Key {
                key,
                modifiers,
                pressed: true,
                ..
            } = event
            {
                match Binding::from_egui(*key, *modifiers) {
                    Some(binding) => {
                        if chosen.is_none() {
                            chosen = Some(binding);
                        }
                    }
                    None => unsupported = true,
                }
                false
            } else {
                true
            }
        });
    });

    if cancel {
        *capture = None;
        *warning = None;
        return;
    }
    if clear {
        set_shortcut(prefs, action, None);
        *capture = None;
        *warning = None;
        return;
    }
    let Some(binding) = chosen else {
        if unsupported {
            *warning = Some("Use a letter, digit, F1–F12, comma, slash, or bracket.".to_owned());
        }
        return;
    };
    if let Some(other) = shortcuts::conflict(action, binding, &prefs.shortcuts) {
        *warning = Some(format!(
            "{} is already used by {}.",
            binding.display_for(os),
            other.label()
        ));
        return;
    }

    set_shortcut(prefs, action, Some(binding));
    *capture = None;
    *warning = None;
}

/// Stores an override, or removes one when the chosen binding is the default.
fn set_shortcut(prefs: &mut Preferences, action: ShortcutAction, binding: Option<Binding>) {
    match binding {
        Some(binding) if Some(binding) == action.primary_default() => {
            prefs.shortcuts.remove(action.id());
        }
        Some(binding) => {
            prefs
                .shortcuts
                .insert(action.id().to_owned(), binding.canonical());
        }
        None => {
            prefs
                .shortcuts
                .insert(action.id().to_owned(), String::new());
        }
    }
}

fn date_time(ui: &mut Ui, tokens: &Tokens, prefs: &mut Preferences) {
    section(
        ui,
        tokens,
        "Date & time",
        "How dates, clock times, time zones, and currency are shown.",
        |ui| {
            setting_label(
                ui,
                tokens,
                "Date format",
                "Used by due dates, the task panel, and date pickers.",
            );
            ui.add_space(SPACE_2);
            let current_date = DateFormat::from_preference(&prefs.date_format);
            let date_selected = DateFormat::ALL
                .iter()
                .position(|option| *option == current_date);
            let date_options: Vec<(&str, Option<Color32>)> = DateFormat::ALL
                .iter()
                .map(|format| (format.example(), None))
                .collect();
            ui.allocate_ui_with_layout(
                vec2(480.0, CONTROL_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if let Some(index) = widgets::segmented(
                        ui,
                        tokens,
                        "settings-date-format",
                        &date_options,
                        date_selected,
                    ) {
                        prefs.date_format = DateFormat::ALL[index].preference().to_owned();
                    }
                },
            );

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Time format",
                "Used by time entries and the timesheet.",
            );
            ui.add_space(SPACE_2);
            let current_time = TimeFormat::from_preference(&prefs.time_format);
            let time_selected = TimeFormat::ALL
                .iter()
                .position(|option| *option == current_time);
            let time_options: Vec<(&str, Option<Color32>)> = TimeFormat::ALL
                .iter()
                .map(|format| {
                    (
                        match format {
                            TimeFormat::H12 => "12-hour · 3:05 PM",
                            TimeFormat::H24 => "24-hour · 15:05",
                        },
                        None,
                    )
                })
                .collect();
            ui.allocate_ui_with_layout(
                vec2(340.0, CONTROL_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if let Some(index) = widgets::segmented(
                        ui,
                        tokens,
                        "settings-time-format",
                        &time_options,
                        time_selected,
                    ) {
                        prefs.time_format = TimeFormat::ALL[index].preference().to_owned();
                    }
                },
            );

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Time zone",
                "Clock times use fixed offsets for the curated zones, so no daylight-saving rules are invented. Local follows your system clock.",
            );
            ui.add_space(SPACE_2);
            let current_zone = TimeZone::from_preference(&prefs.timezone);
            let mut zone = current_zone;
            ui.horizontal(|ui| {
                let combo = ComboBox::from_id_salt("settings-timezone")
                    .selected_text(zone.label())
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        for option in TimeZone::ALL {
                            ui.selectable_value(&mut zone, option, option.label());
                        }
                    });
                combo.response.accessible_name("Time zone");
                ui.add_space(SPACE_3);
                ui.label(
                    RichText::new(format!(
                        "Your local zone is {}",
                        formats::local_zone_label()
                    ))
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
                );
            });
            if zone != current_zone {
                prefs.timezone = zone.preference().to_owned();
            }

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Currency",
                "Used by currency fields, goal targets, and billable time.",
            );
            ui.add_space(SPACE_2);
            let current_currency = Currency::from_preference(&prefs.currency);
            let currency_selected = Currency::ALL
                .iter()
                .position(|option| *option == current_currency);
            let currency_options: Vec<(&str, Option<Color32>)> = Currency::ALL
                .iter()
                .map(|currency| (currency.code(), None))
                .collect();
            ui.allocate_ui_with_layout(
                vec2(480.0, CONTROL_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if let Some(index) = widgets::segmented(
                        ui,
                        tokens,
                        "settings-currency",
                        &currency_options,
                        currency_selected,
                    ) {
                        prefs.currency = Currency::ALL[index].preference().to_owned();
                    }
                },
            );

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Billable rate",
                "Applied to billable time entries on the dashboard time card. Set it to zero to hide the amount.",
            );
            ui.add_space(SPACE_2);
            let mut rate = prefs.billable_rate;
            let response = ui.add(
                egui::DragValue::new(&mut rate)
                    .speed(1.0)
                    .range(0.0..=10_000.0)
                    .fixed_decimals(current_currency.decimals())
                    .prefix(format!("{} ", current_currency.symbol()))
                    .suffix("/h"),
            );
            let changed = response.changed();
            response.accessible_name("Billable rate");
            if changed {
                prefs.billable_rate = rate;
            }
        },
    );
}

fn tasks(ui: &mut Ui, tokens: &Tokens, prefs: &mut Preferences) {
    section(
        ui,
        tokens,
        "Tasks",
        "Defaults for creating and browsing tasks.",
        |ui| {
            setting_label(ui, tokens, "Opening view", "The layout Maham opens with.");
            ui.add_space(SPACE_2);
            let view_selected = if prefs.board_view { 1 } else { 0 };
            ui.allocate_ui_with_layout(
                vec2(220.0, CONTROL_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if let Some(index) = widgets::segmented(
                        ui,
                        tokens,
                        "settings-view",
                        &[("List", None), ("Board", None)],
                        Some(view_selected),
                    ) {
                        prefs.board_view = index == 1;
                    }
                },
            );

            ui.add_space(SPACE_4);
            toggle_row(
                ui,
                tokens,
                "Group completed tasks",
                "Show completed work under a separate heading in the list.",
                &mut prefs.group_completed,
            );

            ui.add_space(SPACE_3);
            toggle_row(
                ui,
                tokens,
                "Use the current list for new tasks",
                "New tasks go into the list you are viewing instead of the inbox.",
                &mut prefs.new_tasks_in_current_list,
            );
        },
    );
}

fn notifications(
    ui: &mut Ui,
    tokens: &Tokens,
    prefs: &mut Preferences,
    quiet_start_draft: &mut Option<String>,
    quiet_end_draft: &mut Option<String>,
) {
    section(
        ui,
        tokens,
        "Notifications",
        "Choose what appears in your Inbox. Maham is local: nothing is sent by email or push; desktop alerts only appear while Maham is open.",
        |ui| {
            toggle_row(
                ui,
                tokens,
                "In-app notifications",
                "Show task activity in the Inbox and count unread updates.",
                &mut prefs.notify_inapp,
            );
            ui.add_space(SPACE_3);
            ui.add_enabled_ui(prefs.notify_inapp, |ui| {
                toggle_row(
                    ui,
                    tokens,
                    "Assignments",
                    "When a task is assigned or unassigned.",
                    &mut prefs.notify_assignments,
                );
                ui.add_space(SPACE_3);
                toggle_row(
                    ui,
                    tokens,
                    "Comments",
                    "When someone comments on a task.",
                    &mut prefs.notify_comments,
                );
                ui.add_space(SPACE_3);
                toggle_row(
                    ui,
                    tokens,
                    "Status changes",
                    "When a task moves to another status.",
                    &mut prefs.notify_status_changes,
                );
                ui.add_space(SPACE_3);
                toggle_row(
                    ui,
                    tokens,
                    "Due soon",
                    "Due date and reminder changes.",
                    &mut prefs.notify_due_soon,
                );
                ui.add_space(SPACE_3);
                toggle_row(
                    ui,
                    tokens,
                    "Only comments that mention me",
                    "Hide comments unless they include @ followed by your profile name.",
                    &mut prefs.notify_only_mentions,
                );
            });
            if !prefs.notify_inapp {
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new(
                        "Event filters stay visible but have no effect until in-app notifications are on.",
                    )
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
                );
            }

            ui.add_space(SPACE_4);
            toggle_row(
                ui,
                tokens,
                "Desktop alerts",
                "Also show reminder alerts as native system notifications while Maham is open.",
                &mut prefs.notify_desktop,
            );

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Focus mode",
                "Mute reminder alerts for a while. Mentions still highlight in the Inbox, and muted alerts are kept in the notification log.",
            );
            ui.add_space(SPACE_2);
            let now_ms = chrono::Utc::now().timestamp_millis();
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, "Focus for 1 hour", ButtonStyle::Secondary, false)
                    .accessible_name("Focus mode for 1 hour")
                    .clicked()
                {
                    prefs.focus_until_ms = now_ms + 60 * 60 * 1000;
                }
                if widgets::button(ui, tokens, "Focus for 4 hours", ButtonStyle::Secondary, false)
                    .accessible_name("Focus mode for 4 hours")
                    .clicked()
                {
                    prefs.focus_until_ms = now_ms + 4 * 60 * 60 * 1000;
                }
                if prefs.focus_until_ms > 0 {
                    if widgets::button(ui, tokens, "Turn off focus", ButtonStyle::Ghost, false)
                        .accessible_name("Turn off focus mode")
                        .clicked()
                    {
                        prefs.focus_until_ms = 0;
                    }
                }
            });
            if prefs.focus_active_at(now_ms) {
                ui.add_space(SPACE_1);
                let until = chrono::DateTime::from_timestamp_millis(prefs.focus_until_ms)
                    .map(|time| time.with_timezone(&Local).format("%H:%M").to_string())
                    .unwrap_or_default();
                ui.label(
                    RichText::new(format!("Focus mode is on until {until}"))
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
            }

            ui.add_space(SPACE_4);
            let quiet_was_enabled = prefs.quiet_hours_enabled;
            toggle_row(
                ui,
                tokens,
                "Quiet hours",
                "Pause unread emphasis during a daily window. Updates are still collected.",
                &mut prefs.quiet_hours_enabled,
            );
            if quiet_was_enabled != prefs.quiet_hours_enabled || !prefs.quiet_hours_enabled {
                *quiet_start_draft = None;
                *quiet_end_draft = None;
            }
            ui.add_space(SPACE_3);
            ui.add_enabled_ui(prefs.quiet_hours_enabled, |ui| {
                ui.horizontal_top(|ui| {
                    quiet_time_field(
                        ui,
                        tokens,
                        "Start",
                        "Quiet hours start",
                        prefs,
                        quiet_start_draft,
                        true,
                    );
                    ui.add_space(SPACE_4);
                    quiet_time_field(
                        ui,
                        tokens,
                        "End",
                        "Quiet hours end",
                        prefs,
                        quiet_end_draft,
                        false,
                    );
                });
            });
            ui.add_space(SPACE_2);
            ui.label(
                RichText::new(
                    "Uses your computer's local time. Windows wrap across midnight, and quiet hours only pause unread emphasis; they never hide or delay updates.",
                )
                .font(fonts::regular(11.0))
                .color(tokens.text_faint),
            );
        },
    );
}

fn quiet_time_field(
    ui: &mut Ui,
    tokens: &Tokens,
    title: &str,
    accessible_name: &str,
    prefs: &mut Preferences,
    draft: &mut Option<String>,
    start: bool,
) {
    let had_draft = draft.is_some();
    let mut value = draft.take().unwrap_or_else(|| {
        if start {
            prefs.quiet_start.clone()
        } else {
            prefs.quiet_end.clone()
        }
    });
    ui.vertical(|ui| {
        ui.label(
            RichText::new(title)
                .font(fonts::medium(11.5))
                .color(tokens.text_muted),
        );
        ui.add_space(SPACE_1);
        let response = ui
            .add(
                TextEdit::singleline(&mut value)
                    .font(fonts::mono(12.5))
                    .hint_text(if start {
                        DEFAULT_QUIET_START
                    } else {
                        DEFAULT_QUIET_END
                    })
                    .margin(Margin::symmetric(10, 6))
                    .desired_width(88.0)
                    .id_salt(accessible_name),
            )
            .accessible_name(accessible_name);
        if response.lost_focus() {
            let normalized = normalize_clock_time(&value).unwrap_or_else(|| {
                if start {
                    default_quiet_start()
                } else {
                    default_quiet_end()
                }
            });
            value = normalized.clone();
            if start {
                prefs.quiet_start = normalized;
            } else {
                prefs.quiet_end = normalized;
            }
        } else if response.changed() || had_draft || response.has_focus() {
            *draft = Some(value.clone());
        }
        if normalize_clock_time(&value).is_none() {
            ui.add_space(2.0);
            ui.label(
                RichText::new("Use HH:MM, like 22:00.")
                    .font(fonts::regular(10.5))
                    .color(tokens.danger),
            );
        }
    });
}

fn task_types(ui: &mut Ui, tokens: &Tokens, engine: &Engine, action: &mut Option<SettingsAction>) {
    section(
        ui,
        tokens,
        "Task types",
        "Group work as tasks, bugs, features, ideas, or types of your own.",
        |ui| {
            if !engine.has_workspace() {
                ui.label(
                    RichText::new("Open a workspace to manage task types.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
                return;
            }
            for task_type in &engine.config().task_types {
                let count = engine
                    .tasks()
                    .iter()
                    .filter(|task| task.task_type.eq_ignore_ascii_case(&task_type.id))
                    .count();
                let color = crate::theme::parse_color(&task_type.color).unwrap_or(tokens.accent);
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    ui.painter().rect_filled(
                        icon_rect,
                        CornerRadius::same(5),
                        Tokens::with_alpha(color, 34),
                    );
                    widgets::paint_icon(
                        ui.painter(),
                        icon_rect.shrink(4.0),
                        widgets::task_type_icon(&task_type.icon),
                        color,
                        tokens.panel_alt,
                    );
                    ui.label(
                        RichText::new(&task_type.name)
                            .font(fonts::medium(12.5))
                            .color(tokens.text),
                    );
                    if task_type.id == "task" {
                        ui.label(
                            RichText::new("Default")
                                .font(fonts::medium(9.5))
                                .color(tokens.text_faint),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(match count {
                                0 => "No tasks".to_owned(),
                                1 => "1 task".to_owned(),
                                count => format!("{count} tasks"),
                            })
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                        );
                    });
                });
                ui.add_space(SPACE_2);
            }
            ui.add_space(SPACE_1);
            if widgets::button(
                ui,
                tokens,
                "Manage task types",
                ButtonStyle::Secondary,
                false,
            )
            .clicked()
            {
                *action = Some(SettingsAction::OpenTaskTypeManager);
            }
        },
    );
}

fn tags(ui: &mut Ui, tokens: &Tokens, engine: &Engine, action: &mut Option<SettingsAction>) {
    section(
        ui,
        tokens,
        "Tags",
        "Tags are plain text stored on each task. Rename, merge, or remove one without hunting through files.",
        |ui| {
            if !engine.has_workspace() {
                ui.label(
                    RichText::new("Open a workspace to manage tags.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
                return;
            }
            let tags = engine.tag_usage();
            if tags.is_empty() {
                ui.label(
                    RichText::new(
                        "No tags yet. Add tags from a task's Tags field, then rename or merge them here.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
                );
            } else {
                for (tag, count) in tags {
                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        ui.painter().rect_filled(
                            icon_rect,
                            CornerRadius::same(5),
                            Tokens::with_alpha(tokens.accent, 30),
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            icon_rect.shrink(3.5),
                            Icon::Tag,
                            tokens.accent,
                            tokens.panel_alt,
                        );
                        ui.label(
                            RichText::new(format!("#{tag}"))
                                .font(fonts::medium(12.0))
                                .color(tokens.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(match count {
                                    0 => "No tasks".to_owned(),
                                    1 => "1 task".to_owned(),
                                    count => format!("{count} tasks"),
                                })
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                            );
                        });
                    });
                    ui.add_space(SPACE_1);
                }
            }
            ui.add_space(SPACE_2);
            if widgets::button(ui, tokens, "Manage tags", ButtonStyle::Secondary, false).clicked() {
                *action = Some(SettingsAction::OpenTagManager);
            }
        },
    );
}

fn task_templates(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Task templates",
        "Reusable blueprints saved from a task's menu.",
        |ui| {
            let templates = &engine.config().task_templates;
            if templates.is_empty() {
                ui.label(
                    RichText::new("No templates yet. Save one from a task's More menu.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
                return;
            }
            for template in templates {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&template.name)
                                .font(fonts::medium(12.0))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} · {} tag{} · {} checklist{}",
                                template.title,
                                template.tags.len(),
                                if template.tags.len() == 1 { "" } else { "s" },
                                template.checklists.len(),
                                if template.checklists.len() == 1 {
                                    ""
                                } else {
                                    "s"
                                }
                            ))
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(
                            ui,
                            tokens,
                            Icon::Trash,
                            &format!("Delete template {}", template.name),
                            false,
                            22.0,
                        )
                        .clicked()
                        {
                            *action = Some(SettingsAction::DeleteTaskTemplate(template.id.clone()));
                        }
                    });
                });
                ui.add_space(SPACE_2);
            }
        },
    );
}

fn list_templates(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "List templates",
        "Snapshot a list's tasks and subtasks, then recreate it anywhere.",
        |ui| {
            if widgets::button(
                ui,
                tokens,
                "Save a list as template",
                ButtonStyle::Ghost,
                false,
            )
            .clicked()
            {
                *action = Some(SettingsAction::OpenSaveListTemplate);
            }
            ui.add_space(SPACE_2);
            let templates = &engine.config().list_templates;
            if templates.is_empty() {
                ui.label(
                    RichText::new("No list templates yet.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
                return;
            }
            for template in templates {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&template.name)
                                .font(fonts::medium(12.0))
                                .color(tokens.text),
                        );
                        let details = if template.description.is_empty() {
                            format!("{} tasks", template.task_count())
                        } else {
                            format!("{} · {} tasks", template.description, template.task_count())
                        };
                        ui.label(
                            RichText::new(details)
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(
                            ui,
                            tokens,
                            Icon::Trash,
                            &format!("Delete list template {}", template.name),
                            false,
                            22.0,
                        )
                        .clicked()
                        {
                            *action = Some(SettingsAction::DeleteListTemplate(template.id.clone()));
                        }
                        if widgets::button(ui, tokens, "Use", ButtonStyle::Ghost, false).clicked() {
                            *action =
                                Some(SettingsAction::OpenUseListTemplate(template.id.clone()));
                        }
                    });
                });
                ui.add_space(SPACE_2);
            }
        },
    );
}

fn folder_templates(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Folder templates",
        "Snapshot a folder's lists and tasks, then recreate the folder in a space.",
        |ui| {
            if widgets::button(
                ui,
                tokens,
                "Save a folder as template",
                ButtonStyle::Ghost,
                false,
            )
            .clicked()
            {
                *action = Some(SettingsAction::OpenSaveFolderTemplate);
            }
            ui.add_space(SPACE_2);
            let templates = &engine.config().folder_templates;
            if templates.is_empty() {
                ui.label(
                    RichText::new("No folder templates yet.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
                return;
            }
            for template in templates {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&template.name)
                                .font(fonts::medium(12.0))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} list{} · {} tasks",
                                template.lists.len(),
                                if template.lists.len() == 1 { "" } else { "s" },
                                template.task_count()
                            ))
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(
                            ui,
                            tokens,
                            Icon::Trash,
                            &format!("Delete folder template {}", template.name),
                            false,
                            22.0,
                        )
                        .clicked()
                        {
                            *action =
                                Some(SettingsAction::DeleteFolderTemplate(template.id.clone()));
                        }
                        if widgets::button(ui, tokens, "Use", ButtonStyle::Ghost, false).clicked() {
                            *action =
                                Some(SettingsAction::OpenUseFolderTemplate(template.id.clone()));
                        }
                    });
                });
                ui.add_space(SPACE_2);
            }
        },
    );
}

fn space_templates(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Space templates",
        "Snapshot a space's statuses, folders, lists, and tasks.",
        |ui| {
            if widgets::button(
                ui,
                tokens,
                "Save a space as template",
                ButtonStyle::Ghost,
                false,
            )
            .clicked()
            {
                *action = Some(SettingsAction::OpenSaveSpaceTemplate);
            }
            ui.add_space(SPACE_2);
            let templates = &engine.config().space_templates;
            if templates.is_empty() {
                ui.label(
                    RichText::new("No space templates yet.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
                return;
            }
            for template in templates {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&template.name)
                                .font(fonts::medium(12.0))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} list{} · {} folder{} · {} tasks",
                                template.list_count(),
                                if template.list_count() == 1 { "" } else { "s" },
                                template.folders.len(),
                                if template.folders.len() == 1 { "" } else { "s" },
                                template.task_count()
                            ))
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(
                            ui,
                            tokens,
                            Icon::Trash,
                            &format!("Delete space template {}", template.name),
                            false,
                            22.0,
                        )
                        .clicked()
                        {
                            *action =
                                Some(SettingsAction::DeleteSpaceTemplate(template.id.clone()));
                        }
                        if widgets::button(ui, tokens, "Use", ButtonStyle::Ghost, false).clicked() {
                            *action =
                                Some(SettingsAction::OpenUseSpaceTemplate(template.id.clone()));
                        }
                    });
                });
                ui.add_space(SPACE_2);
            }
        },
    );
}

fn trash(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    confirm_delete: &mut Option<String>,
    confirm_empty: &mut bool,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Trash",
        "Deleted tasks and Docs wait here until you restore them or delete them permanently.",
        |ui| {
            if !engine.has_workspace() {
                ui.label(
                    RichText::new("Open a workspace to use the trash.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
                return;
            }

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Keep trashed items for")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
                for (label, days) in [
                    ("Never", None),
                    ("7 days", Some(7)),
                    ("30 days", Some(30)),
                    ("90 days", Some(90)),
                ] {
                    let selected = engine.trash_retention_days() == days;
                    if widgets::button(
                        ui,
                        tokens,
                        label,
                        if selected {
                            ButtonStyle::Primary
                        } else {
                            ButtonStyle::Ghost
                        },
                        false,
                    )
                    .accessible_name(format!("Keep trash for {label}"))
                    .clicked()
                    {
                        *action = Some(SettingsAction::SetTrashRetention(days));
                    }
                }
            });
            ui.add_space(SPACE_2);

            let entries = engine.trash_entries();
            if entries.is_empty() {
                ui.label(
                    RichText::new(
                        "Trash is empty. Tasks and Docs you delete land here so you can restore them later.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
                );
                return;
            }

            for entry in entries {
                let pending = confirm_delete.as_deref() == Some(entry.id.as_str());
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    ui.painter().rect_filled(
                        icon_rect,
                        CornerRadius::same(5),
                        Tokens::with_alpha(tokens.danger, 24),
                    );
                    widgets::paint_icon(
                        ui.painter(),
                        icon_rect.shrink(3.5),
                        Icon::Trash,
                        tokens.danger,
                        tokens.card,
                    );
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&entry.title)
                                .font(fonts::medium(12.5))
                                .color(tokens.text),
                        );
                        let kind = if entry.is_doc() { "Doc" } else { "Task" };
                        let deleted = format!(
                            "{kind} · {} · deleted {} by {}",
                            entry.list_label(),
                            relative_time(entry.deleted_at),
                            entry.deleted_by
                        );
                        ui.label(
                            RichText::new(deleted)
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                        )
                        .on_hover_text(format!("Original file: tasks/{}", entry.original_path));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(
                            ui,
                            tokens,
                            "Delete permanently",
                            ButtonStyle::Ghost,
                            false,
                        )
                        .accessible_name(format!("Delete permanently {}", entry.title))
                        .clicked()
                        {
                            *confirm_empty = false;
                            *confirm_delete = Some(entry.id.clone());
                        }
                        if widgets::button(ui, tokens, "Restore", ButtonStyle::Secondary, false)
                            .accessible_name(format!("Restore {}", entry.title))
                            .clicked()
                        {
                            *confirm_delete = None;
                            *action = Some(SettingsAction::RestoreTask(entry.id.clone()));
                        }
                    });
                });

                if pending {
                    ui.add_space(SPACE_2);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Permanently delete \"{}\"? This cannot be undone.",
                                entry.title
                            ))
                            .font(fonts::regular(11.5))
                            .color(tokens.danger),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(
                                ui,
                                tokens,
                                "Delete permanently",
                                ButtonStyle::Danger,
                                false,
                            )
                            .accessible_name(format!("Confirm permanent delete of {}", entry.title))
                            .clicked()
                            {
                                *confirm_delete = None;
                                *action = Some(SettingsAction::PurgeTask(entry.id.clone()));
                            }
                            if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                                .accessible_name(format!(
                                    "Cancel permanent delete of {}",
                                    entry.title
                                ))
                                .clicked()
                            {
                                *confirm_delete = None;
                            }
                        });
                    });
                }
                ui.add_space(SPACE_2);
            }

            ui.add_space(SPACE_1);
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, "Restore all", ButtonStyle::Secondary, false)
                    .accessible_name("Restore all trash")
                    .clicked()
                {
                    *confirm_delete = None;
                    *confirm_empty = false;
                    *action = Some(SettingsAction::RestoreAllTrash);
                }
                if widgets::button(ui, tokens, "Empty trash", ButtonStyle::Danger, false).clicked()
                {
                    *confirm_delete = None;
                    *confirm_empty = true;
                }
            });
            if *confirm_empty {
                ui.add_space(SPACE_2);
                let noun = if entries.len() == 1 { "item" } else { "items" };
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Permanently delete {} trashed {noun}? This cannot be undone.",
                            entries.len()
                        ))
                        .font(fonts::regular(11.5))
                        .color(tokens.danger),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, tokens, "Empty trash", ButtonStyle::Danger, false)
                            .accessible_name("Confirm empty trash")
                            .clicked()
                        {
                            *confirm_empty = false;
                            *action = Some(SettingsAction::EmptyTrash);
                        }
                        if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                            .accessible_name("Cancel empty trash")
                            .clicked()
                        {
                            *confirm_empty = false;
                        }
                    });
                });
            }
        },
    );
}

fn relative_time(at: DateTime<Utc>) -> String {
    let delta = Utc::now().signed_duration_since(at);
    if delta.num_seconds() < 60 {
        "just now".to_owned()
    } else if delta.num_minutes() < 60 {
        format!("{}m ago", delta.num_minutes())
    } else if delta.num_hours() < 24 {
        format!("{}h ago", delta.num_hours())
    } else if delta.num_days() < 7 {
        format!("{}d ago", delta.num_days())
    } else {
        at.with_timezone(&Local).format("%b %-d").to_string()
    }
}

/// Attachment storage totals, with cleanup for files no task or Doc references.
fn storage(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    usage: &AttachmentUsage,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Storage",
        "Attachments live in tasks/.maham/assets and stay on this device.",
        |ui| {
            let local = engine.default_backup_dir().is_some();
            if !local {
                ui.label(
                    RichText::new(
                        "Storage reporting is only available in the desktop app with a local workspace.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
                );
                return;
            }
            if usage.files == 0 {
                ui.label(
                    RichText::new(
                        "No attachments yet. Files you attach to tasks or pages appear here.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
                );
                return;
            }
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} {} · {}",
                        usage.files,
                        if usage.files == 1 { "file" } else { "files" },
                        format_size(usage.total_bytes)
                    ))
                    .font(fonts::medium(12.5))
                    .color(tokens.text),
                );
                if usage.unused_files > 0 {
                    ui.label(
                        RichText::new(format!(
                            "{} unused · {}",
                            usage.unused_files,
                            format_size(usage.unused_bytes)
                        ))
                        .font(fonts::regular(11.0))
                        .color(tokens.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(
                            ui,
                            tokens,
                            "Remove unused files",
                            ButtonStyle::Secondary,
                            false,
                        )
                        .clicked()
                        {
                            *action = Some(SettingsAction::CleanupAttachments);
                        }
                    });
                } else {
                    ui.label(
                        RichText::new("All attachments are referenced")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_muted),
                    );
                }
            });
            ui.add_space(SPACE_3);
            setting_label(
                ui,
                tokens,
                "Largest files",
                "Removing unused files only deletes assets that no task, Doc, archived page, or trashed task mentions.",
            );
            ui.add_space(SPACE_2);
            for file in &usage.largest {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&file.name)
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format_size(file.bytes))
                                .font(fonts::regular(11.0))
                                .color(tokens.text_faint),
                        );
                    });
                });
            }
        },
    );
}

fn backups_and_export(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    can_export: bool,
    panel: &mut BackupPanel,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Backups and export",
        "Keep a dated copy of the workspace, or take your tasks to another tool.",
        |ui| {
            let local = engine.default_backup_dir().is_some();
            setting_label(
                ui,
                tokens,
                "Workspace backups",
                "Each backup copies tasks/, tasks/.maham.yaml, and tasks/.maham-docs/. The trash and the local audit log are never copied, and the ten newest backups are kept.",
            );
            ui.add_space(SPACE_3);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(local, |ui| {
                    if widgets::button(ui, tokens, "Create backup now", ButtonStyle::Primary, false)
                        .clicked()
                    {
                        *action = Some(SettingsAction::CreateBackup);
                    }
                });
                if !local {
                    ui.label(
                        RichText::new(
                            "Backups are only available in the desktop app with a local workspace.",
                        )
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                    );
                }
            });

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Recent backups",
                "Newest first. Backups live in the hidden .maham-backups folder.",
            );
            ui.add_space(SPACE_2);
            if let Some(error) = panel.error.as_deref() {
                ui.label(
                    RichText::new(format!("Could not read backups: {error}"))
                        .font(fonts::regular(11.0))
                        .color(tokens.danger),
                );
            } else if panel.backups.is_empty() {
                ui.label(
                    RichText::new(
                        "No backups yet. Create one before a big cleanup or a workspace move.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
                );
            } else {
                for backup in &panel.backups {
                    let relative = backup
                        .created_at
                        .map(relative_time)
                        .unwrap_or_else(|| backup.name.clone());
                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                        ui.painter().rect_filled(
                            icon_rect,
                            CornerRadius::same(5),
                            Tokens::with_alpha(tokens.accent, 30),
                        );
                        widgets::paint_icon(
                            ui.painter(),
                            icon_rect.shrink(4.0),
                            Icon::Archive,
                            tokens.accent,
                            tokens.panel_alt,
                        );
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(relative)
                                    .font(fonts::medium(12.5))
                                    .color(tokens.text),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} · {} · {}",
                                    backup.name,
                                    task_count_label(backup.task_count),
                                    format_size(backup.size_bytes)
                                ))
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                            )
                            .on_hover_text(backup.path.display().to_string());
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(
                                ui,
                                tokens,
                                "Reveal folder",
                                ButtonStyle::Secondary,
                                false,
                            )
                            .accessible_name(format!("Reveal folder {}", backup.name))
                            .clicked()
                            {
                                *action = Some(SettingsAction::RevealBackup(backup.path.clone()));
                            }
                            if widgets::button(ui, tokens, "Restore", ButtonStyle::Ghost, false)
                                .accessible_name(format!("Restore backup {}", backup.name))
                                .clicked()
                            {
                                *action = Some(SettingsAction::RestoreBackup(backup.name.clone()));
                            }
                        });
                    });
                    ui.add_space(SPACE_2);
                }
            }

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Export tasks",
                "A CSV or JSON snapshot of every task, including custom fields. Archived tasks are included; the trash is never exported.",
            );
            ui.add_space(SPACE_2);
            let selected = ExportFormat::ALL
                .iter()
                .position(|format| *format == panel.format);
            let options: Vec<(&str, Option<Color32>)> = ExportFormat::ALL
                .iter()
                .map(|format| (format.label(), None))
                .collect();
            ui.allocate_ui_with_layout(
                vec2(220.0, CONTROL_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if let Some(index) =
                        widgets::segmented(ui, tokens, "settings-export-format", &options, selected)
                    {
                        panel.format = ExportFormat::ALL[index];
                    }
                },
            );
            ui.add_space(SPACE_3);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(can_export && local, |ui| {
                    if widgets::button(ui, tokens, "Export now", ButtonStyle::Secondary, false)
                        .clicked()
                    {
                        *action = Some(SettingsAction::ExportTasks(panel.format));
                    }
                });
                if !can_export {
                    ui.label(
                        RichText::new("Exporting to a file is only available in the desktop app.")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                } else if !local {
                    ui.label(
                        RichText::new("Open a local workspace folder to export tasks.")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                }
            });

            ui.add_space(SPACE_4);
            setting_label(
                ui,
                tokens,
                "Import tasks",
                "CSV or JSON with a Title column. Space, Folder, and List are created when missing; tasks with the same title in the same list are skipped.",
            );
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(can_export && local, |ui| {
                    if widgets::button(ui, tokens, "Import CSV", ButtonStyle::Secondary, false)
                        .accessible_name("Import tasks from CSV")
                        .clicked()
                    {
                        *action = Some(SettingsAction::ImportTasks(ImportFormat::Csv));
                    }
                    if widgets::button(ui, tokens, "Import JSON", ButtonStyle::Secondary, false)
                        .accessible_name("Import tasks from JSON")
                        .clicked()
                    {
                        *action = Some(SettingsAction::ImportTasks(ImportFormat::Json));
                    }
                });
                if !(can_export && local) {
                    ui.label(
                        RichText::new("Importing is only available in the desktop app with a local workspace.")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                }
            });
            ui.add_space(SPACE_2);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(can_export && local, |ui| {
                    if widgets::button(
                        ui,
                        tokens,
                        "Import Markdown files",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Import Markdown files")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ImportMarkdownFiles);
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Export calendar (.ics)",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Export calendar ICS")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ExportCalendarIcs);
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Import calendar (.ics)",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Import calendar ICS")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ImportCalendarIcs);
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Export workspace ZIP",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Export workspace ZIP")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ExportWorkspaceZip);
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Import Excel (.xlsx)",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Import Excel")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ImportXlsx);
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Import Todoist CSV",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Import Todoist CSV")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ImportTasksNamed("todoist".to_owned()));
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Import Trello JSON",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Import Trello JSON")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ImportTasksNamed("trello".to_owned()));
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Import Asana CSV",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Import Asana CSV")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ImportTasksNamed("asana".to_owned()));
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Import HTML docs",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Import HTML docs")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ImportHtmlDocs);
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Import Word docs",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Import Word docs")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ImportDocxFiles);
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Import workspace ZIP",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .accessible_name("Import workspace ZIP")
                    .clicked()
                    {
                        *action = Some(SettingsAction::ImportWorkspaceZip);
                    }
                });
            });
        },
    );
}

fn audit_log(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    can_save_text: bool,
    panel: &mut AuditPanel,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Audit log",
        "A local record of task and workspace changes. It is written to tasks/.maham-audit.jsonl and never leaves this workspace.",
        |ui| {
            if !engine.has_workspace() {
                ui.label(
                    RichText::new("Open a workspace to keep an audit log.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
                return;
            }
            if engine.audit_path().is_none() {
                ui.label(
                    RichText::new(
                        "This workspace has no local tasks folder, so there is no audit file to show. The desktop app keeps the log inside the workspace folder.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
                );
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new(
                        "Exporting the audit log is only available in the desktop app.",
                    )
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
                );
                return;
            }

            ui.horizontal(|ui| {
                let filter = ui
                    .add_sized(
                        vec2(250.0, CONTROL_HEIGHT),
                        TextEdit::singleline(&mut panel.filter)
                            .hint_text("Filter by command, actor, or task")
                            .font(fonts::regular(12.0)),
                    )
                    .accessible_name("Filter audit log");
                if filter.changed() {
                    panel.limit = 50;
                }
                if widgets::button(ui, tokens, "Refresh", ButtonStyle::Secondary, false).clicked()
                {
                    panel.loaded = false;
                    panel.confirm_clear = false;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(
                        ui,
                        tokens,
                        "Clear audit log",
                        ButtonStyle::Danger,
                        false,
                    )
                    .clicked()
                    {
                        panel.confirm_clear = true;
                    }
                    if can_save_text
                        && widgets::button(ui, tokens, "Export log", ButtonStyle::Secondary, false)
                            .clicked()
                    {
                        *action = Some(SettingsAction::ExportAudit);
                    }
                });
            });
            if !can_save_text {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new("Exporting the audit log is only available in the desktop app.")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
            }

            if panel.status.errors > 0 {
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new(format!(
                        "Some audit reads or writes failed ({}). Commands still ran.",
                        panel.status.errors
                    ))
                    .font(fonts::regular(11.0))
                    .color(tokens.danger),
                );
                if let Some(error) = panel.status.last_error.as_deref() {
                    ui.label(
                        RichText::new(error)
                            .font(fonts::mono(10.0))
                            .color(tokens.text_faint),
                    );
                }
            }
            if panel.status.malformed > 0 {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(format!(
                        "Skipped {} malformed audit line{}.",
                        panel.status.malformed,
                        if panel.status.malformed == 1 { "" } else { "s" }
                    ))
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
                );
            }

            ui.add_space(SPACE_3);
            if panel.entries.is_empty() {
                ui.label(
                    RichText::new(
                        "No changes recorded yet. Create or edit a task and the command will appear here.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
                );
                return;
            }

            let filter = AuditFilter::new(panel.filter.clone());
            let matching: Vec<&AuditEntry> = panel
                .entries
                .iter()
                .filter(|entry| filter.matches(entry))
                .collect();
            if matching.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "No audit entries match \"{}\".",
                        panel.filter.trim()
                    ))
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
                );
                return;
            }

            Grid::new("settings-audit-log")
                .num_columns(5)
                .striped(true)
                .spacing([SPACE_2, SPACE_1])
                .show(ui, |ui| {
                    for (label, width) in [
                        ("TIME", 100.0),
                        ("ACTOR", 84.0),
                        ("COMMAND", 112.0),
                        ("SUMMARY", 286.0),
                        ("TASK", 96.0),
                    ] {
                        audit_cell(
                            ui,
                            label,
                            width,
                            tokens.text_faint,
                            fonts::semibold(9.5),
                            None,
                        );
                    }
                    ui.end_row();

                    for entry in matching.iter().take(panel.limit) {
                        let at = entry.at.with_timezone(&Local);
                        audit_cell(
                            ui,
                            &at.format("%b %-d, %H:%M").to_string(),
                            100.0,
                            tokens.text_faint,
                            fonts::regular(10.5),
                            Some(&entry.at.to_rfc3339()),
                        );
                        audit_cell(
                            ui,
                            &entry.actor,
                            84.0,
                            tokens.text_muted,
                            fonts::regular(10.5),
                            None,
                        );
                        audit_cell(
                            ui,
                            &entry.command,
                            112.0,
                            tokens.text,
                            fonts::mono(10.0),
                            None,
                        );
                        audit_cell(
                            ui,
                            &entry.summary,
                            286.0,
                            tokens.text_muted,
                            fonts::regular(10.5),
                            Some(&entry.summary),
                        );
                        match entry.task_key.as_deref() {
                            Some(key) => match engine.task(key) {
                                Some(task) => {
                                    let response = widgets::button(
                                        ui,
                                        tokens,
                                        "Open",
                                        ButtonStyle::Ghost,
                                        false,
                                    )
                                    .accessible_name(format!("Open task {}", task.title));
                                    if response.clicked() {
                                        *action =
                                            Some(SettingsAction::OpenAuditTask(key.to_owned()));
                                    }
                                    response.on_hover_text(format!("{}\n{key}", task.title));
                                }
                                None => audit_cell(
                                    ui,
                                    "Deleted task",
                                    96.0,
                                    tokens.text_faint,
                                    fonts::regular(10.5),
                                    Some(key),
                                ),
                            },
                            None => {
                                ui.label("");
                            }
                        }
                        ui.end_row();
                    }
                });

            ui.add_space(SPACE_3);
            let shown = panel.limit.min(matching.len());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Showing {shown} of {} matching entries.",
                        matching.len()
                    ))
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
                );
                if matching.len() > panel.limit {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(
                            ui,
                            tokens,
                            "Load more",
                            ButtonStyle::Secondary,
                            false,
                        )
                        .clicked()
                        {
                            panel.limit += 50;
                        }
                    });
                }
            });

            if panel.confirm_clear {
                ui.add_space(SPACE_3);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            "Clear the local audit log? This cannot be undone, and the clear itself is not recorded.",
                        )
                        .font(fonts::regular(11.5))
                        .color(tokens.danger),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(
                            ui,
                            tokens,
                            "Clear audit log",
                            ButtonStyle::Danger,
                            false,
                        )
                        .accessible_name("Confirm clear audit log")
                        .clicked()
                        {
                            panel.confirm_clear = false;
                            *action = Some(SettingsAction::ClearAuditLog);
                        }
                        if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                            .accessible_name("Cancel clear audit log")
                            .clicked()
                        {
                            panel.confirm_clear = false;
                        }
                    });
                });
            }
        },
    );
}

fn audit_cell(
    ui: &mut Ui,
    text: &str,
    width: f32,
    color: Color32,
    font: egui::FontId,
    hover: Option<&str>,
) {
    ui.allocate_ui_with_layout(
        vec2(width, 18.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_size(vec2(width, 18.0));
            let response =
                ui.add(Label::new(RichText::new(text).font(font).color(color)).truncate());
            if let Some(hover) = hover {
                response.on_hover_text(hover);
            }
        },
    );
}

/// A local CLI example. It uses a placeholder path so screenshots and copied
/// text never leak the developer's folder layout.
const CLI_EXAMPLE: &str = "maham-cli --workspace \"path/to/workspace\" audit list --limit 20 --json\n\
maham-cli --workspace \"path/to/workspace\" tasks create --title \"Ship the release\" --list \"My Space/Projects\" --json\n\
maham-cli --workspace \"path/to/workspace\" tasks update \"My Space/Projects/ship-the-release\" --status done --json";

fn api_and_webhooks(ui: &mut Ui, tokens: &Tokens, panel: &mut AuditPanel) {
    section(
        ui,
        tokens,
        "API and webhooks",
        "There is no hosted API, no OAuth, and no webhook delivery in a local workspace. Maham does not create tokens or endpoints that would do nothing.",
        |ui| {
            ui.label(
                RichText::new(
                    "For scripts and agents, use the desktop CLI. It writes through the same engine as this app and prints stable JSON when you pass --json. The CLI currently builds from source with cargo build --release -p maham-cli.",
                )
                .font(fonts::regular(11.5))
                .color(tokens.text_muted),
            );
            ui.add_space(SPACE_2);
            Frame::NONE
                .fill(tokens.panel_alt)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(CornerRadius::same(RADIUS_SM))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        Label::new(
                            RichText::new(CLI_EXAMPLE)
                                .font(fonts::mono(10.5))
                                .color(tokens.text),
                        )
                        .wrap(),
                    );
                });
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                if widgets::button(
                    ui,
                    tokens,
                    "Copy CLI example",
                    ButtonStyle::Secondary,
                    false,
                )
                .clicked()
                {
                    ui.ctx().copy_text(CLI_EXAMPLE.to_owned());
                    panel.copied_example = true;
                }
                if panel.copied_example {
                    ui.label(
                        RichText::new("Copied to clipboard")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                }
            });
            ui.add_space(SPACE_2);
            ui.label(
                RichText::new(
                    "The audit log above is the local record of what those commands changed. Webhooks would need a background service to receive and retry deliveries; this app does not ship one, so there is no webhook form here.",
                )
                .font(fonts::regular(11.5))
                .color(tokens.text_muted),
            );
        },
    );
}

fn labs(ui: &mut Ui, tokens: &Tokens, prefs: &mut Preferences) {
    section(
        ui,
        tokens,
        "Labs",
        "Experimental features may change or be removed.",
        |ui| {
            toggle_row(
                ui,
                tokens,
                "Natural language dates",
                "Type today, tomorrow, next week, or +3d in the manual date field.",
                &mut prefs.labs_natural_language_dates,
            );
            ui.add_space(SPACE_3);
            toggle_row(
                ui,
                tokens,
                "Wide task panel",
                "Open the task inspector about 20% wider by default.",
                &mut prefs.labs_wide_task_panel,
            );
            ui.add_space(SPACE_3);
            toggle_row(
                ui,
                tokens,
                "Highlight weekends",
                "Tint Saturday and Sunday columns in the calendar week view.",
                &mut prefs.labs_highlight_weekends,
            );
            ui.add_space(SPACE_4);
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, "Reset Labs", ButtonStyle::Secondary, false)
                    .clicked()
                {
                    prefs.labs_natural_language_dates = false;
                    prefs.labs_wide_task_panel = false;
                    prefs.labs_highlight_weekends = false;
                }
                ui.label(
                    RichText::new(
                        "Turns all three experiments off. Your other settings stay as they are.",
                    )
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
                );
            });
        },
    );
}

fn task_count_label(count: usize) -> String {
    match count {
        1 => "1 task".to_owned(),
        count => format!("{count} tasks"),
    }
}

fn format_size(bytes: u64) -> String {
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

fn workspace(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    can_pick_folder: bool,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Workspace",
        "Tasks are stored as Markdown files in the folder you choose.",
        |ui| match engine.workspace() {
            Some(workspace) => {
                ui.label(
                    RichText::new(&workspace.label)
                        .font(fonts::medium(12.5))
                        .color(tokens.text),
                );
                if let Some(root) = &workspace.root {
                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new(root.display().to_string())
                            .font(fonts::mono(11.0))
                            .color(tokens.text_faint),
                    );
                }
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new(format!(
                        "{} · {} tasks · {} lists",
                        workspace.kind.label(),
                        engine.tasks().len(),
                        engine.lists().len()
                    ))
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
                );
                if !engine.integrity_issues().is_empty() {
                    ui.add_space(SPACE_2);
                    ui.label(
                        RichText::new(format!(
                            "{} integrity problem{} found on load:",
                            engine.integrity_issues().len(),
                            if engine.integrity_issues().len() == 1 {
                                ""
                            } else {
                                "s"
                            }
                        ))
                        .font(fonts::medium(11.5))
                        .color(tokens.danger),
                    );
                    for issue in engine.integrity_issues().iter().take(5) {
                        ui.label(
                            RichText::new(format!("• {issue}"))
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                        );
                    }
                }
                ui.add_space(SPACE_3);
                ui.horizontal(|ui| {
                    if can_pick_folder
                        && widgets::button(
                            ui,
                            tokens,
                            "Open folder…",
                            ButtonStyle::Secondary,
                            false,
                        )
                        .clicked()
                    {
                        *action = Some(SettingsAction::OpenWorkspace);
                    }
                    if widgets::button(
                        ui,
                        tokens,
                        "Reload from disk",
                        ButtonStyle::Secondary,
                        false,
                    )
                    .clicked()
                    {
                        *action = Some(SettingsAction::Refresh);
                    }
                    let sync_enabled = engine.can_sync_git() && !engine.git_status().is_syncing();
                    ui.add_enabled_ui(sync_enabled, |ui| {
                        if widgets::button(ui, tokens, "Sync Git", ButtonStyle::Secondary, false)
                            .clicked()
                        {
                            *action = Some(SettingsAction::SyncGit);
                        }
                    });
                });
            }
            None => {
                ui.label(
                    RichText::new("No workspace is open yet.")
                        .font(fonts::medium(12.5))
                        .color(tokens.text),
                );
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(
                        "Choose a folder and Maham will create a tasks/ directory inside it.",
                    )
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
                );
                if can_pick_folder {
                    ui.add_space(SPACE_3);
                    if widgets::button(ui, tokens, "Open a folder…", ButtonStyle::Primary, false)
                        .clicked()
                    {
                        *action = Some(SettingsAction::OpenWorkspace);
                    }
                }
            }
        },
    );
}

fn help(
    ui: &mut Ui,
    tokens: &Tokens,
    prefs: &Preferences,
    scroll_to_shortcuts: &mut bool,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Help",
        "Short answers for everyday work, written for this build.",
        |ui| {
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, "What's new", ButtonStyle::Secondary, false)
                    .clicked()
                {
                    *action = Some(SettingsAction::OpenWhatsNew);
                }
                ui.label(
                    RichText::new("Release notes for the last three versions.")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
            });
            ui.add_space(SPACE_3);

            help_topic(ui, tokens, "Getting started", |ui| {
                help_paragraph(
                    ui,
                    tokens,
                    "A workspace is a folder. Spaces, folders, and lists are directories inside tasks/; every task is a Markdown file in a list. Choose a space in the sidebar, then create a task with Ctrl/Cmd + N or the New task button.",
                );
                help_paragraph(
                    ui,
                    tokens,
                    "Drag a task to another list to move its file. The Inbox holds tasks saved directly under tasks/, outside a space.",
                );
            });

            help_topic(ui, tokens, "Markdown and Docs", |ui| {
                help_paragraph(
                    ui,
                    tokens,
                    "Task notes and Docs use Markdown. The Docs preview formats headings, checklists, tables, code blocks, and links; task notes stay editable as plain Markdown in the inspector.",
                );
                help_paragraph(
                    ui,
                    tokens,
                    "Docs live in tasks/.maham-docs and support nested pages, favourites, a formatting toolbar, and preview. Ctrl/Cmd + S saves the open doc; task notes autosave while you type.",
                );
            });

            help_topic(ui, tokens, "Keyboard shortcuts", |ui| {
                let os = ui.ctx().os();
                Grid::new("help-shortcuts")
                    .num_columns(2)
                    .spacing([SPACE_5, SPACE_2])
                    .show(ui, |ui| {
                        for action in ShortcutAction::ALL {
                            ui.label(
                                RichText::new(action.label())
                                    .font(fonts::medium(12.0))
                                    .color(tokens.text),
                            );
                            let bindings = shortcuts::bindings(action, &prefs.shortcuts);
                            let label = if bindings.is_empty() {
                                "Unassigned".to_owned()
                            } else {
                                bindings
                                    .iter()
                                    .map(|binding| binding.display_for(os))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            };
                            ui.label(
                                RichText::new(label)
                                    .font(fonts::mono(11.5))
                                    .color(tokens.text_muted),
                            );
                            ui.end_row();
                        }
                    });
                ui.add_space(SPACE_2);
                if widgets::button(
                    ui,
                    tokens,
                    "Open keyboard shortcuts",
                    ButtonStyle::Secondary,
                    false,
                )
                .clicked()
                {
                    *scroll_to_shortcuts = true;
                }
                ui.label(
                    RichText::new(
                        "These are your current bindings. Change them in the Keyboard shortcuts section above.",
                    )
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
                );
            });

            help_topic(ui, tokens, "Backups and export", |ui| {
                help_paragraph(
                    ui,
                    tokens,
                    "Create backup now copies tasks/, tasks/.maham.yaml, and tasks/.maham-docs/ into the hidden .maham-backups folder. The ten newest backups are kept, and the trash and local audit log are never copied.",
                );
                help_paragraph(
                    ui,
                    tokens,
                    "Export writes every task except the trash to CSV or JSON. Backups and export are available in the desktop app with a local workspace.",
                );
            });

            help_topic(ui, tokens, "Privacy and local-first storage", |ui| {
                help_paragraph(
                    ui,
                    tokens,
                    "The desktop app stores data only in the workspace folder you chose. There is no account, telemetry, or Maham server, and no background upload.",
                );
                help_paragraph(
                    ui,
                    tokens,
                    "The browser build is GitHub-backed: it reads tasks/ from the repository you connect and commits changes through GitHub. It does not use any other service.",
                );
            });

            help_topic(ui, tokens, "Troubleshooting", |ui| {
                help_paragraph(
                    ui,
                    tokens,
                    "If edits from another editor do not appear, use Reload from disk in the Workspace section. If Git sync stalls, check the status bar and your remote permissions.",
                );
                help_paragraph(
                    ui,
                    tokens,
                    "A malformed task file is skipped instead of deleted; fix its YAML and reload. If something still goes wrong, build a report under Report a bug.",
                );
            });
        },
    );
}

fn help_topic(ui: &mut Ui, tokens: &Tokens, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(
        RichText::new(title)
            .font(fonts::medium(12.5))
            .color(tokens.text),
    )
    .id_salt(format!("help-topic-{title}"))
    .default_open(false)
    .show(ui, add);
    ui.add_space(SPACE_1);
}

fn help_paragraph(ui: &mut Ui, tokens: &Tokens, text: &str) {
    ui.label(
        RichText::new(text)
            .font(fonts::regular(11.5))
            .color(tokens.text_muted),
    );
    ui.add_space(SPACE_2);
}

fn bug_report(
    ui: &mut Ui,
    tokens: &Tokens,
    workspace: Option<&Path>,
    can_save_text: bool,
    report: &mut BugReportDraft,
    action: &mut Option<SettingsAction>,
) {
    section(
        ui,
        tokens,
        "Report a bug",
        "Build a local report you can review, copy, or save. Nothing is sent automatically.",
        |ui| {
            setting_label(ui, tokens, "Summary", "What went wrong, in one sentence.");
            ui.add_space(SPACE_2);
            let summary = ui
                .add(
                    TextEdit::singleline(&mut report.summary)
                        .font(fonts::regular(13.0))
                        .hint_text("Saving a task closes the inspector")
                        .margin(Margin::symmetric(10, 8))
                        .desired_width(f32::INFINITY)
                        .id_salt("bug-report-summary"),
                )
                .accessible_name("Bug summary");
            ui.add_space(SPACE_4);

            setting_label(
                ui,
                tokens,
                "Details",
                "Steps to reproduce, what you expected, and what happened.",
            );
            ui.add_space(SPACE_2);
            let details = ui
                .add(
                    TextEdit::multiline(&mut report.details)
                        .font(fonts::regular(13.0))
                        .hint_text("1. Open a list\n2. Change a status\n3. …")
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10, 8))
                        .id_salt("bug-report-details"),
                )
                .accessible_name("Bug details");
            if summary.changed() || details.changed() {
                report.copied = false;
            }
            ui.add_space(SPACE_4);

            ui.horizontal(|ui| {
                let workspace_available = workspace.is_some();
                let response = ui.add_enabled(
                    workspace_available,
                    Checkbox::new(&mut report.include_workspace, "Include workspace path"),
                );
                if response.changed() {
                    report.copied = false;
                }
                if let Some(path) = workspace {
                    ui.label(
                        RichText::new(display_local_path(path))
                            .font(fonts::mono(10.5))
                            .color(tokens.text_faint),
                    );
                } else {
                    ui.label(
                        RichText::new("No workspace is open.")
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                    );
                }
            });
            ui.add_space(SPACE_2);
            widgets::checkbox_enabled(
                ui,
                tokens,
                "Include recent app log lines",
                &mut report.include_logs,
                false,
            );
            ui.label(
                RichText::new(
                    "App logs are not collected in this build, so a report contains the version, platform, and workspace path only when you include it. Your profile name and email are never added.",
                )
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
            );
            ui.add_space(SPACE_4);

            let options = DiagnosticOptions {
                include_workspace: report.include_workspace,
                include_logs: report.include_logs,
            };
            let preview = build_bug_report(
                &AppDiagnostics::current(),
                workspace,
                &report.summary,
                &report.details,
                options,
            );

            setting_label(
                ui,
                tokens,
                "Diagnostic preview",
                "Review this text before sharing it. It stays on this machine unless you copy or save it.",
            );
            ui.add_space(SPACE_2);
            Frame::NONE
                .fill(tokens.input)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(CornerRadius::same(RADIUS_SM))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let mut preview_text = preview.clone();
                    ui.add(
                        TextEdit::multiline(&mut preview_text)
                            .font(fonts::mono(10.5))
                            .desired_rows(9)
                            .desired_width(f32::INFINITY)
                            .interactive(false)
                            .id_salt("bug-report-preview"),
                    )
                    .accessible_name("Bug report preview");
                });
            ui.add_space(SPACE_3);

            ui.horizontal(|ui| {
                if widgets::button(
                    ui,
                    tokens,
                    "Copy to clipboard",
                    ButtonStyle::Secondary,
                    false,
                )
                .clicked()
                {
                    ui.ctx().copy_text(preview.clone());
                    report.copied = true;
                }
                ui.add_enabled_ui(can_save_text, |ui| {
                    if widgets::button(ui, tokens, "Save to file…", ButtonStyle::Secondary, false)
                        .clicked()
                    {
                        *action = Some(SettingsAction::SaveDiagnostics(preview.clone()));
                    }
                });
                if !can_save_text {
                    ui.label(
                        RichText::new("Saving to a file is only available in the desktop app.")
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                    );
                }
            });
            if report.copied {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new("Copied to clipboard. Nothing was uploaded.")
                        .font(fonts::regular(10.5))
                        .color(tokens.success),
                );
            }
        },
    );
}

fn about(
    ui: &mut Ui,
    tokens: &Tokens,
    workspace: Option<&Path>,
    preferences_path: Option<&Path>,
    copied: &mut bool,
    action: &mut Option<SettingsAction>,
) {
    let app = AppDiagnostics::current();
    section(ui, tokens, "About", "Local-first by design.", |ui| {
        ui.horizontal(|ui| {
            widgets::brand_mark(ui, tokens, 26.0);
            ui.add_space(SPACE_2);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Maham")
                        .font(fonts::semibold(15.0))
                        .color(tokens.text),
                );
                ui.label(
                    RichText::new("A local-first Markdown task manager.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
            });
        });
        ui.add_space(SPACE_3);

        Grid::new("about-facts")
            .num_columns(2)
            .spacing([SPACE_5, SPACE_2])
            .show(ui, |ui| {
                about_fact(ui, tokens, "Version", app.version);
                about_fact(ui, tokens, "Build", app.build_label());
                about_fact(ui, tokens, "Platform", &app.platform_label());
                match workspace {
                    Some(path) => about_fact(ui, tokens, "Workspace", &display_local_path(path)),
                    None => about_fact(ui, tokens, "Workspace", "No workspace open"),
                }
                match preferences_path {
                    Some(path) => about_fact(ui, tokens, "Preferences", &display_local_path(path)),
                    None => about_fact(ui, tokens, "Preferences", "Not stored as a file"),
                }
            });
        ui.add_space(SPACE_4);

        Frame::NONE
            .fill(tokens.panel_alt)
            .corner_radius(CornerRadius::same(RADIUS_SM))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Your data stays local")
                        .font(fonts::medium(12.0))
                        .color(tokens.text),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "The desktop app keeps every task in the workspace folder. There is no account, telemetry, or Maham server. The browser build reads and writes only the GitHub repository you connected.",
                    )
                    .font(fonts::regular(11.0))
                    .color(tokens.text_muted),
                );
            });
        ui.add_space(SPACE_4);

        ui.horizontal(|ui| {
            if widgets::button(ui, tokens, "Open user guide", ButtonStyle::Secondary, false)
                .clicked()
            {
                *action = Some(SettingsAction::OpenUserGuide);
            }
            if widgets::button(
                ui,
                tokens,
                "Open release notes",
                ButtonStyle::Secondary,
                false,
            )
            .clicked()
            {
                *action = Some(SettingsAction::OpenReleaseNotes);
            }
            if widgets::button(ui, tokens, "What's new", ButtonStyle::Secondary, false).clicked() {
                *action = Some(SettingsAction::OpenWhatsNew);
            }
            if widgets::button(
                ui,
                tokens,
                "Copy diagnostics",
                ButtonStyle::Secondary,
                false,
            )
            .clicked()
            {
                ui.ctx().copy_text(build_diagnostics(
                    &app,
                    workspace,
                    DiagnosticOptions {
                        include_workspace: true,
                        include_logs: false,
                    },
                ));
                *copied = true;
            }
        });
        if *copied {
            ui.add_space(SPACE_1);
            ui.label(
                RichText::new("Diagnostics copied. Nothing was sent.")
                    .font(fonts::regular(10.5))
                    .color(tokens.success),
            );
        } else {
            ui.add_space(SPACE_1);
            ui.label(
                RichText::new(
                    "Copy diagnostics includes the version, build, platform, and workspace path when one is open.",
                )
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
            );
        }

        ui.add_space(SPACE_4);
        if widgets::button(ui, tokens, "Reset settings", ButtonStyle::Secondary, false).clicked() {
            *action = Some(SettingsAction::ResetDefaults);
        }
    });
}

fn about_fact(ui: &mut Ui, tokens: &Tokens, label: &str, value: &str) {
    ui.label(
        RichText::new(label)
            .font(fonts::medium(11.5))
            .color(tokens.text_muted),
    );
    ui.add(
        Label::new(
            RichText::new(value)
                .font(fonts::mono(11.0))
                .color(tokens.text),
        )
        .wrap(),
    );
    ui.end_row();
}

fn section(
    ui: &mut Ui,
    tokens: &Tokens,
    title: &str,
    description: &str,
    add: impl FnOnce(&mut Ui),
) -> egui::Response {
    let frame = Frame::NONE
        .fill(tokens.card)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .inner_margin(Margin::same(20))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .font(fonts::semibold(14.5))
                    .color(tokens.text),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(description)
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
            );
            ui.add_space(SPACE_4);
            add(ui);
        });
    ui.add_space(SPACE_3);
    frame.response
}

fn setting_label(ui: &mut Ui, tokens: &Tokens, title: &str, description: &str) {
    ui.label(
        RichText::new(title)
            .font(fonts::medium(12.5))
            .color(tokens.text),
    );
    if !description.is_empty() {
        ui.add_space(2.0);
        ui.label(
            RichText::new(description)
                .font(fonts::regular(11.5))
                .color(tokens.text_muted),
        );
    }
}

fn toggle_row(ui: &mut Ui, tokens: &Tokens, title: &str, description: &str, value: &mut bool) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 60.0).max(160.0));
            ui.label(
                RichText::new(title)
                    .font(fonts::medium(12.5))
                    .color(tokens.text),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(description)
                    .font(fonts::regular(11.5))
                    .color(tokens.text_muted),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            widgets::switch(ui, tokens, title, value);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
    }

    #[test]
    fn preferences_round_trip_through_json() {
        let app_lock_salt = crate::app_lock::generate_salt();
        let app_lock_hash = crate::app_lock::hash_passcode(&app_lock_salt, "lock-me");
        let prefs = Preferences {
            theme: Theme::Light,
            accent: AccentScheme::Teal,
            scale: 1.1,
            board_view: true,
            calendar_view: false,
            workload_view: true,
            gantt_view: false,
            timeline_view: false,
            activity_view: false,
            gallery_view: true,
            mind_map_view: false,
            team_view: true,
            map_view: false,
            active_view: "view-list".to_owned(),
            group_completed: false,
            group_by: "priority".to_owned(),
            subgroup_by: "assignee".to_owned(),
            group_order: vec!["HIGH".to_owned(), "NORMAL".to_owned()],
            group_descending: true,
            show_empty_groups: true,
            row_height: "compact".to_owned(),
            board_card_size: "large".to_owned(),
            board_swimlane: "assignee".to_owned(),
            gallery_size: "small".to_owned(),
            high_contrast: true,
            reduce_motion: true,
            close_to_tray: true,
            presence: "focus".to_owned(),
            show_subtasks: false,
            new_tasks_in_current_list: false,
            absolute_dates: true,
            date_format: "iso".to_owned(),
            time_format: "24h".to_owned(),
            timezone: "Asia/Tokyo".to_owned(),
            currency: "EUR".to_owned(),
            billable_rate: 95.0,
            week_start: "monday".to_owned(),
            collapsed_spaces: vec!["Work".to_owned()],
            collapsed_folders: vec!["Work/Website".to_owned()],
            hidden_spaces: vec!["Archive".to_owned()],
            hidden_sidebar_items: vec!["replies".to_owned()],
            spaces_sidebar: true,
            last_inbox_seen: 1_234_567,
            inbox_read_entries: vec!["e1".to_owned()],
            inbox_cleared_entries: vec!["e2".to_owned()],
            inbox_snoozed_entries: BTreeMap::from([("e3".to_owned(), 42)]),
            inbox_high_priority_entries: vec!["e1".to_owned()],
            followed_comment_threads: vec!["root-1".to_owned()],
            comment_thread_last_seen: BTreeMap::from([("root-1".to_owned(), 123)]),
            notify_inapp: true,
            notify_assignments: false,
            notify_comments: true,
            notify_status_changes: false,
            notify_due_soon: true,
            notify_only_mentions: true,
            notify_desktop: false,
            focus_until_ms: 0,
            notification_log: Vec::new(),
            quiet_hours_enabled: true,
            quiet_start: "21:30".to_owned(),
            quiet_end: "06:45".to_owned(),
            home_cards: vec!["recents".to_owned(), "goals".to_owned()],
            home_card_heights: BTreeMap::from([("recents".to_owned(), 360.0)]),
            dashboard_cards: vec![
                DashboardCardConfig::new("stats"),
                DashboardCardConfig::new("goals"),
            ],
            wip_limits: BTreeMap::from([("todo".to_owned(), 2)]),
            dashboard_note: "Review the roadmap".to_owned(),
            dashboard_bookmark: DashboardBookmark {
                title: "Maham".to_owned(),
                url: "https://example.com/maham".to_owned(),
            },
            recent_searches: vec!["roadmap".to_owned(), "design".to_owned()],
            recent_lists: vec!["Work/Design".to_owned()],
            recent_items: vec![RecentItem {
                kind: "task".to_owned(),
                id: "Work/Design/audit".to_owned(),
                title: "Audit the design tokens".to_owned(),
            }],
            priority_tasks: vec!["Work/Design/audit".to_owned()],
            pinned_recents: vec!["Personal/Errands".to_owned()],
            saved_searches: vec![SavedSearch {
                id: "roadmap".to_owned(),
                name: "Roadmap".to_owned(),
                query: "roadmap".to_owned(),
            }],
            custom_commands: vec![CustomCommand {
                id: "cmd-design-system".to_owned(),
                name: "Design system".to_owned(),
                action: CustomCommandKind::OpenLink,
                value: "https://example.com/design".to_owned(),
            }],
            recent_commands: vec!["New task".to_owned(), "Lock now".to_owned()],
            workspace_display_name: "Maham Studio".to_owned(),
            workspace_description: "Local-first planning".to_owned(),
            workspace_slug: "maham-studio".to_owned(),
            workspace_color: "#4A9EFF".to_owned(),
            shortcuts: BTreeMap::from([
                ("new_task".to_owned(), "Ctrl+Alt+N".to_owned()),
                ("toggle_theme".to_owned(), "Ctrl+Shift+T".to_owned()),
            ]),
            whats_new_seen_version: "0.5.0".to_owned(),
            dismissed_update_version: "v0.6.0".to_owned(),
            app_lock_enabled: true,
            app_lock_hash,
            app_lock_salt,
            app_lock_idle_minutes: 30,
            app_lock_on_startup: true,
            task_panel_expanded: true,
            labs_natural_language_dates: true,
            labs_wide_task_panel: true,
            labs_highlight_weekends: true,
            new_task_draft_title: "Draft".to_owned(),
            new_task_draft_notes: String::new(),
            saved_comments: Vec::new(),
            tray_items: Vec::new(),
            sidebar_sections: Vec::new(),
            recent_workspaces: Vec::new(),
            quick_actions: default_quick_actions(),
        };
        let json = prefs.to_json().expect("preferences serialize");
        assert_eq!(Preferences::from_json(&json), Some(prefs));
    }

    #[test]
    fn inbox_priority_ids_are_trimmed_deduplicated_and_cleared_entries_win() {
        let prefs = Preferences::from_json(
            r#"{
                "inbox_read_entries": [" e1 ", "e1", "", "e2"],
                "inbox_cleared_entries": ["e2", "e2"],
                "inbox_high_priority_entries": [" e3 ", "e3", ""],
                "inbox_snoozed_entries": {"e2": 9999999999999, "e4": 9999999999999}
            }"#,
        )
        .expect("preferences load");

        assert_eq!(prefs.inbox_read_entries, vec!["e1".to_owned()]);
        assert_eq!(prefs.inbox_cleared_entries, vec!["e2".to_owned()]);
        assert_eq!(prefs.inbox_high_priority_entries, vec!["e3".to_owned()]);
        assert!(!prefs.inbox_snoozed_entries.contains_key("e2"));
        assert!(prefs.inbox_snoozed_entries.contains_key("e4"));
    }

    #[test]
    fn followed_comment_threads_are_trimmed_and_last_seen_is_pruned() {
        let prefs = Preferences::from_json(
            r#"{
                "followed_comment_threads": [" root-1 ", "root-1", ""],
                "comment_thread_last_seen": {
                    "root-1": 123,
                    "orphan": 456,
                    "zero": 0
                }
            }"#,
        )
        .expect("preferences load");

        assert_eq!(prefs.followed_comment_threads, vec!["root-1".to_owned()]);
        assert_eq!(
            prefs.comment_thread_last_seen,
            BTreeMap::from([("root-1".to_owned(), 123)])
        );
    }

    #[test]
    fn shortcut_preferences_drop_unknown_invalid_and_duplicate_bindings() {
        let prefs = Preferences::from_json(
            r#"{
                "shortcuts": {
                    "command_palette": "Ctrl+Shift+P",
                    "search_workspace": "ctrl+shift+p",
                    "new_task": "Ctrl+Space",
                    "open_settings": "",
                    "mystery": "Ctrl+M"
                }
            }"#,
        )
        .expect("preferences load");

        assert_eq!(
            prefs.shortcuts,
            BTreeMap::from([
                ("command_palette".to_owned(), "Ctrl+Shift+P".to_owned()),
                ("open_settings".to_owned(), String::new()),
            ])
        );
        assert_eq!(
            shortcuts::primary_binding(ShortcutAction::CommandPalette, &prefs.shortcuts)
                .expect("custom palette binding")
                .canonical(),
            "Ctrl+Shift+P"
        );
        assert_eq!(
            shortcuts::primary_binding(ShortcutAction::SearchWorkspace, &prefs.shortcuts)
                .expect("search default")
                .canonical(),
            "Ctrl+F"
        );
        assert_eq!(
            shortcuts::primary_binding(ShortcutAction::NewTask, &prefs.shortcuts)
                .expect("new task default")
                .canonical(),
            "Ctrl+N"
        );
        assert!(
            shortcuts::primary_binding(ShortcutAction::OpenSettings, &prefs.shortcuts).is_none()
        );
    }

    #[test]
    fn unknown_shortcut_actions_and_invalid_bindings_fall_back_to_defaults() {
        let prefs = Preferences::from_json(
            r#"{
                "shortcuts": {
                    "mystery": "Ctrl+M",
                    "new_task": "Ctrl+Hyper+N",
                    "save_doc": "Ctrl+Space"
                }
            }"#,
        )
        .expect("preferences load");

        assert!(prefs.shortcuts.is_empty());
        assert_eq!(
            shortcuts::primary_binding(ShortcutAction::NewTask, &prefs.shortcuts)
                .expect("new task default")
                .canonical(),
            "Ctrl+N"
        );
        assert_eq!(
            shortcuts::primary_binding(ShortcutAction::SaveDoc, &prefs.shortcuts)
                .expect("save default")
                .canonical(),
            "Ctrl+S"
        );
    }

    #[test]
    fn preferences_clamp_scale_and_fill_missing_fields() {
        let prefs = Preferences::from_json(r#"{"scale": 9.0}"#).expect("partial preferences");
        assert_eq!(prefs.scale, 2.0);
        assert_eq!(prefs.theme, Theme::Dark);
        assert_eq!(prefs.accent, AccentScheme::Violet);
        assert!(prefs.group_completed);
        assert_eq!(prefs.row_height, "medium");
        assert_eq!(prefs.board_card_size, "medium");
        assert_eq!(prefs.gallery_size, "medium");
        assert!(!prefs.team_view);
        assert!(!prefs.map_view);
        assert!(!prefs.high_contrast);
        assert!(prefs.recent_searches.is_empty());
        assert!(prefs.saved_searches.is_empty());
        assert!(prefs.dashboard_note.is_empty());
        assert_eq!(prefs.dashboard_bookmark, DashboardBookmark::default());
        assert!(!prefs.absolute_dates);
        assert_eq!(prefs.date_format, "mdy");
        assert_eq!(prefs.time_format, "12h");
        assert!(prefs.timezone.is_empty());
        assert_eq!(prefs.currency, "USD");
        assert_eq!(prefs.billable_rate, 75.0);
        assert_eq!(prefs.week_start, "sunday");
        assert!(prefs.workspace_display_name.is_empty());
        assert!(prefs.workspace_description.is_empty());
        assert!(prefs.workspace_slug.is_empty());
        assert!(prefs.workspace_color.is_empty());
        assert!(prefs.shortcuts.is_empty());
        assert!(prefs.whats_new_seen_version.is_empty());
        assert!(prefs.notify_inapp);
        assert!(prefs.notify_assignments);
        assert!(prefs.notify_comments);
        assert!(prefs.notify_status_changes);
        assert!(prefs.notify_due_soon);
        assert!(!prefs.notify_only_mentions);
        assert!(!prefs.notify_desktop);
        assert!(!prefs.quiet_hours_enabled);
        assert_eq!(prefs.quiet_start, "22:00");
        assert_eq!(prefs.quiet_end, "07:00");
        assert!(!prefs.labs_natural_language_dates);
        assert!(!prefs.labs_wide_task_panel);
        assert!(!prefs.labs_highlight_weekends);
    }

    #[test]
    fn labs_preferences_round_trip_and_default_off() {
        let prefs = Preferences::default();
        assert!(!prefs.labs_natural_language_dates);
        assert!(!prefs.labs_wide_task_panel);
        assert!(!prefs.labs_highlight_weekends);

        let prefs = Preferences::from_json(
            r#"{
                "labs_natural_language_dates": true,
                "labs_wide_task_panel": true,
                "labs_highlight_weekends": true
            }"#,
        )
        .expect("preferences load");
        assert!(prefs.labs_natural_language_dates);
        assert!(prefs.labs_wide_task_panel);
        assert!(prefs.labs_highlight_weekends);

        let json = prefs.to_json().expect("preferences serialize");
        assert_eq!(Preferences::from_json(&json), Some(prefs));
    }

    #[test]
    fn preferences_normalize_board_card_size() {
        let prefs =
            Preferences::from_json(r#"{"board_card_size": " Huge "}"#).expect("preferences load");
        assert_eq!(prefs.board_card_size, "medium");

        let prefs = Preferences::from_json(r#"{"board_card_size": " compact "}"#)
            .expect("preferences load");
        assert_eq!(prefs.board_card_size, "compact");
    }

    #[test]
    fn preferences_normalize_gallery_size() {
        let prefs =
            Preferences::from_json(r#"{"gallery_size": " Huge "}"#).expect("preferences load");
        assert_eq!(prefs.gallery_size, "medium");

        let prefs =
            Preferences::from_json(r#"{"gallery_size": " large "}"#).expect("preferences load");
        assert_eq!(prefs.gallery_size, "large");
    }

    #[test]
    fn preferences_normalize_list_density() {
        let prefs = Preferences::from_json(r#"{"row_height": "micro"}"#).expect("preferences load");
        assert_eq!(prefs.row_height, "medium");

        let prefs =
            Preferences::from_json(r#"{"row_height": " compact "}"#).expect("preferences load");
        assert_eq!(prefs.row_height, "compact");

        let prefs = Preferences::from_json(r#"{"row_height": "tall"}"#).expect("preferences load");
        assert_eq!(prefs.row_height, "tall");
    }

    #[test]
    fn high_contrast_preference_round_trip_and_default_off() {
        let prefs = Preferences::default();
        assert!(!prefs.high_contrast);

        let prefs = Preferences::from_json(r#"{"high_contrast": true}"#).expect("preferences load");
        assert!(prefs.high_contrast);

        let json = prefs.to_json().expect("preferences serialize");
        assert_eq!(Preferences::from_json(&json), Some(prefs));
    }

    #[test]
    fn week_start_normalizes_to_sunday_or_monday() {
        let prefs =
            Preferences::from_json(r#"{"week_start": " Monday "}"#).expect("preferences load");
        assert_eq!(prefs.week_start, "monday");
        assert_eq!(prefs.week_start_day(), WeekStart::Monday);

        let prefs =
            Preferences::from_json(r#"{"week_start": "Tuesday"}"#).expect("preferences load");
        assert_eq!(prefs.week_start, "sunday");
        assert_eq!(prefs.week_start_day(), WeekStart::Sunday);

        let prefs = Preferences::from_json("{}").expect("preferences load");
        assert_eq!(prefs.week_start_day(), WeekStart::Sunday);
    }

    #[test]
    fn preferences_normalize_date_time_and_currency() {
        let prefs = Preferences::from_json(
            r#"{
                "date_format": " DMY ",
                "time_format": "24H",
                "timezone": "asia/tokyo",
                "currency": " eur "
            }"#,
        )
        .expect("preferences load");

        assert_eq!(prefs.date_format, "dmy");
        assert_eq!(prefs.time_format, "24h");
        assert_eq!(prefs.timezone, "Asia/Tokyo");
        assert_eq!(prefs.currency, "EUR");

        let formats = prefs.formats();
        assert_eq!(formats.date_format, DateFormat::Dmy);
        assert_eq!(formats.time_format, TimeFormat::H24);
        assert_eq!(formats.time_zone, TimeZone::Tokyo);
        assert_eq!(formats.currency, Currency::Eur);
    }

    #[test]
    fn unknown_date_time_currency_preferences_fall_back_to_defaults() {
        let prefs = Preferences::from_json(
            r#"{
                "date_format": "someday",
                "time_format": "clock",
                "timezone": "America/New_York",
                "currency": "BTC"
            }"#,
        )
        .expect("preferences load");

        assert_eq!(prefs.date_format, "mdy");
        assert_eq!(prefs.time_format, "12h");
        assert!(prefs.timezone.is_empty());
        assert_eq!(prefs.currency, "USD");
    }

    #[test]
    fn quiet_hours_normalize_and_fall_back_to_hh_mm() {
        let prefs = Preferences::from_json(
            r#"{
                "quiet_hours_enabled": true,
                "quiet_start": " 7:5 ",
                "quiet_end": "0700"
            }"#,
        )
        .expect("preferences load");

        assert!(prefs.quiet_hours_enabled);
        assert_eq!(prefs.quiet_start, "07:05");
        assert_eq!(prefs.quiet_end, "07:00");

        let prefs = Preferences::from_json(
            r#"{
                "quiet_start": "24:00",
                "quiet_end": "noon"
            }"#,
        )
        .expect("preferences load");

        assert_eq!(prefs.quiet_start, "22:00");
        assert_eq!(prefs.quiet_end, "07:00");
        assert_eq!(normalize_clock_time("6:30").as_deref(), Some("06:30"));
        assert_eq!(normalize_clock_time("630").as_deref(), Some("06:30"));
        assert_eq!(normalize_clock_time("18").as_deref(), Some("18:00"));
        assert_eq!(normalize_clock_time("12:60"), None);
        assert_eq!(normalize_clock_time(""), None);
    }

    #[test]
    fn quiet_hours_wrap_across_midnight() {
        let mut prefs = Preferences {
            quiet_hours_enabled: true,
            quiet_start: "22:00".to_owned(),
            quiet_end: "07:00".to_owned(),
            ..Preferences::default()
        };

        assert!(prefs.quiet_hours_active_at(22, 0));
        assert!(prefs.quiet_hours_active_at(23, 59));
        assert!(prefs.quiet_hours_active_at(0, 0));
        assert!(prefs.quiet_hours_active_at(6, 59));
        assert!(!prefs.quiet_hours_active_at(7, 0));
        assert!(!prefs.quiet_hours_active_at(21, 59));
        assert!(!prefs.quiet_hours_active_at(12, 0));

        prefs.quiet_start = "09:00".to_owned();
        prefs.quiet_end = "17:00".to_owned();
        assert!(!prefs.quiet_hours_active_at(8, 59));
        assert!(prefs.quiet_hours_active_at(9, 0));
        assert!(prefs.quiet_hours_active_at(16, 59));
        assert!(!prefs.quiet_hours_active_at(17, 0));

        prefs.quiet_start = "22:00".to_owned();
        prefs.quiet_end = "22:00".to_owned();
        assert!(!prefs.quiet_hours_active_at(22, 0));

        prefs.quiet_hours_enabled = false;
        assert!(!prefs.quiet_hours_active_at(23, 0));
    }

    #[test]
    fn notification_preferences_filter_inbox_events_and_mentions() {
        let mut prefs = Preferences::default();
        assert!(prefs.inbox_event_visible("assignees", false));
        assert!(prefs.inbox_event_visible("comment", false));
        assert!(prefs.inbox_event_visible("status", false));
        assert!(prefs.inbox_event_visible("due", false));
        assert!(prefs.inbox_event_visible("title", false));

        prefs.notify_assignments = false;
        prefs.notify_comments = false;
        prefs.notify_status_changes = false;
        prefs.notify_due_soon = false;
        assert!(!prefs.inbox_event_visible("assignees", false));
        assert!(!prefs.inbox_event_visible("comment", true));
        assert!(!prefs.inbox_event_visible("status", false));
        assert!(!prefs.inbox_event_visible("due", false));
        assert!(prefs.inbox_event_visible("title", false));

        prefs.notify_comments = true;
        prefs.notify_only_mentions = true;
        assert!(!prefs.inbox_event_visible("comment", false));
        assert!(prefs.inbox_event_visible("comment", true));

        prefs.notify_inapp = false;
        assert!(!prefs.inbox_event_visible("assignees", false));
        assert!(!prefs.inbox_event_visible("comment", true));
    }

    #[test]
    fn desktop_alerts_preference_round_trips() {
        let prefs =
            Preferences::from_json(r#"{"notify_desktop": true}"#).expect("preferences load");
        assert!(prefs.notify_desktop);
    }

    #[test]
    fn focus_mode_window_and_notification_log_cap() {
        let mut prefs = Preferences::default();
        assert!(!prefs.focus_active_at(1_000));
        prefs.focus_until_ms = 2_000;
        assert!(prefs.focus_active_at(1_500));
        assert!(!prefs.focus_active_at(2_500));
        for index in 0..205 {
            prefs.record_notification(NotificationLogEntry {
                at_ms: index,
                title: format!("n{index}"),
                channel: "In-app".to_owned(),
                task_key: None,
            });
        }
        assert_eq!(prefs.notification_log.len(), 200);
        assert_eq!(prefs.notification_log[0].title, "n5");
    }

    #[test]
    fn week_start_finds_the_same_week_from_sunday_and_monday_dates() {
        let sunday = date(2026, 12, 6);
        let monday = date(2026, 12, 7);

        assert_eq!(WeekStart::Sunday.start_of_week(sunday), date(2026, 12, 6));
        assert_eq!(WeekStart::Sunday.start_of_week(monday), date(2026, 12, 6));
        assert_eq!(WeekStart::Monday.start_of_week(sunday), date(2026, 11, 30));
        assert_eq!(WeekStart::Monday.start_of_week(monday), date(2026, 12, 7));

        assert_eq!(WeekStart::Sunday.end_of_week(sunday), date(2026, 12, 12));
        assert_eq!(WeekStart::Monday.end_of_week(sunday), date(2026, 12, 6));

        assert_eq!(WeekStart::Sunday.label(), "Sunday");
        assert_eq!(WeekStart::Monday.label(), "Monday");
        assert_eq!(WeekStart::Sunday.preference(), "sunday");
        assert_eq!(WeekStart::Monday.preference(), "monday");
    }

    #[test]
    fn preferences_normalize_the_workspace_profile() {
        let prefs = Preferences::from_json(
            r##"{
                "workspace_display_name": "  Maham Studio  ",
                "workspace_description": "  Plan the week together.  ",
                "workspace_slug": " Maham Studio! ",
                "workspace_color": "#4a9eff"
            }"##,
        )
        .expect("preferences with a workspace profile");

        assert_eq!(prefs.workspace_display_name, "Maham Studio");
        assert_eq!(prefs.workspace_description, "Plan the week together.");
        assert_eq!(prefs.workspace_slug, "maham-studio");
        assert_eq!(prefs.workspace_color, "#4A9EFF");
    }

    #[test]
    fn invalid_stored_workspace_colors_fall_back_to_the_accent() {
        let prefs =
            Preferences::from_json(r##"{"workspace_slug": "---", "workspace_color": "#12GG00"}"##)
                .expect("preferences with invalid profile values");

        assert!(prefs.workspace_slug.is_empty());
        assert!(prefs.workspace_color.is_empty());
    }

    #[test]
    fn workspace_slug_helpers_normalize_and_validate() {
        assert_eq!(normalize_workspace_slug("Maham Studio"), "maham-studio");
        assert_eq!(normalize_workspace_slug("  --Team__2026--  "), "team-2026");
        assert_eq!(normalize_workspace_slug("???"), "");
        assert_eq!(normalize_workspace_slug("A"), "a");

        assert!(is_valid_workspace_slug("maham-studio"));
        assert!(is_valid_workspace_slug("team-2026"));
        assert!(!is_valid_workspace_slug("Maham"));
        assert!(!is_valid_workspace_slug("-maham"));
        assert!(!is_valid_workspace_slug("maham-"));
        assert!(!is_valid_workspace_slug("maham--studio"));
        assert!(!is_valid_workspace_slug("maham studio"));
        assert!(!is_valid_workspace_slug(""));
    }

    #[test]
    fn workspace_colors_require_six_hex_digits() {
        assert_eq!(normalize_hex_color("#7b68ee"), Some("#7B68EE".to_owned()));
        assert_eq!(normalize_hex_color(" 4A9EFF "), Some("#4A9EFF".to_owned()));
        assert_eq!(normalize_hex_color("#12345"), None);
        assert_eq!(normalize_hex_color("#GGGGGG"), None);
        assert_eq!(normalize_hex_color(""), None);
    }

    #[test]
    fn workspace_name_prefers_the_display_name() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.workspace_name("Maham"), "Maham");

        prefs.workspace_display_name = "  Studio  ".to_owned();
        assert_eq!(prefs.workspace_name("Maham"), "Studio");
    }

    #[test]
    fn push_recent_search_trims_dedupes_and_keeps_newest_first() {
        let mut prefs = Preferences::default();
        prefs.push_recent_search("  roadmap  ");
        prefs.push_recent_search("Design");
        prefs.push_recent_search("ROADMAP");
        prefs.push_recent_search("   ");

        assert_eq!(prefs.recent_searches, ["ROADMAP", "Design"]);
    }

    #[test]
    fn recent_lists_track_pin_and_remove() {
        let mut prefs = Preferences::default();
        prefs.push_recent_list("Work/Design");
        prefs.push_recent_list("Personal/Errands");
        prefs.push_recent_list("work/design");
        assert_eq!(prefs.recent_lists, ["work/design", "Personal/Errands"]);

        prefs.pin_recent_list("Work/Design");
        prefs.pin_recent_list("work/design");
        assert_eq!(prefs.pinned_recents, ["Work/Design"]);

        prefs.unpin_recent_list("work/design");
        assert!(prefs.pinned_recents.is_empty());

        prefs.pin_recent_list("Personal/Errands");
        prefs.remove_recent_list("personal/errands");
        assert!(!prefs
            .recent_lists
            .iter()
            .any(|list| list.eq_ignore_ascii_case("Personal/Errands")));
        assert!(prefs.pinned_recents.is_empty());

        let normalized = normalize_recent_lists(
            vec![
                "Work/Design".to_owned(),
                "work/design".to_owned(),
                "bad//key".to_owned(),
                "Personal/Errands".to_owned(),
            ],
            MAX_RECENT_LISTS,
        );
        assert_eq!(normalized, ["Work/Design", "Personal/Errands"]);
    }

    #[test]
    fn recent_searches_keep_the_eight_newest_queries() {
        let mut prefs = Preferences::default();
        for index in 0..10 {
            prefs.push_recent_search(&format!("query {index}"));
        }

        assert_eq!(prefs.recent_searches.len(), MAX_RECENT_SEARCHES);
        assert_eq!(prefs.recent_searches.first().unwrap(), "query 9");
        assert!(!prefs.recent_searches.iter().any(|query| query == "query 0"));
    }

    #[test]
    fn stored_recent_searches_are_trimmed_deduped_and_capped() {
        let prefs = Preferences::from_json(
            r#"{"recent_searches": [" Work ", "", "work", "HOME", "home", "a", "b", "c", "d", "e", "f", "g"]}"#,
        )
        .expect("preferences with recent searches");

        assert_eq!(
            prefs.recent_searches,
            ["Work", "HOME", "a", "b", "c", "d", "e", "f"]
        );
    }

    #[test]
    fn save_search_trims_dedupes_and_names_after_the_query() {
        let mut prefs = Preferences::default();
        assert!(prefs.save_search("  roadmap  "));
        assert_eq!(
            prefs.saved_searches,
            [SavedSearch {
                id: "roadmap".to_owned(),
                name: "roadmap".to_owned(),
                query: "roadmap".to_owned(),
            }]
        );
        assert!(!prefs.save_search("ROADMAP"));
        assert!(!prefs.save_search("   "));
        assert_eq!(prefs.saved_searches.len(), 1);

        prefs.remove_saved_search("roadmap");
        assert!(prefs.saved_searches.is_empty());
    }

    #[test]
    fn saved_searches_keep_the_twenty_newest_queries() {
        let mut prefs = Preferences::default();
        for index in 0..25 {
            assert!(prefs.save_search(&format!("query {index}")));
        }

        assert_eq!(prefs.saved_searches.len(), MAX_SAVED_SEARCHES);
        assert_eq!(prefs.saved_searches.first().unwrap().query, "query 24");
        assert!(!prefs
            .saved_searches
            .iter()
            .any(|saved| saved.query == "query 0"));
    }

    #[test]
    fn stored_saved_searches_are_trimmed_deduped_and_capped() {
        let mut entries = vec![
            r#"{"id": "", "name": " Roadmap ", "query": " roadmap "}"#.to_owned(),
            r#"{"id": "design", "name": "Roadmap again", "query": "ROADMAP"}"#.to_owned(),
            r#"{"id": "", "name": " ", "query": "empty name"}"#.to_owned(),
            r#"{"id": "blank", "name": "Blank", "query": "   "}"#.to_owned(),
        ];
        for index in 0..22 {
            entries.push(format!(
                r#"{{"id": "", "name": "Search {index}", "query": "query {index}"}}"#
            ));
        }
        let json = format!(r#"{{"saved_searches": [{}]}}"#, entries.join(","));
        let prefs = Preferences::from_json(&json).expect("preferences with saved searches");

        assert_eq!(prefs.saved_searches.len(), MAX_SAVED_SEARCHES);
        assert_eq!(
            prefs.saved_searches.first().unwrap(),
            &SavedSearch {
                id: "roadmap".to_owned(),
                name: "Roadmap".to_owned(),
                query: "roadmap".to_owned(),
            }
        );
        assert_eq!(prefs.saved_searches[1].query, "query 0");
        assert!(prefs
            .saved_searches
            .iter()
            .all(|saved| !saved.name.is_empty() && !saved.query.is_empty()));
        assert_eq!(
            prefs
                .saved_searches
                .iter()
                .filter(|saved| saved.query.eq_ignore_ascii_case("roadmap"))
                .count(),
            1
        );
    }

    #[test]
    fn diagnostics_include_build_facts_and_respect_workspace_redaction() {
        let app = AppDiagnostics {
            version: "0.5.0",
            build: "debug",
            os: "windows",
            arch: "x86_64",
        };
        let workspace = Path::new(r"C:\Users\Alex\Maham");

        let hidden = build_bug_report(
            &app,
            Some(workspace),
            "Saving a task fails",
            "Open a list and press Save.",
            DiagnosticOptions::default(),
        );
        assert!(hidden.contains("Version: 0.5.0"));
        assert!(hidden.contains("Build: debug"));
        assert!(hidden.contains("Platform: windows x86_64"));
        assert!(hidden.contains("Summary\n-------\nSaving a task fails"));
        assert!(hidden.contains("no log buffer") || hidden.contains("not collected"));
        assert!(!hidden.contains("Alex"));
        assert!(hidden.contains("Workspace: hidden (not included)"));

        let shown = build_bug_report(
            &app,
            Some(workspace),
            "Saving a task fails",
            "Open a list and press Save.",
            DiagnosticOptions {
                include_workspace: true,
                include_logs: true,
            },
        );
        assert!(shown.contains(r"C:\Users\Alex\Maham"));
        assert!(shown.contains("no log lines to include"));
    }

    #[test]
    fn display_paths_drop_the_windows_verbatim_prefix() {
        assert_eq!(
            display_local_path(Path::new(r"\\?\C:\Users\Alex\Maham")),
            r"C:\Users\Alex\Maham"
        );
        assert_eq!(
            display_local_path(Path::new(r"C:\Users\Alex\Maham")),
            r"C:\Users\Alex\Maham"
        );
    }

    #[test]
    fn diagnostics_say_when_no_workspace_is_open() {
        let app = AppDiagnostics::current();
        let text = build_diagnostics(&app, None, DiagnosticOptions::default());
        assert!(text.contains(CURRENT_VERSION));
        assert!(text.contains("Workspace: no workspace open"));
        assert!(text.contains("No telemetry or Maham server"));
    }

    #[test]
    fn whats_new_preferences_round_trip_and_normalize() {
        let prefs = Preferences::from_json(r#"{"whats_new_seen_version": " 0.5.0 "}"#)
            .expect("preferences load");
        assert_eq!(prefs.whats_new_seen_version, "0.5.0");
        assert_eq!(
            Preferences::from_json(&prefs.to_json().expect("preferences serialize")),
            Some(prefs)
        );
    }

    #[test]
    fn centered_column_keeps_the_full_page_height() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1200.0, 800.0),
            )),
            ..Default::default()
        };

        let mut column_height = 0.0;
        let mut scroll_height = 0.0;
        let mut output = ctx.run_ui(raw, |ui| {
            centered_column(ui, CONTENT_WIDTH, |column| {
                column_height = column.available_height();
                column.label("Settings");
                column.add_space(SPACE_5);
                let scroll =
                    ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(column, |ui| {
                            ui.label("content");
                        });
                scroll_height = scroll.inner_rect.height();
            });
        });
        output.textures_delta.clear();

        assert!(
            column_height > 700.0,
            "settings column was only {column_height}px tall"
        );
        assert!(
            scroll_height > 600.0,
            "settings scroll area was only {scroll_height}px tall"
        );
    }

    #[test]
    fn default_dashboard_cards_include_every_chart_card() {
        let prefs = Preferences::default();
        for id in [
            "status_donut",
            "priority_bars",
            "assignee_stack",
            "status_timeline",
            "time_tracked",
        ] {
            assert!(
                prefs.dashboard_cards.iter().any(|card| card.kind == id),
                "default dashboard cards are missing {id}"
            );
        }
        let mut unique: Vec<String> = prefs
            .dashboard_cards
            .iter()
            .map(|card| card.id.clone())
            .collect();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), prefs.dashboard_cards.len());
    }

    #[test]
    fn dashboard_chart_cards_round_trip_through_preferences() {
        let cards = vec![
            "status_donut".to_owned(),
            "priority_bars".to_owned(),
            "assignee_stack".to_owned(),
            "status_timeline".to_owned(),
            "time_tracked".to_owned(),
        ];
        let json = serde_json::json!({ "dashboard_cards": cards }).to_string();
        let prefs = Preferences::from_json(&json).expect("chart card preferences load");
        // Legacy string lists migrate to per-instance configs.
        let kinds: Vec<&str> = prefs
            .dashboard_cards
            .iter()
            .map(|card| card.kind.as_str())
            .collect();
        assert_eq!(kinds, cards.iter().map(String::as_str).collect::<Vec<_>>());
        let round_trip = Preferences::from_json(&prefs.to_json().expect("preferences serialize"))
            .expect("round-trip preferences load");
        assert_eq!(round_trip.dashboard_cards, prefs.dashboard_cards);
    }

    #[test]
    fn billable_rate_defaults_and_clamps() {
        let prefs = Preferences::from_json(r#"{"billable_rate": -8}"#).expect("preferences load");
        assert_eq!(prefs.billable_rate, 0.0);

        let prefs =
            Preferences::from_json(r#"{"billable_rate": 50000}"#).expect("preferences load");
        assert_eq!(prefs.billable_rate, 10_000.0);

        let prefs = Preferences::from_json(r#"{"billable_rate": 95.5}"#).expect("preferences load");
        let json = prefs.to_json().expect("preferences serialize");
        assert_eq!(
            Preferences::from_json(&json)
                .expect("round-trip")
                .billable_rate,
            95.5
        );
    }
}
