//! The right-hand inspector / Markdown editor.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use web_time::Instant;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, TimeZone, Utc, Weekday};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, Frame, Key, Label, Layout, Margin, Modifiers,
    Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder,
};
use maham_engine::{
    format_duration, list_name, list_space, parse_duration, Checklist, Command, Comment, Engine,
    FieldDef, FieldKind, FieldValue, LocationValue, Priority, Recurrence, RecurrenceFrequency,
    Status, Task, TaskPatch, TimeEntry,
};

use crate::fonts;
use crate::formats::{DateFormat, Formats};
use crate::markdown_format::{number_markdown_lines, prefix_markdown_lines, wrap_markdown};
use crate::settings::WeekStart;
use crate::theme::{Tokens, RADIUS_LG, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

const AUTOSAVE_DELAY: Duration = Duration::from_millis(650);

/// Presentation values the app injects into the editor each frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditorOptions {
    pub formats: Formats,
    pub week_start: WeekStart,
    /// Local date supplied by the app; Labs phrases resolve against it.
    pub today: NaiveDate,
    /// Whether the Dates field accepts natural-language phrases.
    pub natural_language_dates: bool,
}

/// A closed-status choice collected by the inspector. The app applies the
/// close-warning gate before any status write, so the editor never bypasses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingStatusChange {
    pub key: String,
    pub status: String,
}

/// A due-date move collected by the inspector, in whole days. The app offers to
/// shift dependent tasks once the primary update has been written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueShiftRequest {
    pub key: String,
    pub days: i64,
}

#[derive(Default)]
pub struct EditorState {
    task_key: Option<String>,
    title: String,
    body: String,
    body_selection: Option<(usize, usize)>,
    tags: Vec<String>,
    assignees: Vec<String>,
    watchers: Vec<String>,
    checklists: Vec<Checklist>,
    due_text: String,
    start_text: String,
    reminder_text: String,
    tag_input: String,
    assignee_input: String,
    assignee_menu: bool,
    subtask_input: String,
    checklist_inputs: BTreeMap<String, String>,
    checklist_name_edit: Option<String>,
    checklist_name_draft: String,
    checklist_item_edit: Option<(String, String)>,
    checklist_item_draft: String,
    checklist_focus: Option<String>,
    collapsed_checklists: BTreeSet<String>,
    checklist_confirm: Option<ChecklistConfirm>,
    checklist_due_draft: String,
    attach_requested: bool,
    expand_requested: bool,
    open_window_requested: bool,
    duplicate_requested: bool,
    merge_requested: bool,
    expanded: bool,
    attachment_preview: Option<String>,
    open_attachment_request: Option<String>,
    attachment_zoom: Option<f32>,
    attachment_rotation: f32,
    attachment_flip_h: bool,
    attachment_flip_v: bool,
    attachment_compare_original: bool,
    collapsed_sections: BTreeSet<String>,
    cover_picker: bool,
    textures: BTreeMap<String, egui::TextureHandle>,
    dirty: bool,
    last_edit: Option<Instant>,
    confirm_delete: bool,
    due_invalid: bool,
    start_invalid: bool,
    title_error: bool,
    base: Option<Task>,
    field_drafts: BTreeMap<String, String>,
    field_errors: BTreeMap<String, String>,
    comment_draft: String,
    comment_search_open: bool,
    comment_search_focus: bool,
    comment_query: String,
    comment_filter: CommentFilter,
    reply_target: Option<String>,
    reply_draft: String,
    reply_focus: bool,
    editing_comment: Option<String>,
    edit_draft: String,
    focus_edit: bool,
    open_comment_tools: Option<String>,
    hovered_comment: Option<String>,
    time_estimate_text: String,
    time_estimate_invalid: bool,
    time_dialog: Option<TimeEntryDialog>,
    dates_page: DatesPage,
    date_picker_month: Option<NaiveDate>,
    /// A closed-status click waiting for the app's completion warning.
    pending_status: Option<PendingStatusChange>,
    /// A due-date move waiting for the app's dependent-reschedule prompt.
    pending_due_shift: Option<DueShiftRequest>,
    /// First day of the week from preferences; set by [`EditorState::show`].
    week_start: WeekStart,
    /// Local date injected by the app, so Labs date phrases stay deterministic.
    today: NaiveDate,
    /// Whether Labs natural-language date phrases are enabled.
    natural_language_dates: bool,
    /// Date, clock, zone, and currency presentation; set by [`EditorState::show`].
    formats: Formats,
    tab: EditorTab,
}

/// Which sheet the Dates popover is showing. Repeat and Remind drill in
/// without opening a nested popup layer, which would dismiss the parent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum DatesPage {
    #[default]
    Main,
    StartDate,
    DueDate,
    Repeat,
    Remind,
}

#[derive(Clone, Copy)]
enum BodyFormat {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Heading1,
    Heading2,
    Bullet,
    Numbered,
    Quote,
}

#[derive(Debug, Clone, Default)]
struct TimeEntryDialog {
    entry: Option<String>,
    start: String,
    duration: String,
    description: String,
    billable: bool,
    tags: String,
    error: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum CommentFilter {
    #[default]
    All,
    Open,
    Resolved,
}

impl CommentFilter {
    fn label(self) -> &'static str {
        match self {
            CommentFilter::All => "All comments",
            CommentFilter::Open => "Open comments",
            CommentFilter::Resolved => "Resolved comments",
        }
    }
}

/// A comment interaction collected while painting, then applied after the
/// feed so rendering never holds a mutable engine borrow.
enum CommentAction {
    Delete(String),
    React(String, String),
    Assign(String, Option<String>),
    Resolve(String, bool),
    ReplyTo(String),
    Edit(String),
    SaveEdit,
    CancelEdit,
    SendReply,
    CancelReply,
}

const COMMENT_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "🎉", "🚀", "👀"];

/// Inline confirmation for checklist actions that create or delete tasks.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ChecklistConfirm {
    DeleteChecklist {
        checklist_id: String,
        name: String,
        items: usize,
    },
    ItemToSubtask {
        checklist_id: String,
        item_id: String,
        text: String,
    },
    SubtaskToItem {
        parent: String,
        child: String,
        title: String,
        checklist_id: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum EditorTab {
    #[default]
    Properties,
    Activity,
    Comments,
    Files,
    Time,
    Relationships,
}

impl EditorState {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Hands a closed-status click to the app, which owns the warning dialog.
    pub fn take_pending_status(&mut self) -> Option<PendingStatusChange> {
        self.pending_status.take()
    }

    /// Hands a due-date move to the app, which owns the dependent prompt.
    pub fn take_due_shift(&mut self) -> Option<DueShiftRequest> {
        self.pending_due_shift.take()
    }

    pub fn load(&mut self, task: &Task) {
        self.task_key = Some(task.key());
        self.title = task.title.clone();
        self.body = task.body.clone();
        self.tags = task.tags.clone();
        self.assignees = task.assignees.clone();
        self.watchers = task.watchers.clone();
        self.checklists = task.checklists.clone();
        self.due_text = task
            .due_date
            .map(|date| date.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        self.start_text = task
            .start_date
            .map(|date| date.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        self.reminder_text = task
            .reminders
            .iter()
            .find_map(|reminder| reminder.at)
            .map(|at| {
                at.with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_default();
        self.tag_input.clear();
        self.assignee_input.clear();
        self.assignee_menu = false;
        self.open_window_requested = false;
        self.duplicate_requested = false;
        self.subtask_input.clear();
        self.checklist_inputs.clear();
        self.checklist_name_edit = None;
        self.checklist_name_draft.clear();
        self.checklist_item_edit = None;
        self.checklist_item_draft.clear();
        self.checklist_focus = None;
        self.checklist_confirm = None;
        self.checklist_due_draft.clear();
        self.dirty = false;
        self.last_edit = None;
        self.confirm_delete = false;
        self.due_invalid = false;
        self.start_invalid = false;
        self.title_error = false;
        self.base = Some(task.clone());
        self.field_drafts = task
            .fields
            .iter()
            .map(|(id, value)| (id.clone(), field_value_text(value)))
            .collect();
        self.field_errors.clear();
        self.comment_draft.clear();
        self.comment_search_open = false;
        self.comment_search_focus = false;
        self.comment_query.clear();
        self.comment_filter = CommentFilter::All;
        self.time_estimate_text = task
            .time_estimate
            .map(maham_engine::format_duration)
            .unwrap_or_default();
        self.time_estimate_invalid = false;
        self.time_dialog = None;
        self.reply_target = None;
        self.reply_draft.clear();
        self.editing_comment = None;
        self.edit_draft.clear();
        self.open_comment_tools = None;
        self.hovered_comment = None;
    }

    /// Keeps the inspector in step with engine selection and external edits.
    pub fn sync(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let selected_key = engine.selected_key().map(str::to_owned);
        if self.task_key != selected_key {
            // Save whatever was being edited before swapping documents.
            self.flush(engine, toast);
            match engine.selected_task().cloned() {
                Some(task) => self.load(&task),
                None => self.clear(),
            }
            return;
        }

        match engine.selected_task().cloned() {
            Some(task) => {
                if !self.dirty && self.base.as_ref() != Some(&task) {
                    self.load(&task);
                }
            }
            None if self.task_key.is_some() => self.clear(),
            None => {}
        }
    }

    /// Called after user input; schedules a debounced save.
    pub fn mark_edited(&mut self) {
        self.dirty = true;
        self.last_edit = Some(Instant::now());
        self.title_error = self.title.trim().is_empty();
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Consumes a pending native file-picker request.
    pub fn take_attach_request(&mut self) -> bool {
        std::mem::take(&mut self.attach_requested)
    }

    pub fn take_expand_request(&mut self) -> bool {
        std::mem::take(&mut self.expand_requested)
    }

    pub fn take_open_window_request(&mut self) -> bool {
        std::mem::take(&mut self.open_window_requested)
    }

    pub fn take_duplicate_request(&mut self) -> bool {
        std::mem::take(&mut self.duplicate_requested)
    }

    pub fn take_merge_request(&mut self) -> bool {
        std::mem::take(&mut self.merge_requested)
    }

    pub fn take_open_attachment_request(&mut self) -> Option<String> {
        self.open_attachment_request.take()
    }

    pub fn set_expanded(&mut self, expanded: bool) {
        self.expanded = expanded;
    }

    pub fn maybe_autosave(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        if !self.dirty {
            return;
        }
        if self.task_key.is_none() {
            return;
        }
        if self.title.trim().is_empty() {
            self.title_error = true;
            return;
        }
        let Some(last_edit) = self.last_edit else {
            return;
        };
        if last_edit.elapsed() < AUTOSAVE_DELAY {
            return;
        }
        self.save_title_and_body(engine, toast);
    }

    /// Immediately writes pending title/body changes (selection changes and
    /// Ctrl/Cmd+S). Uses the previous title if the field was temporarily empty.
    pub fn flush(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        if !self.dirty || self.task_key.is_none() {
            return;
        }
        if self.title.trim().is_empty() {
            if let Some(base) = &self.base {
                self.title = base.title.clone();
                self.title_error = false;
            }
        }
        if self.title.trim().is_empty() {
            return;
        }
        self.save_title_and_body(engine, toast);
    }

    fn save_title_and_body(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let Some(key) = self.task_key.clone() else {
            return;
        };
        let patch = TaskPatch {
            title: Some(self.title.trim().to_owned()),
            body: Some(self.body.clone()),
            ..Default::default()
        };
        match engine.execute(Command::UpdateTask {
            key: key.clone(),
            patch,
        }) {
            Ok(_) => {
                self.dirty = false;
                self.last_edit = None;
                self.title_error = false;
                if let Some(task) = engine.task(&key) {
                    self.base = Some(task.clone());
                    self.title = task.title.clone();
                }
            }
            Err(err) => {
                toast.error(format!("Could not save task: {err}"));
                // Stop retrying until the next edit.
                self.last_edit = None;
            }
        }
    }

    fn dispatch_meta_patch(
        &mut self,
        engine: &mut Engine,
        toast: &mut ToastState,
        patch: TaskPatch,
    ) -> bool {
        let Some(key) = self.task_key.clone() else {
            return false;
        };
        let previous_due = engine.task(&key).and_then(|task| task.due_date);
        let requested_due = patch.due_date;
        match engine.execute(Command::UpdateTask {
            key: key.clone(),
            patch,
        }) {
            Ok(_) => {
                if let (Some(previous), Some(Some(next))) = (previous_due, requested_due) {
                    let days = maham_engine::day_delta(previous, next);
                    if days != 0 {
                        self.pending_due_shift = Some(DueShiftRequest {
                            key: key.clone(),
                            days,
                        });
                    }
                }
                if let Some(task) = engine.task(&key) {
                    self.base = Some(task.clone());
                    self.tags = task.tags.clone();
                    self.assignees = task.assignees.clone();
                    self.watchers = task.watchers.clone();
                    self.checklists = task.checklists.clone();
                }
                true
            }
            Err(err) => {
                toast.error(format!("Could not update task: {err}"));
                false
            }
        }
    }

    /// Pulls checklist state back after a dedicated checklist command. Title,
    /// body, and other drafts stay untouched so an in-flight autosave is safe.
    fn sync_checklists(&mut self, engine: &Engine) {
        let Some(key) = self.task_key.as_deref() else {
            return;
        };
        if let Some(task) = engine.task(key) {
            self.base = Some(task.clone());
            self.checklists = task.checklists.clone();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        options: EditorOptions,
    ) {
        self.week_start = options.week_start;
        self.today = options.today;
        self.natural_language_dates = options.natural_language_dates;
        self.formats = options.formats;
        let Some(task) = engine.selected_task().cloned() else {
            if self.task_key.is_some() {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.28);
                    ui.label(
                        RichText::new("This task no longer exists")
                            .font(fonts::semibold(14.0))
                            .color(tokens.text),
                    );
                    ui.add_space(SPACE_2);
                    ui.label(
                        RichText::new("It may have been deleted or moved to another workspace.")
                            .font(fonts::regular(12.0))
                            .color(tokens.text_faint),
                    );
                    ui.add_space(SPACE_3);
                    if widgets::button(ui, tokens, "Close panel", ButtonStyle::Secondary, false)
                        .clicked()
                    {
                        self.task_key = None;
                        let _ = engine.execute(Command::SelectTask { key: None });
                    }
                });
            } else {
                widgets::empty_inspector(ui, tokens);
            }
            return;
        };
        if self.task_key.as_deref() != Some(task.key().as_str()) {
            self.load(&task);
        }

        if self.tab == EditorTab::Properties && self.confirm_delete {
            egui::Panel::bottom("inspector-delete-confirm")
                .resizable(false)
                .frame(
                    Frame::NONE
                        .fill(tokens.panel)
                        .inner_margin(Margin::symmetric(0, 8)),
                )
                .show(ui, |ui| {
                    let rect = ui.available_rect_before_wrap();
                    ui.painter()
                        .hline(rect.x_range(), rect.top(), Stroke::new(1.0, tokens.border));
                    ui.add_space(SPACE_2);
                    self.show_delete_confirm(ui, tokens, engine, toast);
                });
        }

        self.show_header(ui, tokens, engine, toast, &task);
        if self.tab == EditorTab::Properties {
            self.show_cover(ui, tokens, engine, toast);
        }
        ui.add_space(4.0);

        ui.horizontal_top(|ui| {
            // Reserve the rail exactly. Letting the rail's 28 px buttons
            // overflow a narrower remainder made the resizable panel request
            // a few extra pixels every pass, so it crept wider on each frame.
            ui.spacing_mut().item_spacing.x = 0.0;
            let rail_width = 36.0;
            let rail_gap = 9.0;
            let rail_pad = 2.0;
            let body_pad = match self.tab {
                EditorTab::Properties => 42.0,
                _ => 17.0,
            };
            let content_width =
                (ui.available_width() - rail_width - rail_gap - rail_pad - body_pad - 1.0)
                    .max(220.0);
            ui.add_space(body_pad);
            ui.allocate_ui_with_layout(
                vec2(content_width, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| match self.tab {
                    EditorTab::Properties => {
                        self.show_properties_tab(ui, tokens, engine, toast, &task)
                    }
                    EditorTab::Activity => self.show_activity_tab(ui, tokens, &task),
                    EditorTab::Comments => self.show_comments_tab(ui, tokens, engine, toast, &task),
                    EditorTab::Files => self.show_files_tab(ui, tokens, engine, toast),
                    EditorTab::Time => {
                        self.show_time_tab(ui, tokens, engine, toast, self.week_start)
                    }
                    EditorTab::Relationships => {
                        self.show_dependencies(ui, tokens, engine, toast);
                        self.show_relationships(ui, tokens, engine, toast);
                    }
                },
            );
            ui.add_space(rail_gap);
            ui.allocate_ui_with_layout(
                vec2(rail_width, ui.available_height()),
                Layout::top_down(Align::Center),
                |ui| {
                    self.show_tools_rail(ui, tokens);
                },
            );
            ui.add_space(rail_pad);
        });
    }

    fn show_properties_tab(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        task: &Task,
    ) {
        egui::ScrollArea::vertical()
            .id_salt("inspector-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(18.0);
                self.show_task_meta(ui, tokens, task, engine);
                ui.add_space(12.0);
                self.show_title(ui, tokens);

                ui.add_space(16.0);
                self.show_status(ui, tokens, engine, toast);
                self.show_assignees(ui, tokens, engine, toast);
                self.show_due_date(ui, tokens, engine, toast);
                self.show_priority(ui, tokens, engine, toast);
                self.show_time_estimate(ui, tokens, engine, toast);
                self.show_tags(ui, tokens, engine, toast);
                self.show_watchers(ui, tokens, engine, toast);

                ui.add_space(SPACE_4);
                widgets::divider(ui, tokens);

                self.show_notes(ui, tokens);
                self.show_custom_fields(ui, tokens, engine, toast, task);
                self.show_subtasks(ui, tokens, engine, toast);
                self.show_checklists(ui, tokens, engine, toast);
                ui.add_space(SPACE_3);
            });
    }

    fn show_comments_tab(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        task: &Task,
    ) {
        let key = task.key();
        // A comment toolbar stays pinned while one of its menus is open, so
        // the menu doesn't dismiss itself when the pointer leaves the row.
        if !egui::Popup::is_any_open(ui.ctx()) {
            self.open_comment_tools = None;
        }
        egui::Panel::bottom("comments-composer")
            .exact_size(174.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin {
                left: 0,
                right: 17,
                top: 0,
                bottom: 0,
            }))
            .show(ui, |ui| {
                self.show_comment_composer(ui, tokens, engine, toast, &key);
            });

        let width = ui.available_width();
        let (header, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let header_top = header.top() + 5.0;
        let comments =
            ui.painter()
                .layout_no_wrap("Comments".to_owned(), fonts::semibold(14.0), tokens.text);
        ui.painter().galley(
            pos2(header.left(), header_top),
            comments.clone(),
            tokens.text,
        );
        ui.painter().text(
            pos2(header.left() + comments.size().x + 8.0, header_top + 1.0),
            Align2::LEFT_TOP,
            format!(
                "Created {}",
                task.created_at.with_timezone(&Local).format("%-d %b %Y")
            ),
            fonts::regular(11.0),
            tokens.text_faint,
        );
        let count = task.comments.len();
        let icon_y = header.top() + 13.0;
        let search = comment_header_icon(
            ui,
            tokens,
            pos2(header.right() - 93.5, icon_y),
            Icon::Search,
            tokens.text_muted,
            "Search comments",
        );
        if search.clicked() {
            self.comment_search_open = !self.comment_search_open;
            self.comment_search_focus = self.comment_search_open;
            if !self.comment_search_open {
                self.comment_query.clear();
            }
        }
        let bell_color = if count > 0 {
            tokens.accent
        } else {
            tokens.text_muted
        };
        let bell = comment_header_icon(
            ui,
            tokens,
            pos2(header.right() - 66.5, icon_y),
            Icon::Bell,
            bell_color,
            "Comment notifications",
        );
        if bell.clicked() {
            toast.info("Comment notifications aren't part of Maham yet");
        }
        ui.painter().text(
            pos2(header.right() - 50.0, icon_y),
            Align2::CENTER_CENTER,
            count.to_string(),
            fonts::medium(12.0),
            if count > 0 {
                tokens.accent
            } else {
                tokens.text_faint
            },
        );
        let filter = comment_header_icon(
            ui,
            tokens,
            pos2(header.right() - 25.5, icon_y),
            Icon::Sliders,
            tokens.text_muted,
            "Filter comments",
        );
        // The active filter is reflected in the icon colour.
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(pos2(header.right() - 25.5, icon_y), vec2(16.0, 16.0)),
            Icon::Sliders,
            if self.comment_filter != CommentFilter::All {
                tokens.accent
            } else {
                tokens.text_muted
            },
            tokens.bg,
        );
        egui::Popup::menu(&filter)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
            .show(|ui| {
                widgets::menu_ui(ui, tokens);
                for option in [
                    CommentFilter::All,
                    CommentFilter::Open,
                    CommentFilter::Resolved,
                ] {
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Check,
                        option.label(),
                        tokens.text,
                        self.comment_filter == option,
                    )
                    .clicked()
                    {
                        self.comment_filter = option;
                    }
                }
            });
        ui.painter().hline(
            (header.left() - 17.0)..=header.right(),
            header.bottom(),
            Stroke::new(1.0, tokens.border),
        );
        ui.add_space(6.0);

        if self.comment_search_open {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                let width = ui.available_width() - 8.0;
                let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
                ui.painter().rect(
                    rect,
                    CornerRadius::same(6),
                    tokens.panel_alt,
                    Stroke::new(1.0, tokens.border),
                    StrokeKind::Inside,
                );
                widgets::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        pos2(rect.left() + 14.0, rect.center().y),
                        vec2(13.0, 13.0),
                    ),
                    Icon::Search,
                    tokens.text_faint,
                    tokens.panel_alt,
                );
                let search_edit = ui
                    .put(
                        Rect::from_min_max(
                            pos2(rect.left() + 26.0, rect.top() + 4.0),
                            pos2(rect.right() - 26.0, rect.bottom() - 4.0),
                        ),
                        TextEdit::singleline(&mut self.comment_query)
                            .font(fonts::regular(12.0))
                            .text_color(tokens.text)
                            .hint_text("Search comments")
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .id_salt("comment-search"),
                    )
                    .accessible_name("Search comments");
                if self.comment_search_focus {
                    search_edit.request_focus();
                    self.comment_search_focus = false;
                }
                let close = ui.interact(
                    Rect::from_center_size(
                        pos2(rect.right() - 14.0, rect.center().y),
                        vec2(20.0, 20.0),
                    ),
                    ui.scope_id().with("comment-search-close"),
                    Sense::click(),
                );
                widgets::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        pos2(rect.right() - 14.0, rect.center().y),
                        vec2(9.0, 9.0),
                    ),
                    Icon::Close,
                    tokens.text_faint,
                    tokens.panel_alt,
                );
                if close.clicked() {
                    self.comment_search_open = false;
                    self.comment_query.clear();
                }
            });
            ui.add_space(4.0);
        }

        let comments = self
            .base
            .as_ref()
            .map(|task| task.comments.clone())
            .unwrap_or_default();
        let query = self.comment_query.trim().to_lowercase();
        let filter = self.comment_filter;
        let matches_query = |comment: &Comment| {
            query.is_empty()
                || comment.body.to_lowercase().contains(&query)
                || comment.author.to_lowercase().contains(&query)
        };
        let replies_of = |root: &str| -> Vec<Comment> {
            comments
                .iter()
                .filter(|comment| comment.parent.as_deref() == Some(root))
                .cloned()
                .collect()
        };
        let mut roots: Vec<Comment> = comments
            .iter()
            .filter(|comment| comment.parent.is_none())
            .filter(|comment| match filter {
                CommentFilter::All => true,
                CommentFilter::Open => !comment.resolved,
                CommentFilter::Resolved => comment.resolved,
            })
            .filter(|comment| {
                matches_query(comment) || replies_of(&comment.id).iter().any(matches_query)
            })
            .cloned()
            .collect();
        roots.sort_by_key(|comment| comment.created_at);

        let mut actions: Vec<CommentAction> = Vec::new();
        let activity_height = 98.0;
        let feed_height = (ui.available_height() - activity_height).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt("comments-scroll")
            .max_height(feed_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if roots.is_empty() {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(if query.is_empty() && filter == CommentFilter::All {
                            "No comments yet. Start the conversation below."
                        } else {
                            "No comments match this search or filter."
                        })
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                    );
                }
                for root in &roots {
                    self.show_comment_entry(ui, tokens, root, false, &task.assignees, &mut actions);
                    let replies = replies_of(&root.id);
                    for reply in &replies {
                        self.show_comment_entry(
                            ui,
                            tokens,
                            reply,
                            true,
                            &task.assignees,
                            &mut actions,
                        );
                    }
                    if self.reply_target.as_deref() == Some(root.id.as_str()) {
                        ui.horizontal_top(|ui| {
                            ui.add_space(40.0);
                            ui.vertical(|ui| {
                                let width = ui.available_width() - 8.0;
                                let mut response = None;
                                Frame::NONE
                                    .fill(tokens.panel_alt)
                                    .stroke(Stroke::new(1.0, tokens.border))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(width);
                                        response = Some(
                                            ui.add(
                                                TextEdit::multiline(&mut self.reply_draft)
                                                    .font(fonts::regular(12.0))
                                                    .text_color(tokens.text)
                                                    .hint_text("Write a reply")
                                                    .frame(Frame::NONE)
                                                    .margin(Margin::ZERO)
                                                    .desired_width(width)
                                                    .desired_rows(2)
                                                    .id_salt(("comment-reply", root.id.as_str())),
                                            ),
                                        );
                                    });
                                if self.reply_focus {
                                    if let Some(response) = &response {
                                        response.request_focus();
                                    }
                                    self.reply_focus = false;
                                }
                                ui.horizontal(|ui| {
                                    if widgets::button(
                                        ui,
                                        tokens,
                                        "Reply",
                                        ButtonStyle::Primary,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        actions.push(CommentAction::SendReply);
                                    }
                                    if widgets::button(
                                        ui,
                                        tokens,
                                        "Cancel",
                                        ButtonStyle::Ghost,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        actions.push(CommentAction::CancelReply);
                                    }
                                });
                            });
                        });
                    }
                    ui.add_space(10.0);
                }
            });

        // Latest activity block, pinned above the composer like ClickUp.
        let block = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 90.0));
        let line_left = block.left() - 17.0;
        let activity_left = block.left() + 11.0;
        let activity_right = block.left() + block.width() - 17.0;
        let line_y = block.top() + 14.0;
        ui.painter().hline(
            line_left..=activity_right,
            line_y,
            Stroke::new(1.0, tokens.border),
        );
        let created = task.created_at.with_timezone(&Local);
        let date_label = long_date(created.date_naive());
        let chip_galley =
            ui.painter()
                .layout_no_wrap(date_label, fonts::semibold(11.5), tokens.text);
        let chip = Rect::from_center_size(
            pos2((line_left + activity_right) / 2.0, line_y),
            vec2(chip_galley.size().x + 34.0, 19.0),
        );
        ui.painter().rect(
            chip,
            CornerRadius::same(10),
            tokens.bg,
            Stroke::new(1.0, tokens.border),
            StrokeKind::Inside,
        );
        ui.painter().galley(
            pos2(
                chip.left() + 11.0,
                chip.center().y - chip_galley.size().y / 2.0,
            ),
            chip_galley,
            tokens.text,
        );
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(pos2(chip.right() - 11.0, chip.center().y), vec2(9.0, 9.0)),
            Icon::ChevronDown,
            tokens.text,
            tokens.bg,
        );
        let activity_y = block.top() + 51.0;
        let activity_color = tokens.text_faint.gamma_multiply(1.1);
        ui.painter().text(
            pos2(activity_left, activity_y),
            Align2::LEFT_CENTER,
            "You created this task",
            fonts::regular(12.0),
            activity_color,
        );
        ui.painter().text(
            pos2(activity_right - 21.0, activity_y),
            Align2::RIGHT_CENTER,
            created.format("%-I:%M %p").to_string(),
            fonts::regular(11.0),
            activity_color,
        );
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(pos2(activity_right + 12.0, activity_y), vec2(10.0, 10.0)),
            Icon::ChevronDown,
            tokens.text_faint,
            tokens.bg,
        );

        for action in actions {
            let result = match action {
                CommentAction::Delete(comment) => engine.execute(Command::DeleteComment {
                    key: key.clone(),
                    comment,
                }),
                CommentAction::React(comment, emoji) => {
                    engine.execute(Command::ToggleCommentReaction {
                        key: key.clone(),
                        comment,
                        emoji: emoji.to_owned(),
                    })
                }
                CommentAction::Assign(comment, assignee) => {
                    engine.execute(Command::AssignComment {
                        key: key.clone(),
                        comment,
                        assignee,
                    })
                }
                CommentAction::Resolve(comment, resolved) => {
                    engine.execute(Command::ResolveComment {
                        key: key.clone(),
                        comment,
                        resolved,
                    })
                }
                CommentAction::ReplyTo(comment) => {
                    self.reply_target = Some(comment);
                    self.reply_draft.clear();
                    self.reply_focus = true;
                    continue;
                }
                CommentAction::Edit(comment) => {
                    if let Some(existing) = comments.iter().find(|existing| existing.id == comment)
                    {
                        self.edit_draft = existing.body.clone();
                    }
                    self.editing_comment = Some(comment);
                    self.focus_edit = true;
                    continue;
                }
                CommentAction::SaveEdit => {
                    let Some(comment) = self.editing_comment.take() else {
                        continue;
                    };
                    let body = self.edit_draft.trim().to_owned();
                    if body.is_empty() {
                        continue;
                    }
                    engine.execute(Command::EditComment {
                        key: key.clone(),
                        comment,
                        body,
                    })
                }
                CommentAction::CancelEdit => {
                    self.editing_comment = None;
                    continue;
                }
                CommentAction::SendReply => {
                    let Some(parent) = self.reply_target.clone() else {
                        continue;
                    };
                    let body = self.reply_draft.trim().to_owned();
                    if body.is_empty() {
                        continue;
                    }
                    let outcome = engine.execute(Command::AddReply {
                        key: key.clone(),
                        parent,
                        body,
                    });
                    if outcome.is_ok() {
                        self.reply_target = None;
                        self.reply_draft.clear();
                    }
                    outcome
                }
                CommentAction::CancelReply => {
                    self.reply_target = None;
                    self.reply_draft.clear();
                    continue;
                }
            };
            if let Err(err) = result {
                toast.error(format!("Could not update comment: {err}"));
            } else if let Some(task) = engine.task(&key) {
                self.base = Some(task.clone());
            }
        }
    }

    fn show_comment_entry(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        comment: &Comment,
        is_reply: bool,
        assignees: &[String],
        actions: &mut Vec<CommentAction>,
    ) {
        let indent = if is_reply { 40.0 } else { 0.0 };
        let avatar_size = if is_reply { 20.0 } else { 24.0 };
        let top = ui.cursor().min.y;
        let pinned = self.open_comment_tools.as_deref() == Some(comment.id.as_str());
        let tools_visible = pinned || self.hovered_comment.as_deref() == Some(comment.id.as_str());
        let entry = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(indent);
            let (avatar, _) =
                ui.allocate_exact_size(vec2(avatar_size, avatar_size), Sense::hover());
            ui.painter().circle_filled(
                avatar.center(),
                avatar_size / 2.0,
                if comment.resolved {
                    tokens.text_faint
                } else {
                    tokens.accent
                },
            );
            ui.painter().text(
                avatar.center(),
                Align2::CENTER_CENTER,
                comment
                    .author
                    .chars()
                    .next()
                    .unwrap_or('Y')
                    .to_uppercase()
                    .to_string(),
                fonts::semibold(if is_reply { 9.0 } else { 10.0 }),
                tokens.on_accent,
            );
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new(&comment.author)
                            .font(fonts::semibold(if is_reply { 11.5 } else { 12.5 }))
                            .color(tokens.text),
                    );
                    ui.label(
                        RichText::new(relative_time(comment.created_at))
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                    );
                    if comment.edited_at.is_some() {
                        ui.label(
                            RichText::new("edited")
                                .font(fonts::regular(10.0))
                                .color(tokens.text_faint),
                        );
                    }
                    if comment.resolved {
                        comment_chip(
                            ui,
                            "Resolved",
                            tokens.success,
                            tokens.success.gamma_multiply(0.16),
                        );
                    }
                    if let Some(assignee) = &comment.assigned_to {
                        comment_chip(
                            ui,
                            &format!("→ {assignee}"),
                            tokens.accent,
                            tokens.accent_soft,
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        comment_toolbar(
                            ui,
                            tokens,
                            comment,
                            is_reply,
                            assignees,
                            actions,
                            &mut self.open_comment_tools,
                            tools_visible,
                        );
                    });
                });

                if self.editing_comment.as_deref() == Some(comment.id.as_str()) {
                    ui.add_space(2.0);
                    let width = ui.available_width() - 8.0;
                    let mut response = None;
                    Frame::NONE
                        .fill(tokens.panel_alt)
                        .stroke(Stroke::new(1.0, tokens.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(width);
                            response = Some(
                                ui.add(
                                    TextEdit::multiline(&mut self.edit_draft)
                                        .font(fonts::regular(12.0))
                                        .text_color(tokens.text)
                                        .frame(Frame::NONE)
                                        .margin(Margin::ZERO)
                                        .desired_width(width)
                                        .desired_rows(2)
                                        .id_salt(("comment-edit", comment.id.as_str())),
                                ),
                            );
                        });
                    if self.focus_edit {
                        if let Some(response) = &response {
                            response.request_focus();
                        }
                        self.focus_edit = false;
                    }
                    ui.horizontal(|ui| {
                        if widgets::button(ui, tokens, "Save", ButtonStyle::Primary, false)
                            .clicked()
                        {
                            actions.push(CommentAction::SaveEdit);
                        }
                        if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                            .clicked()
                        {
                            actions.push(CommentAction::CancelEdit);
                        }
                    });
                } else {
                    ui.label(
                        RichText::new(&comment.body)
                            .font(fonts::regular(if is_reply { 12.0 } else { 12.5 }))
                            .color(if comment.resolved {
                                tokens.text_faint
                            } else {
                                tokens.text_muted
                            }),
                    );
                }

                if !comment.reactions.is_empty() {
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (emoji, count, mine) in reaction_groups(comment) {
                            let text = RichText::new(format!("{emoji} {count}"))
                                .font(fonts::regular(11.0))
                                .color(if mine {
                                    tokens.accent
                                } else {
                                    tokens.text_muted
                                });
                            let chip = Frame::NONE
                                .fill(if mine {
                                    tokens.accent_soft
                                } else {
                                    tokens.panel_alt
                                })
                                .stroke(Stroke::new(
                                    1.0,
                                    if mine {
                                        tokens.accent_border
                                    } else {
                                        tokens.border
                                    },
                                ))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(7, 2))
                                .show(ui, |ui| ui.label(text));
                            let response = chip
                                .response
                                .interact(Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if response.clicked() {
                                actions.push(CommentAction::React(comment.id.clone(), emoji));
                            }
                        }
                    });
                }

                if let Some(assignee) = &comment.assigned_to {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Assigned to {assignee}"))
                                .font(fonts::regular(10.0))
                                .color(tokens.text_faint),
                        );
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new("clear")
                                        .font(fonts::regular(10.0))
                                        .color(tokens.accent),
                                )
                                .sense(Sense::click()),
                            )
                            .clicked()
                        {
                            actions.push(CommentAction::Assign(comment.id.clone(), None));
                        }
                    });
                }
            });
        });
        if entry.response.contains_pointer() {
            self.hovered_comment = Some(comment.id.clone());
        } else if self.hovered_comment.as_deref() == Some(comment.id.as_str()) {
            self.hovered_comment = None;
        }
        if is_reply {
            let bottom = ui.cursor().min.y;
            ui.painter().vline(
                ui.max_rect().left() + indent - 16.0,
                (top + 6.0)..=(bottom - 4.0),
                Stroke::new(1.0, tokens.border),
            );
        }
        ui.add_space(8.0);
    }

    fn show_comment_composer(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        key: &str,
    ) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        let outer = Rect::from_min_size(ui.cursor().min, vec2(width, 118.0));
        ui.painter()
            .rect_filled(outer, CornerRadius::same(8), tokens.card);
        ui.add_space(5.0);

        // Comment / Post pills, 23 px tall with 7 px below.
        let (tabs, _) = ui.allocate_exact_size(vec2(width, 23.0), Sense::hover());
        let comment_galley =
            ui.painter()
                .layout_no_wrap("Comment".to_owned(), fonts::semibold(12.0), tokens.text);
        let pill = Rect::from_min_size(
            pos2(tabs.left() + 4.0, tabs.top()),
            vec2(comment_galley.size().x + 12.0, tabs.height()),
        );
        ui.painter()
            .rect_filled(pill, CornerRadius::same(6), tokens.panel_alt);
        ui.painter().galley(
            pos2(
                pill.left() + 6.0,
                pill.center().y - comment_galley.size().y / 2.0,
            ),
            comment_galley,
            tokens.text,
        );
        let post_rect = Rect::from_min_size(
            pos2(pill.right() + 6.0, tabs.top()),
            vec2(40.0, tabs.height()),
        );
        ui.painter().text(
            pos2(post_rect.left(), post_rect.center().y),
            Align2::LEFT_CENTER,
            "Post",
            fonts::regular(12.0),
            tokens.text_muted,
        );
        let post_response = ui.interact(
            post_rect,
            ui.scope_id().with("comment-post-tab"),
            Sense::click(),
        );
        if post_response.clicked() {
            toast.info("Posts aren't part of Maham yet");
        }

        ui.add_space(7.0);

        // The composer is one rounded box with the input above and the
        // toolbar below, matching ClickUp's comment composer.
        let (rect, _) = ui.allocate_exact_size(vec2(width, 80.0), Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(8),
            tokens.panel_alt.gamma_multiply(1.06),
            Stroke::new(1.0, tokens.border_strong.gamma_multiply(0.85)),
            StrokeKind::Inside,
        );
        let edit_rect = Rect::from_min_size(
            pos2(rect.left() + 10.0, rect.top() + 6.0),
            vec2(rect.width() - 20.0, 34.0),
        );
        ui.put(
            edit_rect,
            TextEdit::multiline(&mut self.comment_draft)
                .font(fonts::regular(13.0))
                .text_color(tokens.text)
                .hint_text("Write a comment")
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .desired_width(edit_rect.width())
                .desired_rows(1)
                .id_salt("editor-comment"),
        )
        .accessible_name("Write a comment");
        ui.advance_cursor_after_rect(rect);

        let cy = rect.bottom() - 20.0;
        // Left toolbar: add, emoji, attach, GIF, mention, @, card.
        let add = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 21.0, cy),
            15.0,
            Icon::Plus,
            "Add",
        );
        if add.clicked() {
            self.attach_requested = true;
        }
        let emoji = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 51.0, cy),
            15.0,
            Icon::Smile,
            "Emoji",
        );
        egui::Popup::menu(&emoji)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
            .show(|ui| {
                widgets::menu_ui(ui, tokens);
                ui.horizontal(|ui| {
                    for emoji in COMMENT_REACTIONS {
                        if ui
                            .selectable_label(false, RichText::new(emoji).size(16.0))
                            .clicked()
                        {
                            self.comment_draft.push_str(emoji);
                        }
                    }
                });
            });
        let attach = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 81.0, cy),
            12.0,
            Icon::Paperclip,
            "Attach a file",
        );
        if attach.clicked() {
            self.attach_requested = true;
        }
        let sticker = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 111.0, cy),
            14.0,
            Icon::SmilePlus,
            "Add a sticker",
        );
        if sticker.clicked() {
            toast.info("Stickers aren't part of Maham yet");
        }
        let gif = gif_button(ui, tokens, pos2(rect.left() + 141.0, cy));
        if gif.clicked() {
            toast.info("GIFs aren't part of Maham yet");
        }
        let mention = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 171.0, cy),
            14.0,
            Icon::Users,
            "Mention someone",
        );
        if mention.clicked() {
            self.comment_draft.push('@');
        }
        let at = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 201.0, cy),
            14.0,
            Icon::AtSign,
            "Insert a field",
        );
        if at.clicked() {
            toast.info("Fields aren't part of Maham yet");
        }
        let card = composer_icon(
            ui,
            tokens,
            pos2(rect.left() + 231.0, cy),
            16.0,
            Icon::Board,
            "Insert a card",
        );
        if card.clicked() {
            toast.info("Cards aren't part of Maham yet");
        }
        // Right toolbar: microphone and the split send button.
        let mic = composer_icon(
            ui,
            tokens,
            pos2(rect.right() - 78.0, cy),
            19.0,
            Icon::Mic,
            "Record a voice comment",
        );
        if mic.clicked() {
            toast.info("Voice comments aren't part of Maham yet");
        }
        let send_rect = Rect::from_min_size(
            pos2(rect.right() - 57.0, rect.bottom() - 33.0),
            vec2(58.0, 25.0),
        );
        let divider_x = send_rect.left() + 32.0;
        let send_response = ui.interact(
            Rect::from_min_max(send_rect.min, pos2(divider_x, send_rect.bottom())),
            ui.scope_id().with("comment-send"),
            Sense::click(),
        );
        send_response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Send comment"));
        let send_fill = if send_response.hovered() {
            tokens.panel_hover
        } else {
            tokens.border
        };
        ui.painter()
            .rect_filled(send_rect, CornerRadius::same(6), send_fill);
        ui.painter().vline(
            divider_x,
            (send_rect.top() + 5.0)..=(send_rect.bottom() - 5.0),
            Stroke::new(1.0, tokens.text_faint.gamma_multiply(0.5)),
        );
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(
                pos2(send_rect.left() + 13.0, send_rect.center().y),
                vec2(14.0, 14.0),
            ),
            Icon::Send,
            if self.comment_draft.trim().is_empty() {
                tokens.text_muted
            } else {
                tokens.text
            },
            send_fill,
        );
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(
                pos2(send_rect.right() - 18.0, send_rect.center().y),
                vec2(12.0, 12.0),
            ),
            Icon::ChevronDown,
            tokens.text_muted,
            send_fill,
        );
        let split = Rect::from_min_max(
            pos2(divider_x, send_rect.top()),
            pos2(send_rect.right(), send_rect.bottom()),
        );
        let split_response = ui.interact(
            split,
            ui.scope_id().with("comment-send-more"),
            Sense::click(),
        );
        if split_response.clicked() {
            toast.info("Send options aren't part of Maham yet");
        }
        let submit_keys =
            ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::Enter));
        if send_response.on_hover_text("Send comment").clicked() || submit_keys {
            let body = self.comment_draft.trim().to_owned();
            if !body.is_empty() {
                match engine.execute(Command::AddComment {
                    key: key.to_owned(),
                    body,
                }) {
                    Ok(_) => {
                        self.comment_draft.clear();
                        if let Some(task) = engine.task(key) {
                            self.base = Some(task.clone());
                        }
                    }
                    Err(err) => toast.error(format!("Could not add comment: {err}")),
                }
            }
        }

        ui.add_space(16.0);
        let y = ui.cursor().min.y;
        ui.painter().hline(
            (ui.max_rect().left() - 10.0)..=(ui.max_rect().right() + 24.0),
            y,
            Stroke::new(1.0, tokens.border),
        );
    }

    fn show_activity_tab(&mut self, ui: &mut Ui, tokens: &Tokens, task: &Task) {
        egui::ScrollArea::vertical()
            .id_salt("activity-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    widgets::paint_icon(
                        ui.painter(),
                        icon,
                        Icon::Bell,
                        tokens.text_muted,
                        Color32::TRANSPARENT,
                    );
                    ui.label(
                        RichText::new("Activity")
                            .font(fonts::semibold(13.0))
                            .color(tokens.text),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(task.activity.len().to_string())
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                    );
                });
                ui.add_space(8.0);
                widgets::divider(ui, tokens);
                ui.add_space(8.0);

                if task.activity.is_empty() {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("Changes to this task will appear here.")
                                .font(fonts::regular(12.0))
                                .color(tokens.text_faint),
                        );
                    });
                    return;
                }

                for entry in task.activity.iter().rev() {
                    ui.horizontal_top(|ui| {
                        ui.add_space(14.0);
                        let (avatar, _) = ui.allocate_exact_size(vec2(24.0, 28.0), Sense::hover());
                        let center = egui::pos2(avatar.left() + 12.0, avatar.top() + 12.0);
                        ui.painter().circle_filled(center, 10.0, tokens.accent);
                        ui.painter().text(
                            center,
                            Align2::CENTER_CENTER,
                            entry
                                .author
                                .chars()
                                .next()
                                .unwrap_or('Y')
                                .to_uppercase()
                                .to_string(),
                            fonts::medium(9.0),
                            Color32::WHITE,
                        );
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal_wrapped(|ui| {
                                widgets::paint_icon(
                                    ui.painter(),
                                    Rect::from_center_size(
                                        egui::pos2(
                                            ui.cursor().left() + 7.0,
                                            ui.cursor().top() + 7.0,
                                        ),
                                        vec2(12.0, 12.0),
                                    ),
                                    activity_icon(&entry.kind),
                                    tokens.text_faint,
                                    Color32::TRANSPARENT,
                                );
                                ui.add_space(18.0);
                                ui.label(
                                    RichText::new(format!("{} {}", entry.author, entry.message))
                                        .font(fonts::regular(12.0))
                                        .color(tokens.text_muted),
                                );
                            });
                            ui.label(
                                RichText::new(
                                    entry
                                        .created_at
                                        .with_timezone(&Local)
                                        .format("%b %-d, %H:%M")
                                        .to_string(),
                                )
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                            );
                        });
                    });
                    ui.add_space(12.0);
                }
                ui.add_space(8.0);
            });
    }

    fn show_files_tab(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        egui::ScrollArea::vertical()
            .id_salt("files-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(18.0);
                self.show_attachments(ui, tokens, engine, toast);
                ui.add_space(SPACE_3);
            });
    }

    fn show_time_tab(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        week_start: WeekStart,
    ) {
        egui::ScrollArea::vertical()
            .id_salt("time-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(18.0);
                self.show_time_estimate(ui, tokens, engine, toast);
                self.show_time_tracking(ui, tokens, engine, toast, week_start);
                ui.add_space(SPACE_3);
            });
    }

    fn show_tools_rail(&mut self, ui: &mut Ui, tokens: &Tokens) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let tools = [
            (
                Icon::Sliders,
                "Properties",
                self.tab == EditorTab::Properties,
            ),
            (Icon::Bell, "Activity", self.tab == EditorTab::Activity),
            (Icon::Comment, "Comments", self.tab == EditorTab::Comments),
            (Icon::Paperclip, "Files", self.tab == EditorTab::Files),
            (Icon::Clock, "Time", self.tab == EditorTab::Time),
            (
                Icon::Connector,
                "Relationships",
                self.tab == EditorTab::Relationships,
            ),
            (
                Icon::Maximize,
                if self.expanded { "Collapse" } else { "Expand" },
                self.expanded,
            ),
        ];
        for (icon, tip, active) in tools {
            let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, active, format!("{tip} tab"))
            });
            if active || response.hovered() {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(6),
                    if active {
                        tokens.pill
                    } else {
                        tokens.panel_hover
                    },
                );
            }
            let glyph = rect.shrink(7.0);
            widgets::paint_icon(
                ui.painter(),
                glyph,
                icon,
                if active {
                    tokens.text
                } else {
                    tokens.text_muted
                },
                Color32::TRANSPARENT,
            );
            if response.on_hover_text(tip).clicked() {
                match tip {
                    "Properties" => self.tab = EditorTab::Properties,
                    "Activity" => self.tab = EditorTab::Activity,
                    "Comments" => {
                        self.tab = EditorTab::Comments;
                    }
                    "Files" => self.tab = EditorTab::Files,
                    "Time" => self.tab = EditorTab::Time,
                    "Relationships" => self.tab = EditorTab::Relationships,
                    "Expand" | "Collapse" => {
                        self.expand_requested = true;
                    }
                    _ => {}
                }
            }
            ui.add_space(2.0);
        }
    }

    fn show_header(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        task: &Task,
    ) {
        let list = task.list.clone();
        let list_display = match list.as_deref() {
            Some(key) => match (list_space(key), maham_engine::list_folder(key)) {
                (Some(space), Some(folder)) => {
                    format!("{space} / {folder} / {}", list_name(key))
                }
                (Some(space), None) => format!("{space} / {}", list_name(key)),
                _ => list_name(key).to_owned(),
            },
            None => "Inbox".to_owned(),
        };
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, tokens.border),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(12.0);
                if header_chevron(ui, tokens, Icon::ChevronUp, "Previous task") {
                    self.select_adjacent_task(engine, -1);
                }
                ui.add_space(9.0);
                if header_chevron(ui, tokens, Icon::ChevronDown, "Next task") {
                    self.select_adjacent_task(engine, 1);
                }
                ui.add_space(13.0);
                let (mark, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                ui.painter()
                    .rect_filled(mark, CornerRadius::same(3), tokens.accent);
                ui.painter().text(
                    mark.center(),
                    Align2::CENTER_CENTER,
                    "M",
                    fonts::semibold(9.5),
                    tokens.on_accent,
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new("/")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_faint),
                );
                ui.add_space(7.0);
                let (list_icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                widgets::paint_icon(
                    ui.painter(),
                    list_icon,
                    Icon::List,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
                ui.add_space(5.0);
                let mut chosen: Option<Option<String>> = None;
                let list_label = ui.add(
                    egui::Label::new(
                        RichText::new(&list_display)
                            .font(fonts::semibold(13.0))
                            .color(tokens.text),
                    )
                    .sense(Sense::click()),
                );
                list_label.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Change list")
                });
                let list_label = list_label.on_hover_cursor(egui::CursorIcon::PointingHand);
                egui::Popup::menu(&list_label).show(|ui| {
                    widgets::menu_ui(ui, tokens);
                    let in_inbox = task.list.is_none();
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Inbox,
                        "Inbox",
                        if in_inbox {
                            tokens.accent
                        } else {
                            tokens.text_muted
                        },
                        in_inbox,
                    )
                    .clicked()
                    {
                        chosen = Some(None);
                        ui.close();
                    }
                    for name in engine.lists().to_vec() {
                        let label = match (list_space(&name), maham_engine::list_folder(&name)) {
                            (Some(space), Some(folder)) => {
                                format!("{space} / {folder} / {}", list_name(&name))
                            }
                            (Some(space), None) => format!("{space} / {}", list_name(&name)),
                            _ => list_name(&name).to_owned(),
                        };
                        let selected = task.list.as_deref() == Some(name.as_str());
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::List,
                            &label,
                            if selected { tokens.accent } else { tokens.info },
                            selected,
                        )
                        .clicked()
                        {
                            chosen = Some(Some(name.clone()));
                            ui.close();
                        }
                    }
                });
                if let Some(list) = chosen {
                    self.move_to_list(engine, toast, list);
                }
                let mut parent_to_open = None;
                if task.parent.is_some() {
                    ui.add_space(5.0);
                    let reserved = 150.0;
                    let width = (ui.available_width() - reserved).clamp(90.0, 340.0);
                    ui.allocate_ui_with_layout(
                        vec2(width, 18.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            parent_to_open = show_parent_breadcrumb(ui, tokens, engine, task);
                        },
                    );
                }
                if let Some(parent) = parent_to_open {
                    let _ = engine.execute(Command::SelectTask { key: Some(parent) });
                }
                ui.add_space(6.0);
                if header_icon_button(ui, tokens, Icon::Plus, "New task", false).clicked() {
                    match engine.execute(Command::CreateTask {
                        title: "Untitled task".to_owned(),
                        list: task.list.clone(),
                    }) {
                        Ok(_) => toast.success("Task created"),
                        Err(err) => toast.error(format!("Could not create task: {err}")),
                    }
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(if self.dirty { "Saving…" } else { "Saved" })
                        .font(fonts::regular(9.5))
                        .color(tokens.text_faint),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    ui.add_space(3.5);
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close task panel", false)
                        .clicked()
                    {
                        let _ = engine.execute(Command::SelectTask { key: None });
                    }
                    if header_icon_button_sized(
                        ui,
                        tokens,
                        Icon::Panel,
                        if self.expanded {
                            "Collapse task view"
                        } else {
                            "Expand task view"
                        },
                        self.expanded,
                        28.0,
                    )
                    .clicked()
                    {
                        self.expand_requested = true;
                    }
                    let more =
                        header_icon_button_sized(ui, tokens, Icon::Ellipsis, "More", false, 28.0);
                    egui::Popup::menu(&more).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        let (milestone_label, milestone_icon) = if task.milestone {
                            ("Remove milestone", Icon::Flag)
                        } else {
                            ("Mark as milestone", Icon::Flag)
                        };
                        if widgets::menu_item(
                            ui,
                            tokens,
                            milestone_icon,
                            milestone_label,
                            if task.milestone {
                                tokens.warning
                            } else {
                                tokens.text_muted
                            },
                        )
                        .clicked()
                        {
                            if let Err(err) = engine.execute(Command::UpdateTask {
                                key: task.key(),
                                patch: TaskPatch {
                                    milestone: Some(!task.milestone),
                                    ..Default::default()
                                },
                            }) {
                                toast.error(format!("Could not update milestone: {err}"));
                            }
                            ui.close();
                        }
                        let (private_label, private_color) = if task.private {
                            ("Make public", tokens.accent)
                        } else {
                            ("Make private", tokens.text_muted)
                        };
                        if widgets::menu_item(ui, tokens, Icon::Lock, private_label, private_color)
                            .clicked()
                        {
                            if let Err(err) = engine.execute(Command::UpdateTask {
                                key: task.key(),
                                patch: TaskPatch {
                                    private: Some(!task.private),
                                    ..Default::default()
                                },
                            }) {
                                toast.error(format!("Could not update privacy: {err}"));
                            }
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::Layers,
                            "Save as template",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            match engine.execute(Command::SaveTaskAsTemplate {
                                key: task.key(),
                                name: task.title.clone(),
                            }) {
                                Ok(_) => toast.success("Task saved as a template"),
                                Err(err) => toast.error(format!("Could not save template: {err}")),
                            }
                            ui.close();
                        }
                        let lists = engine.lists().to_vec();
                        ui.menu_button("Move to List", |ui| {
                            for list in &lists {
                                if ui.button(list_name(list)).clicked() {
                                    match engine.execute(Command::MoveTaskToList {
                                        key: task.key(),
                                        list: Some(list.clone()),
                                    }) {
                                        Ok(_) => toast.success("Task moved"),
                                        Err(err) => {
                                            toast.error(format!("Could not move task: {err}"))
                                        }
                                    }
                                    ui.close();
                                }
                            }
                            if task.list.is_some() && ui.button("Inbox").clicked() {
                                match engine.execute(Command::MoveTaskToList {
                                    key: task.key(),
                                    list: None,
                                }) {
                                    Ok(_) => toast.success("Task moved to Inbox"),
                                    Err(err) => toast.error(format!("Could not move task: {err}")),
                                }
                                ui.close();
                            }
                        });
                        let parents: Vec<(String, String)> = engine
                            .tasks()
                            .iter()
                            .filter(|candidate| candidate.key() != task.key())
                            .map(|candidate| (candidate.key(), candidate.title.clone()))
                            .collect();
                        ui.menu_button("Convert", |ui| {
                            if task.parent.is_some() && ui.button("Convert to task").clicked() {
                                match engine.execute(Command::SetTaskParent {
                                    key: task.key(),
                                    parent: None,
                                }) {
                                    Ok(_) => toast.success("Converted to a task"),
                                    Err(err) => {
                                        toast.error(format!("Could not convert task: {err}"))
                                    }
                                }
                                ui.close();
                            }
                            ui.menu_button("Convert to subtask", |ui| {
                                for (parent_key, title) in &parents {
                                    if ui.button(title).clicked() {
                                        match engine.execute(Command::SetTaskParent {
                                            key: task.key(),
                                            parent: Some(parent_key.clone()),
                                        }) {
                                            Ok(_) => toast.success("Converted to a subtask"),
                                            Err(err) => toast
                                                .error(format!("Could not convert task: {err}")),
                                        }
                                        ui.close();
                                    }
                                }
                            });
                        });
                        let undo_label = format!("Undo task edit ({})", engine.undo_depth());
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::Undo,
                            &undo_label,
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            match engine.execute(Command::UndoTaskEdit) {
                                Ok(outcome) => {
                                    if let Some(notice) = outcome.notice {
                                        toast.success(notice);
                                    }
                                }
                                Err(err) => toast.error(format!("Could not undo: {err}")),
                            }
                            ui.close();
                        }
                        let redo_label = format!("Redo task edit ({})", engine.redo_depth());
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::Redo,
                            &redo_label,
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            match engine.execute(Command::RedoTaskEdit) {
                                Ok(outcome) => {
                                    if let Some(notice) = outcome.notice {
                                        toast.success(notice);
                                    }
                                }
                                Err(err) => toast.error(format!("Could not redo: {err}")),
                            }
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::ArchiveRestore,
                            "Undo last create",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            match engine.execute(Command::UndoLastCreate) {
                                Ok(outcome) => {
                                    if let Some(notice) = outcome.notice {
                                        toast.success(notice);
                                    }
                                }
                                Err(err) => toast.error(format!("Could not undo: {err}")),
                            }
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::Redo,
                            "Redo last create",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            match engine.execute(Command::RedoLastCreate) {
                                Ok(outcome) => {
                                    if let Some(notice) = outcome.notice {
                                        toast.success(notice);
                                    }
                                }
                                Err(err) => toast.error(format!("Could not redo: {err}")),
                            }
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::ArchiveRestore,
                            "Undo last delete",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            match engine.execute(Command::UndoLastDelete) {
                                Ok(outcome) => {
                                    if let Some(notice) = outcome.notice {
                                        toast.success(notice);
                                    }
                                }
                                Err(err) => toast.error(format!("Could not restore: {err}")),
                            }
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::Doc,
                            "Copy task ID",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            ui.ctx().copy_text(task.id.clone());
                            toast.success("Task ID copied");
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::Layers,
                            "Copy task link",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            ui.ctx().copy_text(format!("maham://task/{}", task.key()));
                            toast.success("Task link copied");
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::ArrowRight,
                            "Create follow-up",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            match engine.execute(Command::CreateTask {
                                title: format!("Follow up: {}", task.title),
                                list: task.list.clone(),
                            }) {
                                Ok(outcome) => {
                                    if let Some(key) = outcome.created {
                                        let _ = engine.execute(Command::SetRelated {
                                            key: key.clone(),
                                            related: vec![task.key()],
                                        });
                                        let _ =
                                            engine.execute(Command::SelectTask { key: Some(key) });
                                        toast.success("Follow-up created");
                                    }
                                }
                                Err(err) => {
                                    toast.error(format!("Could not create follow-up: {err}"))
                                }
                            }
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::Layers,
                            "Duplicate…",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            self.duplicate_requested = true;
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::ArrowRight,
                            "Merge into…",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            self.merge_requested = true;
                            ui.close();
                        }
                        if widgets::menu_item(ui, tokens, Icon::Trash, "Delete task", tokens.danger)
                            .clicked()
                        {
                            self.request_delete();
                            ui.close();
                        }
                        if widgets::menu_item(ui, tokens, Icon::Close, "Close", tokens.text_muted)
                            .clicked()
                        {
                            let _ = engine.execute(Command::SelectTask { key: None });
                            ui.close();
                        }
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::ExternalLink,
                            "Open in new window",
                            tokens.text_muted,
                        )
                        .clicked()
                        {
                            self.open_window_requested = true;
                            ui.close();
                        }
                    });
                    if header_icon_button_sized(
                        ui,
                        tokens,
                        Icon::ExternalLink,
                        "Open task in a new window",
                        false,
                        28.0,
                    )
                    .clicked()
                    {
                        self.open_window_requested = true;
                    }
                });
            },
        );
    }

    fn select_adjacent_task(&mut self, engine: &mut Engine, delta: isize) {
        let keys: Vec<String> = engine
            .visible_tasks()
            .into_iter()
            .map(|task| task.key())
            .collect();
        let Some(current) = engine.selected_key().map(str::to_owned) else {
            return;
        };
        let Some(index) = keys.iter().position(|key| *key == current) else {
            return;
        };
        let next = (index as isize + delta).clamp(0, keys.len() as isize - 1) as usize;
        if next != index {
            let _ = engine.execute(Command::SelectTask {
                key: Some(keys[next].clone()),
            });
        }
    }

    fn show_task_meta(&mut self, ui: &mut Ui, tokens: &Tokens, task: &Task, engine: &Engine) {
        let task_type = engine.config().task_type(&task.task_type);
        let type_name = task_type
            .map(|task_type| task_type.name.clone())
            .unwrap_or_else(|| "Task".to_owned());
        let type_color = task_type
            .and_then(|task_type| crate::theme::parse_color(&task_type.color))
            .unwrap_or(tokens.text_muted);
        let type_icon = widgets::task_type_icon(
            task_type
                .map(|task_type| task_type.icon.as_str())
                .unwrap_or("list"),
        );
        ui.horizontal(|ui| {
            let label = ui
                .painter()
                .layout_no_wrap(type_name, fonts::medium(12.0), tokens.text);
            let label_width = label.size().x;
            // Group the chevron with the label instead of pushing it to the
            // far edge of the pill, leaving a 7 px gap and 9 px right padding.
            let pill_width = label_width + 49.0;
            let (pill, response) = ui.allocate_exact_size(vec2(pill_width, 28.0), Sense::click());
            ui.painter().rect(
                pill,
                CornerRadius::same(6),
                tokens.bg,
                Stroke::new(1.0, tokens.border),
                StrokeKind::Inside,
            );
            widgets::paint_icon(
                ui.painter(),
                Rect::from_center_size(pos2(pill.left() + 13.0, pill.center().y), vec2(13.0, 13.0)),
                type_icon,
                type_color,
                tokens.bg,
            );
            ui.painter().galley(
                pos2(pill.left() + 23.0, pill.center().y - label.size().y / 2.0),
                label,
                tokens.text,
            );
            let chevron = Rect::from_center_size(
                pos2(
                    pill.left() + 23.0 + label_width + 7.0 + 5.5,
                    pill.center().y,
                ),
                vec2(11.0, 11.0),
            );
            widgets::paint_icon(
                ui.painter(),
                chevron,
                Icon::ChevronDown,
                tokens.text_faint,
                Color32::TRANSPARENT,
            );
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Task type"));
            response.on_hover_text("Task type");

            if task.private {
                ui.add_space(7.0);
                let (lock, response) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                widgets::paint_icon(
                    ui.painter(),
                    lock,
                    Icon::Lock,
                    tokens.text_muted,
                    Color32::TRANSPARENT,
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, "Private task")
                });
                response.on_hover_text("Private task");
            }

            ui.add_space(10.0);
            let (code_icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                code_icon,
                Icon::Tag,
                tokens.text_faint,
                Color32::TRANSPARENT,
            );
            ui.add_space(3.0);
            ui.add(
                egui::Label::new(
                    RichText::new(format!("MAHAM-{:04}", short_code(task.key().as_str())))
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                )
                .selectable(false),
            )
            .on_hover_text(task.relative_file_path());
        });
    }

    /// Opens the delete confirmation for the selected task. Used by the menu.
    pub fn request_delete(&mut self) {
        self.tab = EditorTab::Properties;
        self.confirm_delete = true;
    }

    /// Switches the inspector to the comments tab (used by the list column).
    pub fn open_comments(&mut self) {
        self.tab = EditorTab::Comments;
    }

    pub fn open_files(&mut self) {
        self.tab = EditorTab::Files;
    }

    fn show_title(&mut self, ui: &mut Ui, tokens: &Tokens) {
        Frame::NONE
            .inner_margin(Margin {
                left: 4,
                right: 0,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let response = ui
                    .add(
                        TextEdit::singleline(&mut self.title)
                            .font(fonts::semibold(24.0))
                            .text_color(tokens.text)
                            .hint_text("Untitled task")
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .desired_width(f32::INFINITY)
                            .id_salt("editor-title"),
                    )
                    .accessible_name("Task title");
                if response.changed() {
                    self.mark_edited();
                }
                if self.title_error {
                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new("A task needs a title before it can be saved.")
                            .font(fonts::regular(11.0))
                            .color(tokens.danger),
                    );
                }
            });
    }

    fn show_status(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let current = self
            .base
            .as_ref()
            .map(|task| task.status.clone())
            .unwrap_or_else(maham_engine::default_status_id);
        let list = self.base.as_ref().and_then(|task| task.list.clone());
        let statuses = engine.config().statuses_for_list(list.as_deref()).to_vec();
        let current_def = statuses
            .iter()
            .find(|status| status.id == current)
            .cloned()
            .unwrap_or_else(|| {
                engine
                    .config()
                    .default_status_for_list(list.as_deref())
                    .clone()
            });
        let mut next = None;
        property_row(ui, tokens, Icon::Circle, "Status", |ui| {
            let response = status_value_pill(
                ui,
                tokens,
                &current_def.name,
                tokens.status_def_color(&current_def),
            );
            egui::Popup::menu(&response).show(|ui| {
                widgets::menu_ui(ui, tokens);
                for status in &statuses {
                    let selected = status.id == current;
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Circle,
                        &status.name,
                        tokens.status_def_color(status),
                        selected,
                    )
                    .clicked()
                    {
                        next = Some(status.id.clone());
                        ui.close();
                    }
                }
            });
            ui.add_space(4.0);
            if done_button(ui, tokens, current_def.kind.is_done()).clicked() {
                let target_kind = if current_def.kind.is_done() {
                    maham_engine::Status::Todo
                } else {
                    maham_engine::Status::Done
                };
                next = statuses
                    .iter()
                    .find(|status| status.kind == target_kind)
                    .or_else(|| statuses.first())
                    .map(|status| status.id.clone());
            }
        });
        if let Some(status) = next {
            let closes = statuses
                .iter()
                .find(|candidate| candidate.id == status)
                .is_some_and(|candidate| candidate.kind.is_done());
            if closes && !current_def.kind.is_done() {
                // The app checks unresolved work and may ask for confirmation
                // before it writes the closed status.
                if let Some(key) = self.task_key.clone() {
                    self.pending_status = Some(PendingStatusChange { key, status });
                }
            } else {
                self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        status: Some(status),
                        ..Default::default()
                    },
                );
            }
        }
    }

    fn show_priority(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let current = self
            .base
            .as_ref()
            .map(|task| task.priority)
            .unwrap_or(Priority::Normal);
        let mut next = None;
        property_row(ui, tokens, Icon::Flag, "Priority", |ui| {
            let response = priority_value(ui, tokens, current);
            egui::Popup::menu(&response).show(|ui| {
                widgets::menu_ui(ui, tokens);
                for priority in Priority::ALL {
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Flag,
                        priority.label(),
                        tokens.priority_color(priority),
                    )
                    .clicked()
                    {
                        next = Some(priority);
                        ui.close();
                    }
                }
            });
        });
        if let Some(priority) = next {
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    priority: Some(priority),
                    ..Default::default()
                },
            );
        }
    }

    fn show_time_estimate(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let estimate = self.base.as_ref().and_then(|task| task.time_estimate);
        let invalid = self.time_estimate_invalid;
        property_row(ui, tokens, Icon::Clock, "Time estimate", |ui| {
            let label = estimate
                .map(format_duration)
                .unwrap_or_else(|| "Empty".to_owned());
            let response = inline_value(
                ui,
                tokens,
                Icon::Clock,
                &label,
                estimate.is_none(),
                if invalid {
                    tokens.danger
                } else {
                    tokens.text_faint
                },
            );
            let mut apply: Option<String> = None;
            let mut clear = false;
            egui::Popup::menu(&response)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_min_width(220.0);
                    ui.label(
                        RichText::new("Time estimate")
                            .font(fonts::medium(12.0))
                            .color(tokens.text_muted),
                    );
                    ui.add_space(4.0);
                    let field = ui
                        .add(
                            TextEdit::singleline(&mut self.time_estimate_text)
                                .font(fonts::regular(12.5))
                                .hint_text("2h 30m")
                                .desired_width(190.0)
                                .id_salt("editor-time-estimate"),
                        )
                        .accessible_name("Time estimate");
                    field.request_focus();
                    ui.label(
                        RichText::new("Examples: 2h 30m, 90m, 1.5h, 1:30")
                            .font(fonts::regular(10.0))
                            .color(tokens.text_faint),
                    );
                    if self.time_estimate_invalid {
                        ui.label(
                            RichText::new("Enter a duration like 2h 30m.")
                                .font(fonts::regular(10.0))
                                .color(tokens.danger),
                        );
                    }
                    if field.lost_focus() || ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                        apply = Some(self.time_estimate_text.clone());
                        ui.close();
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Apply").clicked() {
                            apply = Some(self.time_estimate_text.clone());
                            ui.close();
                        }
                        if estimate.is_some() && ui.button("Clear").clicked() {
                            clear = true;
                            ui.close();
                        }
                    });
                });
            if clear {
                self.time_estimate_text.clear();
                self.time_estimate_invalid = false;
                self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        time_estimate: Some(None),
                        ..Default::default()
                    },
                );
            } else if let Some(text) = apply {
                self.apply_time_estimate(engine, toast, &text);
            }
        });
    }

    fn apply_time_estimate(&mut self, engine: &mut Engine, toast: &mut ToastState, text: &str) {
        let text = text.trim();
        let value = if text.is_empty() {
            Some(None)
        } else {
            parse_duration(text).map(Some)
        };
        let Some(value) = value else {
            self.time_estimate_invalid = true;
            return;
        };
        if self.dispatch_meta_patch(
            engine,
            toast,
            TaskPatch {
                time_estimate: Some(value),
                ..Default::default()
            },
        ) {
            self.time_estimate_text = value.map(format_duration).unwrap_or_default();
            self.time_estimate_invalid = false;
        }
    }

    fn show_assignees(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        property_row(ui, tokens, Icon::Users, "Assignees", |ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            let assignees = self.assignees.clone();
            let mut remove: Option<String> = None;
            for person in assignees {
                let color = engine
                    .person(&person)
                    .and_then(|person| crate::theme::parse_color(&person.color))
                    .unwrap_or_else(|| assignee_color(&person));
                let label = if engine
                    .person(&person)
                    .is_some_and(|profile| profile.is_agent())
                {
                    format!("{person} · AI")
                } else {
                    person.clone()
                };
                if assignee_chip(ui, tokens, &label, color, "assignee") {
                    remove = Some(person);
                }
            }
            if let Some(person) = remove {
                let next: Vec<String> = self
                    .assignees
                    .iter()
                    .filter(|existing| **existing != person)
                    .cloned()
                    .collect();
                if self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        assignees: Some(next),
                        ..Default::default()
                    },
                ) {
                    self.assignees.retain(|existing| existing != &person);
                }
            }

            let response = ui
                .add(
                    TextEdit::singleline(&mut self.assignee_input)
                        .font(fonts::regular(12.0))
                        .text_color(tokens.text)
                        .hint_text("+ Assign")
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(90.0)
                        .id_salt("editor-assignee-input"),
                )
                .accessible_name("Assign a person");
            let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
            if response.clicked() || response.gained_focus() {
                self.assignee_menu = true;
            }
            if enter && (response.has_focus() || response.lost_focus()) {
                self.add_assignee(engine, toast);
                self.assignee_menu = false;
            } else if self.assignee_menu {
                let mut chosen = None;
                let names: Vec<String> = engine
                    .assignees()
                    .into_iter()
                    .filter(|name| {
                        !self
                            .assignees
                            .iter()
                            .any(|existing| existing.eq_ignore_ascii_case(name))
                    })
                    .collect();
                egui::Popup::menu(&response).show(|ui| {
                    widgets::menu_ui(ui, tokens);
                    if let Some(me) = engine
                        .active_current_person()
                        .map(|person| person.name.clone())
                    {
                        let assigned = self
                            .assignees
                            .iter()
                            .any(|existing| existing.eq_ignore_ascii_case(&me));
                        if !assigned {
                            if widgets::menu_item(
                                ui,
                                tokens,
                                Icon::UserCheck,
                                "Assign to me",
                                tokens.text,
                            )
                            .clicked()
                            {
                                chosen = Some(me);
                                ui.close();
                            }
                            widgets::menu_separator(ui, tokens);
                        }
                    }
                    if names.is_empty() {
                        ui.label(
                            RichText::new("Type a name to add someone")
                                .font(fonts::regular(11.0))
                                .color(tokens.text_faint),
                        );
                    }
                    for name in &names {
                        let person = engine.person(name);
                        let color = person
                            .and_then(|person| crate::theme::parse_color(&person.color))
                            .unwrap_or(tokens.text_muted);
                        let label = if person.is_some_and(|person| person.is_agent()) {
                            format!("{name} · AI")
                        } else {
                            name.clone()
                        };
                        if widgets::menu_item(ui, tokens, Icon::Users, &label, color).clicked() {
                            chosen = Some(name.clone());
                            ui.close();
                        }
                    }
                });
                if let Some(name) = chosen {
                    self.add_assignee_name(engine, toast, &name);
                    self.assignee_menu = false;
                } else if ui.input(|input| input.pointer.any_click()) && !response.hovered() {
                    self.assignee_menu = false;
                }
            }
        });
    }

    fn add_assignee(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let person = self
            .assignee_input
            .trim()
            .trim_start_matches('@')
            .trim()
            .to_owned();
        if person.is_empty() {
            return;
        }
        if self.add_assignee_name(engine, toast, &person) {
            self.assignee_input.clear();
        }
    }

    fn add_assignee_name(
        &mut self,
        engine: &mut Engine,
        toast: &mut ToastState,
        person: &str,
    ) -> bool {
        if self
            .assignees
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(person))
        {
            return true;
        }
        let mut assignees = self.assignees.clone();
        assignees.push(person.to_owned());
        if self.dispatch_meta_patch(
            engine,
            toast,
            TaskPatch {
                assignees: Some(assignees),
                ..Default::default()
            },
        ) {
            self.assignee_input.clear();
            true
        } else {
            false
        }
    }

    fn move_to_list(
        &mut self,
        engine: &mut Engine,
        toast: &mut ToastState,
        list: Option<String>,
    ) -> bool {
        let Some(key) = self.task_key.clone() else {
            return false;
        };
        match engine.execute(Command::MoveTaskToList { key, list }) {
            Ok(_) => {
                if let Some(task) = engine.selected_task().cloned() {
                    self.task_key = Some(task.key());
                    self.base = Some(task.clone());
                    self.tags = task.tags;
                }
                true
            }
            Err(err) => {
                toast.error(format!("Could not move task: {err}"));
                false
            }
        }
    }

    fn show_watchers(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let me = engine
            .active_current_person()
            .map(|person| person.name.clone());
        property_row(ui, tokens, Icon::Eye, "Watchers", |ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            let watchers = self.watchers.clone();
            let mut remove: Option<String> = None;
            for person in watchers {
                let color = engine
                    .person(&person)
                    .and_then(|person| crate::theme::parse_color(&person.color))
                    .unwrap_or_else(|| assignee_color(&person));
                let label = if engine
                    .person(&person)
                    .is_some_and(|profile| profile.is_agent())
                {
                    format!("{person} · AI")
                } else {
                    person.clone()
                };
                if assignee_chip(ui, tokens, &label, color, "watcher") {
                    remove = Some(person);
                }
            }
            if let Some(person) = remove {
                let next: Vec<String> = self
                    .watchers
                    .iter()
                    .filter(|existing| **existing != person)
                    .cloned()
                    .collect();
                if self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        watchers: Some(next),
                        ..Default::default()
                    },
                ) {
                    self.watchers.retain(|existing| existing != &person);
                }
            }
            if let Some(me) = me {
                let watching = self
                    .watchers
                    .iter()
                    .any(|person| person.eq_ignore_ascii_case(&me));
                if !watching {
                    let button = ui.add(
                        egui::Label::new(
                            RichText::new("+ Watch")
                                .font(fonts::medium(11.0))
                                .color(tokens.text_muted),
                        )
                        .sense(Sense::click()),
                    );
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, "Watch task")
                    });
                    if button
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        let mut next = self.watchers.clone();
                        next.push(me);
                        self.dispatch_meta_patch(
                            engine,
                            toast,
                            TaskPatch {
                                watchers: Some(next),
                                ..Default::default()
                            },
                        );
                    }
                }
            }
        });
    }

    fn show_due_date(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let invalid = self.due_invalid || self.start_invalid;
        property_row(ui, tokens, Icon::Calendar, "Dates", |ui| {
            let due = self.base.as_ref().and_then(|task| task.due_date);
            let start = self.base.as_ref().and_then(|task| task.start_date);
            let recurrence = self.base.as_ref().and_then(|task| task.recurrence.clone());
            let today = Local::now().date_naive();
            let base = match (start, due) {
                (Some(start), Some(due)) => format!(
                    "{} – {}",
                    self.formats.relative_date(start, today),
                    self.formats.relative_date(due, today)
                ),
                (Some(start), None) => {
                    format!("Starts {}", self.formats.relative_date(start, today))
                }
                (None, Some(due)) => self.formats.relative_date(due, today),
                (None, None) => "Start → Due".to_owned(),
            };
            let label = match recurrence.as_ref() {
                Some(rule) => format!("{base} · {}", rule.label()),
                None => base,
            };
            let muted = start.is_none() && due.is_none();
            let response = inline_value(
                ui,
                tokens,
                Icon::Calendar,
                &label,
                muted,
                if invalid {
                    tokens.danger
                } else {
                    tokens.text_faint
                },
            );
            if response.clicked() {
                self.dates_page = DatesPage::Main;
            }
            egui::Popup::menu(&response)
                .anchor(egui::PopupAnchor::ParentRect(response.rect))
                .align(egui::RectAlign::BOTTOM_END)
                .gap(4.0)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_width(300.0);
                    match self.dates_page {
                        DatesPage::Main => self.dates_main_page(ui, tokens, engine, toast),
                        DatesPage::StartDate => self.date_page(ui, tokens, engine, toast, true),
                        DatesPage::DueDate => self.date_page(ui, tokens, engine, toast, false),
                        DatesPage::Repeat => self.recurrence_page(ui, tokens, engine, toast),
                        DatesPage::Remind => self.reminder_page(ui, tokens, engine, toast),
                    }
                });
        });
    }

    fn dates_main_page(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let start = self.base.as_ref().and_then(|task| task.start_date);
        let due = self.base.as_ref().and_then(|task| task.due_date);
        // The main page has no date text inputs; keep the manual field on the
        // calendar page in sync with the task instead of stale draft text.
        self.start_text = start.map(|date| date.to_string()).unwrap_or_default();
        self.due_text = due.map(|date| date.to_string()).unwrap_or_default();
        if date_value_field(
            ui,
            tokens,
            "Start date",
            start,
            self.start_invalid,
            Icon::CalendarDays,
            self.formats.date_format,
        ) {
            self.date_picker_month = Some(start.unwrap_or(self.today));
            self.dates_page = DatesPage::StartDate;
        }
        ui.add_space(6.0);
        if date_value_field(
            ui,
            tokens,
            "Due date",
            due,
            self.due_invalid,
            Icon::Calendar,
            self.formats.date_format,
        ) {
            self.date_picker_month = Some(due.unwrap_or(self.today));
            self.dates_page = DatesPage::DueDate;
        }
        ui.add_space(2.0);
        if clear_row(ui, tokens, "Clear dates", Icon::Close) {
            self.start_text.clear();
            self.due_text.clear();
            self.due_invalid = false;
            self.start_invalid = false;
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    due_date: Some(None),
                    start_date: Some(None),
                    ..Default::default()
                },
            );
            ui.close();
        }
        ui.add_space(2.0);
        widgets::menu_separator(ui, tokens);
        self.recurrence_row(ui, tokens);
        ui.add_space(2.0);
        self.reminder_row(ui, tokens);
    }

    /// A compact month grid for the selected date field. Selecting a day
    /// applies it immediately and returns to the main Dates page.
    fn date_page(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        start: bool,
    ) {
        let current = if start {
            self.base.as_ref().and_then(|task| task.start_date)
        } else {
            self.base.as_ref().and_then(|task| task.due_date)
        };
        let today = self.today;
        let month = self
            .date_picker_month
            .unwrap_or_else(|| current.unwrap_or(today));
        let first = NaiveDate::from_ymd_opt(month.year(), month.month(), 1).unwrap_or(month);
        let title = if start { "Start date" } else { "Due date" };

        if widgets::menu_item(ui, tokens, Icon::ArrowLeft, title, tokens.text_muted).clicked() {
            self.dates_page = DatesPage::Main;
        }
        widgets::menu_separator(ui, tokens);

        let (nav, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::hover());
        let previous_rect =
            Rect::from_center_size(pos2(nav.left() + 14.0, nav.center().y), vec2(24.0, 24.0));
        let next_rect =
            Rect::from_center_size(pos2(nav.right() - 14.0, nav.center().y), vec2(24.0, 24.0));
        let previous = ui.interact(
            previous_rect,
            ui.scope_id().with("date-prev-month"),
            Sense::click(),
        );
        let next = ui.interact(
            next_rect,
            ui.scope_id().with("date-next-month"),
            Sense::click(),
        );
        previous
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Previous month"));
        next.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Next month"));
        for (rect, response, icon) in [
            (previous_rect, &previous, Icon::ChevronLeft),
            (next_rect, &next, Icon::ChevronRight),
        ] {
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(5), tokens.panel_hover);
            }
            widgets::paint_icon(
                ui.painter(),
                Rect::from_center_size(rect.center(), egui::vec2(14.0, 14.0)),
                icon,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
        }
        ui.painter().text(
            nav.center(),
            Align2::CENTER_CENTER,
            first.format("%B %Y").to_string(),
            fonts::semibold(13.0),
            tokens.text,
        );
        if previous.clicked() {
            self.date_picker_month = Some(shift_picker_month(first, -1));
        }
        if next.clicked() {
            self.date_picker_month = Some(shift_picker_month(first, 1));
        }
        ui.add_space(2.0);

        let grid = month_grid(self.week_start, first);
        let next_month = shift_picker_month(first, 1);
        let days = (next_month - first).num_days() as usize;
        let cells = (grid.leading + days).div_ceil(7) * 7;
        let mut chosen: Option<NaiveDate> = None;
        ui.vertical_centered(|ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for day in grid.labels {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 18.0), Sense::hover());
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        day,
                        fonts::medium(10.0),
                        tokens.text_faint,
                    );
                }
            });
            for row in 0..(cells / 7) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for col in 0..7 {
                        let index = row * 7 + col;
                        let Some(day_number) = index
                            .checked_sub(grid.leading)
                            .and_then(|value| (value < days).then_some(value + 1))
                        else {
                            ui.allocate_exact_size(egui::vec2(36.0, 28.0), Sense::hover());
                            continue;
                        };
                        let date = first + chrono::Days::new((day_number - 1) as u64);
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(36.0, 28.0), Sense::click());
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::Button,
                                true,
                                current == Some(date),
                                self.formats.date_format.format(date),
                            )
                        });
                        if response.hovered() {
                            ui.painter().rect_filled(
                                rect.shrink2(egui::vec2(3.0, 2.0)),
                                CornerRadius::same(6),
                                tokens.panel_hover,
                            );
                        }
                        if current == Some(date) {
                            ui.painter().rect(
                                rect.shrink2(egui::vec2(3.0, 2.0)),
                                CornerRadius::same(6),
                                tokens.accent_soft,
                                Stroke::new(1.0, tokens.accent),
                                StrokeKind::Inside,
                            );
                        } else if date == today {
                            ui.painter().rect_stroke(
                                rect.shrink2(egui::vec2(3.0, 2.0)),
                                CornerRadius::same(6),
                                Stroke::new(1.0, tokens.border_strong),
                                StrokeKind::Inside,
                            );
                        }
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            day_number.to_string(),
                            fonts::regular(12.0),
                            if current == Some(date) {
                                tokens.accent
                            } else {
                                tokens.text
                            },
                        );
                        if response.clicked() {
                            chosen = Some(date);
                        }
                    }
                });
            }
        });

        if let Some(date) = chosen {
            if start {
                self.start_text = date.to_string();
                self.apply_start_text(engine, toast);
            } else {
                self.due_text = date.to_string();
                self.apply_due_text(engine, toast);
            }
            self.dates_page = DatesPage::Main;
        }

        ui.add_space(2.0);
        widgets::menu_separator(ui, tokens);
        ui.horizontal(|ui| {
            if widgets::button(ui, tokens, "Today", ButtonStyle::Secondary, false).clicked() {
                if start {
                    self.start_text = today.to_string();
                    self.apply_start_text(engine, toast);
                } else {
                    self.due_text = today.to_string();
                    self.apply_due_text(engine, toast);
                }
                self.dates_page = DatesPage::Main;
            }
            if widgets::button(ui, tokens, "Clear", ButtonStyle::Ghost, false).clicked() {
                if start {
                    self.start_text.clear();
                    self.apply_start_text(engine, toast);
                } else {
                    self.due_text.clear();
                    self.apply_due_text(engine, toast);
                }
                self.dates_page = DatesPage::Main;
            }
        });
        let date_hint = self.formats.date_format.input_hint();
        let hint = if self.natural_language_dates {
            format!("Or type {date_hint}, tomorrow, or +3d")
        } else {
            format!("Or type {date_hint}")
        };
        ui.label(
            RichText::new(hint)
                .font(fonts::regular(10.0))
                .color(tokens.text_faint),
        );
        let text = if start {
            &mut self.start_text
        } else {
            &mut self.due_text
        };
        let field = ui
            .add(
                TextEdit::singleline(text)
                    .font(fonts::regular(12.0))
                    .hint_text(date_hint)
                    .desired_width(180.0)
                    .id_salt(if start {
                        "editor-start-manual"
                    } else {
                        "editor-due-manual"
                    }),
            )
            .accessible_name(title);
        if field.lost_focus() {
            if start {
                self.apply_start_text(engine, toast);
            } else {
                self.apply_due_text(engine, toast);
            }
            let invalid = if start {
                self.start_invalid
            } else {
                self.due_invalid
            };
            if !invalid {
                self.dates_page = DatesPage::Main;
            }
        }
    }

    fn reminder_row(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let relative = self
            .base
            .as_ref()
            .and_then(|task| task.reminders.iter().find(|reminder| reminder.at.is_none()))
            .map(|reminder| reminder.minutes_before);
        let absolute = self
            .base
            .as_ref()
            .and_then(|task| task.reminders.iter().find_map(|reminder| reminder.at));
        let label = if let Some(at) = absolute {
            if self
                .base
                .as_ref()
                .is_some_and(|task| task.reminders.len() > 1)
            {
                format!(
                    "{} reminders",
                    self.base
                        .as_ref()
                        .map(|task| task.reminders.len())
                        .unwrap_or(0)
                )
            } else {
                maham_engine::Reminder::absolute(at).label()
            }
        } else if let Some(minutes) = relative {
            maham_engine::Reminder::new(minutes).label()
        } else {
            "No reminder".to_owned()
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Remind")
                    .font(fonts::regular(12.0))
                    .color(tokens.text_muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (chevron, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
                widgets::paint_icon(
                    ui.painter(),
                    chevron,
                    Icon::ChevronRight,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
                let trigger = widgets::button(ui, tokens, &label, ButtonStyle::Ghost, false);
                if trigger.clicked() {
                    self.dates_page = DatesPage::Remind;
                }
            });
        });
    }

    /// Reminder options replace the Dates content instead of opening a nested
    /// popup: a second popup layer would dismiss the parent on the same click.
    fn reminder_page(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        widgets::menu_ui(ui, tokens);
        ui.set_width(300.0);
        if widgets::menu_item(ui, tokens, Icon::ArrowLeft, "Remind", tokens.text_muted).clicked() {
            self.dates_page = DatesPage::Main;
        }
        widgets::menu_separator(ui, tokens);

        let relative = self
            .base
            .as_ref()
            .and_then(|task| task.reminders.iter().find(|reminder| reminder.at.is_none()))
            .map(|reminder| reminder.minutes_before);
        let absolute = self
            .base
            .as_ref()
            .and_then(|task| task.reminders.iter().find_map(|reminder| reminder.at));
        let has_due = self
            .base
            .as_ref()
            .is_some_and(|task| task.due_date.is_some());
        let existing_reminders = self
            .base
            .as_ref()
            .map(|task| task.reminders.clone())
            .unwrap_or_default();

        for reminder in &existing_reminders {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(reminder.label())
                        .font(fonts::regular(11.0))
                        .color(tokens.text_muted),
                );
                if ui
                    .small_button("x")
                    .on_hover_text("Remove reminder")
                    .clicked()
                {
                    let next: Vec<_> = existing_reminders
                        .iter()
                        .filter(|candidate| candidate.id != reminder.id)
                        .cloned()
                        .collect();
                    self.dispatch_meta_patch(
                        engine,
                        toast,
                        TaskPatch {
                            reminders: Some(next),
                            ..Default::default()
                        },
                    );
                }
            });
        }

        if widgets::menu_item_selected(
            ui,
            tokens,
            Icon::Bell,
            "No reminder",
            tokens.text_muted,
            relative.is_none() && absolute.is_none(),
        )
        .clicked()
        {
            self.reminder_text.clear();
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    reminders: Some(Vec::new()),
                    ..Default::default()
                },
            );
            self.dates_page = DatesPage::Main;
        }
        for (minutes, option) in [
            (0, "At due time (9:00)"),
            (60, "1 hour before"),
            (1_440, "1 day before"),
            (10_080, "1 week before"),
        ] {
            let exists = existing_reminders
                .iter()
                .any(|reminder| reminder.at.is_none() && reminder.minutes_before == minutes);
            if widgets::menu_item_selected(ui, tokens, Icon::Bell, option, tokens.text, exists)
                .clicked()
            {
                self.reminder_text.clear();
                let mut next = existing_reminders.clone();
                if !exists {
                    next.push(maham_engine::Reminder::new(minutes));
                }
                self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        reminders: Some(next),
                        ..Default::default()
                    },
                );
                self.dates_page = DatesPage::Main;
            }
        }
        if !has_due && relative.is_some() {
            ui.label(
                RichText::new("Add a due date for this relative reminder to fire.")
                    .font(fonts::regular(10.0))
                    .color(tokens.danger),
            );
        }
        ui.add_space(4.0);
        widgets::menu_separator(ui, tokens);
        ui.label(
            RichText::new("Custom (YYYY-MM-DD HH:MM)")
                .font(fonts::regular(10.0))
                .color(tokens.text_faint),
        );
        let field = ui
            .add(
                TextEdit::singleline(&mut self.reminder_text)
                    .font(fonts::regular(11.5))
                    .hint_text("2026-12-09 14:30")
                    .desired_width(180.0)
                    .id_salt("editor-reminder-at"),
            )
            .accessible_name("Custom reminder");
        if field.lost_focus() && !self.reminder_text.trim().is_empty() {
            let raw = self.reminder_text.trim();
            match NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M") {
                Ok(naive) => {
                    if let Some(local) = Local.from_local_datetime(&naive).single() {
                        let mut next = existing_reminders.clone();
                        next.push(maham_engine::Reminder::absolute(local.with_timezone(&Utc)));
                        self.dispatch_meta_patch(
                            engine,
                            toast,
                            TaskPatch {
                                reminders: Some(next),
                                ..Default::default()
                            },
                        );
                        self.dates_page = DatesPage::Main;
                    } else {
                        toast.error("That local reminder time is ambiguous");
                    }
                }
                Err(_) => {
                    toast.error("Use YYYY-MM-DD HH:MM for the reminder");
                }
            }
        }
    }

    fn recurrence_row(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let recurrence = self.base.as_ref().and_then(|task| task.recurrence.clone());
        let label = recurrence
            .as_ref()
            .map(Recurrence::label)
            .unwrap_or_else(|| "Does not repeat".to_owned());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Repeat")
                    .font(fonts::regular(12.0))
                    .color(tokens.text_muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (chevron, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
                widgets::paint_icon(
                    ui.painter(),
                    chevron,
                    Icon::ChevronRight,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
                let trigger = widgets::button(ui, tokens, &label, ButtonStyle::Ghost, false);
                if trigger.clicked() {
                    self.dates_page = DatesPage::Repeat;
                }
            });
        });
    }

    fn recurrence_page(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        widgets::menu_ui(ui, tokens);
        ui.set_width(300.0);
        if widgets::menu_item(ui, tokens, Icon::ArrowLeft, "Repeat", tokens.text_muted).clicked() {
            self.dates_page = DatesPage::Main;
        }
        widgets::menu_separator(ui, tokens);

        let recurrence = self.base.as_ref().and_then(|task| task.recurrence.clone());
        if widgets::menu_item_selected(
            ui,
            tokens,
            Icon::Repeat,
            "Does not repeat",
            tokens.text_muted,
            recurrence.is_none(),
        )
        .clicked()
        {
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    recurrence: Some(None),
                    ..Default::default()
                },
            );
            self.dates_page = DatesPage::Main;
        }
        for frequency in [
            RecurrenceFrequency::Daily,
            RecurrenceFrequency::Weekly,
            RecurrenceFrequency::Monthly,
            RecurrenceFrequency::Yearly,
        ] {
            let selected = recurrence
                .as_ref()
                .is_some_and(|rule| rule.frequency == frequency);
            if widgets::menu_item_selected(
                ui,
                tokens,
                Icon::Calendar,
                &format!("Every {}", frequency.unit_label()),
                tokens.text,
                selected,
            )
            .clicked()
            {
                self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        recurrence: Some(Some(Recurrence::new(frequency))),
                        ..Default::default()
                    },
                );
            }
        }
        if let Some(rule) = &recurrence {
            ui.add_space(4.0);
            widgets::menu_separator(ui, tokens);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Every")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_muted),
                );
                let mut interval = rule.interval.max(1);
                let response = ui.add(
                    egui::DragValue::new(&mut interval)
                        .speed(1.0)
                        .range(1..=999),
                );
                ui.label(
                    RichText::new(format!("{}s", rule.frequency.unit_label()))
                        .font(fonts::regular(11.0))
                        .color(tokens.text_muted),
                );
                if response.changed() {
                    self.dispatch_meta_patch(
                        engine,
                        toast,
                        TaskPatch {
                            recurrence: Some(Some(Recurrence {
                                frequency: rule.frequency,
                                interval,
                            })),
                            ..Default::default()
                        },
                    );
                }
            });
            ui.label(
                RichText::new("The next occurrence is created when this task is done.")
                    .font(fonts::regular(10.0))
                    .color(tokens.text_faint),
            );
            if self.base.as_ref().and_then(|task| task.due_date).is_none() {
                ui.label(
                    RichText::new("Add a due date to generate occurrences.")
                        .font(fonts::regular(10.0))
                        .color(tokens.danger),
                );
            }
        }
    }

    fn show_tags(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        property_row(ui, tokens, Icon::Tag, "Tags", |ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            let tags = self.tags.clone();
            let mut remove: Option<String> = None;
            for tag in tags {
                if removable_tag(ui, tokens, &tag) {
                    remove = Some(tag);
                }
            }
            if let Some(tag) = remove {
                let mut next: Vec<String> =
                    self.tags.iter().filter(|t| **t != tag).cloned().collect();
                next.retain(|t| t != &tag);
                if self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        tags: Some(next),
                        ..Default::default()
                    },
                ) {
                    self.tags.retain(|t| t != &tag);
                }
            }

            let response = ui
                .add(
                    TextEdit::singleline(&mut self.tag_input)
                        .font(fonts::regular(12.0))
                        .text_color(tokens.text)
                        .hint_text("+ Add tag")
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(90.0)
                        .id_salt("editor-tag-input"),
                )
                .accessible_name("Add a tag");
            let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
            if enter && (response.has_focus() || response.lost_focus()) {
                self.add_tag(engine, toast);
            }
        });
    }

    fn show_custom_fields(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        task: &Task,
    ) {
        let fields = engine.fields_for_task(task);
        if fields.is_empty() {
            return;
        }

        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (chevron, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                chevron,
                Icon::ChevronDown,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.label(
                RichText::new("Fields")
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
        });
        ui.add_space(SPACE_1);

        for field in fields {
            let icon = crate::columns::field_kind_icon(field.kind);
            let label = if field.required {
                format!("{} *", field.name)
            } else {
                field.name.clone()
            };
            property_row(ui, tokens, icon, &label, |ui| match field.kind {
                FieldKind::Text
                | FieldKind::LongText
                | FieldKind::Number
                | FieldKind::Currency
                | FieldKind::Date
                | FieldKind::Email
                | FieldKind::Phone
                | FieldKind::Url
                | FieldKind::Progress => {
                    let currency_hint = format!("Amount in {}", self.formats.currency.code());
                    let hint = match field.kind {
                        FieldKind::Number => "Number",
                        FieldKind::Currency => currency_hint.as_str(),
                        FieldKind::Date => "YYYY-MM-DD",
                        FieldKind::Email => "name@example.com",
                        FieldKind::Phone => "Phone number",
                        FieldKind::Url => "https://example.com",
                        FieldKind::Progress => "0-100",
                        _ => "Value",
                    };
                    let multiline = field.kind == FieldKind::LongText;
                    let response = {
                        let draft = self.field_drafts.entry(field.id.clone()).or_default();
                        if multiline {
                            ui.add(
                                TextEdit::multiline(draft)
                                    .font(fonts::regular(12.5))
                                    .hint_text(hint)
                                    .desired_rows(4)
                                    .desired_width(f32::INFINITY)
                                    .id_salt(("editor-field", &field.id)),
                            )
                        } else {
                            ui.add(
                                TextEdit::singleline(draft)
                                    .font(fonts::regular(12.5))
                                    .hint_text(hint)
                                    .desired_width(f32::INFINITY)
                                    .id_salt(("editor-field", &field.id)),
                            )
                        }
                    };
                    let commit = response.lost_focus()
                        || (!multiline
                            && response.has_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter)));
                    if commit {
                        let raw = self
                            .field_drafts
                            .get(&field.id)
                            .cloned()
                            .unwrap_or_default();
                        match parse_field_input(&field, &raw) {
                            Ok(value) => {
                                self.dispatch_field(engine, toast, &field.id, value);
                            }
                            Err(message) => toast.error(message),
                        }
                    }
                }
                FieldKind::Location => {
                    let (mut latitude, mut longitude, mut location_label) =
                        self.location_drafts(&field);
                    let lat_response = ui
                        .add(
                            TextEdit::singleline(&mut latitude)
                                .font(fonts::regular(12.5))
                                .hint_text("Latitude")
                                .desired_width(88.0)
                                .id_salt(("editor-location-lat", &field.id)),
                        )
                        .accessible_name("Latitude");
                    let lng_response = ui
                        .add(
                            TextEdit::singleline(&mut longitude)
                                .font(fonts::regular(12.5))
                                .hint_text("Longitude")
                                .desired_width(88.0)
                                .id_salt(("editor-location-lng", &field.id)),
                        )
                        .accessible_name("Longitude");
                    let label_response = ui
                        .add(
                            TextEdit::singleline(&mut location_label)
                                .font(fonts::regular(12.5))
                                .hint_text("Label (optional)")
                                .desired_width(f32::INFINITY)
                                .id_salt(("editor-location-label", &field.id)),
                        )
                        .accessible_name("Location label");
                    if let Some((next_lat, next_lng, next_label)) =
                        LocationValue::split_pasted(&latitude)
                    {
                        latitude = next_lat;
                        longitude = next_lng;
                        if location_label.trim().is_empty() {
                            location_label = next_label.unwrap_or_default();
                        }
                    }
                    self.set_location_drafts(&field.id, &latitude, &longitude, &location_label);
                    if let Some(error) = self.field_errors.get(&field.id) {
                        ui.label(
                            RichText::new(error)
                                .font(fonts::regular(10.0))
                                .color(tokens.danger),
                        );
                    } else if latitude.trim().is_empty() && longitude.trim().is_empty() {
                        ui.label(
                            RichText::new("Paste lat,lng into latitude to split it.")
                                .font(fonts::regular(9.5))
                                .color(tokens.text_faint),
                        );
                    }
                    let clear_draft = latitude.trim().is_empty()
                        && longitude.trim().is_empty()
                        && location_label.trim().is_empty();
                    let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let commit = enter
                        || (lat_response.lost_focus() && !longitude.trim().is_empty())
                        || (lng_response.lost_focus() && !latitude.trim().is_empty())
                        || (label_response.lost_focus() && !clear_draft);
                    if commit {
                        if clear_draft {
                            self.field_errors.remove(&field.id);
                            self.dispatch_field(engine, toast, &field.id, None);
                        } else {
                            match LocationValue::from_parts(&latitude, &longitude, &location_label)
                            {
                                Ok(location) => {
                                    self.field_errors.remove(&field.id);
                                    self.dispatch_field(
                                        engine,
                                        toast,
                                        &field.id,
                                        Some(FieldValue::Text(location.canonical())),
                                    );
                                }
                                Err(error) => {
                                    self.field_errors
                                        .insert(field.id.clone(), error.message().to_owned());
                                }
                            }
                        }
                    }
                }
                FieldKind::Select => {
                    let current = self
                        .base
                        .as_ref()
                        .and_then(|task| task.field(&field.id))
                        .and_then(FieldValue::as_text)
                        .map(str::to_owned);
                    let mut chosen: Option<Option<String>> = None;
                    let response = if let Some(text) = &current {
                        value_pill(ui, tokens, text, field_option_color(&field, text))
                    } else {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(90.0, 30.0), Sense::click());
                        ui.painter().text(
                            pos2(rect.left(), rect.center().y),
                            Align2::LEFT_CENTER,
                            "—",
                            fonts::regular(13.0),
                            tokens.text_faint,
                        );
                        response
                    };
                    egui::Popup::menu(&response).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        for option in &field.options {
                            let selected = current.as_deref() == Some(option.as_str());
                            if widgets::menu_item_selected(
                                ui,
                                tokens,
                                Icon::Circle,
                                option,
                                field_option_color(&field, option),
                                selected,
                            )
                            .clicked()
                            {
                                chosen = Some(Some(option.clone()));
                                ui.close();
                            }
                        }
                        if current.is_some() {
                            widgets::menu_separator(ui, tokens);
                            if widgets::menu_item(
                                ui,
                                tokens,
                                Icon::Close,
                                "Clear",
                                tokens.text_muted,
                            )
                            .clicked()
                            {
                                chosen = Some(None);
                                ui.close();
                            }
                        }
                    });
                    if let Some(value) = chosen {
                        self.dispatch_field(engine, toast, &field.id, value.map(FieldValue::Text));
                    }
                }
                FieldKind::Labels => {
                    let current: Vec<String> = self
                        .base
                        .as_ref()
                        .and_then(|task| task.field(&field.id))
                        .map(|value| match value {
                            FieldValue::List(values) => values.clone(),
                            FieldValue::Text(text) => text
                                .split(',')
                                .map(str::trim)
                                .filter(|value| !value.is_empty())
                                .map(str::to_owned)
                                .collect(),
                            _ => Vec::new(),
                        })
                        .unwrap_or_default();
                    let label = if current.is_empty() {
                        "—".to_owned()
                    } else if current.len() <= 2 {
                        current.join(", ")
                    } else {
                        format!("{}, +{}", current[..2].join(", "), current.len() - 2)
                    };
                    let response = value_pill(ui, tokens, &label, tokens.text_muted);
                    let mut chosen = current.clone();
                    let mut changed = false;
                    egui::Popup::menu(&response).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        if field.options.is_empty() {
                            ui.label(
                                RichText::new("Add options to this field first.")
                                    .font(fonts::regular(10.5))
                                    .color(tokens.text_muted),
                            );
                            return;
                        }
                        for option in &field.options {
                            let selected = chosen
                                .iter()
                                .any(|value| value.eq_ignore_ascii_case(option));
                            if widgets::menu_item_selected(
                                ui,
                                tokens,
                                Icon::Tag,
                                option,
                                field_option_color(&field, option),
                                selected,
                            )
                            .clicked()
                            {
                                if selected {
                                    chosen.retain(|value| !value.eq_ignore_ascii_case(option));
                                } else {
                                    chosen.push(option.clone());
                                }
                                changed = true;
                            }
                        }
                    });
                    if changed {
                        let value = if chosen.is_empty() {
                            None
                        } else {
                            Some(FieldValue::List(chosen))
                        };
                        self.dispatch_field(engine, toast, &field.id, value);
                    }
                }
                FieldKind::Rating => {
                    let current = self
                        .base
                        .as_ref()
                        .and_then(|task| task.field(&field.id))
                        .and_then(FieldValue::as_number)
                        .unwrap_or(0.0)
                        .round() as u32;
                    let mut chosen: Option<Option<FieldValue>> = None;
                    ui.horizontal(|ui| {
                        for star in 1..=5 {
                            let filled = star <= current;
                            if widgets::icon_button_sized(
                                ui,
                                tokens,
                                Icon::Star,
                                &format!("{star} stars"),
                                filled,
                                22.0,
                            )
                            .clicked()
                            {
                                chosen = Some(if star == current {
                                    None
                                } else {
                                    Some(FieldValue::Number(star as f64))
                                });
                            }
                        }
                    });
                    if let Some(value) = chosen {
                        self.dispatch_field(engine, toast, &field.id, value);
                    }
                }
                FieldKind::Checkbox => {
                    let mut checked = self
                        .base
                        .as_ref()
                        .and_then(|task| task.field(&field.id))
                        .and_then(FieldValue::as_bool)
                        .unwrap_or(false);
                    if ui.checkbox(&mut checked, "Checked").changed() {
                        self.dispatch_field(
                            engine,
                            toast,
                            &field.id,
                            Some(FieldValue::Bool(checked)),
                        );
                    }
                }
            });
            ui.add_space(SPACE_3);
        }
    }

    fn location_drafts(&mut self, field: &FieldDef) -> (String, String, String) {
        let current = self
            .base
            .as_ref()
            .and_then(|task| task.field(&field.id))
            .and_then(LocationValue::from_field);
        let latitude = self
            .field_drafts
            .entry(format!("{}:latitude", field.id))
            .or_insert_with(|| {
                current
                    .as_ref()
                    .map(LocationValue::latitude_text)
                    .unwrap_or_default()
            })
            .clone();
        let longitude = self
            .field_drafts
            .entry(format!("{}:longitude", field.id))
            .or_insert_with(|| {
                current
                    .as_ref()
                    .map(LocationValue::longitude_text)
                    .unwrap_or_default()
            })
            .clone();
        let label = self
            .field_drafts
            .entry(format!("{}:label", field.id))
            .or_insert_with(|| {
                current
                    .as_ref()
                    .and_then(|location| location.label.clone())
                    .unwrap_or_default()
            })
            .clone();
        (latitude, longitude, label)
    }

    fn set_location_drafts(
        &mut self,
        field_id: &str,
        latitude: &str,
        longitude: &str,
        label: &str,
    ) {
        self.field_drafts
            .insert(format!("{field_id}:latitude"), latitude.to_owned());
        self.field_drafts
            .insert(format!("{field_id}:longitude"), longitude.to_owned());
        self.field_drafts
            .insert(format!("{field_id}:label"), label.to_owned());
    }

    fn dispatch_field(
        &mut self,
        engine: &mut Engine,
        toast: &mut ToastState,
        field_id: &str,
        value: Option<FieldValue>,
    ) -> bool {
        let Some(key) = self.task_key.clone() else {
            return false;
        };
        match engine.execute(Command::SetTaskField {
            key: key.clone(),
            field: field_id.to_owned(),
            value,
        }) {
            Ok(_) => {
                if let Some(task) = engine.task(&key) {
                    self.base = Some(task.clone());
                    self.field_drafts = task
                        .fields
                        .iter()
                        .map(|(id, value)| (id.clone(), field_value_text(value)))
                        .collect();
                    self.field_errors.remove(field_id);
                }
                true
            }
            Err(err) => {
                toast.error(format!("Could not update field: {err}"));
                false
            }
        }
    }

    fn apply_due_text(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let raw = self.due_text.trim();
        if raw.is_empty() {
            self.due_invalid = false;
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    due_date: Some(None),
                    ..Default::default()
                },
            );
            return;
        }
        match self.parse_manual_date(raw) {
            Some(date) => {
                self.due_invalid = false;
                self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        due_date: Some(Some(date)),
                        ..Default::default()
                    },
                );
            }
            None => {
                self.due_invalid = true;
            }
        }
    }

    fn apply_start_text(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let raw = self.start_text.trim();
        if raw.is_empty() {
            self.start_invalid = false;
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    start_date: Some(None),
                    ..Default::default()
                },
            );
            return;
        }
        match self.parse_manual_date(raw) {
            Some(date) => {
                self.start_invalid = false;
                self.dispatch_meta_patch(
                    engine,
                    toast,
                    TaskPatch {
                        start_date: Some(Some(date)),
                        ..Default::default()
                    },
                );
            }
            None => {
                self.start_invalid = true;
            }
        }
    }

    /// Parses the manual date field. The Labs toggle adds relative phrases;
    /// the usual date formats, including ISO, stay accepted either way.
    fn parse_manual_date(&self, raw: &str) -> Option<NaiveDate> {
        if self.natural_language_dates {
            parse_natural_language_date(raw, self.today)
                .or_else(|| self.formats.date_format.parse_date(raw))
        } else {
            self.formats.date_format.parse_date(raw)
        }
    }

    fn add_tag(&mut self, engine: &mut Engine, toast: &mut ToastState) {
        let tag = self
            .tag_input
            .trim()
            .trim_start_matches('#')
            .trim()
            .to_owned();
        if tag.is_empty() {
            return;
        }
        let mut tags = self.tags.clone();
        tags.push(tag);
        if self.dispatch_meta_patch(
            engine,
            toast,
            TaskPatch {
                tags: Some(tags),
                ..Default::default()
            },
        ) {
            self.tag_input.clear();
        }
    }

    fn show_dependencies(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(key) = self.task_key.clone() else {
            return;
        };
        let Some(task) = engine.task(&key).cloned() else {
            return;
        };
        let waiting: Vec<(String, String)> = task
            .waiting_on
            .iter()
            .filter_map(|dependency| {
                engine
                    .task(dependency)
                    .map(|task| (dependency.clone(), task.title.clone()))
            })
            .collect();
        let blocking: Vec<(String, String)> = engine
            .blocking(&key)
            .into_iter()
            .map(|task| (task.key(), task.title.clone()))
            .collect();
        let unresolved = engine.unresolved_dependencies(&key);

        let dependencies_collapsed = self.collapsed_sections.contains("dependencies");
        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                icon,
                Icon::ArrowRight,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            let label = ui.add(
                Label::new(
                    RichText::new("Dependencies")
                        .font(fonts::semibold(13.0))
                        .color(tokens.text),
                )
                .sense(Sense::click()),
            );
            if label.clicked() {
                if dependencies_collapsed {
                    self.collapsed_sections.remove("dependencies");
                } else {
                    self.collapsed_sections.insert("dependencies".to_owned());
                }
            }
        });
        ui.add_space(SPACE_1);
        if dependencies_collapsed {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new(format!(
                        "{} waiting · {} blocking",
                        waiting.len(),
                        blocking.len()
                    ))
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
                );
            });
            return;
        }

        for (dependency_key, title) in &waiting {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new(format!("Waiting on · {title}"))
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
                if ui
                    .small_button("x")
                    .on_hover_text("Remove dependency")
                    .clicked()
                {
                    let mut next = task.waiting_on.clone();
                    next.retain(|existing| existing != dependency_key);
                    if let Err(err) = engine.execute(Command::SetDependencies {
                        key: key.clone(),
                        waiting_on: next,
                    }) {
                        toast.error(format!("Could not remove dependency: {err}"));
                    }
                }
            });
        }
        for (_, title) in &blocking {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new(format!("Blocking · {title}"))
                        .font(fonts::regular(12.0))
                        .color(tokens.text_faint),
                );
            });
        }
        if unresolved > 0 {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new(format!(
                        "{unresolved} unresolved {}",
                        if unresolved == 1 {
                            "dependency"
                        } else {
                            "dependencies"
                        }
                    ))
                    .font(fonts::regular(11.5))
                    .color(tokens.warning),
                )
                .on_hover_text("The linked task was moved or deleted. The link stays in the file.");
            });
        }

        let candidates: Vec<(String, String)> = engine
            .tasks()
            .iter()
            .filter(|candidate| {
                candidate.key() != key
                    && !task.waiting_on.contains(&candidate.key())
                    && candidate.parent.is_none()
            })
            .map(|candidate| (candidate.key(), candidate.title.clone()))
            .collect();
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            let add = widgets::button(ui, tokens, "Add dependency", ButtonStyle::Ghost, false);
            egui::Popup::menu(&add).show(|ui| {
                widgets::menu_ui(ui, tokens);
                if candidates.is_empty() {
                    ui.label(
                        RichText::new("No other tasks")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                }
                for (candidate_key, title) in &candidates {
                    if widgets::menu_item(ui, tokens, Icon::ArrowRight, title, tokens.text_muted)
                        .clicked()
                    {
                        let mut next = task.waiting_on.clone();
                        next.push(candidate_key.clone());
                        if let Err(err) = engine.execute(Command::SetDependencies {
                            key: key.clone(),
                            waiting_on: next,
                        }) {
                            toast.error(format!("Could not add dependency: {err}"));
                        }
                        ui.close();
                    }
                }
            });
        });
        ui.add_space(SPACE_2);
    }

    fn show_relationships(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(key) = self.task_key.clone() else {
            return;
        };
        let Some(task) = engine.task(&key).cloned() else {
            return;
        };
        let mut related: Vec<(String, String)> = Vec::new();
        for related_key in &task.related {
            if let Some(target) = engine.task(related_key) {
                related.push((target.key(), target.title.clone()));
            }
        }
        let reverse: Vec<(String, String)> = engine
            .tasks()
            .iter()
            .filter(|candidate| candidate.key() != key && candidate.related.contains(&key))
            .map(|candidate| (candidate.key(), candidate.title.clone()))
            .collect();

        let related_collapsed = self.collapsed_sections.contains("related");
        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                icon,
                Icon::Connector,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            let label = ui.add(
                Label::new(
                    RichText::new("Related")
                        .font(fonts::semibold(13.0))
                        .color(tokens.text),
                )
                .sense(Sense::click()),
            );
            if label.clicked() {
                if related_collapsed {
                    self.collapsed_sections.remove("related");
                } else {
                    self.collapsed_sections.insert("related".to_owned());
                }
            }
        });
        ui.add_space(SPACE_1);
        if related_collapsed {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new(format!(
                        "{} related · {} reverse",
                        related.len(),
                        reverse.len()
                    ))
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
                );
            });
            return;
        }

        for (related_key, title) in &related {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                let label = ui.add(
                    Label::new(
                        RichText::new(title)
                            .font(fonts::regular(12.0))
                            .color(tokens.text),
                    )
                    .sense(Sense::click()),
                );
                if label.clicked() {
                    let _ = engine.execute(Command::SelectTask {
                        key: Some(related_key.clone()),
                    });
                }
                if ui
                    .small_button("x")
                    .on_hover_text("Remove related task")
                    .clicked()
                {
                    let mut next = task.related.clone();
                    next.retain(|existing| existing != related_key);
                    if let Err(err) = engine.execute(Command::SetRelated {
                        key: key.clone(),
                        related: next,
                    }) {
                        toast.error(format!("Could not remove related task: {err}"));
                    }
                }
            });
        }
        for (source_key, title) in &reverse {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                let label = ui
                    .add(
                        Label::new(
                            RichText::new(format!("{title} · related from another task"))
                                .font(fonts::regular(11.5))
                                .color(tokens.text_faint),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_text("This task links here");
                if label.clicked() {
                    let _ = engine.execute(Command::SelectTask {
                        key: Some(source_key.clone()),
                    });
                }
            });
        }

        let candidates: Vec<(String, String)> = engine
            .tasks()
            .iter()
            .filter(|candidate| {
                let candidate_key = candidate.key();
                candidate_key != key
                    && !task.related.contains(&candidate_key)
                    && !candidate.related.contains(&key)
            })
            .map(|candidate| (candidate.key(), candidate.title.clone()))
            .collect();
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            let add = widgets::button(ui, tokens, "Add related task", ButtonStyle::Ghost, false);
            egui::Popup::menu(&add).show(|ui| {
                widgets::menu_ui(ui, tokens);
                if candidates.is_empty() {
                    ui.label(
                        RichText::new("No other tasks")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                }
                for (candidate_key, title) in &candidates {
                    if widgets::menu_item(ui, tokens, Icon::Connector, title, tokens.text_muted)
                        .clicked()
                    {
                        let mut next = task.related.clone();
                        next.push(candidate_key.clone());
                        if let Err(err) = engine.execute(Command::SetRelated {
                            key: key.clone(),
                            related: next,
                        }) {
                            toast.error(format!("Could not add related task: {err}"));
                        }
                        ui.close();
                    }
                }
            });
        });
        ui.add_space(SPACE_2);
    }

    fn show_subtasks(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        enum Action {
            Select(String),
            Toggle(String, bool),
            Add(String),
        }

        let Some(parent) = self.task_key.clone() else {
            return;
        };
        let mut subtasks: Vec<(String, String, bool, usize)> = Vec::new();
        collect_subtask_rows(engine, &parent, 0, &mut subtasks);
        let direct = engine.subtask_rollup(&parent);
        let nested = engine.nested_subtask_rollup(&parent);

        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                icon,
                Icon::CheckCheck,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.label(
                RichText::new("Subtasks")
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
            ui.add_space(6.0);
            if direct.is_empty() {
                ui.label(
                    RichText::new("No subtasks")
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                );
            } else {
                ui.label(
                    RichText::new(format!("{} of {} complete", direct.completed, direct.total))
                        .font(fonts::medium(10.5))
                        .color(widgets::subtask_progress_color(tokens, direct)),
                );
            }
        });
        if !direct.is_empty() {
            ui.add_space(4.0);
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
            let bar = bar.shrink2(vec2(8.0, 0.0));
            widgets::paint_progress_bar(
                ui.painter(),
                bar,
                direct.percent() as f32 / 100.0,
                tokens.border,
                widgets::subtask_progress_color(tokens, direct),
            );
            if nested.total > direct.total {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "{} of {} complete including nested",
                            nested.completed, nested.total
                        ))
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                    );
                });
            }
        }
        ui.add_space(SPACE_1);

        let mut action: Option<Action> = None;
        let mut ask_convert: Option<(String, String)> = None;
        for (key, title, done, depth) in &subtasks {
            ui.horizontal(|ui| {
                ui.add_space(14.0 + *depth as f32 * 16.0);
                let mut checked = *done;
                if ui.checkbox(&mut checked, "").changed() {
                    action = Some(Action::Toggle(key.clone(), checked));
                }
                let response = ui.label(RichText::new(title).font(fonts::regular(12.5)).color(
                    if *done {
                        tokens.text_muted
                    } else {
                        tokens.text
                    },
                ));
                if response.clicked() {
                    action = Some(Action::Select(key.clone()));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let more = widgets::icon_button_sized(
                        ui,
                        tokens,
                        Icon::Ellipsis,
                        &format!("More actions for subtask {title}"),
                        false,
                        22.0,
                    );
                    egui::Popup::menu(&more)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            widgets::menu_ui(ui, tokens);
                            if widgets::menu_item(
                                ui,
                                tokens,
                                Icon::ArrowRight,
                                "Convert to checklist item",
                                tokens.text,
                            )
                            .clicked()
                            {
                                ask_convert = Some((key.clone(), title.clone()));
                                ui.close();
                            }
                        });
                });
            });
        }

        if let Some((child, title)) = ask_convert {
            let checklist_id = engine.task(&parent).and_then(|task| {
                (task.checklists.len() == 1).then(|| task.checklists[0].id.clone())
            });
            self.checklist_confirm = Some(ChecklistConfirm::SubtaskToItem {
                parent: parent.clone(),
                child,
                title,
                checklist_id,
            });
        }

        ui.horizontal(|ui| {
            ui.add_space(14.0);
            let response = ui
                .add(
                    TextEdit::singleline(&mut self.subtask_input)
                        .font(fonts::regular(12.0))
                        .text_color(tokens.text)
                        .hint_text("+ Add subtask")
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(180.0)
                        .id_salt("editor-subtask"),
                )
                .accessible_name("Add a subtask");
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                let title = self.subtask_input.trim().to_owned();
                if !title.is_empty() {
                    action = Some(Action::Add(title));
                }
            }
        });
        ui.add_space(SPACE_2);

        let checklists = engine
            .task(&parent)
            .map(|task| task.checklists.clone())
            .unwrap_or_default();
        let mut cancel_convert = false;
        let mut confirm_convert = false;
        let mut selected_checklist: Option<String> = None;
        if let Some(ChecklistConfirm::SubtaskToItem {
            parent: confirm_parent,
            child,
            title,
            checklist_id,
        }) = self.checklist_confirm.clone()
        {
            if confirm_parent == parent {
                selected_checklist = checklist_id.clone();
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(format!("Move \"{title}\" into a checklist?"))
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                    );
                });
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    if checklists.len() > 1 {
                        egui::ComboBox::from_id_salt("subtask-checklist-choice")
                            .selected_text(
                                selected_checklist
                                    .as_deref()
                                    .and_then(|id| {
                                        checklists.iter().find(|checklist| checklist.id == id)
                                    })
                                    .map(|checklist| checklist.name.clone())
                                    .unwrap_or_else(|| "Choose checklist".to_owned()),
                            )
                            .show_ui(ui, |ui| {
                                for checklist in &checklists {
                                    ui.selectable_value(
                                        &mut selected_checklist,
                                        Some(checklist.id.clone()),
                                        &checklist.name,
                                    );
                                }
                            });
                    } else if let Some(checklist) = checklists.first() {
                        ui.label(
                            RichText::new(format!("Into \"{}\"", checklist.name))
                                .font(fonts::regular(11.0))
                                .color(tokens.text_faint),
                        );
                    } else {
                        ui.label(
                            RichText::new("A new checklist will be created")
                                .font(fonts::regular(11.0))
                                .color(tokens.text_faint),
                        );
                    }
                    let ready = checklists.len() <= 1 || selected_checklist.is_some();
                    if ui
                        .add_enabled_ui(ready, |ui| {
                            widgets::button(
                                ui,
                                tokens,
                                "Move to checklist",
                                ButtonStyle::Secondary,
                                false,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        confirm_convert = true;
                    }
                    if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        cancel_convert = true;
                    }
                });
                ui.add_space(SPACE_2);
                if !confirm_convert && selected_checklist != checklist_id {
                    self.checklist_confirm = Some(ChecklistConfirm::SubtaskToItem {
                        parent: confirm_parent,
                        child,
                        title,
                        checklist_id: selected_checklist.clone(),
                    });
                }
            }
        }
        if cancel_convert {
            self.checklist_confirm = None;
        }
        if confirm_convert {
            let child = match &self.checklist_confirm {
                Some(ChecklistConfirm::SubtaskToItem { child, .. }) => child.clone(),
                _ => String::new(),
            };
            if !child.is_empty() {
                match engine.execute(Command::ConvertSubtaskToChecklistItem {
                    parent: parent.clone(),
                    child,
                    checklist_id: selected_checklist,
                }) {
                    Ok(_) => {
                        self.checklist_confirm = None;
                        self.sync_checklists(engine);
                        toast.success("Moved the subtask into the checklist");
                    }
                    Err(err) => toast.error(format!("Could not convert subtask: {err}")),
                }
            }
        }

        match action {
            Some(Action::Select(key)) => {
                let _ = engine.execute(Command::SelectTask { key: Some(key) });
            }
            Some(Action::Toggle(key, done)) => {
                let target_kind = if done { Status::Done } else { Status::Todo };
                let list = engine.task(&key).and_then(|task| task.list.clone());
                let status = engine
                    .config()
                    .statuses_for_list(list.as_deref())
                    .iter()
                    .find(|status| status.kind == target_kind)
                    .map(|status| status.id.clone());
                if let Some(status) = status {
                    if done {
                        self.pending_status = Some(PendingStatusChange {
                            key: key.clone(),
                            status,
                        });
                    } else if engine
                        .execute(Command::UpdateTask {
                            key,
                            patch: TaskPatch {
                                status: Some(status),
                                ..Default::default()
                            },
                        })
                        .is_err()
                    {
                        toast.error("Could not update subtask");
                    }
                }
            }
            Some(Action::Add(title)) => {
                match engine.execute(Command::CreateSubtask { parent, title }) {
                    Ok(_) => self.subtask_input.clear(),
                    Err(err) => toast.error(format!("Could not add subtask: {err}")),
                }
            }
            None => {}
        }
    }

    fn show_checklists(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        #[derive(Clone)]
        enum Action {
            AddChecklist,
            RenameChecklist {
                checklist_id: String,
                name: String,
            },
            DeleteChecklist {
                checklist_id: String,
            },
            ReorderChecklist {
                checklist_id: String,
                offset: isize,
            },
            AddItem {
                checklist_id: String,
                text: String,
            },
            RenameItem {
                checklist_id: String,
                item_id: String,
                text: String,
            },
            ToggleItem {
                checklist_id: String,
                item_id: String,
                done: bool,
            },
            SetAssignee {
                checklist_id: String,
                item_id: String,
                assignee: Option<String>,
            },
            SetDue {
                checklist_id: String,
                item_id: String,
                due: Option<String>,
            },
            DeleteItem {
                checklist_id: String,
                item_id: String,
            },
            ReorderItem {
                checklist_id: String,
                item_id: String,
                offset: isize,
            },
            ConvertItem {
                checklist_id: String,
                item_id: String,
            },
        }

        let Some(key) = self.task_key.clone() else {
            return;
        };
        let checklist_templates = engine.config().checklist_templates.clone();
        let mut action: Option<Action> = None;

        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                icon,
                Icon::CheckCheck,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.label(
                RichText::new("Checklists")
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
            if !checklist_templates.is_empty() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let add = widgets::icon_button(ui, tokens, Icon::Plus, "Add checklist", false);
                    egui::Popup::menu(&add).show(|ui| {
                        widgets::menu_ui(ui, tokens);
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::CheckCheck,
                            "Blank checklist",
                            tokens.text,
                        )
                        .clicked()
                        {
                            action = Some(Action::AddChecklist);
                            ui.close();
                        }
                        for template in &checklist_templates {
                            if widgets::menu_item(
                                ui,
                                tokens,
                                Icon::Layers,
                                &template.name,
                                tokens.text,
                            )
                            .clicked()
                            {
                                if let Err(err) =
                                    engine.execute(Command::AddChecklistFromTemplate {
                                        key: key.clone(),
                                        template: template.id.clone(),
                                    })
                                {
                                    toast.error(format!("Could not add checklist: {err}"));
                                }
                                ui.close();
                            }
                        }
                    });
                });
            }
        });
        ui.add_space(SPACE_1);

        let checklists = self.checklists.clone();
        if checklists.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                if widgets::button(ui, tokens, "Create checklist", ButtonStyle::Ghost, false)
                    .clicked()
                {
                    action = Some(Action::AddChecklist);
                }
            });
        }

        for (checklist_index, checklist) in checklists.iter().enumerate() {
            let collapsed = self.collapsed_checklists.contains(&checklist.id);
            let editing_name = self.checklist_name_edit.as_deref() == Some(checklist.id.as_str());
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let chevron = if collapsed {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                };
                let toggle = widgets::icon_button_sized(
                    ui,
                    tokens,
                    chevron,
                    if collapsed {
                        "Expand checklist"
                    } else {
                        "Collapse checklist"
                    },
                    false,
                    20.0,
                );
                if toggle.clicked() {
                    if collapsed {
                        self.collapsed_checklists.remove(&checklist.id);
                    } else {
                        self.collapsed_checklists.insert(checklist.id.clone());
                    }
                }
                if editing_name {
                    let field = egui::Frame::NONE
                        .fill(tokens.panel_alt)
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .inner_margin(Margin::symmetric(4, 1))
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::singleline(&mut self.checklist_name_draft)
                                    .font(fonts::medium(12.5))
                                    .text_color(tokens.text)
                                    .frame(Frame::NONE)
                                    .margin(Margin::ZERO)
                                    .desired_width(146.0)
                                    .id_salt(("checklist-name", &checklist.id)),
                            )
                            .accessible_name(format!("Rename checklist {}", checklist.name))
                        })
                        .inner;
                    if self.checklist_focus.as_deref() == Some(checklist.id.as_str()) {
                        field.request_focus();
                        self.checklist_focus = None;
                    }
                    let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                    if escape {
                        self.checklist_name_edit = None;
                        self.checklist_name_draft.clear();
                    } else if enter || field.lost_focus() {
                        action = Some(Action::RenameChecklist {
                            checklist_id: checklist.id.clone(),
                            name: self.checklist_name_draft.clone(),
                        });
                    }
                } else {
                    let response = ui
                        .add(
                            egui::Label::new(
                                RichText::new(&checklist.name)
                                    .font(fonts::medium(12.5))
                                    .color(tokens.text),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_text("Click to rename");
                    if response.clicked() {
                        self.checklist_name_edit = Some(checklist.id.clone());
                        self.checklist_name_draft = checklist.name.clone();
                        self.checklist_focus = Some(checklist.id.clone());
                    }
                }
                ui.add_space(6.0);
                let done = checklist.items.iter().filter(|item| item.done).count();
                ui.label(
                    RichText::new(format!("{done}/{}", checklist.items.len()))
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Trash, "Delete checklist", false)
                        .clicked()
                    {
                        self.checklist_confirm = Some(ChecklistConfirm::DeleteChecklist {
                            checklist_id: checklist.id.clone(),
                            name: checklist.name.clone(),
                            items: checklist.items.len(),
                        });
                    }
                    if widgets::icon_button(
                        ui,
                        tokens,
                        Icon::Layers,
                        "Save checklist as template",
                        false,
                    )
                    .clicked()
                    {
                        if let Err(err) = engine.execute(Command::SaveChecklistTemplate {
                            key: key.clone(),
                            checklist_id: checklist.id.clone(),
                            name: Some(checklist.name.clone()),
                        }) {
                            toast.error(format!("Could not save checklist template: {err}"));
                        }
                    }
                    let down = ui
                        .add_enabled_ui(checklist_index + 1 < checklists.len(), |ui| {
                            widgets::icon_button_sized(
                                ui,
                                tokens,
                                Icon::ChevronDown,
                                "Move checklist down",
                                false,
                                22.0,
                            )
                        })
                        .inner;
                    if down.clicked() {
                        action = Some(Action::ReorderChecklist {
                            checklist_id: checklist.id.clone(),
                            offset: 1,
                        });
                    }
                    let up = ui
                        .add_enabled_ui(checklist_index > 0, |ui| {
                            widgets::icon_button_sized(
                                ui,
                                tokens,
                                Icon::ChevronUp,
                                "Move checklist up",
                                false,
                                22.0,
                            )
                        })
                        .inner;
                    if up.clicked() {
                        action = Some(Action::ReorderChecklist {
                            checklist_id: checklist.id.clone(),
                            offset: -1,
                        });
                    }
                });
            });

            let delete_confirm = match &self.checklist_confirm {
                Some(ChecklistConfirm::DeleteChecklist {
                    checklist_id,
                    name,
                    items,
                }) if checklist_id == &checklist.id => Some((name.clone(), *items)),
                _ => None,
            };
            if let Some((name, items)) = delete_confirm {
                ui.horizontal(|ui| {
                    ui.add_space(28.0);
                    ui.label(
                        RichText::new(if items == 1 {
                            format!("Delete \"{name}\" and its 1 item?")
                        } else {
                            format!("Delete \"{name}\" and its {items} items?")
                        })
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                    );
                    if widgets::button(ui, tokens, "Delete checklist", ButtonStyle::Danger, false)
                        .clicked()
                    {
                        action = Some(Action::DeleteChecklist {
                            checklist_id: checklist.id.clone(),
                        });
                    }
                    if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        self.checklist_confirm = None;
                    }
                });
                ui.add_space(SPACE_1);
            }

            if collapsed {
                ui.add_space(SPACE_1);
                continue;
            }

            for item in &checklist.items {
                let editing_item = self
                    .checklist_item_edit
                    .as_ref()
                    .is_some_and(|(cid, iid)| cid == &checklist.id && iid == &item.id);
                ui.horizontal(|ui| {
                    ui.add_space(22.0);
                    let mut done = item.done;
                    let response = ui.checkbox(&mut done, "");
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, true, done, &item.text)
                    });
                    if response.changed() {
                        action = Some(Action::ToggleItem {
                            checklist_id: checklist.id.clone(),
                            item_id: item.id.clone(),
                            done,
                        });
                    }
                    if editing_item {
                        let field = egui::Frame::NONE
                            .fill(tokens.panel_alt)
                            .corner_radius(CornerRadius::same(RADIUS_SM))
                            .inner_margin(Margin::symmetric(4, 1))
                            .show(ui, |ui| {
                                ui.add(
                                    TextEdit::singleline(&mut self.checklist_item_draft)
                                        .font(fonts::regular(12.5))
                                        .text_color(tokens.text)
                                        .frame(Frame::NONE)
                                        .margin(Margin::ZERO)
                                        .desired_width(146.0)
                                        .id_salt(("checklist-item-name", &item.id)),
                                )
                                .accessible_name(format!("Rename checklist item {}", item.text))
                            })
                            .inner;
                        if self.checklist_focus.as_deref() == Some(item.id.as_str()) {
                            field.request_focus();
                            self.checklist_focus = None;
                        }
                        let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                        let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                        if escape {
                            self.checklist_item_edit = None;
                            self.checklist_item_draft.clear();
                        } else if enter || field.lost_focus() {
                            action = Some(Action::RenameItem {
                                checklist_id: checklist.id.clone(),
                                item_id: item.id.clone(),
                                text: self.checklist_item_draft.clone(),
                            });
                        }
                    } else {
                        let text = RichText::new(&item.text).font(fonts::regular(12.5)).color(
                            if item.done {
                                tokens.text_muted
                            } else {
                                tokens.text
                            },
                        );
                        let response = ui
                            .add(egui::Label::new(text).sense(Sense::click()))
                            .on_hover_text("Click to rename");
                        if response.clicked() {
                            self.checklist_item_edit =
                                Some((checklist.id.clone(), item.id.clone()));
                            self.checklist_item_draft = item.text.clone();
                            self.checklist_focus = Some(item.id.clone());
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(
                            ui,
                            tokens,
                            Icon::Close,
                            &format!("Delete checklist item {}", item.text),
                            false,
                            20.0,
                        )
                        .clicked()
                        {
                            action = Some(Action::DeleteItem {
                                checklist_id: checklist.id.clone(),
                                item_id: item.id.clone(),
                            });
                        }
                        let more = widgets::icon_button_sized(
                            ui,
                            tokens,
                            Icon::Ellipsis,
                            &format!("More actions for {}", item.text),
                            false,
                            20.0,
                        );
                        egui::Popup::menu(&more)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                if widgets::menu_item(
                                    ui,
                                    tokens,
                                    Icon::ArrowRight,
                                    "Convert to subtask",
                                    tokens.text,
                                )
                                .clicked()
                                {
                                    self.checklist_confirm =
                                        Some(ChecklistConfirm::ItemToSubtask {
                                            checklist_id: checklist.id.clone(),
                                            item_id: item.id.clone(),
                                            text: item.text.clone(),
                                        });
                                    ui.close();
                                }
                                if checklist.items.len() > 1 {
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::ChevronUp,
                                        "Move item up",
                                        tokens.text_muted,
                                    )
                                    .clicked()
                                    {
                                        action = Some(Action::ReorderItem {
                                            checklist_id: checklist.id.clone(),
                                            item_id: item.id.clone(),
                                            offset: -1,
                                        });
                                        ui.close();
                                    }
                                    if widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::ChevronDown,
                                        "Move item down",
                                        tokens.text_muted,
                                    )
                                    .clicked()
                                    {
                                        action = Some(Action::ReorderItem {
                                            checklist_id: checklist.id.clone(),
                                            item_id: item.id.clone(),
                                            offset: 1,
                                        });
                                        ui.close();
                                    }
                                }
                                widgets::menu_separator(ui, tokens);
                                if widgets::menu_item(
                                    ui,
                                    tokens,
                                    Icon::Trash,
                                    "Delete item",
                                    tokens.danger,
                                )
                                .clicked()
                                {
                                    action = Some(Action::DeleteItem {
                                        checklist_id: checklist.id.clone(),
                                        item_id: item.id.clone(),
                                    });
                                    ui.close();
                                }
                            });

                        let due = checklist_due_button(
                            ui,
                            tokens,
                            item.due_date,
                            &format!("Due date for {}", item.text),
                        );
                        if due.clicked() {
                            self.checklist_due_draft = item
                                .due_date
                                .map(|date| date.format("%Y-%m-%d").to_string())
                                .unwrap_or_default();
                        }
                        let mut apply_due = false;
                        let mut clear_due = false;
                        egui::Popup::menu(&due)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                ui.set_min_width(190.0);
                                ui.label(
                                    RichText::new("Due date")
                                        .font(fonts::medium(12.0))
                                        .color(tokens.text_muted),
                                );
                                ui.add_space(4.0);
                                let field = ui
                                    .add(
                                        TextEdit::singleline(&mut self.checklist_due_draft)
                                            .font(fonts::regular(12.5))
                                            .hint_text("YYYY-MM-DD")
                                            .desired_width(170.0)
                                            .id_salt(("checklist-due", &item.id)),
                                    )
                                    .accessible_name(format!(
                                        "Checklist item due date {}",
                                        item.text
                                    ));
                                field.request_focus();
                                if field.lost_focus()
                                    || ui.input(|input| input.key_pressed(egui::Key::Enter))
                                {
                                    apply_due = true;
                                    ui.close();
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("Apply").clicked() {
                                        apply_due = true;
                                        ui.close();
                                    }
                                    if item.due_date.is_some() && ui.button("Clear").clicked() {
                                        clear_due = true;
                                        ui.close();
                                    }
                                });
                            });
                        if clear_due {
                            action = Some(Action::SetDue {
                                checklist_id: checklist.id.clone(),
                                item_id: item.id.clone(),
                                due: None,
                            });
                        } else if apply_due {
                            action = Some(Action::SetDue {
                                checklist_id: checklist.id.clone(),
                                item_id: item.id.clone(),
                                due: Some(self.checklist_due_draft.trim().to_owned()),
                            });
                        }

                        let assignee = checklist_assignee_button(
                            ui,
                            tokens,
                            item.assignee.as_deref(),
                            &format!("Assignee for {}", item.text),
                        );
                        egui::Popup::menu(&assignee)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                widgets::menu_ui(ui, tokens);
                                if item.assignee.is_some()
                                    && widgets::menu_item(
                                        ui,
                                        tokens,
                                        Icon::Close,
                                        "Clear assignee",
                                        tokens.text_muted,
                                    )
                                    .clicked()
                                {
                                    action = Some(Action::SetAssignee {
                                        checklist_id: checklist.id.clone(),
                                        item_id: item.id.clone(),
                                        assignee: None,
                                    });
                                    ui.close();
                                }
                                if let Some(me) = engine
                                    .active_current_person()
                                    .map(|person| person.name.clone())
                                {
                                    let assigned = item
                                        .assignee
                                        .as_deref()
                                        .is_some_and(|name| name.eq_ignore_ascii_case(&me));
                                    if !assigned
                                        && widgets::menu_item(
                                            ui,
                                            tokens,
                                            Icon::UserCheck,
                                            "Assign to me",
                                            tokens.text,
                                        )
                                        .clicked()
                                    {
                                        action = Some(Action::SetAssignee {
                                            checklist_id: checklist.id.clone(),
                                            item_id: item.id.clone(),
                                            assignee: Some(me.clone()),
                                        });
                                        ui.close();
                                    }
                                }
                                for person in engine.assignees() {
                                    if item
                                        .assignee
                                        .as_deref()
                                        .is_some_and(|name| name.eq_ignore_ascii_case(&person))
                                    {
                                        continue;
                                    }
                                    let color = engine
                                        .person(&person)
                                        .and_then(|profile| {
                                            crate::theme::parse_color(&profile.color)
                                        })
                                        .unwrap_or_else(|| assignee_color(&person));
                                    let label = if engine
                                        .person(&person)
                                        .is_some_and(|profile| profile.is_agent())
                                    {
                                        format!("{person} · AI")
                                    } else {
                                        person.clone()
                                    };
                                    if widgets::menu_item(ui, tokens, Icon::Users, &label, color)
                                        .clicked()
                                    {
                                        action = Some(Action::SetAssignee {
                                            checklist_id: checklist.id.clone(),
                                            item_id: item.id.clone(),
                                            assignee: Some(person.clone()),
                                        });
                                        ui.close();
                                    }
                                }
                            });
                    });
                });

                let convert_confirm = match &self.checklist_confirm {
                    Some(ChecklistConfirm::ItemToSubtask {
                        checklist_id,
                        item_id,
                        text,
                    }) if checklist_id == &checklist.id && item_id == &item.id => {
                        Some(text.clone())
                    }
                    _ => None,
                };
                if let Some(text) = convert_confirm {
                    ui.horizontal(|ui| {
                        ui.add_space(40.0);
                        ui.label(
                            RichText::new(format!("Convert \"{text}\" to a subtask?"))
                                .font(fonts::regular(11.5))
                                .color(tokens.text_muted),
                        );
                        if widgets::button(
                            ui,
                            tokens,
                            "Create subtask",
                            ButtonStyle::Secondary,
                            false,
                        )
                        .clicked()
                        {
                            action = Some(Action::ConvertItem {
                                checklist_id: checklist.id.clone(),
                                item_id: item.id.clone(),
                            });
                        }
                        if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                            .clicked()
                        {
                            self.checklist_confirm = None;
                        }
                    });
                    ui.add_space(SPACE_1);
                }
            }

            ui.horizontal(|ui| {
                ui.add_space(22.0);
                let input = self
                    .checklist_inputs
                    .entry(checklist.id.clone())
                    .or_default();
                let response = ui
                    .add(
                        TextEdit::singleline(input)
                            .font(fonts::regular(12.0))
                            .text_color(tokens.text)
                            .hint_text("+ Add item")
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .desired_width(180.0)
                            .id_salt(("checklist-item", &checklist.id)),
                    )
                    .accessible_name(format!("Add item to {}", checklist.name));
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    let text = input.trim().to_owned();
                    if !text.is_empty() {
                        action = Some(Action::AddItem {
                            checklist_id: checklist.id.clone(),
                            text,
                        });
                    }
                }
            });
            ui.add_space(SPACE_1);
        }

        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if widgets::button(ui, tokens, "Add checklist", ButtonStyle::Ghost, false).clicked() {
                action = Some(Action::AddChecklist);
            }
        });
        ui.add_space(SPACE_2);

        let Some(action) = action else {
            return;
        };
        let result = match &action {
            Action::AddChecklist => engine.execute(Command::AddChecklist {
                key: key.clone(),
                name: "Checklist".to_owned(),
            }),
            Action::RenameChecklist { checklist_id, name } => {
                engine.execute(Command::RenameChecklist {
                    key: key.clone(),
                    checklist_id: checklist_id.clone(),
                    name: name.clone(),
                })
            }
            Action::DeleteChecklist { checklist_id } => engine.execute(Command::DeleteChecklist {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
            }),
            Action::ReorderChecklist {
                checklist_id,
                offset,
            } => engine.execute(Command::ReorderChecklist {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                offset: *offset,
            }),
            Action::AddItem { checklist_id, text } => engine.execute(Command::AddChecklistItem {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                text: text.clone(),
            }),
            Action::RenameItem {
                checklist_id,
                item_id,
                text,
            } => engine.execute(Command::RenameChecklistItem {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id: item_id.clone(),
                text: text.clone(),
            }),
            Action::ToggleItem {
                checklist_id,
                item_id,
                done,
            } => engine.execute(Command::SetChecklistItemDone {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id: item_id.clone(),
                done: *done,
            }),
            Action::SetAssignee {
                checklist_id,
                item_id,
                assignee,
            } => engine.execute(Command::SetChecklistItemAssignee {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id: item_id.clone(),
                assignee: assignee.clone(),
            }),
            Action::SetDue {
                checklist_id,
                item_id,
                due,
            } => engine.execute(Command::SetChecklistItemDue {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id: item_id.clone(),
                due: due.clone(),
            }),
            Action::DeleteItem {
                checklist_id,
                item_id,
            } => engine.execute(Command::DeleteChecklistItem {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id: item_id.clone(),
            }),
            Action::ReorderItem {
                checklist_id,
                item_id,
                offset,
            } => engine.execute(Command::ReorderChecklistItem {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id: item_id.clone(),
                offset: *offset,
            }),
            Action::ConvertItem {
                checklist_id,
                item_id,
            } => engine.execute(Command::ConvertChecklistItemToSubtask {
                key: key.clone(),
                checklist_id: checklist_id.clone(),
                item_id: item_id.clone(),
            }),
        };

        match result {
            Ok(outcome) => {
                self.sync_checklists(engine);
                match action {
                    Action::AddChecklist => {
                        if let Some(checklist) = self.checklists.last() {
                            self.checklist_name_edit = Some(checklist.id.clone());
                            self.checklist_name_draft = checklist.name.clone();
                            self.checklist_focus = Some(checklist.id.clone());
                        }
                    }
                    Action::RenameChecklist { checklist_id, .. } => {
                        if self.checklist_name_edit.as_deref() == Some(checklist_id.as_str()) {
                            self.checklist_name_edit = None;
                            self.checklist_name_draft.clear();
                        }
                    }
                    Action::DeleteChecklist { checklist_id } => {
                        self.checklist_confirm = None;
                        self.collapsed_checklists.remove(&checklist_id);
                        if self.checklist_name_edit.as_deref() == Some(checklist_id.as_str()) {
                            self.checklist_name_edit = None;
                        }
                        toast.success("Checklist deleted");
                    }
                    Action::ReorderChecklist { .. } => {}
                    Action::AddItem { checklist_id, .. } => {
                        self.checklist_inputs.insert(checklist_id, String::new());
                    }
                    Action::RenameItem {
                        checklist_id,
                        item_id,
                        ..
                    } => {
                        if self
                            .checklist_item_edit
                            .as_ref()
                            .is_some_and(|(cid, iid)| cid == &checklist_id && iid == &item_id)
                        {
                            self.checklist_item_edit = None;
                            self.checklist_item_draft.clear();
                        }
                    }
                    Action::ToggleItem { .. } => {}
                    Action::SetAssignee { .. } => {}
                    Action::SetDue { .. } => {}
                    Action::DeleteItem { .. } => {
                        toast.success("Checklist item deleted");
                    }
                    Action::ReorderItem { .. } => {}
                    Action::ConvertItem { .. } => {
                        self.checklist_confirm = None;
                        self.checklist_item_edit = None;
                        self.checklist_item_draft.clear();
                        if let Some(child) = outcome.created {
                            toast.success(format!("Created subtask {child}"));
                        } else {
                            toast.success("Converted the item to a subtask");
                        }
                    }
                }
            }
            Err(err) => toast.error(format!("Could not update checklist: {err}")),
        }
    }

    fn show_cover(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(key) = self.task_key.clone() else {
            return;
        };
        let Some(task) = engine.task(&key).cloned() else {
            return;
        };
        if self.cover_picker {
            self.show_cover_picker(ui.ctx(), tokens, engine, toast);
        }
        let Some(cover) = task.cover.clone() else {
            ui.add_space(SPACE_1);
            if widgets::button(ui, tokens, "Add cover", ButtonStyle::Ghost, false).clicked() {
                self.cover_picker = true;
            }
            return;
        };
        let name = task
            .attachments
            .iter()
            .find(|attachment| attachment.path == cover)
            .map(|attachment| attachment.name.as_str())
            .unwrap_or("Cover");
        let width = ui.available_width();
        let position = task.cover_position.unwrap_or(50.0).clamp(0.0, 100.0);
        if is_image_name(name) {
            if let Some(texture) = load_texture(&mut self.textures, ui.ctx(), engine, &cover, name)
            {
                let size = texture.size_vec2();
                let view_ratio = width / 150.0;
                let image_ratio = (size.x / size.y).max(0.01);
                let uv = if image_ratio >= view_ratio {
                    let fraction = (view_ratio / image_ratio).clamp(0.05, 1.0);
                    let top = (position / 100.0) * (1.0 - fraction);
                    Rect::from_min_max(egui::pos2(0.0, top), egui::pos2(1.0, top + fraction))
                } else {
                    let fraction = (image_ratio / view_ratio).clamp(0.05, 1.0);
                    let left = (1.0 - fraction) / 2.0;
                    Rect::from_min_max(egui::pos2(left, 0.0), egui::pos2(left + fraction, 1.0))
                };
                let response = ui.add(
                    egui::Image::new((texture.id(), egui::vec2(width, 150.0)))
                        .uv(uv)
                        .sense(Sense::drag()),
                );
                if response.dragged() {
                    let next = (position + response.drag_delta().y / 1.5).clamp(0.0, 100.0);
                    let _ = engine.execute(Command::UpdateTask {
                        key: key.clone(),
                        patch: TaskPatch {
                            cover_position: Some(Some(next)),
                            ..Default::default()
                        },
                    });
                }
                response.on_hover_text("Drag to reposition");
                ui.horizontal(|ui| {
                    if widgets::button(ui, tokens, "Change cover", ButtonStyle::Ghost, false)
                        .clicked()
                    {
                        self.cover_picker = true;
                    }
                    if widgets::button(ui, tokens, "Remove", ButtonStyle::Ghost, false).clicked() {
                        match engine.execute(Command::SetCover {
                            key: key.clone(),
                            cover: None,
                        }) {
                            Ok(_) => {
                                let _ = engine.execute(Command::UpdateTask {
                                    key: key.clone(),
                                    patch: TaskPatch {
                                        cover_position: Some(None),
                                        ..Default::default()
                                    },
                                });
                            }
                            Err(err) => toast.error(format!("Could not remove cover: {err}")),
                        }
                    }
                });
                ui.add_space(SPACE_4);
                return;
            }
        }
        Frame::NONE
            .fill(tokens.panel_alt)
            .corner_radius(CornerRadius::same(RADIUS_SM))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::paint_icon(
                        ui.painter(),
                        Rect::from_min_size(ui.cursor().min, vec2(14.0, 14.0)),
                        Icon::Paperclip,
                        tokens.text_muted,
                        tokens.panel_alt,
                    );
                    ui.add_space(20.0);
                    ui.label(
                        RichText::new(name)
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                    );
                    if ui.small_button("Remove").clicked() {
                        let _ = engine.execute(Command::SetCover {
                            key: key.clone(),
                            cover: None,
                        });
                    }
                });
            });
        ui.add_space(SPACE_4);
    }

    fn show_cover_picker(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(key) = self.task_key.clone() else {
            return;
        };
        let Some(task) = engine.task(&key).cloned() else {
            return;
        };
        let images: Vec<(String, String)> = task
            .attachments
            .iter()
            .filter(|attachment| is_image_name(&attachment.name))
            .map(|attachment| (attachment.path.clone(), attachment.name.clone()))
            .collect();
        let mut chosen: Option<String> = None;
        let mut remove = false;
        let mut close = false;
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            close = true;
        }
        let frame = Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(RADIUS_LG))
            .inner_margin(Margin::same(18));
        let response = egui::Modal::new(egui::Id::unique("task-cover-picker"))
            .backdrop_color(tokens.overlay)
            .frame(frame)
            .area(
                egui::Modal::default_area(egui::Id::unique("task-cover-picker"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            )
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(
                    RichText::new("Task cover")
                        .font(fonts::semibold(16.0))
                        .color(tokens.text),
                );
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new("Choose an image attached to this task.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                );
                ui.add_space(SPACE_3);
                if images.is_empty() {
                    ui.label(
                        RichText::new("No images attached yet.")
                            .font(fonts::regular(11.5))
                            .color(tokens.text_faint),
                    );
                }
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        for (path, name) in &images {
                            ui.horizontal(|ui| {
                                if let Some(texture) =
                                    load_texture(&mut self.textures, ctx, engine, path, name)
                                {
                                    ui.add(
                                        egui::Image::new((texture.id(), egui::vec2(96.0, 54.0)))
                                            .corner_radius(CornerRadius::same(6)),
                                    );
                                }
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(name)
                                            .font(fonts::regular(12.0))
                                            .color(tokens.text),
                                    );
                                    if widgets::button(
                                        ui,
                                        tokens,
                                        "Use as cover",
                                        ButtonStyle::Ghost,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        chosen = Some(path.clone());
                                    }
                                });
                            });
                            ui.add_space(SPACE_1);
                        }
                    });
                ui.add_space(SPACE_3);
                ui.horizontal(|ui| {
                    if widgets::button(ui, tokens, "Upload image", ButtonStyle::Secondary, false)
                        .clicked()
                    {
                        self.attach_requested = true;
                    }
                    if task.cover.is_some()
                        && widgets::button(ui, tokens, "Remove cover", ButtonStyle::Ghost, false)
                            .clicked()
                    {
                        remove = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            });
        if response.backdrop_response.clicked() {
            close = true;
        }
        if let Some(path) = chosen {
            match engine.execute(Command::SetCover {
                key: key.clone(),
                cover: Some(path),
            }) {
                Ok(_) => {
                    let _ = engine.execute(Command::UpdateTask {
                        key: key.clone(),
                        patch: TaskPatch {
                            cover_position: Some(Some(50.0)),
                            ..Default::default()
                        },
                    });
                    self.cover_picker = false;
                }
                Err(err) => toast.error(format!("Could not set cover: {err}")),
            }
        } else if remove {
            if let Err(err) = engine.execute(Command::SetCover {
                key: key.clone(),
                cover: None,
            }) {
                toast.error(format!("Could not remove cover: {err}"));
            } else {
                let _ = engine.execute(Command::UpdateTask {
                    key,
                    patch: TaskPatch {
                        cover_position: Some(None),
                        ..Default::default()
                    },
                });
                self.cover_picker = false;
            }
        } else if close {
            self.cover_picker = false;
        }
    }

    fn show_attachments(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(key) = self.task_key.clone() else {
            return;
        };
        let Some(task) = engine.task(&key).cloned() else {
            return;
        };

        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                icon,
                Icon::Paperclip,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.label(
                RichText::new("Files")
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(task.attachments.len().to_string())
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
            if !task.attachments.is_empty() {
                let total: u64 = task
                    .attachments
                    .iter()
                    .map(|attachment| attachment.size)
                    .sum();
                ui.label(
                    RichText::new(format!("· {}", format_size(total)))
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                );
                if ui
                    .small_button("Copy all paths")
                    .on_hover_text("Copy every workspace-relative asset path")
                    .clicked()
                {
                    let paths = task
                        .attachments
                        .iter()
                        .map(|attachment| attachment.path.as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.ctx().copy_text(paths);
                    toast.success("Attachment paths copied");
                }
                if ui
                    .small_button("Export all")
                    .on_hover_text("Copy every attachment to exports/<task>/")
                    .clicked()
                {
                    match engine.execute(Command::ExportAttachments { key: key.clone() }) {
                        Ok(outcome) => {
                            if let Some(notice) = outcome.notice {
                                toast.success(notice);
                            }
                        }
                        Err(err) => toast.error(format!("Could not export attachments: {err}")),
                    }
                }
            }
        });
        ui.add_space(SPACE_1);

        let mut remove: Option<String> = None;
        let mut cover: Option<Option<String>> = None;
        for attachment in &task.attachments {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                let texture = if is_image_name(&attachment.name) {
                    load_texture(
                        &mut self.textures,
                        ui.ctx(),
                        engine,
                        &attachment.path,
                        &attachment.name,
                    )
                } else {
                    None
                };
                if let Some(texture) = texture {
                    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                    ui.painter().image(
                        texture.id(),
                        rect,
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    widgets::paint_icon(
                        ui.painter(),
                        icon,
                        Icon::Paperclip,
                        tokens.text_muted,
                        Color32::TRANSPARENT,
                    );
                }
                let name = ui.add(
                    egui::Label::new(
                        RichText::new(&attachment.name)
                            .font(fonts::regular(12.0))
                            .color(tokens.text),
                    )
                    .sense(Sense::click()),
                );
                if name.clicked() {
                    self.attachment_preview = Some(attachment.path.clone());
                    self.attachment_zoom = None;
                    self.attachment_rotation = 0.0;
                    self.attachment_flip_h = false;
                    self.attachment_flip_v = false;
                    self.attachment_compare_original = false;
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format_size(attachment.size))
                        .font(fonts::regular(10.0))
                        .color(tokens.text_faint),
                );
                if ui
                    .small_button("Copy path")
                    .on_hover_text("Copy the workspace-relative asset path")
                    .clicked()
                {
                    ui.ctx().copy_text(attachment.path.clone());
                    toast.success("Attachment path copied");
                }
                let is_cover = task.cover.as_deref() == Some(attachment.path.as_str());
                if ui
                    .small_button(if is_cover { "Covered" } else { "Cover" })
                    .on_hover_text("Use as cover")
                    .clicked()
                {
                    cover = Some(if is_cover {
                        None
                    } else {
                        Some(attachment.path.clone())
                    });
                }
                if ui
                    .small_button("x")
                    .on_hover_text("Remove attachment")
                    .clicked()
                {
                    remove = Some(attachment.id.clone());
                }
            });
        }

        if task.attachments.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("No attachments")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
            });
        }
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            if widgets::button(ui, tokens, "Attach file", ButtonStyle::Ghost, false).clicked() {
                self.attach_requested = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if widgets::button(ui, tokens, "Paste image", ButtonStyle::Ghost, false).clicked() {
                match clipboard_image_png() {
                    Ok((name, bytes)) => {
                        match engine.execute(Command::AttachBytes {
                            key: key.clone(),
                            name,
                            bytes,
                        }) {
                            Ok(_) => toast.success("Pasted image attached"),
                            Err(err) => {
                                toast.error(format!("Could not attach pasted image: {err}"))
                            }
                        }
                    }
                    Err(err) => toast.info(err),
                }
            }
        });
        ui.add_space(SPACE_2);

        if let Some(attachment) = remove {
            if let Err(err) = engine.execute(Command::RemoveAttachment {
                key: key.clone(),
                attachment,
            }) {
                toast.error(format!("Could not remove attachment: {err}"));
            }
        }
        if let Some(cover) = cover {
            if let Err(err) = engine.execute(Command::SetCover {
                key: key.clone(),
                cover,
            }) {
                toast.error(format!("Could not set cover: {err}"));
            }
        }

        if let Some(path) = self.attachment_preview.clone() {
            let name = task
                .attachments
                .iter()
                .find(|attachment| attachment.path == path)
                .map(|attachment| attachment.name.clone())
                .unwrap_or_else(|| "Attachment".to_owned());
            let mut open = true;
            egui::Window::new("attachment-preview")
                .title_bar(false)
                .resizable(true)
                .default_pos(egui::pos2(240.0, 120.0))
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&name)
                                .font(fonts::semibold(13.0))
                                .color(tokens.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::icon_button(ui, tokens, Icon::Close, "Close preview", false)
                                .clicked()
                            {
                                self.attachment_preview = None;
                                self.attachment_zoom = None;
                                self.attachment_rotation = 0.0;
                                self.attachment_flip_h = false;
                                self.attachment_flip_v = false;
                                self.attachment_compare_original = false;
                            }
                            let zoom = self.attachment_zoom.unwrap_or(1.0);
                            ui.label(
                                RichText::new(format!("{}%", (zoom * 100.0).round() as i32))
                                    .font(fonts::regular(10.0))
                                    .color(tokens.text_faint),
                            );
                            if ui.small_button("+").on_hover_text("Zoom in").clicked() {
                                self.attachment_zoom = Some((zoom * 1.25).min(4.0));
                            }
                            if ui.small_button("−").on_hover_text("Zoom out").clicked() {
                                self.attachment_zoom = Some((zoom / 1.25).max(0.25));
                            }
                            if ui.small_button("Fit").on_hover_text("Reset zoom").clicked() {
                                self.attachment_zoom = None;
                            }
                            if ui
                                .small_button("Rotate 90°")
                                .on_hover_text("Rotate clockwise")
                                .clicked()
                            {
                                self.attachment_rotation += std::f32::consts::FRAC_PI_2;
                                if self.attachment_rotation >= std::f32::consts::TAU {
                                    self.attachment_rotation -= std::f32::consts::TAU;
                                }
                            }
                        });
                    });
                    ui.separator();
                    let current_stem = attachment_version_stem(&name);
                    let versions: Vec<(String, String)> = task
                        .attachments
                        .iter()
                        .filter(|attachment| {
                            attachment_version_stem(&attachment.name) == current_stem
                        })
                        .map(|attachment| {
                            (
                                attachment.path.clone(),
                                attachment_version_label(&attachment.name),
                            )
                        })
                        .collect();
                    let mut unique_versions: Vec<(String, String)> = Vec::new();
                    for (version_path, version_label) in versions {
                        if let Some(existing) = unique_versions
                            .iter_mut()
                            .find(|(_, label)| label == &version_label)
                        {
                            *existing = (version_path, version_label);
                        } else {
                            unique_versions.push((version_path, version_label));
                        }
                    }
                    let versions = unique_versions;
                    if versions.len() > 1 {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("Versions")
                                    .font(fonts::medium(10.5))
                                    .color(tokens.text_faint),
                            );
                            for (version_path, version_name) in &versions {
                                let selected = version_path == &path;
                                if ui.selectable_label(selected, version_name).clicked()
                                    && !selected
                                {
                                    self.attachment_preview = Some(version_path.clone());
                                    self.attachment_zoom = None;
                                    self.attachment_rotation = 0.0;
                                    self.attachment_flip_h = false;
                                    self.attachment_flip_v = false;
                                    self.attachment_compare_original = false;
                                }
                            }
                            if ui
                                .small_button("Restore as copy")
                                .on_hover_text("Attach this version as a new restored copy")
                                .clicked()
                            {
                                if let Ok(bytes) = engine.read_asset(&path) {
                                    let stem = attachment_version_stem(&name);
                                    let extension = name
                                        .rsplit_once('.')
                                        .map(|(_, extension)| extension)
                                        .unwrap_or("png");
                                    match engine.execute(Command::AttachBytes {
                                        key: key.clone(),
                                        name: format!("{stem}-restored.{extension}"),
                                        bytes,
                                    }) {
                                        Ok(_) => toast.success("Restored copy attached"),
                                        Err(err) => {
                                            toast.error(format!("Could not restore: {err}"))
                                        }
                                    }
                                }
                            }
                        });
                        if self.attachment_compare_original {
                            if let Some((original_path, original_name)) = task
                                .attachments
                                .iter()
                                .find(|attachment| {
                                    attachment_version_stem(&attachment.name) == current_stem
                                        && attachment_version_label(&attachment.name) == "Original"
                                })
                                .map(|attachment| {
                                    (attachment.path.clone(), attachment.name.clone())
                                })
                            {
                                if original_path != path {
                                    if let Some(texture) = load_texture(
                                        &mut self.textures,
                                        ui.ctx(),
                                        engine,
                                        &original_path,
                                        &original_name,
                                    ) {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("Original")
                                                    .font(fonts::regular(10.0))
                                                    .color(tokens.text_faint),
                                            );
                                            let size = texture.size_vec2();
                                            let width = 220.0f32;
                                            let height =
                                                (width * size.y / size.x.max(1.0)).min(150.0);
                                            ui.add(egui::Image::new((
                                                texture.id(),
                                                egui::vec2(width, height),
                                            )));
                                        });
                                    }
                                }
                            }
                        }
                    }
                    if is_image_name(&name) {
                        ui.horizontal(|ui| {
                            if ui.small_button("Flip H").clicked() {
                                self.attachment_flip_h = !self.attachment_flip_h;
                            }
                            if ui.small_button("Flip V").clicked() {
                                self.attachment_flip_v = !self.attachment_flip_v;
                            }
                            if ui
                                .selectable_label(
                                    self.attachment_compare_original,
                                    "Compare original",
                                )
                                .clicked()
                            {
                                self.attachment_compare_original =
                                    !self.attachment_compare_original;
                            }
                            if ui
                                .small_button("Crop square")
                                .on_hover_text("Create a square center crop attachment")
                                .clicked()
                            {
                                match engine.read_asset(&path) {
                                    Ok(bytes) => {
                                        match image::load_from_memory(&bytes) {
                                            Ok(image) => {
                                                let side = image.width().min(image.height());
                                                let left = (image.width() - side) / 2;
                                                let top = (image.height() - side) / 2;
                                                let cropped = image.crop_imm(left, top, side, side);
                                                let mut out = std::io::Cursor::new(Vec::new());
                                                match cropped
                                                    .write_to(&mut out, image::ImageFormat::Png)
                                                {
                                                    Ok(()) => {
                                                        let stem = name
                                                            .rsplit_once('.')
                                                            .map(|(stem, _)| stem)
                                                            .unwrap_or(&name);
                                                        let new_name =
                                                            format!("{stem}-cropped.png");
                                                        match engine.execute(Command::AttachBytes {
                                                            key: key.clone(),
                                                            name: new_name,
                                                            bytes: out.into_inner(),
                                                        }) {
                                                            Ok(_) => toast
                                                                .success("Cropped copy attached"),
                                                            Err(err) => toast.error(format!(
                                                                "Could not attach crop: {err}"
                                                            )),
                                                        }
                                                    }
                                                    Err(err) => toast
                                                        .error(format!("Could not crop: {err}")),
                                                }
                                            }
                                            Err(err) => toast
                                                .error(format!("Could not decode image: {err}")),
                                        }
                                    }
                                    Err(err) => {
                                        toast.error(format!("Could not read attachment: {err}"))
                                    }
                                }
                            }
                            if ui
                                .small_button("Resize 50%")
                                .on_hover_text("Create a half-size attachment")
                                .clicked()
                            {
                                if let Ok(bytes) = engine.read_asset(&path) {
                                    if let Ok(image) = image::load_from_memory(&bytes) {
                                        let width = (image.width() / 2).max(1);
                                        let height = (image.height() / 2).max(1);
                                        let resized = image.resize(
                                            width,
                                            height,
                                            image::imageops::FilterType::Lanczos3,
                                        );
                                        let mut out = std::io::Cursor::new(Vec::new());
                                        match resized.write_to(&mut out, image::ImageFormat::Png) {
                                            Ok(()) => {
                                                let stem = name
                                                    .rsplit_once('.')
                                                    .map(|(stem, _)| stem)
                                                    .unwrap_or(&name);
                                                match engine.execute(Command::AttachBytes {
                                                    key: key.clone(),
                                                    name: format!("{stem}-half.png"),
                                                    bytes: out.into_inner(),
                                                }) {
                                                    Ok(_) => toast.success("Resized copy attached"),
                                                    Err(err) => toast.error(format!(
                                                        "Could not attach resize: {err}"
                                                    )),
                                                }
                                            }
                                            Err(err) => {
                                                toast.error(format!("Could not resize: {err}"))
                                            }
                                        }
                                    }
                                }
                            }
                            if ui
                                .small_button("Compress JPEG")
                                .on_hover_text("Create a JPEG-compressed attachment")
                                .clicked()
                            {
                                if let Ok(bytes) = engine.read_asset(&path) {
                                    if let Ok(image) = image::load_from_memory(&bytes) {
                                        let mut out = std::io::Cursor::new(Vec::new());
                                        match image.write_to(&mut out, image::ImageFormat::Jpeg) {
                                            Ok(()) => {
                                                let stem = name
                                                    .rsplit_once('.')
                                                    .map(|(stem, _)| stem)
                                                    .unwrap_or(&name);
                                                match engine.execute(Command::AttachBytes {
                                                    key: key.clone(),
                                                    name: format!("{stem}-compressed.jpg"),
                                                    bytes: out.into_inner(),
                                                }) {
                                                    Ok(_) => {
                                                        toast.success("Compressed copy attached")
                                                    }
                                                    Err(err) => toast.error(format!(
                                                        "Could not attach compressed copy: {err}"
                                                    )),
                                                }
                                            }
                                            Err(err) => {
                                                toast.error(format!("Could not compress: {err}"))
                                            }
                                        }
                                    }
                                }
                            }
                        });
                    }
                    if is_image_name(&name) {
                        if let Some(texture) =
                            load_texture(&mut self.textures, ui.ctx(), engine, &path, &name)
                        {
                            let max = egui::vec2(720.0, 520.0);
                            let aspect = texture.size_vec2().x / texture.size_vec2().y.max(1.0);
                            let base =
                                egui::vec2(max.x.min(max.y * aspect), max.y.min(max.x / aspect));
                            let zoom = self.attachment_zoom.unwrap_or(1.0);
                            let mut uv =
                                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                            if self.attachment_flip_h {
                                std::mem::swap(&mut uv.min.x, &mut uv.max.x);
                            }
                            if self.attachment_flip_v {
                                std::mem::swap(&mut uv.min.y, &mut uv.max.y);
                            }
                            let response = ui.add(
                                egui::Image::new((texture.id(), base * zoom))
                                    .uv(uv)
                                    .rotate(self.attachment_rotation, egui::vec2(0.5, 0.5)),
                            );
                            if response.hovered() {
                                let scroll = ui.input(|input| input.smooth_scroll_delta.y);
                                if scroll.abs() > 0.0 {
                                    self.attachment_zoom =
                                        Some((zoom + scroll * 0.002).clamp(0.25, 4.0));
                                }
                            }
                        }
                    } else if is_text_name(&name) {
                        if let Ok(bytes) = engine.read_asset(&path) {
                            let text =
                                String::from_utf8_lossy(&bytes[..bytes.len().min(64 * 1024)]);
                            egui::ScrollArea::vertical()
                                .max_height(480.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(text.as_ref())
                                                .font(fonts::mono(11.0))
                                                .color(tokens.text_muted),
                                        )
                                        .wrap(),
                                    );
                                });
                        }
                    } else {
                        ui.label(
                            RichText::new("Preview is not available for this file type.")
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                        );
                        ui.add_space(SPACE_2);
                        if widgets::button(
                            ui,
                            tokens,
                            "Open externally",
                            ButtonStyle::Secondary,
                            false,
                        )
                        .clicked()
                        {
                            self.open_attachment_request = Some(path.clone());
                        }
                    }
                });
        }
    }

    fn show_time_tracking(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
        week_start: WeekStart,
    ) {
        let Some(key) = self.task_key.clone() else {
            return;
        };
        let Some(task) = engine.task(&key).cloned() else {
            return;
        };
        let now = Utc::now();
        let running = task.running_time_entry().cloned();
        let own_total = task.tracked_seconds_at(now);
        let total = engine.tracked_seconds_with_subtasks(&key);
        let estimate = task.time_estimate;

        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                icon,
                Icon::Clock,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.label(
                RichText::new("Track time")
                    .font(fonts::semibold(13.0))
                    .color(tokens.text),
            );
            if total > 0 {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format_duration(total))
                        .font(fonts::semibold(12.0))
                        .color(tokens.accent),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (label, icon) = if running.is_some() {
                    ("Stop", Icon::Pause)
                } else {
                    ("Start", Icon::Play)
                };
                if widgets::button_icon(
                    ui,
                    tokens,
                    icon,
                    label,
                    if running.is_some() {
                        ButtonStyle::Secondary
                    } else {
                        ButtonStyle::Primary
                    },
                    false,
                )
                .clicked()
                {
                    let command = if running.is_some() {
                        Command::StopTimer { key: key.clone() }
                    } else {
                        Command::StartTimer { key: key.clone() }
                    };
                    match engine.execute(command) {
                        Ok(outcome) => {
                            if let Some(notice) = outcome.notice {
                                toast.success(notice);
                            }
                            if let Some(task) = engine.task(&key) {
                                self.base = Some(task.clone());
                            }
                        }
                        Err(err) => toast.error(format!("Could not update the timer: {err}")),
                    }
                }
            });
        });
        ui.add_space(SPACE_1);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(
                RichText::new(format_duration(total))
                    .font(fonts::semibold(11.5))
                    .color(tokens.text),
            );
            if total > own_total {
                ui.label(
                    RichText::new("incl. subtasks")
                        .font(fonts::regular(10.0))
                        .color(tokens.text_faint),
                );
            }
            if let Some(estimate) = estimate {
                ui.label(
                    RichText::new(format!("/ {}", format_duration(estimate)))
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
                ui.add_space(6.0);
                let remaining = estimate as i64 - total as i64;
                let (label, color) = if remaining >= 0 {
                    (
                        format!("{} left", format_duration(remaining as u64)),
                        tokens.text_faint,
                    )
                } else {
                    (
                        format!("{} over", format_duration((-remaining) as u64)),
                        tokens.danger,
                    )
                };
                ui.label(RichText::new(label).font(fonts::regular(10.5)).color(color));
            }
        });
        if let Some(estimate) = estimate {
            let width = (ui.available_width() - 28.0).max(20.0);
            let (bar, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
            let bar = Rect::from_min_size(pos2(bar.left() + 14.0, bar.top()), vec2(width, 4.0));
            ui.painter()
                .rect_filled(bar, CornerRadius::same(2), tokens.panel_alt);
            let ratio = (total as f32 / estimate as f32).clamp(0.0, 1.0);
            if ratio > 0.0 {
                let filled = Rect::from_min_size(bar.min, vec2(bar.width() * ratio, bar.height()));
                ui.painter().rect_filled(
                    filled,
                    CornerRadius::same(2),
                    if total > estimate {
                        tokens.danger
                    } else {
                        tokens.accent
                    },
                );
            }
            ui.add_space(SPACE_2);
        }

        if let Some(entry) = &running {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, tokens.accent);
                ui.label(
                    RichText::new("Running")
                        .font(fonts::semibold(11.0))
                        .color(tokens.accent),
                );
                ui.label(
                    RichText::new(format!(
                        "since {} · {}",
                        self.formats.clock(entry.start),
                        self.formats.time_zone.label()
                    ))
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
                );
            });
        }

        let today = Local::now().date_naive();
        let sheet = time_sheet(
            &task.time_entries,
            now,
            today,
            week_start.start_of_week(today),
            |utc| utc.with_timezone(&Local).date_naive(),
        );

        let mut edit: Option<String> = None;
        let mut delete: Option<String> = None;
        if !task.time_entries.is_empty() {
            show_timesheet_summary(ui, tokens, &sheet);
            for day in &sheet.days {
                ui.add_space(SPACE_3);
                show_timesheet_day_header(ui, tokens, day, today, self.formats.date_format);
                for entry in &day.entries {
                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.vertical(|ui| {
                            if entry.description.is_empty() {
                                ui.label(
                                    RichText::new("No description")
                                        .font(fonts::regular(11.5))
                                        .color(tokens.text_muted),
                                );
                            } else {
                                ui.label(
                                    RichText::new(&entry.description)
                                        .font(fonts::regular(11.5))
                                        .color(tokens.text),
                                );
                            }
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(
                                    RichText::new(timesheet_time_range(entry, self.formats))
                                        .font(fonts::regular(9.5))
                                        .color(tokens.text_faint),
                                );
                                if entry.billable {
                                    ui.label(
                                        RichText::new(self.formats.currency.symbol())
                                            .font(fonts::semibold(9.5))
                                            .color(tokens.success),
                                    )
                                    .on_hover_text("Billable");
                                }
                                for tag in &entry.tags {
                                    ui.label(
                                        RichText::new(format!("#{tag}"))
                                            .font(fonts::regular(9.5))
                                            .color(tokens.accent),
                                    );
                                }
                            });
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::icon_button(
                                ui,
                                tokens,
                                Icon::Trash,
                                "Delete time entry",
                                false,
                            )
                            .clicked()
                            {
                                delete = Some(entry.id.clone());
                            }
                            if !entry.is_running()
                                && widgets::icon_button(
                                    ui,
                                    tokens,
                                    Icon::Pencil,
                                    "Edit time entry",
                                    false,
                                )
                                .clicked()
                            {
                                edit = Some(entry.id.clone());
                            }
                            let seconds = entry.seconds_at(now);
                            ui.label(
                                RichText::new(format_duration(seconds))
                                    .font(if entry.is_running() {
                                        fonts::semibold(11.5)
                                    } else {
                                        fonts::regular(11.5)
                                    })
                                    .color(if entry.is_running() {
                                        tokens.accent
                                    } else {
                                        tokens.text
                                    }),
                            );
                            if entry.is_running() {
                                ui.label(
                                    RichText::new("Running")
                                        .font(fonts::regular(9.5))
                                        .color(tokens.accent),
                                );
                            }
                        });
                    });
                }
            }
        }
        if task.time_entries.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("No time tracked yet")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
            });
        }
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            if widgets::button(ui, tokens, "Add time entry", ButtonStyle::Ghost, false).clicked() {
                self.open_time_dialog(None);
            }
        });

        if let Some(id) = delete {
            match engine.execute(Command::DeleteTimeEntry {
                key: key.clone(),
                entry: id,
            }) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        toast.success(notice);
                    }
                    if let Some(task) = engine.task(&key) {
                        self.base = Some(task.clone());
                    }
                }
                Err(err) => toast.error(format!("Could not delete time: {err}")),
            }
        }
        if let Some(id) = edit {
            let entry = task
                .time_entries
                .iter()
                .find(|entry| entry.id == id)
                .cloned();
            if let Some(entry) = entry {
                self.open_time_dialog(Some(&entry));
            }
        }
        self.show_time_dialog(ui.ctx(), tokens, engine, toast);
    }

    fn open_time_dialog(&mut self, entry: Option<&TimeEntry>) {
        let dialog = match entry {
            Some(entry) => TimeEntryDialog {
                entry: Some(entry.id.clone()),
                start: entry
                    .start
                    .with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string(),
                duration: format_duration(entry.duration),
                description: entry.description.clone(),
                billable: entry.billable,
                tags: entry.tags.join(", "),
                error: None,
            },
            None => TimeEntryDialog {
                entry: None,
                start: Local::now().format("%Y-%m-%d %H:%M").to_string(),
                duration: String::new(),
                description: String::new(),
                billable: false,
                tags: String::new(),
                error: None,
            },
        };
        self.time_dialog = Some(dialog);
    }

    fn show_time_dialog(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(key) = self.task_key.clone() else {
            return;
        };
        let Some(mut dialog) = self.time_dialog.take() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        let mut cancel = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let editing = dialog.entry.clone();
        egui::Window::new("time-entry")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .open(&mut open)
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(320.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if editing.is_some() {
                                    "Edit time entry"
                                } else {
                                    "Add time entry"
                                })
                                .font(fonts::semibold(13.0))
                                .color(tokens.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button(ui, tokens, Icon::Close, "Close", false)
                                    .clicked()
                                {
                                    cancel = true;
                                }
                            });
                        });
                        ui.add_space(SPACE_3);
                        ui.label(
                            RichText::new("Start")
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                        );
                        ui.add(
                            TextEdit::singleline(&mut dialog.start)
                                .font(fonts::regular(12.0))
                                .desired_width(f32::INFINITY)
                                .hint_text("YYYY-MM-DD HH:MM")
                                .id_salt("time-entry-start"),
                        )
                        .accessible_name("Time entry start");
                        ui.add_space(SPACE_2);
                        ui.label(
                            RichText::new("Duration")
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                        );
                        ui.add(
                            TextEdit::singleline(&mut dialog.duration)
                                .font(fonts::regular(12.0))
                                .desired_width(f32::INFINITY)
                                .hint_text("1h 30m")
                                .id_salt("time-entry-duration"),
                        )
                        .accessible_name("Time entry duration");
                        ui.add_space(SPACE_2);
                        ui.label(
                            RichText::new("Description")
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                        );
                        ui.add(
                            TextEdit::singleline(&mut dialog.description)
                                .font(fonts::regular(12.0))
                                .desired_width(f32::INFINITY)
                                .hint_text("What did you work on?")
                                .id_salt("time-entry-description"),
                        )
                        .accessible_name("Time entry description");
                        ui.add_space(SPACE_2);
                        ui.label(
                            RichText::new("Tags")
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                        );
                        ui.add(
                            TextEdit::singleline(&mut dialog.tags)
                                .font(fonts::regular(12.0))
                                .desired_width(f32::INFINITY)
                                .hint_text("client, admin")
                                .id_salt("time-entry-tags"),
                        )
                        .accessible_name("Time entry tags");
                        ui.add_space(SPACE_2);
                        ui.checkbox(&mut dialog.billable, "Billable");
                        if let Some(error) = &dialog.error {
                            ui.label(
                                RichText::new(error)
                                    .font(fonts::regular(10.5))
                                    .color(tokens.danger),
                            );
                        }
                        ui.add_space(SPACE_3);
                        ui.horizontal(|ui| {
                            if widgets::button(ui, tokens, "Save", ButtonStyle::Primary, false)
                                .clicked()
                            {
                                save = true;
                            }
                            if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                                .clicked()
                            {
                                cancel = true;
                            }
                        });
                    });
            });

        if cancel || !open {
            return;
        }
        if save {
            let duration = parse_duration(&dialog.duration);
            let start = NaiveDateTime::parse_from_str(dialog.start.trim(), "%Y-%m-%d %H:%M")
                .ok()
                .and_then(|naive| Local.from_local_datetime(&naive).single())
                .map(|local| local.with_timezone(&Utc));
            let (Some(duration), Some(start)) = (duration, start) else {
                dialog.error = Some("Use YYYY-MM-DD HH:MM and a duration like 1h 30m.".to_owned());
                self.time_dialog = Some(dialog);
                return;
            };
            let tags = dialog
                .tags
                .split(',')
                .map(str::trim)
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect();
            let command = match &dialog.entry {
                Some(entry) => Command::UpdateTimeEntry {
                    key: key.clone(),
                    entry: entry.clone(),
                    start,
                    duration,
                    description: dialog.description.clone(),
                    billable: dialog.billable,
                    tags,
                },
                None => Command::AddTimeEntry {
                    key: key.clone(),
                    start,
                    duration,
                    description: dialog.description.clone(),
                    billable: dialog.billable,
                    tags,
                },
            };
            match engine.execute(command) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.notice {
                        toast.success(notice);
                    }
                    if let Some(task) = engine.task(&key) {
                        self.base = Some(task.clone());
                    }
                }
                Err(err) => {
                    dialog.error = Some(format!("Could not save time: {err}"));
                    self.time_dialog = Some(dialog);
                }
            }
        } else {
            self.time_dialog = Some(dialog);
        }
    }

    fn show_notes(&mut self, ui: &mut Ui, tokens: &Tokens) {
        Frame::NONE
            .inner_margin(Margin {
                left: 8,
                right: 0,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (format, label, tooltip) in [
                        (BodyFormat::Bold, "B", "Bold"),
                        (BodyFormat::Italic, "I", "Italic"),
                        (BodyFormat::Underline, "U", "Underline"),
                        (BodyFormat::Strike, "S", "Strikethrough"),
                        (BodyFormat::Code, "</>", "Inline code"),
                        (BodyFormat::Heading1, "H1", "Heading 1"),
                        (BodyFormat::Heading2, "H2", "Heading 2"),
                        (BodyFormat::Bullet, "•", "Bulleted list"),
                        (BodyFormat::Numbered, "1.", "Numbered list"),
                        (BodyFormat::Quote, "❝", "Quote"),
                    ] {
                        if format_button(ui, tokens, label, tooltip) {
                            self.apply_body_format(format);
                        }
                    }
                });
                ui.add_space(2.0);
                let inner = Frame::NONE.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    TextEdit::multiline(&mut self.body)
                        .font(fonts::regular(13.5))
                        .text_color(tokens.text)
                        .hint_text("Add description…")
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(f32::INFINITY)
                        .desired_rows(5)
                        .id_salt("editor-body")
                        .show(ui)
                });
                let mut editor = inner.inner;
                editor.response.response = editor.response.response.accessible_name("Description");
                if let Some(range) = editor.cursor_range {
                    self.body_selection = Some((
                        range.primary.index.0.min(range.secondary.index.0),
                        range.primary.index.0.max(range.secondary.index.0),
                    ));
                }
                if editor.response.response.changed() {
                    self.mark_edited();
                }
            });
    }

    fn apply_body_format(&mut self, format: BodyFormat) {
        let (start, end) = self
            .body_selection
            .unwrap_or_else(|| (self.body.chars().count(), self.body.chars().count()));
        let _ = match format {
            BodyFormat::Bold => wrap_markdown(&mut self.body, start, end, "**", "**", "bold"),
            BodyFormat::Italic => wrap_markdown(&mut self.body, start, end, "_", "_", "italic"),
            BodyFormat::Underline => {
                wrap_markdown(&mut self.body, start, end, "<u>", "</u>", "underline")
            }
            BodyFormat::Strike => {
                wrap_markdown(&mut self.body, start, end, "~~", "~~", "strikethrough")
            }
            BodyFormat::Code => wrap_markdown(&mut self.body, start, end, "`", "`", "code"),
            BodyFormat::Heading1 => prefix_markdown_lines(&mut self.body, start, end, "# "),
            BodyFormat::Heading2 => prefix_markdown_lines(&mut self.body, start, end, "## "),
            BodyFormat::Bullet => prefix_markdown_lines(&mut self.body, start, end, "- "),
            BodyFormat::Numbered => number_markdown_lines(&mut self.body, start, end),
            BodyFormat::Quote => prefix_markdown_lines(&mut self.body, start, end, "> "),
        };
        self.mark_edited();
    }

    fn show_delete_confirm(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Delete this task?")
                    .font(fonts::medium(12.0))
                    .color(tokens.danger),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, tokens, "Delete", ButtonStyle::Danger, false).clicked() {
                    if let Some(key) = self.task_key.clone() {
                        match engine.execute(Command::DeleteTask { key }) {
                            Ok(_) => {
                                toast.success("Task moved to trash");
                                self.clear();
                            }
                            Err(err) => toast.error(format!("Could not delete task: {err}")),
                        }
                    }
                }
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    self.confirm_delete = false;
                }
            });
        });
    }
}

/// One local calendar day of tracked time.
#[derive(Debug, Default)]
struct TimeSheetDay<'a> {
    date: NaiveDate,
    entries: Vec<&'a TimeEntry>,
    total: u64,
}

/// Tracked time arranged as a timesheet: newest day first, plus the totals the
/// Time tab reports.
#[derive(Debug, Default)]
struct TimeSheet<'a> {
    days: Vec<TimeSheetDay<'a>>,
    total: u64,
    billable: u64,
    this_week: u64,
}

impl TimeSheet<'_> {
    fn non_billable(&self) -> u64 {
        self.total.saturating_sub(self.billable)
    }
}

/// Groups entries by the local calendar day they started on. A segment that
/// crosses midnight belongs to its start day, so every second is counted once.
/// Entries within a day keep the newest-first order of the stored list.
fn time_sheet<'a>(
    entries: &'a [TimeEntry],
    now: DateTime<Utc>,
    today: NaiveDate,
    week_start: NaiveDate,
    local_date: impl Fn(DateTime<Utc>) -> NaiveDate,
) -> TimeSheet<'a> {
    let mut sheet = TimeSheet::default();
    let mut days: BTreeMap<NaiveDate, TimeSheetDay<'a>> = BTreeMap::new();
    for entry in entries.iter().rev() {
        let seconds = entry.seconds_at(now);
        let date = local_date(entry.start);
        sheet.total += seconds;
        if entry.billable {
            sheet.billable += seconds;
        }
        if date >= week_start && date <= today {
            sheet.this_week += seconds;
        }
        let day = days.entry(date).or_insert_with(|| TimeSheetDay {
            date,
            entries: Vec::new(),
            total: 0,
        });
        day.total += seconds;
        day.entries.push(entry);
    }
    sheet.days = days.into_values().rev().collect();
    sheet
}

/// "Today" and "Yesterday" for the two most recent days; otherwise the weekday
/// and date in the chosen format, with the year only when it differs from
/// `today`.
fn timesheet_day_label(date: NaiveDate, today: NaiveDate, date_format: DateFormat) -> String {
    let label = format!(
        "{}, {}",
        date.format("%a"),
        date_format.format_compact(date)
    );
    match (date - today).num_days() {
        0 => format!("Today · {label}"),
        -1 => format!("Yesterday · {label}"),
        _ if date.year() == today.year() => label,
        _ => format!("{}, {}", date.format("%a"), date_format.format(date)),
    }
}

/// The entry's clock range in the preferred zone. An end on another day carries
/// its date so a segment that crosses midnight stays unambiguous.
fn timesheet_time_range(entry: &TimeEntry, formats: Formats) -> String {
    formats.time_range(entry.start, entry.end)
}

fn show_timesheet_summary(ui: &mut Ui, tokens: &Tokens, sheet: &TimeSheet<'_>) {
    ui.add_space(SPACE_3);
    Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin {
            left: 14,
            right: 14,
            top: 10,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.columns(4, |columns| {
                let stats = [
                    ("Total tracked", format_duration(sheet.total), tokens.text),
                    ("Billable", format_duration(sheet.billable), tokens.success),
                    (
                        "Non-billable",
                        format_duration(sheet.non_billable()),
                        tokens.text_muted,
                    ),
                    ("This week", format_duration(sheet.this_week), tokens.accent),
                ];
                for (column, (label, value, color)) in columns.iter_mut().zip(stats) {
                    column.label(
                        RichText::new(label)
                            .font(fonts::regular(9.5))
                            .color(tokens.text_faint),
                    );
                    column.add_space(2.0);
                    column.label(
                        RichText::new(value)
                            .font(fonts::semibold(13.0))
                            .color(color),
                    );
                }
            });
        });
}

fn show_timesheet_day_header(
    ui: &mut Ui,
    tokens: &Tokens,
    day: &TimeSheetDay<'_>,
    today: NaiveDate,
    date_format: DateFormat,
) {
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        let (icon, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        widgets::paint_icon(
            ui.painter(),
            icon,
            Icon::CalendarDays,
            tokens.text_faint,
            Color32::TRANSPARENT,
        );
        ui.label(
            RichText::new(timesheet_day_label(day.date, today, date_format))
                .font(fonts::semibold(11.0))
                .color(tokens.text),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format_duration(day.total))
                    .font(fonts::semibold(11.0))
                    .color(tokens.text_muted),
            );
        });
    });
    let y = ui.cursor().min.y + 2.0;
    ui.painter()
        .hline(ui.max_rect().x_range(), y, Stroke::new(1.0, tokens.border));
    ui.add_space(1.0);
}

/// A row with a fixed label column and a control column, used by the inspector.
fn property_row(ui: &mut Ui, tokens: &Tokens, icon: Icon, label: &str, add: impl FnOnce(&mut Ui)) {
    const CONTROL_LEFT: f32 = 172.0;
    const ROW_HEIGHT: f32 = 35.0;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::hover());
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + 7.0, rect.center().y - 7.0),
        vec2(14.0, 14.0),
    );
    widgets::paint_icon(
        ui.painter(),
        icon_rect,
        icon,
        tokens.text_faint,
        tokens.panel,
    );
    ui.painter().text(
        pos2(rect.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(13.0),
        tokens.text_faint,
    );
    let control = Rect::from_min_size(
        pos2(rect.left() + CONTROL_LEFT, rect.top()),
        vec2((width - CONTROL_LEFT).max(120.0), ROW_HEIGHT),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(control)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.set_width(control.width());
            add(ui);
        },
    );
}

fn comment_header_icon(
    ui: &mut Ui,
    tokens: &Tokens,
    center: egui::Pos2,
    icon: Icon,
    color: Color32,
    tooltip: &str,
) -> egui::Response {
    let button = Rect::from_center_size(center, vec2(28.0, 28.0));
    let response = ui.interact(button, ui.scope_id().with(tooltip), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    let hovered = response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(button, CornerRadius::same(6), tokens.panel_alt);
    }
    let glyph = match icon {
        Icon::Bell | Icon::Sliders => vec2(16.0, 16.0),
        Icon::Search => vec2(15.0, 15.0),
        _ => vec2(14.0, 14.0),
    };
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(center, glyph),
        icon,
        if hovered { tokens.text } else { color },
        tokens.bg,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

fn composer_icon(
    ui: &mut Ui,
    tokens: &Tokens,
    center: egui::Pos2,
    size: f32,
    icon: Icon,
    tooltip: &str,
) -> egui::Response {
    let glyph = Rect::from_center_size(center, vec2(size, size));
    let hit = glyph.expand(5.0);
    let response = ui.interact(hit, ui.scope_id().with(tooltip), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    let hovered = response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(hit, CornerRadius::same(4), tokens.panel_hover);
    }
    widgets::paint_icon(
        ui.painter(),
        glyph,
        icon,
        if hovered {
            tokens.text
        } else {
            tokens.text_muted
        },
        Color32::TRANSPARENT,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

fn gif_button(ui: &mut Ui, tokens: &Tokens, center: egui::Pos2) -> egui::Response {
    let pill = Rect::from_center_size(center, vec2(17.0, 11.0));
    let hit = pill.expand(6.0);
    let response = ui.interact(hit, ui.scope_id().with("comment-gif"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Add a GIF"));
    if response.hovered() {
        ui.painter()
            .rect_filled(hit, CornerRadius::same(4), tokens.panel_hover);
    }
    ui.painter().rect_stroke(
        pill,
        CornerRadius::same(3),
        Stroke::new(1.0, tokens.text_muted),
        StrokeKind::Inside,
    );
    ui.painter().text(
        pill.center(),
        Align2::CENTER_CENTER,
        "GIF",
        fonts::semibold(7.0),
        tokens.text_muted,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Add a GIF")
}

/// A compact checklist-item due control: a calendar glyph and, when set, a
/// short date. The popover behind it accepts ISO `YYYY-MM-DD` input.
fn checklist_due_button(
    ui: &mut Ui,
    tokens: &Tokens,
    due: Option<NaiveDate>,
    accessible: &str,
) -> egui::Response {
    let label = due.map(|date| date.format("%b %-d").to_string());
    let width = label
        .as_ref()
        .map(|label| {
            ui.painter()
                .layout_no_wrap(label.clone(), fonts::medium(10.5), tokens.text)
                .size()
                .x
                + 28.0
        })
        .unwrap_or(22.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, accessible));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_hover);
    }
    let color = if due.is_some() {
        tokens.text_muted
    } else {
        tokens.text_faint
    };
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 9.0, rect.center().y), vec2(12.0, 12.0)),
        Icon::Calendar,
        color,
        Color32::TRANSPARENT,
    );
    if let Some(label) = label {
        ui.painter().text(
            pos2(rect.left() + 18.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            fonts::medium(10.5),
            color,
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(accessible)
}

/// A compact checklist-item assignee control: an initials avatar plus the
/// assignee name, or a quiet plus glyph when nobody is assigned.
fn checklist_assignee_button(
    ui: &mut Ui,
    tokens: &Tokens,
    assignee: Option<&str>,
    accessible: &str,
) -> egui::Response {
    let width = assignee
        .map(|name| {
            ui.painter()
                .layout_no_wrap(name.to_owned(), fonts::medium(10.5), tokens.text)
                .size()
                .x
                + 32.0
        })
        .unwrap_or(22.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, accessible));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_hover);
    }
    match assignee {
        Some(name) => {
            let avatar = pos2(rect.left() + 8.0, rect.center().y);
            ui.painter()
                .circle_filled(avatar, 7.0, assignee_color(name));
            ui.painter().text(
                avatar,
                Align2::CENTER_CENTER,
                assignee_initials(name),
                fonts::semibold(7.5),
                Color32::WHITE,
            );
            ui.painter().text(
                pos2(rect.left() + 19.0, rect.center().y),
                Align2::LEFT_CENTER,
                name,
                fonts::medium(10.5),
                tokens.text_muted,
            );
        }
        None => {
            widgets::paint_icon(
                ui.painter(),
                Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), vec2(12.0, 12.0)),
                Icon::UserPlus,
                tokens.text_faint,
                Color32::TRANSPARENT,
            );
        }
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(accessible)
}

/// A ClickUp-style inline property value: icon and text with a hover pill,
/// no persistent border or box.
/// A clickable date field: label, formatted value, and a calendar glyph.
/// Clicking it opens the month grid page of the Dates popover.
fn date_value_field(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    value: Option<NaiveDate>,
    invalid: bool,
    icon: Icon,
    date_format: DateFormat,
) -> bool {
    ui.label(
        RichText::new(label)
            .font(fonts::medium(12.0))
            .color(tokens.text_muted),
    );
    ui.add_space(4.0);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!(
                "{label}: {}",
                value.map_or_else(|| "Empty".to_owned(), |date| date_format.format(date))
            ),
        )
    });
    let hovered = response.hovered();
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_SM + 3),
        if hovered {
            tokens.panel_hover
        } else {
            tokens.panel_alt
        },
        Stroke::new(
            1.0,
            if invalid {
                tokens.danger
            } else {
                tokens.border_strong
            },
        ),
        StrokeKind::Inside,
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), vec2(14.0, 14.0)),
        icon,
        tokens.text_muted,
        Color32::TRANSPARENT,
    );
    let text = value
        .map(|date| date_format.format(date))
        .unwrap_or_else(|| "Empty".to_owned());
    ui.painter().text(
        pos2(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        fonts::regular(12.5),
        if value.is_some() {
            tokens.text
        } else {
            tokens.text_faint
        },
    );
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), vec2(12.0, 12.0)),
        Icon::ChevronDown,
        tokens.text_faint,
        Color32::TRANSPARENT,
    );
    response.clicked()
}

/// A quiet full-width row used for "Clear dates" in the Dates popover.
fn clear_row(ui: &mut Ui, tokens: &Tokens, label: &str, icon: Icon) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM + 2), tokens.panel_hover);
    }
    widgets::paint_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), vec2(13.0, 13.0)),
        icon,
        tokens.text_muted,
        Color32::TRANSPARENT,
    );
    ui.painter().text(
        pos2(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(12.0),
        tokens.text_muted,
    );
    response.clicked()
}

/// Parses a Labs natural-language date phrase against an injected `today`.
///
/// Phrases are case-insensitive and ignore extra spaces. ISO and the user's
/// chosen date format are handled by [`DateFormat::parse_date`] separately.
fn parse_natural_language_date(raw: &str, today: NaiveDate) -> Option<NaiveDate> {
    let normalized = raw
        .trim()
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match normalized.as_str() {
        "today" => Some(today),
        "tomorrow" => today.checked_add_days(Days::new(1)),
        "yesterday" => today.checked_sub_days(Days::new(1)),
        "next week" => today.checked_add_days(Days::new(7)),
        _ => {
            if let Some(name) = normalized.strip_prefix("next ") {
                if let Some(weekday) = weekday_from_name(name) {
                    // "Next Monday" is the coming Monday, never today, so the
                    // same phrase always moves forward by at least one day.
                    let days = (weekday.num_days_from_monday() + 7
                        - today.weekday().num_days_from_monday())
                        % 7;
                    let days = if days == 0 { 7 } else { days };
                    return today.checked_add_days(Days::new(days as u64));
                }
            }
            parse_relative_day_offset(&normalized, today)
        }
    }
}

/// Parses `+3d` or `+2w` as a day or week offset from `today`.
fn parse_relative_day_offset(raw: &str, today: NaiveDate) -> Option<NaiveDate> {
    let rest = raw.strip_prefix('+')?;
    let (digits, unit) = rest.split_at(rest.len().checked_sub(1)?);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let count: u64 = digits.parse().ok()?;
    match unit {
        "d" => today.checked_add_days(Days::new(count)),
        "w" => today.checked_add_days(Days::new(count.checked_mul(7)?)),
        _ => None,
    }
}

fn weekday_from_name(name: &str) -> Option<Weekday> {
    match name {
        "monday" => Some(Weekday::Mon),
        "tuesday" => Some(Weekday::Tue),
        "wednesday" => Some(Weekday::Wed),
        "thursday" => Some(Weekday::Thu),
        "friday" => Some(Weekday::Fri),
        "saturday" => Some(Weekday::Sat),
        "sunday" => Some(Weekday::Sun),
        _ => None,
    }
}

fn shift_picker_month(first: NaiveDate, delta: i32) -> NaiveDate {
    let mut year = first.year();
    let mut month = first.month() as i32 + delta;
    while month < 1 {
        month += 12;
        year -= 1;
    }
    while month > 12 {
        month -= 12;
        year += 1;
    }
    NaiveDate::from_ymd_opt(year, month as u32, 1).unwrap_or(first)
}

/// Weekday header labels and blank leading cells for a month grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MonthGrid {
    labels: [&'static str; 7],
    leading: usize,
}

/// Lays out the weekday columns of the month that starts on `first`.
fn month_grid(week_start: WeekStart, first: NaiveDate) -> MonthGrid {
    match week_start {
        WeekStart::Sunday => MonthGrid {
            labels: ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"],
            leading: first.weekday().num_days_from_sunday() as usize,
        },
        WeekStart::Monday => MonthGrid {
            labels: ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
            leading: first.weekday().num_days_from_monday() as usize,
        },
    }
}

fn format_button(ui: &mut Ui, tokens: &Tokens, label: &str, tooltip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_hover);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        fonts::medium(11.5),
        if response.hovered() {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    response.on_hover_text(tooltip).clicked()
}

fn inline_value(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    muted: bool,
    icon_color: Color32,
) -> egui::Response {
    let color = if muted {
        tokens.text_faint.gamma_multiply(0.9)
    } else {
        tokens.text
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::regular(12.5), color);
    let width = galley.size().x + 34.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), tokens.panel_hover);
    }
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + 8.0, rect.center().y - 7.0),
        vec2(14.0, 14.0),
    );
    widgets::paint_icon(ui.painter(), icon_rect, icon, icon_color, tokens.panel);
    ui.painter().galley(
        pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn status_value_pill(ui: &mut Ui, tokens: &Tokens, name: &str, color: Color32) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(name.to_uppercase(), fonts::semibold(10.5), tokens.text);
    let width = (galley.size().x + 50.0).max(78.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let fill = if response.hovered() {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        fill,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    ui.painter()
        .circle_filled(pos2(rect.left() + 10.0, rect.center().y), 3.5, color);
    ui.painter().galley(
        pos2(rect.left() + 20.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.text,
    );
    let chevron =
        Rect::from_center_size(pos2(rect.right() - 10.0, rect.center().y), vec2(9.0, 9.0));
    widgets::paint_icon(
        ui.painter(),
        chevron,
        Icon::ChevronDown,
        tokens.text_faint,
        fill,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn done_button(ui: &mut Ui, tokens: &Tokens, done: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            done,
            if done { "Mark not done" } else { "Mark done" },
        )
    });
    let fill = if response.hovered() {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    widgets::paint_icon(
        ui.painter(),
        rect.shrink(5.0),
        Icon::Check,
        if done {
            tokens.success
        } else {
            tokens.text_muted
        },
        fill,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn priority_value(ui: &mut Ui, tokens: &Tokens, priority: Priority) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        priority.label().to_owned(),
        fonts::regular(12.5),
        tokens.text,
    );
    let width = galley.size().x + 54.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, priority.label()));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), tokens.panel_hover);
    }
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + 8.0, rect.center().y - 7.0),
        vec2(14.0, 14.0),
    );
    widgets::paint_icon(
        ui.painter(),
        icon_rect,
        Icon::Flag,
        tokens.priority_color(priority),
        tokens.panel,
    );
    ui.painter().galley(
        pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.text,
    );
    let chevron =
        Rect::from_center_size(pos2(rect.right() - 10.0, rect.center().y), vec2(9.0, 9.0));
    widgets::paint_icon(
        ui.painter(),
        chevron,
        Icon::ChevronDown,
        tokens.text_faint,
        tokens.panel,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn header_chevron(ui: &mut Ui, tokens: &Tokens, icon: Icon, tooltip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(16.0, 22.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), tokens.panel_alt);
    }
    let glyph = Rect::from_center_size(rect.center(), vec2(12.0, 12.0));
    widgets::paint_icon(ui.painter(), glyph, icon, tokens.text_muted, tokens.panel);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
        .clicked()
}

fn header_icon_button(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    tooltip: &str,
    active: bool,
) -> egui::Response {
    header_icon_button_sized(ui, tokens, icon, tooltip, active, 22.0)
}

fn header_icon_button_sized(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    tooltip: &str,
    active: bool,
    size: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    let fill = if active {
        tokens.accent_soft
    } else if response.hovered() {
        tokens.panel_alt
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    widgets::paint_icon(
        ui.painter(),
        rect.shrink((size - 14.0) / 2.0),
        icon,
        if response.hovered() {
            tokens.text
        } else {
            tokens.text_muted
        },
        tokens.panel,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

fn value_pill(ui: &mut Ui, tokens: &Tokens, label: &str, color: Color32) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::medium(12.0), tokens.text);
    let width = (galley.size().x + 48.0).max(96.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fill = if response.hovered() {
        tokens.panel_hover
    } else {
        tokens.panel_alt
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().circle_stroke(
        pos2(rect.left() + 13.0, rect.center().y),
        4.5,
        Stroke::new(1.2, color),
    );
    ui.painter().galley(
        pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.text,
    );
    let chevron =
        Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(10.0, 10.0));
    widgets::paint_icon(
        ui.painter(),
        chevron,
        Icon::ChevronDown,
        tokens.text_faint,
        Color32::TRANSPARENT,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn long_date(date: NaiveDate) -> String {
    let day = date.format("%-d").to_string();
    let suffix = match date.day() {
        11..=13 => "th",
        _ => match date.day() % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        },
    };
    format!(
        "{}, {} {}{}, {}",
        date.format("%A"),
        date.format("%B"),
        day,
        suffix,
        date.format("%Y")
    )
}

fn relative_time(created: DateTime<Utc>) -> String {
    let delta = Utc::now().signed_duration_since(created);
    if delta.num_seconds() < 60 {
        "just now".to_owned()
    } else if delta.num_minutes() < 60 {
        format!("{}m ago", delta.num_minutes())
    } else if delta.num_hours() < 24 {
        format!("{}h ago", delta.num_hours())
    } else if delta.num_days() < 7 {
        format!("{}d ago", delta.num_days())
    } else {
        created.with_timezone(&Local).format("%b %-d").to_string()
    }
}

#[allow(clippy::too_many_arguments)]
fn comment_toolbar(
    ui: &mut Ui,
    tokens: &Tokens,
    comment: &Comment,
    is_reply: bool,
    assignees: &[String],
    actions: &mut Vec<CommentAction>,
    open_tools: &mut Option<String>,
    visible: bool,
) {
    let (more_rect, more) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    more.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Comment actions"));
    if more.clicked() {
        *open_tools = Some(comment.id.clone());
    }
    if visible {
        if more.hovered() {
            ui.painter()
                .rect_filled(more_rect, CornerRadius::same(4), tokens.panel_hover);
        }
        widgets::paint_icon(
            ui.painter(),
            more_rect.shrink(5.0),
            Icon::More,
            if more.hovered() {
                tokens.text
            } else {
                tokens.text_faint
            },
            Color32::TRANSPARENT,
        );
    }
    egui::Popup::menu(&more)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            widgets::menu_ui(ui, tokens);
            if widgets::menu_item(ui, tokens, Icon::Pencil, "Edit comment", tokens.text).clicked() {
                actions.push(CommentAction::Edit(comment.id.clone()));
            }
            ui.separator();
            ui.label(
                RichText::new("Assign comment")
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
            let mut names: Vec<&str> = assignees.iter().map(String::as_str).collect();
            if names.is_empty() {
                names.push("You");
            }
            for name in names {
                if widgets::menu_item_selected(
                    ui,
                    tokens,
                    Icon::UserCheck,
                    name,
                    tokens.text,
                    comment.assigned_to.as_deref() == Some(name),
                )
                .clicked()
                {
                    actions.push(CommentAction::Assign(
                        comment.id.clone(),
                        Some(name.to_owned()),
                    ));
                }
            }
            if comment.assigned_to.is_some()
                && widgets::menu_item(ui, tokens, Icon::Close, "Clear assignee", tokens.text_muted)
                    .clicked()
            {
                actions.push(CommentAction::Assign(comment.id.clone(), None));
            }
            let resolve_label = if comment.resolved {
                "Reopen comment"
            } else {
                "Resolve comment"
            };
            if widgets::menu_item(
                ui,
                tokens,
                Icon::CheckCheck,
                resolve_label,
                if comment.resolved {
                    tokens.text
                } else {
                    tokens.success
                },
            )
            .clicked()
            {
                actions.push(CommentAction::Resolve(
                    comment.id.clone(),
                    !comment.resolved,
                ));
            }
            if widgets::menu_item(ui, tokens, Icon::Trash, "Delete comment", tokens.danger)
                .clicked()
            {
                actions.push(CommentAction::Delete(comment.id.clone()));
            }
        });
    let (react_rect, react) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    react.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Add reaction"));
    if react.clicked() {
        *open_tools = Some(comment.id.clone());
    }
    if visible {
        if react.hovered() {
            ui.painter()
                .rect_filled(react_rect, CornerRadius::same(4), tokens.panel_hover);
        }
        widgets::paint_icon(
            ui.painter(),
            react_rect.shrink(5.0),
            Icon::SmilePlus,
            if react.hovered() {
                tokens.text
            } else {
                tokens.text_faint
            },
            Color32::TRANSPARENT,
        );
    }
    egui::Popup::menu(&react)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            widgets::menu_ui(ui, tokens);
            ui.horizontal(|ui| {
                for emoji in COMMENT_REACTIONS {
                    let mine = comment
                        .reactions
                        .iter()
                        .any(|reaction| reaction.emoji == emoji && reaction.author == "You");
                    if ui
                        .selectable_label(mine, RichText::new(emoji).size(16.0))
                        .clicked()
                    {
                        actions.push(CommentAction::React(comment.id.clone(), emoji.to_owned()));
                    }
                }
            });
        });
    if !is_reply {
        let (reply_rect, reply) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
        reply.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Reply to comment")
        });
        if visible {
            if reply.hovered() {
                ui.painter()
                    .rect_filled(reply_rect, CornerRadius::same(4), tokens.panel_hover);
            }
            widgets::paint_icon(
                ui.painter(),
                reply_rect.shrink(5.0),
                Icon::Comment,
                if reply.hovered() {
                    tokens.text
                } else {
                    tokens.text_faint
                },
                Color32::TRANSPARENT,
            );
        }
        if reply.clicked() {
            actions.push(CommentAction::ReplyTo(comment.id.clone()));
        }
    }
}

/// Paints the task panel's parent breadcrumb. Returns the ancestor key the user
/// clicked, if any. The current task title is the muted final crumb; a broken
/// parent link shows a muted note instead of a dead button.
fn show_parent_breadcrumb(
    ui: &mut Ui,
    tokens: &Tokens,
    engine: &Engine,
    task: &Task,
) -> Option<String> {
    let breadcrumb = engine.parent_breadcrumb(&task.key());
    if !breadcrumb.has_parent() {
        return None;
    }
    let mut chosen = None;
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.label(
        RichText::new("/")
            .font(fonts::regular(11.0))
            .color(tokens.text_faint),
    );
    if let Some(missing) = &breadcrumb.missing {
        let note = ui.add(
            egui::Label::new(
                RichText::new("Parent unavailable")
                    .font(fonts::medium(11.5))
                    .color(tokens.text_faint),
            )
            .truncate(),
        );
        note.on_hover_text(format!("No task matches {missing}"));
        return None;
    }
    for entry in &breadcrumb.ancestors {
        let label = ui.add(
            egui::Label::new(
                RichText::new(&entry.title)
                    .font(fonts::medium(11.5))
                    .color(tokens.accent),
            )
            .sense(Sense::click())
            .truncate(),
        );
        label.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("Open parent task: {}", entry.title),
            )
        });
        let label = label.on_hover_cursor(egui::CursorIcon::PointingHand);
        if label.clicked() {
            chosen = Some(entry.key.clone());
        }
        ui.label(
            RichText::new("/")
                .font(fonts::regular(11.0))
                .color(tokens.text_faint),
        );
    }
    ui.add(
        egui::Label::new(
            RichText::new(&task.title)
                .font(fonts::regular(11.5))
                .color(tokens.text_muted),
        )
        .truncate(),
    );
    chosen
}

fn collect_subtask_rows(
    engine: &Engine,
    parent: &str,
    depth: usize,
    out: &mut Vec<(String, String, bool, usize)>,
) {
    let mut visited = BTreeSet::from([parent.to_owned()]);
    collect_subtask_rows_inner(engine, parent, depth, out, &mut visited);
}

fn collect_subtask_rows_inner(
    engine: &Engine,
    parent: &str,
    depth: usize,
    out: &mut Vec<(String, String, bool, usize)>,
    visited: &mut BTreeSet<String>,
) {
    for task in engine.subtasks(parent) {
        if task.archived {
            continue;
        }
        let key = task.key();
        if !visited.insert(key.clone()) {
            continue;
        }
        out.push((key.clone(), task.title.clone(), task.is_done(), depth));
        collect_subtask_rows_inner(engine, &key, depth + 1, out, visited);
    }
}

fn comment_chip(ui: &mut Ui, label: &str, color: Color32, fill: Color32) {
    Frame::NONE
        .fill(fill)
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(label).font(fonts::semibold(9.5)).color(color));
        });
}

fn reaction_groups(comment: &Comment) -> Vec<(String, usize, bool)> {
    let mut groups: Vec<(String, usize, bool)> = Vec::new();
    for reaction in &comment.reactions {
        match groups
            .iter_mut()
            .find(|(emoji, _, _)| emoji == &reaction.emoji)
        {
            Some((_, count, mine)) => {
                *count += 1;
                *mine |= reaction.author == "You";
            }
            None => groups.push((reaction.emoji.clone(), 1, reaction.author == "You")),
        }
    }
    groups
}

fn short_code(key: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for byte in key.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    hash % 10_000
}

fn activity_icon(kind: &str) -> Icon {
    match kind {
        "status" => Icon::Circle,
        "priority" => Icon::Flag,
        "assignees" => Icon::Users,
        "due" => Icon::Calendar,
        "tags" => Icon::Tag,
        "comment" => Icon::Comment,
        "time" => Icon::Clock,
        "attachment" => Icon::Paperclip,
        "created" => Icon::CheckCircle,
        _ => Icon::Pencil,
    }
}

/// A `#tag` pill with a separate remove affordance.
fn attachment_extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, extension)| extension.to_lowercase())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn clipboard_image_png() -> Result<(String, Vec<u8>), String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|err| format!("Clipboard unavailable: {err}"))?;
    let image = clipboard
        .get_image()
        .map_err(|err| format!("No image in the clipboard: {err}"))?;
    let width = u32::try_from(image.width).map_err(|_| "Clipboard image is too wide")?;
    let height = u32::try_from(image.height).map_err(|_| "Clipboard image is too tall")?;
    let rgba = image::RgbaImage::from_raw(width, height, image.bytes.into_owned())
        .ok_or_else(|| "Clipboard image data is invalid".to_owned())?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|err| format!("Could not encode the clipboard image: {err}"))?;
    Ok((
        format!("pasted-{}.png", chrono::Utc::now().timestamp()),
        bytes.into_inner(),
    ))
}

fn attachment_version_label(name: &str) -> String {
    let stem = name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name);
    if stem.ends_with("-cropped") {
        "Cropped".to_owned()
    } else if stem.ends_with("-half") {
        "Half size".to_owned()
    } else if stem.ends_with("-compressed") {
        "Compressed".to_owned()
    } else if stem.ends_with("-restored") {
        "Restored".to_owned()
    } else {
        "Original".to_owned()
    }
}

fn attachment_version_stem(name: &str) -> String {
    let stem = name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name);
    for suffix in ["-cropped", "-half", "-compressed", "-restored"] {
        if let Some(base) = stem.strip_suffix(suffix) {
            return base.to_owned();
        }
    }
    stem.to_owned()
}

fn is_image_name(name: &str) -> bool {
    matches!(
        attachment_extension(name).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
    )
}

fn is_text_name(name: &str) -> bool {
    matches!(
        attachment_extension(name).as_str(),
        "txt"
            | "md"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "csv"
            | "log"
            | "rs"
            | "js"
            | "ts"
            | "css"
            | "html"
            | "xml"
    )
}

fn load_texture(
    cache: &mut BTreeMap<String, egui::TextureHandle>,
    ctx: &egui::Context,
    engine: &Engine,
    path: &str,
    name: &str,
) -> Option<egui::TextureHandle> {
    if let Some(texture) = cache.get(path) {
        return Some(texture.clone());
    }
    let bytes = engine.read_asset(path).ok()?;
    let image = image::load_from_memory(&bytes).ok()?;
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    let texture = ctx.load_texture(name.to_owned(), color, egui::TextureOptions::LINEAR);
    cache.insert(path.to_owned(), texture.clone());
    Some(texture)
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn assignee_chip(ui: &mut Ui, tokens: &Tokens, name: &str, color: Color32, noun: &str) -> bool {
    let galley = ui.painter().layout_no_wrap(
        name.to_owned(),
        fonts::medium(11.0),
        egui::Color32::PLACEHOLDER,
    );
    let size = egui::vec2(galley.size().x + 52.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Remove {noun} {name}"))
    });
    let hovered = response.hovered();
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(11),
        if hovered {
            tokens.danger_soft
        } else {
            tokens.panel_alt
        },
    );
    let avatar = egui::pos2(rect.left() + 11.0, rect.center().y);
    ui.painter().circle_filled(avatar, 8.0, color);
    ui.painter().text(
        avatar,
        Align2::CENTER_CENTER,
        assignee_initials(name),
        fonts::semibold(8.0),
        Color32::WHITE,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 23.0, rect.center().y - galley.size().y / 2.0),
        galley,
        if hovered {
            tokens.danger
        } else {
            tokens.text_muted
        },
    );
    ui.painter().text(
        egui::pos2(rect.right() - 9.0, rect.center().y),
        Align2::RIGHT_CENTER,
        "x",
        fonts::medium(10.0),
        if hovered {
            tokens.danger
        } else {
            tokens.text_faint
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Remove assignee")
        .clicked()
}

fn assignee_initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let first = words.next().and_then(|word| word.chars().next());
    let second = words.next().and_then(|word| word.chars().next());
    match (first, second) {
        (Some(first), Some(second)) => {
            format!("{}{}", first.to_uppercase(), second.to_uppercase())
        }
        (Some(first), None) => first.to_uppercase().to_string(),
        _ => "?".to_owned(),
    }
}

fn assignee_color(name: &str) -> Color32 {
    let mut hash = 0u32;
    for byte in name.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
    }
    match hash % 6 {
        0 => Color32::from_rgb(123, 104, 238),
        1 => Color32::from_rgb(255, 158, 73),
        2 => Color32::from_rgb(27, 188, 156),
        3 => Color32::from_rgb(74, 158, 255),
        4 => Color32::from_rgb(233, 61, 130),
        _ => Color32::from_rgb(249, 217, 0),
    }
}

pub(crate) fn removable_tag(ui: &mut Ui, tokens: &Tokens, tag: &str) -> bool {
    let label = format!("#{tag}");
    let galley =
        ui.painter()
            .layout_no_wrap(label, fonts::medium(11.0), egui::Color32::PLACEHOLDER);
    let size = egui::vec2(galley.size().x + 32.0, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(RADIUS_SM),
        if hovered {
            tokens.danger_soft
        } else {
            tokens.panel_alt
        },
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0),
        galley,
        if hovered {
            tokens.danger
        } else {
            tokens.text_muted
        },
    );
    ui.painter().text(
        egui::pos2(rect.right() - 9.0, rect.center().y),
        Align2::RIGHT_CENTER,
        "×",
        fonts::medium(11.0),
        if hovered {
            tokens.danger
        } else {
            tokens.text_faint
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Remove tag")
        .clicked()
}

fn field_option_color(field: &FieldDef, option: &str) -> Color32 {
    crate::table::field_option_color(field, option)
}

fn field_value_text(value: &FieldValue) -> String {
    value.display_text()
}

fn parse_field_input(field: &FieldDef, raw: &str) -> Result<Option<FieldValue>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    match field.kind {
        FieldKind::Text | FieldKind::LongText | FieldKind::Phone | FieldKind::Url => {
            Ok(Some(FieldValue::Text(raw.to_owned())))
        }
        FieldKind::Email => {
            if raw.contains('@') && !raw.chars().any(char::is_whitespace) {
                Ok(Some(FieldValue::Text(raw.to_owned())))
            } else {
                Err(format!("'{}' needs an email address.", field.name))
            }
        }
        FieldKind::Number | FieldKind::Currency | FieldKind::Progress | FieldKind::Rating => {
            let number = raw
                .parse::<f64>()
                .map_err(|_| format!("'{}' needs a number.", field.name))?;
            if !number.is_finite() {
                return Err(format!("'{}' needs a finite number.", field.name));
            }
            if field.kind == FieldKind::Progress && !(0.0..=100.0).contains(&number) {
                return Err(format!("'{}' must be between 0 and 100.", field.name));
            }
            if field.kind == FieldKind::Rating && !(0.0..=5.0).contains(&number) {
                return Err(format!("'{}' must be between 0 and 5.", field.name));
            }
            Ok(Some(FieldValue::Number(number)))
        }
        FieldKind::Date => {
            NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                .map_err(|_| format!("'{}' needs a date like 2026-12-01.", field.name))?;
            Ok(Some(FieldValue::Text(raw.to_owned())))
        }
        FieldKind::Location => LocationValue::parse(raw)
            .map(|location| Some(FieldValue::Text(location.canonical())))
            .map_err(|error| format!("{}: {}", field.name, error.message())),
        FieldKind::Select | FieldKind::Labels | FieldKind::Checkbox => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
    }

    #[test]
    fn month_grid_starts_on_sunday_by_default() {
        // 2026-12-01 is a Tuesday: two blank cells before day 1.
        let grid = month_grid(WeekStart::Sunday, date(2026, 12, 1));
        assert_eq!(grid.labels, ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]);
        assert_eq!(grid.leading, 2);

        // A month that opens on Sunday needs no leading blanks.
        let grid = month_grid(WeekStart::Sunday, date(2026, 11, 1));
        assert_eq!(grid.leading, 0);

        // A month that opens on Saturday leaves six blanks.
        let grid = month_grid(WeekStart::Sunday, date(2026, 8, 1));
        assert_eq!(grid.leading, 6);
    }

    #[test]
    fn month_grid_starts_on_monday_when_preferred() {
        // 2026-12-01 is a Tuesday: one blank cell before day 1.
        let grid = month_grid(WeekStart::Monday, date(2026, 12, 1));
        assert_eq!(grid.labels, ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]);
        assert_eq!(grid.leading, 1);

        // A month that opens on Monday needs no leading blanks.
        let grid = month_grid(WeekStart::Monday, date(2026, 6, 1));
        assert_eq!(grid.leading, 0);

        // A month that opens on Sunday sits at the end of the first row.
        let grid = month_grid(WeekStart::Monday, date(2026, 11, 1));
        assert_eq!(grid.leading, 6);
    }

    #[test]
    fn month_grid_places_the_first_day_under_its_weekday_label() {
        let first = date(2026, 12, 1);
        for week_start in WeekStart::ALL {
            let grid = month_grid(week_start, first);
            let column = grid.leading;
            assert_eq!(
                grid.labels[column],
                "Tu",
                "{} grid put Tuesday in column {column}",
                week_start.label()
            );
        }
    }

    #[test]
    fn natural_language_phrases_use_the_injected_today() {
        // 2026-12-08 is a Tuesday.
        let today = date(2026, 12, 8);
        assert_eq!(parse_natural_language_date("today", today), Some(today));
        assert_eq!(
            parse_natural_language_date("tomorrow", today),
            Some(date(2026, 12, 9))
        );
        assert_eq!(
            parse_natural_language_date("yesterday", today),
            Some(date(2026, 12, 7))
        );
        assert_eq!(
            parse_natural_language_date("next week", today),
            Some(date(2026, 12, 15))
        );

        // "Next" weekdays are the coming ones, so Tuesday itself moves a week.
        assert_eq!(
            parse_natural_language_date("next monday", today),
            Some(date(2026, 12, 14))
        );
        assert_eq!(
            parse_natural_language_date("next tuesday", today),
            Some(date(2026, 12, 15))
        );
        assert_eq!(
            parse_natural_language_date("next wednesday", today),
            Some(date(2026, 12, 9))
        );
        assert_eq!(
            parse_natural_language_date("next thursday", today),
            Some(date(2026, 12, 10))
        );
        assert_eq!(
            parse_natural_language_date("next friday", today),
            Some(date(2026, 12, 11))
        );
        assert_eq!(
            parse_natural_language_date("next saturday", today),
            Some(date(2026, 12, 12))
        );
        assert_eq!(
            parse_natural_language_date("next sunday", today),
            Some(date(2026, 12, 13))
        );

        // The same weekday moves a full week forward instead of standing still.
        assert_eq!(
            parse_natural_language_date("next monday", date(2026, 12, 7)),
            Some(date(2026, 12, 14))
        );
    }

    #[test]
    fn natural_language_offsets_and_case_are_supported() {
        let today = date(2026, 12, 8);
        assert_eq!(
            parse_natural_language_date("+3d", today),
            Some(date(2026, 12, 11))
        );
        assert_eq!(
            parse_natural_language_date("+2w", today),
            Some(date(2026, 12, 22))
        );
        assert_eq!(parse_natural_language_date("  TODAY  ", today), Some(today));
        assert_eq!(
            parse_natural_language_date("Next    Monday", today),
            Some(date(2026, 12, 14))
        );
        assert_eq!(
            parse_natural_language_date("+3D", today),
            Some(date(2026, 12, 11))
        );
        assert_eq!(
            parse_natural_language_date("+2W", today),
            Some(date(2026, 12, 22))
        );
    }

    #[test]
    fn invalid_natural_language_input_is_rejected() {
        let today = date(2026, 12, 8);
        for raw in [
            "",
            "   ",
            "someday",
            "next someday",
            "nextweek",
            "3d",
            "+d",
            "+3",
            "+3m",
            "+ 3d",
            "-3d",
            "next monday extra",
        ] {
            assert_eq!(
                parse_natural_language_date(raw, today),
                None,
                "{raw:?} should not parse"
            );
        }
    }

    #[test]
    fn natural_language_dates_cross_month_and_year_boundaries() {
        let today = date(2026, 12, 31);
        assert_eq!(
            parse_natural_language_date("tomorrow", today),
            Some(date(2027, 1, 1))
        );
        assert_eq!(
            parse_natural_language_date("next week", today),
            Some(date(2027, 1, 7))
        );
        assert_eq!(
            parse_natural_language_date("+3d", today),
            Some(date(2027, 1, 3))
        );
        assert_eq!(
            parse_natural_language_date("next monday", today),
            Some(date(2027, 1, 4))
        );

        // 2027-01-30 is a Saturday; both offsets cross into February.
        let today = date(2027, 1, 30);
        assert_eq!(
            parse_natural_language_date("+3d", today),
            Some(date(2027, 2, 2))
        );
        assert_eq!(
            parse_natural_language_date("next monday", today),
            Some(date(2027, 2, 1))
        );
    }

    #[test]
    fn natural_language_parsing_respects_the_labs_toggle() {
        let today = date(2026, 12, 8);
        let mut editor = EditorState {
            today,
            formats: Formats::default(),
            ..EditorState::default()
        };

        assert_eq!(editor.parse_manual_date("tomorrow"), None);
        assert_eq!(
            editor.parse_manual_date("Dec 9, 2026"),
            Some(date(2026, 12, 9))
        );
        assert_eq!(
            editor.parse_manual_date("2026-12-09"),
            Some(date(2026, 12, 9))
        );

        editor.natural_language_dates = true;
        assert_eq!(
            editor.parse_manual_date("tomorrow"),
            Some(date(2026, 12, 9))
        );
        assert_eq!(
            editor.parse_manual_date("2026-12-09"),
            Some(date(2026, 12, 9))
        );
        assert_eq!(editor.parse_manual_date("not a date"), None);
    }

    fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        date(year, month, day)
            .and_hms_opt(hour, minute, 0)
            .expect("valid time")
            .and_utc()
    }

    fn entry(start: DateTime<Utc>, seconds: u64, description: &str, billable: bool) -> TimeEntry {
        let mut entry = TimeEntry::manual(start, seconds);
        entry.description = description.to_owned();
        entry.billable = billable;
        entry
    }

    fn utc_date(utc: DateTime<Utc>) -> NaiveDate {
        utc.date_naive()
    }

    #[test]
    fn timesheet_groups_by_start_day_and_sums_billable_flags() {
        let today = date(2026, 12, 2);
        let week_start = WeekStart::Sunday.start_of_week(today);
        assert_eq!(week_start, date(2026, 11, 29));

        let entries = vec![
            entry(at(2026, 11, 28, 10, 0), 2 * 3600, "Previous week", false),
            entry(at(2026, 11, 29, 9, 0), 15 * 60, "Week start", true),
            entry(at(2026, 12, 1, 23, 30), 40 * 60, "Late", true),
            entry(at(2026, 12, 2, 10, 0), 30 * 60, "Morning", false),
            entry(at(2026, 12, 2, 14, 0), 3600, "Afternoon", true),
        ];
        let sheet = time_sheet(
            &entries,
            at(2026, 12, 2, 18, 0),
            today,
            week_start,
            utc_date,
        );

        assert_eq!(sheet.total, 4 * 3600 + 25 * 60);
        assert_eq!(sheet.billable, 3600 + 40 * 60 + 15 * 60);
        assert_eq!(sheet.non_billable(), 2 * 3600 + 30 * 60);
        assert_eq!(sheet.this_week, 3600 + 40 * 60 + 30 * 60 + 15 * 60);

        let days: Vec<NaiveDate> = sheet.days.iter().map(|day| day.date).collect();
        assert_eq!(
            days,
            vec![
                date(2026, 12, 2),
                date(2026, 12, 1),
                date(2026, 11, 29),
                date(2026, 11, 28),
            ]
        );
        assert_eq!(sheet.days[0].total, 90 * 60);
        assert_eq!(sheet.days[1].total, 40 * 60);
        assert_eq!(sheet.days[3].total, 2 * 3600);

        let newest_today: Vec<&str> = sheet.days[0]
            .entries
            .iter()
            .map(|entry| entry.description.as_str())
            .collect();
        assert_eq!(newest_today, vec!["Afternoon", "Morning"]);
    }

    #[test]
    fn timesheet_totals_follow_a_monday_week_start() {
        let today = date(2026, 12, 2);
        let week_start = WeekStart::Monday.start_of_week(today);
        assert_eq!(week_start, date(2026, 11, 30));

        let entries = vec![
            entry(at(2026, 11, 29, 9, 0), 15 * 60, "Sunday", true),
            entry(at(2026, 11, 30, 9, 0), 30 * 60, "Monday", true),
            entry(at(2026, 12, 2, 9, 0), 45 * 60, "Wednesday", true),
        ];

        let sunday = time_sheet(
            &entries,
            at(2026, 12, 2, 18, 0),
            today,
            WeekStart::Sunday.start_of_week(today),
            utc_date,
        );
        let monday = time_sheet(
            &entries,
            at(2026, 12, 2, 18, 0),
            today,
            week_start,
            utc_date,
        );

        assert_eq!(sunday.this_week, 15 * 60 + 30 * 60 + 45 * 60);
        assert_eq!(monday.this_week, 30 * 60 + 45 * 60);
    }

    #[test]
    fn timesheet_keeps_a_midnight_segment_on_its_start_day() {
        let today = date(2026, 12, 2);
        let entries = vec![entry(at(2026, 12, 1, 23, 30), 40 * 60, "Late", true)];
        let sheet = time_sheet(
            &entries,
            at(2026, 12, 2, 9, 0),
            today,
            WeekStart::Sunday.start_of_week(today),
            utc_date,
        );

        assert_eq!(sheet.days.len(), 1);
        assert_eq!(sheet.days[0].date, date(2026, 12, 1));
        assert_eq!(sheet.days[0].total, 40 * 60);
        assert_eq!(sheet.this_week, 40 * 60);
    }

    #[test]
    fn timesheet_counts_a_running_entry_at_now() {
        let today = date(2026, 12, 2);
        let mut running = TimeEntry::running(at(2026, 12, 2, 10, 0));
        running.description = "Live".to_owned();
        running.billable = true;
        let entries = vec![running];
        let sheet = time_sheet(
            &entries,
            at(2026, 12, 2, 10, 30),
            today,
            WeekStart::Sunday.start_of_week(today),
            utc_date,
        );

        assert_eq!(sheet.total, 30 * 60);
        assert_eq!(sheet.billable, 30 * 60);
        assert_eq!(sheet.non_billable(), 0);
        assert_eq!(sheet.this_week, 30 * 60);
        assert_eq!(sheet.days[0].total, 30 * 60);
    }

    #[test]
    fn timesheet_day_labels_name_recent_days_and_keep_the_year() {
        let today = date(2026, 12, 2);

        assert_eq!(
            timesheet_day_label(date(2026, 12, 2), today, DateFormat::Mdy),
            "Today · Wed, Dec 2"
        );
        assert_eq!(
            timesheet_day_label(date(2026, 12, 1), today, DateFormat::Mdy),
            "Yesterday · Tue, Dec 1"
        );
        assert_eq!(
            timesheet_day_label(date(2026, 11, 29), today, DateFormat::Mdy),
            "Sun, Nov 29"
        );
        assert_eq!(
            timesheet_day_label(date(2025, 1, 1), today, DateFormat::Mdy),
            "Wed, Jan 1, 2025"
        );
        assert_eq!(
            timesheet_day_label(date(2026, 12, 2), today, DateFormat::Iso),
            "Today · Wed, 2026-12-02"
        );
    }

    #[test]
    fn empty_timesheet_has_no_days_or_totals() {
        let today = date(2026, 12, 2);
        let sheet = time_sheet(
            &[],
            at(2026, 12, 2, 18, 0),
            today,
            WeekStart::Sunday.start_of_week(today),
            utc_date,
        );

        assert!(sheet.days.is_empty());
        assert_eq!(sheet.total, 0);
        assert_eq!(sheet.billable, 0);
        assert_eq!(sheet.non_billable(), 0);
        assert_eq!(sheet.this_week, 0);
    }
}
