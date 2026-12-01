//! The right-hand inspector / Markdown editor.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense,
    Stroke, StrokeKind, TextEdit, Ui, UiBuilder,
};
use maham_engine::{
    Command, Engine, FieldDef, FieldKind, FieldValue, Priority, Status, Task, TaskPatch,
};

use crate::fonts;
use crate::theme::{Tokens, CONTROL_HEIGHT, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

const AUTOSAVE_DELAY: Duration = Duration::from_millis(650);

#[derive(Default)]
pub struct EditorState {
    task_key: Option<String>,
    title: String,
    body: String,
    tags: Vec<String>,
    due_text: String,
    tag_input: String,
    dirty: bool,
    last_edit: Option<Instant>,
    last_saved: Option<Instant>,
    confirm_delete: bool,
    due_invalid: bool,
    title_error: bool,
    base: Option<Task>,
    field_drafts: BTreeMap<String, String>,
}

impl EditorState {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn load(&mut self, task: &Task) {
        self.task_key = Some(task.key());
        self.title = task.title.clone();
        self.body = task.body.clone();
        self.tags = task.tags.clone();
        self.due_text = task
            .due_date
            .map(|date| date.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        self.tag_input.clear();
        self.dirty = false;
        self.last_edit = None;
        self.last_saved = None;
        self.confirm_delete = false;
        self.due_invalid = false;
        self.title_error = false;
        self.base = Some(task.clone());
        self.field_drafts = task
            .fields
            .iter()
            .map(|(id, value)| (id.clone(), field_value_text(value)))
            .collect();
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
                self.last_saved = Some(Instant::now());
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
        match engine.execute(Command::UpdateTask {
            key: key.clone(),
            patch,
        }) {
            Ok(_) => {
                if let Some(task) = engine.task(&key) {
                    self.base = Some(task.clone());
                    self.tags = task.tags.clone();
                }
                true
            }
            Err(err) => {
                toast.error(format!("Could not update task: {err}"));
                false
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(task) = engine.selected_task().cloned() else {
            widgets::empty_inspector(ui, tokens);
            return;
        };
        if self.task_key.as_deref() != Some(task.key().as_str()) {
            self.load(&task);
        }

        egui::Panel::bottom("inspector-task-footer")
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
                self.show_save_state(ui, tokens, engine);
                ui.add_space(SPACE_2);
                self.show_footer(ui, tokens, engine, toast);
            });

        ui.add_space(26.0);
        self.show_header(ui, tokens, engine, toast, &task);
        ui.add_space(18.0);

        ui.horizontal_top(|ui| {
            // Reserve the rail exactly. Letting the rail's 28 px buttons
            // overflow a narrower remainder made the resizable panel request
            // a few extra pixels every pass, so it crept wider on each frame.
            ui.spacing_mut().item_spacing.x = 0.0;
            let rail_width = 36.0;
            let content_width = (ui.available_width() - rail_width).max(220.0);
            ui.allocate_ui_with_layout(
                vec2(content_width, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("inspector-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.show_task_meta(ui, tokens, &task);
                            ui.add_space(4.0);
                            self.show_title(ui, tokens);

                            ui.add_space(8.0);
                            self.show_status(ui, tokens, engine, toast);
                            ui.add_space(6.0);
                            self.show_assignees(ui, tokens);
                            ui.add_space(6.0);
                            self.show_due_date(ui, tokens, engine, toast);
                            ui.add_space(6.0);
                            self.show_priority(ui, tokens, engine, toast);
                            ui.add_space(6.0);
                            self.show_estimate(ui, tokens);
                            ui.add_space(6.0);
                            self.show_track_time(ui, tokens, toast);
                            ui.add_space(6.0);
                            self.show_tags(ui, tokens, engine, toast);
                            self.show_custom_fields(ui, tokens, engine, toast);

                            widgets::divider(ui, tokens);

                            self.show_notes(ui, tokens);
                            ui.add_space(SPACE_3);
                        });
                },
            );
            ui.allocate_ui_with_layout(
                vec2(rail_width, ui.available_height()),
                Layout::top_down(Align::Center),
                |ui| {
                    self.show_tools_rail(ui, tokens, toast);
                },
            );
        });
    }

    fn show_tools_rail(&mut self, ui: &mut Ui, tokens: &Tokens, toast: &mut ToastState) {
        let tools = [
            (Icon::Sliders, "Properties", true),
            (Icon::Doc, "Comments", false),
            (Icon::Chart, "Activity", false),
            (Icon::Grid, "Apps", false),
        ];
        for (icon, tip, active) in tools {
            let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            response
                .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, tip));
            if active || response.hovered() {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(6),
                    if active {
                        tokens.panel_alt
                    } else {
                        tokens.panel_hover
                    },
                );
            }
            widgets::paint_icon(
                ui.painter(),
                rect.shrink(7.0),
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
                    "Comments" => toast.info("Comments aren't part of Maham yet"),
                    "Activity" => toast.info("Activity isn't part of Maham yet"),
                    "Apps" => toast.info("Apps aren't part of Maham yet"),
                    _ => {}
                }
            }
            ui.add_space(4.0);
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
        let list = task.list.clone().unwrap_or_else(|| "Inbox".to_owned());
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(width, 52.0), Sense::hover());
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
                ui.add_space(2.0);
                let (mark, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                ui.painter()
                    .rect_filled(mark, CornerRadius::same(3), tokens.accent);
                ui.painter().text(
                    mark.center(),
                    Align2::CENTER_CENTER,
                    "M",
                    fonts::semibold(9.0),
                    tokens.on_accent,
                );
                ui.label(
                    RichText::new("/")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_faint),
                );
                let (folder, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                widgets::paint_icon(
                    ui.painter(),
                    folder,
                    Icon::Folder,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
                let mut chosen: Option<Option<String>> = None;
                ui.menu_button(
                    RichText::new(&list)
                        .font(fonts::semibold(13.0))
                        .color(tokens.text),
                    |ui| {
                        if ui.button("Inbox").clicked() {
                            chosen = Some(None);
                            ui.close();
                        }
                        for name in engine.lists().to_vec() {
                            if ui.button(&name).clicked() {
                                chosen = Some(Some(name.clone()));
                                ui.close();
                            }
                        }
                    },
                );
                if let Some(list) = chosen {
                    self.move_to_list(engine, toast, list);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close task panel", false)
                        .clicked()
                    {
                        let _ = engine.execute(Command::SelectTask { key: None });
                    }
                    ui.menu_button(
                        RichText::new("...")
                            .font(fonts::medium(13.0))
                            .color(tokens.text_muted),
                        |ui| {
                            if ui.button("Delete task").clicked() {
                                self.request_delete();
                                ui.close();
                            }
                            if ui.button("Close").clicked() {
                                let _ = engine.execute(Command::SelectTask { key: None });
                                ui.close();
                            }
                        },
                    );
                });
            },
        );
    }

    fn show_task_meta(&mut self, ui: &mut Ui, tokens: &Tokens, task: &Task) {
        ui.horizontal(|ui| {
            let (pill, response) = ui.allocate_exact_size(vec2(76.0, 28.0), Sense::click());
            ui.painter().rect(
                pill,
                CornerRadius::same(6),
                tokens.card,
                Stroke::new(1.0, tokens.border),
                StrokeKind::Inside,
            );
            let dot = pos2(pill.left() + 12.0, pill.center().y);
            ui.painter()
                .circle_stroke(dot, 4.0, Stroke::new(1.2, tokens.text_muted));
            ui.painter().text(
                pos2(pill.left() + 22.0, pill.center().y),
                Align2::LEFT_CENTER,
                "Task",
                fonts::medium(12.0),
                tokens.text,
            );
            let chevron = Rect::from_center_size(
                pos2(pill.right() - 11.0, pill.center().y),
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

            ui.add_space(10.0);
            let (code_icon, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            widgets::paint_icon(
                ui.painter(),
                code_icon,
                Icon::Tag,
                tokens.text_faint,
                Color32::TRANSPARENT,
            );
            ui.add(
                egui::Label::new(
                    RichText::new(format!("MAHAM-{:04}", short_code(task.key().as_str())))
                        .font(fonts::regular(11.5))
                        .color(tokens.text_muted),
                )
                .selectable(false),
            )
            .on_hover_text(task.relative_file_path());
        });
    }

    /// Opens the delete confirmation for the selected task. Used by the menu.
    pub fn request_delete(&mut self) {
        self.confirm_delete = true;
    }

    fn show_title(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let response = ui
            .add(
                TextEdit::singleline(&mut self.title)
                    .font(fonts::semibold(26.0))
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
            .map(|task| task.status)
            .unwrap_or(Status::Todo);
        let mut next = None;
        property_row(ui, tokens, Icon::Circle, "Status", |ui| {
            let response = value_pill(ui, tokens, current.label(), tokens.status_color(current));
            egui::Popup::menu(&response).show(|ui| {
                for status in Status::ALL {
                    if ui.button(status.label()).clicked() {
                        next = Some(status);
                        ui.close();
                    }
                }
            });
        });
        if let Some(status) = next {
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
            .unwrap_or(Priority::Medium);
        let mut next = None;
        property_row(ui, tokens, Icon::Flag, "Priority", |ui| {
            let response = value_pill(ui, tokens, current.label(), tokens.priority_color(current));
            egui::Popup::menu(&response).show(|ui| {
                for priority in Priority::ALL {
                    if ui.button(priority.label()).clicked() {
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

    fn show_assignees(&mut self, ui: &mut Ui, tokens: &Tokens) {
        property_row(ui, tokens, Icon::Users, "Assignees", |ui| {
            ui.add_space(7.0);
            ui.label(
                RichText::new("Empty")
                    .font(fonts::regular(13.0))
                    .color(tokens.text_faint),
            );
        });
    }

    fn show_estimate(&mut self, ui: &mut Ui, tokens: &Tokens) {
        property_row(ui, tokens, Icon::Clock, "Time estimate", |ui| {
            ui.add_space(7.0);
            ui.label(
                RichText::new("Empty")
                    .font(fonts::regular(13.0))
                    .color(tokens.text_faint),
            );
        });
    }

    fn show_track_time(&mut self, ui: &mut Ui, tokens: &Tokens, toast: &mut ToastState) {
        property_row(ui, tokens, Icon::Clock, "Track time", |ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(74.0, 28.0), Sense::click());
            ui.painter().rect(
                rect,
                CornerRadius::same(6),
                tokens.panel_alt,
                Stroke::NONE,
                StrokeKind::Inside,
            );
            ui.painter().circle_filled(
                pos2(rect.left() + 13.0, rect.center().y),
                4.0,
                tokens.text_muted,
            );
            ui.painter().text(
                pos2(rect.left() + 24.0, rect.center().y),
                Align2::LEFT_CENTER,
                "Start",
                fonts::regular(12.5),
                tokens.text_muted,
            );
            if response.clicked() {
                toast.info("Time tracking isn't part of Maham yet");
            }
        });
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

    fn show_due_date(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let invalid = self.due_invalid;
        property_row(ui, tokens, Icon::Calendar, "Dates", |ui| {
            let clear = !self.due_text.is_empty();
            let frame = if invalid {
                widgets::input_frame(tokens).stroke(Stroke::new(1.0, tokens.danger))
            } else {
                widgets::input_frame(tokens)
            };
            let inner = frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(22.0);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    widgets::paint_icon(
                        ui.painter(),
                        icon_rect,
                        Icon::Calendar,
                        if invalid {
                            tokens.danger
                        } else {
                            tokens.text_faint
                        },
                        tokens.panel_alt,
                    );

                    let clear_width = if clear { 24.0 } else { 0.0 };
                    let field_width = (ui.available_width() - clear_width - 8.0).max(56.0);
                    let response = ui
                        .add_sized(
                            [field_width, 18.0],
                            TextEdit::singleline(&mut self.due_text)
                                .font(fonts::regular(12.5))
                                .text_color(tokens.text)
                                .hint_text("YYYY-MM-DD")
                                .frame(Frame::NONE)
                                .margin(Margin::ZERO)
                                .desired_width(field_width)
                                .id_salt("editor-due"),
                        )
                        .accessible_name("Due date");
                    if response.changed() {
                        self.apply_due_text(engine, toast);
                    }

                    if clear {
                        let (rect, clear_response) =
                            ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                        if clear_response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(4),
                                tokens.panel_hover,
                            );
                        }
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "×",
                            fonts::medium(12.0),
                            tokens.text_faint,
                        );
                        if clear_response.clicked() {
                            self.due_text.clear();
                            self.due_invalid = false;
                            self.dispatch_meta_patch(
                                engine,
                                toast,
                                TaskPatch {
                                    due_date: Some(None),
                                    ..Default::default()
                                },
                            );
                        }
                    }
                    response
                })
                .inner
            });
            if inner.inner.has_focus() {
                widgets::paint_focus_ring(ui, tokens, inner.response.rect);
            }
            if invalid {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new("Use a date like 2026-12-01.")
                        .font(fonts::regular(11.0))
                        .color(tokens.danger),
                );
            }
        });
    }

    fn show_tags(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        property_row(ui, tokens, Icon::Tag, "Tags", |ui| {
            if !self.tags.is_empty() {
                let tags = self.tags.clone();
                ui.horizontal_wrapped(|ui| {
                    for tag in tags {
                        if removable_tag(ui, tokens, &tag) {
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
                    }
                });
                ui.add_space(SPACE_2);
            }

            let frame = widgets::input_frame(tokens);
            let inner = frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(22.0);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (plus_rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    widgets::paint_icon(
                        ui.painter(),
                        plus_rect,
                        Icon::Plus,
                        tokens.text_faint,
                        tokens.panel_alt,
                    );
                    let response = ui
                        .add(
                            TextEdit::singleline(&mut self.tag_input)
                                .font(fonts::regular(12.5))
                                .text_color(tokens.text)
                                .hint_text("Add a tag and press Enter")
                                .frame(Frame::NONE)
                                .margin(Margin::ZERO)
                                .desired_width(f32::INFINITY)
                                .id_salt("editor-tag-input"),
                        )
                        .accessible_name("Add a tag");
                    let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if enter && (response.has_focus() || response.lost_focus()) {
                        self.add_tag(engine, toast);
                    }
                    response
                })
                .inner
            });
            if inner.inner.has_focus() {
                widgets::paint_focus_ring(ui, tokens, inner.response.rect);
            }
        });
    }

    fn show_custom_fields(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let fields = engine.fields().to_vec();
        if fields.is_empty() {
            return;
        }

        ui.add_space(SPACE_4);
        ui.horizontal(|ui| {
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
            let icon = match field.kind {
                FieldKind::Text => Icon::List,
                FieldKind::Number => Icon::Grid,
                FieldKind::Date => Icon::Calendar,
                FieldKind::Select => Icon::Tag,
                FieldKind::Checkbox => Icon::CheckCircle,
            };
            property_row(ui, tokens, icon, &field.name, |ui| match field.kind {
                FieldKind::Text | FieldKind::Number | FieldKind::Date => {
                    let hint = match field.kind {
                        FieldKind::Number => "Number",
                        FieldKind::Date => "YYYY-MM-DD",
                        _ => "Value",
                    };
                    let response = {
                        let draft = self.field_drafts.entry(field.id.clone()).or_default();
                        ui.add(
                            TextEdit::singleline(draft)
                                .font(fonts::regular(12.5))
                                .hint_text(hint)
                                .desired_width(f32::INFINITY)
                                .id_salt(("editor-field", &field.id)),
                        )
                    };
                    let commit = response.lost_focus()
                        || (response.has_focus()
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
                FieldKind::Select => {
                    let current = self
                        .base
                        .as_ref()
                        .and_then(|task| task.field(&field.id))
                        .and_then(FieldValue::as_text)
                        .map(str::to_owned);
                    let mut chosen: Option<Option<String>> = None;
                    let response = if let Some(text) = &current {
                        value_pill(ui, tokens, text, crate::table::option_color(text))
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
                        for option in &field.options {
                            if ui.button(option).clicked() {
                                chosen = Some(Some(option.clone()));
                                ui.close();
                            }
                        }
                        if current.is_some() {
                            ui.separator();
                            if ui.button("Clear").clicked() {
                                chosen = Some(None);
                                ui.close();
                            }
                        }
                    });
                    if let Some(value) = chosen {
                        self.dispatch_field(engine, toast, &field.id, value.map(FieldValue::Text));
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
        match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            Ok(date) => {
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
            Err(_) => {
                self.due_invalid = true;
            }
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

    fn show_notes(&mut self, ui: &mut Ui, tokens: &Tokens) {
        ui.label(
            RichText::new("Description")
                .font(fonts::semibold(13.5))
                .color(tokens.text),
        );
        ui.add_space(SPACE_2);

        let inner = Frame::NONE.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                TextEdit::multiline(&mut self.body)
                    .font(fonts::regular(13.5))
                    .text_color(tokens.text)
                    .hint_text("Add description…")
                    .frame(Frame::NONE)
                    .margin(Margin::ZERO)
                    .desired_width(f32::INFINITY)
                    .desired_rows(5)
                    .id_salt("editor-body"),
            )
            .accessible_name("Description")
        });
        if inner.inner.changed() {
            self.mark_edited();
        }
    }

    fn show_save_state(&mut self, ui: &mut Ui, tokens: &Tokens, engine: &Engine) {
        let (text, color) = if self.dirty {
            ("Unsaved changes", tokens.warning)
        } else if self.last_saved.is_some() {
            ("Saved", tokens.success)
        } else {
            ("Autosave on", tokens.text_faint)
        };
        ui.horizontal(|ui| {
            let saved_due = engine.selected_task().and_then(|task| task.due_date);
            let hint = match saved_due {
                Some(date) => format!("Due {}", date.format("%b %-d, %Y")),
                None => "No due date".to_owned(),
            };
            ui.label(
                RichText::new(hint)
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(text).font(fonts::medium(11.0)).color(color));
                let (dot, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 2.5, color);
            });
        });
    }

    fn show_footer(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        if self.confirm_delete {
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
                                    toast.success("Task deleted");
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
            return;
        }

        ui.horizontal(|ui| {
            let created = engine
                .selected_task()
                .map(|task| {
                    task.created_at
                        .with_timezone(&chrono::Local)
                        .format("%b %-d, %Y")
                        .to_string()
                })
                .unwrap_or_default();
            ui.label(
                RichText::new(format!("Created {created}"))
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, tokens, "Delete", ButtonStyle::Danger, false)
                    .on_hover_text("Delete this task")
                    .clicked()
                {
                    self.confirm_delete = true;
                }
            });
        });
    }
}

/// A row with a fixed label column and a control column, used by the inspector.
fn property_row(ui: &mut Ui, tokens: &Tokens, icon: Icon, label: &str, add: impl FnOnce(&mut Ui)) {
    const LABEL_WIDTH: f32 = 132.0;
    const GAP: f32 = 16.0;
    let control_width = (ui.available_width() - LABEL_WIDTH - GAP).max(120.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (label_rect, _) =
            ui.allocate_exact_size(vec2(LABEL_WIDTH, CONTROL_HEIGHT), Sense::hover());
        let icon_rect = Rect::from_center_size(
            pos2(label_rect.left() + 8.0, label_rect.center().y),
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
            pos2(label_rect.left() + 27.0, label_rect.center().y),
            Align2::LEFT_CENTER,
            label,
            fonts::regular(13.0),
            tokens.text_muted,
        );
        ui.add_space(GAP);
        ui.vertical(|ui| {
            ui.set_width(control_width);
            add(ui);
        });
    });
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

fn short_code(key: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for byte in key.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    hash % 10_000
}

/// A `#tag` pill with a separate remove affordance.
fn removable_tag(ui: &mut Ui, tokens: &Tokens, tag: &str) -> bool {
    let label = format!("#{tag}");
    let galley =
        ui.painter()
            .layout_no_wrap(label, fonts::medium(10.5), egui::Color32::PLACEHOLDER);
    let size = egui::vec2(galley.size().x + 34.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(RADIUS_SM),
        if hovered {
            tokens.danger_soft
        } else {
            tokens.panel_alt
        },
        Stroke::new(
            1.0,
            if hovered {
                tokens.danger_border
            } else {
                tokens.border
            },
        ),
        StrokeKind::Inside,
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

fn field_value_text(value: &FieldValue) -> String {
    match value {
        FieldValue::Text(value) => value.clone(),
        FieldValue::Number(value) => {
            if value.fract() == 0.0 && value.abs() < 1e15 {
                format!("{}", *value as i64)
            } else {
                value.to_string()
            }
        }
        FieldValue::Bool(value) => value.to_string(),
    }
}

fn parse_field_input(field: &FieldDef, raw: &str) -> Result<Option<FieldValue>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    match field.kind {
        FieldKind::Text => Ok(Some(FieldValue::Text(raw.to_owned()))),
        FieldKind::Number => {
            let number = raw
                .parse::<f64>()
                .map_err(|_| format!("'{}' needs a number.", field.name))?;
            if !number.is_finite() {
                return Err(format!("'{}' needs a finite number.", field.name));
            }
            Ok(Some(FieldValue::Number(number)))
        }
        FieldKind::Date => {
            NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                .map_err(|_| format!("'{}' needs a date like 2026-12-01.", field.name))?;
            Ok(Some(FieldValue::Text(raw.to_owned())))
        }
        FieldKind::Select | FieldKind::Checkbox => Ok(None),
    }
}
