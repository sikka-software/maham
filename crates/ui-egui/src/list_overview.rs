//! Read-only overview for one List: metadata, counts, statuses, and recent tasks.

use egui::{Align2, CornerRadius, Frame, Id, Margin, Modal, RichText, Stroke, Ui};
use maham_engine::{list_folder, list_name, list_space, Engine, Task};

use crate::fonts;
use crate::formats::Formats;
use crate::theme::{Tokens, RADIUS_LG, RADIUS_SM, SPACE_1, SPACE_2, SPACE_3, SPACE_4};
use crate::widgets::{self, ButtonStyle, Icon};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListOverviewAction {
    Close,
    OpenSettings(String),
}

#[derive(Debug, Default)]
pub struct ListOverview {
    open: bool,
    list: Option<String>,
}

impl ListOverview {
    pub fn open(&mut self, list: &str) {
        self.open = true;
        self.list = Some(list.to_owned());
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        tokens: &Tokens,
        engine: &Engine,
        formats: Formats,
    ) -> Option<ListOverviewAction> {
        if !self.open {
            return None;
        }
        let Some(list) = self.list.clone() else {
            self.open = false;
            return None;
        };
        if !engine.lists().iter().any(|existing| existing == &list) {
            self.open = false;
            return None;
        }
        let meta = engine
            .config()
            .list_meta
            .get(&list)
            .cloned()
            .unwrap_or_default();
        let tasks: Vec<&Task> = engine
            .tasks()
            .iter()
            .filter(|task| task.list.as_deref() == Some(list.as_str()) && !task.archived)
            .collect();
        let total = tasks.len();
        let completed = tasks.iter().filter(|task| task.is_done()).count();
        let open = total.saturating_sub(completed);
        let today = engine.today();
        let overdue = tasks
            .iter()
            .filter(|task| !task.is_done() && task.due_date.is_some_and(|due| due < today))
            .count();
        let statuses = engine.config().statuses_for_list(Some(&list)).to_vec();
        let mut recent = tasks.clone();
        recent.sort_by_key(|task| std::cmp::Reverse(task.created_at));
        recent.truncate(5);

        let mut action = None;
        let modal = Modal::new(Id::unique("list-overview"))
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
                Modal::default_area(Id::unique("list-overview"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        modal.show(ctx, |ui| {
            ui.set_width(560.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(list_name(&list))
                            .font(fonts::semibold(18.0))
                            .color(tokens.text),
                    );
                    let mut breadcrumb = Vec::new();
                    if let Some(space) = list_space(&list) {
                        breadcrumb.push(space.to_owned());
                    }
                    if let Some(folder) = list_folder(&list) {
                        breadcrumb.push(folder.to_owned());
                    }
                    ui.label(
                        RichText::new(breadcrumb.join(" / "))
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, tokens, Icon::Close, "Close", false).clicked() {
                        action = Some(ListOverviewAction::Close);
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
            ui.add_space(SPACE_3);
            ui.horizontal(|ui| {
                overview_fact(
                    ui,
                    tokens,
                    "Start",
                    meta.start_date
                        .map(|date| formats.date(date))
                        .unwrap_or_else(|| "None".to_owned()),
                );
                ui.add_space(SPACE_4);
                overview_fact(
                    ui,
                    tokens,
                    "Due",
                    meta.due_date
                        .map(|date| formats.date(date))
                        .unwrap_or_else(|| "None".to_owned()),
                );
                ui.add_space(SPACE_4);
                let owner = meta
                    .assignee
                    .as_deref()
                    .and_then(|id| {
                        engine
                            .config()
                            .people
                            .iter()
                            .find(|person| person.id == id)
                            .map(|person| person.name.as_str())
                    })
                    .unwrap_or("Unassigned");
                overview_fact(ui, tokens, "Owner", owner.to_owned());
                if meta.private {
                    ui.add_space(SPACE_4);
                    widgets::paint_icon(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            ui.cursor().min + egui::vec2(7.0, 8.0),
                            egui::vec2(12.0, 12.0),
                        ),
                        Icon::Lock,
                        tokens.text_faint,
                        egui::Color32::TRANSPARENT,
                    );
                    ui.add_space(18.0);
                    ui.label(
                        RichText::new("Private")
                            .font(fonts::regular(11.0))
                            .color(tokens.text_faint),
                    );
                }
            });
            ui.add_space(SPACE_3);
            ui.horizontal(|ui| {
                stat_card(ui, tokens, "Total", total, tokens.text);
                ui.add_space(SPACE_2);
                stat_card(ui, tokens, "Open", open, tokens.info);
                ui.add_space(SPACE_2);
                stat_card(ui, tokens, "Done", completed, tokens.success);
                ui.add_space(SPACE_2);
                stat_card(ui, tokens, "Overdue", overdue, tokens.danger);
            });
            ui.add_space(SPACE_4);
            ui.label(
                RichText::new("Statuses")
                    .font(fonts::medium(11.5))
                    .color(tokens.text_muted),
            );
            ui.add_space(SPACE_1);
            ui.horizontal_wrapped(|ui| {
                for status in &statuses {
                    let count = tasks.iter().filter(|task| task.status == status.id).count();
                    let color =
                        crate::theme::parse_color(&status.color).unwrap_or(tokens.text_muted);
                    Frame::NONE
                        .fill(tokens.panel_alt)
                        .stroke(Stroke::new(1.0, tokens.border))
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                widgets::paint_icon(
                                    ui.painter(),
                                    egui::Rect::from_center_size(
                                        ui.cursor().min + egui::vec2(5.0, 8.0),
                                        egui::vec2(9.0, 9.0),
                                    ),
                                    Icon::Circle,
                                    color,
                                    egui::Color32::TRANSPARENT,
                                );
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new(format!("{} {count}", status.name))
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_muted),
                                );
                            });
                        });
                }
            });
            if !recent.is_empty() {
                ui.add_space(SPACE_4);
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
                if widgets::button(ui, tokens, "List settings", ButtonStyle::Secondary, false)
                    .clicked()
                {
                    action = Some(ListOverviewAction::OpenSettings(list.clone()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, tokens, "Close", ButtonStyle::Ghost, false).clicked() {
                        action = Some(ListOverviewAction::Close);
                    }
                });
            });
        });

        if matches!(
            action,
            Some(ListOverviewAction::Close) | Some(ListOverviewAction::OpenSettings(_))
        ) {
            self.open = false;
        }
        action
    }
}

fn overview_fact(ui: &mut Ui, tokens: &Tokens, label: &str, value: String) {
    ui.vertical(|ui| {
        ui.label(
            RichText::new(label)
                .font(fonts::regular(10.0))
                .color(tokens.text_faint),
        );
        ui.label(
            RichText::new(value)
                .font(fonts::regular(11.5))
                .color(tokens.text_muted),
        );
    });
}

fn stat_card(ui: &mut Ui, tokens: &Tokens, label: &str, value: usize, color: egui::Color32) {
    Frame::NONE
        .fill(tokens.panel_alt)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(108.0);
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
