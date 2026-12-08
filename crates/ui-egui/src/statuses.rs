//! Workspace status catalogue editor.
//!
//! ClickUp keeps statuses per Space. Maham currently keeps one catalogue for
//! the whole workspace; the editor is the single place where names, colours,
//! order, kinds, and the default status change.

use egui::{
    Align2, Color32, CornerRadius, Frame, Id, Margin, Modal, RichText, Stroke, TextEdit, Ui,
};
use maham_engine::{Command, Engine, Status, StatusDef};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_SM, RADIUS_XL, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon};

/// ClickUp's status palette. Kept local so the catalogue never depends on a
/// theme's semantic colours.
const STATUS_COLORS: [&str; 12] = [
    "#87909E", "#4A9EFF", "#2ECC71", "#F5B700", "#FF7A45", "#E5484D", "#B36BFF", "#00C2A8",
    "#FF66C4", "#7C828D", "#26A4FF", "#A8D600",
];

#[derive(Debug, Clone)]
struct StatusEditor {
    id: Option<String>,
    name: String,
    color: String,
    kind: Status,
    focus: bool,
}

impl StatusEditor {
    fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            color: STATUS_COLORS[0].to_owned(),
            kind: Status::Todo,
            focus: true,
        }
    }

    fn edit(status: &StatusDef) -> Self {
        Self {
            id: Some(status.id.clone()),
            name: status.name.clone(),
            color: status.color.clone(),
            kind: status.kind,
            focus: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum StatusScope {
    #[default]
    Workspace,
    Space(String),
    Folder(String),
    List(String),
}

impl StatusScope {
    fn space(&self) -> Option<&str> {
        match self {
            StatusScope::Space(space) => Some(space),
            _ => None,
        }
    }

    fn folder(&self) -> Option<&str> {
        match self {
            StatusScope::Folder(folder) => Some(folder),
            _ => None,
        }
    }

    fn list(&self) -> Option<&str> {
        match self {
            StatusScope::List(list) => Some(list),
            _ => None,
        }
    }

    fn label(&self) -> &str {
        match self {
            StatusScope::Workspace => "Workspace",
            StatusScope::Space(space) => space,
            StatusScope::Folder(folder) => folder,
            StatusScope::List(list) => list,
        }
    }
}

#[derive(Debug, Default)]
pub struct StatusManager {
    open: bool,
    scope: StatusScope,
    editor: Option<StatusEditor>,
    confirm_delete: Option<String>,
    confirm_reset: bool,
    error: Option<String>,
    notice: Option<String>,
}

enum Action {
    Edit(String),
    Add,
    Save,
    CancelEditor,
    RequestDelete(String),
    ConfirmDelete,
    CancelDelete,
    Move(String, isize),
    MakeDefault(String),
    SetScope(StatusScope),
    RequestReset,
    ConfirmReset,
    CancelReset,
    SaveTemplate,
    ApplyTemplate(String),
    DeleteTemplate(String),
    Close,
}

impl StatusManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open_for(&mut self, space: Option<String>) {
        self.open = true;
        self.scope = match space {
            Some(space) => StatusScope::Space(space),
            None => StatusScope::Workspace,
        };
        self.editor = None;
        self.confirm_delete = None;
        self.confirm_reset = false;
        self.error = None;
        self.notice = None;
    }

    pub fn open_for_list(&mut self, list: String) {
        self.open = true;
        self.scope = StatusScope::List(list);
        self.editor = None;
        self.confirm_delete = None;
        self.confirm_reset = false;
        self.error = None;
        self.notice = None;
    }

    pub fn open_for_folder(&mut self, folder: String) {
        self.open = true;
        self.scope = StatusScope::Folder(folder);
        self.editor = None;
        self.confirm_delete = None;
        self.confirm_reset = false;
        self.error = None;
        self.notice = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, tokens: &Tokens, engine: &mut Engine) {
        if !self.open {
            return;
        }

        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            if self.editor.take().is_some() {
                // Escape closes the inline editor first.
            } else if self.confirm_delete.take().is_some() {
                // Then the delete confirmation.
            } else if self.confirm_reset {
                self.confirm_reset = false;
            } else {
                self.open = false;
                return;
            }
        }

        let space = self.scope.space().map(str::to_owned);
        let folder = self.scope.folder().map(str::to_owned);
        let list = self.scope.list().map(str::to_owned);
        let statuses = match &self.scope {
            StatusScope::Workspace => engine.config().statuses.clone(),
            StatusScope::Space(space) => engine.config().statuses_for_space(space).to_vec(),
            StatusScope::Folder(folder) => engine.config().statuses_for_folder(folder).to_vec(),
            StatusScope::List(list) => engine.config().statuses_for_list(Some(list)).to_vec(),
        };
        let inherited = match &self.scope {
            StatusScope::Workspace => false,
            StatusScope::Space(space) => !engine
                .config()
                .space_statuses
                .keys()
                .any(|name| name.eq_ignore_ascii_case(space)),
            StatusScope::Folder(folder) => !engine
                .config()
                .folder_statuses
                .keys()
                .any(|name| name.eq_ignore_ascii_case(folder)),
            StatusScope::List(list) => !engine
                .config()
                .list_statuses
                .keys()
                .any(|name| name.eq_ignore_ascii_case(list)),
        };
        let spaces = engine.spaces().to_vec();
        let folders = engine.folders().to_vec();
        let lists = engine.lists().to_vec();
        let scope_label = self.scope.label().to_owned();
        let delete_target = self
            .confirm_delete
            .as_ref()
            .and_then(|id| statuses.iter().find(|status| &status.id == id).cloned());
        let delete_fallback = delete_target.as_ref().and_then(|target| {
            statuses
                .iter()
                .find(|status| status.id != target.id && status.default)
                .or_else(|| statuses.iter().find(|status| status.id != target.id))
                .cloned()
        });
        let delete_tasks = delete_target
            .as_ref()
            .map(|target| {
                engine
                    .tasks()
                    .iter()
                    .filter(|task| {
                        if task.status != target.id {
                            return false;
                        }
                        match (&space, &folder, &list) {
                            (_, _, Some(list)) => task.list.as_deref() == Some(list.as_str()),
                            (_, Some(folder), None) => task.list.as_deref().is_some_and(|list| {
                                maham_engine::list_space(list)
                                    .zip(maham_engine::list_folder(list))
                                    .is_some_and(|(space, name)| {
                                        format!("{space}/{name}").eq_ignore_ascii_case(folder)
                                    })
                            }),
                            (Some(space), None, None) => task
                                .list
                                .as_deref()
                                .and_then(maham_engine::list_space)
                                .is_some_and(|name| name.eq_ignore_ascii_case(space)),
                            (None, None, None) => task.list.as_deref().is_none_or(|list| {
                                let space = maham_engine::list_space(list).filter(|name| {
                                    engine
                                        .config()
                                        .space_statuses
                                        .keys()
                                        .any(|key| key.eq_ignore_ascii_case(name))
                                });
                                let folder = maham_engine::list_space(list)
                                    .zip(maham_engine::list_folder(list))
                                    .map(|(space, name)| format!("{space}/{name}"))
                                    .filter(|key| {
                                        engine
                                            .config()
                                            .folder_statuses
                                            .keys()
                                            .any(|name| name.eq_ignore_ascii_case(key))
                                    });
                                space.is_none() && folder.is_none()
                            }),
                        }
                    })
                    .count()
            })
            .unwrap_or(0);
        let mut action = None;
        let mut close = false;
        let modal = Modal::new(Id::unique("status-manager"))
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
                Modal::default_area(Id::unique("status-manager"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );

        modal.show(ctx, |ui| {
            ui.set_width(460.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Statuses")
                        .font(fonts::semibold(18.0))
                        .color(tokens.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                        action = Some(Action::Close);
                    }
                });
            });
            ui.add_space(SPACE_1);
            ui.label(
                RichText::new(
                    "Statuses apply to the whole workspace, one Space, Folder, or List.",
                )
                    .font(fonts::regular(12.0))
                    .color(tokens.text_muted),
            );
            ui.add_space(SPACE_3);

            ui.horizontal(|ui| {
                widgets::field_label(ui, tokens, "Statuses for");
                ui.add_space(SPACE_1);
                let scope_button =
                    widgets::button(ui, tokens, &scope_label, ButtonStyle::Secondary, false);
                scope_button.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("Status scope: {scope_label}"),
                    )
                });
                egui::Popup::menu(&scope_button).show(|ui| {
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item_selected(
                        ui,
                        tokens,
                        Icon::Planet,
                        "Workspace",
                        tokens.text_muted,
                        matches!(self.scope, StatusScope::Workspace),
                    )
                    .clicked()
                    {
                        action = Some(Action::SetScope(StatusScope::Workspace));
                        ui.close();
                    }
                    for name in &spaces {
                        if widgets::menu_item_selected(
                            ui,
                            tokens,
                            Icon::Layers,
                            name,
                            tokens.text_muted,
                            self.scope == StatusScope::Space(name.clone()),
                        )
                        .clicked()
                        {
                            action = Some(Action::SetScope(StatusScope::Space(name.clone())));
                            ui.close();
                        }
                    }
                    if !folders.is_empty() {
                        ui.menu_button("Folders", |ui| {
                            widgets::menu_ui(ui, tokens);
                            for name in &folders {
                                if widgets::menu_item_selected(
                                    ui,
                                    tokens,
                                    Icon::Folder,
                                    name,
                                    tokens.text_muted,
                                    self.scope == StatusScope::Folder(name.clone()),
                                )
                                .clicked()
                                {
                                    action =
                                        Some(Action::SetScope(StatusScope::Folder(name.clone())));
                                    ui.close();
                                }
                            }
                        });
                    }
                    if !lists.is_empty() {
                        ui.menu_button("Lists", |ui| {
                            widgets::menu_ui(ui, tokens);
                            for name in &lists {
                                if widgets::menu_item_selected(
                                    ui,
                                    tokens,
                                    Icon::List,
                                    name,
                                    tokens.text_muted,
                                    self.scope == StatusScope::List(name.clone()),
                                )
                                .clicked()
                                {
                                    action =
                                        Some(Action::SetScope(StatusScope::List(name.clone())));
                                    ui.close();
                                }
                            }
                        });
                    }
                });
                if let Some(name) = space.as_ref().or(folder.as_ref()).or(list.as_ref()) {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if inherited {
                            ui.label(
                                RichText::new("Inherited")
                                    .font(fonts::regular(10.5))
                                    .color(tokens.text_faint),
                            );
                        } else if widgets::button(
                            ui,
                            tokens,
                            "Reset to inherited",
                            ButtonStyle::Ghost,
                            false,
                        )
                        .on_hover_text(format!(
                            "Remove the custom statuses for {name} and inherit the parent catalogue"
                        ))
                        .clicked()
                        {
                            action = Some(Action::RequestReset);
                        }
                    });
                }
            });
            if inherited {
                ui.add_space(SPACE_1);
                ui.label(
                    RichText::new(if list.is_some() {
                        "Editing a status creates a copy for this list."
                    } else if folder.is_some() {
                        "Editing a status creates a copy for this folder."
                    } else {
                        "Editing a status creates a copy for this space."
                    })
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
                );
            }
            ui.add_space(SPACE_4);

            egui::ScrollArea::vertical()
                .id_salt("status-manager-list")
                .max_height(280.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if statuses.len() <= 1 {
                        ui.label(
                            RichText::new("A catalogue needs at least one status.")
                                .font(fonts::regular(11.5))
                                .color(tokens.text_faint),
                        );
                        ui.add_space(SPACE_2);
                    }
                    for (index, status) in statuses.iter().enumerate() {
                        let row = status_row(ui, tokens, status, index, statuses.len());
                        if row.edit {
                            action = Some(Action::Edit(status.id.clone()));
                        }
                        if row.up {
                            action = Some(Action::Move(status.id.clone(), -1));
                        }
                        if row.down {
                            action = Some(Action::Move(status.id.clone(), 1));
                        }
                        if row.delete {
                            action = Some(Action::RequestDelete(status.id.clone()));
                        }
                        if row.make_default {
                            action = Some(Action::MakeDefault(status.id.clone()));
                        }
                        ui.add_space(SPACE_1);
                    }
                });

            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, "Add status", ButtonStyle::Secondary, false)
                    .clicked()
                {
                    action = Some(Action::Add);
                }
                if widgets::button(ui, tokens, "Save as template", ButtonStyle::Ghost, false)
                    .clicked()
                {
                    action = Some(Action::SaveTemplate);
                }
                let templates = engine.config().status_templates.clone();
                let templates_button =
                    widgets::button(ui, tokens, "Templates", ButtonStyle::Ghost, false);
                egui::Popup::menu(&templates_button).show(|ui| {
                    widgets::menu_ui(ui, tokens);
                    ui.label(
                        RichText::new("Status templates")
                            .font(fonts::medium(10.5))
                            .color(tokens.text_faint),
                    );
                    ui.add_space(2.0);
                    if templates.is_empty() {
                        ui.label(
                            RichText::new("No templates yet.")
                                .font(fonts::regular(11.0))
                                .color(tokens.text_faint),
                        );
                    }
                    for template in &templates {
                        if widgets::menu_item(
                            ui,
                            tokens,
                            Icon::Sliders,
                            &format!("Apply {}", template.name),
                            tokens.text,
                        )
                        .clicked()
                        {
                            action = Some(Action::ApplyTemplate(template.id.clone()));
                            ui.close();
                        }
                    }
                    if !templates.is_empty() {
                        ui.menu_button("Manage templates", |ui| {
                            widgets::menu_ui(ui, tokens);
                            for template in &templates {
                                if widgets::menu_item(
                                    ui,
                                    tokens,
                                    Icon::Trash,
                                    &format!("Delete {}", template.name),
                                    tokens.danger,
                                )
                                .clicked()
                                {
                                    action = Some(Action::DeleteTemplate(template.id.clone()));
                                    ui.close();
                                }
                            }
                        });
                    }
                });
            });

            if let Some(notice) = &self.notice {
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new(notice)
                        .font(fonts::regular(11.0))
                        .color(tokens.success),
                );
            }

            if let Some(target) = &delete_target {
                ui.add_space(SPACE_3);
                Frame::NONE
                    .fill(tokens.danger_soft)
                    .stroke(Stroke::new(1.0, tokens.danger_border))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        let detail = match (&delete_fallback, delete_tasks) {
                            (Some(fallback), 1) => {
                                format!("1 task will move to \"{}\".", fallback.name)
                            }
                            (Some(fallback), count) if count > 1 => {
                                format!("{count} tasks will move to \"{}\".", fallback.name)
                            }
                            (Some(_), _) => "No tasks use this status.".to_owned(),
                            (None, _) => "A catalogue needs at least one status.".to_owned(),
                        };
                        ui.label(
                            RichText::new(format!("Delete \"{}\"?", target.name))
                                .font(fonts::semibold(12.0))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new(detail)
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                        );
                        ui.add_space(SPACE_2);
                        ui.horizontal(|ui| {
                            if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                                .clicked()
                            {
                                action = Some(Action::CancelDelete);
                            }
                            if widgets::button(
                                ui,
                                tokens,
                                "Delete status",
                                ButtonStyle::Danger,
                                false,
                            )
                            .clicked()
                            {
                                action = Some(Action::ConfirmDelete);
                            }
                        });
                    });
            }

            if self.confirm_reset {
                if let Some(name) = space.as_ref().or(folder.as_ref()).or(list.as_ref()) {
                    ui.add_space(SPACE_3);
                    Frame::NONE
                        .fill(tokens.danger_soft)
                        .stroke(Stroke::new(1.0, tokens.danger_border))
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("Reset {name} to the inherited statuses?"))
                                    .font(fonts::semibold(12.0))
                                    .color(tokens.text),
                            );
                            ui.label(
                                RichText::new(
                                    "Tasks using a custom status move to a matching inherited status.",
                                )
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                            );
                            ui.add_space(SPACE_2);
                            ui.horizontal(|ui| {
                                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                                    .clicked()
                                {
                                    action = Some(Action::CancelReset);
                                }
                                if widgets::button(
                                    ui,
                                    tokens,
                                    "Reset statuses",
                                    ButtonStyle::Danger,
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(Action::ConfirmReset);
                                }
                            });
                        });
                }
            }

            if self.editor.is_some() {
                ui.add_space(SPACE_4);
                ui.separator();
                ui.add_space(SPACE_3);
                if let Some(editor) = self.editor.as_mut() {
                    editor_form(ui, tokens, editor, &mut action);
                }
            }

            if let Some(error) = &self.error {
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new(error)
                        .font(fonts::regular(11.0))
                        .color(tokens.danger),
                );
            }
        });

        match action {
            Some(Action::Close) => close = true,
            Some(Action::Add) => {
                self.error = None;
                self.editor = Some(StatusEditor::new());
            }
            Some(Action::Edit(id)) => {
                if let Some(status) = statuses.iter().find(|status| status.id == id) {
                    self.error = None;
                    self.editor = Some(StatusEditor::edit(status));
                }
            }
            Some(Action::CancelEditor) => {
                self.editor = None;
                self.error = None;
            }
            Some(Action::Save) => {
                if let Some(editor) = self.editor.clone() {
                    let result = match (&editor.id, &folder, &list) {
                        (Some(id), _, Some(list)) => engine.execute(Command::UpdateListStatus {
                            list: list.clone(),
                            id: id.clone(),
                            name: editor.name.clone(),
                            color: editor.color.clone(),
                            kind: editor.kind,
                        }),
                        (None, _, Some(list)) => engine.execute(Command::AddListStatus {
                            list: list.clone(),
                            name: editor.name.clone(),
                            color: editor.color.clone(),
                            kind: editor.kind,
                        }),
                        (Some(id), Some(folder), None) => {
                            engine.execute(Command::UpdateFolderStatus {
                                folder: folder.clone(),
                                id: id.clone(),
                                name: editor.name.clone(),
                                color: editor.color.clone(),
                                kind: editor.kind,
                            })
                        }
                        (None, Some(folder), None) => engine.execute(Command::AddFolderStatus {
                            folder: folder.clone(),
                            name: editor.name.clone(),
                            color: editor.color.clone(),
                            kind: editor.kind,
                        }),
                        (Some(id), None, None) => engine.execute(Command::UpdateStatus {
                            space: space.clone(),
                            id: id.clone(),
                            name: editor.name.clone(),
                            color: editor.color.clone(),
                            kind: editor.kind,
                        }),
                        (None, None, None) => engine.execute(Command::AddStatus {
                            space: space.clone(),
                            name: editor.name.clone(),
                            color: editor.color.clone(),
                            kind: editor.kind,
                        }),
                    };
                    match result {
                        Ok(_) => {
                            self.editor = None;
                            self.error = None;
                            self.notice = Some("Status saved".to_owned());
                        }
                        Err(err) => self.error = Some(err.to_string()),
                    }
                }
            }
            Some(Action::RequestDelete(id)) => {
                self.confirm_delete = Some(id);
                self.confirm_reset = false;
                self.error = None;
                self.notice = None;
            }
            Some(Action::CancelDelete) => {
                self.confirm_delete = None;
            }
            Some(Action::ConfirmDelete) => {
                if let Some(id) = self.confirm_delete.take() {
                    let result = match &list {
                        Some(list) => engine.execute(Command::DeleteListStatus {
                            list: list.clone(),
                            id,
                        }),
                        None => match &folder {
                            Some(folder) => engine.execute(Command::DeleteFolderStatus {
                                folder: folder.clone(),
                                id,
                            }),
                            None => engine.execute(Command::DeleteStatus {
                                space: space.clone(),
                                id,
                            }),
                        },
                    };
                    match result {
                        Ok(_) => {
                            self.editor = None;
                            self.error = None;
                            self.notice = Some("Status deleted".to_owned());
                        }
                        Err(err) => self.error = Some(err.to_string()),
                    }
                }
            }
            Some(Action::Move(id, offset)) => {
                let result = match &list {
                    Some(list) => engine.execute(Command::ReorderListStatus {
                        list: list.clone(),
                        id,
                        offset,
                    }),
                    None => match &folder {
                        Some(folder) => engine.execute(Command::ReorderFolderStatus {
                            folder: folder.clone(),
                            id,
                            offset,
                        }),
                        None => engine.execute(Command::ReorderStatus {
                            space: space.clone(),
                            id,
                            offset,
                        }),
                    },
                };
                if let Err(err) = result {
                    self.error = Some(err.to_string());
                }
            }
            Some(Action::MakeDefault(id)) => {
                let result = match &list {
                    Some(list) => engine.execute(Command::SetDefaultListStatus {
                        list: list.clone(),
                        id,
                    }),
                    None => match &folder {
                        Some(folder) => engine.execute(Command::SetDefaultFolderStatus {
                            folder: folder.clone(),
                            id,
                        }),
                        None => engine.execute(Command::SetDefaultStatus {
                            space: space.clone(),
                            id,
                        }),
                    },
                };
                if let Err(err) = result {
                    self.error = Some(err.to_string());
                }
            }
            Some(Action::SetScope(scope)) => {
                self.scope = scope;
                self.editor = None;
                self.confirm_delete = None;
                self.confirm_reset = false;
                self.error = None;
                self.notice = None;
            }
            Some(Action::RequestReset) => {
                self.confirm_delete = None;
                self.confirm_reset = true;
                self.error = None;
                self.notice = None;
            }
            Some(Action::CancelReset) => {
                self.confirm_reset = false;
            }
            Some(Action::SaveTemplate) => {
                let name = format!("{scope_label} template");
                match engine.execute(Command::SaveStatusTemplate {
                    name: name.clone(),
                    statuses: statuses.clone(),
                }) {
                    Ok(_) => {
                        self.error = None;
                        self.notice = Some(format!("Saved '{name}'"));
                    }
                    Err(err) => self.error = Some(err.to_string()),
                }
            }
            Some(Action::ApplyTemplate(id)) => {
                match engine.execute(Command::ApplyStatusTemplate {
                    id,
                    space: space.clone(),
                    folder: folder.clone(),
                    list: list.clone(),
                }) {
                    Ok(_) => {
                        self.editor = None;
                        self.confirm_delete = None;
                        self.confirm_reset = false;
                        self.error = None;
                        self.notice = Some("Status template applied".to_owned());
                    }
                    Err(err) => self.error = Some(err.to_string()),
                }
            }
            Some(Action::DeleteTemplate(id)) => {
                match engine.execute(Command::DeleteStatusTemplate { id }) {
                    Ok(_) => {
                        self.error = None;
                        self.notice = Some("Status template deleted".to_owned());
                    }
                    Err(err) => self.error = Some(err.to_string()),
                }
            }
            Some(Action::ConfirmReset) => {
                let result = if let Some(list) = list.clone() {
                    Some(engine.execute(Command::ResetListStatuses { list }))
                } else if let Some(folder) = folder.clone() {
                    Some(engine.execute(Command::ResetFolderStatuses { folder }))
                } else {
                    space
                        .clone()
                        .map(|space| engine.execute(Command::ResetStatuses { space }))
                };
                if let Some(result) = result {
                    match result {
                        Ok(_) => {
                            self.editor = None;
                            self.confirm_delete = None;
                            self.confirm_reset = false;
                            self.error = None;
                            self.notice = Some("Statuses now inherit their parent".to_owned());
                        }
                        Err(err) => self.error = Some(err.to_string()),
                    }
                }
            }
            None => {}
        }

        if close {
            self.open = false;
            self.editor = None;
            self.confirm_delete = None;
            self.confirm_reset = false;
            self.error = None;
        }
    }
}

struct RowAction {
    edit: bool,
    up: bool,
    down: bool,
    delete: bool,
    make_default: bool,
}

fn status_row(
    ui: &mut Ui,
    tokens: &Tokens,
    status: &StatusDef,
    index: usize,
    count: usize,
) -> RowAction {
    let mut action = RowAction {
        edit: false,
        up: false,
        down: false,
        delete: false,
        make_default: false,
    };
    let color = tokens.status_def_color(status);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 40.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_SM), tokens.panel_alt);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_SM),
        Stroke::new(1.0, tokens.border),
        egui::StrokeKind::Inside,
    );

    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(6.0, 4.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 6.0;

    child.add_enabled_ui(index > 0, |ui| {
        if widgets::icon_button_sized(
            ui,
            tokens,
            Icon::ChevronUp,
            &format!("Move {} up", status.name),
            false,
            24.0,
        )
        .clicked()
        {
            action.up = true;
        }
    });
    child.add_enabled_ui(index + 1 < count, |ui| {
        if widgets::icon_button_sized(
            ui,
            tokens,
            Icon::ChevronDown,
            &format!("Move {} down", status.name),
            false,
            24.0,
        )
        .clicked()
        {
            action.down = true;
        }
    });

    let (dot, _) = child.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    child.painter().circle_filled(dot.center(), 5.0, color);
    child.label(
        RichText::new(&status.name)
            .font(fonts::medium(13.0))
            .color(tokens.text),
    );
    if status.default {
        child.label(
            RichText::new("Default")
                .font(fonts::medium(9.5))
                .color(tokens.text_faint),
        );
    } else if child
        .add(
            egui::Button::new(
                RichText::new("Set default")
                    .font(fonts::regular(9.5))
                    .color(tokens.text_faint),
            )
            .frame(false),
        )
        .on_hover_text("Use this status for new tasks")
        .clicked()
    {
        action.make_default = true;
    }

    child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if widgets::icon_button_sized(
            ui,
            tokens,
            Icon::Trash,
            &format!("Delete {}", status.name),
            false,
            24.0,
        )
        .clicked()
        {
            action.delete = true;
        }
        if widgets::icon_button_sized(
            ui,
            tokens,
            Icon::Pencil,
            &format!("Edit {}", status.name),
            false,
            24.0,
        )
        .clicked()
        {
            action.edit = true;
        }
    });

    action
}

fn editor_form(
    ui: &mut Ui,
    tokens: &Tokens,
    editor: &mut StatusEditor,
    action: &mut Option<Action>,
) {
    ui.label(
        RichText::new(if editor.id.is_some() {
            "Edit status"
        } else {
            "New status"
        })
        .font(fonts::semibold(13.0))
        .color(tokens.text),
    );
    ui.add_space(SPACE_2);

    ui.label(
        RichText::new("Name")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add_space(SPACE_1);
    let response = ui
        .add(
            TextEdit::singleline(&mut editor.name)
                .font(fonts::regular(13.0))
                .text_color(tokens.text)
                .hint_text("Status name")
                .margin(Margin::symmetric(10, 8))
                .desired_width(f32::INFINITY)
                .id_salt("status-manager-name"),
        )
        .accessible_name("Status name");
    if editor.focus {
        response.request_focus();
        editor.focus = false;
    }
    ui.add_space(SPACE_3);

    ui.label(
        RichText::new("Type")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add_space(SPACE_1);
    let kinds = [
        (Status::Todo, "Not started"),
        (Status::InProgress, "Active"),
        (Status::Done, "Closed"),
    ];
    let options: Vec<(&str, Option<Color32>)> = kinds
        .iter()
        .map(|(kind, label)| (*label, Some(tokens.status_color(*kind))))
        .collect();
    let selected = kinds.iter().position(|(kind, _)| *kind == editor.kind);
    if let Some(index) = widgets::segmented(ui, tokens, "status-manager-kind", &options, selected) {
        editor.kind = kinds[index].0;
    }
    ui.add_space(SPACE_3);

    ui.label(
        RichText::new("Colour")
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    ui.add_space(SPACE_1);
    for row in 0..2 {
        ui.horizontal(|ui| {
            for column in 0..6 {
                let index = row * 6 + column;
                let Some(hex) = STATUS_COLORS.get(index) else {
                    continue;
                };
                let color = crate::theme::parse_color(hex).unwrap_or(tokens.text_faint);
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(30.0, 26.0), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, *hex == editor.color, hex)
                });
                let selected = *hex == editor.color;
                if selected {
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(RADIUS_SM),
                        Stroke::new(2.0, tokens.text),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.painter()
                    .rect_filled(rect.shrink(5.0), CornerRadius::same(3), color);
                if response.clicked() {
                    editor.color = (*hex).to_owned();
                }
            }
        });
        ui.add_space(SPACE_1);
    }

    ui.add_space(SPACE_2);
    ui.horizontal(|ui| {
        if widgets::button(ui, tokens, "Save", ButtonStyle::Primary, false).clicked() {
            *action = Some(Action::Save);
        }
        if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
            *action = Some(Action::CancelEditor);
        }
    });
}
