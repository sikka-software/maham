//! Map view: local equirectangular projection, clustering, and painting.
//!
//! Maham never calls a geocoding or tile service. The basemap is a coarse,
//! embedded continent outline, and markers come from Location custom fields.
//! The pure helpers here (projection, clustering, marker collection) are shared
//! by painting and tests; the app owns engine commands.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo,
};
use maham_engine::{list_name, FieldDef, FieldKind, LocationValue, Task};

use crate::fonts;
use crate::theme::{self, Tokens, RADIUS_LG, RADIUS_MD};
use crate::widgets::{self, ButtonStyle, Icon};

/// Whole-world zoom.
pub const MIN_ZOOM: f32 = 1.0;
/// Closest view; enough detail for a city without inventing street data.
pub const MAX_ZOOM: f32 = 8.0;
/// Markers within this many screen points collapse into one count bubble.
pub const CLUSTER_RADIUS: f32 = 30.0;
const MARKER_RADIUS: f32 = 6.0;

/// A task with at least one readable Location value.
#[derive(Debug, Clone, PartialEq)]
pub struct MapMarker {
    /// Unique within the map: task key plus field id.
    pub id: String,
    pub key: String,
    pub title: String,
    pub list: Option<String>,
    pub status_name: String,
    pub status_color: String,
    pub field: String,
    pub label: String,
    pub lat: f64,
    pub lng: f64,
}

impl MapMarker {
    /// Accessible name for the clickable marker.
    pub fn accessible_label(&self) -> String {
        format!("Location marker: {}", self.title)
    }
}

/// Marker and coverage data for one visible task set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapCoverage {
    /// Tasks with at least one readable Location value.
    pub pinned: usize,
    /// Tasks whose Location fields are absent or unreadable.
    pub without: usize,
}

/// Collects one marker per readable Location value.
///
/// A task with two Location fields contributes two markers, matching the rule
/// that every value appears once. Non-Location fields and invalid values are
/// ignored.
pub fn collect_markers(tasks: &[Task], fields: &[FieldDef]) -> Vec<MapMarker> {
    let location_fields: Vec<&FieldDef> = fields
        .iter()
        .filter(|field| field.kind == FieldKind::Location)
        .collect();
    let mut markers = Vec::new();
    for task in tasks {
        for field in &location_fields {
            let Some(value) = task.field(&field.id) else {
                continue;
            };
            let Some(location) = LocationValue::from_field(value) else {
                continue;
            };
            markers.push(MapMarker {
                id: format!("{}::{}", task.key(), field.id),
                key: task.key(),
                title: task.title.clone(),
                list: task.list.clone(),
                status_name: task.status_label().to_owned(),
                status_color: task.status_color.clone(),
                field: field.id.clone(),
                label: location.display(),
                lat: location.lat,
                lng: location.lng,
            });
        }
    }
    markers
}

/// `pinned` and `without` counts for the map toolbar.
pub fn coverage(tasks: &[Task], fields: &[FieldDef]) -> MapCoverage {
    let mut coverage = MapCoverage::default();
    for task in tasks {
        if has_location(task, fields) {
            coverage.pinned += 1;
        } else {
            coverage.without += 1;
        }
    }
    coverage
}

/// Visible tasks that the map cannot plot.
pub fn unlocated_tasks<'a>(tasks: &'a [Task], fields: &[FieldDef]) -> Vec<&'a Task> {
    tasks
        .iter()
        .filter(|task| !has_location(task, fields))
        .collect()
}

fn has_location(task: &Task, fields: &[FieldDef]) -> bool {
    fields
        .iter()
        .filter(|field| field.kind == FieldKind::Location)
        .any(|field| {
            task.field(&field.id)
                .and_then(LocationValue::from_field)
                .is_some()
        })
}

/// Equirectangular projection into the unit square (x right, y down).
pub fn project(lat: f64, lng: f64) -> (f32, f32) {
    let x = (lng.clamp(-180.0, 180.0) + 180.0) / 360.0;
    let y = (90.0 - lat.clamp(-90.0, 90.0)) / 180.0;
    (x as f32, y as f32)
}

/// Inverse of [`project`], clamped to valid coordinates.
pub fn unproject(x: f32, y: f32) -> (f64, f64) {
    let x = x.clamp(0.0, 1.0) as f64;
    let y = y.clamp(0.0, 1.0) as f64;
    (90.0 - y * 180.0, x * 360.0 - 180.0)
}

/// Session-only map viewport state.
#[derive(Debug, Clone)]
pub struct MapState {
    pub zoom: f32,
    /// Visible centre in normalized map coordinates.
    pub center: Vec2,
    /// Marker id selected for the preview card.
    pub selected: Option<String>,
    pub show_unlocated: bool,
}

impl Default for MapState {
    fn default() -> Self {
        Self {
            zoom: MIN_ZOOM,
            center: vec2(0.5, 0.5),
            selected: None,
            show_unlocated: false,
        }
    }
}

impl MapState {
    pub fn reset(&mut self) {
        self.zoom = MIN_ZOOM;
        self.center = vec2(0.5, 0.5);
        self.selected = None;
        self.clamp();
    }

    pub fn zoom_in(&mut self) {
        self.zoom = (self.zoom * 1.5).clamp(MIN_ZOOM, MAX_ZOOM);
        self.clamp();
    }

    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom / 1.5).clamp(MIN_ZOOM, MAX_ZOOM);
        self.clamp();
    }

    /// Frames every marker; an empty map returns to the whole world.
    pub fn fit(&mut self, markers: &[MapMarker]) {
        if markers.is_empty() {
            self.reset();
            return;
        }
        let points: Vec<(f32, f32)> = markers
            .iter()
            .map(|marker| project(marker.lat, marker.lng))
            .collect();
        let (min_x, max_x, min_y, max_y) = bounds(&points);
        let span_x = (max_x - min_x).max(0.01);
        let span_y = (max_y - min_y).max(0.01);
        self.zoom = (0.82 / span_x.max(span_y)).clamp(MIN_ZOOM, MAX_ZOOM);
        self.center = vec2((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
        self.selected = None;
        self.clamp();
    }

    fn clamp(&mut self) {
        self.zoom = self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let half = 0.5 / self.zoom;
        self.center.x = self.center.x.clamp(half, 1.0 - half);
        self.center.y = self.center.y.clamp(half, 1.0 - half);
    }
}

fn bounds(points: &[(f32, f32)]) -> (f32, f32, f32, f32) {
    let mut min_x = f32::MAX;
    let mut max_x = f32::MIN;
    let mut min_y = f32::MAX;
    let mut max_y = f32::MIN;
    for (x, y) in points {
        min_x = min_x.min(*x);
        max_x = max_x.max(*x);
        min_y = min_y.min(*y);
        max_y = max_y.max(*y);
    }
    (min_x, max_x, min_y, max_y)
}

/// Groups screen positions that sit within `radius` of a cluster centroid.
///
/// The result is deterministic for a given input order, and each marker index
/// belongs to exactly one cluster.
pub fn cluster_indices(positions: &[Pos2], radius: f32) -> Vec<Vec<usize>> {
    let radius = radius.max(0.0);
    let mut clusters: Vec<(Pos2, Vec<usize>)> = Vec::new();
    for (index, position) in positions.iter().enumerate() {
        if let Some((center, members)) = clusters
            .iter_mut()
            .find(|(center, _)| center.distance(*position) <= radius)
        {
            let count = members.len() as f32;
            *center = pos2(
                (center.x * count + position.x) / (count + 1.0),
                (center.y * count + position.y) / (count + 1.0),
            );
            members.push(index);
        } else {
            clusters.push((*position, vec![index]));
        }
    }
    clusters.into_iter().map(|(_, members)| members).collect()
}

/// One map interaction the app must turn into an engine command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapAction {
    OpenTask(String),
    /// The empty state asks to open the field manager.
    OpenFields,
}

/// Paints the map and handles pan, wheel zoom, markers, clusters, and the
/// selected marker preview.
pub fn show_map(
    ui: &mut Ui,
    tokens: &Tokens,
    markers: &[MapMarker],
    state: &mut MapState,
) -> Option<MapAction> {
    let (outer, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    if outer.width() <= 2.0 || outer.height() <= 2.0 {
        return None;
    }
    let map = fit_map_rect(outer);
    let response = ui.interact(
        map,
        ui.make_persistent_id("maham-map-canvas"),
        Sense::click_and_drag(),
    );

    let painter = ui.painter().with_clip_rect(map);
    paint_basemap(&painter, tokens, map, state);

    handle_navigation(ui, &response, map, state);

    let mut action = None;
    if markers.is_empty() {
        action = paint_empty_state(ui, tokens, map);
        return action;
    }

    let mut visible: Vec<(usize, Pos2)> = Vec::new();
    for (index, marker) in markers.iter().enumerate() {
        let position = marker_position(map, state, marker.lat, marker.lng);
        if map.expand(CLUSTER_RADIUS).contains(position) {
            visible.push((index, position));
        }
    }
    let positions: Vec<Pos2> = visible.iter().map(|(_, position)| *position).collect();
    let clusters = cluster_indices(&positions, CLUSTER_RADIUS);
    let mut selected_visible = false;

    for cluster in clusters {
        let count = cluster.len();
        let first = visible[cluster[0]].0;
        let center = cluster_center(&cluster, &positions);
        if count == 1 {
            let marker = &markers[first];
            let selected = state.selected.as_deref() == Some(marker.id.as_str());
            selected_visible |= selected;
            paint_marker(ui, tokens, marker, center, selected, &mut action, state);
            selected_visible |= state.selected.as_deref() == Some(marker.id.as_str());
        } else {
            let first = visible[cluster[0]].0;
            let color = theme::parse_color(&markers[first].status_color).unwrap_or(tokens.accent);
            paint_cluster(ui, tokens, count, color, center, map, state);
        }
    }

    if !selected_visible {
        state.selected = None;
    } else if let Some(marker) = state
        .selected
        .as_deref()
        .and_then(|id| markers.iter().find(|marker| marker.id == id))
    {
        let position = marker_position(map, state, marker.lat, marker.lng);
        paint_preview(ui, tokens, marker, position, map, state, &mut action);
    }

    if response.double_clicked() {
        state.reset();
    }
    action
}

fn fit_map_rect(outer: Rect) -> Rect {
    let width = outer.width().min(outer.height() * 2.0).max(1.0);
    let height = (width * 0.5).min(outer.height()).max(1.0);
    Rect::from_center_size(outer.center(), vec2(width, height))
}

fn handle_navigation(ui: &Ui, response: &egui::Response, map: Rect, state: &mut MapState) {
    if response.dragged_by(egui::PointerButton::Primary) {
        let delta = ui.input(|input| input.pointer.delta());
        state.center.x -= delta.x / (map.width() * state.zoom);
        state.center.y -= delta.y / (map.height() * state.zoom);
        state.clamp();
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }

    if response.hovered() {
        let scroll = ui.input(|input| input.smooth_scroll_delta().y);
        if scroll.abs() > 0.0 {
            let previous = state.zoom;
            let next = (previous * (scroll * 0.0015).exp()).clamp(MIN_ZOOM, MAX_ZOOM);
            if (next - previous).abs() > f32::EPSILON {
                let pointer = ui
                    .input(|input| input.pointer.hover_pos())
                    .unwrap_or_else(|| map.center());
                let anchor = vec2(
                    (pointer.x - map.left()) / map.width(),
                    (pointer.y - map.top()) / map.height(),
                );
                let world = state.center + (anchor - vec2(0.5, 0.5)) / previous;
                state.zoom = next;
                state.center = world - (anchor - vec2(0.5, 0.5)) / next;
                state.clamp();
            }
        }
    }
}

fn paint_basemap(painter: &egui::Painter, tokens: &Tokens, map: Rect, state: &MapState) {
    let water = if tokens.dark {
        Color32::from_rgb(17, 34, 50)
    } else {
        Color32::from_rgb(214, 233, 245)
    };
    let land = if tokens.dark {
        Color32::from_rgb(43, 65, 53)
    } else {
        Color32::from_rgb(227, 233, 211)
    };
    painter.rect_filled(map, CornerRadius::same(RADIUS_MD), water);

    let land_painter = painter.with_clip_rect(map);
    for polygon in LAND {
        let points: Vec<Pos2> = polygon
            .iter()
            .map(|(x, y)| map_to_screen(map, state, *x, *y))
            .collect();
        land_painter.add(Shape::convex_polygon(points, land, Stroke::NONE));
    }

    let grid = if tokens.dark {
        Color32::from_rgba_unmultiplied(120, 150, 170, 54)
    } else {
        Color32::from_rgba_unmultiplied(80, 110, 130, 58)
    };
    let strong = if tokens.dark {
        Color32::from_rgba_unmultiplied(150, 180, 195, 90)
    } else {
        Color32::from_rgba_unmultiplied(65, 95, 115, 94)
    };
    for step in 0..=12 {
        let (x, _) = project(0.0, step as f64 * 30.0 - 180.0);
        let x_screen = map.center().x + (x - state.center.x) * map.width() * state.zoom;
        let stroke = Stroke::new(
            if step == 6 { 1.2 } else { 0.8 },
            if step == 6 { strong } else { grid },
        );
        land_painter.vline(x_screen, map.top()..=map.bottom(), stroke);
    }
    for step in 0..=6 {
        let (_, y) = project(step as f64 * 30.0 - 90.0, 0.0);
        let y_screen =
            map.top() + (y - state.center.y) * map.height() * state.zoom + map.height() * 0.5;
        let stroke = Stroke::new(
            if step == 3 { 1.2 } else { 0.8 },
            if step == 3 { strong } else { grid },
        );
        land_painter.hline(map.left()..=map.right(), y_screen, stroke);
    }

    painter.rect_stroke(
        map,
        CornerRadius::same(RADIUS_MD),
        Stroke::new(1.0, tokens.border_strong),
        StrokeKind::Inside,
    );
}

fn paint_marker(
    ui: &mut Ui,
    tokens: &Tokens,
    marker: &MapMarker,
    center: Pos2,
    selected: bool,
    action: &mut Option<MapAction>,
    state: &mut MapState,
) {
    let hit = Rect::from_center_size(center, vec2(26.0, 26.0));
    let response = ui.interact(
        hit,
        ui.make_persistent_id(("maham-map-marker", marker.id.as_str())),
        Sense::click(),
    );
    response.widget_info(|| {
        WidgetInfo::selected(
            egui::Role::Button,
            true,
            selected,
            marker.accessible_label(),
        )
    });
    let color = theme::parse_color(&marker.status_color).unwrap_or(tokens.accent);
    let radius = if response.hovered() || selected {
        MARKER_RADIUS + 1.5
    } else {
        MARKER_RADIUS
    };
    ui.painter()
        .circle_filled(center, radius + 2.0, tokens.card);
    ui.painter().circle_filled(center, radius, color);
    ui.painter()
        .circle_stroke(center, radius + 2.0, Stroke::new(1.0, tokens.border_strong));
    ui.painter()
        .circle_filled(center, 1.8, Color32::from_white_alpha(235));
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if response.clicked() {
        state.selected = if selected {
            None
        } else {
            Some(marker.id.clone())
        };
    } else if response.double_clicked() {
        *action = Some(MapAction::OpenTask(marker.key.clone()));
    }
}

fn paint_cluster(
    ui: &mut Ui,
    tokens: &Tokens,
    count: usize,
    color: Color32,
    center: Pos2,
    map: Rect,
    state: &mut MapState,
) {
    let radius = (10.0 + (count as f32).sqrt() * 3.0 + (state.zoom - 1.0) * 0.7).min(24.0);
    let hit = Rect::from_center_size(center, Vec2::splat(radius * 2.0 + 8.0));
    let response = ui.interact(
        hit,
        ui.make_persistent_id(("maham-map-cluster", count, center.x as i32, center.y as i32)),
        Sense::click(),
    );
    response.widget_info(|| {
        WidgetInfo::labeled(egui::Role::Button, true, format!("{count} locations"))
    });
    let hovered = response.hovered();
    let fill = if hovered {
        color.gamma_multiply(1.15)
    } else {
        color
    };
    ui.painter()
        .circle_filled(center, radius + 2.0, tokens.card);
    ui.painter().circle_filled(center, radius, fill);
    ui.painter()
        .circle_stroke(center, radius + 2.0, Stroke::new(1.0, tokens.border_strong));
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        count.to_string(),
        fonts::semibold((radius * 0.9).clamp(10.0, 15.0)),
        Color32::WHITE,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if response.clicked() {
        let (world_x, world_y) = screen_to_world(center, state, map);
        state.center = vec2(world_x as f32, world_y as f32);
        state.zoom = (state.zoom * 1.8).clamp(MIN_ZOOM, MAX_ZOOM);
        state.clamp();
        state.selected = None;
    }
}

fn paint_preview(
    ui: &mut Ui,
    tokens: &Tokens,
    marker: &MapMarker,
    marker_position: Pos2,
    map: Rect,
    state: &mut MapState,
    action: &mut Option<MapAction>,
) {
    let screen = ui.ctx().content_rect();
    let mut position = pos2(marker_position.x + 14.0, marker_position.y + 12.0);
    position.x = position.x.min(screen.right() - 260.0).max(map.left() + 8.0);
    position.y = position.y.min(screen.bottom() - 190.0).max(map.top() + 8.0);
    let mut close = false;
    egui::Area::new(egui::Id::unique(("maham-map-preview", marker.id.as_str())))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(tokens.card)
                .stroke(Stroke::new(1.0, tokens.border_strong))
                .corner_radius(CornerRadius::same(RADIUS_LG))
                .inner_margin(egui::Margin::same(12))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: tokens.shadow,
                })
                .show(ui, |ui| {
                    ui.set_width(224.0);
                    ui.horizontal(|ui| {
                        let status_color =
                            theme::parse_color(&marker.status_color).unwrap_or(tokens.accent);
                        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 3.5, status_color);
                        ui.label(
                            egui::RichText::new(&marker.status_name)
                                .font(fonts::regular(10.5))
                                .color(tokens.text_muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::icon_button(ui, tokens, Icon::Close, "Close", false)
                                .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(3.0);
                    ui.label(
                        egui::RichText::new(&marker.title)
                            .font(fonts::semibold(13.0))
                            .color(tokens.text),
                    );
                    ui.add_space(2.0);
                    let list = marker.list.as_deref().map(list_name).unwrap_or("Inbox");
                    ui.label(
                        egui::RichText::new(list)
                            .font(fonts::regular(10.5))
                            .color(tokens.text_faint),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let (icon, _) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                        widgets::paint_icon(
                            ui.painter(),
                            icon,
                            Icon::MapPin,
                            tokens.accent,
                            Color32::TRANSPARENT,
                        );
                        ui.label(
                            egui::RichText::new(&marker.label)
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                        );
                    });
                    ui.add_space(8.0);
                    if widgets::button(ui, tokens, "Open task", ButtonStyle::Primary, true)
                        .clicked()
                    {
                        *action = Some(MapAction::OpenTask(marker.key.clone()));
                    }
                });
        });
    if close {
        state.selected = None;
    }
}

fn paint_empty_state(ui: &mut Ui, tokens: &Tokens, map: Rect) -> Option<MapAction> {
    let mut action = None;
    let position = map.center() - vec2(220.0, 92.0);
    egui::Area::new(egui::Id::unique("maham-map-empty"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(tokens.card)
                .stroke(Stroke::new(1.0, tokens.border_strong))
                .corner_radius(CornerRadius::same(RADIUS_LG))
                .inner_margin(egui::Margin::same(20))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 10],
                    blur: 28,
                    spread: 0,
                    color: tokens.shadow,
                })
                .show(ui, |ui| {
                    ui.set_width(400.0);
                    ui.vertical_centered(|ui| {
                        let (icon, _) =
                            ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                        widgets::paint_icon(
                            ui.painter(),
                            icon,
                            Icon::MapPin,
                            tokens.accent,
                            Color32::TRANSPARENT,
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new("No locations on the map")
                                .font(fonts::semibold(15.0))
                                .color(tokens.text),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(
                                "Add a Location field in Customize → Fields, then enter coordinates on a task. Every task with a location appears here.",
                            )
                            .font(fonts::regular(11.5))
                            .color(tokens.text_muted),
                        );
                        ui.add_space(10.0);
                        if widgets::button(ui, tokens, "Open fields", ButtonStyle::Primary, true)
                            .clicked()
                        {
                            action = Some(MapAction::OpenFields);
                        }
                    });
                });
        });
    action
}

/// The current marker position on screen, including zoom and pan.
pub fn marker_position(map: Rect, state: &MapState, lat: f64, lng: f64) -> Pos2 {
    let (x, y) = project(lat, lng);
    map_to_screen(map, state, x, y)
}

fn map_to_screen(map: Rect, state: &MapState, x: f32, y: f32) -> Pos2 {
    pos2(
        map.center().x + (x - state.center.x) * map.width() * state.zoom,
        map.center().y + (y - state.center.y) * map.height() * state.zoom,
    )
}

fn screen_to_world(position: Pos2, state: &MapState, map: Rect) -> (f64, f64) {
    let x = state.center.x + (position.x - map.center().x) / (map.width() * state.zoom);
    let y = state.center.y + (position.y - map.center().y) / (map.height() * state.zoom);
    unproject(x, y)
}

fn cluster_center(cluster: &[usize], positions: &[Pos2]) -> Pos2 {
    let mut x = 0.0;
    let mut y = 0.0;
    for index in cluster {
        x += positions[*index].x;
        y += positions[*index].y;
    }
    let count = cluster.len() as f32;
    pos2(x / count, y / count)
}

/// A coarse land outline in normalized map coordinates. The shape is
/// deliberately simple; the map explains places, it does not survey them.
const LAND: &[&[(f32, f32)]] = &[
    &[
        (0.06, 0.30),
        (0.08, 0.18),
        (0.16, 0.10),
        (0.27, 0.13),
        (0.32, 0.20),
        (0.29, 0.28),
        (0.25, 0.32),
        (0.23, 0.40),
        (0.18, 0.43),
        (0.15, 0.36),
        (0.12, 0.34),
        (0.08, 0.36),
    ],
    &[
        (0.28, 0.08),
        (0.35, 0.06),
        (0.38, 0.13),
        (0.34, 0.17),
        (0.29, 0.14),
    ],
    &[
        (0.24, 0.45),
        (0.31, 0.42),
        (0.34, 0.50),
        (0.31, 0.62),
        (0.28, 0.76),
        (0.24, 0.82),
        (0.22, 0.68),
        (0.20, 0.55),
    ],
    &[
        (0.46, 0.20),
        (0.55, 0.17),
        (0.57, 0.26),
        (0.52, 0.31),
        (0.46, 0.29),
    ],
    &[
        (0.47, 0.34),
        (0.58, 0.33),
        (0.61, 0.45),
        (0.57, 0.58),
        (0.53, 0.68),
        (0.49, 0.58),
        (0.46, 0.45),
    ],
    &[
        (0.55, 0.17),
        (0.72, 0.10),
        (0.86, 0.16),
        (0.90, 0.28),
        (0.82, 0.36),
        (0.74, 0.40),
        (0.68, 0.34),
        (0.60, 0.30),
        (0.58, 0.24),
    ],
    &[
        (0.72, 0.38),
        (0.77, 0.40),
        (0.79, 0.48),
        (0.75, 0.51),
        (0.72, 0.44),
    ],
    &[
        (0.79, 0.62),
        (0.89, 0.61),
        (0.91, 0.70),
        (0.86, 0.76),
        (0.80, 0.72),
    ],
    &[(0.00, 0.95), (1.00, 0.95), (1.00, 0.99), (0.00, 0.99)],
];

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn task(id: &str, fields: &[(&str, &str)]) -> Task {
        let mut task = Task::new(id, format!("Task {id}"), Utc::now());
        for (field, value) in fields {
            task.fields.insert(
                (*field).to_owned(),
                maham_engine::FieldValue::Text((*value).to_owned()),
            );
        }
        task
    }

    fn field(id: &str, name: &str, kind: FieldKind) -> FieldDef {
        FieldDef::new(id, name, kind)
    }

    #[test]
    fn projection_round_trips_and_covers_the_world() {
        assert_eq!(project(90.0, -180.0), (0.0, 0.0));
        assert_eq!(project(-90.0, 180.0), (1.0, 1.0));
        assert_eq!(project(0.0, 0.0), (0.5, 0.5));

        let (x, y) = project(51.5074, -0.1278);
        let (lat, lng) = unproject(x, y);
        assert!((lat - 51.5074).abs() < 0.00001);
        assert!((lng + 0.1278).abs() < 0.00001);

        let (lat, lng) = unproject(0.5, 0.5);
        assert_eq!(lat, 0.0);
        assert_eq!(lng, 0.0);
    }

    #[test]
    fn nearby_positions_cluster_and_far_ones_do_not() {
        let positions = [
            pos2(10.0, 10.0),
            pos2(20.0, 12.0),
            pos2(300.0, 300.0),
            pos2(305.0, 306.0),
        ];
        let clusters = cluster_indices(&positions, 30.0);
        assert_eq!(clusters.len(), 2);
        assert_eq!(clusters[0], vec![0, 1]);
        assert_eq!(clusters[1], vec![2, 3]);

        let split = cluster_indices(&positions, 2.0);
        assert_eq!(split.len(), 4);
    }

    #[test]
    fn marker_collection_includes_one_marker_per_location_field() {
        let fields = vec![
            field("office", "Office", FieldKind::Location),
            field("site", "Site", FieldKind::Location),
            field("notes", "Notes", FieldKind::Text),
        ];
        let tasks = vec![
            task(
                "both",
                &[
                    ("office", "51.5074,-0.1278,London"),
                    ("site", "48.8566,2.3522,Paris"),
                    ("notes", "51.5,-0.1"),
                ],
            ),
            task("one", &[("office", "35.6762,139.6503,Tokyo")]),
            task("none", &[("notes", "not a location")]),
            task("bad", &[("office", "999,0")]),
        ];
        let markers = collect_markers(&tasks, &fields);
        assert_eq!(markers.len(), 3);
        assert_eq!(
            markers.iter().filter(|marker| marker.key == "both").count(),
            2
        );
        assert_eq!(
            markers.iter().filter(|marker| marker.key == "one").count(),
            1
        );
        assert!(!markers.iter().any(|marker| marker.key == "none"));
        assert!(!markers.iter().any(|marker| marker.key == "bad"));
    }

    #[test]
    fn coverage_counts_tasks_without_a_readable_location() {
        let fields = vec![field("place", "Location", FieldKind::Location)];
        let tasks = vec![
            task("mapped", &[("place", "10,20,Somewhere")]),
            task("empty", &[]),
            task("broken", &[("place", "north")]),
        ];
        let coverage = coverage(&tasks, &fields);
        assert_eq!(coverage.pinned, 1);
        assert_eq!(coverage.without, 2);
        let missing = unlocated_tasks(&tasks, &fields);
        assert_eq!(missing.len(), 2);
        assert_eq!(missing[0].id, "empty");
        assert_eq!(missing[1].id, "broken");
    }

    #[test]
    fn fit_centres_and_zooms_to_markers() {
        let markers = vec![
            MapMarker {
                id: "a::place".to_owned(),
                key: "a".to_owned(),
                title: "A".to_owned(),
                list: None,
                status_name: "To do".to_owned(),
                status_color: String::new(),
                field: "place".to_owned(),
                label: "A".to_owned(),
                lat: 40.0,
                lng: -70.0,
            },
            MapMarker {
                id: "b::place".to_owned(),
                key: "b".to_owned(),
                title: "B".to_owned(),
                list: None,
                status_name: "To do".to_owned(),
                status_color: String::new(),
                field: "place".to_owned(),
                label: "B".to_owned(),
                lat: 42.0,
                lng: -72.0,
            },
        ];
        let mut state = MapState::default();
        state.fit(&markers);
        assert!(state.zoom > MIN_ZOOM);
        assert!(state.zoom <= MAX_ZOOM);
        assert!((state.center.x - 0.3).abs() < 0.01);
        assert!((state.center.y - 0.27).abs() < 0.02);
        state.reset();
        assert_eq!(state.zoom, MIN_ZOOM);
        assert_eq!(state.center, vec2(0.5, 0.5));
    }
}
