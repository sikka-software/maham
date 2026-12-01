//! The right-hand inspector / Markdown editor.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use egui::{
    pos2, vec2, Align, Align2, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, Stroke,
    StrokeKind, TextEdit, Ui,
};
use maham_engine::{
    Command, Engine, FieldDef, FieldKind, FieldValue, Priority, Status, Task, TaskPatch,
};

use crate::fonts;
use crate::theme::{
    Tokens, CONTROL_HEIGHT, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_5,
};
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

        egui::ScrollArea::vertical()
            .id_salt("inspector-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.show_header(ui, tokens, engine);
                ui.add_space(SPACE_3);
                self.show_title(ui, tokens);
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(task.relative_file_path())
                        .font(fonts::mono(11.0))
                        .color(tokens.text_faint),
                );

                ui.add_space(SPACE_5);
                self.show_status(ui, tokens, engine, toast);
                ui.add_space(SPACE_4);
                self.show_priority(ui, tokens, engine, toast);
                ui.add_space(SPACE_4);
                self.show_list(ui, tokens, engine, toast);
                ui.add_space(SPACE_4);
                self.show_due_date(ui, tokens, engine, toast);
                ui.add_space(SPACE_4);
                self.show_tags(ui, tokens, engine, toast);
                self.show_custom_fields(ui, tokens, engine, toast);

                widgets::divider(ui, tokens);

                self.show_notes(ui, tokens);
                ui.add_space(SPACE_3);
            });
    }

    fn show_header(&mut self, ui: &mut Ui, tokens: &Tokens, engine: &mut Engine) {
        ui.horizontal(|ui| {
            widgets::section_label(ui, tokens, "Task");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, tokens, Icon::Close, "Close inspector", false).clicked()
                {
                    let _ = engine.execute(Command::SelectTask { key: None });
                }
            });
        });
    }

    fn show_title(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let response = ui.add(
            TextEdit::singleline(&mut self.title)
                .font(fonts::semibold(22.0))
                .text_color(tokens.text)
                .hint_text("Untitled task")
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .desired_width(f32::INFINITY)
                .id_salt("editor-title"),
        );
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
        let selected = self
            .base
            .as_ref()
            .and_then(|task| Status::ALL.iter().position(|status| *status == task.status));
        let options: Vec<(&str, Option<egui::Color32>)> = Status::ALL
            .iter()
            .map(|status| (status.label(), Some(tokens.status_color(*status))))
            .collect();
        let mut next = None;
        property_row(ui, tokens, Icon::Circle, "Status", |ui| {
            next = widgets::segmented(ui, tokens, "status", &options, selected);
        });
        if let Some(index) = next {
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    status: Some(Status::ALL[index]),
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
        let selected = self.base.as_ref().and_then(|task| {
            Priority::ALL
                .iter()
                .position(|priority| *priority == task.priority)
        });
        let options: Vec<(&str, Option<egui::Color32>)> = Priority::ALL
            .iter()
            .map(|priority| (priority.label(), Some(tokens.priority_color(*priority))))
            .collect();
        let mut next = None;
        property_row(ui, tokens, Icon::Flag, "Priority", |ui| {
            next = widgets::segmented(ui, tokens, "priority", &options, selected);
        });
        if let Some(index) = next {
            self.dispatch_meta_patch(
                engine,
                toast,
                TaskPatch {
                    priority: Some(Priority::ALL[index]),
                    ..Default::default()
                },
            );
        }
    }

    fn show_list(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let current = self.base.as_ref().and_then(|task| task.list.clone());
        let lists = engine.lists().to_vec();
        let mut chosen: Option<Option<String>> = None;
        property_row(ui, tokens, Icon::Folder, "List", |ui| {
            ui.horizontal_wrapped(|ui| {
                if widgets::selectable_pill(
                    ui,
                    tokens,
                    "Inbox",
                    current.is_none(),
                    tokens.text_faint,
                )
                .clicked()
                    && current.is_some()
                {
                    chosen = Some(None);
                }
                for name in &lists {
                    let selected = current.as_deref() == Some(name.as_str());
                    if widgets::selectable_pill(ui, tokens, name, selected, tokens.accent).clicked()
                        && !selected
                    {
                        chosen = Some(Some(name.clone()));
                    }
                }
            });
        });
        if let Some(list) = chosen {
            self.move_to_list(engine, toast, list);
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

    fn show_due_date(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let invalid = self.due_invalid;
        property_row(ui, tokens, Icon::Calendar, "Due date", |ui| {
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
                    let response = ui.add_sized(
                        [field_width, 18.0],
                        TextEdit::singleline(&mut self.due_text)
                            .font(fonts::regular(12.5))
                            .text_color(tokens.text)
                            .hint_text("YYYY-MM-DD")
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .desired_width(field_width)
                            .id_salt("editor-due"),
                    );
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
                    let response = ui.add(
                        TextEdit::singleline(&mut self.tag_input)
                            .font(fonts::regular(12.5))
                            .text_color(tokens.text)
                            .hint_text("Add a tag and press Enter")
                            .frame(Frame::NONE)
                            .margin(Margin::ZERO)
                            .desired_width(f32::INFINITY)
                            .id_salt("editor-tag-input"),
                    );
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
        widgets::section_label(ui, tokens, "Fields");
        ui.add_space(SPACE_2);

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
                    ui.horizontal_wrapped(|ui| {
                        for option in &field.options {
                            let selected = current.as_deref() == Some(option.as_str());
                            if widgets::selectable_pill(ui, tokens, option, selected, tokens.accent)
                                .clicked()
                                && !selected
                            {
                                chosen = Some(Some(option.clone()));
                            }
                        }
                        if current.is_some()
                            && ui
                                .add(
                                    egui::Label::new(
                                        RichText::new("Clear")
                                            .font(fonts::regular(10.0))
                                            .color(tokens.text_faint),
                                    )
                                    .sense(Sense::click()),
                                )
                                .clicked()
                        {
                            chosen = Some(None);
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
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Notes")
                    .font(fonts::semibold(13.5))
                    .color(tokens.text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new("Markdown")
                        .font(fonts::medium(10.5))
                        .color(tokens.text_faint),
                );
            });
        });
        ui.add_space(SPACE_2);

        let frame = Frame::NONE
            .fill(tokens.panel_alt)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(RADIUS_SM))
            .inner_margin(Margin::same(10));
        let inner = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                TextEdit::multiline(&mut self.body)
                    .font(fonts::mono(12.5))
                    .text_color(tokens.text)
                    .hint_text("Notes, links, or a checklist…")
                    .frame(Frame::NONE)
                    .margin(Margin::ZERO)
                    .desired_width(f32::INFINITY)
                    .desired_rows(4)
                    .id_salt("editor-body"),
            )
        });
        if inner.inner.has_focus() {
            widgets::paint_focus_ring(ui, tokens, inner.response.rect);
        }
        if inner.inner.changed() {
            self.mark_edited();
        }
        let words = self.body.split_whitespace().count();
        ui.add_space(SPACE_2);
        ui.label(
            RichText::new(format!(
                "{words} {} · Markdown",
                if words == 1 { "word" } else { "words" }
            ))
            .font(fonts::regular(10.5))
            .color(tokens.text_faint),
        );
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
    const LABEL_WIDTH: f32 = 82.0;
    const GAP: f32 = 12.0;
    let control_width = (ui.available_width() - LABEL_WIDTH - GAP).max(120.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (label_rect, _) =
            ui.allocate_exact_size(vec2(LABEL_WIDTH, CONTROL_HEIGHT), Sense::hover());
        let icon_rect = Rect::from_center_size(
            pos2(label_rect.left() + 7.0, label_rect.center().y),
            vec2(13.0, 13.0),
        );
        widgets::paint_icon(
            ui.painter(),
            icon_rect,
            icon,
            tokens.text_faint,
            tokens.panel,
        );
        ui.painter().text(
            pos2(label_rect.left() + 22.0, label_rect.center().y),
            Align2::LEFT_CENTER,
            label,
            fonts::medium(11.5),
            tokens.text_muted,
        );
        ui.add_space(GAP);
        ui.vertical(|ui| {
            ui.set_width(control_width);
            add(ui);
        });
    });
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
