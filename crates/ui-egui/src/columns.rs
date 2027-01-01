//! Column customization, field definitions, and inline cell editing.

use chrono::NaiveDate;
use egui::{
    pos2, vec2, Align, Align2, ComboBox, CornerRadius, Frame, Id, Key, Label, Layout, Margin,
    RichText, TextEdit, Ui,
};
use maham_engine::{
    field_id_from_column, format_duration, format_rank, parse_duration, ColumnConfig, Engine,
    FieldDef, FieldKind, FieldSpec, FieldValue, LocationValue, Priority, TaskPatch,
    WorkspaceConfig, COL_ASSIGNEE, COL_CLOSED_AT, COL_CREATED_AT, COL_CREATED_BY, COL_CUSTOM_ID,
    COL_DUE_DATE, COL_LIST, COL_PRIORITY, COL_RANK, COL_SPRINT_POINTS, COL_STATUS, COL_TAGS,
    COL_TASK_TYPE, COL_TIME_ESTIMATE, COL_TITLE, COL_UPDATED_AT, COL_WATCHERS,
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
    description: String,
    required: bool,
    default_value: String,
    formula: String,
    rollup_field: String,
    rollup_op: String,
    rollup_over: String,
    rollup_link_field: String,
    option_colors: std::collections::BTreeMap<String, String>,
    scope: Option<String>,
}

impl FieldEdit {
    fn from_def(field: &FieldDef) -> Self {
        Self {
            id: field.id.clone(),
            name: field.name.clone(),
            kind: field.kind,
            options: field.options.join(", "),
            description: field.description.clone(),
            required: field.required,
            default_value: field
                .default_value
                .as_ref()
                .map(|value| match value {
                    FieldValue::Bool(value) => value.to_string(),
                    other => other.display_text(),
                })
                .unwrap_or_default(),
            formula: field.formula.clone(),
            rollup_field: field.rollup_field.clone(),
            rollup_op: if field.rollup_op.is_empty() {
                "sum".to_owned()
            } else {
                field.rollup_op.clone()
            },
            rollup_over: if field.rollup_over.is_empty() {
                "subtasks".to_owned()
            } else {
                field.rollup_over.clone()
            },
            rollup_link_field: field.rollup_link_field.clone(),
            option_colors: field.option_colors.clone(),
            scope: field.scope_label(),
        }
    }
}

#[derive(Debug, Default)]
pub struct ColumnManagerState {
    open: bool,
    search: String,
    create_tab: bool,
    new_name: String,
    new_kind: FieldKind,
    new_options: String,
    new_description: String,
    new_required: bool,
    new_default: String,
    new_formula: String,
    new_rollup_field: String,
    new_rollup_op: String,
    new_rollup_over: String,
    new_rollup_link_field: String,
    /// Chosen definition scope key: empty for workspace, then `space:`, `folder:`,
    /// or `list:` prefixes.
    new_scope: String,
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

    /// Opens the panel on the Create new tab, used from New task's
    /// "+ Create new field" shortcut.
    pub fn open_create(&mut self) {
        self.open = true;
        self.editing = None;
        self.delete_confirm = None;
        self.create_tab = true;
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
        self.editing = Some(FieldEdit::from_def(field));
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
        engine: &Engine,
        top: f32,
    ) -> Option<ColumnManagerAction> {
        if !self.open {
            return None;
        }

        let mut action = None;
        let mut close = false;
        let mut scopes: Vec<(String, String)> = vec![(String::new(), "Workspace".to_owned())];
        for space in engine.spaces() {
            scopes.push((format!("space:{space}"), format!("Space · {space}")));
        }
        for folder in engine.folders() {
            scopes.push((format!("folder:{folder}"), format!("Folder · {folder}")));
        }
        for list in engine.lists() {
            scopes.push((format!("list:{list}"), format!("List · {list}")));
        }
        let screen = ctx.content_rect();
        let width = 320.0;
        let height = (screen.bottom() - top).max(220.0);
        let pos = pos2(screen.right() - width, top);
        egui::Area::new(Id::unique("maham-fields-panel"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.set_height(height);
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(egui::Stroke::new(1.0, tokens.border))
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(width - 32.0);
                        ui.set_height(height - 24.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Fields")
                                    .font(fonts::semibold(14.0))
                                    .color(tokens.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button(ui, tokens, Icon::Close, "Close", false)
                                    .clicked()
                                {
                                    close = true;
                                }
                                widgets::icon_button(
                                    ui,
                                    tokens,
                                    Icon::Settings,
                                    "Field settings",
                                    false,
                                );
                            });
                        });
                        ui.add_space(10.0);

                        Frame::NONE
                            .fill(tokens.bg)
                            .stroke(egui::Stroke::new(1.0, tokens.border_strong))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.set_width(width - 32.0 - 16.0);
                                ui.horizontal(|ui| {
                                    let (icon_rect, _) = ui.allocate_exact_size(
                                        vec2(14.0, 20.0),
                                        egui::Sense::hover(),
                                    );
                                    widgets::paint_icon(
                                        ui.painter(),
                                        icon_rect,
                                        Icon::Search,
                                        tokens.text_faint,
                                        egui::Color32::TRANSPARENT,
                                    );
                                    ui.add(
                                        TextEdit::singleline(&mut self.search)
                                            .hint_text("Search Task Fields")
                                            .font(fonts::regular(12.5))
                                            .text_color(tokens.text)
                                            .frame(Frame::NONE)
                                            .margin(Margin::ZERO)
                                            .desired_width(f32::INFINITY)
                                            .id_salt("fields-search"),
                                    )
                                    .accessible_name("Search Task Fields");
                                });
                            });
                        ui.add_space(10.0);

                        ui.horizontal(|ui| {
                            let (create_rect, create) =
                                ui.allocate_exact_size(vec2(86.0, 26.0), egui::Sense::click());
                            create.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::Button,
                                    true,
                                    self.create_tab,
                                    "Create new",
                                )
                            });
                            ui.painter().text(
                                pos2(create_rect.left(), create_rect.center().y),
                                Align2::LEFT_CENTER,
                                "Create new",
                                fonts::medium(12.5),
                                if self.create_tab {
                                    tokens.text
                                } else {
                                    tokens.text_muted
                                },
                            );
                            if create.clicked() {
                                self.create_tab = true;
                            }
                            let (existing_rect, existing) =
                                ui.allocate_exact_size(vec2(92.0, 26.0), egui::Sense::click());
                            existing.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::Button,
                                    true,
                                    !self.create_tab,
                                    "Add existing",
                                )
                            });
                            ui.painter().text(
                                pos2(existing_rect.left(), existing_rect.center().y),
                                Align2::LEFT_CENTER,
                                "Add existing",
                                fonts::medium(12.5),
                                if !self.create_tab {
                                    tokens.text
                                } else {
                                    tokens.text_muted
                                },
                            );
                            if existing.clicked() {
                                self.create_tab = false;
                            }
                        });
                        let active = if self.create_tab {
                            (screen.right() - width + 16.0, 86.0)
                        } else {
                            (screen.right() - width + 106.0, 92.0)
                        };
                        ui.painter().hline(
                            (screen.right() - width + 16.0)..=(screen.right() - 16.0),
                            ui.cursor().top() - 2.0,
                            egui::Stroke::new(1.0, tokens.border),
                        );
                        ui.painter().hline(
                            active.0..=(active.0 + active.1),
                            ui.cursor().top() - 2.0,
                            egui::Stroke::new(2.0, tokens.accent),
                        );
                        ui.add_space(6.0);

                        if self.create_tab {
                            egui::ScrollArea::vertical()
                                .id_salt("fields-create-scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    self.show_field_form(
                                        ui,
                                        tokens,
                                        &scopes,
                                        &config.fields,
                                        &mut action,
                                    );
                                });
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("fields-list-scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let query = self.search.trim().to_lowercase();
                                    let mut columns = config.columns.clone();
                                    let mut changed = false;

                                    let shown_count = columns.iter().filter(|c| c.visible).count();
                                    fields_section(ui, tokens, "Shown", shown_count);
                                    for (index, column) in columns.clone().into_iter().enumerate() {
                                        if !column.visible {
                                            continue;
                                        }
                                        let field = field_id_from_column(&column.id)
                                            .and_then(|id| config.field(id));
                                        let title = table::column_title(&column.id, field);
                                        let title =
                                            match field.and_then(|field| field.scope_label()) {
                                                Some(scope) => format!("{title} · {scope}"),
                                                None => title,
                                            };
                                        if !query.is_empty()
                                            && !title.to_lowercase().contains(&query)
                                        {
                                            continue;
                                        }
                                        let is_title = column.id == COL_TITLE;
                                        let row = field_row(
                                            ui,
                                            tokens,
                                            field_icon(&column.id, field),
                                            &title,
                                            column.visible,
                                        );
                                        if row.clicked && !is_title {
                                            columns[index].visible = false;
                                            changed = true;
                                        }
                                        row.response.context_menu(|ui| {
                                            if let Some(field) = field {
                                                if widgets::menu_item(
                                                    ui,
                                                    tokens,
                                                    Icon::Pencil,
                                                    "Edit field",
                                                    tokens.text_muted,
                                                )
                                                .clicked()
                                                {
                                                    self.editing = Some(FieldEdit::from_def(field));
                                                    self.create_tab = true;
                                                    ui.close();
                                                }
                                                if widgets::menu_item(
                                                    ui,
                                                    tokens,
                                                    Icon::Trash,
                                                    "Delete field",
                                                    tokens.danger,
                                                )
                                                .clicked()
                                                {
                                                    self.delete_confirm = Some(field.id.clone());
                                                    ui.close();
                                                }
                                                if !is_title {
                                                    widgets::menu_separator(ui, tokens);
                                                }
                                            }
                                            if !is_title {
                                                if index > 1
                                                    && widgets::menu_item(
                                                        ui,
                                                        tokens,
                                                        Icon::ChevronUp,
                                                        "Move up",
                                                        tokens.text_muted,
                                                    )
                                                    .clicked()
                                                {
                                                    columns.swap(index, index - 1);
                                                    changed = true;
                                                    ui.close();
                                                }
                                                if index + 1 < columns.len()
                                                    && widgets::menu_item(
                                                        ui,
                                                        tokens,
                                                        Icon::ChevronDown,
                                                        "Move down",
                                                        tokens.text_muted,
                                                    )
                                                    .clicked()
                                                {
                                                    columns.swap(index, index + 1);
                                                    changed = true;
                                                    ui.close();
                                                }
                                            }
                                        });
                                    }

                                    let hidden: Vec<usize> = (0..columns.len())
                                        .filter(|index| !columns[*index].visible)
                                        .collect();
                                    ui.add_space(6.0);
                                    fields_section(ui, tokens, "Properties", hidden.len());
                                    for index in hidden {
                                        let column = columns[index].clone();
                                        let field = field_id_from_column(&column.id)
                                            .and_then(|id| config.field(id));
                                        let title = table::column_title(&column.id, field);
                                        let title =
                                            match field.and_then(|field| field.scope_label()) {
                                                Some(scope) => format!("{title} · {scope}"),
                                                None => title,
                                            };
                                        if !query.is_empty()
                                            && !title.to_lowercase().contains(&query)
                                        {
                                            continue;
                                        }
                                        let row = field_row(
                                            ui,
                                            tokens,
                                            field_icon(&column.id, field),
                                            &title,
                                            false,
                                        );
                                        if row.clicked {
                                            columns[index].visible = true;
                                            changed = true;
                                        }
                                        if let Some(field) = field {
                                            row.response.context_menu(|ui| {
                                                if widgets::menu_item(
                                                    ui,
                                                    tokens,
                                                    Icon::Pencil,
                                                    "Edit field",
                                                    tokens.text_muted,
                                                )
                                                .clicked()
                                                {
                                                    self.editing = Some(FieldEdit::from_def(field));
                                                    self.create_tab = true;
                                                    ui.close();
                                                }
                                                if widgets::menu_item(
                                                    ui,
                                                    tokens,
                                                    Icon::Trash,
                                                    "Delete field",
                                                    tokens.danger,
                                                )
                                                .clicked()
                                                {
                                                    self.delete_confirm = Some(field.id.clone());
                                                    ui.close();
                                                }
                                            });
                                        }
                                    }

                                    if changed {
                                        action = Some(ColumnManagerAction::SetColumns(columns));
                                    }
                                });
                        }
                    });
            });

        if close {
            self.close();
            return Some(ColumnManagerAction::Close);
        }
        action
    }

    fn show_field_form(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        scopes: &[(String, String)],
        fields: &[FieldDef],
        action: &mut Option<ColumnManagerAction>,
    ) {
        if let Some(field_id) = self.delete_confirm.clone() {
            Frame::NONE
                .fill(tokens.danger_soft)
                .stroke(egui::Stroke::new(1.0, tokens.danger_border))
                .corner_radius(CornerRadius::same(RADIUS_SM))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Delete this field? Values are removed from every task.")
                            .font(fonts::regular(11.0))
                            .color(tokens.text),
                    );
                    ui.horizontal(|ui| {
                        if widgets::button(ui, tokens, "Delete", ButtonStyle::Primary, false)
                            .clicked()
                        {
                            *action = Some(ColumnManagerAction::DeleteField(field_id.clone()));
                            self.delete_confirm = None;
                        }
                        if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                            .clicked()
                        {
                            self.delete_confirm = None;
                        }
                    });
                });
            ui.add_space(SPACE_3);
        }

        if self.editing.is_some() {
            ui.label(
                RichText::new("Edit field")
                    .font(fonts::medium(12.0))
                    .color(tokens.text),
            );
            ui.add_space(SPACE_1);
            {
                let editing = self.editing.as_mut().unwrap();
                ui.add(
                    TextEdit::singleline(&mut editing.name)
                        .hint_text("Field name")
                        .desired_width(f32::INFINITY)
                        .id_salt("edit-field-name"),
                )
                .accessible_name("Field name");
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new("Type")
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                );
                ComboBox::from_id_salt("edit-field-kind")
                    .selected_text(editing.kind.label())
                    .show_ui(ui, |ui| {
                        for kind in FieldKind::ALL {
                            if ui
                                .selectable_label(editing.kind == kind, kind.label())
                                .clicked()
                            {
                                editing.kind = kind;
                            }
                        }
                    });
                if let Some(scope) = &editing.scope {
                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new(scope)
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                    );
                }
                if editing.kind.uses_options() {
                    ui.add_space(SPACE_1);
                    ui.add(
                        TextEdit::singleline(&mut editing.options)
                            .hint_text("Options, comma separated")
                            .desired_width(f32::INFINITY)
                            .id_salt("edit-field-options"),
                    )
                    .accessible_name("Field options");
                }
                computed_field_inputs(
                    ui,
                    tokens,
                    editing.kind,
                    &mut editing.formula,
                    &mut editing.rollup_field,
                    &mut editing.rollup_op,
                    &mut editing.rollup_over,
                    &mut editing.rollup_link_field,
                    fields,
                    "edit-field",
                );
                ui.add_space(SPACE_1);
                ui.add(
                    TextEdit::singleline(&mut editing.description)
                        .hint_text("Description (optional)")
                        .desired_width(f32::INFINITY)
                        .id_salt("edit-field-description"),
                )
                .accessible_name("Field description");
                ui.checkbox(&mut editing.required, "Required");
                if !matches!(editing.kind, FieldKind::Formula | FieldKind::Rollup) {
                    ui.add_space(SPACE_1);
                    ui.add(
                        TextEdit::singleline(&mut editing.default_value)
                            .hint_text(default_hint(editing.kind))
                            .desired_width(f32::INFINITY)
                            .id_salt("edit-field-default"),
                    )
                    .accessible_name("Default value");
                }
            }
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, "Save field", ButtonStyle::Primary, false).clicked()
                {
                    let editing = self.editing.clone().unwrap();
                    let field = field_spec_from_edit(&editing);
                    *action = Some(ColumnManagerAction::UpdateField {
                        id: editing.id,
                        field,
                    });
                    self.editing = None;
                }
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    self.editing = None;
                }
            });
            ui.add_space(SPACE_3);
        }

        ui.label(
            RichText::new("New field")
                .font(fonts::medium(12.0))
                .color(tokens.text),
        );
        ui.label(
            RichText::new("Custom fields are saved in tasks/.maham.yaml.")
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
        );
        ui.add_space(SPACE_2);
        let name_response = ui
            .add(
                TextEdit::singleline(&mut self.new_name)
                    .hint_text("Field name")
                    .desired_width(f32::INFINITY)
                    .id_salt("new-field-name"),
            )
            .accessible_name("Field name");
        ui.add_space(SPACE_1);
        ui.label(
            RichText::new("Scope")
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
        );
        let selected_scope = scopes
            .iter()
            .find(|(key, _)| key == &self.new_scope)
            .map(|(_, label)| label.as_str())
            .unwrap_or("Workspace");
        let scope_button = widgets::button(
            ui,
            tokens,
            &format!("Scope: {selected_scope}"),
            ButtonStyle::Secondary,
            false,
        );
        egui::Popup::menu(&scope_button).show(|ui| {
            ui.set_min_width(220.0);
            widgets::menu_ui(ui, tokens);
            for (key, label) in scopes {
                if widgets::menu_item_selected(
                    ui,
                    tokens,
                    Icon::Grid,
                    label,
                    tokens.text,
                    &self.new_scope == key,
                )
                .clicked()
                {
                    self.new_scope = key.clone();
                    ui.close();
                }
            }
        });
        ui.add_space(SPACE_1);
        ui.label(
            RichText::new("Type")
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
        );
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
        if self.new_kind.uses_options() {
            ui.add_space(SPACE_1);
            ui.add(
                TextEdit::singleline(&mut self.new_options)
                    .hint_text("Options, comma separated")
                    .desired_width(f32::INFINITY)
                    .id_salt("new-field-options"),
            )
            .accessible_name("Field options");
        }
        computed_field_inputs(
            ui,
            tokens,
            self.new_kind,
            &mut self.new_formula,
            &mut self.new_rollup_field,
            &mut self.new_rollup_op,
            &mut self.new_rollup_over,
            &mut self.new_rollup_link_field,
            fields,
            "new-field",
        );
        ui.add_space(SPACE_1);
        ui.add(
            TextEdit::singleline(&mut self.new_description)
                .hint_text("Description (optional)")
                .desired_width(f32::INFINITY)
                .id_salt("new-field-description"),
        )
        .accessible_name("Field description");
        ui.checkbox(&mut self.new_required, "Required");
        if !matches!(self.new_kind, FieldKind::Formula | FieldKind::Rollup) {
            ui.add_space(SPACE_1);
            ui.add(
                TextEdit::singleline(&mut self.new_default)
                    .hint_text(default_hint(self.new_kind))
                    .desired_width(f32::INFINITY)
                    .id_salt("new-field-default"),
            )
            .accessible_name("Default value");
        }
        ui.add_space(SPACE_2);
        let submit = (name_response.has_focus() || name_response.lost_focus())
            && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let add_clicked =
            widgets::button(ui, tokens, "Create field", ButtonStyle::Primary, true).clicked();
        if (add_clicked || submit) && !self.new_name.trim().is_empty() {
            let (space, folder, list) = split_scope_key(&self.new_scope);
            *action = Some(ColumnManagerAction::AddField {
                field: FieldSpec {
                    name: self.new_name.trim().to_owned(),
                    kind: self.new_kind,
                    options: split_options(&self.new_options),
                    option_colors: std::collections::BTreeMap::new(),
                    description: self.new_description.trim().to_owned(),
                    required: self.new_required,
                    default_value: parse_field_default(self.new_kind, &self.new_default),
                    formula: self.new_formula.clone(),
                    rollup_field: self.new_rollup_field.clone(),
                    rollup_op: if self.new_rollup_op.is_empty() {
                        "sum".to_owned()
                    } else {
                        self.new_rollup_op.clone()
                    },
                    rollup_over: if self.new_rollup_over.is_empty() {
                        "subtasks".to_owned()
                    } else {
                        self.new_rollup_over.clone()
                    },
                    rollup_link_field: self.new_rollup_link_field.clone(),
                    space,
                    folder,
                    list,
                },
            });
            self.new_name.clear();
            self.new_options.clear();
            self.new_description.clear();
            self.new_required = false;
            self.new_default.clear();
            self.new_formula.clear();
            self.new_rollup_field.clear();
            self.new_rollup_op.clear();
            self.new_rollup_over.clear();
            self.new_rollup_link_field.clear();
        }
    }
}

struct FieldRow {
    response: egui::Response,
    clicked: bool,
}

fn fields_section(ui: &mut Ui, tokens: &Tokens, label: &str, count: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::hover());
    ui.painter().text(
        pos2(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::medium(11.5),
        tokens.text_faint,
    );
    ui.painter().text(
        pos2(rect.right() - 6.0, rect.center().y),
        Align2::RIGHT_CENTER,
        count.to_string(),
        fonts::regular(11.0),
        tokens.text_faint,
    );
    widgets::paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), vec2(10.0, 10.0)),
        Icon::ChevronDown,
        tokens.text_faint,
        egui::Color32::TRANSPARENT,
    );
}

fn field_row(ui: &mut Ui, tokens: &Tokens, icon: Icon, label: &str, visible: bool) -> FieldRow {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 34.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, visible, label));
    if response.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(vec2(2.0, 1.0)),
            CornerRadius::same(6),
            tokens.panel_hover,
        );
    }
    widgets::paint_icon(
        ui.painter(),
        egui::Rect::from_center_size(pos2(rect.left() + 11.0, rect.center().y), vec2(14.0, 14.0)),
        icon,
        tokens.text_muted,
        egui::Color32::TRANSPARENT,
    );
    let mut clip = ui.painter().clone();
    clip.set_clip_rect(
        egui::Rect::from_min_max(
            pos2(rect.left() + 24.0, rect.top()),
            pos2(rect.right() - 44.0, rect.bottom()),
        )
        .intersect(ui.clip_rect()),
    );
    clip.text(
        pos2(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(13.0),
        tokens.text_muted,
    );

    let switch =
        egui::Rect::from_center_size(pos2(rect.right() - 17.0, rect.center().y), vec2(30.0, 18.0));
    ui.painter().rect(
        switch,
        CornerRadius::same(9),
        if visible {
            tokens.accent
        } else if tokens.dark {
            egui::Color32::from_rgb(56, 56, 56)
        } else {
            tokens.panel_alt
        },
        egui::Stroke::new(
            1.0,
            if visible {
                tokens.accent
            } else {
                tokens.border_strong
            },
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter().circle_filled(
        pos2(
            if visible {
                switch.right() - 9.0
            } else {
                switch.left() + 9.0
            },
            switch.center().y,
        ),
        6.5,
        if visible {
            egui::Color32::WHITE
        } else {
            tokens.text_muted
        },
    );
    FieldRow {
        clicked: response.clicked(),
        response,
    }
}

fn field_icon(id: &str, field: Option<&FieldDef>) -> Icon {
    match id {
        COL_TITLE => Icon::List,
        COL_ASSIGNEE => Icon::Users,
        COL_WATCHERS => Icon::Eye,
        COL_DUE_DATE => Icon::Calendar,
        COL_PRIORITY => Icon::Flag,
        COL_RANK => Icon::Sliders,
        COL_STATUS => Icon::Circle,
        COL_TASK_TYPE => Icon::Layers,
        "comments" => Icon::Comment,
        COL_TAGS => Icon::Tag,
        COL_LIST => Icon::List,
        COL_CREATED_AT => Icon::Clock,
        COL_CREATED_BY => Icon::Users,
        COL_CUSTOM_ID => Icon::Tag,
        COL_UPDATED_AT => Icon::Clock,
        COL_CLOSED_AT => Icon::CheckCircle,
        COL_TIME_ESTIMATE => Icon::Clock,
        COL_SPRINT_POINTS => Icon::Chart,
        "tracked_time" => Icon::Clock,
        _ => field
            .map(|field| field_kind_icon(field.kind))
            .unwrap_or(Icon::Layers),
    }
}

pub(crate) fn field_kind_icon(kind: FieldKind) -> Icon {
    match kind {
        FieldKind::Text => Icon::List,
        FieldKind::LongText => Icon::Panel,
        FieldKind::Number => Icon::Sliders,
        FieldKind::Currency => Icon::Chart,
        FieldKind::Date => Icon::Calendar,
        FieldKind::Select => Icon::Tag,
        FieldKind::Labels => Icon::Layers,
        FieldKind::Checkbox => Icon::CheckCircle,
        FieldKind::Email => Icon::AtSign,
        FieldKind::Phone => Icon::Send,
        FieldKind::Url => Icon::Planet,
        FieldKind::Rating => Icon::Star,
        FieldKind::Progress => Icon::Chart,
        FieldKind::Location => Icon::MapPin,
        FieldKind::Percent => Icon::Chart,
        FieldKind::DateRange => Icon::CalendarDays,
        FieldKind::People => Icon::Users,
        FieldKind::Formula => Icon::Sliders,
        FieldKind::Rollup => Icon::Layers,
        FieldKind::Relationship => Icon::Connector,
    }
}

pub enum ColumnManagerAction {
    Close,
    SetColumns(Vec<ColumnConfig>),
    AddField { field: FieldSpec },
    UpdateField { id: String, field: FieldSpec },
    DeleteField(String),
}

fn split_options(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|option| option.trim().to_owned())
        .filter(|option| !option.is_empty())
        .collect()
}

fn default_hint(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Checkbox => "Default: true or false",
        FieldKind::Labels => "Default labels, comma separated",
        FieldKind::Date => "Default: YYYY-MM-DD",
        FieldKind::Email => "Default: name@example.com",
        FieldKind::Select => "Default option",
        FieldKind::Location => "Default: 37.7749, -122.4194",
        FieldKind::DateRange => "Default: 2026-12-01..2026-12-05",
        FieldKind::People => "Default: names, comma separated",
        FieldKind::Formula => "Computed from other fields",
        FieldKind::Rollup => "Computed from subtasks",
        FieldKind::Relationship => "Linked task keys, comma separated",
        kind if kind.is_numeric() => "Default number",
        _ => "Default value",
    }
}

pub(crate) fn parse_field_default(kind: FieldKind, raw: &str) -> Option<FieldValue> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    match kind {
        FieldKind::Checkbox => Some(FieldValue::Bool(matches!(
            raw.to_lowercase().as_str(),
            "true" | "1" | "yes" | "y"
        ))),
        kind if kind.is_numeric() => raw.parse::<f64>().ok().map(FieldValue::Number),
        FieldKind::Labels | FieldKind::People | FieldKind::Relationship => {
            let labels: Vec<String> = raw
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect();
            (!labels.is_empty()).then_some(FieldValue::List(labels))
        }
        FieldKind::Location => LocationValue::parse(raw)
            .ok()
            .map(|location| FieldValue::Text(location.canonical())),
        FieldKind::DateRange => maham_engine::DateRangeValue::parse(raw)
            .ok()
            .map(|range| FieldValue::Text(range.canonical())),
        _ => Some(FieldValue::Text(raw.to_owned())),
    }
}

/// Formula expression and Rollup source/operation inputs shown in both the
/// create and edit field forms when the chosen kind is computed.
fn computed_field_inputs(
    ui: &mut Ui,
    tokens: &Tokens,
    kind: FieldKind,
    formula: &mut String,
    rollup_field: &mut String,
    rollup_op: &mut String,
    rollup_over: &mut String,
    rollup_link_field: &mut String,
    fields: &[FieldDef],
    salt_prefix: &str,
) {
    match kind {
        FieldKind::Formula => {
            ui.add_space(SPACE_1);
            ui.add(
                TextEdit::singleline(formula)
                    .hint_text("{estimate} * {rate} + 1")
                    .desired_width(f32::INFINITY)
                    .id_salt(format!("{salt_prefix}-formula")),
            )
            .accessible_name("Formula");
            ui.label(
                RichText::new("Reference fields by id in braces, for example {estimate}.")
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
        }
        FieldKind::Rollup => {
            ui.add_space(SPACE_1);
            if rollup_over.is_empty() {
                *rollup_over = "subtasks".to_owned();
            }
            ui.label(
                RichText::new("Roll up over")
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
            ComboBox::from_id_salt(format!("{salt_prefix}-rollup-over"))
                .selected_text(if rollup_over.eq_ignore_ascii_case("relationship") {
                    "Linked tasks"
                } else {
                    "Subtasks"
                })
                .width(220.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut *rollup_over, "subtasks".to_owned(), "Subtasks");
                    ui.selectable_value(
                        &mut *rollup_over,
                        "relationship".to_owned(),
                        "Linked tasks",
                    );
                });
            if rollup_over.eq_ignore_ascii_case("relationship") {
                ui.add_space(SPACE_1);
                let link_label = fields
                    .iter()
                    .find(|field| field.id == *rollup_link_field)
                    .map_or_else(
                        || "Choose relationship field".to_owned(),
                        |field| field.name.clone(),
                    );
                ComboBox::from_id_salt(format!("{salt_prefix}-rollup-link"))
                    .selected_text(link_label)
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        for field in fields.iter().filter(|field| {
                            field.kind == FieldKind::Relationship
                        }) {
                            if ui
                                .selectable_label(
                                    rollup_link_field == &field.id,
                                    &field.name,
                                )
                                .clicked()
                            {
                                *rollup_link_field = field.id.clone();
                            }
                        }
                    });
            }
            let source_label = fields
                .iter()
                .find(|field| field.id == *rollup_field)
                .map_or_else(|| "Choose subtask field".to_owned(), |field| field.name.clone());
            ComboBox::from_id_salt(format!("{salt_prefix}-rollup-field"))
                .selected_text(source_label)
                .width(220.0)
                .show_ui(ui, |ui| {
                    for field in fields {
                        if field.id != *rollup_field {
                            // keep list simple; selection below handles state
                        }
                        if ui
                            .selectable_label(rollup_field == &field.id, &field.name)
                            .clicked()
                        {
                            *rollup_field = field.id.clone();
                        }
                    }
                });
            ui.add_space(SPACE_1);
            if rollup_op.is_empty() {
                *rollup_op = "sum".to_owned();
            }
            ComboBox::from_id_salt(format!("{salt_prefix}-rollup-op"))
                .selected_text(rollup_op.as_str())
                .width(220.0)
                .show_ui(ui, |ui| {
                    for op in ["sum", "average", "min", "max", "count"] {
                        ui.selectable_value(&mut *rollup_op, op.to_owned(), op);
                    }
                });
            ui.label(
                RichText::new(if rollup_over.eq_ignore_ascii_case("relationship") {
                    "Rolls up the chosen field over linked tasks."
                } else {
                    "Rolls up the chosen field over direct subtasks."
                })
                .font(fonts::regular(10.5))
                .color(tokens.text_faint),
            );
        }
        _ => {}
    }
}

fn field_spec_from_edit(edit: &FieldEdit) -> FieldSpec {
    FieldSpec {
        name: edit.name.trim().to_owned(),
        kind: edit.kind,
        options: split_options(&edit.options),
        option_colors: edit.option_colors.clone(),
        description: edit.description.trim().to_owned(),
        required: edit.required,
        default_value: parse_field_default(edit.kind, &edit.default_value),
        formula: edit.formula.clone(),
        rollup_field: edit.rollup_field.clone(),
        rollup_op: edit.rollup_op.clone(),
        rollup_over: edit.rollup_over.clone(),
        rollup_link_field: edit.rollup_link_field.clone(),
        space: None,
        folder: None,
        list: None,
    }
}

/// Splits the field manager's scope key into the three optional identities.
fn split_scope_key(key: &str) -> (Option<String>, Option<String>, Option<String>) {
    if let Some(space) = key.strip_prefix("space:") {
        return (Some(space.to_owned()), None, None);
    }
    if let Some(folder) = key.strip_prefix("folder:") {
        return (None, Some(folder.to_owned()), None);
    }
    if let Some(list) = key.strip_prefix("list:") {
        return (None, None, Some(list.to_owned()));
    }
    (None, None, None)
}

// ---------------------------------------------------------------------------
// Inline cell editor

#[derive(Debug, Clone)]
pub struct CellEditorState {
    key: String,
    column: String,
    pos: egui::Pos2,
    draft: String,
    /// Location inputs; kept separately so each coordinate can be edited.
    latitude: String,
    longitude: String,
    location_label: String,
    error: Option<String>,
    focus: bool,
}

impl CellEditorState {
    pub fn open(engine: &Engine, request: &table::CellEditRequest) -> Option<Self> {
        let task = engine.task(&request.key)?;
        let field = field_id_from_column(&request.column).and_then(|id| engine.config().field(id));
        let location = field
            .filter(|field| field.kind == FieldKind::Location)
            .and_then(|field| task.field(&field.id))
            .and_then(LocationValue::from_field);
        let draft = match request.column.as_str() {
            COL_TITLE => task.title.clone(),
            COL_DUE_DATE => task
                .due_date
                .map(|date| date.format("%Y-%m-%d").to_string())
                .unwrap_or_default(),
            COL_TAGS => task.tags.join(", "),
            COL_ASSIGNEE => task.assignees.join(", "),
            COL_WATCHERS => task.watchers.join(", "),
            COL_LIST => task.list.clone().unwrap_or_default(),
            COL_TIME_ESTIMATE => task
                .effective_time_estimate()
                .map(format_duration)
                .unwrap_or_default(),
            COL_SPRINT_POINTS => task
                .effective_sprint_points()
                .map(|points| points.to_string())
                .unwrap_or_default(),
            COL_RANK => task.rank.map(format_rank).unwrap_or_default(),
            COL_STATUS | COL_PRIORITY | COL_CREATED_AT | COL_CREATED_BY | COL_CUSTOM_ID
            | COL_UPDATED_AT | COL_CLOSED_AT => String::new(),
            _ => match field {
                Some(field) => field_value_text(task, field, engine.fields(), engine.tasks()),
                None => String::new(),
            },
        };

        Some(Self {
            key: request.key.clone(),
            column: request.column.clone(),
            pos: pos2(request.rect.left(), request.rect.bottom() + 4.0),
            draft,
            latitude: location
                .as_ref()
                .map(LocationValue::latitude_text)
                .unwrap_or_default(),
            longitude: location
                .as_ref()
                .map(LocationValue::longitude_text)
                .unwrap_or_default(),
            location_label: location
                .and_then(|location| location.label)
                .unwrap_or_default(),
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
                                let statuses = engine
                                    .task(&self.key)
                                    .map(|task| {
                                        engine
                                            .config()
                                            .statuses_for_list(task.list.as_deref())
                                            .to_vec()
                                    })
                                    .unwrap_or_default();
                                action = self.status_editor(ui, tokens, &statuses);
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
                            COL_RANK => {
                                let field = self
                                    .text_input(ui, "10")
                                    .accessible_name("Rank");
                                if focus_editor {
                                    field.request_focus();
                                }
                                ui.label(
                                    RichText::new(
                                        "Numeric importance / order; higher is more important. Leave empty to clear.",
                                    )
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
                                    EditorButtons::Save => {
                                        let text = self.draft.trim();
                                        let parsed = if text.is_empty() {
                                            Some(None)
                                        } else {
                                            text.parse::<f64>()
                                                .ok()
                                                .filter(|value| value.is_finite())
                                                .map(Some)
                                        };
                                        match parsed {
                                            Some(value) => Some(CellEditorAction::UpdateTask {
                                                key: self.key.clone(),
                                                patch: TaskPatch {
                                                    rank: Some(value),
                                                    ..Default::default()
                                                },
                                            }),
                                            None => {
                                                self.error =
                                                    Some("Enter a number like 10.".to_owned());
                                                None
                                            }
                                        }
                                    }
                                    EditorButtons::Cancel => Some(CellEditorAction::Close),
                                    EditorButtons::None => None,
                                };
                            }
                            COL_SPRINT_POINTS => {
                                let field = self
                                    .text_input(ui, "8")
                                    .accessible_name("Sprint points");
                                if focus_editor {
                                    field.request_focus();
                                }
                                ui.label(
                                    RichText::new("Whole number; leave empty to clear.")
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
                                    EditorButtons::Save => match parse_points(&self.draft) {
                                        Some(value) => Some(CellEditorAction::UpdateTask {
                                            key: self.key.clone(),
                                            patch: TaskPatch {
                                                sprint_points: Some(value),
                                                ..Default::default()
                                            },
                                        }),
                                        None => {
                                            self.error =
                                                Some("Enter a whole number like 8.".to_owned());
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
                            COL_WATCHERS => {
                                self.text_input(ui, "You, Layla");
                                action = match self.buttons(ui, tokens) {
                                    EditorButtons::Save => Some(CellEditorAction::UpdateTask {
                                        key: self.key.clone(),
                                        patch: TaskPatch {
                                            watchers: Some(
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
                            COL_ASSIGNEE => {
                                let mut suggestion = None;
                                let names = engine.assignees();
                                if !names.is_empty() {
                                    egui::ScrollArea::vertical()
                                        .id_salt("assignee-suggestions")
                                        .max_height(180.0)
                                        .show(ui, |ui| {
                                            for name in &names {
                                                if ui.selectable_label(false, name).clicked() {
                                                    suggestion = Some(name.clone());
                                                }
                                            }
                                        });
                                }
                                if let Some(name) = suggestion {
                                    action = Some(CellEditorAction::UpdateTask {
                                        key: self.key.clone(),
                                        patch: TaskPatch {
                                            assignees: Some(vec![name]),
                                            ..Default::default()
                                        },
                                    });
                                } else {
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
                            COL_CREATED_BY => {
                                ui.label(
                                    RichText::new("Creator is read-only.")
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_muted),
                                );
                            }
                            COL_CUSTOM_ID => {
                                ui.label(
                                    RichText::new("Task ID is read-only.")
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_muted),
                                );
                            }
                            COL_UPDATED_AT => {
                                ui.label(
                                    RichText::new("Updated date is read-only.")
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_muted),
                                );
                            }
                            COL_CLOSED_AT => {
                                ui.label(
                                    RichText::new("Closed date is read-only.")
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_muted),
                                );
                            }
                            _ => {
                                if let Some(field) = field {
                                    action = self.field_editor(ui, tokens, &field, engine);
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

    fn status_editor(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        statuses: &[maham_engine::StatusDef],
    ) -> Option<CellEditorAction> {
        for status in statuses {
            let response = ui
                .horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(dot.center(), 3.5, tokens.status_def_color(status));
                    ui.add_space(4.0);
                    ui.selectable_label(false, &status.name)
                })
                .inner;
            if response.clicked() {
                return Some(CellEditorAction::UpdateTask {
                    key: self.key.clone(),
                    patch: TaskPatch {
                        status: Some(status.id.clone()),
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
        engine: &Engine,
    ) -> Option<CellEditorAction> {
        match field.kind {
            FieldKind::Text
            | FieldKind::LongText
            | FieldKind::Email
            | FieldKind::Phone
            | FieldKind::Url => {
                if field.kind == FieldKind::LongText {
                    self.text_area(ui, "Value");
                } else {
                    let hint = match field.kind {
                        FieldKind::Email => "name@example.com",
                        FieldKind::Phone => "Phone number",
                        FieldKind::Url => "https://example.com",
                        _ => "Value",
                    };
                    self.text_input(ui, hint);
                }
                match self.buttons(ui, tokens) {
                    EditorButtons::Save => {
                        let draft = self.draft.trim();
                        if field.kind == FieldKind::Email
                            && !draft.is_empty()
                            && (!draft.contains('@') || draft.chars().any(char::is_whitespace))
                        {
                            self.error = Some("Enter an email address.".to_owned());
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
            FieldKind::Number | FieldKind::Currency | FieldKind::Progress | FieldKind::Percent => {
                let hint = if matches!(field.kind, FieldKind::Progress | FieldKind::Percent) {
                    "0-100"
                } else {
                    "0"
                };
                self.text_input(ui, hint);
                match self.buttons(ui, tokens) {
                    EditorButtons::Save => {
                        let value = if self.draft.trim().is_empty() {
                            None
                        } else {
                            let numeric = self.draft.trim().trim_end_matches('%').trim();
                            match numeric.parse::<f64>() {
                                Ok(number) if number.is_finite() => {
                                    if matches!(field.kind, FieldKind::Progress | FieldKind::Percent)
                                        && !(0.0..=100.0).contains(&number)
                                    {
                                        self.error = Some(
                                            "Value must be between 0 and 100.".to_owned(),
                                        );
                                        return None;
                                    }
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
            FieldKind::Rating => {
                let current = self.draft.trim().parse::<f64>().unwrap_or(0.0).round() as u32;
                let mut chosen: Option<Option<FieldValue>> = None;
                ui.horizontal(|ui| {
                    for star in 1..=5 {
                        if widgets::icon_button_sized(
                            ui,
                            tokens,
                            Icon::Star,
                            &format!("{star} stars"),
                            star <= current,
                            24.0,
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
                    return Some(CellEditorAction::SetField {
                        key: self.key.clone(),
                        field: field.id.clone(),
                        value,
                    });
                }
                None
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
            FieldKind::DateRange => {
                self.text_input(ui, "2026-12-01..2026-12-05");
                ui.label(
                    RichText::new("Use start..end dates; leave empty to clear.")
                        .font(fonts::regular(9.5))
                        .color(tokens.text_faint),
                );
                match self.buttons(ui, tokens) {
                    EditorButtons::Save => {
                        let draft = self.draft.trim();
                        let value = if draft.is_empty() {
                            None
                        } else {
                            match maham_engine::DateRangeValue::parse(draft) {
                                Ok(range) => Some(FieldValue::Text(range.canonical())),
                                Err(error) => {
                                    self.error = Some(error.message().to_owned());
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
            FieldKind::People => {
                self.text_input(ui, "Names, comma separated");
                match self.buttons(ui, tokens) {
                    EditorButtons::Save => {
                        let people: Vec<String> = self
                            .draft
                            .split(',')
                            .map(str::trim)
                            .filter(|value| !value.is_empty())
                            .map(str::to_owned)
                            .collect();
                        Some(CellEditorAction::SetField {
                            key: self.key.clone(),
                            field: field.id.clone(),
                            value: (!people.is_empty()).then_some(FieldValue::List(people)),
                        })
                    }
                    EditorButtons::Cancel => Some(CellEditorAction::Close),
                    EditorButtons::None => None,
                }
            }
            FieldKind::Formula | FieldKind::Rollup => {
                ui.label(
                    RichText::new("Computed from other fields; it cannot be edited directly.")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_muted),
                );
                match self.buttons(ui, tokens) {
                    EditorButtons::Save | EditorButtons::Cancel => {
                        Some(CellEditorAction::Close)
                    }
                    EditorButtons::None => None,
                }
            }
            FieldKind::Location => self.location_editor(ui, tokens, field),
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
                    if ui
                        .selectable_label(false, option)
                        .on_hover_text(
                            field
                                .option_colors
                                .get(option)
                                .map(String::as_str)
                                .unwrap_or("Default colour"),
                        )
                        .clicked()
                    {
                        return Some(CellEditorAction::SetField {
                            key: self.key.clone(),
                            field: field.id.clone(),
                            value: Some(FieldValue::Text(option.clone())),
                        });
                    }
                }
                ui.add_space(SPACE_1);
                if self.clear_value(ui, tokens) {
                    return Some(CellEditorAction::SetField {
                        key: self.key.clone(),
                        field: field.id.clone(),
                        value: None,
                    });
                }
                None
            }
            FieldKind::Labels => {
                if field.options.is_empty() {
                    ui.label(
                        RichText::new("Add options to this field first.")
                            .font(fonts::regular(10.5))
                            .color(tokens.text_muted),
                    );
                    return None;
                }
                let mut labels: Vec<String> = self
                    .draft
                    .split(',')
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .collect();
                for option in &field.options {
                    let mut checked = labels
                        .iter()
                        .any(|value| value.eq_ignore_ascii_case(option));
                    if ui.checkbox(&mut checked, option).changed() {
                        if checked {
                            labels.push(option.clone());
                        } else {
                            labels.retain(|value| !value.eq_ignore_ascii_case(option));
                        }
                    }
                }
                self.draft = labels.join(", ");
                ui.add_space(SPACE_2);
                match self.buttons(ui, tokens) {
                    EditorButtons::Save => {
                        let value = if labels.is_empty() {
                            None
                        } else {
                            Some(FieldValue::List(labels))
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
            FieldKind::Relationship => {
                let mut keys: Vec<String> = self
                    .draft
                    .split(',')
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .collect();
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .id_salt("relationship-picker")
                    .show(ui, |ui| {
                        for task in engine.tasks() {
                            if task.archived {
                                continue;
                            }
                            let key = task.key();
                            let mut checked =
                                keys.iter().any(|existing| existing == &key);
                            if ui.checkbox(&mut checked, &task.title).changed() {
                                if checked {
                                    keys.push(key);
                                } else {
                                    keys.retain(|existing| existing != &key);
                                }
                            }
                        }
                    });
                self.draft = keys.join(", ");
                ui.add_space(SPACE_2);
                match self.buttons(ui, tokens) {
                    EditorButtons::Save => {
                        let value = if keys.is_empty() {
                            None
                        } else {
                            Some(FieldValue::List(keys))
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
                if self.clear_value(ui, tokens) {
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

    fn location_editor(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        field: &FieldDef,
    ) -> Option<CellEditorAction> {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add(
                TextEdit::singleline(&mut self.latitude)
                    .hint_text("Latitude")
                    .desired_width(88.0)
                    .id_salt(("cell-location-lat", &field.id)),
            )
            .accessible_name("Latitude");
            ui.add(
                TextEdit::singleline(&mut self.longitude)
                    .hint_text("Longitude")
                    .desired_width(88.0)
                    .id_salt(("cell-location-lng", &field.id)),
            )
            .accessible_name("Longitude");
        });
        ui.add_space(SPACE_1);
        ui.add(
            TextEdit::singleline(&mut self.location_label)
                .hint_text("Label (optional)")
                .desired_width(f32::INFINITY)
                .id_salt(("cell-location-label", &field.id)),
        )
        .accessible_name("Location label");

        if let Some((latitude, longitude, label)) = LocationValue::split_pasted(&self.latitude) {
            self.latitude = latitude;
            self.longitude = longitude;
            if self.location_label.trim().is_empty() {
                self.location_label = label.unwrap_or_default();
            }
        }

        ui.label(
            RichText::new("Paste lat,lng into latitude to split it.")
                .font(fonts::regular(9.5))
                .color(tokens.text_faint),
        );
        ui.add_space(SPACE_2);

        match self.buttons(ui, tokens) {
            EditorButtons::Save => {
                if self.latitude.trim().is_empty()
                    && self.longitude.trim().is_empty()
                    && self.location_label.trim().is_empty()
                {
                    return Some(CellEditorAction::SetField {
                        key: self.key.clone(),
                        field: field.id.clone(),
                        value: None,
                    });
                }
                match LocationValue::from_parts(
                    &self.latitude,
                    &self.longitude,
                    &self.location_label,
                ) {
                    Ok(location) => Some(CellEditorAction::SetField {
                        key: self.key.clone(),
                        field: field.id.clone(),
                        value: Some(FieldValue::Text(location.canonical())),
                    }),
                    Err(error) => {
                        self.error = Some(error.message().to_owned());
                        None
                    }
                }
            }
            EditorButtons::Cancel => Some(CellEditorAction::Close),
            EditorButtons::None => None,
        }
    }

    fn clear_value(&self, ui: &mut Ui, tokens: &Tokens) -> bool {
        ui.add(
            Label::new(
                RichText::new("Clear value")
                    .font(fonts::regular(10.0))
                    .color(tokens.text_faint),
            )
            .sense(egui::Sense::click()),
        )
        .clicked()
    }

    fn text_area(&mut self, ui: &mut Ui, hint: &str) -> egui::Response {
        let response = ui.add(
            TextEdit::multiline(&mut self.draft)
                .hint_text(hint)
                .desired_rows(4)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(SPACE_2);
        response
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
fn parse_points(text: &str) -> Option<Option<u32>> {
    let text = text.trim();
    if text.is_empty() {
        Some(None)
    } else {
        text.parse::<u32>().ok().map(Some)
    }
}

fn parse_estimate(text: &str) -> Option<Option<u64>> {
    let text = text.trim();
    if text.is_empty() {
        Some(None)
    } else {
        parse_duration(text).map(Some)
    }
}

/// One-shot cell editor result. The patch is deliberately inline: it lives for
/// a single frame and avoids an allocation on every edit.
#[allow(clippy::large_enum_variant)]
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

pub(crate) fn field_value_text(
    task: &maham_engine::Task,
    field: &FieldDef,
    fields: &[FieldDef],
    all_tasks: &[maham_engine::Task],
) -> String {
    maham_engine::resolved_field_value(task, field, fields, all_tasks)
        .map(|value| value.display_text())
        .unwrap_or_default()
}
