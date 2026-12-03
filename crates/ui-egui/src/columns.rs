//! Column customization, field definitions, and inline cell editing.

use chrono::NaiveDate;
use egui::{
    pos2, vec2, Align, Align2, ComboBox, CornerRadius, Frame, Id, Key, Label, Layout, Margin,
    RichText, TextEdit, Ui,
};
use maham_engine::{
    field_id_from_column, format_duration, parse_duration, ColumnConfig, Engine, FieldDef,
    FieldKind, FieldValue, Priority, Status, TaskPatch, WorkspaceConfig, COL_ASSIGNEE,
    COL_CREATED_AT, COL_DUE_DATE, COL_LIST, COL_PRIORITY, COL_STATUS, COL_TAGS, COL_TIME_ESTIMATE,
    COL_TITLE,
};

use crate::fonts;
use crate::table;
use crate::theme::{Tokens, RADIUS_MD, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3};
use crate::widgets::{self, ButtonStyle, Icon};

// ---------------------------------------------------------------------------
// Column manager

#[derive(Debug, Clone)]
struct FieldEdit {
    id: String,
    name: String,
    kind: FieldKind,
    options: String,
}

#[derive(Debug, Default)]
pub struct ColumnManagerState {
    open: bool,
    new_name: String,
    new_kind: FieldKind,
    new_options: String,
    editing: Option<FieldEdit>,
    delete_confirm: Option<String>,
}

impl ColumnManagerState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
        self.editing = None;
        self.delete_confirm = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.editing = None;
        self.delete_confirm = None;
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open();
        }
    }

    pub fn edit_field(&mut self, config: &WorkspaceConfig, id: &str) {
        let Some(field) = config.field(id) else {
            return;
        };
        self.open = true;
        self.delete_confirm = None;
        self.editing = Some(FieldEdit {
            id: field.id.clone(),
            name: field.name.clone(),
            kind: field.kind,
            options: field.options.join(", "),
        });
    }

    pub fn confirm_delete(&mut self, id: &str) {
        self.open = true;
        self.editing = None;
        self.delete_confirm = Some(id.to_owned());
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        config: &WorkspaceConfig,
    ) -> Option<ColumnManagerAction> {
        if !self.open {
            return None;
        }

        let mut action = None;
        let mut close = false;
        egui::Window::new("customize-view")
            .id(Id::unique("maham-customize-view"))
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .fixed_size(vec2(376.0, 560.0))
            .anchor(Align2::RIGHT_TOP, vec2(-16.0, 60.0))
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(egui::Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(348.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Customize view")
                                    .font(fonts::semibold(14.0))
                                    .color(tokens.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button(
                                    ui,
                                    tokens,
                                    Icon::Close,
                                    "Close",
                                    false,
                                )
                                .clicked()
                                {
                                    close = true;
                                }
                            });
                        });
                        ui.label(
                            RichText::new("Choose the columns shown in the list view.")
                                .font(fonts::regular(11.0))
                                .color(tokens.text_faint),
                        );
                        ui.add_space(SPACE_3);
                        ui.separator();
                        ui.add_space(SPACE_2);

                        egui::ScrollArea::vertical()
                            .id_salt("column-manager-scroll")
                            .auto_shrink([false, false])
                            .max_height(330.0)
                            .show(ui, |ui| {
                                let mut columns = config.columns.clone();
                                let mut changed = false;
                                let mut index = 0;
                                while index < columns.len() {
                                    let mut column = columns[index].clone();
                                    let field = field_id_from_column(&column.id)
                                        .and_then(|id| config.field(id));
                                    let title = table::column_title(&column.id, field);
                                    let is_title = column.id == COL_TITLE;

                                    ui.horizontal(|ui| {
                                        let mut visible = column.visible;
                                        let toggle = ui.add_enabled(
                                            !is_title,
                                            egui::Checkbox::new(&mut visible, ""),
                                        );
                                        let toggle = toggle
                                            .accessible_name(format!("Show {title} column"));
                                        if toggle.changed() {
                                            column.visible = visible;
                                            columns[index].visible = visible;
                                            changed = true;
                                        }

                                        let label = ui.add(
                                            Label::new(
                                                RichText::new(&title)
                                                    .font(fonts::medium(11.5))
                                                    .color(tokens.text),
                                            )
                                            .truncate(),
                                        );
                                        if let Some(field) = field {
                                            label.on_hover_text(format!(
                                                "{} - {}",
                                                field.kind.label(),
                                                column.id
                                            ));
                                        }

                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if !is_title
                                                    && ui
                                                        .small_button("v")
                                                        .on_hover_text("Move down")
                                                        .clicked()
                                                {
                                                    let target = (index + 1).min(columns.len() - 1);
                                                    columns.swap(index, target);
                                                    changed = true;
                                                }
                                                if index > 0
                                                    && ui
                                                        .small_button("^")
                                                        .on_hover_text("Move up")
                                                        .clicked()
                                                {
                                                    columns.swap(index, index - 1);
                                                    changed = true;
                                                }
                                                if let Some(field) = field {
                                                    if ui
                                                        .small_button("x")
                                                        .on_hover_text("Delete field")
                                                        .clicked()
                                                    {
                                                        self.delete_confirm =
                                                            Some(field.id.clone());
                                                    }
                                                    if ui
                                                        .small_button("Edit")
                                                        .on_hover_text("Edit field")
                                                        .clicked()
                                                    {
                                                        self.editing = Some(FieldEdit {
                                                            id: field.id.clone(),
                                                            name: field.name.clone(),
                                                            kind: field.kind,
                                                            options: field.options.join(", "),
                                                        });
                                                    }
                                                }
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{:.0}px",
                                                        column.width
                                                    ))
                                                    .font(fonts::regular(9.5))
                                                    .color(tokens.text_faint),
                                                );
                                            },
                                        );
                                    });
                                    index += 1;
                                }
                                if changed {
                                    action = Some(ColumnManagerAction::SetColumns(columns));
                                }
                            });

                        ui.add_space(SPACE_2);
                        if let Some(field_id) = self.delete_confirm.clone() {
                            let field_name = config
                                .field(&field_id)
                                .map(|field| field.name.clone())
                                .unwrap_or_else(|| "this field".to_owned());
                            Frame::NONE
                                .fill(tokens.danger_soft)
                                .stroke(egui::Stroke::new(1.0, tokens.danger_border))
                                .corner_radius(CornerRadius::same(RADIUS_SM))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Delete \"{field_name}\"? Values are removed from every task."
                                        ))
                                        .font(fonts::regular(10.5))
                                        .color(tokens.text),
                                    );
                                    ui.horizontal(|ui| {
                                        if ui.small_button("Delete").clicked() {
                                            action = Some(ColumnManagerAction::DeleteField(
                                                field_id.clone(),
                                            ));
                                            self.delete_confirm = None;
                                        }
                                        if ui.small_button("Cancel").clicked() {
                                            self.delete_confirm = None;
                                        }
                                    });
                                });
                            ui.add_space(SPACE_2);
                        }

                        if let Some(editing) = self.editing.clone() {
                            ui.separator();
                            ui.add_space(SPACE_2);
                            ui.label(
                                RichText::new("Edit field")
                                    .font(fonts::medium(11.5))
                                    .color(tokens.text),
                            );
                            ui.add_space(SPACE_1);
                            let name_response = ui.add(
                                TextEdit::singleline(&mut self.editing.as_mut().unwrap().name)
                                    .hint_text("Field name")
                                    .desired_width(f32::INFINITY),
                            );
                            if name_response.clicked() {
                                name_response.request_focus();
                            }
                            ui.add_space(SPACE_1);
                            ComboBox::from_id_salt("edit-field-kind")
                                .selected_text(editing.kind.label())
                                .show_ui(ui, |ui| {
                                    for kind in FieldKind::ALL {
                                        if ui
                                            .selectable_label(editing.kind == kind, kind.label())
                                            .clicked()
                                        {
                                            self.editing.as_mut().unwrap().kind = kind;
                                        }
                                    }
                                });
                            if editing.kind == FieldKind::Select {
                                ui.add_space(SPACE_1);
                                ui.add(
                                    TextEdit::singleline(
                                        &mut self.editing.as_mut().unwrap().options,
                                    )
                                    .hint_text("Options, comma separated")
                                    .desired_width(f32::INFINITY),
                                );
                            }
                            ui.horizontal(|ui| {
                                if widgets::button(
                                    ui,
                                    tokens,
                                    "Save field",
                                    ButtonStyle::Primary,
                                    false,
                                )
                                .clicked()
                                {
                                    let editing = self.editing.clone().unwrap();
                                    action = Some(ColumnManagerAction::UpdateField {
                                        id: editing.id,
                                        name: self.editing.as_ref().unwrap().name.clone(),
                                        kind: self.editing.as_ref().unwrap().kind,
                                        options: split_options(
                                            &self.editing.as_ref().unwrap().options,
                                        ),
                                    });
                                    self.editing = None;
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
                                    self.editing = None;
                                }
                            });
                            ui.add_space(SPACE_2);
                        }

                        ui.separator();
                        ui.add_space(SPACE_3);
                        ui.label(
                            RichText::new("Add a field")
                                .font(fonts::medium(11.5))
                                .color(tokens.text),
                        );
                        ui.add_space(SPACE_1);
                        let new_name_response = ui.add(
                            TextEdit::singleline(&mut self.new_name)
                                .hint_text("Field name")
                                .desired_width(f32::INFINITY),
                        );
                        if new_name_response.clicked() {
                            new_name_response.request_focus();
                        }
                        ui.add_space(SPACE_1);
                        ui.horizontal(|ui| {
                            ComboBox::from_id_salt("new-field-kind")
                                .selected_text(self.new_kind.label())
                                .show_ui(ui, |ui| {
                                    for kind in FieldKind::ALL {
                                        if ui
                                            .selectable_label(self.new_kind == kind, kind.label())
                                            .clicked()
                                        {
                                            self.new_kind = kind;
                                        }
                                    }
                                });
                            if self.new_kind == FieldKind::Select {
                                ui.add(
                                    TextEdit::singleline(&mut self.new_options)
                                        .hint_text("Options, comma separated")
                                        .desired_width(170.0),
                                );
                            }
                        });
                        ui.add_space(SPACE_2);
                        let submit = (new_name_response.has_focus()
                            || new_name_response.lost_focus())
                            && ui.input(|input| input.key_pressed(egui::Key::Enter));
                        let add_clicked = widgets::button(
                            ui,
                            tokens,
                            "Add field",
                            ButtonStyle::Primary,
                            true,
                        )
                        .clicked();
                        if (add_clicked || submit) && !self.new_name.trim().is_empty() {
                            action = Some(ColumnManagerAction::AddField {
                                name: self.new_name.trim().to_owned(),
                                kind: self.new_kind,
                                options: split_options(&self.new_options),
                            });
                            self.new_name.clear();
                            self.new_options.clear();
                        }
                        ui.add_space(SPACE_2);
                        ui.label(
                            RichText::new("Saved to tasks/.maham.yaml")
                                .font(fonts::regular(9.5))
                                .color(tokens.text_faint),
                        );
                    });
            });

        if close {
            self.close();
            return Some(ColumnManagerAction::Close);
        }
        action
    }
}

pub enum ColumnManagerAction {
    Close,
    SetColumns(Vec<ColumnConfig>),
    AddField {
        name: String,
        kind: FieldKind,
        options: Vec<String>,
    },
    UpdateField {
        id: String,
        name: String,
        kind: FieldKind,
        options: Vec<String>,
    },
    DeleteField(String),
}

fn split_options(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|option| option.trim().to_owned())
        .filter(|option| !option.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------
// Inline cell editor

#[derive(Debug, Clone)]
pub struct CellEditorState {
    key: String,
    column: String,
    pos: egui::Pos2,
    draft: String,
    error: Option<String>,
    focus: bool,
}

impl CellEditorState {
    pub fn open(engine: &Engine, request: &table::CellEditRequest) -> Option<Self> {
        let task = engine.task(&request.key)?;
        let field = field_id_from_column(&request.column).and_then(|id| engine.config().field(id));
        let draft = match request.column.as_str() {
            COL_TITLE => task.title.clone(),
            COL_DUE_DATE => task
                .due_date
                .map(|date| date.format("%Y-%m-%d").to_string())
                .unwrap_or_default(),
            COL_TAGS => task.tags.join(", "),
            COL_ASSIGNEE => task.assignees.join(", "),
            COL_LIST => task.list.clone().unwrap_or_default(),
            COL_TIME_ESTIMATE => task.time_estimate.map(format_duration).unwrap_or_default(),
            COL_STATUS | COL_PRIORITY | COL_CREATED_AT => String::new(),
            _ => match field {
                Some(field) => field_value_text(task, field),
                None => String::new(),
            },
        };

        Some(Self {
            key: request.key.clone(),
            column: request.column.clone(),
            pos: pos2(request.rect.left(), request.rect.bottom() + 4.0),
            draft,
            error: None,
            focus: true,
        })
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &Engine,
    ) -> Option<CellEditorAction> {
        if ctx.input(|input| input.key_pressed(Key::Escape)) {
            return Some(CellEditorAction::Close);
        }

        let field = field_id_from_column(&self.column)
            .and_then(|id| engine.config().field(id))
            .cloned();
        let title = table::column_title(&self.column, field.as_ref());
        let screen = ctx.content_rect();
        let pos = pos2(
            self.pos.x.min(screen.right() - 336.0).max(8.0),
            self.pos.y.min(screen.bottom() - 260.0).max(8.0),
        );

        let mut action = None;
        let mut close = false;
        let focus_editor = self.focus;
        self.focus = false;
        egui::Window::new("cell-editor")
            .id(Id::unique(("maham-cell-editor", &self.key, &self.column)))
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .fixed_pos(pos)
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(egui::Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Edit {title}"))
                                    .font(fonts::semibold(12.5))
                                    .color(tokens.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button(ui, tokens, Icon::Close, "Close", false)
                                    .clicked()
                                {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(SPACE_3);

                        match self.column.as_str() {
                            COL_STATUS => {
                                action = self.status_editor(ui, tokens);
                            }
                            COL_PRIORITY => {
                                action = self.priority_editor(ui, tokens);
                            }
                            COL_TITLE => {
                                self.text_input(ui, "Task name");
                                action = match self.buttons(ui, tokens) {
                                    EditorButtons::Save => Some(CellEditorAction::UpdateTask {
                                        key: self.key.clone(),
                                        patch: TaskPatch {
                                            title: Some(self.draft.clone()),
                                            ..Default::default()
                                        },
                                    }),
                                    EditorButtons::Cancel => Some(CellEditorAction::Close),
                                    EditorButtons::None => None,
                                };
                            }
                            COL_TIME_ESTIMATE => {
                                let field = self
                                    .text_input(ui, "2h 30m")
                                    .accessible_name("Time estimate");
                                if focus_editor {
                                    field.request_focus();
                                }
                                ui.label(
                                    RichText::new("Use 2h 30m, 90m, 1.5h, or 1:30.")
                                        .font(fonts::regular(9.5))
                                        .color(tokens.text_faint),
                                );
                                if let Some(error) = &self.error {
                                    ui.label(
                                        RichText::new(error)
                                            .font(fonts::regular(10.0))
                                            .color(tokens.danger),
                                    );
                                }
                                action = match self.buttons(ui, tokens) {
                                    EditorButtons::Save => match parse_estimate(&self.draft) {
                                        Some(value) => Some(CellEditorAction::UpdateTask {
                                            key: self.key.clone(),
                                            patch: TaskPatch {
                                                time_estimate: Some(value),
                                                ..Default::default()
                                            },
                                        }),
                                        None => {
                                            self.error =
                                                Some("Enter a duration like 2h 30m.".to_owned());
                                            None
                                        }
                                    },
                                    EditorButtons::Cancel => Some(CellEditorAction::Close),
                                    EditorButtons::None => None,
                                };
                            }
                            COL_DUE_DATE => {
                                self.text_input(ui, "YYYY-MM-DD");
                                ui.label(
                                    RichText::new("Use YYYY-MM-DD; leave empty to clear.")
                                        .font(fonts::regular(9.5))
                                        .color(tokens.text_faint),
                                );
                                action = self.due_editor(ui, tokens);
                            }
                            COL_TAGS => {
                                self.text_input(ui, "design, launch, q4");
                                action = match self.buttons(ui, tokens) {
                                    EditorButtons::Save => Some(CellEditorAction::UpdateTask {
                                        key: self.key.clone(),
                                        patch: TaskPatch {
                                            tags: Some(
                                                self.draft
                                                    .split(',')
                                                    .map(str::trim)
                                                    .filter(|tag| !tag.is_empty())
                                                    .map(str::to_owned)
                                                    .collect(),
                                            ),
                                            ..Default::default()
                                        },
                                    }),
                                    EditorButtons::Cancel => Some(CellEditorAction::Close),
                                    EditorButtons::None => None,
                                };
                            }
                            COL_ASSIGNEE => {
                                self.text_input(ui, "Zakher, Layla");
                                action = match self.buttons(ui, tokens) {
                                    EditorButtons::Save => Some(CellEditorAction::UpdateTask {
                                        key: self.key.clone(),
                                        patch: TaskPatch {
                                            assignees: Some(
                                                self.draft
                                                    .split(',')
                                                    .map(str::trim)
                                                    .filter(|person| !person.is_empty())
                                                    .map(str::to_owned)
                                                    .collect(),
                                            ),
                                            ..Default::default()
                                        },
                                    }),
                                    EditorButtons::Cancel => Some(CellEditorAction::Close),
                                    EditorButtons::None => None,
                                };
                            }
                            COL_LIST => {
                                action = self.list_editor(ui, tokens, engine);
                            }
                            COL_CREATED_AT => {
                                ui.label(
                                    RichText::new("Created date is read-only.")
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_muted),
                                );
                            }
                            _ => {
                                if let Some(field) = field {
                                    action = self.field_editor(ui, tokens, &field);
                                }
                            }
                        }

                        if let Some(error) = &self.error {
                            ui.add_space(SPACE_2);
                            ui.label(
                                RichText::new(error)
                                    .font(fonts::regular(10.0))
                                    .color(tokens.danger),
                            );
                        }
                    });
            });

        if close {
            return Some(CellEditorAction::Close);
        }
        action
    }

    fn status_editor(&mut self, ui: &mut Ui, tokens: &Tokens) -> Option<CellEditorAction> {
        for status in Status::ALL {
            let response = ui
                .horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(dot.center(), 3.5, tokens.status_color(status));
                    ui.add_space(4.0);
                    ui.selectable_label(false, status.label())
                })
                .inner;
            if response.clicked() {
                return Some(CellEditorAction::UpdateTask {
                    key: self.key.clone(),
                    patch: TaskPatch {
                        status: Some(status),
                        ..Default::default()
                    },
                });
            }
        }
        None
    }

    fn priority_editor(&mut self, ui: &mut Ui, tokens: &Tokens) -> Option<CellEditorAction> {
        for priority in Priority::ALL {
            let response = ui
                .horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(dot.center(), 3.5, tokens.priority_color(priority));
                    ui.add_space(4.0);
                    ui.selectable_label(false, priority.label())
                })
                .inner;
            if response.clicked() {
                return Some(CellEditorAction::UpdateTask {
                    key: self.key.clone(),
                    patch: TaskPatch {
                        priority: Some(priority),
                        ..Default::default()
                    },
                });
            }
        }
        None
    }

    fn due_editor(&mut self, ui: &mut Ui, tokens: &Tokens) -> Option<CellEditorAction> {
        match self.buttons(ui, tokens) {
            EditorButtons::Save => {
                let draft = self.draft.trim();
                let date = if draft.is_empty() {
                    None
                } else {
                    match NaiveDate::parse_from_str(draft, "%Y-%m-%d") {
                        Ok(date) => Some(date),
                        Err(_) => {
                            self.error = Some("Use YYYY-MM-DD, for example 2026-12-01.".to_owned());
                            return None;
                        }
                    }
                };
                Some(CellEditorAction::UpdateTask {
                    key: self.key.clone(),
                    patch: TaskPatch {
                        due_date: Some(date),
                        ..Default::default()
                    },
                })
            }
            EditorButtons::Cancel => Some(CellEditorAction::Close),
            EditorButtons::None => None,
        }
    }

    fn list_editor(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &Engine,
    ) -> Option<CellEditorAction> {
        let selected = if self.draft.is_empty() {
            "Inbox".to_owned()
        } else {
            self.draft.clone()
        };
        ComboBox::from_id_salt("cell-editor-list")
            .selected_text(selected)
            .width(260.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.draft, String::new(), "Inbox");
                for list in engine.lists() {
                    ui.selectable_value(&mut self.draft, list.clone(), list);
                }
            });
        ui.add_space(SPACE_2);
        if widgets::button(ui, tokens, "Save", ButtonStyle::Primary, false).clicked() {
            return Some(CellEditorAction::MoveToList {
                key: self.key.clone(),
                list: (!self.draft.is_empty()).then(|| self.draft.clone()),
            });
        }
        None
    }

    fn field_editor(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        field: &FieldDef,
    ) -> Option<CellEditorAction> {
        match field.kind {
            FieldKind::Text => {
                self.text_input(ui, "Value");
                match self.buttons(ui, tokens) {
                    EditorButtons::Save => Some(CellEditorAction::SetField {
                        key: self.key.clone(),
                        field: field.id.clone(),
                        value: (!self.draft.trim().is_empty())
                            .then(|| FieldValue::Text(self.draft.trim().to_owned())),
                    }),
                    EditorButtons::Cancel => Some(CellEditorAction::Close),
                    EditorButtons::None => None,
                }
            }
            FieldKind::Number => {
                self.text_input(ui, "0");
                match self.buttons(ui, tokens) {
                    EditorButtons::Save => {
                        let value = if self.draft.trim().is_empty() {
                            None
                        } else {
                            match self.draft.trim().parse::<f64>() {
                                Ok(number) if number.is_finite() => {
                                    Some(FieldValue::Number(number))
                                }
                                _ => {
                                    self.error = Some("Enter a number.".to_owned());
                                    return None;
                                }
                            }
                        };
                        Some(CellEditorAction::SetField {
                            key: self.key.clone(),
                            field: field.id.clone(),
                            value,
                        })
                    }
                    EditorButtons::Cancel => Some(CellEditorAction::Close),
                    EditorButtons::None => None,
                }
            }
            FieldKind::Date => {
                self.text_input(ui, "YYYY-MM-DD");
                ui.label(
                    RichText::new("Use YYYY-MM-DD; leave empty to clear.")
                        .font(fonts::regular(9.5))
                        .color(tokens.text_faint),
                );
                match self.buttons(ui, tokens) {
                    EditorButtons::Save => {
                        let draft = self.draft.trim();
                        if !draft.is_empty()
                            && NaiveDate::parse_from_str(draft, "%Y-%m-%d").is_err()
                        {
                            self.error = Some("Use YYYY-MM-DD, for example 2026-12-01.".to_owned());
                            return None;
                        }
                        Some(CellEditorAction::SetField {
                            key: self.key.clone(),
                            field: field.id.clone(),
                            value: (!draft.is_empty()).then(|| FieldValue::Text(draft.to_owned())),
                        })
                    }
                    EditorButtons::Cancel => Some(CellEditorAction::Close),
                    EditorButtons::None => None,
                }
            }
            FieldKind::Select => {
                if field.options.is_empty() {
                    ui.label(
                        RichText::new("Add options to this field first.")
                            .font(fonts::regular(10.5))
                            .color(tokens.text_muted),
                    );
                    return None;
                }
                for option in &field.options {
                    if ui.selectable_label(false, option).clicked() {
                        return Some(CellEditorAction::SetField {
                            key: self.key.clone(),
                            field: field.id.clone(),
                            value: Some(FieldValue::Text(option.clone())),
                        });
                    }
                }
                ui.add_space(SPACE_1);
                if ui
                    .add(
                        Label::new(
                            RichText::new("Clear value")
                                .font(fonts::regular(10.0))
                                .color(tokens.text_faint),
                        )
                        .sense(egui::Sense::click()),
                    )
                    .clicked()
                {
                    return Some(CellEditorAction::SetField {
                        key: self.key.clone(),
                        field: field.id.clone(),
                        value: None,
                    });
                }
                None
            }
            FieldKind::Checkbox => {
                let mut checked = self.draft == "true";
                if ui.checkbox(&mut checked, "Checked").changed() {
                    return Some(CellEditorAction::SetField {
                        key: self.key.clone(),
                        field: field.id.clone(),
                        value: Some(FieldValue::Bool(checked)),
                    });
                }
                ui.add_space(SPACE_2);
                if ui
                    .add(
                        Label::new(
                            RichText::new("Clear value")
                                .font(fonts::regular(10.0))
                                .color(tokens.text_faint),
                        )
                        .sense(egui::Sense::click()),
                    )
                    .clicked()
                {
                    return Some(CellEditorAction::SetField {
                        key: self.key.clone(),
                        field: field.id.clone(),
                        value: None,
                    });
                }
                None
            }
        }
    }

    fn text_input(&mut self, ui: &mut Ui, hint: &str) -> egui::Response {
        let response = ui.add(
            TextEdit::singleline(&mut self.draft)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(SPACE_2);
        response
    }

    fn buttons(&self, ui: &mut Ui, tokens: &Tokens) -> EditorButtons {
        ui.horizontal(|ui| {
            if widgets::button(ui, tokens, "Save", ButtonStyle::Primary, false).clicked() {
                EditorButtons::Save
            } else if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                EditorButtons::Cancel
            } else {
                EditorButtons::None
            }
        })
        .inner
    }
}

enum EditorButtons {
    Save,
    Cancel,
    None,
}

/// `Some(None)` clears the estimate; `None` means the text was invalid.
fn parse_estimate(text: &str) -> Option<Option<u64>> {
    let text = text.trim();
    if text.is_empty() {
        Some(None)
    } else {
        parse_duration(text).map(Some)
    }
}

pub enum CellEditorAction {
    Close,
    UpdateTask {
        key: String,
        patch: TaskPatch,
    },
    MoveToList {
        key: String,
        list: Option<String>,
    },
    SetField {
        key: String,
        field: String,
        value: Option<FieldValue>,
    },
}

fn field_value_text(task: &maham_engine::Task, field: &FieldDef) -> String {
    match task.field(&field.id) {
        Some(FieldValue::Text(value)) => value.clone(),
        Some(FieldValue::Number(value)) => {
            if value.fract() == 0.0 && value.abs() < 1e15 {
                format!("{}", *value as i64)
            } else {
                value.to_string()
            }
        }
        Some(FieldValue::Bool(value)) => value.to_string(),
        None => String::new(),
    }
}
