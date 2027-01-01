//! Dashboard chart cards: aggregation helpers and lightweight painting.
//!
//! The charts read the same task slice as every other Dashboard card, so the
//! existing status/priority/assignee/list filters define their scope. This
//! module never reads files or mutates engine state; the app maps a
//! [`ChartAction`] to the dashboard drill-down modal.
//!
//! Charts are painted with egui shapes instead of a plotting crate: the
//! dashboard only needs rings, stacked bars, and one small line chart.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Mesh, Pos2, Rect, Sense, Shape, Stroke,
    Ui, Vec2,
};
use maham_engine::{Person, Priority, StatusDef, Task};

use crate::fonts;
use crate::formats::Currency;
use crate::theme::Tokens;
use crate::widgets::{self, Icon};

/// Shared body height for the chart cards. The frame is the same card surface
/// the existing dashboard cards use, so the charts line up with their padding.
pub(crate) const CHART_BODY_MIN_HEIGHT: f32 = 148.0;

/// Which task set a chart click should open in the drill-down modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChartAction {
    Status {
        title: String,
        id: String,
    },
    Assignee {
        title: String,
        person: Option<String>,
        status_id: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatusCount {
    pub id: String,
    pub label: String,
    pub count: usize,
    pub percent: u32,
    /// Catalogue hex colour. Empty means the painter uses its muted fallback.
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PriorityCount {
    pub priority: Priority,
    pub count: usize,
    pub percent: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AssigneeSegment {
    pub status_id: String,
    pub label: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AssigneeRow {
    /// `None` is the Unassigned row.
    pub name: Option<String>,
    pub inactive: bool,
    pub unassigned: bool,
    pub total: usize,
    pub segments: Vec<AssigneeSegment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AssigneeBreakdown {
    pub rows: Vec<AssigneeRow>,
    /// Active registry people with no tasks in the current scope.
    pub no_task_people: Vec<String>,
    /// Tasks counted once per assignee; shown as a note under the chart.
    pub multi_assignee_tasks: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatusSeries {
    pub id: String,
    pub label: String,
    pub counts: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StatusTimeline {
    pub days: Vec<NaiveDate>,
    pub series: Vec<StatusSeries>,
    /// Status-change activity entries inside the chart window.
    pub change_count: usize,
    /// True when there is no status-change history to draw.
    pub sparse: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TimeTotals {
    pub tracked_seconds: u64,
    pub estimated_seconds: u64,
    pub billable_seconds: u64,
    pub billable_amount: f64,
    /// Tracked / estimated. `None` when no task has an estimate.
    pub progress: Option<f32>,
    pub estimated_tasks: usize,
    pub billable_entries: usize,
}

/// Largest-remainder rounding so displayed percentages add up to 100.
fn rounded_percentages(counts: &[usize]) -> Vec<u32> {
    let total: usize = counts.iter().sum();
    if total == 0 || counts.is_empty() {
        return vec![0; counts.len()];
    }

    let mut parts: Vec<(u32, usize)> = counts
        .iter()
        .map(|count| {
            let scaled = count.saturating_mul(100);
            ((scaled / total) as u32, scaled % total)
        })
        .collect();
    let assigned: u32 = parts.iter().map(|(whole, _)| *whole).sum();
    let remaining = 100u32.saturating_sub(assigned);

    let mut order: Vec<usize> = (0..counts.len()).collect();
    order.sort_by_key(|&index| (std::cmp::Reverse(parts[index].1), index));
    for slot in 0..remaining as usize {
        parts[order[slot % order.len()]].0 += 1;
    }

    parts.into_iter().map(|(whole, _)| whole).collect()
}

fn status_matches(task: &Task, status: &StatusDef) -> bool {
    task.status.eq_ignore_ascii_case(&status.id)
}

/// Per-status counts in catalogue order. Status ids that are not in the current
/// catalogue get their own muted slice so every task stays counted and the
/// drill-down can still match its id.
pub(crate) fn status_breakdown(tasks: &[Task], statuses: &[StatusDef]) -> Vec<StatusCount> {
    let mut counts: Vec<usize> = statuses
        .iter()
        .map(|status| {
            tasks
                .iter()
                .filter(|task| status_matches(task, status))
                .count()
        })
        .collect();
    let mut labels: Vec<(String, String, String)> = statuses
        .iter()
        .map(|status| (status.id.clone(), status.name.clone(), status.color.clone()))
        .collect();
    let mut unknown: BTreeMap<String, usize> = BTreeMap::new();
    for task in tasks {
        if !statuses.iter().any(|status| status_matches(task, status)) {
            *unknown.entry(task.status.clone()).or_default() += 1;
        }
    }
    for (id, count) in unknown {
        counts.push(count);
        labels.push((id.clone(), id, String::new()));
    }
    let percentages = rounded_percentages(&counts);

    labels
        .into_iter()
        .zip(counts)
        .zip(percentages)
        .map(|(((id, label, color), count), percent)| StatusCount {
            id,
            label,
            count,
            percent,
            color,
        })
        .collect()
}

pub(crate) fn priority_breakdown(tasks: &[Task]) -> Vec<PriorityCount> {
    let counts: Vec<usize> = Priority::ALL
        .iter()
        .map(|priority| {
            tasks
                .iter()
                .filter(|task| task.priority == *priority)
                .count()
        })
        .collect();
    let percentages = rounded_percentages(&counts);
    Priority::ALL
        .iter()
        .zip(counts)
        .zip(percentages)
        .map(|((priority, count), percent)| PriorityCount {
            priority: *priority,
            count,
            percent,
        })
        .collect()
}

fn segment_label(status_id: &str, statuses: &[StatusDef]) -> String {
    statuses
        .iter()
        .find(|status| status.id.eq_ignore_ascii_case(status_id))
        .map(|status| status.name.clone())
        .unwrap_or_else(|| status_id.to_owned())
}

fn push_segment(row: &mut AssigneeRow, status_id: &str, statuses: &[StatusDef]) {
    if let Some(segment) = row
        .segments
        .iter_mut()
        .find(|segment| segment.status_id.eq_ignore_ascii_case(status_id))
    {
        segment.count += 1;
    } else {
        row.segments.push(AssigneeSegment {
            status_id: status_id.to_owned(),
            label: segment_label(status_id, statuses),
            count: 1,
        });
    }
    row.total += 1;
}

/// One row per person with tasks, sorted by total descending, followed by
/// Unassigned. A task with several assignees counts once in each person's row,
/// so the row totals can exceed the number of tasks.
pub(crate) fn assignee_breakdown(
    tasks: &[Task],
    statuses: &[StatusDef],
    people: &[Person],
) -> AssigneeBreakdown {
    let mut rows: BTreeMap<String, AssigneeRow> = BTreeMap::new();
    let mut unassigned = AssigneeRow {
        name: None,
        inactive: false,
        unassigned: true,
        total: 0,
        segments: Vec::new(),
    };
    let mut multi_assignee_tasks = 0usize;

    for task in tasks {
        if task.assignees.is_empty() {
            push_segment(&mut unassigned, &task.status, statuses);
            continue;
        }

        let mut seen: Vec<String> = Vec::new();
        for raw in &task.assignees {
            let name = raw.trim();
            if name.is_empty() {
                continue;
            }
            let key = name.to_lowercase();
            if seen.iter().any(|seen| seen.eq_ignore_ascii_case(&key)) {
                continue;
            }
            seen.push(key.clone());
            let person = people
                .iter()
                .find(|person| person.name.eq_ignore_ascii_case(name));
            let display = person
                .map(|person| person.name.clone())
                .unwrap_or_else(|| name.to_owned());
            let inactive = person.is_some_and(|person| !person.is_active());
            let row = rows.entry(key).or_insert_with(|| AssigneeRow {
                name: Some(display),
                inactive,
                unassigned: false,
                total: 0,
                segments: Vec::new(),
            });
            push_segment(row, &task.status, statuses);
        }
        if seen.len() > 1 {
            multi_assignee_tasks += 1;
        }
    }

    let status_order = |status_id: &str| {
        statuses
            .iter()
            .position(|status| status.id.eq_ignore_ascii_case(status_id))
            .unwrap_or(usize::MAX)
    };
    let mut rows: Vec<AssigneeRow> = rows.into_values().collect();
    for row in &mut rows {
        row.segments
            .sort_by_key(|segment| status_order(&segment.status_id));
    }
    unassigned
        .segments
        .sort_by_key(|segment| status_order(&segment.status_id));
    rows.sort_by(|left, right| {
        right.total.cmp(&left.total).then_with(|| {
            left.name
                .as_deref()
                .unwrap_or("")
                .cmp(right.name.as_deref().unwrap_or(""))
        })
    });
    if unassigned.total > 0 {
        rows.push(unassigned);
    }

    let no_task_people = people
        .iter()
        .filter(|person| person.is_active())
        .filter(|person| {
            !rows.iter().any(|row| {
                row.name
                    .as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(&person.name))
            })
        })
        .map(|person| person.name.clone())
        .collect();

    AssigneeBreakdown {
        rows,
        no_task_people,
        multi_assignee_tasks,
    }
}

/// Counts the current status of each task from its last status change onward.
///
/// Activity entries do not store the previous status, so the chart only draws
/// the period where the current status is known: from the later of the task's
/// creation date and its latest status change. Days before that are left empty
/// instead of being guessed. A window with no status changes is marked sparse
/// and the card explains that there is no trend yet.
pub(crate) fn status_timeline(
    tasks: &[Task],
    statuses: &[StatusDef],
    today: NaiveDate,
    days: usize,
) -> StatusTimeline {
    let days = days.max(1);
    let start = today - Duration::days(days.saturating_sub(1) as i64);
    let dates: Vec<NaiveDate> = (0..days)
        .filter_map(|offset| {
            (start + Duration::days(offset as i64))
                .le(&today)
                .then_some(start + Duration::days(offset as i64))
        })
        .collect();

    let mut series: Vec<StatusSeries> = statuses
        .iter()
        .map(|status| StatusSeries {
            id: status.id.clone(),
            label: status.name.clone(),
            counts: vec![0; dates.len()],
        })
        .collect();
    let mut change_count = 0usize;

    for task in tasks {
        let created = task.created_at.date_naive();
        let last_change = task
            .activity
            .iter()
            .filter(|entry| entry.kind == "status")
            .map(|entry| entry.created_at.date_naive())
            .max();
        let observed_from = created.max(last_change.unwrap_or(created));
        let first_day = observed_from.max(start);

        for entry in &task.activity {
            let day = entry.created_at.date_naive();
            if entry.kind == "status" && day >= start && day <= today {
                change_count += 1;
            }
        }

        let index = if let Some(index) = series
            .iter()
            .position(|series| series.id.eq_ignore_ascii_case(&task.status))
        {
            index
        } else {
            series.push(StatusSeries {
                id: task.status.clone(),
                label: task.status.clone(),
                counts: vec![0; dates.len()],
            });
            series.len() - 1
        };

        for (day_index, day) in dates.iter().enumerate() {
            if *day >= first_day {
                series[index].counts[day_index] += 1;
            }
        }
    }

    StatusTimeline {
        days: dates,
        series,
        change_count,
        sparse: change_count == 0,
    }
}

pub(crate) fn time_totals(tasks: &[Task], now: DateTime<Utc>, hourly_rate: f64) -> TimeTotals {
    let mut tracked_seconds = 0u64;
    let mut billable_seconds = 0u64;
    let mut estimated_seconds = 0u64;
    let mut estimated_tasks = 0usize;
    let mut billable_entries = 0usize;

    for task in tasks {
        for entry in &task.time_entries {
            let seconds = entry.seconds_at(now);
            tracked_seconds = tracked_seconds.saturating_add(seconds);
            if entry.billable {
                billable_seconds = billable_seconds.saturating_add(seconds);
                billable_entries += 1;
            }
        }
        if let Some(estimate) = task
            .effective_time_estimate()
            .filter(|estimate| *estimate > 0)
        {
            estimated_seconds = estimated_seconds.saturating_add(estimate);
            estimated_tasks += 1;
        }
    }

    TimeTotals {
        tracked_seconds,
        estimated_seconds,
        billable_seconds,
        billable_amount: billable_seconds as f64 / 3600.0 * hourly_rate.max(0.0),
        progress: (estimated_seconds > 0)
            .then_some(tracked_seconds as f32 / estimated_seconds as f32),
        estimated_tasks,
        billable_entries,
    }
}

/// Compact hours for the time card: `2 h`, `1.5 h`, `0 h`.
pub(crate) fn hours_label(seconds: u64) -> String {
    let hours = seconds as f64 / 3600.0;
    if (hours - hours.round()).abs() < 0.05 {
        format!("{:.0} h", hours)
    } else {
        format!("{:.1} h", hours)
    }
}

fn empty_state(ui: &mut Ui, tokens: &Tokens, message: &str) {
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(message)
            .font(fonts::regular(11.5))
            .color(tokens.text_faint),
    );
}

fn caption(ui: &mut Ui, tokens: &Tokens, message: &str) {
    ui.label(
        egui::RichText::new(message)
            .font(fonts::regular(10.0))
            .color(tokens.text_faint),
    );
}

fn lighten(color: Color32, amount: f32) -> Color32 {
    let mix = |channel: u8| {
        (channel as f32 + (255.0 - channel as f32) * amount.clamp(0.0, 1.0)).round() as u8
    };
    Color32::from_rgb(mix(color.r()), mix(color.g()), mix(color.b()))
}

fn ring_segment(
    painter: &egui::Painter,
    center: Pos2,
    inner: f32,
    outer: f32,
    start: f32,
    end: f32,
    color: Color32,
) {
    let span = (end - start).abs();
    let steps = ((span / 0.08).ceil() as usize).max(2);
    let mut mesh = Mesh::default();
    for step in 0..=steps {
        let angle = start + (end - start) * step as f32 / steps as f32;
        let direction = vec2(angle.cos(), angle.sin());
        mesh.colored_vertex(center + direction * outer, color);
        mesh.colored_vertex(center + direction * inner, color);
    }
    for step in 0..steps {
        let outer_index = (step * 2) as u32;
        let inner_index = outer_index + 1;
        let next_outer = outer_index + 2;
        let next_inner = outer_index + 3;
        mesh.add_triangle(outer_index, inner_index, next_outer);
        mesh.add_triangle(inner_index, next_outer, next_inner);
    }
    painter.add(Shape::mesh(mesh));
}

fn donut_segment_at(
    pointer: Pos2,
    rect: Rect,
    slices: &[StatusCount],
    total: usize,
) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let center = rect.center();
    let outer = rect.width().min(rect.height()) / 2.0 - 3.0;
    let inner = outer * 0.62;
    let distance = (pointer - center).length();
    if !(inner - 5.0..=outer + 5.0).contains(&distance) {
        return None;
    }
    let mut angle =
        (pointer.y - center.y).atan2(pointer.x - center.x) + std::f32::consts::FRAC_PI_2;
    while angle < 0.0 {
        angle += std::f32::consts::TAU;
    }
    while angle >= std::f32::consts::TAU {
        angle -= std::f32::consts::TAU;
    }
    let mut accumulated = 0.0;
    for (index, slice) in slices.iter().enumerate() {
        let span = slice.count as f32 / total as f32 * std::f32::consts::TAU;
        if span > 0.0 && angle >= accumulated && angle < accumulated + span {
            return Some(index);
        }
        accumulated += span;
    }
    None
}

fn donut_chart(
    ui: &mut Ui,
    tokens: &Tokens,
    slices: &[StatusCount],
    total: usize,
    diameter: f32,
) -> Option<usize> {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    let hovered = response
        .hover_pos()
        .and_then(|pointer| donut_segment_at(pointer, rect, slices, total));
    let clicked = response.clicked().then_some(hovered).flatten();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Image,
            true,
            format!("Status breakdown, {total} tasks"),
        )
    });

    if ui.is_rect_visible(rect) {
        let center = rect.center();
        let outer = diameter / 2.0 - 3.0;
        let inner = outer * 0.62;
        ui.painter().circle_stroke(
            center,
            (inner + outer) / 2.0,
            Stroke::new(outer - inner, tokens.panel_alt),
        );

        let mut angle = -std::f32::consts::FRAC_PI_2;
        for (index, slice) in slices.iter().enumerate() {
            if slice.count == 0 || total == 0 {
                continue;
            }
            let span = slice.count as f32 / total as f32 * std::f32::consts::TAU;
            let color = status_slice_color(slice, tokens);
            if hovered == Some(index) {
                ring_segment(
                    ui.painter(),
                    center,
                    inner - 1.0,
                    outer + 3.0,
                    angle,
                    angle + span,
                    lighten(color, 0.18),
                );
            } else {
                ring_segment(
                    ui.painter(),
                    center,
                    inner,
                    outer,
                    angle,
                    angle + span,
                    color,
                );
            }
            angle += span;
        }

        ui.painter().text(
            center,
            Align2::CENTER_CENTER,
            total.to_string(),
            fonts::semibold(24.0),
            tokens.text,
        );
        ui.painter().text(
            center + vec2(0.0, 22.0),
            Align2::CENTER_CENTER,
            if total == 1 { "task" } else { "tasks" },
            fonts::regular(10.0),
            tokens.text_faint,
        );
    }

    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let response = response.on_hover_ui_at_pointer(|ui| {
        if let Some(index) = hovered {
            let slice = &slices[index];
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot.center(), 4.0, status_slice_color(slice, tokens));
                ui.label(
                    egui::RichText::new(&slice.label)
                        .font(fonts::medium(12.0))
                        .color(tokens.text),
                );
            });
            ui.label(
                egui::RichText::new(format!(
                    "{} {} · {}%",
                    slice.count,
                    if slice.count == 1 { "task" } else { "tasks" },
                    slice.percent
                ))
                .font(fonts::regular(11.0))
                .color(tokens.text_muted),
            );
            ui.label(
                egui::RichText::new("Click to open these tasks")
                    .font(fonts::regular(10.0))
                    .color(tokens.text_faint),
            );
        } else {
            ui.label(
                egui::RichText::new("Hover a segment for its count")
                    .font(fonts::regular(11.0))
                    .color(tokens.text_muted),
            );
        }
    });
    let _ = response;
    clicked
}

fn status_slice_color(slice: &StatusCount, tokens: &Tokens) -> Color32 {
    crate::theme::parse_color(&slice.color).unwrap_or(tokens.text_faint)
}

fn legend_row(ui: &mut Ui, tokens: &Tokens, slice: &StatusCount) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 23.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(vec2(2.0, 1.0)),
            CornerRadius::same(4),
            tokens.panel_hover,
        );
    }
    let color = status_slice_color(slice, tokens);
    ui.painter()
        .circle_filled(pos2(rect.left() + 9.0, rect.center().y), 4.0, color);
    let mut label_painter = ui.painter().clone();
    label_painter.set_clip_rect(Rect::from_min_max(
        pos2(rect.left() + 18.0, rect.top()),
        pos2(rect.right() - 72.0, rect.bottom()),
    ));
    label_painter.text(
        pos2(rect.left() + 18.0, rect.center().y),
        Align2::LEFT_CENTER,
        &slice.label,
        fonts::regular(11.0),
        tokens.text_muted,
    );
    ui.painter().text(
        pos2(rect.right() - 6.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{} · {}%", slice.count, slice.percent),
        fonts::medium(10.5),
        tokens.text_faint,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!(
                "{}: {} tasks, {} percent",
                slice.label, slice.count, slice.percent
            ),
        )
    });
    let response = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("View {} tasks", slice.count));
    response.clicked()
}

pub(crate) fn show_status_breakdown(
    ui: &mut Ui,
    tokens: &Tokens,
    tasks: &[Task],
    statuses: &[StatusDef],
) -> Option<ChartAction> {
    if tasks.is_empty() {
        empty_state(ui, tokens, "No tasks match this dashboard yet.");
        return None;
    }
    let slices = status_breakdown(tasks, statuses);
    let mut clicked = None;
    let width = ui.available_width();
    let wide = width >= 360.0;

    if wide {
        ui.horizontal_top(|ui| {
            let diameter = (width * 0.38).clamp(130.0, 176.0);
            if let Some(index) = donut_chart(ui, tokens, &slices, tasks.len(), diameter) {
                clicked = Some(index);
            }
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                for (index, slice) in slices.iter().enumerate() {
                    if legend_row(ui, tokens, slice) {
                        clicked = Some(index);
                    }
                }
            });
        });
    } else {
        let diameter = (width - 12.0).clamp(104.0, 176.0);
        ui.vertical_centered(|ui| {
            if let Some(index) = donut_chart(ui, tokens, &slices, tasks.len(), diameter) {
                clicked = Some(index);
            }
        });
        ui.add_space(6.0);
        for (index, slice) in slices.iter().enumerate() {
            if legend_row(ui, tokens, slice) {
                clicked = Some(index);
            }
        }
    }

    clicked.map(|index| {
        let slice = &slices[index];
        ChartAction::Status {
            title: slice.label.clone(),
            id: slice.id.clone(),
        }
    })
}

fn priority_color(priority: Priority, tokens: &Tokens) -> Color32 {
    tokens.priority_color(priority)
}

pub(crate) fn show_priority_breakdown(
    ui: &mut Ui,
    tokens: &Tokens,
    tasks: &[Task],
) -> Option<Priority> {
    if tasks.is_empty() {
        empty_state(ui, tokens, "No tasks match this dashboard yet.");
        return None;
    }
    let rows = priority_breakdown(tasks);
    let max = rows.iter().map(|row| row.count).max().unwrap_or(1).max(1);
    let mut clicked = None;

    for row in rows {
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
        let color = priority_color(row.priority, tokens);
        if response.hovered() {
            ui.painter().rect_filled(
                rect.shrink2(vec2(2.0, 1.0)),
                CornerRadius::same(4),
                tokens.panel_hover,
            );
        }
        let icon_rect = Rect::from_center_size(
            pos2(rect.left() + 10.0, rect.top() + 10.0),
            Vec2::splat(12.0),
        );
        widgets::paint_icon(
            ui.painter(),
            icon_rect,
            Icon::Flag,
            color,
            Color32::TRANSPARENT,
        );
        ui.painter().text(
            pos2(rect.left() + 24.0, rect.top() + 10.0),
            Align2::LEFT_CENTER,
            row.priority.label(),
            fonts::regular(11.5),
            tokens.text_muted,
        );
        ui.painter().text(
            pos2(rect.right() - 4.0, rect.top() + 10.0),
            Align2::RIGHT_CENTER,
            format!("{} · {}%", row.count, row.percent),
            fonts::medium(10.5),
            tokens.text_faint,
        );
        let bar = Rect::from_min_size(
            pos2(rect.left() + 24.0, rect.top() + 23.0),
            vec2((rect.width() - 28.0).max(4.0), 5.0),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(3), tokens.panel_alt);
        if row.count > 0 {
            let ratio = row.count as f32 / max as f32;
            ui.painter().rect_filled(
                Rect::from_min_size(bar.min, vec2(bar.width() * ratio, bar.height())),
                CornerRadius::same(3),
                color,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!(
                    "{}: {} tasks, {} percent",
                    row.priority.label(),
                    row.count,
                    row.percent
                ),
            )
        });
        let response = response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("View {} tasks", row.count));
        if response.clicked() {
            clicked = Some(row.priority);
        }
    }
    clicked
}

fn status_color(status_id: &str, statuses: &[StatusDef], tokens: &Tokens) -> Color32 {
    statuses
        .iter()
        .find(|status| status.id.eq_ignore_ascii_case(status_id))
        .map(|status| tokens.status_def_color(status))
        .unwrap_or(tokens.text_faint)
}

fn segment_at_x(bar: Rect, row: &AssigneeRow, pointer: Pos2) -> Option<usize> {
    if !bar.expand(2.0).contains(pointer) || row.total == 0 {
        return None;
    }
    let mut left = bar.left();
    for (index, segment) in row.segments.iter().enumerate() {
        let width = bar.width() * segment.count as f32 / row.total as f32;
        if pointer.x >= left && pointer.x <= left + width {
            return Some(index);
        }
        left += width;
    }
    None
}

fn assignee_row(
    ui: &mut Ui,
    tokens: &Tokens,
    row: &AssigneeRow,
    statuses: &[StatusDef],
    max_total: usize,
) -> Option<ChartAction> {
    let label = row.name.as_deref().unwrap_or("Unassigned");
    let muted = row.inactive || row.unassigned;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(vec2(2.0, 1.0)),
            CornerRadius::same(4),
            tokens.panel_hover,
        );
    }
    let label_color = if muted {
        tokens.text_faint
    } else {
        tokens.text_muted
    };
    ui.painter().text(
        pos2(rect.left() + 4.0, rect.top() + 8.0),
        Align2::LEFT_CENTER,
        if row.inactive {
            format!("{label} · inactive")
        } else {
            label.to_owned()
        },
        fonts::regular(11.0),
        label_color,
    );
    ui.painter().text(
        pos2(rect.right() - 4.0, rect.top() + 8.0),
        Align2::RIGHT_CENTER,
        row.total.to_string(),
        fonts::medium(10.5),
        tokens.text_faint,
    );

    let track = Rect::from_min_size(
        pos2(rect.left() + 4.0, rect.top() + 22.0),
        vec2((rect.width() - 8.0).max(4.0), 8.0),
    );
    ui.painter()
        .rect_filled(track, CornerRadius::same(4), tokens.panel_alt);
    let scale = if max_total == 0 {
        0.0
    } else {
        row.total as f32 / max_total as f32
    };
    let bar = Rect::from_min_size(track.min, vec2(track.width() * scale, track.height()));
    if row.total > 0 && scale > 0.0 {
        let mut left = bar.left();
        for (index, segment) in row.segments.iter().enumerate() {
            let segment_width = bar.width() * segment.count as f32 / row.total as f32;
            let color = status_color(&segment.status_id, statuses, tokens);
            let mut fill = Rect::from_min_size(
                pos2(left, bar.top()),
                vec2((segment_width - 1.0).max(1.0), bar.height()),
            );
            if index == row.segments.len() - 1 {
                fill.max.x = bar.right();
            }
            ui.painter().rect_filled(fill, CornerRadius::same(3), color);
            left += segment_width;
        }
    }

    let hovered = response.hover_pos().and_then(|pointer| {
        if pointer.y >= track.top() - 2.0 {
            segment_at_x(bar, row, pointer)
        } else {
            None
        }
    });
    let click = response.interact_pointer_pos().and_then(|pointer| {
        if pointer.y >= track.top() - 2.0 {
            segment_at_x(bar, row, pointer)
        } else {
            None
        }
    });
    let clicked = response.clicked();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("{label}: {} tasks, stacked by status", row.total),
        )
    });
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let _ = response.on_hover_ui_at_pointer(|ui| {
        ui.label(
            egui::RichText::new(label)
                .font(fonts::medium(12.0))
                .color(tokens.text),
        );
        if let Some(index) = hovered {
            let segment = &row.segments[index];
            ui.label(
                egui::RichText::new(format!(
                    "{} · {} {}",
                    segment.label,
                    segment.count,
                    if segment.count == 1 { "task" } else { "tasks" }
                ))
                .font(fonts::regular(11.0))
                .color(tokens.text_muted),
            );
        } else {
            ui.label(
                egui::RichText::new(format!("{} tasks", row.total))
                    .font(fonts::regular(11.0))
                    .color(tokens.text_muted),
            );
        }
        ui.label(
            egui::RichText::new("Click to open these tasks")
                .font(fonts::regular(10.0))
                .color(tokens.text_faint),
        );
    });

    if !clicked {
        return None;
    }
    let status_id = click.map(|index| row.segments[index].status_id.clone());
    let title = status_id
        .as_deref()
        .map(|status_id| format!("{label} · {}", segment_label(status_id, statuses)))
        .unwrap_or_else(|| label.to_owned());
    Some(ChartAction::Assignee {
        title,
        person: row.name.clone(),
        status_id,
    })
}

pub(crate) fn show_assignee_breakdown(
    ui: &mut Ui,
    tokens: &Tokens,
    tasks: &[Task],
    statuses: &[StatusDef],
    people: &[Person],
) -> Option<ChartAction> {
    if tasks.is_empty() {
        empty_state(ui, tokens, "No tasks match this dashboard yet.");
        return None;
    }
    let breakdown = assignee_breakdown(tasks, statuses, people);
    let max_total = breakdown
        .rows
        .iter()
        .map(|row| row.total)
        .max()
        .unwrap_or(1)
        .max(1);
    let mut clicked = None;
    for row in &breakdown.rows {
        if let Some(action) = assignee_row(ui, tokens, row, statuses, max_total) {
            clicked = Some(action);
        }
    }

    ui.add_space(4.0);
    let used: Vec<(&str, Color32)> = statuses
        .iter()
        .filter(|status| {
            breakdown.rows.iter().any(|row| {
                row.segments
                    .iter()
                    .any(|segment| segment.status_id.eq_ignore_ascii_case(&status.id))
            })
        })
        .map(|status| (status.name.as_str(), tokens.status_def_color(status)))
        .collect();
    if !used.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (label, color) in used {
                ui.label(
                    egui::RichText::new(format!("● {label}"))
                        .font(fonts::regular(10.0))
                        .color(color),
                );
            }
        });
    }
    if breakdown.multi_assignee_tasks > 0 {
        caption(
            ui,
            tokens,
            "Tasks with more than one assignee count once per person.",
        );
    }
    if !breakdown.no_task_people.is_empty() {
        let count = breakdown.no_task_people.len();
        let names = breakdown.no_task_people.join(", ");
        ui.label(
            egui::RichText::new(format!(
                "{count} active {} no tasks",
                if count == 1 {
                    "person has"
                } else {
                    "people have"
                }
            ))
            .font(fonts::regular(10.0))
            .color(tokens.text_faint),
        )
        .on_hover_text(names);
    }
    clicked
}

fn timeline_color(series: &StatusSeries, statuses: &[StatusDef], tokens: &Tokens) -> Color32 {
    status_color(&series.id, statuses, tokens)
}

pub(crate) fn show_status_timeline(
    ui: &mut Ui,
    tokens: &Tokens,
    tasks: &[Task],
    statuses: &[StatusDef],
    today: NaiveDate,
) {
    if tasks.is_empty() {
        empty_state(ui, tokens, "No tasks match this dashboard yet.");
        return;
    }
    let timeline = status_timeline(tasks, statuses, today, 30);
    if timeline.sparse {
        empty_state(
            ui,
            tokens,
            "No status changes in the last 30 days, so there is no trend to chart yet.",
        );
        ui.add_space(2.0);
        caption(
            ui,
            tokens,
            "Move a task between statuses to start the history.",
        );
        return;
    }

    let series: Vec<&StatusSeries> = timeline
        .series
        .iter()
        .filter(|series| series.counts.iter().any(|count| *count > 0))
        .collect();
    if series.is_empty() {
        empty_state(ui, tokens, "No status counts in this window.");
        return;
    }
    let max = series
        .iter()
        .flat_map(|series| series.counts.iter().copied())
        .max()
        .unwrap_or(1)
        .max(1);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 164.0), Sense::click());
    let plot = Rect::from_min_max(
        pos2(rect.left() + 26.0, rect.top() + 8.0),
        pos2(rect.right() - 8.0, rect.bottom() - 22.0),
    );
    let days = timeline.days.len().max(1);

    if ui.is_rect_visible(rect) {
        for fraction in [0.0, 0.5, 1.0] {
            let y = plot.bottom() - plot.height() * fraction;
            ui.painter().line_segment(
                [pos2(plot.left(), y), pos2(plot.right(), y)],
                Stroke::new(1.0, tokens.border),
            );
            ui.painter().text(
                pos2(plot.left() - 5.0, y),
                Align2::RIGHT_CENTER,
                ((max as f32) * fraction).round() as usize,
                fonts::regular(9.0),
                tokens.text_faint,
            );
        }

        let x_for = |index: usize| {
            if days <= 1 {
                plot.left()
            } else {
                plot.left() + plot.width() * index as f32 / (days - 1) as f32
            }
        };

        for line in &series {
            let points: Vec<Pos2> = line
                .counts
                .iter()
                .enumerate()
                .map(|(index, count)| {
                    pos2(
                        x_for(index),
                        plot.bottom() - *count as f32 / max as f32 * plot.height(),
                    )
                })
                .collect();
            if points.len() > 1 {
                ui.painter().add(Shape::line(
                    points,
                    Stroke::new(1.6, timeline_color(line, statuses, tokens)),
                ));
            }
        }

        for index in [0usize, 7, 14, 21, days.saturating_sub(1)] {
            if index >= days {
                continue;
            }
            if let Some(day) = timeline.days.get(index) {
                let x = x_for(index);
                let align = if index == 0 {
                    Align2::LEFT_TOP
                } else if index == days - 1 {
                    Align2::RIGHT_TOP
                } else {
                    Align2::CENTER_TOP
                };
                ui.painter().text(
                    pos2(x, plot.bottom() + 5.0),
                    align,
                    day.format("%b %-d").to_string(),
                    fonts::regular(9.0),
                    tokens.text_faint,
                );
            }
        }

        if let Some(pointer) = response.hover_pos() {
            if plot.expand(12.0).contains(pointer) {
                let index = (((pointer.x - plot.left()) / plot.width().max(1.0))
                    * (days.saturating_sub(1)) as f32)
                    .round()
                    .clamp(0.0, (days.saturating_sub(1)) as f32)
                    as usize;
                let x = x_for(index);
                ui.painter().line_segment(
                    [pos2(x, plot.top()), pos2(x, plot.bottom())],
                    Stroke::new(1.0, tokens.border_strong),
                );
                for line in &series {
                    let y = plot.bottom() - line.counts[index] as f32 / max as f32 * plot.height();
                    ui.painter().circle_filled(
                        pos2(x, y),
                        3.0,
                        timeline_color(line, statuses, tokens),
                    );
                }
            }
        }
    }

    let hovered_day = response.hover_pos().and_then(|pointer| {
        if !plot.expand(12.0).contains(pointer) || days == 0 {
            return None;
        }
        Some(
            (((pointer.x - plot.left()) / plot.width().max(1.0)) * (days - 1) as f32)
                .round()
                .clamp(0.0, (days - 1) as f32) as usize,
        )
    });
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Image, true, "Status over time, last 30 days")
    });
    let _ = response.on_hover_ui_at_pointer(|ui| {
        let Some(index) = hovered_day else {
            return;
        };
        if let Some(day) = timeline.days.get(index) {
            ui.label(
                egui::RichText::new(day.format("%A, %b %-d").to_string())
                    .font(fonts::medium(12.0))
                    .color(tokens.text),
            );
        }
        for line in &series {
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                ui.painter().circle_filled(
                    dot.center(),
                    4.0,
                    timeline_color(line, statuses, tokens),
                );
                ui.label(
                    egui::RichText::new(&line.label)
                        .font(fonts::regular(11.0))
                        .color(tokens.text_muted),
                );
                ui.label(
                    egui::RichText::new(line.counts[index].to_string())
                        .font(fonts::medium(11.0))
                        .color(tokens.text),
                );
            });
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for line in &series {
            ui.label(
                egui::RichText::new(format!("● {}", line.label))
                    .font(fonts::regular(10.0))
                    .color(timeline_color(line, statuses, tokens)),
            );
        }
    });
    caption(ui, tokens, "Hover a day for counts · last 30 days");
}

fn stat_block(ui: &mut Ui, tokens: &Tokens, width: f32, label: &str, value: &str, color: Color32) {
    ui.allocate_ui_with_layout(
        vec2(width, 40.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.label(
                egui::RichText::new(value)
                    .font(fonts::semibold(19.0))
                    .color(color),
            );
            ui.label(
                egui::RichText::new(label)
                    .font(fonts::regular(10.0))
                    .color(tokens.text_faint),
            );
        },
    );
}

pub(crate) fn show_time_totals(
    ui: &mut Ui,
    tokens: &Tokens,
    tasks: &[Task],
    now: DateTime<Utc>,
    hourly_rate: f64,
    currency: Currency,
) {
    if tasks.is_empty() {
        empty_state(ui, tokens, "No tasks match this dashboard yet.");
        return;
    }
    let totals = time_totals(tasks, now, hourly_rate);
    let width = ui.available_width();
    let stat_width = ((width - 16.0) / 3.0).max(74.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        stat_block(
            ui,
            tokens,
            stat_width,
            "Tracked",
            &hours_label(totals.tracked_seconds),
            tokens.accent,
        );
        stat_block(
            ui,
            tokens,
            stat_width,
            "Estimated",
            &hours_label(totals.estimated_seconds),
            tokens.text,
        );
        let billable = if hourly_rate > 0.0 {
            currency.format(totals.billable_amount)
        } else {
            "—".to_owned()
        };
        stat_block(
            ui,
            tokens,
            stat_width,
            "Billable",
            &billable,
            tokens.success,
        );
    });
    ui.add_space(4.0);

    match totals.progress {
        Some(progress) => {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(4), tokens.panel_alt);
            let ratio = progress.clamp(0.0, 1.0);
            let color = if progress > 1.0 {
                tokens.danger
            } else {
                tokens.accent
            };
            if ratio > 0.0 {
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, vec2(rect.width() * ratio, rect.height())),
                    CornerRadius::same(4),
                    color,
                );
            }
            ui.add_space(4.0);
            let text = if progress > 1.0 {
                format!(
                    "{:.0}% of estimate · over by {}",
                    progress * 100.0,
                    hours_label(
                        totals
                            .tracked_seconds
                            .saturating_sub(totals.estimated_seconds)
                    )
                )
            } else {
                format!(
                    "{:.0}% of estimate · {} with estimates",
                    progress * 100.0,
                    totals.estimated_tasks
                )
            };
            caption(ui, tokens, &text);
        }
        None => {
            caption(
                ui,
                tokens,
                "No estimates yet. Add a time estimate to compare.",
            );
        }
    }

    if totals.tracked_seconds == 0 {
        caption(ui, tokens, "No time tracked yet.");
    } else if totals.billable_entries == 0 {
        caption(ui, tokens, "No billable time logged.");
    } else if hourly_rate <= 0.0 {
        caption(
            ui,
            tokens,
            "Set an hourly rate in Settings to price billable time.",
        );
    } else {
        caption(
            ui,
            tokens,
            &format!("Billable at {}{:.0}/h", currency.symbol(), hourly_rate),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use maham_engine::{ActivityEntry, Status, Theme, TimeEntry};

    use crate::theme::{AccentScheme, Tokens};

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
    }

    fn at(year: i32, month: u32, day: u32, hour: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, hour, 0, 0)
            .single()
            .expect("valid test time")
    }

    fn status(id: &str, name: &str, kind: Status, order: u32) -> StatusDef {
        StatusDef {
            id: id.to_owned(),
            name: name.to_owned(),
            color: kind.default_color().to_owned(),
            kind,
            order,
            default: order == 0,
        }
    }

    fn statuses() -> Vec<StatusDef> {
        vec![
            status("todo", "To do", Status::Todo, 0),
            status("in_progress", "In progress", Status::InProgress, 1),
            status("done", "Done", Status::Done, 2),
        ]
    }

    fn person(name: &str, active: bool) -> Person {
        let mut person = Person::new(name.to_lowercase(), name);
        person.active = active;
        person
    }

    fn task(
        id: &str,
        status_id: &str,
        priority: Priority,
        created: DateTime<Utc>,
        assignees: &[&str],
    ) -> Task {
        let mut task = Task::new(id, id, created);
        task.status = status_id.to_owned();
        task.status_name = status_id.to_owned();
        task.priority = priority;
        task.assignees = assignees.iter().map(|name| (*name).to_owned()).collect();
        task
    }

    fn tokens() -> Tokens {
        Tokens::for_theme(Theme::Dark, AccentScheme::Violet, false)
    }

    #[test]
    fn percentages_use_largest_remainder_and_sum_to_one_hundred() {
        assert_eq!(rounded_percentages(&[1, 1, 1]), vec![34, 33, 33]);
        assert_eq!(rounded_percentages(&[1, 2, 3]), vec![17, 33, 50]);
        assert_eq!(rounded_percentages(&[0, 1, 0]), vec![0, 100, 0]);
        assert_eq!(rounded_percentages(&[0, 0]), vec![0, 0]);
        let counts = [7, 11, 13, 17, 19, 23];
        assert_eq!(rounded_percentages(&counts).iter().sum::<u32>(), 100);
    }

    #[test]
    fn status_breakdown_counts_catalogue_order_and_unknown_ids() {
        let tasks = vec![
            task("a", "todo", Priority::None, at(2026, 12, 1, 9), &[]),
            task("b", "todo", Priority::None, at(2026, 12, 1, 9), &[]),
            task("c", "done", Priority::None, at(2026, 12, 1, 9), &[]),
            task("d", "review", Priority::None, at(2026, 12, 1, 9), &[]),
        ];
        let breakdown = status_breakdown(&tasks, &statuses());

        assert_eq!(breakdown.len(), 4);
        assert_eq!(
            breakdown
                .iter()
                .map(|slice| (slice.id.as_str(), slice.count, slice.percent))
                .collect::<Vec<_>>(),
            vec![
                ("todo", 2, 50),
                ("in_progress", 0, 0),
                ("done", 1, 25),
                ("review", 1, 25),
            ]
        );
        assert_eq!(breakdown.iter().map(|slice| slice.count).sum::<usize>(), 4);
        assert_eq!(
            breakdown.iter().map(|slice| slice.percent).sum::<u32>(),
            100
        );
    }

    #[test]
    fn priority_breakdown_counts_every_priority_and_percentages() {
        let tasks = vec![
            task("a", "todo", Priority::Urgent, at(2026, 12, 1, 9), &[]),
            task("b", "todo", Priority::High, at(2026, 12, 1, 9), &[]),
            task("c", "todo", Priority::High, at(2026, 12, 1, 9), &[]),
            task("d", "todo", Priority::None, at(2026, 12, 1, 9), &[]),
        ];
        let breakdown = priority_breakdown(&tasks);

        assert_eq!(
            breakdown
                .iter()
                .map(|row| (row.priority, row.count, row.percent))
                .collect::<Vec<_>>(),
            vec![
                (Priority::Urgent, 1, 25),
                (Priority::High, 2, 50),
                (Priority::Normal, 0, 0),
                (Priority::Low, 0, 0),
                (Priority::None, 1, 25),
            ]
        );
        assert_eq!(breakdown.iter().map(|row| row.percent).sum::<u32>(), 100);
    }

    #[test]
    fn assignee_rows_sort_by_total_and_count_multi_assignee_tasks_per_person() {
        let people = vec![
            person("Alice", true),
            person("Bob", true),
            person("Zoe", false),
            person("Ida", true),
        ];
        let tasks = vec![
            task(
                "a",
                "todo",
                Priority::None,
                at(2026, 12, 1, 9),
                &["Alice", "Bob"],
            ),
            task("b", "done", Priority::None, at(2026, 12, 1, 9), &["Alice"]),
            task(
                "c",
                "in_progress",
                Priority::None,
                at(2026, 12, 1, 9),
                &["Bob"],
            ),
            task("d", "todo", Priority::None, at(2026, 12, 1, 9), &[]),
            task("e", "done", Priority::None, at(2026, 12, 1, 9), &["Zoe"]),
        ];
        let breakdown = assignee_breakdown(&tasks, &statuses(), &people);

        type RowSummary<'a> = (&'a str, usize, bool, Vec<(&'a str, usize)>);
        let rows: Vec<RowSummary<'_>> = breakdown
            .rows
            .iter()
            .map(|row| {
                (
                    row.name.as_deref().unwrap_or("Unassigned"),
                    row.total,
                    row.inactive,
                    row.segments
                        .iter()
                        .map(|segment| (segment.status_id.as_str(), segment.count))
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                ("Alice", 2, false, vec![("todo", 1), ("done", 1)]),
                ("Bob", 2, false, vec![("todo", 1), ("in_progress", 1)]),
                ("Zoe", 1, true, vec![("done", 1)]),
                ("Unassigned", 1, false, vec![("todo", 1)]),
            ]
        );
        assert_eq!(breakdown.multi_assignee_tasks, 1);
        assert_eq!(breakdown.no_task_people, vec!["Ida".to_owned()]);
    }

    #[test]
    fn timeline_buckets_thirty_days_and_starts_current_status_at_last_change() {
        let today = date(2026, 12, 6);
        let mut changed = task("changed", "done", Priority::None, at(2026, 10, 20, 9), &[]);
        let mut change = ActivityEntry::new("status", "changed the status");
        change.created_at = at(2026, 11, 26, 9);
        changed.activity.push(change);
        let created_recently = task(
            "recent",
            "in_progress",
            Priority::None,
            at(2026, 12, 1, 9),
            &[],
        );
        let always_todo = task("always", "todo", Priority::None, at(2026, 10, 20, 9), &[]);
        let timeline = status_timeline(
            &[changed, created_recently, always_todo],
            &statuses(),
            today,
            30,
        );

        assert_eq!(timeline.days.len(), 30);
        assert_eq!(timeline.days[0], date(2026, 11, 7));
        assert_eq!(timeline.days[29], today);
        assert_eq!(timeline.change_count, 1);
        assert!(!timeline.sparse);

        let todo = timeline
            .series
            .iter()
            .find(|series| series.id == "todo")
            .unwrap();
        let done = timeline
            .series
            .iter()
            .find(|series| series.id == "done")
            .unwrap();
        let progress = timeline
            .series
            .iter()
            .find(|series| series.id == "in_progress")
            .unwrap();
        assert_eq!(todo.counts[0], 1);
        assert_eq!(todo.counts[29], 1);
        assert_eq!(done.counts[18], 0);
        assert_eq!(done.counts[19], 1);
        assert_eq!(done.counts[29], 1);
        assert_eq!(progress.counts[23], 0);
        assert_eq!(progress.counts[24], 1);
        assert_eq!(progress.counts[29], 1);
    }

    #[test]
    fn timeline_marks_a_window_with_no_status_changes_as_sparse() {
        let today = date(2026, 12, 6);
        let task = task("a", "todo", Priority::None, at(2026, 12, 1, 9), &[]);
        let timeline = status_timeline(&[task], &statuses(), today, 30);

        assert_eq!(timeline.change_count, 0);
        assert!(timeline.sparse);
        assert_eq!(timeline.days.len(), 30);
        assert_eq!(
            timeline
                .series
                .iter()
                .find(|series| series.id == "todo")
                .unwrap()
                .counts
                .iter()
                .sum::<usize>(),
            6
        );
    }

    #[test]
    fn time_totals_include_running_and_billable_time() {
        let now = at(2026, 12, 6, 12);
        let mut task = task("a", "todo", Priority::None, at(2026, 12, 1, 9), &[]);
        task.time_estimate = Some(7200);
        let mut billable = TimeEntry::manual(at(2026, 12, 6, 8), 3600);
        billable.billable = true;
        task.time_entries.push(billable);
        task.time_entries
            .push(TimeEntry::running(at(2026, 12, 6, 11)));

        let totals = time_totals(&[task], now, 50.0);
        assert_eq!(totals.tracked_seconds, 7200);
        assert_eq!(totals.estimated_seconds, 7200);
        assert_eq!(totals.billable_seconds, 3600);
        assert!((totals.billable_amount - 50.0).abs() < f64::EPSILON);
        assert_eq!(totals.estimated_tasks, 1);
        assert_eq!(totals.billable_entries, 1);
        assert_eq!(totals.progress, Some(1.0));
        assert_eq!(hours_label(0), "0 h");
        assert_eq!(hours_label(5400), "1.5 h");
        assert_eq!(hours_label(7200), "2 h");
        assert_eq!(Currency::Usd.format(totals.billable_amount), "$50.00");
        assert_eq!(Currency::Jpy.format(50.0), "¥50");
    }

    #[test]
    fn empty_scope_helpers_stay_empty() {
        assert!(status_breakdown(&[], &statuses())
            .iter()
            .all(|slice| slice.count == 0));
        assert!(priority_breakdown(&[]).iter().all(|row| row.count == 0));
        assert!(assignee_breakdown(&[], &statuses(), &[]).rows.is_empty());
        assert_eq!(time_totals(&[], at(2026, 12, 6, 12), 50.0).progress, None);
    }

    #[test]
    fn chart_colours_follow_the_status_catalogue() {
        let catalogue = statuses();
        let tokens = tokens();
        assert_eq!(
            status_color("done", &catalogue, &tokens),
            crate::theme::parse_color("#2ECC71").unwrap()
        );
        assert_eq!(
            status_color("missing", &catalogue, &tokens),
            tokens.text_faint
        );
    }
}
