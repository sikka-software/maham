//! Read-only overview for one Space: metadata, folder/list breakdown, and recent work.

use egui::{Align2, CornerRadius, Frame, Id, Margin, Modal, RichText, Stroke, Ui};
use maham_engine::{list_folder, list_name, list_space, Engine, Task};

use crate::fonts;
use crate::formats::Formats;
use crate::theme::{Tokens, RADIUS_LG, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpaceOverviewAction {
    Close,
    OpenSettings(String),
    OpenList(String),
    OpenFolder(String),
}

#[derive(Debug, Default)]
pub struct SpaceOverview {
    open: bool,
    space: Option<String>,
}

impl SpaceOverview {
    pub fn open(&mut self, space: &str) {
        self.open = true;
        self.space = Some(space.to_owned());
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &Engine,
        formats: Formats,
    ) -> Option<SpaceOverviewAction> {
        if !self.open {
            return None;
        }
        let Some(space) = self.space.clone() else {
            self.open = false;
            return None;
        };
        if !engine.spaces().iter().any(|existing| existing == &space) {
            self.open = false;
            return None;
        }
        let meta = engine
            .config()
            .space_meta
            .get(&space)
            .cloned()
            .unwrap_or_default();
        let folders: Vec<String> = engine
            .folders()
            .iter()
            .filter(|folder| list_space(folder) == Some(space.as_str()))
            .cloned()
            .collect();
        let lists: Vec<String> = engine
            .lists()
            .iter()
            .filter(|list| list_space(list) == Some(space.as_str()))
            .cloned()
            .collect();
        let mut by_list: Vec<(String, usize, usize)> = Vec::new();
        let mut tasks: Vec<&Task> = Vec::new();
        for list in &lists {
            let list_tasks: Vec<&Task> = engine
                .tasks()
                .iter()
                .filter(|task| task.list.as_deref() == Some(list.as_str()) && !task.archived)
                .collect();
            let open = list_tasks.iter().filter(|task| !task.is_done()).count();
            by_list.push((list.clone(), list_tasks.len(), open));
            tasks.extend(list_tasks);
        }
        let total = tasks.len();
        let completed = tasks.iter().filter(|task| task.is_done()).count();
        let open = total.saturating_sub(completed);
        let today = engine.today();
        let overdue = tasks
            .iter()
            .filter(|task| !task.is_done() && task.due_date.is_some_and(|due| due < today))
            .count();
        let mut recent = tasks.clone();
        recent.sort_by_key(|task| std::cmp::Reverse(task.created_at));
        recent.truncate(5);

        let mut action = None;
        let modal = Modal::new(Id::unique("space-overview"))
            .backdrop_color(tokens.overlay)
            .frame(
                Frame::NONE
                    .fill(tokens.card)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(CornerRadius::same(RADIUS_LG))
                    .inner_margin(Margin::same(20))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 16],
                        blur: 48,
                        spread: 0,
                        color: tokens.shadow,
                    }),
            )
            .area(
                Modal::default_area(Id::unique("space-overview"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        modal.show(ctx, |ui| {
            ui.set_width(560.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&space)
                            .font(fonts::semibold(18.0))
                            .color(tokens.text),
                    );
                    ui.label(
                        RichText::new("Space overview")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                        action = Some(SpaceOverviewAction::Close);
                    }
                });
            });
            if !meta.description.trim().is_empty() {
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new(&meta.description)
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
            }
            if meta.private {
                ui.add_space(SPACE_1);
                ui.horizontal(|ui| {
                    widgets::paint_icon(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            ui.cursor().min + egui::vec2(6.0, 8.0),
                            egui::vec2(11.0, 11.0),
                        ),
                        Icon::Lock,
                        tokens.text_faint,
                        egui::Color32::TRANSPARENT,
                    );
                    ui.add_space(15.0);
                    ui.label(
                        RichText::new("Private Space")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                });
            }
            ui.add_space(SPACE_3);
            ui.horizontal(|ui| {
                stat_card(ui, tokens, "Folders", folders.len(), tokens.text);
                ui.add_space(SPACE_2);
                stat_card(ui, tokens, "Lists", lists.len(), tokens.text);
                ui.add_space(SPACE_2);
                stat_card(ui, tokens, "Tasks", total, tokens.text);
                ui.add_space(SPACE_2);
                stat_card(ui, tokens, "Open", open, tokens.info);
                ui.add_space(SPACE_2);
                stat_card(ui, tokens, "Done", completed, tokens.success);
                ui.add_space(SPACE_2);
                stat_card(ui, tokens, "Overdue", overdue, tokens.danger);
            });
            ui.add_space(SPACE_4);
            if !folders.is_empty() {
                ui.label(
                    RichText::new("Folders")
                        .font(fonts::medium(11.5))
                        .color(tokens.text_muted),
                );
                ui.add_space(SPACE_1);
                for folder in &folders {
                    let folder_lists = lists
                        .iter()
                        .filter(|list| {
                            list_folder(list).as_deref() == Some(list_name(folder))
                        })
                        .count();
                    ui.horizontal(|ui| {
                        widgets::paint_icon(
                            ui.painter(),
                            egui::Rect::from_center_size(
                                ui.cursor().min + egui::vec2(6.0, 8.0),
                                egui::vec2(11.0, 11.0),
                            ),
                            Icon::Folder,
                            tokens.text_faint,
                            egui::Color32::TRANSPARENT,
                        );
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new(list_name(folder))
                                .font(fonts::regular(12.0))
                                .color(tokens.text),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::button(ui, tokens, "Open", ButtonStyle::Ghost, false)
                                .clicked()
                            {
                                action = Some(SpaceOverviewAction::OpenFolder(folder.clone()));
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{folder_lists} {}",
                                    if folder_lists == 1 { "list" } else { "lists" }
                                ))
                                .font(fonts::regular(10.5))
                                .color(tokens.text_faint),
                            );
                        });
                    });
                    ui.add_space(SPACE_1);
                }
                ui.add_space(SPACE_3);
            }
            ui.label(
                RichText::new("Lists")
                    .font(fonts::medium(11.5))
                    .color(tokens.text_muted),
            );
            ui.add_space(SPACE_1);
            if by_list.is_empty() {
                ui.label(
                    RichText::new("No lists in this Space.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
            } else {
                for (list, list_total, list_open) in &by_list {
                    let path = match list_folder(list) {
                        Some(folder) => format!("{folder} / {}", list_name(list)),
                        None => list_name(list).to_owned(),
                    };
                    ui.horizontal(|ui| {
                        widgets::paint_icon(
                            ui.painter(),
                            egui::Rect::from_center_size(
                                ui.cursor().min + egui::vec2(6.0, 8.0),
                                egui::vec2(11.0, 11.0),
                            ),
                            Icon::List,
                            tokens.text_faint,
                            egui::Color32::TRANSPARENT,
                        );
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new(path)
                                .font(fonts::regular(12.0))
                                .color(tokens.text),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::button(ui, tokens, "Open", ButtonStyle::Ghost, false)
                                .clicked()
                            {
                                action = Some(SpaceOverviewAction::OpenList(list.clone()));
                            }
                            ui.label(
                                RichText::new(format!("{list_open}/{list_total} open"))
                                    .font(fonts::regular(10.5))
                                    .color(tokens.text_faint),
                            );
                        });
                    });
                    ui.add_space(SPACE_1);
                }
            }
            if !recent.is_empty() {
                ui.add_space(SPACE_3);
                ui.label(
                    RichText::new("Recent tasks")
                        .font(fonts::medium(11.5))
                        .color(tokens.text_muted),
                );
                ui.add_space(SPACE_1);
                for task in recent {
                    ui.horizontal(|ui| {
                        widgets::paint_icon(
                            ui.painter(),
                            egui::Rect::from_center_size(
                                ui.cursor().min + egui::vec2(6.0, 8.0),
                                egui::vec2(10.0, 10.0),
                            ),
                            if task.is_done() {
                                Icon::CheckCircle
                            } else {
                                Icon::Circle
                            },
                            if task.is_done() {
                                tokens.success
                            } else {
                                tokens.text_faint
                            },
                            egui::Color32::TRANSPARENT,
                        );
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new(&task.title)
                                .font(fonts::regular(11.5))
                                .color(tokens.text),
                        );
                        if let Some(due) = task.due_date {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(formats.date(due))
                                            .font(fonts::regular(10.5))
                                            .color(tokens.text_faint),
                                    );
                                },
                            );
                        }
                    });
                    ui.add_space(SPACE_1);
                }
            }
            ui.add_space(SPACE_4);
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, "Space settings", ButtonStyle::Secondary, false)
                    .clicked()
                {
                    action = Some(SpaceOverviewAction::OpenSettings(space.clone()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, tokens, "Close", ButtonStyle::Ghost, false).clicked() {
                        action = Some(SpaceOverviewAction::Close);
                    }
                });
            });
        });

        if action.is_some() {
            self.open = false;
        }
        action
    }
}

fn stat_card(ui: &mut Ui, tokens: &Tokens, label: &str, value: usize, color: egui::Color32) {
    Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width(74.0);
            ui.label(
                RichText::new(value.to_string())
                    .font(fonts::semibold(18.0))
                    .color(color),
            );
            ui.label(
                RichText::new(label)
                    .font(fonts::regular(10.5))
                    .color(tokens.text_faint),
            );
        });
}
