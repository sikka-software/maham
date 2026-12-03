//! The ClickUp-style configurable task table.
//!
//! Layout is computed once per frame so the header, group rows, and task rows
//! share the exact same column positions. The table is deliberately painted
//! manually: columns are dynamic (custom fields), so a fixed `Grid` would fight
//! the model rather than help.

use chrono::Local;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo,
};
use maham_engine::{
    FieldDef, FieldKind, FieldValue, Priority, Status, Task, WorkspaceConfig, COL_COMMENTS,
    COL_CREATED_AT, COL_DUE_DATE, COL_LIST, COL_PRIORITY, COL_STATUS, COL_TAGS, COL_TITLE,
};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_SM};
use crate::widgets::{self, Icon};

pub const HEADER_HEIGHT: f32 = 39.0;
pub const ROW_HEIGHT: f32 = 36.0;
pub const GROUP_HEIGHT: f32 = 36.0;
const CHECKBOX_WIDTH: f32 = 27.0;
const ADD_COLUMN_WIDTH: f32 = 30.0;
const CELL_PAD: f32 = 10.0;
const TITLE_MIN: f32 = 240.0;
const TITLE_MAX: f32 = 2400.0;

#[derive(Debug, Clone)]
pub struct ColumnSlot {
    pub id: String,
    pub x: f32,
    pub width: f32,
    pub field: Option<FieldDef>,
}

#[derive(Debug, Clone)]
pub struct TableLayout {
    pub total_width: f32,
    pub slots: Vec<ColumnSlot>,
    pub add_column_x: f32,
}

impl TableLayout {
    pub fn new(available_width: f32, config: &WorkspaceConfig) -> Self {
        let visible: Vec<&maham_engine::ColumnConfig> = config.visible_columns().collect();
        let fixed: f32 = visible
            .iter()
            .filter(|column| column.id != COL_TITLE)
            .map(|column| column.width)
            .sum();
        let available = (available_width - CHECKBOX_WIDTH - ADD_COLUMN_WIDTH).max(TITLE_MIN);
        let fill_width = (available - fixed).max(TITLE_MIN);
        let title_width = config
            .title_width
            .map_or(fill_width, |width| width.clamp(TITLE_MIN, TITLE_MAX));

        let mut x = CHECKBOX_WIDTH;
        let mut slots = Vec::with_capacity(visible.len());
        for column in visible {
            let width = if column.id == COL_TITLE {
                title_width
            } else {
                column.width
            };
            let field = maham_engine::field_id_from_column(&column.id)
                .and_then(|field_id| config.field(field_id))
                .cloned();
            slots.push(ColumnSlot {
                id: column.id.clone(),
                x,
                width,
                field,
            });
            x += width;
        }

        Self {
            total_width: (x + ADD_COLUMN_WIDTH).max(available_width),
            add_column_x: x,
            slots,
        }
    }

    pub fn title_slot(&self) -> Option<&ColumnSlot> {
        self.slots.iter().find(|slot| slot.id == COL_TITLE)
    }
}

#[derive(Debug, Default)]
pub struct HeaderResponse {
    pub sort: Option<(String, bool)>,
    pub hide_column: Option<String>,
    pub move_column: Option<(String, isize)>,
    pub edit_field: Option<String>,
    pub delete_field: Option<String>,
    pub resize: Option<(String, f32)>,
    pub open_columns: bool,
}

pub fn header(
    ui: &mut Ui,
    tokens: &Tokens,
    layout: &TableLayout,
    config: &WorkspaceConfig,
) -> HeaderResponse {
    let width = layout.total_width.max(ui.available_width());
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEADER_HEIGHT), Sense::hover());
    let painter = ui.painter().clone();
    let mut response = HeaderResponse::default();

    painter.hline(
        rect.x_range(),
        rect.top() + 4.0,
        Stroke::new(1.0, tokens.border),
    );

    for slot in &layout.slots {
        let cell = Rect::from_min_size(
            pos2(rect.left() + slot.x, rect.top()),
            vec2(slot.width, HEADER_HEIGHT),
        );
        let id = ui.scope_id().with(("table-header", &slot.id));
        let cell_response = ui.interact(cell, id, Sense::click());
        let sorted = config
            .sort
            .as_ref()
            .is_some_and(|sort| sort.column == slot.id);
        cell_response
            .widget_info(|| WidgetInfo::selected(Role::Button, true, sorted, column_label(slot)));
        let hovered = cell_response.hovered();

        if hovered {
            painter.rect_filled(
                cell.shrink2(vec2(1.0, 3.0)),
                CornerRadius::same(RADIUS_SM),
                tokens.panel_hover,
            );
        }

        let label = column_label(slot);
        let text_color = if hovered {
            tokens.text
        } else {
            tokens.text_faint
        };
        painter.text(
            pos2(cell.left() + CELL_PAD, cell.center().y - 2.0),
            Align2::LEFT_CENTER,
            &label,
            fonts::regular(12.0),
            text_color,
        );

        let sort = config.sort.as_ref().filter(|sort| sort.column == slot.id);
        if let Some(sort) = sort {
            let icon = if sort.descending {
                Icon::SortDesc
            } else {
                Icon::SortAsc
            };
            widgets::paint_icon(
                &painter,
                Rect::from_center_size(
                    pos2(cell.right() - 16.0, cell.center().y),
                    vec2(12.0, 12.0),
                ),
                icon,
                tokens.accent,
                Color32::TRANSPARENT,
            );
        }

        let mut action = None;
        cell_response.context_menu(|ui| {
            widgets::menu_ui(ui, tokens);
            let sort = config.sort.as_ref().filter(|sort| sort.column == slot.id);
            let ascending = sort.is_some_and(|sort| !sort.descending);
            if widgets::menu_item(
                ui,
                tokens,
                if ascending {
                    Icon::SortDesc
                } else {
                    Icon::SortAsc
                },
                if ascending {
                    "Sort descending"
                } else {
                    "Sort ascending"
                },
                if sort.is_some() {
                    tokens.accent
                } else {
                    tokens.text_muted
                },
            )
            .clicked()
            {
                action = Some(HeaderAction::Sort(ascending));
                ui.close();
            }
            if slot.id != COL_TITLE
                && widgets::menu_item(ui, tokens, Icon::Close, "Hide column", tokens.text_muted)
                    .clicked()
            {
                action = Some(HeaderAction::Hide);
                ui.close();
            }
            if widgets::menu_item(ui, tokens, Icon::ArrowLeft, "Move left", tokens.text_muted)
                .clicked()
            {
                action = Some(HeaderAction::Move(-1));
                ui.close();
            }
            if widgets::menu_item(
                ui,
                tokens,
                Icon::ArrowRight,
                "Move right",
                tokens.text_muted,
            )
            .clicked()
            {
                action = Some(HeaderAction::Move(1));
                ui.close();
            }
            if let Some(field) = &slot.field {
                widgets::menu_separator(ui, tokens);
                if widgets::menu_item(ui, tokens, Icon::Pencil, "Edit field", tokens.text_muted)
                    .clicked()
                {
                    action = Some(HeaderAction::EditField(field.id.clone()));
                    ui.close();
                }
                if widgets::menu_item(ui, tokens, Icon::Trash, "Delete field", tokens.danger)
                    .clicked()
                {
                    action = Some(HeaderAction::DeleteField(field.id.clone()));
                    ui.close();
                }
            }
        });

        match action {
            Some(HeaderAction::Sort(descending)) => {
                response.sort = Some((slot.id.clone(), descending));
            }
            Some(HeaderAction::Hide) => response.hide_column = Some(slot.id.clone()),
            Some(HeaderAction::Move(offset)) => {
                response.move_column = Some((slot.id.clone(), offset));
            }
            Some(HeaderAction::EditField(id)) => response.edit_field = Some(id),
            Some(HeaderAction::DeleteField(id)) => response.delete_field = Some(id),
            None => {}
        }

        if cell_response.clicked() {
            let descending = config
                .sort
                .as_ref()
                .is_some_and(|sort| sort.column == slot.id && !sort.descending);
            response.sort = Some((slot.id.clone(), descending));
        }

        // Column resize handle.
        let handle = Rect::from_min_max(
            pos2(cell.right() - 8.0, cell.top()),
            pos2(cell.right(), cell.bottom()),
        );
        let handle_response = ui.interact(
            handle,
            ui.scope_id().with(("table-resize", &slot.id)),
            Sense::drag(),
        );
        handle_response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("Resize {}", column_label(slot)),
            )
        });
        if handle_response.hovered() || handle_response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            painter.vline(
                cell.right(),
                cell.y_range().shrink(3.0),
                Stroke::new(1.0, tokens.accent),
            );
        }
        if handle_response.dragged() {
            let x = handle_response
                .interact_pointer_pos()
                .map_or(cell.right(), |pos| pos.x);
            painter.vline(x, cell.y_range(), Stroke::new(2.0, tokens.accent));
        }
        let drag_key = ui.scope_id().with(("table-resize-start", &slot.id));
        if handle_response.drag_started() {
            if let Some(pos) = handle_response.interact_pointer_pos() {
                ui.data_mut(|data| data.insert_temp(drag_key, pos.x));
            }
        }
        if handle_response.drag_stopped() {
            let start_x = ui.data_mut(|data| data.remove_temp::<f32>(drag_key));
            if let (Some(start_x), Some(end_x)) = (
                start_x,
                ui.input(|input| input.pointer.latest_pos().map(|pos| pos.x)),
            ) {
                response.resize = Some((slot.id.clone(), slot.width + (end_x - start_x)));
            }
        }
    }

    // ClickUp keeps the header clean; columns are managed from the `...` menu.
    let _ = layout.add_column_x;
    response
}

enum HeaderAction {
    Sort(bool),
    Hide,
    Move(isize),
    EditField(String),
    DeleteField(String),
}

#[derive(Debug, Default)]
pub struct GroupResponse {
    pub toggle: bool,
    pub add: bool,
}

pub fn group_header(
    ui: &mut Ui,
    tokens: &Tokens,
    width: f32,
    label: &str,
    count: usize,
    color: Color32,
    collapsed: bool,
) -> GroupResponse {
    let (rect, response) = ui.allocate_exact_size(vec2(width, GROUP_HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{label} ({count})")));
    let painter = ui.painter().clone();
    let mut result = GroupResponse::default();
    // Keep the group label pinned to the viewport when the table is scrolled
    // horizontally; the row background still spans the full table width.
    let left = rect.left().max(ui.clip_rect().left());

    let content_y = rect.center().y;
    let chevron = Rect::from_center_size(pos2(left + 32.0, content_y), vec2(12.0, 12.0));
    widgets::paint_icon(
        &painter,
        chevron,
        if collapsed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        },
        tokens.text_faint,
        Color32::TRANSPARENT,
    );

    let chip_text = if color.a() == 0 {
        tokens.text
    } else {
        color_on(color)
    };
    let font = if color.a() == 0 {
        fonts::semibold(13.0)
    } else {
        fonts::medium(13.0)
    };
    let galley = painter.layout_no_wrap(label.to_owned(), font, chip_text);
    let chip = Rect::from_min_size(
        pos2(left + 45.0, content_y - 12.0),
        vec2(
            galley.size().x + if color.a() == 0 { 0.0 } else { 20.0 },
            24.0,
        ),
    );
    if color.a() != 0 {
        painter.rect_filled(chip, CornerRadius::same(4), color);
        painter.galley(
            pos2(chip.left() + 10.0, chip.center().y - galley.size().y / 2.0),
            galley,
            chip_text,
        );
    } else {
        painter.galley(
            pos2(chip.left(), chip.center().y - galley.size().y / 2.0),
            galley,
            chip_text,
        );
    }

    let count = count.to_string();
    let count_width = painter
        .layout_no_wrap(count.clone(), fonts::regular(12.0), tokens.text_faint)
        .size()
        .x;
    painter.text(
        pos2(chip.right() + 10.0, content_y),
        Align2::LEFT_CENTER,
        &count,
        fonts::regular(12.0),
        tokens.text_faint,
    );

    let add = Rect::from_center_size(
        pos2(chip.right() + 10.0 + count_width + 16.0, content_y),
        vec2(18.0, 18.0),
    );
    let add_response = ui.interact(
        add,
        ui.scope_id().with(("group-add", label)),
        Sense::click(),
    );
    add_response
        .widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Add task to {label}")));
    if response.hovered() || add_response.hovered() {
        if add_response.hovered() {
            painter.rect_filled(add, CornerRadius::same(RADIUS_SM), tokens.panel_hover);
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        widgets::paint_icon(
            &painter,
            add.shrink(4.0),
            Icon::Plus,
            if add_response.hovered() {
                tokens.text
            } else {
                tokens.text_faint
            },
            Color32::TRANSPARENT,
        );
    }

    if response.clicked() && !add_response.clicked() {
        result.toggle = true;
    }
    if add_response.clicked() {
        result.add = true;
    }
    result
}

#[derive(Debug, Clone)]
pub struct CellEditRequest {
    pub key: String,
    pub column: String,
    pub rect: Rect,
}

#[derive(Debug, Default)]
pub struct RowResponse {
    pub select: bool,
    pub open_comments: bool,
    pub toggle: bool,
    pub toggle_field: Option<(String, bool)>,
    pub edit: Option<CellEditRequest>,
    pub response: Option<Response>,
}

pub fn row(
    ui: &mut Ui,
    tokens: &Tokens,
    layout: &TableLayout,
    task: &Task,
    today: chrono::NaiveDate,
    selected: bool,
) -> RowResponse {
    let width = layout.total_width.max(ui.available_width());
    let (rect, row_response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
    let painter = ui.painter().clone();
    let hovered = ui.rect_contains_pointer(rect);
    let mut result = RowResponse {
        response: Some(row_response.clone()),
        ..Default::default()
    };

    if selected || hovered {
        painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            if selected {
                tokens.panel_alt
            } else if tokens.dark {
                Color32::from_rgb(20, 20, 20)
            } else {
                tokens.panel_hover
            },
        );
    }
    if selected {
        painter.rect_filled(
            Rect::from_center_size(pos2(rect.left() + 2.0, rect.center().y), vec2(2.0, 18.0)),
            CornerRadius::same(1),
            tokens.accent,
        );
    }

    // Completion checkbox. ClickUp keeps it out of the way until hover and
    // leaves a wide, calm gap before the task title.
    let check_rect =
        Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), vec2(14.0, 14.0));
    let check_response = ui.interact(
        check_rect,
        ui.scope_id().with(("task-check", task.key())),
        Sense::click(),
    );
    let done = task.is_done();
    check_response.widget_info(|| {
        WidgetInfo::selected(Role::CheckBox, true, done, format!("Toggle {}", task.title))
    });
    if done || hovered || selected || check_response.hovered() {
        painter.rect(
            check_rect,
            CornerRadius::same(3),
            if done {
                tokens.accent
            } else {
                Color32::TRANSPARENT
            },
            Stroke::new(
                1.0,
                if done {
                    tokens.accent
                } else {
                    tokens.border_strong
                },
            ),
            StrokeKind::Inside,
        );
    }
    if done {
        widgets::paint_icon(
            &painter,
            check_rect.shrink(2.5),
            Icon::Check,
            tokens.on_accent,
            Color32::TRANSPARENT,
        );
    }
    if check_response.clicked() {
        result.toggle = true;
    }

    for slot in &layout.slots {
        let cell = Rect::from_min_size(
            pos2(rect.left() + slot.x, rect.top()),
            vec2(slot.width, ROW_HEIGHT),
        );
        let cell_response = ui.interact(
            cell,
            ui.scope_id().with(("task-cell", task.key(), &slot.id)),
            if slot.id == COL_TITLE {
                Sense::click_and_drag()
            } else {
                Sense::click()
            },
        );
        if slot.id == COL_TITLE {
            // The title cell is the "task row" for scripts and screen readers:
            // clicking its centre selects the task without hitting an editor.
            cell_response
                .widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &task.title));
            if cell_response.drag_started_by(egui::PointerButton::Primary) {
                // Dropping the task on a sidebar list moves it there, matching
                // ClickUp's drag-from-the-row interaction.
                egui::DragAndDrop::set_payload(ui.ctx(), widgets::BoardDrag { key: task.key() });
            }
        } else {
            let column = column_label(slot);
            cell_response.widget_info(|| {
                WidgetInfo::labeled(Role::Button, true, format!("{column} · {}", task.title))
            });
        }
        if cell_response.hovered() && slot.id != COL_TITLE {
            painter.rect_filled(
                cell.shrink2(vec2(2.0, 5.0)),
                CornerRadius::same(RADIUS_SM),
                tokens.panel_hover,
            );
        }

        let inner = cell.shrink2(vec2(CELL_PAD, 0.0));
        let mut clip = painter.clone();
        clip.set_clip_rect(inner.intersect(ui.clip_rect()));

        match slot.id.as_str() {
            COL_TITLE => {
                let color = if task.is_done() {
                    tokens.text_muted
                } else {
                    tokens.text
                };
                let galley = clip.layout_no_wrap(task.title.clone(), fonts::regular(14.0), color);
                let text_pos = pos2(inner.left(), cell.center().y - galley.size().y / 2.0);
                let width = galley.size().x;
                let strike_y = galley
                    .rows
                    .first()
                    .and_then(|row| {
                        row.row
                            .glyphs
                            .first()
                            .map(|glyph| text_pos.y + row.pos.y + glyph.pos.y)
                    })
                    .map_or(cell.center().y, |baseline| baseline - 4.0);
                clip.galley(text_pos, galley, color);
                if task.is_done() {
                    clip.line_segment(
                        [
                            pos2(inner.left(), strike_y),
                            pos2(inner.left() + width, strike_y),
                        ],
                        Stroke::new(1.0, tokens.text_faint),
                    );
                }
                if cell_response.clicked() {
                    result.select = true;
                }
            }
            COL_COMMENTS => {
                widgets::paint_icon(
                    &clip,
                    Rect::from_center_size(
                        pos2(inner.left() + 7.0, cell.center().y),
                        vec2(14.0, 14.0),
                    ),
                    Icon::Comment,
                    if task.comments.is_empty() {
                        tokens.text_faint
                    } else {
                        tokens.text_muted
                    },
                    Color32::TRANSPARENT,
                );
                clip.text(
                    pos2(inner.left() + 19.0, cell.center().y),
                    Align2::LEFT_CENTER,
                    task.comments.len().to_string(),
                    fonts::regular(12.0),
                    if task.comments.is_empty() {
                        tokens.text_faint
                    } else {
                        tokens.text_muted
                    },
                );
                if cell_response.clicked() {
                    result.select = true;
                    result.open_comments = true;
                }
            }
            COL_STATUS => {
                draw_status_chip(&clip, tokens, inner, task.status);
                if cell_response.clicked() && !check_response.clicked() {
                    result.edit = Some(CellEditRequest {
                        key: task.key(),
                        column: slot.id.clone(),
                        rect: cell,
                    });
                }
            }
            COL_PRIORITY => {
                draw_priority(&clip, tokens, inner, task.priority);
                if cell_response.clicked() {
                    result.edit = Some(CellEditRequest {
                        key: task.key(),
                        column: slot.id.clone(),
                        rect: cell,
                    });
                }
            }
            COL_DUE_DATE => {
                draw_due(&clip, tokens, inner, task, today);
                if cell_response.clicked() {
                    result.edit = Some(CellEditRequest {
                        key: task.key(),
                        column: slot.id.clone(),
                        rect: cell,
                    });
                }
            }
            COL_TAGS => {
                draw_tags(&clip, tokens, inner, task);
                if cell_response.clicked() {
                    result.select = true;
                }
            }
            COL_LIST => {
                let name = task
                    .list
                    .as_deref()
                    .map(maham_engine::list_name)
                    .unwrap_or("Inbox");
                widgets::paint_icon(
                    &clip,
                    Rect::from_center_size(
                        pos2(inner.left() + 6.0, cell.center().y),
                        vec2(12.0, 12.0),
                    ),
                    Icon::Folder,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
                clip.text(
                    pos2(inner.left() + 18.0, cell.center().y),
                    Align2::LEFT_CENTER,
                    name,
                    fonts::regular(11.5),
                    tokens.text_muted,
                );
                if cell_response.clicked() {
                    result.edit = Some(CellEditRequest {
                        key: task.key(),
                        column: slot.id.clone(),
                        rect: cell,
                    });
                }
            }
            COL_CREATED_AT => {
                let label = task
                    .created_at
                    .with_timezone(&Local)
                    .format("%b %-d")
                    .to_string();
                clip.text(
                    pos2(inner.left(), cell.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    fonts::regular(11.5),
                    tokens.text_faint,
                );
            }
            _ => {
                if let Some(field) = &slot.field {
                    draw_field(
                        &clip,
                        tokens,
                        inner,
                        cell,
                        task,
                        field,
                        cell_response.clicked(),
                        &mut result,
                    );
                }
            }
        }
    }

    if row_response.clicked() && result.edit.is_none() {
        result.select = true;
    }
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.border),
    );
    result
}

fn draw_status_chip(painter: &egui::Painter, tokens: &Tokens, inner: Rect, status: Status) {
    let color = tokens.status_color(status);
    let label = status.label();
    let galley = painter.layout_no_wrap(label.to_owned(), fonts::medium(11.5), color);
    let pill = Rect::from_min_size(
        pos2(inner.left(), inner.center().y - 11.0),
        vec2(galley.size().x + 24.0, 22.0),
    );
    painter.rect_filled(pill, CornerRadius::same(4), Tokens::with_alpha(color, 28));
    painter.circle_filled(pos2(pill.left() + 10.0, pill.center().y), 3.0, color);
    painter.galley(
        pos2(pill.left() + 18.0, pill.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

fn draw_priority(painter: &egui::Painter, tokens: &Tokens, inner: Rect, priority: Priority) {
    let color = tokens.priority_color(priority);
    widgets::paint_icon(
        painter,
        Rect::from_center_size(pos2(inner.left() + 6.0, inner.center().y), vec2(12.0, 12.0)),
        Icon::Flag,
        color,
        Color32::TRANSPARENT,
    );
    painter.text(
        pos2(inner.left() + 18.0, inner.center().y),
        Align2::LEFT_CENTER,
        priority.label(),
        fonts::regular(12.0),
        tokens.text_muted,
    );
}

fn draw_due(
    painter: &egui::Painter,
    tokens: &Tokens,
    inner: Rect,
    task: &Task,
    today: chrono::NaiveDate,
) {
    let overdue = task
        .due_date
        .is_some_and(|due| due < today && !task.is_done());
    let label = if overdue {
        task.due_date
            .map(|due| due.format("%b %-d").to_string())
            .unwrap_or_default()
    } else {
        match task.due_label(today) {
            Some(label) => label,
            None => {
                widgets::paint_icon(
                    painter,
                    Rect::from_center_size(
                        pos2(inner.left() + 7.0, inner.center().y),
                        vec2(14.0, 14.0),
                    ),
                    Icon::Calendar,
                    tokens.text_faint,
                    Color32::TRANSPARENT,
                );
                return;
            }
        }
    };
    let color = if overdue {
        tokens.danger
    } else if task
        .due_date
        .is_some_and(|due| due == today || due == today + chrono::Days::new(1))
    {
        tokens.warning
    } else {
        tokens.text_muted
    };
    painter.text(
        pos2(inner.left(), inner.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(12.0),
        color,
    );
}

fn draw_tags(painter: &egui::Painter, tokens: &Tokens, inner: Rect, task: &Task) {
    if task.tags.is_empty() {
        painter.text(
            pos2(inner.left(), inner.center().y),
            Align2::LEFT_CENTER,
            "—",
            fonts::regular(11.5),
            tokens.text_faint,
        );
        return;
    }

    let mut x = inner.left();
    for (index, tag) in task.tags.iter().take(2).enumerate() {
        let label = format!("#{tag}");
        let galley = painter.layout_no_wrap(label, fonts::regular(10.0), tokens.text_muted);
        let width = galley.size().x + 12.0;
        if index > 0 && x + width > inner.right() {
            break;
        }
        let pill = Rect::from_min_size(pos2(x, inner.center().y - 9.0), vec2(width, 18.0));
        painter.rect_filled(pill, CornerRadius::same(3), tokens.panel_alt);
        painter.galley(
            pos2(pill.left() + 6.0, pill.center().y - galley.size().y / 2.0),
            galley,
            tokens.text_muted,
        );
        x += width + 4.0;
    }
    if task.tags.len() > 2 && x + 24.0 < inner.right() {
        painter.text(
            pos2(x, inner.center().y),
            Align2::LEFT_CENTER,
            format!("+{}", task.tags.len() - 2),
            fonts::regular(10.0),
            tokens.text_faint,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_field(
    painter: &egui::Painter,
    tokens: &Tokens,
    inner: Rect,
    cell: Rect,
    task: &Task,
    field: &FieldDef,
    clicked: bool,
    result: &mut RowResponse,
) {
    let value = task.field(&field.id);
    match field.kind {
        FieldKind::Checkbox => {
            let checked = value.and_then(FieldValue::as_bool).unwrap_or(false);
            let box_rect = Rect::from_center_size(
                pos2(inner.left() + 8.0, inner.center().y),
                vec2(15.0, 15.0),
            );
            painter.rect(
                box_rect,
                CornerRadius::same(3),
                if checked {
                    tokens.accent
                } else {
                    Color32::TRANSPARENT
                },
                Stroke::new(
                    1.0,
                    if checked {
                        tokens.accent
                    } else {
                        tokens.border_strong
                    },
                ),
                StrokeKind::Inside,
            );
            if checked {
                widgets::paint_icon(
                    painter,
                    box_rect.shrink(3.0),
                    Icon::Check,
                    tokens.on_accent,
                    Color32::TRANSPARENT,
                );
            }
            if clicked {
                result.toggle_field = Some((field.id.clone(), !checked));
            }
        }
        FieldKind::Number => {
            painter.text(
                pos2(inner.right(), inner.center().y),
                Align2::RIGHT_CENTER,
                value
                    .and_then(FieldValue::as_number)
                    .map(format_number)
                    .unwrap_or_else(|| "—".to_owned()),
                fonts::regular(11.5),
                if value.is_some() {
                    tokens.text_muted
                } else {
                    tokens.text_faint
                },
            );
            if clicked {
                result.edit = Some(CellEditRequest {
                    key: task.key(),
                    column: maham_engine::column_id_for_field(&field.id),
                    rect: cell,
                });
            }
        }
        FieldKind::Select => {
            if let Some(text) = value.and_then(FieldValue::as_text) {
                let color = option_color(text);
                let galley =
                    painter.layout_no_wrap(text.to_owned(), fonts::regular(10.5), color_on(color));
                let pill = Rect::from_min_size(
                    pos2(inner.left(), inner.center().y - 9.0),
                    vec2(galley.size().x + 16.0, 18.0),
                );
                painter.rect_filled(pill, CornerRadius::same(3), color);
                painter.text(
                    pos2(pill.left() + 8.0, pill.center().y),
                    Align2::LEFT_CENTER,
                    text,
                    fonts::regular(10.5),
                    color_on(color),
                );
            } else {
                painter.text(
                    pos2(inner.left(), inner.center().y),
                    Align2::LEFT_CENTER,
                    "—",
                    fonts::regular(11.5),
                    tokens.text_faint,
                );
            }
            if clicked {
                result.edit = Some(CellEditRequest {
                    key: task.key(),
                    column: maham_engine::column_id_for_field(&field.id),
                    rect: cell,
                });
            }
        }
        FieldKind::Text | FieldKind::Date => {
            let text = value
                .and_then(FieldValue::as_text)
                .unwrap_or("—")
                .to_owned();
            painter.text(
                pos2(inner.left(), inner.center().y),
                Align2::LEFT_CENTER,
                text,
                fonts::regular(11.5),
                if value.is_some() {
                    tokens.text_muted
                } else {
                    tokens.text_faint
                },
            );
            if clicked {
                result.edit = Some(CellEditRequest {
                    key: task.key(),
                    column: maham_engine::column_id_for_field(&field.id),
                    rect: cell,
                });
            }
        }
    }
}

fn column_label(slot: &ColumnSlot) -> String {
    column_title(&slot.id, slot.field.as_ref())
}

pub fn column_title(id: &str, field: Option<&FieldDef>) -> String {
    match id {
        COL_TITLE => "Name".to_owned(),
        COL_COMMENTS => "Comments".to_owned(),
        COL_STATUS => "Status".to_owned(),
        COL_PRIORITY => "Priority".to_owned(),
        COL_DUE_DATE => "Due date".to_owned(),
        COL_TAGS => "Tags".to_owned(),
        COL_LIST => "List".to_owned(),
        COL_CREATED_AT => "Created".to_owned(),
        _ => field
            .map(|field| field.name.clone())
            .unwrap_or_else(|| "Field".to_owned()),
    }
}

fn format_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        value.to_string()
    }
}

/// ClickUp's category palette, keyed by option name. Unknown options get a
/// stable accent from the same family.
pub fn option_color(name: &str) -> Color32 {
    match name {
        "Development" => Color32::from_rgb(249, 217, 0),
        "Serves" => Color32::from_rgb(255, 250, 144),
        "Administration" => Color32::from_rgb(255, 158, 73),
        "Design" => Color32::from_rgb(123, 156, 255),
        "Marketing" => Color32::from_rgb(230, 81, 0),
        "Finance" | "Finances" => Color32::from_rgb(27, 188, 156),
        "Legal" => Color32::from_rgb(137, 137, 137),
        "R&D" => Color32::from_rgb(61, 143, 128),
        _ => {
            const PALETTE: [Color32; 6] = [
                Color32::from_rgb(249, 217, 0),
                Color32::from_rgb(255, 158, 73),
                Color32::from_rgb(123, 156, 255),
                Color32::from_rgb(27, 188, 156),
                Color32::from_rgb(230, 81, 0),
                Color32::from_rgb(137, 137, 137),
            ];
            let mut hash = 0u32;
            for byte in name.bytes() {
                hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
            }
            PALETTE[(hash as usize) % PALETTE.len()]
        }
    }
}

fn color_on(color: Color32) -> Color32 {
    let luminance = 0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32;
    if luminance > 150.0 {
        Color32::from_rgb(17, 17, 17)
    } else {
        Color32::WHITE
    }
}

#[allow(dead_code)]
fn label_width(painter: &egui::Painter, text: &str) -> f32 {
    painter
        .layout_no_wrap(
            text.to_owned(),
            crate::fonts::semibold(12.5),
            Color32::WHITE,
        )
        .size()
        .x
}
