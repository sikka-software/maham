//! Team view grouping and card painting.
//!
//! A Team view shows one box per active person, plus an Unassigned box when a
//! visible task has no assignee. The pure helpers in this module build the
//! boxes from the current visible task set, sort each box's tasks by due date
//! and creation time, and roll up open work against a 40-hour weekly baseline.
//! [`show_boxes`] paints the grid; the app owns all engine commands.

use chrono::{DateTime, NaiveDate, Utc};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense,
    Ui, WidgetInfo,
};
use maham_engine::{Person, Status, Task};

use crate::fonts;
use crate::formats::Formats;
use crate::people::person_initials;
use crate::theme::{self, Tokens, RADIUS_LG, RADIUS_MD};
use crate::widgets::{self, Icon};

/// Maximum number of task rows painted inside one box.
pub const TEAM_VISIBLE_TASKS: usize = 6;
/// Weekly capacity baseline used by the capacity line. Maham does not invent
/// per-person working hours, so every box uses the same 40-hour week.
pub const WEEKLY_CAPACITY_MINUTES: u64 = 40 * 60;
/// Smallest comfortable box width before another column is added.
const MIN_CARD_WIDTH: f32 = 300.0;
const CARD_GAP: f32 = 14.0;
const MAX_COLUMNS: usize = 3;

/// The display data one task contributes to a Team box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamTask {
    pub key: String,
    pub title: String,
    pub status_color: String,
    pub status_kind: Status,
    pub done: bool,
    pub due_date: Option<NaiveDate>,
    pub created_at: DateTime<Utc>,
    /// Estimated effort in seconds, matching the task frontmatter.
    pub time_estimate: Option<u64>,
}

impl TeamTask {
    fn from_task(task: &Task) -> Self {
        Self {
            key: task.key(),
            title: task.title.clone(),
            status_color: task.status_color.clone(),
            status_kind: task.status_kind,
            done: task.is_done(),
            due_date: task.due_date,
            created_at: task.created_at,
            time_estimate: task.time_estimate,
        }
    }
}

/// One person box in the Team view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamBox {
    pub name: String,
    pub title: String,
    pub color: String,
    pub unassigned: bool,
    /// Every visible task in this box, sorted by due date then creation.
    pub tasks: Vec<TeamTask>,
    pub open: usize,
    pub completed: usize,
    /// Estimated minutes for open tasks only.
    pub estimated_minutes: u64,
    /// Open tasks without a usable estimate.
    pub without_estimates: usize,
}

impl TeamBox {
    /// Completed share of every visible task in the box.
    pub fn completion_fraction(&self) -> f32 {
        if self.tasks.is_empty() {
            0.0
        } else {
            self.completed as f32 / self.tasks.len() as f32
        }
    }

    /// Estimated open work as a share of the 40-hour week, clamped for the bar.
    pub fn capacity_fraction(&self) -> f32 {
        (self.estimated_minutes as f32 / WEEKLY_CAPACITY_MINUTES as f32).clamp(0.0, 1.0)
    }

    pub fn is_over_capacity(&self) -> bool {
        self.estimated_minutes > WEEKLY_CAPACITY_MINUTES
    }

    /// `Xh of 40h estimated`, matching the Team capacity line.
    pub fn capacity_label(&self) -> String {
        format!("{} of 40h estimated", format_hours(self.estimated_minutes))
    }

    /// The task rows to paint plus how many are hidden behind `+N more`.
    pub fn visible_tasks(&self) -> (&[TeamTask], usize) {
        let shown = self.tasks.len().min(TEAM_VISIBLE_TASKS);
        (&self.tasks[..shown], self.tasks.len() - shown)
    }

    /// `None` for the Unassigned box, otherwise the assignee name used by a
    /// drill-down task list.
    pub fn assignee(&self) -> Option<String> {
        (!self.unassigned).then(|| self.name.clone())
    }
}

/// Builds the ordered boxes for one visible task set.
///
/// Active registry people keep their configured order. Assignee names that are
/// not in the registry follow in case-insensitive alphabetical order, and the
/// Unassigned box is always last. Registered inactive people are skipped, and
/// tasks assigned only to an inactive person do not fall into Unassigned.
pub fn build_team_boxes(people: &[Person], tasks: &[Task]) -> Vec<TeamBox> {
    let mut boxes: Vec<TeamBox> = people
        .iter()
        .filter(|person| person.is_active())
        .map(|person| TeamBox {
            name: person.name.clone(),
            title: person.title.clone(),
            color: person.color.clone(),
            unassigned: false,
            tasks: Vec::new(),
            open: 0,
            completed: 0,
            estimated_minutes: 0,
            without_estimates: 0,
        })
        .collect();

    // Every registered name, active or not, is claimed by the registry. An
    // inactive person's tasks stay out of the ad-hoc and Unassigned boxes.
    let registered: Vec<String> = people
        .iter()
        .map(|person| person.name.to_lowercase())
        .collect();
    let mut ad_hoc: Vec<String> = Vec::new();
    for task in tasks {
        for assignee in normalized_assignees(task) {
            if registered
                .iter()
                .any(|name| name.eq_ignore_ascii_case(assignee))
            {
                continue;
            }
            if !ad_hoc
                .iter()
                .any(|name| name.eq_ignore_ascii_case(assignee))
            {
                ad_hoc.push(assignee.to_owned());
            }
        }
    }
    ad_hoc.sort_by_key(|name| name.to_lowercase());
    boxes.extend(ad_hoc.into_iter().map(|name| TeamBox {
        name,
        title: String::new(),
        color: "#7B68EE".to_owned(),
        unassigned: false,
        tasks: Vec::new(),
        open: 0,
        completed: 0,
        estimated_minutes: 0,
        without_estimates: 0,
    }));

    let mut unassigned = TeamBox {
        name: "Unassigned".to_owned(),
        title: String::new(),
        color: String::new(),
        unassigned: true,
        tasks: Vec::new(),
        open: 0,
        completed: 0,
        estimated_minutes: 0,
        without_estimates: 0,
    };

    for task in tasks {
        let assignees = normalized_assignees(task);
        if assignees.is_empty() {
            unassigned.tasks.push(TeamTask::from_task(task));
            continue;
        }
        for assignee in assignees {
            if let Some(team_box) = boxes
                .iter_mut()
                .find(|team_box| team_box.name.eq_ignore_ascii_case(assignee))
            {
                team_box.tasks.push(TeamTask::from_task(task));
            }
        }
    }

    for team_box in boxes.iter_mut().chain(std::iter::once(&mut unassigned)) {
        team_box.tasks.sort_by(compare_team_tasks);
        team_box.open = team_box.tasks.iter().filter(|task| !task.done).count();
        team_box.completed = team_box.tasks.len() - team_box.open;
        for task in team_box.tasks.iter().filter(|task| !task.done) {
            match task.time_estimate.filter(|seconds| *seconds > 0) {
                Some(seconds) => team_box.estimated_minutes += seconds / 60,
                None => team_box.without_estimates += 1,
            }
        }
    }

    if !unassigned.tasks.is_empty() {
        boxes.push(unassigned);
    }
    boxes
}

fn normalized_assignees(task: &Task) -> Vec<&str> {
    task.assignees
        .iter()
        .map(|assignee| assignee.trim())
        .filter(|assignee| !assignee.is_empty())
        .collect()
}

/// Due date first (undated tasks last), then creation time, then key so equal
/// rows never depend on the input order.
fn compare_team_tasks(a: &TeamTask, b: &TeamTask) -> std::cmp::Ordering {
    match (a.due_date, b.due_date) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
    .then_with(|| a.created_at.cmp(&b.created_at))
    .then_with(|| a.key.cmp(&b.key))
}

/// Formats estimated minutes for the capacity line: `2h`, `2.5h`, `0.3h`.
pub fn format_hours(minutes: u64) -> String {
    let hours = minutes as f64 / 60.0;
    if (hours - hours.round()).abs() < 0.05 {
        format!("{}h", hours.round() as u64)
    } else {
        format!("{hours:.1}h")
    }
}

/// Responsive box count for the current width.
pub fn column_count(available_width: f32) -> usize {
    if !available_width.is_finite() || available_width <= 0.0 {
        return 1;
    }
    let columns = ((available_width + CARD_GAP) / (MIN_CARD_WIDTH + CARD_GAP)).floor() as usize;
    columns.clamp(1, MAX_COLUMNS)
}

/// One Team view interaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamAction {
    Open(String),
    More {
        /// `None` is the Unassigned box.
        assignee: Option<String>,
        name: String,
    },
}

/// Paints every box in a responsive grid and returns the first interaction.
pub fn show_boxes(
    ui: &mut Ui,
    tokens: &Tokens,
    boxes: &[TeamBox],
    selected: Option<&str>,
    today: NaiveDate,
    formats: Formats,
) -> Option<TeamAction> {
    if boxes.is_empty() {
        return None;
    }
    let columns = column_count(ui.available_width());
    let gap = CARD_GAP;
    let card_width = ((ui.available_width() - gap * (columns.saturating_sub(1)) as f32)
        / columns as f32)
        .max(220.0);
    let mut action = None;
    egui::ScrollArea::vertical()
        .id_salt("team-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in boxes.chunks(columns) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for team_box in row {
                        ui.allocate_ui_with_layout(
                            vec2(card_width, 1.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(card_width);
                                let clicked =
                                    paint_box(ui, tokens, team_box, selected, today, formats);
                                if action.is_none() {
                                    action = clicked;
                                }
                            },
                        );
                    }
                });
                ui.add_space(gap);
            }
        });
    action
}

fn paint_box(
    ui: &mut Ui,
    tokens: &Tokens,
    team_box: &TeamBox,
    selected: Option<&str>,
    today: NaiveDate,
    formats: Formats,
) -> Option<TeamAction> {
    let mut action = None;
    Frame::NONE
        .fill(tokens.card)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                paint_avatar(ui, tokens, team_box, 38.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        RichText::new(&team_box.name)
                            .font(fonts::semibold(14.0))
                            .color(tokens.text),
                    );
                    let title = if team_box.unassigned || team_box.title.trim().is_empty() {
                        if team_box.unassigned {
                            "No assignee"
                        } else {
                            "No title"
                        }
                    } else {
                        team_box.title.as_str()
                    };
                    ui.label(
                        RichText::new(title)
                            .font(fonts::regular(11.0))
                            .color(tokens.text_muted),
                    );
                });
            });
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new(format!("{} open", team_box.open))
                        .font(fonts::medium(12.0))
                        .color(if team_box.open > 0 {
                            tokens.info
                        } else {
                            tokens.text_faint
                        }),
                );
                ui.label(
                    RichText::new("·")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_faint),
                );
                ui.label(
                    RichText::new(format!("{} completed", team_box.completed))
                        .font(fonts::medium(12.0))
                        .color(if team_box.completed > 0 {
                            tokens.success
                        } else {
                            tokens.text_faint
                        }),
                );
            });
            ui.add_space(7.0);
            ui.label(
                RichText::new(team_box.capacity_label())
                    .font(fonts::regular(11.0))
                    .color(tokens.text_muted),
            )
            .on_hover_text("Estimated open work against a 40-hour week");
            ui.add_space(4.0);
            let capacity_color = if team_box.is_over_capacity() {
                tokens.danger
            } else {
                box_color(tokens, team_box)
            };
            capacity_bar(ui, tokens, team_box.capacity_fraction(), capacity_color);
            if team_box.without_estimates > 0 {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "{} without estimate{}",
                        team_box.without_estimates,
                        if team_box.without_estimates == 1 {
                            ""
                        } else {
                            "s"
                        }
                    ))
                    .font(fonts::regular(10.5))
                    .color(tokens.warning),
                );
            }

            ui.add_space(8.0);
            let percent = (team_box.completion_fraction() * 100.0).round() as u32;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Completion")
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{percent}%"))
                            .font(fonts::medium(10.5))
                            .color(tokens.text_muted),
                    );
                });
            });
            ui.add_space(3.0);
            capacity_bar(
                ui,
                tokens,
                team_box.completion_fraction(),
                if team_box.completed > 0 {
                    tokens.success
                } else {
                    tokens.text_faint
                },
            );

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(3.0);

            if team_box.tasks.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("No tasks assigned")
                        .font(fonts::regular(11.0))
                        .color(tokens.text_faint),
                );
                ui.add_space(6.0);
                return;
            }

            let (visible, hidden) = team_box.visible_tasks();
            for task in visible {
                if let Some(clicked) = task_row(
                    ui,
                    tokens,
                    task,
                    selected == Some(task.key.as_str()),
                    today,
                    formats,
                ) {
                    action = Some(clicked);
                }
            }
            if hidden > 0 {
                ui.add_space(2.0);
                let more = ui.add(
                    egui::Button::new(
                        RichText::new(format!("+{hidden} more"))
                            .font(fonts::medium(11.0))
                            .color(tokens.accent),
                    )
                    .frame(false)
                    .min_size(vec2(0.0, 22.0)),
                );
                more.widget_info(|| {
                    WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("+{hidden} more for {}", team_box.name),
                    )
                });
                if more.clicked() {
                    action = Some(TeamAction::More {
                        assignee: team_box.assignee(),
                        name: team_box.name.clone(),
                    });
                }
            }
            ui.add_space(4.0);
        });
    action
}

fn paint_avatar(ui: &mut Ui, tokens: &Tokens, team_box: &TeamBox, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let color = if team_box.unassigned {
        tokens.panel_alt
    } else {
        box_color(tokens, team_box)
    };
    ui.painter().circle_filled(rect.center(), size / 2.0, color);
    if team_box.unassigned {
        widgets::paint_icon(
            ui.painter(),
            Rect::from_center_size(rect.center(), vec2(size * 0.42, size * 0.42)),
            Icon::Users,
            tokens.text_faint,
            Color32::TRANSPARENT,
        );
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            person_initials(&team_box.name),
            fonts::semibold(size * 0.32),
            Color32::WHITE,
        );
    }
}

fn box_color(tokens: &Tokens, team_box: &TeamBox) -> Color32 {
    theme::parse_color(&team_box.color).unwrap_or(tokens.accent)
}

fn capacity_bar(ui: &mut Ui, tokens: &Tokens, fraction: f32, color: Color32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(2), tokens.panel_alt);
    let filled = (width * fraction.clamp(0.0, 1.0)).max(0.0);
    if filled > 0.0 {
        let fill = Rect::from_min_size(rect.min, vec2(filled, rect.height()));
        ui.painter().rect_filled(fill, CornerRadius::same(2), color);
    }
}

fn task_row(
    ui: &mut Ui,
    tokens: &Tokens,
    task: &TeamTask,
    selected: bool,
    today: NaiveDate,
    formats: Formats,
) -> Option<TeamAction> {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &task.title));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_MD), tokens.panel_hover);
    } else if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_MD), tokens.accent_soft);
    }
    let center = pos2(rect.left() + 7.0, rect.center().y);
    let status_color = theme::parse_color(&task.status_color)
        .unwrap_or_else(|| tokens.status_color(task.status_kind));
    ui.painter().circle_filled(center, 3.5, status_color);

    let due = task.due_date.map(|date| {
        let color = if task.done {
            tokens.text_faint
        } else if date < today {
            tokens.danger
        } else if date == today {
            tokens.warning
        } else {
            tokens.text_faint
        };
        (formats.relative_date(date, today), color)
    });
    let due_galley = due.map(|(label, color)| {
        (
            ui.painter()
                .layout_no_wrap(label, fonts::regular(10.0), color),
            color,
        )
    });
    let due_width = due_galley
        .as_ref()
        .map_or(0.0, |(galley, _)| galley.size().x + 8.0);
    let title_left = rect.left() + 16.0;
    let title_right = (rect.right() - due_width).max(title_left + 8.0);
    let mut clip = ui.painter().clone();
    clip.set_clip_rect(Rect::from_min_max(
        pos2(title_left, rect.top()),
        pos2(title_right, rect.bottom()),
    ));
    clip.text(
        pos2(title_left, rect.center().y),
        Align2::LEFT_CENTER,
        &task.title,
        fonts::regular(12.0),
        if task.done {
            tokens.text_faint
        } else {
            tokens.text
        },
    );
    if let Some((galley, _)) = due_galley {
        let pos = pos2(
            rect.right() - galley.size().x,
            rect.center().y - galley.size().y / 2.0,
        );
        ui.painter().galley(pos, galley, tokens.text_faint);
    }
    response
        .clicked()
        .then(|| TeamAction::Open(task.key.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use maham_engine::Task;

    fn person(id: &str, name: &str) -> Person {
        Person::new(id, name)
    }

    fn task(
        id: &str,
        assignees: &[&str],
        done: bool,
        due_day: Option<u32>,
        created_day: u32,
        estimate: Option<u64>,
    ) -> Task {
        let created_at = Utc
            .with_ymd_and_hms(2026, 1, created_day, 9, 0, 0)
            .single()
            .expect("valid creation time");
        let mut task = Task::new(id, format!("Task {id}"), created_at);
        task.assignees = assignees
            .iter()
            .map(|assignee| (*assignee).to_owned())
            .collect();
        task.due_date = due_day.and_then(|day| NaiveDate::from_ymd_opt(2026, 1, day));
        task.time_estimate = estimate;
        if done {
            task.status_kind = Status::Done;
            task.status_name = Status::Done.label().to_owned();
        }
        task
    }

    #[test]
    fn multi_assignee_tasks_appear_in_every_relevant_box() {
        let people = vec![
            person("ada", "Ada Lovelace"),
            person("grace", "Grace Hopper"),
        ];
        let tasks = vec![task(
            "shared",
            &["Ada Lovelace", "Grace Hopper"],
            false,
            Some(4),
            1,
            Some(3600),
        )];
        let boxes = build_team_boxes(&people, &tasks);
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[0].tasks.len(), 1);
        assert_eq!(boxes[1].tasks.len(), 1);
        assert_eq!(boxes[0].tasks[0].key, "shared");
        assert_eq!(boxes[1].tasks[0].key, "shared");
    }

    #[test]
    fn unassigned_box_is_last_and_only_appears_when_needed() {
        let people = vec![person("ada", "Ada Lovelace")];
        let assigned = vec![task("one", &["Ada Lovelace"], false, None, 1, None)];
        assert_eq!(build_team_boxes(&people, &assigned).len(), 1);

        let with_unassigned = vec![
            task("one", &["Ada Lovelace"], false, None, 1, None),
            task("loose", &[], false, None, 1, None),
        ];
        let boxes = build_team_boxes(&people, &with_unassigned);
        assert_eq!(boxes.len(), 2);
        let last = boxes.last().expect("unassigned box");
        assert!(last.unassigned);
        assert_eq!(last.name, "Unassigned");
        assert_eq!(last.tasks[0].key, "loose");
    }

    #[test]
    fn inactive_people_are_excluded_from_boxes() {
        let mut inactive = person("inactive", "Inactive Person");
        inactive.active = false;
        let people = vec![person("ada", "Ada Lovelace"), inactive];
        let mut task_to_inactive = task("old", &["Inactive Person"], false, None, 1, None);
        task_to_inactive.assignees = vec!["Inactive Person".to_owned()];
        let tasks = vec![task_to_inactive];
        let boxes = build_team_boxes(&people, &tasks);
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0].name, "Ada Lovelace");
        assert!(boxes[0].tasks.is_empty());
    }

    #[test]
    fn box_order_uses_the_people_registry_then_ad_hoc_names_then_unassigned() {
        let people = vec![
            person("grace", "Grace Hopper"),
            person("ada", "Ada Lovelace"),
        ];
        let tasks = vec![
            task("a", &["Zed"], false, None, 1, None),
            task("b", &["Ada Lovelace"], false, None, 1, None),
            task("c", &["amy"], false, None, 1, None),
            task("d", &[], false, None, 1, None),
        ];
        let boxes = build_team_boxes(&people, &tasks);
        let names: Vec<&str> = boxes
            .iter()
            .map(|team_box| team_box.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["Grace Hopper", "Ada Lovelace", "amy", "Zed", "Unassigned"]
        );
    }

    #[test]
    fn counts_capacity_and_missing_estimates_follow_open_work() {
        let people = vec![person("ada", "Ada Lovelace")];
        let tasks = vec![
            task("a", &["Ada Lovelace"], false, Some(2), 1, Some(7200)),
            task("b", &["Ada Lovelace"], false, Some(3), 1, Some(1800)),
            task("c", &["Ada Lovelace"], false, Some(4), 1, None),
            task("d", &["Ada Lovelace"], true, Some(5), 1, Some(3600)),
        ];
        let boxes = build_team_boxes(&people, &tasks);
        let team_box = &boxes[0];
        assert_eq!(team_box.open, 3);
        assert_eq!(team_box.completed, 1);
        assert_eq!(team_box.tasks.len(), 4);
        assert_eq!(team_box.estimated_minutes, 150);
        assert_eq!(team_box.without_estimates, 1);
        assert_eq!(team_box.capacity_label(), "2.5h of 40h estimated");
        assert!((team_box.completion_fraction() - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn task_rows_are_ordered_by_due_date_then_creation() {
        let people = vec![person("ada", "Ada Lovelace")];
        let tasks = vec![
            task("jan5", &["Ada Lovelace"], false, Some(5), 1, None),
            task("jan3-late", &["Ada Lovelace"], false, Some(3), 4, None),
            task("jan3-early", &["Ada Lovelace"], false, Some(3), 2, None),
            task("undated", &["Ada Lovelace"], false, None, 1, None),
            task("jan1-late", &["Ada Lovelace"], false, Some(1), 4, None),
            task("jan1-early", &["Ada Lovelace"], false, Some(1), 3, None),
            task("jan7", &["Ada Lovelace"], false, Some(7), 1, None),
            task("jan2", &["Ada Lovelace"], false, Some(2), 1, None),
        ];
        let boxes = build_team_boxes(&people, &tasks);
        let (visible, hidden) = boxes[0].visible_tasks();
        let keys: Vec<&str> = visible.iter().map(|task| task.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "jan1-early",
                "jan1-late",
                "jan2",
                "jan3-early",
                "jan3-late",
                "jan5"
            ]
        );
        assert_eq!(hidden, 2);
        let all: Vec<&str> = boxes[0]
            .tasks
            .iter()
            .map(|task| task.key.as_str())
            .collect();
        assert_eq!(all.last(), Some(&"undated"));
        assert_eq!(all[6], "jan7");
    }

    #[test]
    fn capacity_and_completion_bars_stay_inside_their_ranges() {
        let mut team_box = TeamBox {
            name: "Over".to_owned(),
            title: String::new(),
            color: String::new(),
            unassigned: false,
            tasks: Vec::new(),
            open: 0,
            completed: 0,
            estimated_minutes: 4_000,
            without_estimates: 0,
        };
        assert!(team_box.is_over_capacity());
        assert_eq!(team_box.capacity_fraction(), 1.0);
        team_box.tasks.push(TeamTask {
            key: "a".to_owned(),
            title: "A".to_owned(),
            status_color: String::new(),
            status_kind: Status::Todo,
            done: false,
            due_date: None,
            created_at: Utc::now(),
            time_estimate: None,
        });
        assert!((team_box.completion_fraction() - 0.0).abs() < f32::EPSILON);
        assert_eq!(format_hours(0), "0h");
        assert_eq!(format_hours(120), "2h");
        assert_eq!(format_hours(150), "2.5h");
    }

    #[test]
    fn responsive_columns_stay_between_one_and_three() {
        assert_eq!(column_count(0.0), 1);
        assert_eq!(column_count(320.0), 1);
        assert_eq!(column_count(700.0), 2);
        assert_eq!(column_count(1400.0), 3);
    }
}
