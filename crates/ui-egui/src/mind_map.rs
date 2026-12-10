//! Mind Map view helpers and canvas painting.
//!
//! A mind map is a left-to-right tree of task cards. The pure helpers in this
//! module build the forest from the current visible task order, lay it out, and
//! count collapsed descendants; [`show`] paints and interacts with the canvas.
//! Every node is a real engine task, so this module never invents task data.

use std::collections::{HashMap, HashSet};

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    pos2, vec2, Color32, CornerRadius, CursorIcon, Painter, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo,
};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_MD};
use crate::widgets::{self, Icon};

/// Card size at 100% zoom. Layout and tests use the same values.
pub const NODE_WIDTH: f32 = 224.0;
pub const NODE_HEIGHT: f32 = 78.0;
/// Horizontal gap between two depth levels.
pub const LEVEL_GAP: f32 = 78.0;
/// Vertical gap between sibling subtrees.
pub const ROW_GAP: f32 = 16.0;
pub const MIN_ZOOM: f32 = 0.4;
pub const MAX_ZOOM: f32 = 2.0;

/// The display data one task contributes to the tree. The input slice order is
/// the sibling order, which keeps the map consistent with the current list.
#[derive(Debug, Clone, PartialEq)]
pub struct MindMapTask {
    pub key: String,
    pub parent: Option<String>,
    pub title: String,
    pub status_name: String,
    pub status_color: Color32,
    pub done: bool,
    pub assignees: Vec<String>,
    pub list_name: Option<String>,
}

impl MindMapTask {
    /// Minimal task data for pure-helper tests.
    #[cfg(test)]
    pub fn new(key: impl Into<String>, title: impl Into<String>, parent: Option<String>) -> Self {
        Self {
            key: key.into(),
            parent,
            title: title.into(),
            status_name: "To do".to_owned(),
            status_color: Color32::GRAY,
            done: false,
            assignees: Vec::new(),
            list_name: None,
        }
    }
}

/// One task in the forest.
#[derive(Debug, Clone, PartialEq)]
pub struct MindMapNode {
    pub task: MindMapTask,
    pub children: Vec<MindMapNode>,
    /// Every descendant, including grandchildren.
    pub descendants: usize,
}

impl MindMapNode {
    pub fn find(&self, key: &str) -> Option<&MindMapNode> {
        if self.task.key == key {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(key))
    }
}

/// Visible roots and their nested children, in deterministic list order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MindMapForest {
    pub roots: Vec<MindMapNode>,
}

impl MindMapForest {
    pub fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    #[cfg(test)]
    pub fn node_count(&self) -> usize {
        fn count(node: &MindMapNode) -> usize {
            1 + node.children.iter().map(count).sum::<usize>()
        }
        self.roots.iter().map(count).sum()
    }

    pub fn find(&self, key: &str) -> Option<&MindMapNode> {
        self.roots.iter().find_map(|root| root.find(key))
    }
}

/// Builds the forest from tasks in their current visible order.
///
/// A task becomes a root when it has no parent, its parent is missing from the
/// slice (filtered out or deleted), or its parent link would create a cycle.
/// Children keep the input order, so manual and status ordering match the list.
pub fn build_forest(tasks: &[MindMapTask]) -> MindMapForest {
    if tasks.is_empty() {
        return MindMapForest::default();
    }

    let mut index_by_key: HashMap<&str, usize> = HashMap::new();
    for (index, task) in tasks.iter().enumerate() {
        index_by_key.entry(task.key.as_str()).or_insert(index);
    }

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); tasks.len()];
    let mut root_indices = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        let parent_index = task
            .parent
            .as_deref()
            .filter(|parent| *parent != task.key)
            .and_then(|parent| index_by_key.get(parent).copied());
        match parent_index {
            Some(parent_index) => children[parent_index].push(index),
            None => root_indices.push(index),
        }
    }

    let mut built = vec![false; tasks.len()];
    let mut roots = Vec::new();
    for index in root_indices {
        let mut path = HashSet::new();
        if let Some(node) = build_node(index, tasks, &children, &mut built, &mut path) {
            roots.push(node);
        }
    }

    // Cycles cannot be reached from a root. Promote the first remaining task in
    // input order, then continue until every task has a home.
    loop {
        let next = built.iter().position(|built| !built);
        let Some(index) = next else {
            break;
        };
        let mut path = HashSet::new();
        if let Some(node) = build_node(index, tasks, &children, &mut built, &mut path) {
            roots.push(node);
        } else {
            // Guard against a pathological recursion failure so the loop
            // always terminates.
            built[index] = true;
        }
    }

    MindMapForest { roots }
}

fn build_node(
    index: usize,
    tasks: &[MindMapTask],
    children: &[Vec<usize>],
    built: &mut [bool],
    path: &mut HashSet<usize>,
) -> Option<MindMapNode> {
    if built[index] || path.contains(&index) {
        return None;
    }
    built[index] = true;
    path.insert(index);

    let mut nested = Vec::new();
    for &child in &children[index] {
        if let Some(node) = build_node(child, tasks, children, built, path) {
            nested.push(node);
        }
    }

    path.remove(&index);
    let descendants = nested
        .iter()
        .map(|child| 1 + child.descendants)
        .sum::<usize>();
    Some(MindMapNode {
        task: tasks[index].clone(),
        children: nested,
        descendants,
    })
}

/// One positioned card in document space (before pan and zoom).
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutNode {
    pub key: String,
    pub parent: Option<String>,
    pub depth: usize,
    pub rect: Rect,
}

/// The whole tree in document space and the bounding size of its cards.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MindMapLayout {
    pub nodes: Vec<LaidOutNode>,
    pub size: Vec2,
}

/// Left-to-right layered layout.
///
/// A collapsed node is treated as a leaf. Every card has `node_size`, depth
/// levels are `level_gap` apart, and sibling subtrees are `row_gap` apart.
pub fn layout_forest(
    forest: &MindMapForest,
    collapsed: &HashSet<String>,
    node_size: Vec2,
    level_gap: f32,
    row_gap: f32,
) -> MindMapLayout {
    let mut layout = MindMapLayout::default();
    let mut top = 0.0;
    for (index, root) in forest.roots.iter().enumerate() {
        let height = place_node(
            root,
            0,
            None,
            top,
            collapsed,
            node_size,
            level_gap,
            row_gap,
            &mut layout.nodes,
        );
        top += height;
        if index + 1 < forest.roots.len() {
            top += row_gap;
        }
    }

    if layout.nodes.is_empty() {
        return layout;
    }

    let right = layout
        .nodes
        .iter()
        .map(|node| node.rect.right())
        .fold(0.0_f32, f32::max);
    let bottom = layout
        .nodes
        .iter()
        .map(|node| node.rect.bottom())
        .fold(0.0_f32, f32::max);
    layout.size = vec2(right, bottom);
    layout
}

#[allow(clippy::too_many_arguments)]
fn place_node(
    node: &MindMapNode,
    depth: usize,
    parent: Option<&str>,
    top: f32,
    collapsed: &HashSet<String>,
    node_size: Vec2,
    level_gap: f32,
    row_gap: f32,
    out: &mut Vec<LaidOutNode>,
) -> f32 {
    let open = !collapsed.contains(&node.task.key) && !node.children.is_empty();
    let child_heights: Vec<f32> = if open {
        node.children
            .iter()
            .map(|child| subtree_height(child, collapsed, node_size.y, row_gap))
            .collect()
    } else {
        Vec::new()
    };

    let x = depth as f32 * (node_size.x + level_gap);
    if child_heights.is_empty() {
        out.push(LaidOutNode {
            key: node.task.key.clone(),
            parent: parent.map(str::to_owned),
            depth,
            rect: Rect::from_min_size(pos2(x, top), node_size),
        });
        return node_size.y;
    }

    let children_height =
        child_heights.iter().sum::<f32>() + row_gap * child_heights.len().saturating_sub(1) as f32;
    let parent_y = top + (children_height - node_size.y) * 0.5;
    out.push(LaidOutNode {
        key: node.task.key.clone(),
        parent: parent.map(str::to_owned),
        depth,
        rect: Rect::from_min_size(pos2(x, parent_y), node_size),
    });

    let mut child_top = top;
    for (child, child_height) in node.children.iter().zip(&child_heights) {
        place_node(
            child,
            depth + 1,
            Some(node.task.key.as_str()),
            child_top,
            collapsed,
            node_size,
            level_gap,
            row_gap,
            out,
        );
        child_top += child_height + row_gap;
    }

    children_height.max(node_size.y)
}

fn subtree_height(
    node: &MindMapNode,
    collapsed: &HashSet<String>,
    node_height: f32,
    row_gap: f32,
) -> f32 {
    if collapsed.contains(&node.task.key) || node.children.is_empty() {
        return node_height;
    }
    let heights: Vec<f32> = node
        .children
        .iter()
        .map(|child| subtree_height(child, collapsed, node_height, row_gap))
        .collect();
    let children_height =
        heights.iter().sum::<f32>() + row_gap * heights.len().saturating_sub(1) as f32;
    children_height.max(node_height)
}

/// Descendants hidden by collapsing this node. Expanded nodes hide nothing.
pub fn hidden_descendant_count(node: &MindMapNode, collapsed: &HashSet<String>) -> usize {
    if collapsed.contains(&node.task.key) {
        node.descendants
    } else {
        0
    }
}

/// Zoom that fits `content` inside `viewport` with `padding` on every side.
pub fn fit_zoom(viewport: Vec2, content: Vec2, padding: f32) -> f32 {
    if content.x <= 0.0 || content.y <= 0.0 {
        return 1.0;
    }
    let available = vec2(viewport.x - padding * 2.0, viewport.y - padding * 2.0);
    if available.x <= 1.0 || available.y <= 1.0 {
        return MIN_ZOOM;
    }
    (available.x / content.x)
        .min(available.y / content.y)
        .clamp(MIN_ZOOM, MAX_ZOOM)
}

/// Pan that centres `content` in `viewport` at `zoom`.
pub fn centered_pan(viewport: Vec2, content: Vec2, zoom: f32) -> Vec2 {
    (viewport - content * zoom) * 0.5
}

/// Session-only canvas state. Collapse flags and selection are keyed by task
/// key and reset when the app restarts.
#[derive(Debug, Clone)]
pub struct MindMapState {
    pub zoom: f32,
    pub pan: Vec2,
    pub collapsed: HashSet<String>,
    pub selected: Option<String>,
    pub fit_requested: bool,
    pub reset_requested: bool,
}

impl Default for MindMapState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            collapsed: HashSet::new(),
            selected: None,
            fit_requested: true,
            reset_requested: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MindMapAction {
    Open(String),
    AddSubtask(String),
    Rename(String),
    Delete(String),
    /// Detaches a subtask node into a standalone top-level task.
    ConvertToStandalone(String),
}

/// Paints the canvas and handles pan, zoom, selection, and collapse.
pub fn show(
    ui: &mut Ui,
    tokens: &Tokens,
    forest: &MindMapForest,
    state: &mut MindMapState,
) -> Vec<MindMapAction> {
    let mut actions = Vec::new();
    let (canvas, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    if canvas.width() <= 1.0 || canvas.height() <= 1.0 {
        return actions;
    }

    let painter = ui.painter().with_clip_rect(canvas);
    painter.rect_filled(canvas, CornerRadius::ZERO, tokens.bg);
    paint_dot_grid(&painter, tokens, canvas);

    let layout = layout_forest(
        forest,
        &state.collapsed,
        vec2(NODE_WIDTH, NODE_HEIGHT),
        LEVEL_GAP,
        ROW_GAP,
    );
    if layout.nodes.is_empty() {
        return actions;
    }

    if state.fit_requested {
        state.zoom = fit_zoom(canvas.size(), layout.size, 44.0);
        state.pan = centered_pan(canvas.size(), layout.size, state.zoom);
        state.fit_requested = false;
        state.reset_requested = false;
    } else if state.reset_requested {
        state.zoom = 1.0;
        state.pan = centered_pan(canvas.size(), layout.size, state.zoom);
        state.reset_requested = false;
    }

    if response.dragged_by(egui::PointerButton::Primary) {
        state.pan += response.drag_delta();
    }

    if response.hovered() {
        let (scroll, command, ctrl) = ui.input(|input| {
            (
                input.smooth_scroll_delta().y,
                input.modifiers.command,
                input.modifiers.ctrl,
            )
        });
        if scroll.abs() > 0.0 && (command || ctrl) {
            let pointer = ui
                .input(|input| input.pointer.hover_pos())
                .unwrap_or_else(|| canvas.center());
            let old_zoom = state.zoom;
            let next_zoom = (old_zoom * (scroll * 0.0015).exp()).clamp(MIN_ZOOM, MAX_ZOOM);
            if (next_zoom - old_zoom).abs() > f32::EPSILON {
                let local = pointer - canvas.min - state.pan;
                state.pan = pointer - canvas.min - local * (next_zoom / old_zoom);
                state.zoom = next_zoom;
            }
        }
    }

    if response.clicked() {
        state.selected = None;
    }

    let origin = canvas.min + state.pan;
    let zoom = state.zoom;
    let screen_rect =
        |rect: Rect| Rect::from_min_size(origin + rect.min.to_vec2() * zoom, rect.size() * zoom);
    let boxes: HashMap<&str, Rect> = layout
        .nodes
        .iter()
        .map(|node| (node.key.as_str(), screen_rect(node.rect)))
        .collect();

    for node in &layout.nodes {
        let Some(parent) = node.parent.as_deref() else {
            continue;
        };
        let (Some(parent_rect), Some(child_rect)) =
            (boxes.get(parent), boxes.get(node.key.as_str()))
        else {
            continue;
        };
        let color = forest
            .find(&node.key)
            .map(|child| child.task.status_color)
            .unwrap_or(tokens.border_strong);
        paint_connector(&painter, parent_rect, child_rect, color, zoom);
    }

    for node in &layout.nodes {
        let Some(data) = forest.find(&node.key) else {
            continue;
        };
        let card = screen_rect(node.rect);
        if !card.intersects(canvas) {
            continue;
        }
        let selected = state.selected.as_deref() == Some(node.key.as_str());
        let response = ui.interact(
            card,
            ui.make_persistent_id(("mind-map-node", node.key.as_str())),
            Sense::click(),
        );
        response.widget_info(|| {
            WidgetInfo::selected(egui::Role::Button, true, selected, data.task.title.clone())
        });
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        paint_card(
            &painter,
            tokens,
            data,
            card,
            selected,
            response.hovered(),
            zoom,
        );

        let has_children = !data.children.is_empty();
        let badge = has_children.then(|| {
            let center = pos2(card.right(), card.center().y);
            Rect::from_center_size(center, vec2(22.0 * zoom, 22.0 * zoom))
        });
        let badge_response = badge.map(|rect| {
            let label = if state.collapsed.contains(&node.key) {
                format!("Expand {}", data.task.title)
            } else {
                format!("Collapse {}", data.task.title)
            };
            let response = ui.interact(
                rect,
                ui.make_persistent_id(("mind-map-toggle", node.key.as_str())),
                Sense::click(),
            );
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
            response.on_hover_text(label)
        });
        if let (Some(rect), Some(response)) = (badge, badge_response.as_ref()) {
            paint_collapse_badge(
                &painter,
                tokens,
                rect,
                state.collapsed.contains(&node.key),
                hidden_descendant_count(data, &state.collapsed),
                zoom,
            );
            if response.clicked() && !state.collapsed.remove(&node.key) {
                state.collapsed.insert(node.key.clone());
            }
        }

        let more_id = ui.make_persistent_id(("mind-map-more", node.key.as_str()));
        let more_open = egui::Popup::is_id_open(ui.ctx(), more_id);
        let action_button = response.hovered() || selected || response.has_focus() || more_open;
        let more = action_button.then(|| {
            Rect::from_min_size(
                pos2(card.right() - 28.0 * zoom, card.top() + 6.0 * zoom),
                vec2(20.0 * zoom, 20.0 * zoom),
            )
        });
        let more_response = more.map(|rect| {
            let response = ui.interact(rect, more_id, Sense::click());
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, "Task actions"));
            response
        });
        if let (Some(rect), Some(response)) = (more, more_response.as_ref()) {
            paint_action_button(&painter, tokens, rect, response.hovered(), zoom);
            let menu = egui::Popup::menu(response);
            menu.show(|ui| {
                widgets::menu_ui(ui, tokens);
                if widgets::menu_item(ui, tokens, Icon::Panel, "Open", tokens.text_muted).clicked()
                {
                    actions.push(MindMapAction::Open(node.key.clone()));
                    ui.close();
                }
                if widgets::menu_item(ui, tokens, Icon::Plus, "Add subtask", tokens.text_muted)
                    .clicked()
                {
                    actions.push(MindMapAction::AddSubtask(node.key.clone()));
                    ui.close();
                }
                if widgets::menu_item(ui, tokens, Icon::Pencil, "Rename", tokens.text_muted)
                    .clicked()
                {
                    actions.push(MindMapAction::Rename(node.key.clone()));
                    ui.close();
                }
                if node.parent.is_some()
                    && widgets::menu_item(
                        ui,
                        tokens,
                        Icon::Panel,
                        "Convert to standalone task",
                        tokens.text_muted,
                    )
                    .clicked()
                {
                    actions.push(MindMapAction::ConvertToStandalone(node.key.clone()));
                    ui.close();
                }
                widgets::menu_separator(ui, tokens);
                if widgets::menu_item(ui, tokens, Icon::Trash, "Delete", tokens.danger).clicked() {
                    actions.push(MindMapAction::Delete(node.key.clone()));
                    ui.close();
                }
            });
        }

        let badge_clicked = badge_response
            .as_ref()
            .is_some_and(|response| response.clicked());
        let more_clicked = more_response
            .as_ref()
            .is_some_and(|response| response.clicked());
        if !badge_clicked && !more_clicked {
            if response.double_clicked() {
                state.selected = Some(node.key.clone());
                actions.push(MindMapAction::Open(node.key.clone()));
            } else if response.clicked() {
                state.selected = Some(node.key.clone());
            }
        }
        if response.has_focus()
            && ui.input(|input| input.key_pressed(egui::Key::Enter))
            && !egui::Popup::is_any_open(ui.ctx())
        {
            actions.push(MindMapAction::Open(node.key.clone()));
        }
    }

    actions
}

fn paint_dot_grid(painter: &Painter, tokens: &Tokens, canvas: Rect) {
    let step = 28.0;
    let radius = 0.8;
    let mut y = canvas.top() + step * 0.5;
    while y < canvas.bottom() {
        let mut x = canvas.left() + step * 0.5;
        while x < canvas.right() {
            painter.circle_filled(pos2(x, y), radius, tokens.border);
            x += step;
        }
        y += step;
    }
}

fn paint_connector(painter: &Painter, parent: &Rect, child: &Rect, color: Color32, zoom: f32) {
    let from = pos2(parent.right(), parent.center().y);
    let to = pos2(child.left(), child.center().y);
    let bend = ((to.x - from.x) * 0.5).max(12.0 * zoom);
    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [from, from + vec2(bend, 0.0), to - vec2(bend, 0.0), to],
        false,
        Color32::TRANSPARENT,
        Stroke::new((1.4 * zoom).max(1.0), color),
    ));
}

fn paint_card(
    painter: &Painter,
    tokens: &Tokens,
    node: &MindMapNode,
    rect: Rect,
    selected: bool,
    hovered: bool,
    zoom: f32,
) {
    let radius = CornerRadius::same((RADIUS_MD as f32 * zoom).round().clamp(2.0, 24.0) as u8);
    let done = node.task.done;
    let fill = if selected {
        tokens.accent_soft
    } else {
        tokens.card
    };
    let stroke = if selected {
        Stroke::new((tokens.outline_width * zoom).max(1.5), tokens.accent_border)
    } else if hovered {
        Stroke::new(1.0, tokens.border_strong)
    } else {
        Stroke::new(1.0, tokens.border)
    };
    painter.rect(rect, radius, fill, stroke, StrokeKind::Inside);

    let color = if done {
        node.task.status_color.gamma_multiply(0.6)
    } else {
        node.task.status_color
    };
    let dot = pos2(rect.left() + 14.0 * zoom, rect.top() + 18.0 * zoom);
    painter.circle_filled(dot, (3.5 * zoom).max(1.5), color);

    let title_color = if done { tokens.text_faint } else { tokens.text };
    let title_width = (rect.width() - 58.0 * zoom).max(12.0);
    let mut title_job = LayoutJob::simple_singleline(
        node.task.title.clone(),
        fonts::semibold(12.5 * zoom),
        title_color,
    );
    title_job.wrap = TextWrapping::truncate_at_width(title_width);
    let title = painter.layout_job(title_job);
    painter.galley(
        pos2(rect.left() + 24.0 * zoom, rect.top() + 9.0 * zoom),
        title,
        title_color,
    );

    let pill = Rect::from_min_size(
        pos2(rect.left() + 12.0 * zoom, rect.top() + 32.0 * zoom),
        vec2(
            (painter
                .layout_no_wrap(
                    node.task.status_name.clone(),
                    fonts::medium(10.0 * zoom),
                    tokens.text,
                )
                .size()
                .x
                + 20.0 * zoom)
                .max(44.0 * zoom),
            17.0 * zoom,
        ),
    );
    painter.rect_filled(
        pill,
        CornerRadius::same((pill.height() * 0.5).round().clamp(2.0, 12.0) as u8),
        Tokens::with_alpha(color, if tokens.dark { 38 } else { 28 }),
    );
    painter.circle_filled(
        pos2(pill.left() + 8.0 * zoom, pill.center().y),
        (2.2 * zoom).max(0.8),
        color,
    );
    let status = painter.layout_no_wrap(
        node.task.status_name.clone(),
        fonts::medium(10.0 * zoom),
        tokens.text,
    );
    painter.galley(
        pos2(
            pill.left() + 13.0 * zoom,
            pill.center().y - status.size().y * 0.5,
        ),
        status,
        tokens.text,
    );

    let meta_y = rect.top() + 55.0 * zoom;
    let count = node.children.len();
    if count > 0 {
        let text = if count == 1 {
            "1 subtask".to_owned()
        } else {
            format!("{count} subtasks")
        };
        painter.text(
            pos2(rect.left() + 14.0 * zoom, meta_y),
            egui::Align2::LEFT_TOP,
            text,
            fonts::regular(9.5 * zoom),
            tokens.text_faint,
        );
    } else if let Some(list) = &node.task.list_name {
        painter.text(
            pos2(rect.left() + 14.0 * zoom, meta_y),
            egui::Align2::LEFT_TOP,
            list,
            fonts::regular(9.5 * zoom),
            tokens.text_faint,
        );
    }

    let avatar = 16.0 * zoom;
    let mut x = rect.right() - 12.0 * zoom - avatar;
    for person in node.task.assignees.iter().rev().take(2) {
        let avatar_rect = Rect::from_min_size(pos2(x, meta_y - 3.0 * zoom), vec2(avatar, avatar));
        widgets::paint_person_avatar(painter, avatar_rect, person);
        painter.circle_stroke(
            avatar_rect.center(),
            avatar * 0.5,
            Stroke::new((1.2 * zoom).max(0.5), tokens.card),
        );
        x -= avatar + 2.0 * zoom;
    }
    let hidden = node.task.assignees.len().saturating_sub(2);
    if hidden > 0 {
        painter.text(
            pos2(x + 2.0 * zoom, meta_y - 1.0 * zoom),
            egui::Align2::LEFT_TOP,
            format!("+{hidden}"),
            fonts::medium(9.0 * zoom),
            tokens.text_faint,
        );
    }
}

fn paint_collapse_badge(
    painter: &Painter,
    tokens: &Tokens,
    rect: Rect,
    collapsed: bool,
    descendants: usize,
    zoom: f32,
) {
    painter.circle(
        rect.center(),
        rect.width() * 0.5,
        tokens.card,
        Stroke::new(1.0, tokens.border_strong),
    );
    if collapsed {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            format!("+{descendants}"),
            fonts::semibold(9.0 * zoom),
            tokens.text_muted,
        );
    } else {
        widgets::paint_icon(
            painter,
            rect.shrink(6.0 * zoom),
            Icon::ChevronDown,
            tokens.text_muted,
            tokens.card,
        );
    }
}

fn paint_action_button(painter: &Painter, tokens: &Tokens, rect: Rect, hovered: bool, zoom: f32) {
    painter.rect(
        rect,
        CornerRadius::same((6.0 * zoom).round().clamp(2.0, 10.0) as u8),
        Tokens::with_alpha(tokens.card, 235),
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    widgets::paint_icon(
        painter,
        rect.shrink(5.0 * zoom),
        Icon::Ellipsis,
        if hovered {
            tokens.text
        } else {
            tokens.text_muted
        },
        tokens.card,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(key: &str, parent: Option<&str>) -> MindMapTask {
        MindMapTask::new(key, key.to_uppercase(), parent.map(str::to_owned))
    }

    fn collapsed(keys: &[&str]) -> HashSet<String> {
        keys.iter().map(|key| (*key).to_owned()).collect()
    }

    #[test]
    fn forest_roots_and_nested_children() {
        let tasks = vec![
            task("alpha", None),
            task("alpha-1", Some("alpha")),
            task("alpha-1-a", Some("alpha-1")),
            task("alpha-2", Some("alpha")),
            task("bravo", None),
        ];
        let forest = build_forest(&tasks);
        assert_eq!(forest.roots.len(), 2);
        assert_eq!(forest.roots[0].task.title, "ALPHA");
        assert_eq!(forest.roots[0].children.len(), 2);
        assert_eq!(forest.roots[0].children[0].task.key, "alpha-1");
        assert_eq!(
            forest.roots[0].children[0].children[0].task.key,
            "alpha-1-a"
        );
        assert_eq!(forest.roots[1].task.key, "bravo");
        assert_eq!(forest.node_count(), 5);
        assert_eq!(forest.roots[0].descendants, 3);
    }

    #[test]
    fn forest_promotes_children_whose_parent_is_filtered_out() {
        let tasks = vec![
            task("visible-child", Some("hidden-parent")),
            task("visible-root", None),
            task("grandchild", Some("visible-child")),
        ];
        let forest = build_forest(&tasks);
        assert_eq!(forest.roots.len(), 2);
        assert_eq!(forest.roots[0].task.key, "visible-child");
        assert_eq!(forest.roots[0].children[0].task.key, "grandchild");
        assert_eq!(forest.roots[1].task.key, "visible-root");
    }

    #[test]
    fn forest_ordering_is_deterministic_and_follows_input() {
        let tasks = vec![
            task("root", None),
            task("third", Some("root")),
            task("first", Some("root")),
            task("second", Some("root")),
        ];
        let forest = build_forest(&tasks);
        let keys: Vec<&str> = forest.roots[0]
            .children
            .iter()
            .map(|child| child.task.key.as_str())
            .collect();
        assert_eq!(keys, vec!["third", "first", "second"]);
        assert_eq!(build_forest(&tasks), forest);
    }

    #[test]
    fn forest_promotes_cycles_instead_of_dropping_tasks() {
        let tasks = vec![task("a", Some("b")), task("b", Some("a")), task("c", None)];
        let forest = build_forest(&tasks);
        assert_eq!(forest.node_count(), 3);
        assert_eq!(forest.roots[0].task.key, "c");
        assert_eq!(forest.roots[1].task.key, "a");
        assert_eq!(forest.roots[1].children[0].task.key, "b");
    }

    #[test]
    fn layout_has_level_spacing_and_no_overlaps() {
        let tasks = vec![
            task("a", None),
            task("a-1", Some("a")),
            task("a-1-x", Some("a-1")),
            task("a-2", Some("a")),
            task("b", None),
            task("b-1", Some("b")),
        ];
        let forest = build_forest(&tasks);
        let layout = layout_forest(
            &forest,
            &HashSet::new(),
            vec2(NODE_WIDTH, NODE_HEIGHT),
            LEVEL_GAP,
            ROW_GAP,
        );
        assert_eq!(layout.nodes.len(), 6);

        for node in &layout.nodes {
            assert_eq!(
                node.rect.left(),
                node.depth as f32 * (NODE_WIDTH + LEVEL_GAP)
            );
            assert_eq!(node.rect.size(), vec2(NODE_WIDTH, NODE_HEIGHT));
        }

        for (index, left) in layout.nodes.iter().enumerate() {
            for right in layout.nodes.iter().skip(index + 1) {
                assert!(
                    !left.rect.intersects(right.rect),
                    "{} overlaps {}",
                    left.key,
                    right.key
                );
            }
        }
        let parent = layout
            .nodes
            .iter()
            .find(|node| node.key == "a")
            .expect("root a");
        let first_child = layout
            .nodes
            .iter()
            .find(|node| node.key == "a-1")
            .expect("child a-1");
        let last_child = layout
            .nodes
            .iter()
            .find(|node| node.key == "a-2")
            .expect("child a-2");
        assert!(
            (parent.rect.center().y - (first_child.rect.top() + last_child.rect.bottom()) * 0.5)
                .abs()
                < 0.01
        );
        assert!(layout.size.x >= NODE_WIDTH * 3.0);
        assert!(layout.size.y >= NODE_HEIGHT * 3.0);
    }

    #[test]
    fn collapsed_nodes_hide_descendant_counts() {
        let tasks = vec![
            task("root", None),
            task("child", Some("root")),
            task("grandchild", Some("child")),
            task("other", None),
        ];
        let forest = build_forest(&tasks);

        assert_eq!(
            hidden_descendant_count(&forest.roots[0], &HashSet::new()),
            0
        );
        assert_eq!(
            hidden_descendant_count(&forest.roots[0], &collapsed(&["root"])),
            2
        );
        let child = forest.find("child").expect("child node");
        assert_eq!(hidden_descendant_count(child, &collapsed(&["child"])), 1);
        assert_eq!(
            hidden_descendant_count(&forest.roots[1], &collapsed(&["other"])),
            0
        );
    }

    #[test]
    fn collapsed_nodes_are_laid_out_as_leaves() {
        let tasks = vec![
            task("root", None),
            task("child", Some("root")),
            task("grandchild", Some("child")),
        ];
        let forest = build_forest(&tasks);
        let expanded = layout_forest(
            &forest,
            &HashSet::new(),
            vec2(NODE_WIDTH, NODE_HEIGHT),
            LEVEL_GAP,
            ROW_GAP,
        );
        let folded = layout_forest(
            &forest,
            &collapsed(&["root"]),
            vec2(NODE_WIDTH, NODE_HEIGHT),
            LEVEL_GAP,
            ROW_GAP,
        );
        assert_eq!(expanded.nodes.len(), 3);
        assert_eq!(folded.nodes.len(), 1);
        assert_eq!(folded.size, vec2(NODE_WIDTH, NODE_HEIGHT));
    }

    #[test]
    fn fit_zoom_clamps_for_tiny_and_huge_content() {
        assert_eq!(
            fit_zoom(vec2(800.0, 600.0), vec2(100.0, 100.0), 20.0),
            MAX_ZOOM
        );
        assert_eq!(
            fit_zoom(vec2(800.0, 600.0), vec2(100_000.0, 100_000.0), 20.0),
            MIN_ZOOM
        );
        let zoom = fit_zoom(vec2(800.0, 600.0), vec2(400.0, 300.0), 20.0);
        assert!((zoom - (760.0_f32 / 400.0).min(560.0_f32 / 300.0)).abs() < 0.001);
        assert_eq!(fit_zoom(vec2(800.0, 600.0), Vec2::ZERO, 20.0), 1.0);
    }

    #[test]
    fn centered_pan_centres_the_layout() {
        let pan = centered_pan(vec2(800.0, 600.0), vec2(400.0, 300.0), 1.0);
        assert_eq!(pan, vec2(200.0, 150.0));
    }
}
