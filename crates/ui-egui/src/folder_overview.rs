//! Read-only overview for one Folder: metadata, list breakdown, and recent work.

use egui::{Align2, CornerRadius, Frame, Id, Margin, Modal, RichText, Stroke, Ui};
use maham_engine::{list_folder, list_name, list_space, Engine, Task};

use crate::fonts;
use crate::formats::Formats;
use crate::theme::{Tokens, RADIUS_LG, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderOverviewAction {
    Close,
    OpenSettings(String),
    OpenList(String),
}

#[derive(Debug, Default)]
pub struct FolderOverview {
    open: bool,
    folder: Option<String>,
}

impl FolderOverview {
    pub fn open(&mut self, folder: &str) {
        self.open = true;
        self.folder = Some(folder.to_owned());
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &Engine,
        formats: Formats,
    ) -> Option<FolderOverviewAction> {
        if !self.open {
            return None;
        }
        let Some(folder) = self.folder.clone() else {
            self.open = false;
            return None;
        };
        if !engine.folders().iter().any(|existing| existing == &folder) {
            self.open = false;
            return None;
        }
        let meta = engine
            .config()
            .folder_meta
            .get(&folder)
            .cloned()
            .unwrap_or_default();
        let space = list_space(&folder).unwrap_or_default();
        let folder_name = list_name(&folder);
        let lists: Vec<String> = engine
            .lists()
            .iter()
            .filter(|list| {
                list_space(list) == Some(space) && list_folder(list) == Some(folder_name)
            })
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
        let modal = Modal::new(Id::unique("folder-overview"))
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
                Modal::default_area(Id::unique("folder-overview"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        modal.show(ctx, |ui| {
            ui.set_width(560.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(list_name(&folder))
                            .font(fonts::semibold(18.0))
                            .color(tokens.text),
                    );
                    ui.label(
                        RichText::new(list_space(&folder).unwrap_or_default())
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                        action = Some(FolderOverviewAction::Close);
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
                        RichText::new("Private Folder")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                });
            }
            ui.add_space(SPACE_3);
            ui.horizontal(|ui| {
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
            ui.label(
                RichText::new("Lists")
                    .font(fonts::medium(11.5))
                    .color(tokens.text_muted),
            );
            ui.add_space(SPACE_1);
            if by_list.is_empty() {
                ui.label(
                    RichText::new("No lists in this folder.")
                        .font(fonts::regular(11.5))
                        .color(tokens.text_faint),
                );
            } else {
                for (list, list_total, list_open) in &by_list {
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
                            RichText::new(list_name(list))
                                .font(fonts::regular(12.0))
                                .color(tokens.text),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::button(ui, tokens, "Open", ButtonStyle::Ghost, false)
                                .clicked()
                            {
                                action = Some(FolderOverviewAction::OpenList(list.clone()));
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
                if widgets::button(ui, tokens, "Folder settings", ButtonStyle::Secondary, false)
                    .clicked()
                {
                    action = Some(FolderOverviewAction::OpenSettings(folder.clone()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, tokens, "Close", ButtonStyle::Ghost, false).clicked() {
                        action = Some(FolderOverviewAction::Close);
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
            ui.set_min_width(88.0);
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
