//! The ClickUp-style configurable task table.
//!
//! Layout is computed once per frame so the header, group rows, and task rows
//! share the exact same column positions. The table is deliberately painted
//! manually: columns are dynamic (custom fields), so a fixed `Grid` would fight
//! the model rather than help.

use chrono::Local;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Rect, Response, Role, Sense, Shape,
    Stroke, StrokeKind, Ui, WidgetInfo,
};
use maham_engine::{
    format_duration, format_rank, location_display, FieldDef, FieldKind, FieldValue, Priority,
    Status, SubtaskRollup, Task, TaskTypeDef, WorkspaceConfig, COL_ASSIGNEE, COL_CLOSED_AT,
    COL_COMMENTS, COL_CREATED_AT, COL_CREATED_BY, COL_CUSTOM_ID, COL_DUE_DATE, COL_LIST,
    COL_PRIORITY, COL_RANK, COL_SPRINT_POINTS, COL_STATUS, COL_TAGS, COL_TASK_TYPE,
    COL_TIME_ESTIMATE, COL_TITLE, COL_TRACKED_TIME, COL_UPDATED_AT, COL_WATCHERS,
};

use crate::fonts;
use crate::formats::{Currency, Formats};
use crate::theme::{Tokens, RADIUS_SM};
use crate::widgets::{self, Icon};

pub const HEADER_HEIGHT: f32 = 36.0;
pub const ROW_HEIGHT: f32 = 36.0;
pub const GROUP_HEIGHT: f32 = 36.0;
// ClickUp's task table metrics: a 40 px system cell (drag handle plus
// selection box), then 24 px from the name cell to the status icon, then 28 px
// to the title. Subtasks add 22 px of indentation per level.
const CHECKBOX_WIDTH: f32 = 40.0;
/// Row-number gutter used by the Table view only.
pub const ROW_NUMBER_WIDTH: f32 = 36.0;
const ROW_NUMBER_PAD: f32 = 10.0;
const ADD_COLUMN_WIDTH: f32 = 36.0;
const HEADER_PAD: f32 = 12.0;
const HEADER_FONT: f32 = 12.0;
const TITLE_INDENT: f32 = 52.0;
const STATUS_INSET: f32 = 24.0;
const SUBTASK_INDENT: f32 = 22.0;
const TITLE_MIN: f32 = 240.0;
const TITLE_MAX: f32 = 2400.0;
/// Minimum room kept for the scrolling columns when the user widens Name past
/// the point where the table starts to overflow.
const MIN_SCROLL_WIDTH: f32 = 160.0;
/// Width of the soft edge painted over the scrolling columns once the table is
/// scrolled horizontally.
const FROZEN_SHADOW_WIDTH: f32 = 10.0;

/// How far the table content has scrolled left of the viewport. The value is
/// never negative because a scroll area cannot scroll past its left edge.
pub fn horizontal_offset(viewport_left: f32, content_left: f32) -> f32 {
    (viewport_left - content_left).max(0.0)
}

/// Viewport split into the fixed leading strip and the horizontally scrolling
/// strip. `frozen_width` is clamped so the scrolling strip starts inside the
/// viewport even when the frozen column is wider than the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrozenRegions {
    pub frozen: Rect,
    pub scrolling: Rect,
}

pub fn frozen_regions(viewport: Rect, frozen_width: f32) -> FrozenRegions {
    let frozen_width = frozen_width.clamp(0.0, viewport.width());
    let split_x = viewport.left() + frozen_width;
    FrozenRegions {
        frozen: Rect::from_min_max(viewport.min, pos2(split_x, viewport.bottom())),
        scrolling: Rect::from_min_max(pos2(split_x, viewport.top()), viewport.max),
    }
}

/// Positions of a table's frozen and scrolling columns for one frame.
#[derive(Debug, Clone, Copy)]
struct TableRegions {
    viewport: Rect,
    frozen: Rect,
    scrolling: Rect,
    frozen_width: f32,
    content_left: f32,
    offset: f32,
}

impl TableRegions {
    fn new(viewport: Rect, content_left: f32, frozen_width: f32) -> Self {
        let regions = frozen_regions(viewport, frozen_width);
        Self {
            viewport,
            frozen: regions.frozen,
            scrolling: regions.scrolling,
            frozen_width,
            content_left,
            offset: horizontal_offset(viewport.left(), content_left),
        }
    }

    fn is_frozen(&self, slot: &ColumnSlot) -> bool {
        slot.x + slot.width <= self.frozen_width + 0.5
    }

    fn cell_rect(&self, slot: &ColumnSlot, top: f32, height: f32) -> Rect {
        let left = if self.is_frozen(slot) {
            self.viewport.left() + slot.x
        } else {
            self.content_left + slot.x
        };
        Rect::from_min_size(pos2(left, top), vec2(slot.width, height))
    }

    fn is_scrolled(&self) -> bool {
        self.offset > 0.5
    }
}

/// Draws the faint divider and fade that mark the frozen column's right edge.
fn paint_frozen_shadow(
    painter: &egui::Painter,
    tokens: &Tokens,
    regions: &TableRegions,
    y: egui::Rangef,
) {
    if !regions.is_scrolled() {
        return;
    }
    let boundary = regions.frozen.right();
    painter.vline(boundary, y, Stroke::new(1.0, tokens.border_strong));

    let width = FROZEN_SHADOW_WIDTH.min(regions.scrolling.width());
    let steps = width.ceil().max(0.0) as usize;
    for step in 0..steps {
        let fade = 1.0 - step as f32 / steps as f32;
        let alpha = (tokens.shadow.a() as f32 * fade * 0.35) as u8;
        if alpha == 0 {
            continue;
        }
        painter.vline(
            boundary + step as f32 + 0.5,
            y,
            Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(
                    tokens.shadow.r(),
                    tokens.shadow.g(),
                    tokens.shadow.b(),
                    alpha,
                ),
            ),
        );
    }
}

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
    /// The Table view reserves a gutter before the checkbox/Name column for
    /// 1-based row numbers. List and Board pass `false` and stay identical.
    pub row_numbers: bool,
    /// Resolved task type catalogue, so row painting can show names and
    /// colours without threading the whole workspace config through `row`.
    task_types: Vec<TaskTypeDef>,
    /// Custom field definitions visible in this table, used by cell copy menus.
    fields: Vec<FieldDef>,
}

impl TableLayout {
    pub fn new(available_width: f32, config: &WorkspaceConfig, row_numbers: bool) -> Self {
        let visible: Vec<&maham_engine::ColumnConfig> = config.visible_columns().collect();
        let fixed: f32 = visible
            .iter()
            .filter(|column| column.id != COL_TITLE)
            .map(|column| column.width)
            .sum();
        let gutter = if row_numbers { ROW_NUMBER_WIDTH } else { 0.0 };
        let available =
            (available_width - gutter - CHECKBOX_WIDTH - ADD_COLUMN_WIDTH).max(TITLE_MIN);
        let fill_width = (available - fixed).max(TITLE_MIN);
        let requested_title = config
            .title_width
            .map_or(fill_width, |width| width.clamp(TITLE_MIN, TITLE_MAX));
        // A Name column wider than the viewport would leave no room to reach the
        // scrolling columns or its own resize handle. Cap the displayed width
        // when the table already overflows, but never below the fill width so
        // the table still uses the whole viewport.
        let title_width = if requested_title <= fill_width {
            requested_title
        } else {
            let max_frozen =
                (available_width - gutter - CHECKBOX_WIDTH - MIN_SCROLL_WIDTH).max(TITLE_MIN);
            requested_title.min(max_frozen.max(fill_width))
        };

        let mut x = gutter + CHECKBOX_WIDTH;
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
            row_numbers,
            task_types: config.task_types.clone(),
            fields: config.fields.clone(),
        }
    }

    pub fn title_slot(&self) -> Option<&ColumnSlot> {
        self.slots.iter().find(|slot| slot.id == COL_TITLE)
    }

    pub fn task_type(&self, id: &str) -> Option<&TaskTypeDef> {
        self.task_types
            .iter()
            .find(|task_type| task_type.id.eq_ignore_ascii_case(id))
    }

    pub fn field(&self, id: &str) -> Option<&FieldDef> {
        self.fields.iter().find(|field| field.id == id)
    }

    /// Width reserved to the left of the checkbox/Name column.
    pub fn gutter_width(&self) -> f32 {
        if self.row_numbers {
            ROW_NUMBER_WIDTH
        } else {
            0.0
        }
    }

    /// Width of the leading strip that stays fixed while the rest of the table
    /// scrolls horizontally: the row-number gutter, the selection cell, and
    /// the Name column up to its resize handle.
    pub fn frozen_width(&self) -> f32 {
        self.title_slot()
            .map_or(self.gutter_width() + CHECKBOX_WIDTH, |slot| {
                slot.x + slot.width
            })
    }
}

#[derive(Debug, Default)]
pub struct HeaderResponse {
    pub sort: Option<(String, bool)>,
    pub group: Option<String>,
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
    let regions = TableRegions::new(ui.clip_rect(), rect.left(), layout.frozen_width());
    let mut response = HeaderResponse::default();

    painter.hline(
        rect.x_range(),
        rect.top() + 4.0,
        Stroke::new(1.0, tokens.border),
    );

    if layout.row_numbers {
        let gutter_right = regions.viewport.left() + ROW_NUMBER_WIDTH;
        painter.text(
            pos2(gutter_right - ROW_NUMBER_PAD, rect.center().y),
            Align2::RIGHT_CENTER,
            "#",
            fonts::medium(HEADER_FONT),
            tokens.text_faint,
        );
        painter.vline(
            gutter_right,
            rect.y_range().shrink(4.0),
            Stroke::new(1.0, tokens.border),
        );
    }

    for frozen in [false, true] {
        ui.set_clip_rect(if frozen {
            regions.frozen
        } else {
            regions.scrolling
        });
        let region_painter = ui.painter().clone();
        for slot in layout
            .slots
            .iter()
            .filter(|slot| regions.is_frozen(slot) == frozen)
        {
            let cell = regions.cell_rect(slot, rect.top(), HEADER_HEIGHT);
            let id = ui.scope_id().with(("table-header", &slot.id));
            let cell_response = ui.interact(cell, id, Sense::click());
            let sorted = config
                .sort
                .as_ref()
                .is_some_and(|sort| sort.column == slot.id);
            cell_response.widget_info(|| {
                WidgetInfo::selected(Role::Button, true, sorted, column_label(slot))
            });
            let hovered = cell_response.hovered();

            if hovered {
                region_painter.rect_filled(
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
            region_painter.text(
                pos2(cell.left() + HEADER_PAD, cell.center().y),
                Align2::LEFT_CENTER,
                &label,
                fonts::medium(HEADER_FONT),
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
                    &region_painter,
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
            egui::Popup::menu(&cell_response).show(|ui| {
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
                if slot.id != COL_TITLE {
                    if let Some(group) = group_for_column(slot) {
                        if widgets::menu_item(ui, tokens, Icon::Layers, "Group", tokens.text_muted)
                            .clicked()
                        {
                            action = Some(HeaderAction::Group(group));
                            ui.close();
                        }
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::ArrowLeft,
                        "Move to start",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        action = Some(HeaderAction::Move(isize::MIN / 2));
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::ArrowRight,
                        "Move to end",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        action = Some(HeaderAction::Move(isize::MAX / 2));
                        ui.close();
                    }
                    if widgets::menu_item(ui, tokens, Icon::Close, "Hide column", tokens.text_muted)
                        .clicked()
                    {
                        action = Some(HeaderAction::Hide);
                        ui.close();
                    }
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
                Some(HeaderAction::Group(group)) => {
                    response.group = Some(group);
                }
                Some(HeaderAction::Hide) => response.hide_column = Some(slot.id.clone()),
                Some(HeaderAction::Move(offset)) => {
                    response.move_column = Some((slot.id.clone(), offset));
                }
                Some(HeaderAction::EditField(id)) => response.edit_field = Some(id),
                Some(HeaderAction::DeleteField(id)) => response.delete_field = Some(id),
                None => {}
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
                region_painter.vline(
                    cell.right(),
                    cell.y_range().shrink(3.0),
                    Stroke::new(1.0, tokens.accent),
                );
            }
            if handle_response.dragged() {
                let x = handle_response
                    .interact_pointer_pos()
                    .map_or(cell.right(), |pos| pos.x);
                region_painter.vline(x, cell.y_range(), Stroke::new(2.0, tokens.accent));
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
    }
    ui.set_clip_rect(regions.viewport);

    // ClickUp keeps the header clean; columns are managed from the `...` menu.
    ui.set_clip_rect(regions.scrolling);
    let add_painter = ui.painter().clone();
    let add_rect = Rect::from_center_size(
        pos2(
            rect.left() + layout.add_column_x + ADD_COLUMN_WIDTH * 0.5,
            rect.center().y,
        ),
        vec2(20.0, 20.0),
    );
    let add = ui.interact(
        add_rect,
        ui.scope_id().with("table-add-column"),
        Sense::click(),
    );
    add.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add column"));
    add_painter.circle_stroke(
        add_rect.center(),
        8.0,
        Stroke::new(1.0, tokens.border_strong),
    );
    if add.hovered() {
        add_painter.circle_filled(add_rect.center(), 8.0, tokens.panel_hover);
    }
    widgets::paint_icon(
        &add_painter,
        add_rect.shrink(6.0),
        Icon::Plus,
        if add.hovered() {
            tokens.text
        } else {
            tokens.text_faint
        },
        Color32::TRANSPARENT,
    );
    ui.set_clip_rect(regions.viewport);

    let shadow_painter = ui.painter().with_clip_rect(regions.scrolling);
    paint_frozen_shadow(
        &shadow_painter,
        tokens,
        &regions,
        rect.y_range().shrink(1.0),
    );
    if add.clicked() {
        response.open_columns = true;
    }
    response
}

enum HeaderAction {
    Sort(bool),
    Group(String),
    Hide,
    Move(isize),
    EditField(String),
    DeleteField(String),
}

fn group_for_column(slot: &ColumnSlot) -> Option<String> {
    match slot.id.as_str() {
        COL_STATUS => Some("status".to_owned()),
        COL_ASSIGNEE => Some("assignee".to_owned()),
        COL_PRIORITY => Some("priority".to_owned()),
        COL_DUE_DATE => Some("due".to_owned()),
        COL_TAGS => Some("tags".to_owned()),
        _ => slot
            .field
            .as_ref()
            .map(|field| format!("field:{}", field.id)),
    }
}

#[derive(Debug)]
pub struct GroupResponse {
    pub toggle: bool,
    pub add: bool,
    pub select_all: bool,
    pub more: Option<Response>,
    /// Full header rectangle, used as a drag-and-drop target.
    pub rect: Rect,
}

impl Default for GroupResponse {
    fn default() -> Self {
        Self {
            toggle: false,
            add: false,
            select_all: false,
            more: None,
            rect: Rect::NOTHING,
        }
    }
}

/// Visual description of one List group header.
pub struct GroupHeader<'a> {
    /// Stable identity for widget ids. Labels can repeat when a deleted task
    /// type falls back to the same name as a catalogue type.
    pub key: &'a str,
    pub label: &'a str,
    pub count: usize,
    pub color: Color32,
    pub filled: bool,
    pub icon: Option<Icon>,
    pub avatar: Option<&'a str>,
    pub status: Option<Status>,
    pub collapsed: bool,
    pub all_selected: bool,
}

#[allow(clippy::needless_late_init)]
pub fn group_header(
    ui: &mut Ui,
    tokens: &Tokens,
    people: &[(String, Color32)],
    width: f32,
    spec: GroupHeader<'_>,
) -> GroupResponse {
    let (rect, response) = ui.allocate_exact_size(vec2(width, GROUP_HEIGHT), Sense::click());
    response.widget_info(|| {
        WidgetInfo::labeled(
            Role::Button,
            true,
            format!("{} ({})", spec.label, spec.count),
        )
    });
    let painter = ui.painter().clone();
    let mut result = GroupResponse {
        rect,
        ..GroupResponse::default()
    };
    let row_hovered = response.hovered();
    if row_hovered {
        painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            if tokens.dark {
                Color32::from_rgb(20, 20, 20)
            } else {
                tokens.panel_hover
            },
        );
    }
    // Keep the group label pinned to the viewport when the table is scrolled
    // horizontally; the row background still spans the full table width.
    let left = rect.left().max(ui.clip_rect().left());

    let content_y = rect.center().y;
    let check_rect = Rect::from_center_size(pos2(left + 30.0, content_y), vec2(14.0, 14.0));
    let check = ui.interact(
        check_rect,
        ui.scope_id().with(("group-select", spec.key)),
        Sense::click(),
    );
    check.widget_info(|| {
        WidgetInfo::selected(
            Role::CheckBox,
            true,
            spec.all_selected,
            format!("Select all tasks in {}", spec.label),
        )
    });
    if spec.all_selected {
        painter.rect_filled(check_rect, CornerRadius::same(3), tokens.accent);
        widgets::paint_icon(
            &painter,
            check_rect.shrink(2.0),
            Icon::Check,
            Color32::WHITE,
            tokens.accent,
        );
    } else {
        painter.rect(
            check_rect,
            CornerRadius::same(3),
            Color32::TRANSPARENT,
            Stroke::new(1.0, tokens.border_strong),
            StrokeKind::Inside,
        );
    }
    result.select_all = check.clicked();

    let caret_rect = Rect::from_center_size(pos2(left + 50.0, content_y), vec2(20.0, 20.0));
    let caret = ui.interact(
        caret_rect,
        ui.scope_id().with(("group-caret", spec.key)),
        Sense::click(),
    );
    caret.widget_info(|| {
        WidgetInfo::labeled(
            Role::Button,
            true,
            if spec.collapsed {
                format!("Expand {}", spec.label)
            } else {
                format!("Collapse {}", spec.label)
            },
        )
    });
    if caret.hovered() {
        painter.rect_filled(caret_rect, CornerRadius::same(4), tokens.panel_hover);
    }
    widgets::paint_icon(
        &painter,
        caret_rect.shrink(4.0),
        if spec.collapsed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        },
        if caret.hovered() {
            tokens.text
        } else {
            tokens.text_faint
        },
        Color32::TRANSPARENT,
    );

    let content_left = left + 60.0;
    let label_right;
    if spec.filled {
        let chip_text = if spec.color.a() == 0 {
            tokens.text
        } else {
            color_on(spec.color)
        };
        let galley = painter.layout_no_wrap(spec.label.to_owned(), fonts::medium(13.0), chip_text);
        let chip = Rect::from_min_size(
            pos2(content_left, content_y - 10.0),
            vec2(galley.size().x + 30.0, 20.0),
        );
        let fill = if spec.color.a() == 0 {
            tokens.panel_alt
        } else {
            spec.color
        };
        painter.rect_filled(chip, CornerRadius::same(6), fill);
        let icon_center = pos2(chip.left() + 12.0, chip.center().y);
        if spec.status.is_some() {
            painter.circle_stroke(icon_center, 5.0, Stroke::new(1.5, chip_text));
            if spec.status == Some(Status::Done) {
                widgets::paint_icon(
                    &painter,
                    Rect::from_center_size(icon_center, vec2(7.0, 7.0)),
                    Icon::Check,
                    chip_text,
                    Color32::TRANSPARENT,
                );
            } else if spec.status == Some(Status::InProgress) {
                painter.circle_filled(icon_center, 2.5, chip_text);
            }
        } else if let Some(icon) = spec.icon {
            widgets::paint_icon(
                &painter,
                Rect::from_center_size(icon_center, vec2(12.0, 12.0)),
                icon,
                chip_text,
                Color32::TRANSPARENT,
            );
        }
        painter.galley(
            pos2(chip.left() + 22.0, chip.center().y - galley.size().y / 2.0),
            galley,
            chip_text,
        );
        label_right = chip.right();
    } else {
        let mut text_left = content_left;
        if let Some(name) = spec.avatar {
            let avatar =
                Rect::from_center_size(pos2(content_left + 8.0, content_y), vec2(18.0, 18.0));
            painter.circle_filled(avatar.center(), 9.0, person_color(name, people));
            painter.text(
                avatar.center(),
                Align2::CENTER_CENTER,
                person_initials(name),
                fonts::medium(8.0),
                Color32::WHITE,
            );
            text_left = content_left + 24.0;
        } else if let Some(icon) = spec.icon {
            widgets::paint_icon(
                &painter,
                Rect::from_center_size(pos2(content_left + 7.0, content_y), vec2(14.0, 14.0)),
                icon,
                if spec.color.a() == 0 {
                    tokens.text_muted
                } else {
                    spec.color
                },
                Color32::TRANSPARENT,
            );
            text_left = content_left + 22.0;
        }
        let galley =
            painter.layout_no_wrap(spec.label.to_owned(), fonts::medium(13.0), tokens.text);
        painter.galley(
            pos2(text_left, content_y - galley.size().y / 2.0),
            galley.clone(),
            tokens.text,
        );
        label_right = text_left + galley.size().x;
    }

    let count = spec.count.to_string();
    let count_pos = label_right + 16.0;
    painter.text(
        pos2(count_pos, content_y),
        Align2::LEFT_CENTER,
        &count,
        fonts::regular(12.0),
        tokens.text_faint,
    );
    let count_width = painter
        .layout_no_wrap(count, fonts::regular(12.0), tokens.text_faint)
        .size()
        .x;

    let more_rect = Rect::from_center_size(
        pos2(count_pos + count_width + 12.0, content_y),
        vec2(24.0, 24.0),
    );
    let more = ui.interact(
        more_rect,
        ui.scope_id().with(("group-more", spec.key)),
        Sense::click(),
    );
    more.widget_info(|| {
        WidgetInfo::labeled(
            Role::Button,
            true,
            format!("Group options · {}", spec.label),
        )
    });
    let add_rect =
        Rect::from_center_size(pos2(more_rect.right() + 16.0, content_y), vec2(24.0, 24.0));
    let add = ui.interact(
        add_rect,
        ui.scope_id().with(("group-add", spec.key)),
        Sense::click(),
    );
    add.widget_info(|| {
        WidgetInfo::labeled(Role::Button, true, format!("Add task to {}", spec.label))
    });

    if row_hovered || more.hovered() || add.hovered() {
        if more.hovered() {
            painter.rect_filled(more_rect, CornerRadius::same(4), tokens.panel_hover);
        }
        if add.hovered() {
            painter.rect_filled(add_rect, CornerRadius::same(4), tokens.panel_hover);
        }
        widgets::paint_icon(
            &painter,
            more_rect.shrink(5.0),
            Icon::Ellipsis,
            if more.hovered() {
                tokens.text
            } else {
                tokens.text_muted
            },
            Color32::TRANSPARENT,
        );
        widgets::paint_icon(
            &painter,
            add_rect.shrink(5.0),
            Icon::Plus,
            if add.hovered() {
                tokens.text
            } else {
                tokens.text_muted
            },
            Color32::TRANSPARENT,
        );
    }

    let more_clicked = more.clicked();
    let add_clicked = add.clicked();
    if add_clicked {
        result.add = true;
    }
    if (response.clicked() || caret.clicked()) && !add_clicked && !more_clicked {
        result.toggle = true;
    }
    result.more = Some(more);
    result
}

#[derive(Debug, Clone)]
pub struct CellEditRequest {
    pub key: String,
    pub column: String,
    pub rect: Rect,
}

/// Copy or paste chosen from a table cell's context menu. Clipboard state lives
/// in the app so pasting stays local and deterministic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellAction {
    Copy {
        key: String,
        column: String,
        text: String,
    },
    Paste {
        key: String,
        column: String,
    },
    /// Copies the current multi-cell range as tab-separated values.
    CopyRange,
    /// Pastes the range clipboard starting at the range anchor.
    PasteRange,
    /// Fills the top row of the range down over the selected rows.
    FillDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowContextAction {
    Open,
    ToggleFavorite,
    ToggleTray,
    CopyId,
    CopyLink,
    CopyTask,
    PasteAsTask,
    PasteAsSubtask,
    Duplicate,
    ToggleArchive,
    ToggleStatus,
    AdvanceStatus,
    TrackGoal,
}

#[derive(Debug, Default)]
pub struct RowResponse {
    pub select: bool,
    pub select_toggle: bool,
    pub open_comments: bool,
    pub toggle: bool,
    pub toggle_field: Option<(String, bool)>,
    pub edit: Option<CellEditRequest>,
    pub response: Option<Response>,
    pub more: Option<Response>,
    pub quick_subtask: Option<Response>,
    /// Right-click action chosen from the row context menu.
    pub context_action: Option<RowContextAction>,
    /// Copy or paste chosen from a cell menu.
    pub cell_action: Option<CellAction>,
    /// Cell where a range drag started: rendered row index and column id.
    pub cell_drag_start: Option<(usize, String)>,
    /// Cell currently under the pointer during a range drag.
    pub cell_dragging: Option<(usize, String)>,
    /// Clicked status circle; the app opens the status picker.
    pub status_menu: Option<Response>,
    /// Clicked Task type cell; the app opens the picker on its Task Type tab.
    pub task_type_menu: Option<Response>,
    /// Toggles the expanded subtask list for this row.
    pub toggle_children: bool,
    /// Committed inline rename text.
    pub rename: Option<String>,
    /// Task key dropped on this row, and whether to insert before it.
    pub dropped_key: Option<String>,
    pub drop_before: bool,
}

/// Tree position supplied by the list view for nested subtasks.#[derive(Debug, Clone, Copy, Default)]
pub struct RowTree {
    pub depth: usize,
    pub children: usize,
    pub collapsed: bool,
    /// Direct subtask completion for the progress rollup after the title.
    pub rollup: SubtaskRollup,
}

#[derive(Clone)]
struct InlineRename {
    text: String,
    focus: bool,
}

impl InlineRename {
    fn id(key: &str) -> egui::Id {
        egui::Id::unique(("maham-inline-rename", key))
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cell_copy_text(
    task: &Task,
    column: &str,
    layout: &TableLayout,
    all_tasks: &[Task],
) -> String {
    match column {
        COL_TITLE => task.title.clone(),
        COL_STATUS => task.status_name.clone(),
        COL_ASSIGNEE => task.assignees.join(", "),
        COL_WATCHERS => task.watchers.join(", "),
        COL_TASK_TYPE => layout
            .task_type(&task.task_type)
            .map(|task_type| task_type.name.clone())
            .unwrap_or_default(),
        COL_PRIORITY => task.priority.label().to_owned(),
        COL_RANK => task.rank.map(format_rank).unwrap_or_default(),
        COL_DUE_DATE => task
            .due_date
            .map(|date| date.format("%Y-%m-%d").to_string())
            .unwrap_or_default(),
        COL_TAGS => task.tags.join(", "),
        COL_LIST => task.list.clone().unwrap_or_default(),
        COL_TIME_ESTIMATE => task
            .effective_time_estimate()
            .map(format_duration)
            .unwrap_or_default(),
        COL_SPRINT_POINTS => task
            .effective_sprint_points()
            .map(|points| points.to_string())
            .unwrap_or_default(),
        COL_TRACKED_TIME => format_duration(task.tracked_seconds()),
        COL_CREATED_AT => task
            .created_at
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        COL_CREATED_BY => task.created_by.clone(),
        COL_CUSTOM_ID => task.custom_id.clone(),
        COL_UPDATED_AT => task
            .updated_at()
            .with_timezone(&Local)
            .format("%Y-%m-%d")
            .to_string(),
        COL_CLOSED_AT => task
            .closed_at
            .map(|closed| closed.with_timezone(&Local).format("%Y-%m-%d").to_string())
            .unwrap_or_default(),
        other => maham_engine::field_id_from_column(other)
            .and_then(|id| layout.field(id))
            .map(|field| crate::columns::field_value_text(task, field, &layout.fields, all_tasks))
            .unwrap_or_default(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn row(
    ui: &mut Ui,
    tokens: &Tokens,
    layout: &TableLayout,
    task: &Task,
    people: &[(String, Color32)],
    today: chrono::NaiveDate,
    formats: Formats,
    selected: bool,
    bulk_selected: bool,
    tree: RowTree,
    progress: maham_engine::SubtaskRollup,
    number: usize,
    row_height: f32,
    fields: &[FieldDef],
    all_tasks: &[Task],
    in_tray: bool,
    cell_range: Option<(usize, usize, usize, usize)>,
) -> RowResponse {
    let width = layout.total_width.max(ui.available_width());
    let (rect, row_response) = ui.allocate_exact_size(vec2(width, row_height), Sense::click());
    let mut result = RowResponse {
        response: Some(row_response.clone()),
        ..Default::default()
    };
    // Rows outside the scroll viewport keep their layout height but skip all
    // painting and hit-testing work. Large workspaces stay smooth because only
    // the visible slice is drawn each frame.
    if !ui.is_rect_visible(rect) {
        return result;
    }
    let painter = ui.painter().clone();
    let regions = TableRegions::new(ui.clip_rect(), rect.left(), layout.frozen_width());
    let hovered = ui.rect_contains_pointer(rect);
    let gutter = layout.gutter_width();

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
            Rect::from_center_size(
                pos2(regions.viewport.left() + 2.0, rect.center().y),
                vec2(2.0, 18.0),
            ),
            CornerRadius::same(1),
            tokens.accent,
        );
    }

    ui.set_clip_rect(regions.frozen);
    let frozen_painter = ui.painter().clone();
    if layout.row_numbers {
        let gutter_right = regions.viewport.left() + ROW_NUMBER_WIDTH;
        frozen_painter.text(
            pos2(gutter_right - ROW_NUMBER_PAD, rect.center().y),
            Align2::RIGHT_CENTER,
            number.to_string(),
            fonts::regular(11.5),
            if selected {
                tokens.text_muted
            } else {
                tokens.text_faint
            },
        );
        frozen_painter.vline(
            gutter_right,
            rect.y_range().shrink(5.0),
            Stroke::new(1.0, tokens.border),
        );
    }

    // Row selection checkbox. Completion lives on the status dot inside the
    // Name cell, matching ClickUp's split between bulk selection and status.
    // ClickUp puts the 14 px selection box 23 px into the 40 px system cell.
    let check_rect = Rect::from_center_size(
        pos2(regions.viewport.left() + gutter + 30.0, rect.center().y),
        vec2(14.0, 14.0),
    );
    let check_response = ui.interact(
        check_rect,
        ui.scope_id().with(("task-select", task.key())),
        Sense::click(),
    );
    check_response.widget_info(|| {
        WidgetInfo::selected(
            Role::CheckBox,
            true,
            bulk_selected,
            format!("Select {}", task.title),
        )
    });
    if bulk_selected || hovered || check_response.hovered() {
        frozen_painter.rect(
            check_rect,
            CornerRadius::same(4),
            if bulk_selected {
                tokens.accent
            } else {
                Color32::TRANSPARENT
            },
            Stroke::new(
                1.0,
                if bulk_selected {
                    tokens.accent
                } else {
                    tokens.text_faint.gamma_multiply(1.1)
                },
            ),
            StrokeKind::Inside,
        );
    }
    if bulk_selected {
        widgets::paint_icon(
            &frozen_painter,
            check_rect.shrink(2.5),
            Icon::Check,
            tokens.on_accent,
            Color32::TRANSPARENT,
        );
    }
    ui.set_clip_rect(regions.viewport);
    if check_response.clicked() {
        result.select_toggle = true;
    }

    for frozen in [false, true] {
        ui.set_clip_rect(if frozen {
            regions.frozen
        } else {
            regions.scrolling
        });
        let region_painter = ui.painter().clone();
        for (slot_index, slot) in layout
            .slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| regions.is_frozen(slot) == frozen)
        {
            let cell = regions.cell_rect(slot, rect.top(), row_height);
            let cell_response = ui.interact(
                cell,
                ui.scope_id().with(("task-cell", task.key(), &slot.id)),
                Sense::click_and_drag(),
            );
            let row_index = number.saturating_sub(1);
            if slot.id != COL_TITLE {
                if cell_response.drag_started_by(egui::PointerButton::Primary) {
                    result.cell_drag_start = Some((row_index, slot.id.clone()));
                }
                if cell_response.dragged_by(egui::PointerButton::Primary) {
                    result.cell_dragging = Some((row_index, slot.id.clone()));
                }
            }
            if slot.id == COL_TITLE {
                // The title cell is the "task row" for scripts and screen readers:
                // clicking its centre selects the task without hitting an editor.
                cell_response.widget_info(|| {
                    WidgetInfo::selected(Role::Button, true, selected, &task.title)
                });
                cell_response.context_menu(|ui| {
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item(ui, tokens, Icon::Doc, "Copy value", tokens.text_muted)
                        .clicked()
                    {
                        let text = cell_copy_text(task, COL_TITLE, layout, all_tasks);
                        result.cell_action = Some(CellAction::Copy {
                            key: task.key(),
                            column: COL_TITLE.to_owned(),
                            text: text.clone(),
                        });
                        ui.ctx().copy_text(text);
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::ArrowRight,
                        "Paste value",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        result.cell_action = Some(CellAction::Paste {
                            key: task.key(),
                            column: COL_TITLE.to_owned(),
                        });
                        ui.close();
                    }
                    ui.separator();
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::ExternalLink,
                        "Open task",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        result.context_action = Some(RowContextAction::Open);
                        ui.close();
                    }
                    let favorite_label = if task.favorite {
                        "Remove from Favorites"
                    } else {
                        "Add to Favorites"
                    };
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Star,
                        favorite_label,
                        if task.favorite {
                            tokens.warning
                        } else {
                            tokens.text_muted
                        },
                    )
                    .clicked()
                    {
                        result.context_action = Some(RowContextAction::ToggleFavorite);
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Layers,
                        if in_tray {
                            "Remove from Tray"
                        } else {
                            "Add to Tray"
                        },
                        if in_tray {
                            tokens.accent
                        } else {
                            tokens.text_muted
                        },
                    )
                    .clicked()
                    {
                        result.context_action = Some(RowContextAction::ToggleTray);
                        ui.close();
                    }
                    if widgets::menu_item(ui, tokens, Icon::Doc, "Copy task ID", tokens.text_muted)
                        .clicked()
                    {
                        result.context_action = Some(RowContextAction::CopyId);
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Layers,
                        "Copy task link",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        result.context_action = Some(RowContextAction::CopyLink);
                        ui.close();
                    }
                    if widgets::menu_item(ui, tokens, Icon::Layers, "Copy task", tokens.text_muted)
                        .clicked()
                    {
                        result.context_action = Some(RowContextAction::CopyTask);
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Plus,
                        "Paste as task",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        result.context_action = Some(RowContextAction::PasteAsTask);
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::CheckCircle,
                        "Paste as subtask",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        result.context_action = Some(RowContextAction::PasteAsSubtask);
                        ui.close();
                    }
                    if widgets::menu_item(ui, tokens, Icon::Layers, "Duplicate", tokens.text_muted)
                        .clicked()
                    {
                        result.context_action = Some(RowContextAction::Duplicate);
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Archive,
                        if task.archived { "Restore" } else { "Archive" },
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        result.context_action = Some(RowContextAction::ToggleArchive);
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::CheckCircle,
                        if task.is_done() {
                            "Reopen task"
                        } else {
                            "Complete task"
                        },
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        result.context_action = Some(RowContextAction::ToggleStatus);
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Repeat,
                        "Advance status",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        result.context_action = Some(RowContextAction::AdvanceStatus);
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Trophy,
                        "Track as goal",
                        tokens.text_muted,
                    )
                    .clicked()
                    {
                        result.context_action = Some(RowContextAction::TrackGoal);
                        ui.close();
                    }
                });
                if cell_response.double_clicked() {
                    ui.data_mut(|data| {
                        data.insert_temp(
                            InlineRename::id(&task.key()),
                            InlineRename {
                                text: task.title.clone(),
                                focus: true,
                            },
                        );
                    });
                }
                if cell_response.drag_started_by(egui::PointerButton::Primary) {
                    // Dropping the task on a sidebar list moves it there, matching
                    // ClickUp's drag-from-the-row interaction.
                    egui::DragAndDrop::set_payload(
                        ui.ctx(),
                        widgets::BoardDrag { key: task.key() },
                    );
                }
            } else {
                let column = column_label(slot);
                cell_response.widget_info(|| {
                    WidgetInfo::labeled(Role::Button, true, format!("{column} · {}", task.title))
                });
            }
            if slot.id != COL_TITLE {
                cell_response.context_menu(|ui| {
                    widgets::menu_ui(ui, tokens);
                    if widgets::menu_item(ui, tokens, Icon::Doc, "Copy value", tokens.text)
                        .clicked()
                    {
                        result.cell_action = Some(CellAction::Copy {
                            key: task.key(),
                            column: slot.id.clone(),
                            text: cell_copy_text(task, &slot.id, layout, all_tasks),
                        });
                        ui.ctx()
                            .copy_text(cell_copy_text(task, &slot.id, layout, all_tasks));
                        ui.close();
                    }
                    if widgets::menu_item(ui, tokens, Icon::ArrowRight, "Paste value", tokens.text)
                        .clicked()
                    {
                        result.cell_action = Some(CellAction::Paste {
                            key: task.key(),
                            column: slot.id.clone(),
                        });
                        ui.close();
                    }
                    ui.separator();
                    if widgets::menu_item(ui, tokens, Icon::Doc, "Copy range", tokens.text)
                        .clicked()
                    {
                        result.cell_action = Some(CellAction::CopyRange);
                        ui.close();
                    }
                    if widgets::menu_item(ui, tokens, Icon::ArrowRight, "Paste range", tokens.text)
                        .clicked()
                    {
                        result.cell_action = Some(CellAction::PasteRange);
                        ui.close();
                    }
                    if widgets::menu_item(ui, tokens, Icon::ChevronDown, "Fill down", tokens.text)
                        .clicked()
                    {
                        result.cell_action = Some(CellAction::FillDown);
                        ui.close();
                    }
                });
            }
            let inner = if slot.id == COL_TITLE {
                cell
            } else {
                cell.shrink2(vec2(HEADER_PAD, 0.0))
            };
            let mut clip = region_painter.clone();
            clip.set_clip_rect(inner.intersect(ui.clip_rect()));

            if cell_response.hovered() && slot.id != COL_TITLE {
                clip.rect_filled(
                    cell.shrink2(vec2(2.0, 5.0)),
                    CornerRadius::same(RADIUS_SM),
                    tokens.panel_hover,
                );
            }
            if let Some((row_lo, row_hi, col_lo, col_hi)) = cell_range {
                if (row_lo..=row_hi).contains(&row_index) && (col_lo..=col_hi).contains(&slot_index)
                {
                    clip.rect_filled(
                        cell.shrink2(vec2(1.0, 1.0)),
                        CornerRadius::same(RADIUS_SM),
                        tokens.accent_soft,
                    );
                    clip.rect_stroke(
                        cell.shrink2(vec2(1.0, 1.0)),
                        CornerRadius::same(RADIUS_SM),
                        Stroke::new(1.0, tokens.accent),
                        StrokeKind::Inside,
                    );
                }
            }

            match slot.id.as_str() {
                COL_TITLE => {
                    let indent = SUBTASK_INDENT * tree.depth as f32;
                    let caret_rect = Rect::from_center_size(
                        pos2(cell.left() + indent + 10.0, cell.center().y),
                        vec2(20.0, 20.0),
                    );
                    if tree.children > 0 {
                        let caret = ui.interact(
                            caret_rect,
                            ui.scope_id().with(("row-subtasks", task.key())),
                            Sense::click(),
                        );
                        let label = if tree.collapsed {
                            "Expand subtasks"
                        } else {
                            "Collapse subtasks"
                        };
                        caret.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                        if caret.hovered() {
                            clip.rect_filled(caret_rect, CornerRadius::same(4), tokens.panel_hover);
                        }
                        widgets::paint_icon(
                            &clip,
                            caret_rect.shrink(4.0),
                            if tree.collapsed {
                                Icon::ChevronRight
                            } else {
                                Icon::ChevronDown
                            },
                            if caret.hovered() {
                                tokens.text
                            } else {
                                tokens.text_muted
                            },
                            Color32::TRANSPARENT,
                        );
                        if caret.clicked() {
                            result.toggle_children = true;
                        }
                    }

                    let status_center =
                        pos2(cell.left() + indent + STATUS_INSET + 8.0, cell.center().y);
                    let status_rect = Rect::from_center_size(status_center, vec2(16.0, 16.0));
                    let mut status_response = ui.interact(
                        status_rect,
                        ui.scope_id().with(("row-status", task.key())),
                        Sense::click(),
                    );
                    status_response.widget_info(|| {
                        WidgetInfo::labeled(
                            Role::Button,
                            true,
                            format!("Change status for {}", task.title),
                        )
                    });
                    if status_response.hovered() {
                        clip.circle_filled(status_center, 9.0, tokens.panel_hover);
                    }
                    paint_status_colored(
                        &clip,
                        status_center,
                        task.status_kind,
                        tokens.task_status_color(task),
                    );
                    if progress.total > 0 {
                        paint_progress_ring(
                            &clip,
                            status_center,
                            9.5,
                            progress.percent(),
                            tokens.accent,
                            tokens.border,
                        );
                        status_response = status_response.on_hover_text(format!(
                            "{}/{} subtasks complete",
                            progress.completed, progress.total
                        ));
                    }
                    if status_response.clicked() {
                        result.status_menu = Some(status_response.clone());
                    }

                    let title_left = cell.left() + indent + TITLE_INDENT;
                    let rename_id = InlineRename::id(&task.key());
                    let mut rename = ui.data(|data| data.get_temp::<InlineRename>(rename_id));
                    if let Some(state) = rename.as_mut() {
                        // ClickUp's editable text sits on the same baseline as the
                        // static title. egui's TextEdit draws three pixels higher
                        // inside the same 24 px box, so nudge the box to compensate.
                        let rect = Rect::from_min_max(
                            pos2(title_left, cell.center().y - 9.0),
                            pos2(cell.right() - 12.0, cell.center().y + 15.0),
                        );
                        // Use the same 500-weight family as the static title so the
                        // text neither changes width nor shifts vertically when the
                        // row enters or leaves rename mode.
                        let mut layouter =
                            |ui: &egui::Ui, text: &dyn egui::TextBuffer, _wrap_width: f32| {
                                let job = egui::text::LayoutJob::simple_singleline(
                                    text.as_str().to_owned(),
                                    fonts::medium(14.0),
                                    tokens.text,
                                );
                                ui.fonts_mut(|fonts| fonts.layout_job(job))
                            };
                        // A child UI does not advance the row cursor, so opening or
                        // closing the editor cannot change the row height.
                        let mut editor = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Min))
                                .id_salt(("inline-rename-ui", task.key())),
                        );
                        let response = editor
                            .add(
                                egui::TextEdit::singleline(&mut state.text)
                                    .layouter(&mut layouter)
                                    .text_color(tokens.text)
                                    .frame(egui::Frame::NONE)
                                    .margin(egui::Margin::symmetric(0, 4))
                                    .desired_width(rect.width())
                                    .id_salt(("inline-rename", task.key())),
                            )
                            .accessible_name("Task name");
                        if state.focus {
                            response.request_focus();
                            state.focus = false;
                        }
                        let mut commit = false;
                        let mut cancel = false;
                        if response.lost_focus() {
                            commit = true;
                        }
                        if response.has_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter))
                        {
                            commit = true;
                        }
                        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                            cancel = true;
                        }
                        if commit {
                            result.rename = Some(state.text.clone());
                            ui.data_mut(|data| data.remove::<InlineRename>(rename_id));
                        } else if cancel {
                            ui.data_mut(|data| data.remove::<InlineRename>(rename_id));
                        } else {
                            ui.data_mut(|data| data.insert_temp(rename_id, state.clone()));
                        }
                    } else {
                        let color = if task.is_done() {
                            tokens.text_muted
                        } else {
                            tokens.text
                        };
                        let galley =
                            clip.layout_no_wrap(task.title.clone(), fonts::medium(14.0), color);
                        let text_left = if task.milestone {
                            title_left + 14.0
                        } else {
                            title_left
                        };
                        if task.milestone {
                            crate::widgets::diamond(
                                &clip,
                                pos2(title_left + 4.0, cell.center().y),
                                4.5,
                                tokens.warning,
                            );
                        }
                        let text_pos = pos2(text_left, cell.center().y - galley.size().y / 2.0);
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
                                    pos2(title_left, strike_y),
                                    pos2(title_left + width, strike_y),
                                ],
                                Stroke::new(1.0, tokens.text_faint),
                            );
                        }
                        if !tree.rollup.is_empty() {
                            let count_x = title_left + width + 8.0;
                            let color = widgets::subtask_progress_color(tokens, tree.rollup);
                            let text = widgets::subtask_progress_label(tree.rollup);
                            let galley =
                                clip.layout_no_wrap(text, fonts::regular(10.5), tokens.text_faint);
                            let bar_left = count_x;
                            let bar_right =
                                (count_x + 22.0).min(cell.right() - galley.size().x - 12.0);
                            let text_x = if bar_right > bar_left + 4.0 {
                                let bar = Rect::from_min_max(
                                    pos2(bar_left, cell.center().y - 1.5),
                                    pos2(bar_right, cell.center().y + 1.5),
                                );
                                widgets::paint_progress_bar(
                                    &clip,
                                    bar,
                                    tree.rollup.percent() as f32 / 100.0,
                                    tokens.border,
                                    color,
                                );
                                bar.right() + 5.0
                            } else {
                                bar_left
                            };
                            clip.galley(
                                pos2(text_x, cell.center().y - galley.size().y / 2.0),
                                galley,
                                tokens.text_faint,
                            );
                        }
                    }
                    if rename.is_none() && cell_response.clicked() {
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
                COL_ASSIGNEE => {
                    draw_people(&clip, tokens, inner, &task.assignees, people, Icon::Users);
                    if cell_response.clicked() {
                        result.select = true;
                    }
                }
                COL_WATCHERS => {
                    draw_people(&clip, tokens, inner, &task.watchers, people, Icon::Eye);
                    if cell_response.clicked() {
                        result.select = true;
                    }
                }
                COL_STATUS => {
                    draw_status_chip(
                        &clip,
                        tokens,
                        inner,
                        task.status_label(),
                        tokens.task_status_color(task),
                    );
                    if cell_response.clicked() && !check_response.clicked() {
                        result.edit = Some(CellEditRequest {
                            key: task.key(),
                            column: slot.id.clone(),
                            rect: cell,
                        });
                    }
                }
                COL_TASK_TYPE => {
                    draw_task_type(&clip, tokens, inner, layout.task_type(&task.task_type));
                    if cell_response.clicked() {
                        result.task_type_menu = Some(cell_response.clone());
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
                COL_RANK => {
                    let label = task.rank.map(format_rank).unwrap_or_else(|| "—".to_owned());
                    clip.text(
                        pos2(inner.left(), cell.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        fonts::medium(11.5),
                        if task.rank.is_some() {
                            tokens.text
                        } else {
                            tokens.text_faint
                        },
                    );
                    if cell_response.clicked() {
                        result.edit = Some(CellEditRequest {
                            key: task.key(),
                            column: slot.id.clone(),
                            rect: cell,
                        });
                    }
                }
                COL_DUE_DATE => {
                    draw_due(&clip, tokens, inner, task, today, formats);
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
                    let label = formats.compact_date_time(task.created_at);
                    clip.text(
                        pos2(inner.left(), cell.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        fonts::regular(11.5),
                        tokens.text_faint,
                    );
                }
                COL_CUSTOM_ID => {
                    let label = if task.custom_id.trim().is_empty() {
                        "—".to_owned()
                    } else {
                        task.custom_id.clone()
                    };
                    clip.text(
                        pos2(inner.left(), cell.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        fonts::regular(11.5),
                        if task.custom_id.trim().is_empty() {
                            tokens.text_faint
                        } else {
                            tokens.text_muted
                        },
                    );
                }
                COL_CREATED_BY => {
                    let name = if task.created_by.trim().is_empty() {
                        "—".to_owned()
                    } else {
                        task.created_by.clone()
                    };
                    clip.text(
                        pos2(inner.left(), cell.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        fonts::regular(11.5),
                        if task.created_by.trim().is_empty() {
                            tokens.text_faint
                        } else {
                            tokens.text_muted
                        },
                    );
                }
                COL_UPDATED_AT => {
                    let date = task.updated_at().with_timezone(&Local).date_naive();
                    let label = formats.date_format.format_compact(date);
                    clip.text(
                        pos2(inner.left(), cell.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        fonts::regular(11.5),
                        tokens.text_faint,
                    );
                }
                COL_CLOSED_AT => {
                    let label = task
                        .closed_at
                        .map(|closed| {
                            formats
                                .date_format
                                .format_compact(closed.with_timezone(&Local).date_naive())
                        })
                        .unwrap_or_else(|| "—".to_owned());
                    clip.text(
                        pos2(inner.left(), cell.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        fonts::regular(11.5),
                        tokens.text_faint,
                    );
                }
                COL_TIME_ESTIMATE => {
                    if let Some(estimate) = task.effective_time_estimate() {
                        clip.text(
                            pos2(inner.left(), cell.center().y),
                            Align2::LEFT_CENTER,
                            format_duration(estimate),
                            fonts::regular(11.5),
                            tokens.text_muted,
                        );
                    } else {
                        clip.text(
                            pos2(inner.left(), cell.center().y),
                            Align2::LEFT_CENTER,
                            "—",
                            fonts::regular(11.5),
                            tokens.text_faint,
                        );
                    }
                    if cell_response.clicked() {
                        result.edit = Some(CellEditRequest {
                            key: task.key(),
                            column: slot.id.clone(),
                            rect: cell,
                        });
                    }
                }
                COL_SPRINT_POINTS => {
                    let label = task
                        .effective_sprint_points()
                        .map(|points| points.to_string())
                        .unwrap_or_else(|| "—".to_owned());
                    clip.text(
                        pos2(inner.left(), cell.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        fonts::regular(11.5),
                        if task.effective_sprint_points().is_some() {
                            tokens.text_muted
                        } else {
                            tokens.text_faint
                        },
                    );
                    if cell_response.clicked() {
                        result.edit = Some(CellEditRequest {
                            key: task.key(),
                            column: slot.id.clone(),
                            rect: cell,
                        });
                    }
                }
                COL_TRACKED_TIME => {
                    let seconds = task.tracked_seconds();
                    if task.running_time_entry().is_some() {
                        widgets::paint_icon(
                            &clip,
                            Rect::from_center_size(
                                pos2(inner.left() + 4.0, cell.center().y),
                                vec2(8.0, 8.0),
                            ),
                            Icon::Clock,
                            tokens.accent,
                            Color32::TRANSPARENT,
                        );
                        clip.text(
                            pos2(inner.left() + 14.0, cell.center().y),
                            Align2::LEFT_CENTER,
                            format_duration(seconds),
                            fonts::regular(11.5),
                            tokens.accent,
                        );
                    } else {
                        clip.text(
                            pos2(inner.left(), cell.center().y),
                            Align2::LEFT_CENTER,
                            if seconds == 0 {
                                "—".to_owned()
                            } else {
                                format_duration(seconds)
                            },
                            fonts::regular(11.5),
                            if seconds == 0 {
                                tokens.text_faint
                            } else {
                                tokens.text_muted
                            },
                        );
                    }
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
                            formats.currency,
                            cell_response.clicked(),
                            &mut result,
                            fields,
                            all_tasks,
                        );
                    }
                }
            }
        }
    }
    ui.set_clip_rect(regions.viewport);

    let mut quick_clicked = false;
    if hovered || selected {
        if let Some(title_slot) = layout.slots.iter().find(|slot| slot.id == COL_TITLE) {
            ui.set_clip_rect(regions.frozen);
            let frozen_painter = ui.painter().clone();
            let title_right = regions.viewport.left() + title_slot.x + title_slot.width;
            let assignee_rect =
                Rect::from_center_size(pos2(title_right - 16.0, rect.center().y), vec2(24.0, 24.0));
            let rename_rect =
                Rect::from_center_size(pos2(title_right - 40.0, rect.center().y), vec2(24.0, 24.0));
            let tags_rect =
                Rect::from_center_size(pos2(title_right - 64.0, rect.center().y), vec2(24.0, 24.0));
            let subtask_rect =
                Rect::from_center_size(pos2(title_right - 88.0, rect.center().y), vec2(24.0, 24.0));
            let paint_action = |action_rect: Rect, icon: Icon, tip: &str| {
                let response = ui.interact(
                    action_rect,
                    ui.scope_id().with(("row-quick", tip, task.key())),
                    Sense::click(),
                );
                let fill = if response.hovered() {
                    tokens.panel_hover
                } else {
                    Color32::TRANSPARENT
                };
                if response.hovered() {
                    frozen_painter.rect_filled(action_rect, CornerRadius::same(4), fill);
                }
                widgets::paint_icon(
                    &frozen_painter,
                    action_rect.shrink(5.0),
                    icon,
                    if response.hovered() {
                        tokens.text
                    } else {
                        tokens.text_muted
                    },
                    fill,
                );
                response.on_hover_text(tip)
            };
            let subtask = paint_action(subtask_rect, Icon::Plus, "Add subtask");
            let tags = paint_action(tags_rect, Icon::Tag, "Edit tags");
            let rename = paint_action(rename_rect, Icon::Pencil, "Rename task");
            let assignee = paint_action(assignee_rect, Icon::UserPlus, "Assign task");
            if subtask.clicked() {
                result.quick_subtask = Some(subtask);
                quick_clicked = true;
            }
            if assignee.clicked() {
                let cell = layout
                    .slots
                    .iter()
                    .find(|slot| slot.id == COL_ASSIGNEE)
                    .map(|slot| regions.cell_rect(slot, rect.top(), row_height))
                    .unwrap_or(rect);
                result.edit = Some(CellEditRequest {
                    key: task.key(),
                    column: COL_ASSIGNEE.to_owned(),
                    rect: cell,
                });
                quick_clicked = true;
            }
            if tags.clicked() {
                let cell = layout
                    .slots
                    .iter()
                    .find(|slot| slot.id == COL_TAGS)
                    .map(|slot| regions.cell_rect(slot, rect.top(), row_height))
                    .unwrap_or(rect);
                result.edit = Some(CellEditRequest {
                    key: task.key(),
                    column: COL_TAGS.to_owned(),
                    rect: cell,
                });
                quick_clicked = true;
            }
            if rename.clicked() {
                ui.data_mut(|data| {
                    data.insert_temp(
                        InlineRename::id(&task.key()),
                        InlineRename {
                            text: task.title.clone(),
                            focus: true,
                        },
                    );
                });
                quick_clicked = true;
            }
            ui.set_clip_rect(regions.viewport);
        }
    }

    ui.set_clip_rect(regions.scrolling);
    let scrolling_painter = ui.painter().clone();
    let more_rect =
        Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(20.0, 20.0));
    let more = ui.interact(
        more_rect,
        ui.scope_id().with(("row-more", task.key())),
        Sense::click(),
    );
    more.widget_info(|| {
        WidgetInfo::labeled(Role::Button, true, format!("More actions · {}", task.title))
    });
    if hovered || selected || more.hovered() {
        if more.hovered() {
            scrolling_painter.rect_filled(more_rect, CornerRadius::same(4), tokens.panel_hover);
        }
        widgets::paint_icon(
            &scrolling_painter,
            more_rect.shrink(4.0),
            Icon::Ellipsis,
            if more.hovered() {
                tokens.text
            } else {
                tokens.text_muted
            },
            Color32::TRANSPARENT,
        );
    }
    let more_clicked = more.clicked();
    result.more = Some(more);
    ui.set_clip_rect(regions.viewport);

    if row_response.clicked()
        && result.edit.is_none()
        && result.task_type_menu.is_none()
        && !more_clicked
        && !quick_clicked
        && !result.select_toggle
        && !result.toggle
    {
        result.select = true;
    }
    if let Some(payload) = egui::DragAndDrop::payload::<widgets::BoardDrag>(ui.ctx()) {
        if hovered && payload.key != task.key() {
            if let Some(pointer) = ui.ctx().pointer_latest_pos() {
                let before = pointer.y < rect.center().y;
                painter.hline(
                    rect.x_range(),
                    if before {
                        rect.top() + 1.0
                    } else {
                        rect.bottom() - 1.0
                    },
                    Stroke::new(2.0, tokens.accent),
                );
                if ui.ctx().input(|input| input.pointer.primary_released()) {
                    if let Some(payload) =
                        egui::DragAndDrop::take_payload::<widgets::BoardDrag>(ui.ctx())
                    {
                        result.dropped_key = Some(payload.key.clone());
                        result.drop_before = before;
                    }
                }
            }
        }
    }
    let shadow_painter = painter.with_clip_rect(regions.scrolling);
    paint_frozen_shadow(&shadow_painter, tokens, &regions, rect.y_range());
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.border),
    );
    result
}

fn draw_status_chip(
    painter: &egui::Painter,
    tokens: &Tokens,
    inner: Rect,
    label: &str,
    color: Color32,
) {
    let _ = tokens;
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

fn draw_task_type(
    painter: &egui::Painter,
    tokens: &Tokens,
    inner: Rect,
    task_type: Option<&TaskTypeDef>,
) {
    let (label, icon, color) = match task_type {
        Some(task_type) => (
            task_type.name.as_str(),
            widgets::task_type_icon(&task_type.icon),
            crate::theme::parse_color(&task_type.color).unwrap_or(tokens.text_muted),
        ),
        // A task can point at a type that was removed from the catalogue.
        None => ("Task", Icon::List, tokens.text_faint),
    };
    widgets::paint_icon(
        painter,
        Rect::from_center_size(pos2(inner.left() + 6.0, inner.center().y), vec2(12.0, 12.0)),
        icon,
        color,
        Color32::TRANSPARENT,
    );
    painter.text(
        pos2(inner.left() + 18.0, inner.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::regular(12.0),
        tokens.text_muted,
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
    formats: Formats,
) {
    let Some(due) = task.due_date else {
        widgets::paint_icon(
            painter,
            Rect::from_center_size(pos2(inner.left() + 7.0, inner.center().y), vec2(14.0, 14.0)),
            Icon::Calendar,
            tokens.text_faint,
            Color32::TRANSPARENT,
        );
        return;
    };
    let overdue = due < today && !task.is_done();
    let label =
        widgets::relative_date_label_with(due, today, formats.absolute_dates, formats.date_format);
    let color = if overdue {
        tokens.danger
    } else if due == today || due == today + chrono::Days::new(1) {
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

fn draw_people(
    painter: &egui::Painter,
    tokens: &Tokens,
    inner: Rect,
    names: &[String],
    people: &[(String, Color32)],
    empty_icon: Icon,
) {
    if names.is_empty() {
        widgets::paint_icon(
            painter,
            Rect::from_center_size(pos2(inner.left() + 7.0, inner.center().y), vec2(14.0, 14.0)),
            empty_icon,
            tokens.text_faint,
            Color32::TRANSPARENT,
        );
        return;
    }

    let mut x = inner.left() + 9.0;
    for (index, person) in names.iter().take(3).enumerate() {
        if index > 0 {
            x += 16.0;
        }
        if x + 9.0 > inner.right() {
            break;
        }
        let center = pos2(x, inner.center().y);
        painter.circle_filled(center, 9.0, person_color(person, people));
        painter.text(
            center,
            Align2::CENTER_CENTER,
            person_initials(person),
            fonts::semibold(9.0),
            Color32::WHITE,
        );
    }
    if names.len() > 3 {
        painter.text(
            pos2(x + 15.0, inner.center().y),
            Align2::LEFT_CENTER,
            format!("+{}", names.len() - 3),
            fonts::regular(10.0),
            tokens.text_muted,
        );
    }
}

fn person_initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let first = words.next().and_then(|word| word.chars().next());
    let second = words.next().and_then(|word| word.chars().next());
    match (first, second) {
        (Some(first), Some(second)) => {
            format!("{}{}", first.to_uppercase(), second.to_uppercase())
        }
        (Some(first), None) => first.to_uppercase().to_string(),
        _ => "?".to_owned(),
    }
}

fn person_color(name: &str, people: &[(String, Color32)]) -> Color32 {
    let lowered = name.to_lowercase();
    if let Some((_, color)) = people.iter().find(|(person, _)| *person == lowered) {
        return *color;
    }
    let mut hash = 0u32;
    for byte in name.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
    }
    match hash % 6 {
        0 => Color32::from_rgb(123, 104, 238),
        1 => Color32::from_rgb(255, 158, 73),
        2 => Color32::from_rgb(27, 188, 156),
        3 => Color32::from_rgb(74, 158, 255),
        4 => Color32::from_rgb(233, 61, 130),
        _ => Color32::from_rgb(249, 217, 0),
    }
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
    currency: Currency,
    clicked: bool,
    result: &mut RowResponse,
    fields: &[FieldDef],
    all_tasks: &[Task],
) {
    let resolved = maham_engine::resolved_field_value(task, field, fields, all_tasks);
    let value = resolved.as_ref();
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
        FieldKind::Number | FieldKind::Currency | FieldKind::Formula | FieldKind::Rollup => {
            let text = value
                .and_then(FieldValue::as_number)
                .map(|number| {
                    if field.kind == FieldKind::Currency {
                        currency.format(number)
                    } else {
                        format_number(number)
                    }
                })
                .unwrap_or_else(|| "—".to_owned());
            painter.text(
                pos2(inner.right(), inner.center().y),
                Align2::RIGHT_CENTER,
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
        FieldKind::Progress | FieldKind::Percent => {
            let progress = value.and_then(FieldValue::as_number).unwrap_or(0.0);
            let filled = value.is_some();
            let track = Rect::from_min_size(
                pos2(inner.left(), inner.center().y - 2.5),
                vec2((inner.width() - 42.0).max(20.0), 5.0),
            );
            painter.rect_filled(track, CornerRadius::same(2), tokens.panel_hover);
            if filled {
                let width = track.width() * (progress as f32 / 100.0).clamp(0.0, 1.0);
                painter.rect_filled(
                    Rect::from_min_size(track.min, vec2(width, track.height())),
                    CornerRadius::same(2),
                    tokens.accent,
                );
            }
            painter.text(
                pos2(inner.right(), inner.center().y),
                Align2::RIGHT_CENTER,
                if filled {
                    format!("{}%", format_number(progress))
                } else {
                    "—".to_owned()
                },
                fonts::regular(11.0),
                if filled {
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
        FieldKind::Rating => {
            let rating = value.and_then(FieldValue::as_number).unwrap_or(0.0).round() as usize;
            let mut x = inner.left() + 8.0;
            for star in 1..=5 {
                widgets::paint_icon(
                    painter,
                    Rect::from_center_size(pos2(x, inner.center().y), vec2(12.0, 12.0)),
                    Icon::Star,
                    if star <= rating {
                        tokens.warning
                    } else {
                        tokens.border_strong
                    },
                    Color32::TRANSPARENT,
                );
                x += 13.0;
            }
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
                draw_field_pill(
                    painter,
                    inner.left(),
                    inner.center().y,
                    text,
                    field_option_color(field, text),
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
        FieldKind::Labels => {
            let labels: Vec<&str> = match value {
                Some(FieldValue::List(values)) => values.iter().map(String::as_str).collect(),
                Some(FieldValue::Text(text)) => text
                    .split(',')
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .collect(),
                _ => Vec::new(),
            };
            if labels.is_empty() {
                painter.text(
                    pos2(inner.left(), inner.center().y),
                    Align2::LEFT_CENTER,
                    "—",
                    fonts::regular(11.5),
                    tokens.text_faint,
                );
            } else {
                let mut x = inner.left();
                for label in labels.iter().take(2) {
                    let width = draw_field_pill(
                        painter,
                        x,
                        inner.center().y,
                        label,
                        field_option_color(field, label),
                    );
                    x += width + 4.0;
                    if x > inner.right() - 12.0 {
                        break;
                    }
                }
                if labels.len() > 2 {
                    painter.text(
                        pos2(x, inner.center().y),
                        Align2::LEFT_CENTER,
                        format!("+{}", labels.len() - 2),
                        fonts::regular(10.0),
                        tokens.text_faint,
                    );
                }
            }
            if clicked {
                result.edit = Some(CellEditRequest {
                    key: task.key(),
                    column: maham_engine::column_id_for_field(&field.id),
                    rect: cell,
                });
            }
        }
        FieldKind::DateRange => {
            let text = value
                .and_then(maham_engine::DateRangeValue::from_field)
                .map(|range| range.display())
                .filter(|text| !text.trim().is_empty())
                .unwrap_or_else(|| "—".to_owned());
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
        FieldKind::Relationship => {
            let keys: Vec<&str> = match value {
                Some(FieldValue::List(values)) => values.iter().map(String::as_str).collect(),
                Some(FieldValue::Text(text)) => text
                    .split(',')
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .collect(),
                _ => Vec::new(),
            };
            let titles: Vec<String> = keys
                .iter()
                .filter_map(|key| {
                    all_tasks
                        .iter()
                        .find(|candidate| candidate.key() == *key)
                        .map(|candidate| candidate.title.clone())
                })
                .collect();
            let text = if titles.is_empty() {
                "—".to_owned()
            } else if titles.len() <= 2 {
                titles.join(", ")
            } else {
                format!("{}, +{}", titles[..2].join(", "), titles.len() - 2)
            };
            painter.text(
                pos2(inner.left(), inner.center().y),
                Align2::LEFT_CENTER,
                text,
                fonts::regular(11.5),
                if titles.is_empty() {
                    tokens.text_faint
                } else {
                    tokens.text_muted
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
        FieldKind::People => {
            let people: Vec<&str> = match value {
                Some(FieldValue::List(values)) => values.iter().map(String::as_str).collect(),
                Some(FieldValue::Text(text)) => text
                    .split(',')
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .collect(),
                _ => Vec::new(),
            };
            let text = if people.is_empty() {
                "—".to_owned()
            } else if people.len() <= 2 {
                people.join(", ")
            } else {
                format!("{}, +{}", people[..2].join(", "), people.len() - 2)
            };
            painter.text(
                pos2(inner.left(), inner.center().y),
                Align2::LEFT_CENTER,
                text,
                fonts::regular(11.5),
                if people.is_empty() {
                    tokens.text_faint
                } else {
                    tokens.text_muted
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
        FieldKind::Location => {
            let text = value
                .map(location_display)
                .filter(|text| !text.trim().is_empty())
                .unwrap_or_else(|| "—".to_owned());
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
        FieldKind::Text
        | FieldKind::LongText
        | FieldKind::Date
        | FieldKind::Email
        | FieldKind::Phone
        | FieldKind::Url => {
            let text = value
                .map(FieldValue::display_text)
                .filter(|text| !text.trim().is_empty())
                .unwrap_or_else(|| "—".to_owned());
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

fn draw_field_pill(
    painter: &egui::Painter,
    left: f32,
    center_y: f32,
    text: &str,
    color: Color32,
) -> f32 {
    let galley = painter.layout_no_wrap(text.to_owned(), fonts::regular(10.5), color_on(color));
    let width = galley.size().x + 16.0;
    let pill = Rect::from_min_size(pos2(left, center_y - 9.0), vec2(width, 18.0));
    painter.rect_filled(pill, CornerRadius::same(3), color);
    painter.galley(
        pos2(pill.left() + 8.0, pill.center().y - galley.size().y / 2.0),
        galley,
        color_on(color),
    );
    width
}

pub(crate) fn field_option_color(field: &FieldDef, name: &str) -> Color32 {
    field
        .option_colors
        .iter()
        .find(|(option, _)| option.eq_ignore_ascii_case(name))
        .and_then(|(_, hex)| crate::theme::parse_color(hex))
        .unwrap_or_else(|| option_color(name))
}

fn paint_progress_ring(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    percent: u8,
    color: egui::Color32,
    backdrop: egui::Color32,
) {
    painter.circle_stroke(center, radius, egui::Stroke::new(2.0, backdrop));
    if percent == 0 {
        return;
    }
    let steps = (percent as usize * 24 / 100).clamp(2, 24);
    let sweep = std::f32::consts::TAU * (percent.min(100) as f32 / 100.0);
    let mut points = Vec::with_capacity(steps + 1);
    for index in 0..=steps {
        let angle = -std::f32::consts::FRAC_PI_2 + sweep * (index as f32 / steps as f32);
        points.push(center + egui::vec2(angle.cos(), angle.sin()) * radius);
    }
    painter.add(egui::Shape::line(points, egui::Stroke::new(2.0, color)));
}

/// ClickUp status glyphs: dashed ring for to do, half-filled ring for in
/// progress, and a filled disc with a check for complete.
pub(crate) fn paint_status_colored(
    painter: &egui::Painter,
    center: egui::Pos2,
    status: Status,
    color: Color32,
) {
    let radius = 6.5;
    match status {
        Status::Todo => {
            use std::f32::consts::TAU;
            let segments = 8;
            for index in 0..segments {
                let start = index as f32 * TAU / segments as f32 + 0.10;
                let end = (index + 1) as f32 * TAU / segments as f32 - 0.10;
                let mut points = Vec::new();
                for step in 0..=3 {
                    let angle = start + (end - start) * step as f32 / 3.0;
                    points.push(center + vec2(angle.cos(), angle.sin()) * radius);
                }
                painter.add(Shape::line(points, Stroke::new(1.5, color)));
            }
        }
        Status::InProgress => {
            use std::f32::consts::PI;
            let mut points = Vec::new();
            for step in 0..=12 {
                let angle = -PI / 2.0 + PI * step as f32 / 12.0;
                points.push(center + vec2(angle.cos(), angle.sin()) * radius);
            }
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
            painter.circle_stroke(center, radius, Stroke::new(1.5, color));
        }
        Status::Done => {
            painter.circle_filled(center, radius, color);
            widgets::paint_icon(
                painter,
                Rect::from_center_size(center, vec2(8.0, 8.0)),
                Icon::Check,
                Color32::WHITE,
                Color32::TRANSPARENT,
            );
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
        COL_ASSIGNEE => "Assignee".to_owned(),
        COL_WATCHERS => "Watchers".to_owned(),
        COL_STATUS => "Status".to_owned(),
        COL_TASK_TYPE => "Task type".to_owned(),
        COL_PRIORITY => "Priority".to_owned(),
        COL_RANK => "Rank".to_owned(),
        COL_DUE_DATE => "Due date".to_owned(),
        COL_TAGS => "Tags".to_owned(),
        COL_LIST => "List".to_owned(),
        COL_CREATED_AT => "Created".to_owned(),
        COL_CREATED_BY => "Creator".to_owned(),
        COL_CUSTOM_ID => "ID".to_owned(),
        COL_UPDATED_AT => "Updated".to_owned(),
        COL_CLOSED_AT => "Closed".to_owned(),
        COL_TIME_ESTIMATE => "Time estimate".to_owned(),
        COL_SPRINT_POINTS => "Sprint points".to_owned(),
        COL_TRACKED_TIME => "Tracked".to_owned(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_copy_text_formats_built_in_and_custom_columns() {
        let mut config = WorkspaceConfig::default();
        config
            .fields
            .push(FieldDef::new("estimate", "Estimate", FieldKind::Number));
        let layout = TableLayout::new(1200.0, &config, false);
        let mut task = Task::new("sample", "Sample task", chrono::Utc::now());
        task.priority = Priority::High;
        task.status_name = "In progress".to_owned();
        task.tags = vec!["alpha".to_owned(), "beta".to_owned()];
        task.due_date = chrono::NaiveDate::from_ymd_opt(2026, 12, 9);
        task.fields
            .insert("estimate".to_owned(), FieldValue::Number(3.0));

        assert_eq!(
            cell_copy_text(&task, COL_TITLE, &layout, &[]),
            "Sample task"
        );
        assert_eq!(
            cell_copy_text(&task, COL_STATUS, &layout, &[]),
            "In progress"
        );
        assert_eq!(cell_copy_text(&task, COL_PRIORITY, &layout, &[]), "High");
        assert_eq!(cell_copy_text(&task, COL_TAGS, &layout, &[]), "alpha, beta");
        assert_eq!(
            cell_copy_text(&task, COL_DUE_DATE, &layout, &[]),
            "2026-12-09"
        );
        assert_eq!(cell_copy_text(&task, "field:estimate", &layout, &[]), "3");
    }

    #[test]
    fn row_number_gutter_only_affects_the_table_view() {
        let config = WorkspaceConfig::default();
        let list = TableLayout::new(1200.0, &config, false);
        let table = TableLayout::new(1200.0, &config, true);

        assert!(!list.row_numbers);
        assert!(table.row_numbers);
        assert_eq!(list.gutter_width(), 0.0);
        assert_eq!(table.gutter_width(), ROW_NUMBER_WIDTH);

        assert_eq!(list.slots[0].x, CHECKBOX_WIDTH);
        assert_eq!(table.slots[0].x, CHECKBOX_WIDTH + ROW_NUMBER_WIDTH);

        for (list_slot, table_slot) in list.slots.iter().zip(&table.slots) {
            assert_eq!(list_slot.id, table_slot.id);
            if list_slot.id != COL_TITLE {
                assert_eq!(list_slot.width, table_slot.width);
            }
        }

        // The Name column is the flexible one, so it absorbs the gutter and the
        // table still fills the viewport without a horizontal scrollbar.
        let list_title = list.title_slot().expect("list title slot");
        let table_title = table.title_slot().expect("table title slot");
        assert!((list_title.width - table_title.width - ROW_NUMBER_WIDTH).abs() < 0.01);
        assert_eq!(list.total_width, 1200.0);
        assert_eq!(table.total_width, 1200.0);
    }

    #[test]
    fn task_type_column_is_hidden_by_default_and_appends_when_enabled() {
        let mut config = WorkspaceConfig::default();
        assert_eq!(column_title(COL_TASK_TYPE, None), "Task type");
        let hidden = TableLayout::new(1200.0, &config, false);
        assert!(!hidden.slots.iter().any(|slot| slot.id == COL_TASK_TYPE));

        let column = config
            .columns
            .iter_mut()
            .find(|column| column.id == COL_TASK_TYPE)
            .expect("task type column");
        column.visible = true;
        let shown = TableLayout::new(1200.0, &config, false);
        let slot = shown.slots.last().expect("task type slot");
        assert_eq!(slot.id, COL_TASK_TYPE);
        assert_eq!(slot.width, 130.0);
        for (before, after) in hidden.slots.iter().zip(&shown.slots) {
            assert_eq!(before.id, after.id);
            if before.id != COL_TITLE {
                assert_eq!(before.width, after.width);
            }
        }
    }

    #[test]
    fn frozen_width_includes_the_gutter_checkbox_and_name_column() {
        let config = WorkspaceConfig {
            title_width: Some(420.0),
            ..Default::default()
        };

        let list = TableLayout::new(1200.0, &config, false);
        assert_eq!(
            list.frozen_width(),
            CHECKBOX_WIDTH + 420.0,
            "the leading system cell travels with the Name column"
        );

        let table = TableLayout::new(1200.0, &config, true);
        assert_eq!(
            table.frozen_width(),
            ROW_NUMBER_WIDTH + CHECKBOX_WIDTH + 420.0,
            "the row-number gutter is part of the frozen strip"
        );

        let title = list.title_slot().expect("title slot");
        assert_eq!(list.frozen_width(), title.x + title.width);
    }

    #[test]
    fn an_oversized_name_column_leaves_room_for_scrolling_columns() {
        let config = WorkspaceConfig {
            title_width: Some(TITLE_MAX),
            ..Default::default()
        };
        let layout = TableLayout::new(1200.0, &config, true);
        let title = layout.title_slot().expect("title slot");

        assert!(title.width < TITLE_MAX);
        assert!(layout.total_width > 1200.0, "the table still overflows");
        assert!(
            layout.frozen_width() <= 1200.0 - MIN_SCROLL_WIDTH + 0.01,
            "the frozen strip leaves a usable scrolling area"
        );
    }

    #[test]
    fn frozen_regions_clamp_to_the_viewport() {
        let viewport = Rect::from_min_size(pos2(20.0, 10.0), vec2(800.0, 400.0));
        let regions = frozen_regions(viewport, 320.0);
        assert_eq!(regions.frozen.right(), 340.0);
        assert_eq!(regions.scrolling.left(), 340.0);
        assert_eq!(regions.scrolling.width(), 480.0);

        let entirely_frozen = frozen_regions(viewport, 1200.0);
        assert_eq!(entirely_frozen.frozen, viewport);
        assert_eq!(entirely_frozen.scrolling.width(), 0.0);

        let unfrozen = frozen_regions(viewport, -40.0);
        assert_eq!(unfrozen.frozen.width(), 0.0);
        assert_eq!(unfrozen.scrolling, viewport);
    }

    #[test]
    fn horizontal_offset_never_goes_negative_and_tracks_the_clip_left() {
        assert_eq!(horizontal_offset(100.0, 100.0), 0.0);
        assert_eq!(horizontal_offset(100.0, 40.0), 60.0);
        assert_eq!(horizontal_offset(40.0, 100.0), 0.0);
        assert_eq!(horizontal_offset(0.0, -500.0), 500.0);
    }

    #[test]
    fn scrolled_cells_slide_under_the_frozen_name_column() {
        let config = WorkspaceConfig {
            title_width: Some(700.0),
            ..Default::default()
        };
        let layout = TableLayout::new(1000.0, &config, true);
        let viewport = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));

        let regions = TableRegions::new(viewport, -120.0, layout.frozen_width());
        assert_eq!(regions.offset, 120.0);
        let title = layout.title_slot().expect("title slot");
        assert!(regions.is_frozen(title));
        assert_eq!(regions.cell_rect(title, 0.0, ROW_HEIGHT).left(), title.x);

        let scrolling = layout
            .slots
            .iter()
            .find(|slot| slot.id == COL_ASSIGNEE)
            .expect("assignee slot");
        assert!(!regions.is_frozen(scrolling));
        assert_eq!(
            regions.cell_rect(scrolling, 0.0, ROW_HEIGHT).left(),
            scrolling.x - regions.offset
        );
        assert!(regions.cell_rect(scrolling, 0.0, ROW_HEIGHT).left() < regions.frozen.right());
    }

    #[test]
    fn last_scrolling_column_reaches_the_viewport_edge_at_max_scroll() {
        let config = WorkspaceConfig {
            title_width: Some(700.0),
            ..Default::default()
        };
        let layout = TableLayout::new(1200.0, &config, false);
        assert!(layout.total_width > 1200.0);

        let viewport = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 600.0));
        let max_offset = layout.total_width - viewport.width();
        let regions = TableRegions::new(viewport, -max_offset, layout.frozen_width());
        let last = layout.slots.last().expect("last column");
        let last_rect = regions.cell_rect(last, 0.0, ROW_HEIGHT);

        assert!(last_rect.right() <= viewport.right() + 0.01);
        assert_eq!(
            last_rect.right(),
            viewport.right() - ADD_COLUMN_WIDTH,
            "the add-column affordance, not blank space, follows the last column"
        );
    }

    #[test]
    fn task_type_lookup_uses_the_workspace_catalogue() {
        let config = WorkspaceConfig::default();
        let layout = TableLayout::new(1200.0, &config, false);
        let bug = layout
            .task_type("BUG")
            .expect("case-insensitive type lookup");
        assert_eq!(bug.name, "Bug");
        assert_eq!(bug.icon, "bug");
        assert!(layout.task_type("removed-type").is_none());
    }
}
