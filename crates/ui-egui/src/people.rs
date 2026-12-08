//! The local People directory.
//!
//! Tasks keep storing assignee names in Markdown. This page manages the
//! workspace registry that supplies stable colours, titles, and contact data.

use egui::{
    Align2, Color32, CornerRadius, Frame, Id, Layout, Margin, Modal, RichText, Sense, Stroke,
    TextEdit, Ui,
};
use maham_engine::{Command, Engine, Person, Task};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_SM, RADIUS_XL, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

const PERSON_COLORS: [&str; 12] = [
    "#7B68EE", "#4A9EFF", "#2ECC71", "#F5B700", "#FF7A45", "#E5484D", "#B36BFF", "#00C2A8",
    "#FF66C4", "#7C828D", "#26A4FF", "#A8D600",
];

/// A request from the page that belongs to the app shell rather than the
/// People directory: switching to a task list is navigation, not a registry
/// mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeoplePageAction {
    /// Show every task assigned to the person in All Tasks.
    ViewTasks { person: String },
    /// Open one assigned task in All Tasks.
    OpenTask { person: String, key: String },
}

#[derive(Debug, Clone)]
struct PersonEditor {
    id: Option<String>,
    name: String,
    title: String,
    email: String,
    color: String,
    focus: bool,
}

impl PersonEditor {
    fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            title: String::new(),
            email: String::new(),
            color: PERSON_COLORS[0].to_owned(),
            focus: true,
        }
    }

    fn edit(person: &Person) -> Self {
        Self {
            id: Some(person.id.clone()),
            name: person.name.clone(),
            title: person.title.clone(),
            email: person.email.clone(),
            color: person.color.clone(),
            focus: true,
        }
    }
}

#[derive(Debug, Default)]
pub struct PeoplePage {
    /// Add-person modal state. Editing happens inline in the profile card.
    editor: Option<PersonEditor>,
    profile: Option<PersonEditor>,
    delete: Option<String>,
    selected: Option<String>,
    error: Option<String>,
    profile_error: Option<String>,
}

enum Action {
    Add,
    Select(String),
    Edit(String),
    SaveAdd,
    CancelAdd,
    SaveProfile,
    CancelProfile,
    SetActive { id: String, active: bool },
    SetKind { id: String, kind: String },
    StartDelete(String),
    ConfirmDelete,
    CancelDelete,
    ViewTasks(String),
    OpenTask { person: String, key: String },
}

/// Assignment counts and the most recently created tasks for one person.
#[derive(Debug, Default, PartialEq)]
struct PersonTaskSummary<'a> {
    total: usize,
    open: usize,
    completed: usize,
    recent: Vec<&'a Task>,
}

impl PeoplePage {
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens the Add person modal, for example from the command palette.
    pub fn open_add(&mut self) {
        self.editor = Some(PersonEditor::new());
        self.error = None;
    }

    /// Selects one person, used when a search result opens their profile.
    pub fn open_person(&mut self, id: &str) {
        self.selected = Some(id.to_owned());
        self.profile = None;
        self.profile_error = None;
        self.error = None;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        tasks: &[Task],
        toast: &mut ToastState,
    ) -> Option<PeoplePageAction> {
        let mut action = None;
        let mut navigation = None;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("People")
                        .font(fonts::semibold(20.0))
                        .color(tokens.text),
                );
                ui.label(
                    RichText::new("Local teammates used by assignees and workload.")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, tokens, "Add person", ButtonStyle::Primary, false).clicked()
                {
                    action = Some(Action::Add);
                }
            });
        });
        ui.add_space(SPACE_4);

        if let Some(id) = &self.delete {
            if let Some(person) = engine
                .people()
                .iter()
                .find(|person| &person.id == id)
                .cloned()
            {
                Frame::NONE
                    .fill(tokens.danger_soft)
                    .stroke(Stroke::new(1.0, tokens.danger_border))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("Remove {}?", person.name))
                                .font(fonts::semibold(12.5))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new("Their assignments will be cleared from every task.")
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
                            if widgets::button(ui, tokens, "Remove", ButtonStyle::Danger, false)
                                .clicked()
                            {
                                action = Some(Action::ConfirmDelete);
                            }
                        });
                    });
                ui.add_space(SPACE_3);
            } else {
                self.delete = None;
            }
        }

        let people = engine.people().to_vec();
        if people.is_empty() {
            ui.label(
                RichText::new("No people yet.")
                    .font(fonts::regular(12.0))
                    .color(tokens.text_faint),
            );
            return None;
        }

        if self
            .selected
            .as_ref()
            .is_some_and(|id| !people.iter().any(|person| &person.id == id))
        {
            self.selected = None;
            self.profile = None;
            self.profile_error = None;
        }
        if self
            .profile
            .as_ref()
            .and_then(|editor| editor.id.as_ref())
            .is_some_and(|id| !people.iter().any(|person| &person.id == id))
        {
            self.profile = None;
            self.profile_error = None;
        }

        let selected = self
            .selected
            .as_ref()
            .and_then(|id| people.iter().find(|person| &person.id == id))
            .cloned();
        let mut delete_confirm = self.delete.clone();
        let width = ui.available_width();
        let height = ui.available_height().max(320.0);
        let list_width = (width * 0.34).clamp(320.0, 440.0);
        let detail_width = (width - list_width - SPACE_4).max(0.0);

        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(list_width, height),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("people-list")
                        .auto_shrink([false, false])
                        .max_height(height)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = SPACE_2;
                            for person in &people {
                                let summary = person_task_summary(tasks, &person.name);
                                let selected = self.selected.as_deref() == Some(person.id.as_str());
                                let width = ui.available_width();
                                let inactive = !person.is_active();
                                let (rect, response) =
                                    ui.allocate_exact_size(egui::vec2(width, 58.0), Sense::click());
                                let accessible_name = if person.is_agent() {
                                    format!("{} — AI agent", person.name)
                                } else if inactive {
                                    format!("{} · Inactive", person.name)
                                } else {
                                    person.name.clone()
                                };
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        &accessible_name,
                                    )
                                });
                                let response =
                                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                                let fill = if selected {
                                    tokens.accent_soft
                                } else if response.hovered() {
                                    tokens.panel_hover
                                } else {
                                    tokens.card
                                };
                                ui.painter()
                                    .rect_filled(rect, CornerRadius::same(RADIUS_SM), fill);
                                ui.painter().rect_stroke(
                                    rect,
                                    CornerRadius::same(RADIUS_SM),
                                    Stroke::new(
                                        1.0,
                                        if selected {
                                            tokens.accent_border
                                        } else {
                                            tokens.border
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                let color = crate::theme::parse_color(&person.color)
                                    .unwrap_or(tokens.accent);
                                let avatar = egui::pos2(rect.left() + 28.0, rect.center().y);
                                ui.painter().circle_filled(
                                    avatar,
                                    16.0,
                                    if inactive {
                                        color.gamma_multiply(0.45)
                                    } else {
                                        color
                                    },
                                );
                                ui.painter().text(
                                    avatar,
                                    Align2::CENTER_CENTER,
                                    person_initials(&person.name),
                                    fonts::semibold(11.0),
                                    Color32::WHITE,
                                );
                                let mut detail = person.title.clone();
                                if !person.email.is_empty() {
                                    if !detail.is_empty() {
                                        detail.push_str(" · ");
                                    }
                                    detail.push_str(&person.email);
                                }
                                let text_clip = egui::Rect::from_min_max(
                                    egui::pos2(rect.left() + 54.0, rect.top()),
                                    egui::pos2(rect.right() - 146.0, rect.bottom()),
                                );
                                let painter = ui.painter().with_clip_rect(text_clip);
                                let name_label = if person.is_agent() {
                                    format!("{}  ·  AI", person.name)
                                } else {
                                    person.name.clone()
                                };
                                painter.text(
                                    egui::pos2(rect.left() + 54.0, rect.top() + 21.0),
                                    Align2::LEFT_CENTER,
                                    &name_label,
                                    fonts::medium(13.0),
                                    if inactive {
                                        tokens.text_muted
                                    } else {
                                        tokens.text
                                    },
                                );
                                let mut detail_left = rect.left() + 54.0;
                                if inactive {
                                    let badge = egui::Rect::from_min_size(
                                        egui::pos2(detail_left, rect.top() + 31.0),
                                        egui::vec2(56.0, 16.0),
                                    );
                                    painter.rect_filled(
                                        badge,
                                        CornerRadius::same(4),
                                        tokens.panel_alt,
                                    );
                                    painter.rect_stroke(
                                        badge,
                                        CornerRadius::same(4),
                                        Stroke::new(1.0, tokens.border),
                                        egui::StrokeKind::Inside,
                                    );
                                    painter.text(
                                        badge.center(),
                                        Align2::CENTER_CENTER,
                                        "Inactive",
                                        fonts::medium(9.0),
                                        tokens.text_faint,
                                    );
                                    detail_left += 64.0;
                                }
                                if !detail.is_empty() {
                                    painter.text(
                                        egui::pos2(detail_left, rect.top() + 39.0),
                                        Align2::LEFT_CENTER,
                                        detail,
                                        fonts::regular(11.0),
                                        tokens.text_muted,
                                    );
                                }
                                ui.painter().text(
                                    egui::pos2(rect.right() - 92.0, rect.center().y),
                                    Align2::RIGHT_CENTER,
                                    if summary.total == 1 {
                                        "1 task".to_owned()
                                    } else {
                                        format!("{} tasks", summary.total)
                                    },
                                    fonts::regular(11.0),
                                    tokens.text_faint,
                                );

                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(rect.shrink2(egui::vec2(8.0, 8.0)))
                                        .layout(Layout::right_to_left(egui::Align::Center)),
                                );
                                child.spacing_mut().item_spacing.x = 4.0;
                                let can_delete = people.len() > 1;
                                child.add_enabled_ui(can_delete, |ui| {
                                    if widgets::icon_button_sized(
                                        ui,
                                        tokens,
                                        Icon::Trash,
                                        &format!("Delete {}", person.name),
                                        false,
                                        28.0,
                                    )
                                    .clicked()
                                    {
                                        delete_confirm = Some(person.id.clone());
                                    }
                                });
                                if widgets::icon_button_sized(
                                    &mut child,
                                    tokens,
                                    Icon::Pencil,
                                    &format!("Edit {}", person.name),
                                    false,
                                    28.0,
                                )
                                .clicked()
                                {
                                    action = Some(Action::Edit(person.id.clone()));
                                }
                                if response.clicked() {
                                    action = Some(Action::Select(person.id.clone()));
                                }
                            }
                        });
                },
            );
            ui.add_space(SPACE_4);
            ui.allocate_ui_with_layout(
                egui::vec2(detail_width, height),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    if let Some(person) = &selected {
                        egui::ScrollArea::vertical()
                            .id_salt("person-profile")
                            .auto_shrink([false, false])
                            .max_height(height)
                            .show(ui, |ui| {
                                if let Some(chosen) =
                                    self.show_profile(ui, tokens, tasks, person, people.len() > 1)
                                {
                                    action = Some(chosen);
                                }
                            });
                    } else {
                        show_empty_profile(ui, tokens);
                    }
                },
            );
        });
        self.delete = delete_confirm;

        if let Some(editor) = self.editor.as_mut() {
            let modal = Modal::new(Id::unique("person-editor"))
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
                    Modal::default_area(Id::unique("person-editor"))
                        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
                );
            modal.show(ui.ctx(), |ui| {
                ui.set_width(420.0);
                ui.label(
                    RichText::new("Add person")
                        .font(fonts::semibold(18.0))
                        .color(tokens.text),
                );
                ui.add_space(SPACE_3);
                let name = person_field(
                    ui,
                    tokens,
                    "Name",
                    "Full name",
                    &mut editor.name,
                    "person-name",
                    "Person name",
                );
                if editor.focus {
                    name.request_focus();
                    editor.focus = false;
                }
                person_field(
                    ui,
                    tokens,
                    "Title",
                    "Role or title",
                    &mut editor.title,
                    "person-title",
                    "Person title",
                );
                person_field(
                    ui,
                    tokens,
                    "Email",
                    "name@example.com",
                    &mut editor.email,
                    "person-email",
                    "Person email",
                );
                ui.add_space(SPACE_3);
                ui.label(
                    RichText::new("Colour")
                        .font(fonts::medium(11.0))
                        .color(tokens.text_muted),
                );
                ui.add_space(SPACE_1);
                color_swatches(ui, tokens, &mut editor.color, "Colour");
                if let Some(error) = &self.error {
                    ui.add_space(SPACE_1);
                    ui.label(
                        RichText::new(error)
                            .font(fonts::regular(11.0))
                            .color(tokens.danger),
                    );
                }
                ui.add_space(SPACE_3);
                ui.horizontal(|ui| {
                    if widgets::button(ui, tokens, "Save", ButtonStyle::Primary, false).clicked() {
                        action = Some(Action::SaveAdd);
                    }
                    if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                        action = Some(Action::CancelAdd);
                    }
                });
            });
        }

        match action {
            Some(Action::Add) => {
                self.error = None;
                self.editor = Some(PersonEditor::new());
            }
            Some(Action::Select(id)) => {
                if self.selected.as_deref() != Some(id.as_str()) {
                    self.profile = None;
                    self.profile_error = None;
                }
                self.selected = Some(id);
            }
            Some(Action::Edit(id)) => {
                if let Some(person) = engine.people().iter().find(|person| person.id == id) {
                    self.selected = Some(person.id.clone());
                    self.profile = Some(PersonEditor::edit(person));
                    self.profile_error = None;
                }
            }
            Some(Action::SaveAdd) => {
                if let Some(editor) = self.editor.clone() {
                    match engine.execute(Command::AddPerson {
                        name: editor.name.clone(),
                        email: editor.email.clone(),
                        title: editor.title.clone(),
                        color: editor.color.clone(),
                    }) {
                        Ok(outcome) => {
                            self.editor = None;
                            self.error = None;
                            if let Some(notice) = outcome.notice {
                                toast.success(notice);
                            }
                        }
                        Err(err) => self.error = Some(err.to_string()),
                    }
                }
            }
            Some(Action::CancelAdd) => {
                self.editor = None;
                self.error = None;
            }
            Some(Action::SaveProfile) => {
                if let Some(editor) = self.profile.clone() {
                    let Some(id) = editor.id.clone() else {
                        self.profile = None;
                        return navigation;
                    };
                    match engine.execute(Command::UpdatePerson {
                        id: id.clone(),
                        name: editor.name.clone(),
                        email: editor.email.clone(),
                        title: editor.title.clone(),
                        color: editor.color.clone(),
                    }) {
                        Ok(outcome) => {
                            self.profile = None;
                            self.profile_error = None;
                            self.selected = Some(id);
                            if let Some(notice) = outcome.notice {
                                toast.success(notice);
                            }
                        }
                        Err(err) => self.profile_error = Some(err.to_string()),
                    }
                }
            }
            Some(Action::CancelProfile) => {
                self.profile = None;
                self.profile_error = None;
            }
            Some(Action::SetActive { id, active }) => {
                match engine.execute(Command::SetPersonActive { id, active }) {
                    Ok(outcome) => {
                        if let Some(notice) = outcome.notice {
                            toast.success(notice);
                        }
                    }
                    Err(err) => toast.error(format!("Could not update person: {err}")),
                }
            }
            Some(Action::SetKind { id, kind }) => {
                match engine.execute(Command::SetPersonKind { id, kind }) {
                    Ok(outcome) => {
                        if let Some(notice) = outcome.notice {
                            toast.success(notice);
                        }
                    }
                    Err(err) => toast.error(format!("Could not update person: {err}")),
                }
            }
            Some(Action::StartDelete(id)) => self.delete = Some(id),
            Some(Action::ConfirmDelete) => {
                if let Some(id) = self.delete.take() {
                    let was_selected = self.selected.as_deref() == Some(id.as_str());
                    match engine.execute(Command::DeletePerson { id }) {
                        Ok(outcome) => {
                            if was_selected {
                                self.selected = None;
                                self.profile = None;
                                self.profile_error = None;
                            }
                            self.error = None;
                            if let Some(notice) = outcome.notice {
                                toast.success(notice);
                            }
                        }
                        Err(err) => toast.error(format!("Could not remove person: {err}")),
                    }
                }
            }
            Some(Action::CancelDelete) => {
                self.delete = None;
            }
            Some(Action::ViewTasks(person)) => {
                navigation = Some(PeoplePageAction::ViewTasks { person });
            }
            Some(Action::OpenTask { person, key }) => {
                navigation = Some(PeoplePageAction::OpenTask { person, key });
            }
            None => {}
        }

        navigation
    }

    fn show_profile(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        tasks: &[Task],
        person: &Person,
        can_delete: bool,
    ) -> Option<Action> {
        let mut action = None;
        let mut editor = self.profile.take();
        if editor
            .as_ref()
            .and_then(|editor| editor.id.as_deref())
            .is_some_and(|id| id != person.id)
        {
            editor = None;
        }
        let profile_error = self.profile_error.take();
        let summary = person_task_summary(tasks, &person.name);
        let color = crate::theme::parse_color(&person.color).unwrap_or(tokens.accent);
        let inactive = !person.is_active();

        Frame::NONE
            .fill(tokens.card)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(CornerRadius::same(RADIUS_XL))
            .inner_margin(Margin::same(20))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(editor) = editor.as_mut() {
                    let editor_color =
                        crate::theme::parse_color(&editor.color).unwrap_or(tokens.accent);
                    ui.horizontal_top(|ui| {
                        person_avatar(ui, &editor.name, editor_color, 56.0);
                        ui.add_space(SPACE_3);
                        ui.vertical(|ui| {
                            let name = person_field(
                                ui,
                                tokens,
                                "Name",
                                "Full name",
                                &mut editor.name,
                                "profile-name",
                                "Profile name",
                            );
                            if editor.focus {
                                name.request_focus();
                                editor.focus = false;
                            }
                            person_field(
                                ui,
                                tokens,
                                "Title",
                                "Role or title",
                                &mut editor.title,
                                "profile-title",
                                "Profile title",
                            );
                            person_field(
                                ui,
                                tokens,
                                "Email",
                                "name@example.com",
                                &mut editor.email,
                                "profile-email",
                                "Profile email",
                            );
                        });
                    });
                    ui.add_space(SPACE_3);
                    ui.label(
                        RichText::new("Colour")
                            .font(fonts::medium(11.0))
                            .color(tokens.text_muted),
                    );
                    ui.add_space(SPACE_1);
                    color_swatches(ui, tokens, &mut editor.color, "Profile colour");
                    if let Some(error) = &profile_error {
                        ui.add_space(SPACE_1);
                        ui.label(
                            RichText::new(error)
                                .font(fonts::regular(11.0))
                                .color(tokens.danger),
                        );
                    }
                    ui.add_space(SPACE_3);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, tokens, "Save", ButtonStyle::Primary, false)
                            .clicked()
                        {
                            action = Some(Action::SaveProfile);
                        }
                        if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                            .clicked()
                        {
                            action = Some(Action::CancelProfile);
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        person_avatar(
                            ui,
                            &person.name,
                            if inactive {
                                color.gamma_multiply(0.55)
                            } else {
                                color
                            },
                            56.0,
                        );
                        ui.add_space(SPACE_3);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&person.name)
                                        .font(fonts::semibold(20.0))
                                        .color(if inactive {
                                            tokens.text_muted
                                        } else {
                                            tokens.text
                                        }),
                                );
                                if person.is_agent() {
                                    ui.label(
                                        RichText::new("AI agent")
                                            .font(fonts::medium(10.5))
                                            .color(tokens.accent),
                                    );
                                }
                                if inactive {
                                    inactive_badge(ui, tokens);
                                }
                            });
                            ui.label(
                                RichText::new(if person.title.is_empty() {
                                    "No title"
                                } else {
                                    &person.title
                                })
                                .font(fonts::regular(12.5))
                                .color(
                                    if person.title.is_empty() {
                                        tokens.text_faint
                                    } else {
                                        tokens.text_muted
                                    },
                                ),
                            );
                            ui.label(
                                RichText::new(if person.email.is_empty() {
                                    "No email"
                                } else {
                                    &person.email
                                })
                                .font(fonts::regular(12.0))
                                .color(
                                    if person.email.is_empty() {
                                        tokens.text_faint
                                    } else {
                                        tokens.text_muted
                                    },
                                ),
                            );
                            ui.add_space(SPACE_1);
                            ui.horizontal(|ui| {
                                let (swatch, _) =
                                    ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
                                ui.painter().circle_filled(swatch.center(), 6.0, color);
                                ui.label(
                                    RichText::new(format!("Colour {}", person.color))
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_faint),
                                );
                            });
                        });
                    });
                    ui.add_space(SPACE_3);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, tokens, "View tasks", ButtonStyle::Primary, false)
                            .clicked()
                        {
                            action = Some(Action::ViewTasks(person.name.clone()));
                        }
                        if widgets::button(
                            ui,
                            tokens,
                            "Edit profile",
                            ButtonStyle::Secondary,
                            false,
                        )
                        .clicked()
                        {
                            action = Some(Action::Edit(person.id.clone()));
                        }
                        if widgets::button(
                            ui,
                            tokens,
                            if person.is_agent() {
                                "Mark as person"
                            } else {
                                "Mark as AI agent"
                            },
                            ButtonStyle::Secondary,
                            false,
                        )
                        .clicked()
                        {
                            action = Some(Action::SetKind {
                                id: person.id.clone(),
                                kind: if person.is_agent() {
                                    "person".to_owned()
                                } else {
                                    "agent".to_owned()
                                },
                            });
                        }
                        if widgets::button(
                            ui,
                            tokens,
                            if inactive { "Reactivate" } else { "Deactivate" },
                            ButtonStyle::Secondary,
                            false,
                        )
                        .clicked()
                        {
                            action = Some(Action::SetActive {
                                id: person.id.clone(),
                                active: inactive,
                            });
                        }
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(can_delete, |ui| {
                                if widgets::button(
                                    ui,
                                    tokens,
                                    "Delete person",
                                    ButtonStyle::Danger,
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(Action::StartDelete(person.id.clone()));
                                }
                            });
                        });
                    });
                }

                ui.add_space(SPACE_4);
                ui.separator();
                ui.add_space(SPACE_3);
                person_stats(ui, tokens, &summary);
                ui.add_space(SPACE_4);
                ui.label(
                    RichText::new("Recent tasks")
                        .font(fonts::semibold(13.0))
                        .color(tokens.text),
                );
                ui.add_space(SPACE_2);
                if summary.recent.is_empty() {
                    ui.label(
                        RichText::new("No tasks assigned yet.")
                            .font(fonts::regular(12.0))
                            .color(tokens.text_faint),
                    );
                } else {
                    for task in &summary.recent {
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 36.0),
                            Sense::click(),
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, &task.title)
                        });
                        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if response.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(RADIUS_SM),
                                tokens.panel_hover,
                            );
                        }
                        let status = tokens.task_status_color(task);
                        let dot = egui::pos2(rect.left() + 8.0, rect.center().y);
                        if task.is_done() {
                            ui.painter().circle_filled(dot, 4.5, status);
                            ui.painter().circle_filled(dot, 2.0, tokens.card);
                        } else {
                            ui.painter()
                                .circle_stroke(dot, 4.5, Stroke::new(1.5, status));
                        }
                        let text_clip = egui::Rect::from_min_max(
                            egui::pos2(rect.left() + 20.0, rect.top()),
                            egui::pos2(rect.right() - 130.0, rect.bottom()),
                        );
                        ui.painter().with_clip_rect(text_clip).text(
                            egui::pos2(rect.left() + 20.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            &task.title,
                            fonts::medium(12.0),
                            if task.is_done() {
                                tokens.text_muted
                            } else {
                                tokens.text
                            },
                        );
                        ui.painter().text(
                            egui::pos2(rect.right() - 6.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            task.status_label(),
                            fonts::regular(11.0),
                            tokens.text_faint,
                        );
                        if response.clicked() {
                            action = Some(Action::OpenTask {
                                person: person.name.clone(),
                                key: task.key(),
                            });
                        }
                    }
                }
            });

        self.profile = editor;
        self.profile_error = profile_error;
        action
    }
}

fn person_field(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    hint: &str,
    value: &mut String,
    id_salt: &str,
    accessible_name: &str,
) -> egui::Response {
    ui.add_space(SPACE_1);
    ui.label(
        RichText::new(label)
            .font(fonts::medium(11.0))
            .color(tokens.text_muted),
    );
    let response = ui
        .add(
            TextEdit::singleline(value)
                .font(fonts::regular(13.0))
                .hint_text(hint)
                .margin(Margin::symmetric(10, 8))
                .desired_width(f32::INFINITY)
                .id_salt(id_salt),
        )
        .accessible_name(accessible_name);
    ui.add_space(SPACE_2);
    response
}

fn color_swatches(ui: &mut Ui, tokens: &Tokens, selected: &mut String, prefix: &str) {
    for row in 0..2 {
        ui.horizontal(|ui| {
            for column in 0..6 {
                let index = row * 6 + column;
                let Some(hex) = PERSON_COLORS.get(index) else {
                    continue;
                };
                let color = crate::theme::parse_color(hex).unwrap_or(tokens.accent);
                let (rect, swatch) = ui.allocate_exact_size(egui::vec2(30.0, 26.0), Sense::click());
                swatch.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{prefix} {hex}"))
                });
                if *hex == selected.as_str() {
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
                    *selected = (*hex).to_owned();
                }
            }
        });
        ui.add_space(SPACE_1);
    }
}

fn inactive_badge(ui: &mut Ui, tokens: &Tokens) {
    Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin::symmetric(7, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Inactive")
                    .font(fonts::medium(10.0))
                    .color(tokens.text_faint),
            );
        });
}

fn person_avatar(ui: &mut Ui, name: &str, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, color);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        person_initials(name),
        fonts::semibold(size * 0.32),
        Color32::WHITE,
    );
}

fn person_stats(ui: &mut Ui, tokens: &Tokens, summary: &PersonTaskSummary<'_>) {
    let gap = SPACE_2;
    let width = ((ui.available_width() - gap * 2.0) / 3.0).max(80.0);
    ui.horizontal(|ui| {
        let stats = [
            ("Total", summary.total, tokens.text),
            ("Open", summary.open, tokens.info),
            ("Completed", summary.completed, tokens.success),
        ];
        for (index, (label, value, color)) in stats.into_iter().enumerate() {
            if index > 0 {
                ui.add_space(gap);
            }
            ui.allocate_ui_with_layout(
                egui::vec2(width, 60.0),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    Frame::NONE
                        .fill(tokens.panel_alt)
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_min_width(width - 24.0);
                            ui.label(
                                RichText::new(value.to_string())
                                    .font(fonts::semibold(20.0))
                                    .color(color),
                            );
                            ui.label(
                                RichText::new(label)
                                    .font(fonts::regular(11.0))
                                    .color(tokens.text_muted),
                            );
                        });
                },
            );
        }
    });
}

fn show_empty_profile(ui: &mut Ui, tokens: &Tokens) {
    Frame::NONE
        .fill(tokens.card)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_XL))
        .inner_margin(Margin::same(24))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_space(56.0);
            ui.vertical_centered(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), Sense::hover());
                ui.painter().rect(
                    rect,
                    CornerRadius::same(RADIUS_SM),
                    tokens.panel_alt,
                    Stroke::new(1.0, tokens.border),
                    egui::StrokeKind::Inside,
                );
                widgets::paint_icon(
                    ui.painter(),
                    egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0)),
                    Icon::Users,
                    tokens.text_muted,
                    Color32::TRANSPARENT,
                );
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new("Select a person")
                        .font(fonts::semibold(15.0))
                        .color(tokens.text),
                );
                ui.label(
                    RichText::new("Choose someone from the list to see their profile and tasks.")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
            });
            ui.add_space(56.0);
        });
}

fn person_task_summary<'a>(tasks: &'a [Task], name: &str) -> PersonTaskSummary<'a> {
    let mut assigned: Vec<&Task> = tasks
        .iter()
        .filter(|task| {
            task.assignees
                .iter()
                .any(|assignee| assignee.eq_ignore_ascii_case(name))
        })
        .collect();
    let total = assigned.len();
    let completed = assigned.iter().filter(|task| task.is_done()).count();
    assigned.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| a.key().cmp(&b.key()))
    });
    assigned.truncate(5);
    PersonTaskSummary {
        total,
        open: total - completed,
        completed,
        recent: assigned,
    }
}

pub(crate) fn person_initials(name: &str) -> String {
    let mut parts = name.split_whitespace();
    let first = parts.next().unwrap_or("");
    let last = parts.last().unwrap_or("");
    let mut initials = String::new();
    if let Some(ch) = first.chars().next() {
        initials.push(ch.to_ascii_uppercase());
    }
    if !last.is_empty() && last != first {
        if let Some(ch) = last.chars().next() {
            initials.push(ch.to_ascii_uppercase());
        }
    }
    if initials.is_empty() {
        "?".to_owned()
    } else {
        initials
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use maham_engine::Status;

    fn task(id: &str, day: u32, done: bool, assignees: &[&str]) -> Task {
        let created_at = NaiveDate::from_ymd_opt(2026, 12, day)
            .expect("valid test date")
            .and_hms_opt(12, 0, 0)
            .expect("valid test time")
            .and_utc();
        let mut task = Task::new(id, format!("Task {id}"), created_at);
        task.assignees = assignees.iter().map(|name| (*name).to_owned()).collect();
        task.status_kind = if done { Status::Done } else { Status::Todo };
        task
    }

    #[test]
    fn person_task_summary_counts_and_orders_recent_tasks() {
        let tasks = vec![
            task("oldest", 1, false, &["Layla Haddad"]),
            task("done-2", 2, true, &["Layla Haddad"]),
            task("third", 3, false, &["layla haddad"]),
            task("fourth", 4, false, &["Layla Haddad"]),
            task("done-5", 5, true, &["Layla Haddad"]),
            task("sixth", 6, false, &["Layla Haddad"]),
            task("newest", 7, true, &["Layla Haddad"]),
            task("someone-else", 8, false, &["You"]),
        ];

        let summary = person_task_summary(&tasks, "Layla Haddad");

        assert_eq!(summary.total, 7);
        assert_eq!(summary.open, 4);
        assert_eq!(summary.completed, 3);
        let recent: Vec<&str> = summary.recent.iter().map(|task| task.id.as_str()).collect();
        assert_eq!(recent, vec!["newest", "sixth", "done-5", "fourth", "third"]);
    }

    #[test]
    fn person_task_summary_handles_no_assignments() {
        let tasks = vec![task("other", 1, false, &["You"])];

        let summary = person_task_summary(&tasks, "Layla Haddad");

        assert_eq!(
            summary,
            PersonTaskSummary {
                total: 0,
                open: 0,
                completed: 0,
                recent: Vec::new(),
            }
        );
    }
}
