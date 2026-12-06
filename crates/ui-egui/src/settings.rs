//! Persisted presentation preferences and the settings page.
//!
//! Preferences are pure presentation state: they change how the UI looks and
//! behaves but never touch task files. The host shell stores them through
//! [`crate::Platform`], so this module stays free of file I/O.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use egui::{
    vec2, Align, CentralPanel, Color32, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea,
    Stroke, Ui,
};
use maham_engine::{Engine, Theme};
use serde::{Deserialize, Serialize};

use crate::fonts;
use crate::theme::{
    AccentScheme, Tokens, CONTROL_HEIGHT, RADIUS_LG, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_5,
};
use crate::widgets::{self, ButtonStyle, Icon};

const CONTENT_WIDTH: f32 = 760.0;

const SCALES: [(f32, &str); 4] = [(0.9, "90%"), (1.0, "100%"), (1.1, "110%"), (1.25, "125%")];

/// How many queries the search overlay remembers.
const MAX_RECENT_SEARCHES: usize = 8;

/// How many named searches the user can keep.
const MAX_SAVED_SEARCHES: usize = 20;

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
    /// Id of the saved view tab the user last selected.
    pub active_view: String,
    /// Show completed tasks under their own heading.
    pub group_completed: bool,
    /// Current list grouping: status, assignee, priority, due, tags, field id, or none.
    pub group_by: String,
    /// Reverse the order of groups in the list.
    pub group_descending: bool,
    /// Keep groups with no matching tasks visible.
    pub show_empty_groups: bool,
    /// List row density: compact, medium, or tall.
    pub row_height: String,
    /// Board card density: compact, medium, or large.
    #[serde(default = "default_board_card_size")]
    pub board_card_size: String,
    /// Show subtasks nested under their parent in the list.
    pub show_subtasks: bool,
    /// Pre-fill the new-task dialog with the list currently being viewed.
    pub new_tasks_in_current_list: bool,
    /// Show absolute due dates instead of Today, Tomorrow, and weekdays.
    #[serde(default)]
    pub absolute_dates: bool,
    /// First day of the week: `"sunday"` or `"monday"`.
    #[serde(default = "default_week_start")]
    pub week_start: String,
    /// Spaces the user has collapsed in the sidebar.
    pub collapsed_spaces: Vec<String>,
    /// Folders the user has collapsed in the sidebar.
    pub collapsed_folders: Vec<String>,
    /// Show the hierarchy-only Spaces sidebar instead of the Home sidebar.
    pub spaces_sidebar: bool,
    /// Millisecond timestamp of the last time the Inbox was marked read.
    pub last_inbox_seen: i64,
    /// Enabled Home cards in display order.
    pub home_cards: Vec<String>,
    /// Enabled Dashboard cards in display order.
    #[serde(default = "default_dashboard_cards")]
    pub dashboard_cards: Vec<String>,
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
    /// Named queries pinned in the global search overlay, newest first.
    #[serde(default)]
    pub saved_searches: Vec<SavedSearch>,
}

fn default_dashboard_cards() -> Vec<String> {
    [
        "stats", "status", "priority", "goals", "workload", "activity",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn default_board_card_size() -> String {
    "medium".to_owned()
}

fn default_week_start() -> String {
    WeekStart::Sunday.preference().to_owned()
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
            active_view: String::new(),
            group_completed: true,
            group_by: "status".to_owned(),
            group_descending: false,
            show_empty_groups: false,
            row_height: "medium".to_owned(),
            board_card_size: default_board_card_size(),
            show_subtasks: true,
            new_tasks_in_current_list: true,
            absolute_dates: false,
            week_start: default_week_start(),
            collapsed_spaces: Vec::new(),
            collapsed_folders: Vec::new(),
            spaces_sidebar: false,
            last_inbox_seen: 0,
            home_cards: vec![
                "recents".to_owned(),
                "agenda".to_owned(),
                "my_work".to_owned(),
                "assigned".to_owned(),
            ],
            dashboard_cards: default_dashboard_cards(),
            wip_limits: BTreeMap::new(),
            dashboard_note: String::new(),
            dashboard_bookmark: DashboardBookmark::default(),
            recent_searches: Vec::new(),
            saved_searches: Vec::new(),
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

    fn sanitized(mut self) -> Self {
        if !self.scale.is_finite() {
            self.scale = 1.0;
        }
        self.scale = self.scale.clamp(0.8, 1.4);
        self.board_card_size = match self.board_card_size.trim() {
            "compact" => "compact".to_owned(),
            "large" => "large".to_owned(),
            _ => "medium".to_owned(),
        };
        self.week_start = WeekStart::from_preference(&self.week_start)
            .preference()
            .to_owned();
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
        self.dashboard_cards = self
            .dashboard_cards
            .into_iter()
            .map(|card| card.trim().to_owned())
            .filter(|card| !card.is_empty() && seen.insert(card.clone()))
            .collect();
        self.recent_searches = normalize_recent_searches(self.recent_searches);
        self.saved_searches = normalize_saved_searches(self.saved_searches);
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

/// Actions the settings page asks the app to perform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsAction {
    Close,
    OpenWorkspace,
    Refresh,
    SyncGit,
    ResetDefaults,
    DeleteTaskTemplate(String),
}

#[derive(Debug, Default)]
pub struct SettingsPage {
    open: bool,
}

impl SettingsPage {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &Engine,
        prefs: &mut Preferences,
        can_pick_folder: bool,
    ) -> Option<SettingsAction> {
        let mut action = None;

        CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(tokens.bg)
                    .inner_margin(Margin::symmetric(32, 22)),
            )
            .show(ui, |ui| {
                let width = CONTENT_WIDTH.min(ui.available_width());
                centered_column(ui, width, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Settings")
                                    .font(fonts::semibold(26.0))
                                    .color(tokens.text),
                            );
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
                    ui.add_space(SPACE_5);

                    ScrollArea::vertical()
                        .id_salt("settings-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            appearance(ui, tokens, prefs);
                            tasks(ui, tokens, prefs);
                            task_templates(ui, tokens, engine, &mut action);
                            workspace(ui, tokens, engine, can_pick_folder, &mut action);
                            about(ui, tokens, &mut action);
                            ui.add_space(SPACE_5);
                        });
                });
            });

        action
    }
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

fn appearance(ui: &mut Ui, tokens: &Tokens, prefs: &mut Preferences) {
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

fn about(ui: &mut Ui, tokens: &Tokens, action: &mut Option<SettingsAction>) {
    section(ui, tokens, "About", "Local-first by design.", |ui| {
        ui.horizontal(|ui| {
            widgets::brand_mark(ui, tokens, 22.0);
            ui.add_space(SPACE_1);
            ui.label(
                RichText::new("Maham")
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
            ui.label(
                RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                    .font(fonts::regular(11.5))
                    .color(tokens.text_faint),
            );
        });
        ui.add_space(SPACE_1);
        ui.label(
                RichText::new(
                    "Every task is a standalone Markdown file with YAML frontmatter, readable in Obsidian, VS Code, or any text editor.",
                )
                .font(fonts::regular(11.5))
                .color(tokens.text_muted),
            );
        ui.add_space(SPACE_4);
        if widgets::button(ui, tokens, "Reset settings", ButtonStyle::Secondary, false).clicked() {
            *action = Some(SettingsAction::ResetDefaults);
        }
    });
}

fn section(
    ui: &mut Ui,
    tokens: &Tokens,
    title: &str,
    description: &str,
    add: impl FnOnce(&mut Ui),
) {
    Frame::NONE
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
            active_view: "view-list".to_owned(),
            group_completed: false,
            group_by: "priority".to_owned(),
            group_descending: true,
            show_empty_groups: true,
            row_height: "compact".to_owned(),
            board_card_size: "large".to_owned(),
            show_subtasks: false,
            new_tasks_in_current_list: false,
            absolute_dates: true,
            week_start: "monday".to_owned(),
            collapsed_spaces: vec!["Work".to_owned()],
            collapsed_folders: vec!["Work/Website".to_owned()],
            spaces_sidebar: true,
            last_inbox_seen: 1_234_567,
            home_cards: vec!["recents".to_owned(), "goals".to_owned()],
            dashboard_cards: vec!["stats".to_owned(), "goals".to_owned()],
            wip_limits: BTreeMap::from([("todo".to_owned(), 2)]),
            dashboard_note: "Review the roadmap".to_owned(),
            dashboard_bookmark: DashboardBookmark {
                title: "Maham".to_owned(),
                url: "https://example.com/maham".to_owned(),
            },
            recent_searches: vec!["roadmap".to_owned(), "design".to_owned()],
            saved_searches: vec![SavedSearch {
                id: "roadmap".to_owned(),
                name: "Roadmap".to_owned(),
                query: "roadmap".to_owned(),
            }],
        };
        let json = prefs.to_json().expect("preferences serialize");
        assert_eq!(Preferences::from_json(&json), Some(prefs));
    }

    #[test]
    fn preferences_clamp_scale_and_fill_missing_fields() {
        let prefs = Preferences::from_json(r#"{"scale": 9.0}"#).expect("partial preferences");
        assert_eq!(prefs.scale, 1.4);
        assert_eq!(prefs.theme, Theme::Dark);
        assert_eq!(prefs.accent, AccentScheme::Violet);
        assert!(prefs.group_completed);
        assert_eq!(prefs.board_card_size, "medium");
        assert!(prefs.recent_searches.is_empty());
        assert!(prefs.saved_searches.is_empty());
        assert!(prefs.dashboard_note.is_empty());
        assert_eq!(prefs.dashboard_bookmark, DashboardBookmark::default());
        assert!(!prefs.absolute_dates);
        assert_eq!(prefs.week_start, "sunday");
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
    fn push_recent_search_trims_dedupes_and_keeps_newest_first() {
        let mut prefs = Preferences::default();
        prefs.push_recent_search("  roadmap  ");
        prefs.push_recent_search("Design");
        prefs.push_recent_search("ROADMAP");
        prefs.push_recent_search("   ");

        assert_eq!(prefs.recent_searches, ["ROADMAP", "Design"]);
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
}
