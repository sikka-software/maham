//! Whiteboards: a local hub and an infinite canvas of sticky notes, shapes,
//! and text. Boards live in `whiteboards:` inside `tasks/.maham.yaml` so they
//! travel with the workspace on every store (folder, memory, and GitHub).

use std::cmp::Reverse;

use egui::{
    Align2, Color32, CornerRadius, Frame, Id, Layout, Margin, Modal, PointerButton, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};
use maham_engine::{
    Command, Engine, Whiteboard, WhiteboardEdge, WhiteboardNode, WhiteboardNodeKind,
};

use crate::fonts;
use crate::theme::{Tokens, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XL, SPACE_1, SPACE_2, SPACE_3};
use crate::widgets::{self, ButtonStyle, Icon, ToastState};

const NODE_COLORS: [&str; 8] = [
    "#FFD166", "#FF9E49", "#FF7A7A", "#B36BFF", "#7B68EE", "#4A9EFF", "#2ECC71", "#87909E",
];

const DEFAULT_STICKY: &str = "#FFD166";
const DEFAULT_SHAPE: &str = "#7B68EE";
const DEFAULT_TEXT: &str = "#EEEEEE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tool {
    #[default]
    Select,
    Hand,
    Sticky,
    Rectangle,
    Ellipse,
    Text,
    Connector,
    Pen,
    Frame,
    Image,
    Highlighter,
    Eraser,
}

impl Tool {
    fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Hand => "Hand",
            Tool::Sticky => "Sticky note",
            Tool::Rectangle => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::Text => "Text",
            Tool::Connector => "Connector",
            Tool::Pen => "Pen",
            Tool::Frame => "Frame",
            Tool::Image => "Image",
            Tool::Highlighter => "Highlighter",
            Tool::Eraser => "Eraser",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Tool::Select => Icon::Cursor,
            Tool::Hand => Icon::Hand,
            Tool::Sticky => Icon::Sticky,
            Tool::Rectangle => Icon::Square,
            Tool::Ellipse => Icon::Circle,
            Tool::Text => Icon::Doc,
            Tool::Connector => Icon::Connector,
            Tool::Pen => Icon::Pencil,
            Tool::Frame => Icon::Square,
            Tool::Image => Icon::Doc,
            Tool::Highlighter => Icon::Pencil,
            Tool::Eraser => Icon::Trash,
        }
    }

    fn node_kind(self) -> Option<WhiteboardNodeKind> {
        match self {
            Tool::Sticky => Some(WhiteboardNodeKind::Sticky),
            Tool::Rectangle => Some(WhiteboardNodeKind::Rectangle),
            Tool::Ellipse => Some(WhiteboardNodeKind::Ellipse),
            Tool::Text => Some(WhiteboardNodeKind::Text),
            Tool::Frame => Some(WhiteboardNodeKind::Frame),
            Tool::Select
            | Tool::Hand
            | Tool::Connector
            | Tool::Pen
            | Tool::Image
            | Tool::Highlighter
            | Tool::Eraser => None,
        }
    }
}

#[derive(Debug, Clone)]
struct NodeDrag {
    id: String,
    pointer: Pos2,
    origin: Pos2,
}

#[derive(Debug, Clone)]
struct PanDrag {
    pointer: Pos2,
    origin: Vec2,
}

#[derive(Debug, Clone)]
struct ResizeDrag {
    id: String,
    pointer: Pos2,
    origin: Vec2,
}

#[derive(Default)]
pub struct WhiteboardsPage {
    create_open: bool,
    create_name: String,
    create_focus: bool,
    delete: Option<String>,
    error: Option<String>,
    board: Option<Whiteboard>,
    tool: Tool,
    selected: Option<String>,
    color: String,
    pan: Vec2,
    zoom: f32,
    node_drag: Option<NodeDrag>,
    pan_drag: Option<PanDrag>,
    resize_drag: Option<ResizeDrag>,
    pending_connection: Option<String>,
    history: Vec<Whiteboard>,
    history_index: usize,
    history_board: Option<String>,
    editing: Option<String>,
    edit_text: String,
    edit_focus: bool,
    rename_focus: bool,
    stroke_draft: Vec<Pos2>,
    layers_open: bool,
    textures: std::collections::HashMap<String, Option<egui::TextureHandle>>,
}

impl WhiteboardsPage {
    pub fn new() -> Self {
        Self {
            color: DEFAULT_STICKY.to_owned(),
            zoom: 1.0,
            pan: egui::vec2(80.0, 80.0),
            ..Default::default()
        }
    }

    pub fn close_board(&mut self) {
        self.board = None;
        self.selected = None;
        self.editing = None;
        self.node_drag = None;
        self.pan_drag = None;
    }

    /// Opens the New whiteboard modal, for example from the command palette.
    pub fn open_create(&mut self) {
        self.create_open = true;
        self.create_name.clear();
        self.create_focus = true;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        if self.board.is_some() {
            self.show_editor(ui, tokens, engine, toast);
        } else {
            self.show_hub(ui, tokens, engine, toast);
        }
    }

    pub fn open_board(&mut self, engine: &Engine, id: &str) {
        if let Some(board) = engine.whiteboard(id).cloned() {
            self.reset_history(&board);
            self.board = Some(board);
            self.pan = egui::vec2(80.0, 80.0);
            self.zoom = 1.0;
            self.tool = Tool::Select;
            self.selected = None;
            self.editing = None;
            self.node_drag = None;
            self.pan_drag = None;
            self.resize_drag = None;
            self.pending_connection = None;
            self.color = DEFAULT_STICKY.to_owned();
        }
    }

    fn reset_history(&mut self, board: &Whiteboard) {
        self.history = vec![board.clone()];
        self.history_index = 0;
        self.history_board = Some(board.id.clone());
    }

    fn record_history(&mut self, board: &Whiteboard) {
        if self.history_board.as_deref() != Some(board.id.as_str()) {
            self.reset_history(board);
            return;
        }
        if self
            .history
            .get(self.history_index)
            .is_some_and(|snapshot| snapshot == board)
        {
            return;
        }
        if self.history_index + 1 < self.history.len() {
            self.history.truncate(self.history_index + 1);
        }
        self.history.push(board.clone());
        if self.history.len() > 50 {
            self.history.remove(0);
        }
        self.history_index = self.history.len() - 1;
    }

    fn undo_history(&mut self) -> Option<Whiteboard> {
        if self.history_index == 0 {
            return None;
        }
        self.history_index -= 1;
        self.history.get(self.history_index).cloned()
    }

    fn redo_history(&mut self) -> Option<Whiteboard> {
        if self.history_index + 1 >= self.history.len() {
            return None;
        }
        self.history_index += 1;
        self.history.get(self.history_index).cloned()
    }

    fn can_undo(&self) -> bool {
        self.history_index > 0
    }

    fn can_redo(&self) -> bool {
        self.history_index + 1 < self.history.len()
    }

    fn commit(&self, engine: &mut Engine, toast: &mut ToastState, board: &Whiteboard) {
        if let Err(err) = engine.execute(Command::UpdateWhiteboard {
            board: board.clone(),
        }) {
            toast.error(format!("Could not save whiteboard: {err}"));
        }
    }

    // ---------------------------------------------------------------- hub

    fn show_hub(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let mut boards = engine.whiteboards().to_vec();
        boards.sort_by_key(|board| Reverse(board.updated_at));

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Whiteboards")
                        .font(fonts::semibold(20.0))
                        .color(tokens.text),
                );
                ui.label(
                    RichText::new("Sketch, map, and plan on an infinite canvas.")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, tokens, "New whiteboard", ButtonStyle::Primary, false)
                    .clicked()
                {
                    self.open_create();
                    self.error = None;
                }
            });
        });
        ui.add_space(SPACE_3);

        if let Some(id) = self.delete.clone() {
            if let Some(board) = engine.whiteboards().iter().find(|board| board.id == id) {
                let name = board.name.clone();
                let mut cancel = false;
                let mut confirm = false;
                Frame::NONE
                    .fill(tokens.danger_soft)
                    .stroke(Stroke::new(1.0, tokens.danger_border))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("Delete {name}?"))
                                .font(fonts::semibold(12.5))
                                .color(tokens.text),
                        );
                        ui.label(
                            RichText::new("This removes every note and shape on the board.")
                                .font(fonts::regular(11.0))
                                .color(tokens.text_muted),
                        );
                        ui.add_space(SPACE_2);
                        ui.horizontal(|ui| {
                            if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false)
                                .clicked()
                            {
                                cancel = true;
                            }
                            if widgets::button(ui, tokens, "Delete", ButtonStyle::Danger, false)
                                .clicked()
                            {
                                confirm = true;
                            }
                        });
                    });
                ui.add_space(SPACE_3);
                if cancel {
                    self.delete = None;
                }
                if confirm {
                    match engine.execute(Command::DeleteWhiteboard { id: id.clone() }) {
                        Ok(_) => {
                            self.delete = None;
                            toast.success("Whiteboard deleted");
                        }
                        Err(err) => {
                            self.delete = None;
                            toast.error(format!("Could not delete whiteboard: {err}"));
                        }
                    }
                    boards.retain(|board| board.id != id);
                }
            } else {
                self.delete = None;
            }
        }

        if boards.is_empty() {
            self.empty_hub(ui, tokens);
        } else {
            let gap = SPACE_3;
            let columns = (((ui.available_width() + gap) / 268.0).floor() as usize).clamp(1, 4);
            let card_width =
                ((ui.available_width() - gap * (columns as f32 - 1.0)) / columns as f32).max(220.0);
            let mut open_id = None;
            let mut delete_id = None;
            egui::ScrollArea::vertical()
                .id_salt("whiteboards-hub")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for row in boards.chunks(columns) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for board in row {
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(card_width, 176.0),
                                    Sense::click(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        format!("Open {}", board.name),
                                    )
                                });
                                let hovered = response.hovered();
                                let border = if hovered {
                                    tokens.border_strong
                                } else {
                                    tokens.border
                                };
                                ui.painter().rect(
                                    rect,
                                    CornerRadius::same(RADIUS_LG),
                                    if hovered {
                                        tokens.panel_hover
                                    } else {
                                        tokens.card
                                    },
                                    Stroke::new(1.0, border),
                                    StrokeKind::Inside,
                                );
                                paint_board_preview(ui, tokens, board, rect);
                                let text_rect = Rect::from_min_max(
                                    egui::pos2(rect.left() + 14.0, rect.bottom() - 42.0),
                                    egui::pos2(rect.right() - 40.0, rect.bottom() - 10.0),
                                );
                                ui.painter().text(
                                    egui::pos2(text_rect.left(), text_rect.top()),
                                    Align2::LEFT_TOP,
                                    &board.name,
                                    fonts::medium(13.0),
                                    tokens.text,
                                );
                                let meta = match board.nodes.len() {
                                    0 => "Empty board".to_owned(),
                                    1 => "1 item".to_owned(),
                                    count => format!("{count} items"),
                                };
                                ui.painter().text(
                                    egui::pos2(text_rect.left(), text_rect.top() + 20.0),
                                    Align2::LEFT_TOP,
                                    format!("{meta} · {}", board.updated_at.format("%b %d")),
                                    fonts::regular(10.5),
                                    tokens.text_faint,
                                );
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(rect.shrink2(egui::vec2(6.0, 6.0)))
                                        .layout(Layout::right_to_left(egui::Align::Min)),
                                );
                                if widgets::icon_button_sized(
                                    &mut child,
                                    tokens,
                                    Icon::Trash,
                                    &format!("Delete {}", board.name),
                                    false,
                                    26.0,
                                )
                                .clicked()
                                {
                                    delete_id = Some(board.id.clone());
                                }
                                if response.clicked() && delete_id.is_none() {
                                    open_id = Some(board.id.clone());
                                }
                            }
                        });
                        ui.add_space(gap);
                    }
                });
            if let Some(id) = delete_id {
                self.delete = Some(id);
            }
            if let Some(id) = open_id {
                self.open_board(engine, &id);
            }
        }

        self.show_create_modal(ui, tokens, engine);
    }

    fn empty_hub(&self, ui: &mut Ui, tokens: &Tokens) {
        ui.add_space(48.0);
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), Sense::hover());
            ui.painter().rect(
                rect,
                CornerRadius::same(RADIUS_LG),
                tokens.panel_alt,
                Stroke::new(1.0, tokens.border),
                StrokeKind::Inside,
            );
            widgets::paint_icon(
                ui.painter(),
                Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0)),
                Icon::Board,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            ui.add_space(SPACE_3);
            ui.label(
                RichText::new("No whiteboards yet")
                    .font(fonts::semibold(15.0))
                    .color(tokens.text),
            );
            ui.label(
                RichText::new("Start with sticky notes, shapes, and text on an endless canvas.")
                    .font(fonts::regular(12.0))
                    .color(tokens.text_muted),
            );
        });
    }

    fn show_create_modal(&mut self, ui: &mut Ui, tokens: &Tokens, engine: &mut Engine) {
        if !self.create_open {
            return;
        }
        let mut close = false;
        let mut create = false;
        let modal = Modal::new(Id::unique("whiteboard-create"))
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
                Modal::default_area(Id::unique("whiteboard-create"))
                    .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)),
            );
        modal.show(ui.ctx(), |ui| {
            ui.set_width(360.0);
            ui.label(
                RichText::new("New whiteboard")
                    .font(fonts::semibold(17.0))
                    .color(tokens.text),
            );
            ui.add_space(SPACE_3);
            ui.label(
                RichText::new("Name")
                    .font(fonts::medium(11.0))
                    .color(tokens.text_muted),
            );
            let response = ui.add(
                TextEdit::singleline(&mut self.create_name)
                    .font(fonts::regular(13.0))
                    .hint_text("Sprint planning")
                    .margin(Margin::symmetric(10, 8))
                    .desired_width(f32::INFINITY)
                    .id_salt("whiteboard-create-name"),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Whiteboard name")
            });
            if self.create_focus {
                response.request_focus();
                self.create_focus = false;
            }
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                create = true;
            }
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
                if widgets::button(ui, tokens, "Create", ButtonStyle::Primary, false).clicked() {
                    create = true;
                }
                if widgets::button(ui, tokens, "Cancel", ButtonStyle::Ghost, false).clicked() {
                    close = true;
                }
            });
        });
        if create {
            match engine.execute(Command::CreateWhiteboard {
                name: self.create_name.clone(),
            }) {
                Ok(outcome) => {
                    if let Some(id) = outcome.whiteboard {
                        self.create_open = false;
                        self.create_name.clear();
                        self.error = None;
                        self.open_board(engine, &id);
                    }
                }
                Err(err) => self.error = Some(err.to_string()),
            }
        } else if close {
            self.create_open = false;
            self.error = None;
        }
    }

    // ------------------------------------------------------------- editor

    fn show_editor(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &mut Engine,
        toast: &mut ToastState,
    ) {
        let Some(mut board) = self.board.clone() else {
            return;
        };
        let mut back = false;
        let mut save = false;
        let mut background_change = None;
        let mut zoom_by = 0.0f32;
        let mut reset_view = false;
        let mut share = false;
        let mut undo = false;
        let mut redo = false;

        ui.add_space(2.0);
        let header_height = 46.0;
        let (header, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), header_height),
            Sense::hover(),
        );
        ui.painter().hline(
            header.x_range(),
            header.bottom() - 0.5,
            Stroke::new(1.0, tokens.border),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(header.shrink2(egui::vec2(0.0, 4.0)))
                .layout(Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.add_space(2.0);
                if widgets::icon_button(ui, tokens, Icon::ArrowLeft, "Back to Whiteboards", false)
                    .clicked()
                {
                    back = true;
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Whiteboards")
                        .font(fonts::medium(12.0))
                        .color(tokens.text_faint),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("/")
                        .font(fonts::regular(12.0))
                        .color(tokens.text_faint),
                );
                ui.add_space(6.0);
                let name = ui.add(
                    TextEdit::singleline(&mut board.name)
                        .font(fonts::semibold(14.0))
                        .text_color(tokens.text)
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(340.0)
                        .id_salt("whiteboard-name"),
                );
                name.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Whiteboard name")
                });
                if self.rename_focus {
                    name.request_focus();
                    self.rename_focus = false;
                }
                if name.changed() {
                    save = true;
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Saved")
                        .font(fonts::regular(10.5))
                        .color(tokens.text_faint),
                );
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(2.0);
                    if widgets::button(ui, tokens, "Share", ButtonStyle::Ghost, false).clicked() {
                        share = true;
                    }
                    ui.add_space(6.0);
                    if widgets::icon_button_sized(
                        ui,
                        tokens,
                        Icon::Grid,
                        "Canvas background",
                        false,
                        28.0,
                    )
                    .clicked()
                    {
                        background_change = Some(match board.background.as_str() {
                            "dots" => "grid",
                            "grid" => "plain",
                            _ => "dots",
                        });
                    }
                    ui.add_space(4.0);
                    if small_pill(ui, tokens, "+", "Zoom in").clicked() {
                        zoom_by = 0.2;
                    }
                    let zoom_label = format!("{}%", (self.zoom * 100.0).round() as i32);
                    ui.label(
                        RichText::new(zoom_label)
                            .font(fonts::medium(11.0))
                            .color(tokens.text_muted),
                    );
                    if small_pill(ui, tokens, "−", "Zoom out").clicked() {
                        zoom_by = -0.2;
                    }
                    if widgets::icon_button_sized(
                        ui,
                        tokens,
                        Icon::Maximize,
                        "Reset view",
                        false,
                        28.0,
                    )
                    .clicked()
                    {
                        reset_view = true;
                    }
                    ui.add_space(8.0);
                    ui.add_enabled_ui(self.can_redo() && self.editing.is_none(), |ui| {
                        if widgets::icon_button_sized(ui, tokens, Icon::Redo, "Redo", false, 28.0)
                            .clicked()
                        {
                            redo = true;
                        }
                    });
                    ui.add_enabled_ui(self.can_undo() && self.editing.is_none(), |ui| {
                        if widgets::icon_button_sized(ui, tokens, Icon::Undo, "Undo", false, 28.0)
                            .clicked()
                        {
                            undo = true;
                        }
                    });
                });
            },
        );

        if let Some(background) = background_change {
            board.background = background.to_owned();
            self.record_history(&board);
            save = true;
            self.pan = egui::vec2(80.0, 80.0);
            self.zoom = 1.0;
        }
        if zoom_by != 0.0 {
            self.zoom_at(zoom_by);
        }
        if reset_view {
            self.pan = egui::vec2(80.0, 80.0);
            self.zoom = 1.0;
        }
        if share {
            toast.info("Sharing whiteboards isn't part of Maham yet");
        }

        if self.editing.is_none() && !ui.ctx().egui_wants_keyboard_input() {
            let (undo_key, redo_key) = ui.input(|input| {
                let command = input.modifiers.command || input.modifiers.ctrl;
                let z = input.key_pressed(egui::Key::Z);
                let y = input.key_pressed(egui::Key::Y);
                (
                    command && z && !input.modifiers.shift,
                    command && ((z && input.modifiers.shift) || y),
                )
            });
            undo |= undo_key;
            redo |= redo_key;
        }
        if undo || redo {
            let restored = if undo {
                self.undo_history()
            } else {
                self.redo_history()
            };
            if let Some(restored) = restored {
                board = restored;
                if self
                    .selected
                    .as_ref()
                    .is_some_and(|id| !board.nodes.iter().any(|node| &node.id == id))
                {
                    self.selected = None;
                }
                self.editing = None;
                save = true;
            }
        }

        ui.add_space(6.0);
        let canvas_rect = ui.available_rect_before_wrap();
        if canvas_rect.width() > 10.0 && canvas_rect.height() > 10.0 {
            self.show_canvas(ui, tokens, engine, &mut board, canvas_rect, &mut save);
            self.show_minimap(ui, tokens, &board, canvas_rect);
        }

        if back {
            if save {
                self.commit(engine, toast, &board);
            }
            self.board = None;
            self.selected = None;
            self.editing = None;
            return;
        }
        if save {
            self.commit(engine, toast, &board);
        }
        self.board = Some(board);
    }

    fn show_canvas(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        engine: &Engine,
        board: &mut Whiteboard,
        canvas: Rect,
        save: &mut bool,
    ) {
        let painter = ui.painter().clone();
        painter.rect_filled(canvas, CornerRadius::ZERO, board_canvas_color(tokens));
        paint_canvas_background(&painter, tokens, board, canvas, self.pan, self.zoom);

        let canvas_response = ui.interact(
            canvas,
            Id::unique(("whiteboard-canvas", board.id.clone())),
            Sense::click_and_drag(),
        );
        canvas_response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Whiteboard canvas")
        });
        let pointer = ui.input(|input| input.pointer.interact_pos());

        // Floating tool rail.
        let toolbar = Rect::from_min_size(
            egui::pos2(canvas.left() + 14.0, canvas.top() + 14.0),
            egui::vec2(42.0, 12.0 * 40.0 + 8.0),
        );
        let mut chosen_tool = None;
        painter.rect(
            toolbar,
            CornerRadius::same(RADIUS_LG),
            tokens.card,
            Stroke::new(1.0, tokens.border),
            StrokeKind::Inside,
        );
        for (index, tool) in [
            Tool::Select,
            Tool::Hand,
            Tool::Sticky,
            Tool::Rectangle,
            Tool::Ellipse,
            Tool::Text,
            Tool::Connector,
            Tool::Pen,
            Tool::Frame,
            Tool::Image,
            Tool::Highlighter,
            Tool::Eraser,
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::from_min_size(
                egui::pos2(
                    toolbar.left() + 5.0,
                    toolbar.top() + 4.0 + index as f32 * 40.0,
                ),
                egui::vec2(32.0, 32.0),
            );
            let response = ui.interact(
                rect,
                Id::unique(("whiteboard-tool", board.id.clone(), index)),
                Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::Button,
                    true,
                    self.tool == tool,
                    tool.label(),
                )
            });
            if response.clicked() {
                chosen_tool = Some(tool);
            }
            if response.hovered() {
                painter.rect_filled(rect, CornerRadius::same(RADIUS_MD), tokens.panel_hover);
            }
            if self.tool == tool {
                painter.rect_filled(rect, CornerRadius::same(RADIUS_MD), tokens.accent_soft);
            }
            widgets::paint_icon(
                &painter,
                Rect::from_center_size(rect.center(), egui::vec2(16.0, 16.0)),
                tool.icon(),
                if self.tool == tool {
                    tokens.accent
                } else {
                    tokens.text_muted
                },
                Color32::TRANSPARENT,
            );
            response.on_hover_text(tool.label());
        }
        if let Some(tool) = chosen_tool {
            self.tool = tool;
            if tool != Tool::Connector {
                self.pending_connection = None;
            }
            if let Some(kind) = tool.node_kind() {
                self.color = default_color(kind).to_owned();
            }
            self.editing = None;
        }

        // Layers panel toggle (top-right of the canvas).
        {
            let layers_rect = Rect::from_min_size(
                egui::pos2(canvas.right() - 48.0, canvas.top() + 14.0),
                egui::vec2(34.0, 34.0),
            );
            let layers_btn = ui.interact(
                layers_rect,
                Id::unique(("whiteboard-layers-btn", board.id.clone())),
                Sense::click(),
            );
            layers_btn
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Layers"));
            painter.rect_filled(
                layers_rect,
                CornerRadius::same(RADIUS_LG),
                if self.layers_open {
                    tokens.accent_soft
                } else {
                    tokens.card
                },
            );
            painter.rect_stroke(
                layers_rect,
                CornerRadius::same(RADIUS_LG),
                Stroke::new(1.0, tokens.border),
                egui::StrokeKind::Inside,
            );
            widgets::paint_icon(
                &painter,
                Rect::from_center_size(layers_rect.center(), egui::vec2(16.0, 16.0)),
                Icon::Layers,
                tokens.text_muted,
                Color32::TRANSPARENT,
            );
            if layers_btn.clicked() {
                self.layers_open = !self.layers_open;
            }
        }
        if self.layers_open {
            let mut reorder: Option<(usize, isize)> = None;
            let mut align_mode: Option<&'static str> = None;
            let mut select: Option<String> = None;
            let mut lock_toggle: Option<(String, bool)> = None;
            egui::Area::new(Id::unique(("whiteboard-layers", board.id.clone())))
                .order(egui::Order::Foreground)
                .fixed_pos(egui::pos2(canvas.right() - 252.0, canvas.top() + 56.0))
                .show(ui.ctx(), |ui| {
                    Frame::NONE
                        .fill(tokens.card)
                        .stroke(Stroke::new(1.0, tokens.border))
                        .corner_radius(CornerRadius::same(RADIUS_LG))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(228.0);
                            ui.label(
                                RichText::new("Layers")
                                    .font(fonts::semibold(12.5))
                                    .color(tokens.text),
                            );
                            ui.add_space(4.0);
                            if board.nodes.is_empty() {
                                ui.label(
                                    RichText::new("No elements yet.")
                                        .font(fonts::regular(11.0))
                                        .color(tokens.text_faint),
                                );
                            }
                            for (index, node) in board.nodes.iter().enumerate().rev() {
                                ui.horizontal(|ui| {
                                    let snippet: String = node
                                        .text
                                        .lines()
                                        .next()
                                        .unwrap_or("")
                                        .chars()
                                        .take(18)
                                        .collect();
                                    let label = if snippet.is_empty() {
                                        node.kind.label().to_owned()
                                    } else {
                                        format!("{}: {snippet}", node.kind.label())
                                    };
                                    let is_selected =
                                        self.selected.as_deref() == Some(node.id.as_str());
                                    if ui.selectable_label(is_selected, label).clicked() {
                                        select = Some(node.id.clone());
                                    }
                                    if ui
                                        .small_button("↑")
                                        .on_hover_text("Bring forward")
                                        .clicked()
                                        && index + 1 < board.nodes.len()
                                    {
                                        reorder = Some((index, 1));
                                    }
                                    if ui
                                        .small_button("↓")
                                        .on_hover_text("Send backward")
                                        .clicked()
                                        && index > 0
                                    {
                                        reorder = Some((index, -1));
                                    }
                                    if ui
                                        .small_button(if node.locked { "Unlock" } else { "Lock" })
                                        .on_hover_text("Toggle locked")
                                        .clicked()
                                    {
                                        lock_toggle = Some((node.id.clone(), !node.locked));
                                    }
                                });
                            }
                            if self.selected.is_some() {
                                ui.separator();
                                ui.label(
                                    RichText::new("Align selected")
                                        .font(fonts::medium(11.0))
                                        .color(tokens.text_muted),
                                );
                                ui.horizontal(|ui| {
                                    for (label, mode) in [
                                        ("Left", "left"),
                                        ("Center", "center"),
                                        ("Right", "right"),
                                        ("Top", "top"),
                                        ("Middle", "middle"),
                                        ("Bottom", "bottom"),
                                    ] {
                                        if ui.small_button(label).clicked() {
                                            align_mode = Some(mode);
                                        }
                                    }
                                });
                            }
                        });
                });
            if let Some(id) = select {
                self.selected = Some(id);
            }
            if let Some((index, direction)) = reorder {
                let target =
                    (index as isize + direction).clamp(0, board.nodes.len() as isize - 1) as usize;
                if target != index {
                    board.nodes.swap(index, target);
                    self.record_history(board);
                    *save = true;
                }
            }
            if let Some((id, locked)) = lock_toggle {
                if let Some(node) = board.nodes.iter_mut().find(|node| node.id == id) {
                    node.locked = locked;
                    self.record_history(board);
                    *save = true;
                }
            }
            if let Some(mode) = align_mode {
                if let Some(selected_id) = self.selected.clone() {
                    let min_x = board
                        .nodes
                        .iter()
                        .map(|n| n.x)
                        .fold(f32::INFINITY, f32::min);
                    let min_y = board
                        .nodes
                        .iter()
                        .map(|n| n.y)
                        .fold(f32::INFINITY, f32::min);
                    let max_x = board
                        .nodes
                        .iter()
                        .map(|n| n.x + n.w)
                        .fold(f32::NEG_INFINITY, f32::max);
                    let max_y = board
                        .nodes
                        .iter()
                        .map(|n| n.y + n.h)
                        .fold(f32::NEG_INFINITY, f32::max);
                    if let Some(node) = board.nodes.iter_mut().find(|node| node.id == selected_id) {
                        match mode {
                            "left" => node.x = min_x,
                            "center" => node.x = (min_x + max_x - node.w) / 2.0,
                            "right" => node.x = max_x - node.w,
                            "top" => node.y = min_y,
                            "middle" => node.y = (min_y + max_y - node.h) / 2.0,
                            "bottom" => node.y = max_y - node.h,
                            _ => {}
                        }
                        self.record_history(board);
                        *save = true;
                    }
                }
            }
        }

        // Color palette for the current tool or selection.
        let palette_visible = self.selected.is_some() || self.tool.node_kind().is_some();
        let palette = if palette_visible {
            Rect::from_center_size(
                egui::pos2(canvas.center().x, canvas.bottom() - 34.0),
                egui::vec2(NODE_COLORS.len() as f32 * 34.0 + 20.0, 40.0),
            )
        } else {
            Rect::NOTHING
        };
        let mut chosen_color = None;
        if palette_visible {
            painter.rect(
                palette,
                CornerRadius::same(RADIUS_LG),
                tokens.card,
                Stroke::new(1.0, tokens.border),
                StrokeKind::Inside,
            );
            for (index, hex) in NODE_COLORS.iter().enumerate() {
                let center = egui::pos2(
                    palette.left() + 19.0 + index as f32 * 34.0,
                    palette.center().y,
                );
                let rect = Rect::from_center_size(center, egui::vec2(24.0, 24.0));
                let response = ui.interact(
                    rect,
                    Id::unique(("whiteboard-color", board.id.clone(), index)),
                    Sense::click(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::Button,
                        true,
                        self.color.eq_ignore_ascii_case(hex),
                        format!("Colour {hex}"),
                    )
                });
                let color = crate::theme::parse_color(hex).unwrap_or(tokens.text_muted);
                if self.color.eq_ignore_ascii_case(hex) {
                    painter.circle_stroke(center, 13.0, Stroke::new(2.0, tokens.text));
                }
                painter.circle_filled(center, 10.0, color);
                if response.clicked() {
                    chosen_color = Some(*hex);
                }
            }
        }
        if let Some(hex) = chosen_color {
            self.color = hex.to_owned();
            if let Some(id) = &self.selected {
                if let Some(node) = board.nodes.iter_mut().find(|node| &node.id == id) {
                    if !node.color.eq_ignore_ascii_case(hex) {
                        node.color = hex.to_owned();
                        self.record_history(board);
                        *save = true;
                    }
                }
            }
        }

        let pointer_over_ui =
            pointer.is_some_and(|pos| toolbar.contains(pos) || palette.contains(pos));
        let world_pointer = pointer.map(|pos| self.screen_to_world(pos, canvas));
        let hit = pointer.and_then(|pos| {
            if pointer_over_ui {
                return None;
            }
            board
                .nodes
                .iter()
                .rev()
                .find(|node| self.node_screen_rect(node, canvas).contains(pos))
                .cloned()
        });
        if self.tool == Tool::Select {
            if let (Some(pos), Some(id)) = (pointer, &self.selected) {
                if let Some(node) = board.nodes.iter().find(|node| &node.id == id) {
                    if pos.distance(self.node_screen_rect(node, canvas).right_bottom()) <= 12.0 {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                    }
                }
            }
        }

        if ui.rect_contains_pointer(canvas) && !pointer_over_ui {
            let scroll = ui.input(|input| input.smooth_scroll_delta);
            if scroll != egui::Vec2::ZERO {
                if ui.input(|input| input.modifiers.command || input.modifiers.ctrl) {
                    if let Some(pos) = pointer {
                        let factor = (scroll.y * 0.0015).exp();
                        self.zoom_around(pos, canvas, factor);
                    }
                } else {
                    self.pan += scroll;
                }
            }
        }

        // Toolbar and colors sit above the canvas; handle canvas input last.
        if !pointer_over_ui {
            if canvas_response.clicked() {
                if self.tool == Tool::Connector {
                    if let Some(node) = hit.as_ref() {
                        if let Some(from) = self.pending_connection.take() {
                            let duplicate = board
                                .edges
                                .iter()
                                .any(|edge| edge.from == from && edge.to == node.id);
                            if from != node.id && !duplicate {
                                let id = next_edge_id(board);
                                board
                                    .edges
                                    .push(WhiteboardEdge::new(id, from, node.id.clone()));
                                self.record_history(board);
                                *save = true;
                            }
                        } else {
                            self.pending_connection = Some(node.id.clone());
                            self.selected = Some(node.id.clone());
                        }
                    } else {
                        self.pending_connection = None;
                    }
                } else if self.tool == Tool::Eraser {
                    if let Some(node) = hit.as_ref() {
                        let id = node.id.clone();
                        board.nodes.retain(|candidate| candidate.id != id);
                        board.edges.retain(|edge| edge.from != id && edge.to != id);
                        self.record_history(board);
                        *save = true;
                        if self.selected.as_deref() == Some(id.as_str()) {
                            self.selected = None;
                        }
                    }
                } else if self.tool == Tool::Image {
                    if let Some(world) = world_pointer {
                        let id = next_node_id(board);
                        let mut node = WhiteboardNode::new(
                            id.clone(),
                            WhiteboardNodeKind::Image,
                            world.x - 120.0,
                            world.y - 80.0,
                            240.0,
                            160.0,
                        );
                        node.color = self.color.clone();
                        board.nodes.push(node);
                        self.record_history(board);
                        self.selected = Some(id.clone());
                        self.editing = Some(id.clone());
                        self.edit_text = String::new();
                        self.edit_focus = true;
                        *save = true;
                    }
                } else if let (Some(tool), Some(world)) = (self.tool.node_kind(), world_pointer) {
                    let (w, h) = default_size(tool);
                    let id = next_node_id(board);
                    let mut node = WhiteboardNode::new(
                        id.clone(),
                        tool,
                        world.x - w / 2.0,
                        world.y - h / 2.0,
                        w,
                        h,
                    );
                    node.color = if tool == WhiteboardNodeKind::Text {
                        DEFAULT_TEXT.to_owned()
                    } else {
                        self.color.clone()
                    };
                    if tool == WhiteboardNodeKind::Text {
                        node.text = "Text".to_owned();
                    }
                    board.nodes.push(node);
                    self.record_history(board);
                    self.selected = Some(id);
                    self.tool = Tool::Select;
                    *save = true;
                } else if self.tool == Tool::Select {
                    self.selected = hit.as_ref().map(|node| node.id.clone());
                }
            }
            if canvas_response.double_clicked() {
                if let Some(node) = hit.as_ref().filter(|node| !node.locked) {
                    self.selected = Some(node.id.clone());
                    self.editing = Some(node.id.clone());
                    self.edit_text = node.text.clone();
                    self.edit_focus = true;
                }
            }
            if canvas_response.drag_started() {
                let middle = ui.input(|input| input.pointer.button_down(PointerButton::Middle));
                if self.tool == Tool::Hand || middle {
                    if let Some(pos) = pointer {
                        self.pan_drag = Some(PanDrag {
                            pointer: pos,
                            origin: self.pan,
                        });
                    }
                } else if matches!(self.tool, Tool::Pen | Tool::Highlighter) {
                    if let Some(pos) = pointer {
                        self.stroke_draft = vec![self.screen_to_world(pos, canvas)];
                    }
                } else if self.tool == Tool::Select {
                    let resize_handle = self
                        .selected
                        .as_ref()
                        .and_then(|id| board.nodes.iter().find(|node| &node.id == id))
                        .zip(pointer)
                        .filter(|(node, pos)| {
                            !node.locked
                                && pos.distance(self.node_screen_rect(node, canvas).right_bottom())
                                    <= 12.0
                        })
                        .map(|(node, pos)| (node.clone(), pos));
                    if let Some((node, pos)) = resize_handle {
                        self.resize_drag = Some(ResizeDrag {
                            id: node.id.clone(),
                            pointer: pos,
                            origin: egui::vec2(node.w, node.h),
                        });
                        self.node_drag = None;
                    } else if let (Some(node), Some(pos)) = (hit.as_ref(), pointer) {
                        self.selected = Some(node.id.clone());
                        if !node.locked {
                            self.node_drag = Some(NodeDrag {
                                id: node.id.clone(),
                                pointer: pos,
                                origin: egui::pos2(node.x, node.y),
                            });
                        }
                    } else {
                        self.selected = None;
                    }
                }
            }
            if canvas_response.dragged() {
                if let Some(resize) = &self.resize_drag {
                    if let Some(pos) = pointer {
                        let offset = (pos - resize.pointer) / self.zoom;
                        if let Some(node) = board.nodes.iter_mut().find(|node| node.id == resize.id)
                        {
                            node.w = (resize.origin.x + offset.x).clamp(60.0, 4000.0);
                            node.h = (resize.origin.y + offset.y).clamp(40.0, 4000.0);
                        }
                    }
                } else if let Some(pan) = &mut self.pan_drag {
                    if let Some(pos) = pointer {
                        self.pan = pan.origin + (pos - pan.pointer);
                    }
                } else if let Some(drag) = &self.node_drag {
                    if let Some(pos) = pointer {
                        let offset = (pos - drag.pointer) / self.zoom;
                        if let Some(node) = board.nodes.iter_mut().find(|node| node.id == drag.id) {
                            node.x = drag.origin.x + offset.x;
                            node.y = drag.origin.y + offset.y;
                        }
                    }
                }
            }
            if canvas_response.dragged() && matches!(self.tool, Tool::Pen | Tool::Highlighter) {
                if let Some(pos) = pointer {
                    let world = self.screen_to_world(pos, canvas);
                    let too_close = self
                        .stroke_draft
                        .last()
                        .is_some_and(|last| (world - *last).length() < 2.0 / self.zoom);
                    if !too_close {
                        self.stroke_draft.push(world);
                    }
                }
            }
            if canvas_response.drag_stopped() {
                if matches!(self.tool, Tool::Pen | Tool::Highlighter)
                    && self.stroke_draft.len() >= 2
                {
                    let points = std::mem::take(&mut self.stroke_draft);
                    let min_x = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
                    let min_y = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
                    let max_x = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
                    let max_y = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
                    let id = next_node_id(board);
                    let mut node = WhiteboardNode::new(
                        id.clone(),
                        WhiteboardNodeKind::Stroke,
                        min_x,
                        min_y,
                        (max_x - min_x).max(1.0),
                        (max_y - min_y).max(1.0),
                    );
                    node.color = self.color.clone();
                    node.stroke_width = if self.tool == Tool::Highlighter {
                        Some(9.0)
                    } else {
                        None
                    };
                    node.text = points
                        .iter()
                        .map(|p| format!("{:.1},{:.1}", p.x - min_x, p.y - min_y))
                        .collect::<Vec<_>>()
                        .join(";");
                    board.nodes.push(node);
                    self.record_history(board);
                    self.selected = Some(id);
                    *save = true;
                }
                self.stroke_draft.clear();
                if self.resize_drag.take().is_some() {
                    self.record_history(board);
                    *save = true;
                }
                if self.node_drag.take().is_some() {
                    self.record_history(board);
                    *save = true;
                }
                self.pan_drag = None;
            }
        }

        // Connectors are painted beneath the nodes so arrowheads meet edges.
        for edge in &board.edges {
            let Some(from) = board.nodes.iter().find(|node| node.id == edge.from) else {
                continue;
            };
            let Some(to) = board.nodes.iter().find(|node| node.id == edge.to) else {
                continue;
            };
            let from_rect = self.node_screen_rect(from, canvas);
            let to_rect = self.node_screen_rect(to, canvas);
            let start = from_rect.center();
            let end = rect_edge_point(to_rect, start);
            painter.line_segment([start, end], Stroke::new(1.6, tokens.text_muted));
            paint_arrow_head(&painter, start, end, tokens.text_muted);
        }
        if let (Some(from_id), Some(pointer)) = (&self.pending_connection, pointer) {
            if let Some(from) = board.nodes.iter().find(|node| &node.id == from_id) {
                let start = self.node_screen_rect(from, canvas).center();
                painter.line_segment([start, pointer], Stroke::new(1.6, tokens.accent));
                paint_arrow_head(&painter, start, pointer, tokens.accent);
            }
        }

        // Draw nodes.
        for node in &board.nodes {
            let rect = self.node_screen_rect(node, canvas);
            if !canvas.intersects(rect) {
                continue;
            }
            let node_response = ui.interact(
                rect,
                Id::unique(("whiteboard-node", board.id.clone(), node.id.clone())),
                Sense::hover(),
            );
            node_response.widget_info(|| {
                let text = node.text.trim();
                let label = if text.is_empty() {
                    node.kind.label().to_owned()
                } else {
                    format!("{}: {text}", node.kind.label())
                };
                egui::WidgetInfo::labeled(egui::Role::Button, true, label)
            });
            let selected = self.selected.as_deref() == Some(node.id.as_str());
            if selected {
                let handle_rect =
                    Rect::from_center_size(rect.right_bottom(), egui::vec2(18.0, 18.0));
                let handle = ui.interact(
                    handle_rect,
                    Id::unique(("whiteboard-resize", board.id.clone(), node.id.clone())),
                    Sense::hover(),
                );
                handle.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Resize item")
                });
            }
            if node.kind == WhiteboardNodeKind::Image && !node.text.trim().is_empty() {
                let path = node.text.trim().to_owned();
                let texture = self
                    .textures
                    .entry(path.clone())
                    .or_insert_with(|| {
                        engine
                            .read_asset(&path)
                            .ok()
                            .and_then(|bytes| image::load_from_memory(&bytes).ok())
                            .map(|img| {
                                let rgba = img.to_rgba8();
                                ui.ctx().load_texture(
                                    path.clone(),
                                    egui::ColorImage::from_rgba_unmultiplied(
                                        [rgba.width() as usize, rgba.height() as usize],
                                        rgba.as_raw(),
                                    ),
                                    egui::TextureOptions::LINEAR,
                                )
                            })
                    })
                    .clone();
                if let Some(texture) = texture {
                    painter.image(
                        texture.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
            paint_node(
                &painter,
                tokens,
                node,
                rect,
                self.zoom,
                selected,
                self.editing.as_deref() == Some(node.id.as_str()),
            );
        }

        // Floating chrome stays above the canvas contents.
        painter.rect(
            toolbar,
            CornerRadius::same(RADIUS_LG),
            tokens.card,
            Stroke::new(1.0, tokens.border),
            StrokeKind::Inside,
        );
        for (index, tool) in [
            Tool::Select,
            Tool::Hand,
            Tool::Sticky,
            Tool::Rectangle,
            Tool::Ellipse,
            Tool::Text,
            Tool::Connector,
            Tool::Pen,
            Tool::Frame,
            Tool::Image,
            Tool::Highlighter,
            Tool::Eraser,
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::from_min_size(
                egui::pos2(
                    toolbar.left() + 5.0,
                    toolbar.top() + 4.0 + index as f32 * 40.0,
                ),
                egui::vec2(32.0, 32.0),
            );
            if self.tool == tool {
                painter.rect_filled(rect, CornerRadius::same(RADIUS_MD), tokens.accent_soft);
            } else if ui.rect_contains_pointer(rect) {
                painter.rect_filled(rect, CornerRadius::same(RADIUS_MD), tokens.panel_hover);
            }
            widgets::paint_icon(
                &painter,
                Rect::from_center_size(rect.center(), egui::vec2(16.0, 16.0)),
                tool.icon(),
                if self.tool == tool {
                    tokens.accent
                } else {
                    tokens.text_muted
                },
                Color32::TRANSPARENT,
            );
        }
        if palette_visible {
            painter.rect(
                palette,
                CornerRadius::same(RADIUS_LG),
                tokens.card,
                Stroke::new(1.0, tokens.border),
                StrokeKind::Inside,
            );
            for (index, hex) in NODE_COLORS.iter().enumerate() {
                let center = egui::pos2(
                    palette.left() + 19.0 + index as f32 * 34.0,
                    palette.center().y,
                );
                let color = crate::theme::parse_color(hex).unwrap_or(tokens.text_muted);
                if self.color.eq_ignore_ascii_case(hex) {
                    painter.circle_stroke(center, 13.0, Stroke::new(2.0, tokens.text));
                }
                painter.circle_filled(center, 10.0, color);
            }
        }

        // Inline text editor.
        if let Some(id) = self.editing.clone() {
            if let Some(node) = board.nodes.iter().find(|node| node.id == id) {
                let rect = self.node_screen_rect(node, canvas).shrink(7.0);
                if rect.width() > 20.0 && rect.height() > 20.0 {
                    let color = node_color(node, tokens);
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(rect)
                            .layout(Layout::top_down(egui::Align::Min)),
                        |ui| {
                            let response = ui.add(
                                TextEdit::multiline(&mut self.edit_text)
                                    .font(fonts::regular(14.0))
                                    .text_color(text_on(color))
                                    .frame(Frame::NONE)
                                    .margin(Margin::ZERO)
                                    .desired_width(rect.width())
                                    .desired_rows(3)
                                    .id_salt("whiteboard-node-text"),
                            );
                            if self.edit_focus {
                                response.request_focus();
                                select_all_text(ui, &response, &self.edit_text);
                                self.edit_focus = false;
                            }
                            let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                            if response.lost_focus() || escape {
                                let changed = board
                                    .nodes
                                    .iter()
                                    .find(|node| node.id == id)
                                    .is_some_and(|node| node.text != self.edit_text);
                                if changed {
                                    if let Some(node) =
                                        board.nodes.iter_mut().find(|node| node.id == id)
                                    {
                                        node.text = self.edit_text.clone();
                                    }
                                    self.record_history(board);
                                }
                                self.editing = None;
                                *save = true;
                            }
                        },
                    );
                }
            } else {
                self.editing = None;
            }
        }

        // Keyboard delete and tool shortcuts.
        if self.editing.is_none() && !ui.ctx().egui_wants_keyboard_input() {
            if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                if let Some(id) = self.selected.clone() {
                    if let Some(node) = board.nodes.iter().find(|node| node.id == id) {
                        self.editing = Some(id);
                        self.edit_text = node.text.clone();
                        self.edit_focus = true;
                    }
                }
            }
            let delete = ui.input(|input| {
                input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace)
            });
            if delete {
                if let Some(id) = self.selected.take() {
                    board.nodes.retain(|node| node.id != id);
                    board.edges.retain(|edge| edge.from != id && edge.to != id);
                    self.record_history(board);
                    *save = true;
                }
            }
            if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                self.selected = None;
                self.tool = Tool::Select;
                self.pending_connection = None;
            }
        }
    }

    /// Minimap in the canvas corner: every node scaled into a small box with
    /// the current viewport outlined.
    fn show_minimap(&self, ui: &Ui, tokens: &Tokens, board: &Whiteboard, canvas: Rect) {
        if board.nodes.is_empty() {
            return;
        }
        let view_min = self.screen_to_world(canvas.min, canvas);
        let view_max = self.screen_to_world(canvas.max, canvas);
        let min = egui::pos2(
            view_min.x.min(
                board
                    .nodes
                    .iter()
                    .map(|node| node.x)
                    .fold(f32::INFINITY, f32::min),
            ),
            view_min.y.min(
                board
                    .nodes
                    .iter()
                    .map(|node| node.y)
                    .fold(f32::INFINITY, f32::min),
            ),
        );
        let mut max = egui::pos2(
            view_max.x.max(
                board
                    .nodes
                    .iter()
                    .map(|node| node.x + node.w)
                    .fold(f32::NEG_INFINITY, f32::max),
            ),
            view_max.y.max(
                board
                    .nodes
                    .iter()
                    .map(|node| node.y + node.h)
                    .fold(f32::NEG_INFINITY, f32::max),
            ),
        );
        if max.x <= min.x {
            max.x = min.x + 1.0;
        }
        if max.y <= min.y {
            max.y = min.y + 1.0;
        }
        let box_size = egui::vec2(180.0, 120.0);
        let rect = Rect::from_min_size(
            egui::pos2(
                canvas.right() - box_size.x - 10.0,
                canvas.bottom() - box_size.y - 10.0,
            ),
            box_size,
        );
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(6), tokens.card);
        painter.rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, tokens.border),
            egui::StrokeKind::Inside,
        );
        let scale = (box_size.x / (max.x - min.x)).min(box_size.y / (max.y - min.y));
        let to_map = |x: f32, y: f32| {
            egui::pos2(
                rect.left() + (x - min.x) * scale,
                rect.top() + (y - min.y) * scale,
            )
        };
        for node in &board.nodes {
            let top_left = to_map(node.x, node.y);
            let size = egui::vec2((node.w * scale).max(2.0), (node.h * scale).max(2.0));
            let color = crate::theme::parse_color(&node.color)
                .unwrap_or(tokens.accent)
                .gamma_multiply(0.75);
            painter.rect_filled(
                Rect::from_min_size(top_left, size),
                CornerRadius::same(2),
                color,
            );
        }
        let view_rect = Rect::from_min_max(
            to_map(view_min.x, view_min.y),
            to_map(view_max.x, view_max.y),
        );
        painter.rect_stroke(
            view_rect.intersect(rect),
            CornerRadius::same(3),
            Stroke::new(1.5, tokens.accent),
            egui::StrokeKind::Inside,
        );
    }

    fn screen_to_world(&self, pos: Pos2, canvas: Rect) -> Pos2 {
        ((pos - canvas.min - self.pan) / self.zoom).to_pos2()
    }

    fn node_screen_rect(&self, node: &WhiteboardNode, canvas: Rect) -> Rect {
        Rect::from_min_size(
            canvas.min + self.pan + egui::vec2(node.x, node.y) * self.zoom,
            egui::vec2(node.w, node.h) * self.zoom,
        )
    }

    fn zoom_at(&mut self, delta: f32) {
        self.zoom = (self.zoom + delta).clamp(0.25, 2.5);
    }

    fn zoom_around(&mut self, pointer: Pos2, canvas: Rect, factor: f32) {
        let before = self.screen_to_world(pointer, canvas);
        self.zoom = (self.zoom * factor).clamp(0.25, 2.5);
        let after = self.screen_to_world(pointer, canvas);
        self.pan += (after - before) * self.zoom;
    }
}

fn default_color(kind: WhiteboardNodeKind) -> &'static str {
    match kind {
        WhiteboardNodeKind::Sticky => DEFAULT_STICKY,
        WhiteboardNodeKind::Text => DEFAULT_TEXT,
        WhiteboardNodeKind::Rectangle
        | WhiteboardNodeKind::Ellipse
        | WhiteboardNodeKind::Stroke
        | WhiteboardNodeKind::Frame
        | WhiteboardNodeKind::Image => DEFAULT_SHAPE,
    }
}

fn default_size(kind: WhiteboardNodeKind) -> (f32, f32) {
    match kind {
        WhiteboardNodeKind::Sticky => (220.0, 170.0),
        WhiteboardNodeKind::Text => (240.0, 80.0),
        WhiteboardNodeKind::Rectangle | WhiteboardNodeKind::Ellipse => (240.0, 150.0),
        WhiteboardNodeKind::Stroke => (120.0, 80.0),
        WhiteboardNodeKind::Frame => (320.0, 220.0),
        WhiteboardNodeKind::Image => (240.0, 160.0),
    }
}

fn next_node_id(board: &Whiteboard) -> String {
    let mut index = 1;
    loop {
        let candidate = format!("n{index}");
        if !board.nodes.iter().any(|node| node.id == candidate) {
            return candidate;
        }
        index += 1;
    }
}

fn next_edge_id(board: &Whiteboard) -> String {
    let mut index = 1;
    loop {
        let candidate = format!("e{index}");
        if !board.edges.iter().any(|edge| edge.id == candidate) {
            return candidate;
        }
        index += 1;
    }
}

fn board_canvas_color(tokens: &Tokens) -> Color32 {
    if tokens.dark {
        Color32::from_rgb(20, 20, 20)
    } else {
        Color32::from_rgb(248, 248, 248)
    }
}

fn paint_canvas_background(
    painter: &egui::Painter,
    tokens: &Tokens,
    board: &Whiteboard,
    canvas: Rect,
    pan: Vec2,
    zoom: f32,
) {
    if board.background == "plain" {
        return;
    }
    let spacing = 24.0 * zoom;
    if spacing < 10.0 {
        return;
    }
    let color = if tokens.dark {
        Color32::from_rgb(34, 34, 34)
    } else {
        Color32::from_rgb(224, 224, 224)
    };
    let start_x = canvas.left() + pan.x.rem_euclid(spacing);
    let start_y = canvas.top() + pan.y.rem_euclid(spacing);
    if board.background == "grid" {
        let mut x = start_x;
        while x < canvas.right() {
            painter.line_segment(
                [egui::pos2(x, canvas.top()), egui::pos2(x, canvas.bottom())],
                Stroke::new(1.0, color),
            );
            x += spacing;
        }
        let mut y = start_y;
        while y < canvas.bottom() {
            painter.line_segment(
                [egui::pos2(canvas.left(), y), egui::pos2(canvas.right(), y)],
                Stroke::new(1.0, color),
            );
            y += spacing;
        }
    } else {
        let mut y = start_y;
        while y < canvas.bottom() {
            let mut x = start_x;
            while x < canvas.right() {
                painter.circle_filled(egui::pos2(x, y), 1.1, color);
                x += spacing;
            }
            y += spacing;
        }
    }
}

fn paint_node(
    painter: &egui::Painter,
    tokens: &Tokens,
    node: &WhiteboardNode,
    rect: Rect,
    zoom: f32,
    selected: bool,
    editing: bool,
) {
    let color = node_color(node, tokens);
    match node.kind {
        WhiteboardNodeKind::Sticky => {
            let shadow = rect.translate(egui::vec2(2.0, 3.0));
            painter.rect_filled(
                shadow,
                CornerRadius::same(RADIUS_MD),
                Color32::from_black_alpha(70),
            );
            painter.rect(
                rect,
                CornerRadius::same(RADIUS_MD),
                color,
                Stroke::new(1.0, color.gamma_multiply(0.7)),
                StrokeKind::Inside,
            );
        }
        WhiteboardNodeKind::Rectangle => {
            let fill = color.gamma_multiply(0.16);
            painter.rect(
                rect,
                CornerRadius::same(RADIUS_MD),
                fill,
                Stroke::new(2.0, color),
                StrokeKind::Inside,
            );
        }
        WhiteboardNodeKind::Ellipse => {
            let radius = rect.size() * 0.5;
            painter.add(egui::Shape::ellipse_filled(
                rect.center(),
                radius,
                color.gamma_multiply(0.16),
            ));
            painter.add(egui::Shape::ellipse_stroke(
                rect.center(),
                radius,
                Stroke::new(2.0, color),
            ));
        }
        WhiteboardNodeKind::Text => {}
        WhiteboardNodeKind::Frame => {
            painter.rect(
                rect,
                CornerRadius::same(RADIUS_MD),
                color.gamma_multiply(0.08),
                Stroke::new(2.5, color),
                StrokeKind::Inside,
            );
        }
        WhiteboardNodeKind::Image => {
            painter.rect(
                rect,
                CornerRadius::same(RADIUS_MD),
                tokens.panel_alt,
                Stroke::new(1.0, tokens.border),
                StrokeKind::Inside,
            );
        }
        WhiteboardNodeKind::Stroke => {
            let points: Vec<egui::Pos2> = node
                .text
                .split(';')
                .filter_map(|pair| {
                    let (x, y) = pair.split_once(',')?;
                    Some(egui::pos2(
                        rect.left() + x.trim().parse::<f32>().ok()? * zoom,
                        rect.top() + y.trim().parse::<f32>().ok()? * zoom,
                    ))
                })
                .collect();
            let width = node.stroke_width.unwrap_or(2.5);
            let stroke_color = if width > 5.0 {
                color.gamma_multiply(0.45)
            } else {
                color
            };
            for pair in points.windows(2) {
                painter.line_segment(
                    [pair[0], pair[1]],
                    Stroke::new((width * zoom).clamp(1.0, 14.0), stroke_color),
                );
            }
        }
    }
    if !editing
        && node.kind != WhiteboardNodeKind::Stroke
        && node.kind != WhiteboardNodeKind::Image
        && !node.text.is_empty()
    {
        let font_size = (14.0 * zoom).clamp(9.0, 22.0);
        let text_color = if node.kind == WhiteboardNodeKind::Sticky {
            text_on(color)
        } else {
            tokens.text
        };
        let wrap = (rect.width() - 24.0).max(20.0);
        let galley = painter.layout(
            node.text.clone(),
            fonts::regular(font_size),
            text_color,
            wrap,
        );
        let text_pos = egui::pos2(rect.left() + 12.0, rect.top() + 12.0);
        painter.galley(text_pos, galley, text_color);
    }
    if selected {
        painter.rect_stroke(
            rect.expand(3.0),
            CornerRadius::same(RADIUS_MD),
            Stroke::new(2.0, tokens.accent),
            StrokeKind::Outside,
        );
        for (index, corner) in [
            rect.left_top(),
            rect.right_top(),
            rect.left_bottom(),
            rect.right_bottom(),
        ]
        .into_iter()
        .enumerate()
        {
            let radius = if index == 3 { 5.0 } else { 3.5 };
            painter.circle_filled(corner, radius, tokens.accent);
        }
    }
}

fn paint_board_preview(ui: &mut Ui, tokens: &Tokens, board: &Whiteboard, card: Rect) {
    let preview = Rect::from_min_max(
        egui::pos2(card.left() + 10.0, card.top() + 10.0),
        egui::pos2(card.right() - 10.0, card.bottom() - 52.0),
    );
    ui.painter().rect(
        preview,
        CornerRadius::same(RADIUS_SM),
        board_canvas_color(tokens),
        Stroke::NONE,
        StrokeKind::Inside,
    );
    if board.nodes.is_empty() {
        let color = if tokens.dark {
            Color32::from_rgb(40, 40, 40)
        } else {
            Color32::from_rgb(226, 226, 226)
        };
        let mut x = preview.left() + 12.0;
        while x < preview.right() {
            let mut y = preview.top() + 12.0;
            while y < preview.bottom() {
                ui.painter().circle_filled(egui::pos2(x, y), 1.0, color);
                y += 16.0;
            }
            x += 16.0;
        }
        return;
    }
    let mut min = egui::pos2(f32::INFINITY, f32::INFINITY);
    let mut max = egui::pos2(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for node in &board.nodes {
        min.x = min.x.min(node.x);
        min.y = min.y.min(node.y);
        max.x = max.x.max(node.x + node.w);
        max.y = max.y.max(node.y + node.h);
    }
    let content = (max - min).max(egui::vec2(1.0, 1.0));
    let scale = (preview.width() / content.x)
        .min(preview.height() / content.y)
        .min(1.0)
        * 0.84;
    let offset = preview.center() - (min + content * 0.5) * scale;
    let painter = ui
        .painter()
        .with_clip_rect(preview.intersect(ui.clip_rect()));
    for node in &board.nodes {
        let rect = Rect::from_min_size(
            offset.to_pos2() + egui::vec2(node.x, node.y) * scale,
            egui::vec2(node.w, node.h) * scale,
        );
        let color = node_color(node, tokens);
        if node.kind == WhiteboardNodeKind::Sticky {
            painter.rect_filled(rect, CornerRadius::same(2), color);
        } else if node.kind == WhiteboardNodeKind::Text {
            painter.rect_filled(
                Rect::from_min_size(rect.min, egui::vec2(rect.width(), 3.0)),
                CornerRadius::same(1),
                tokens.text_muted,
            );
        } else {
            painter.rect(
                rect,
                CornerRadius::same(2),
                color.gamma_multiply(0.18),
                Stroke::new(1.0, color),
                StrokeKind::Inside,
            );
        }
    }
}

fn node_color(node: &WhiteboardNode, tokens: &Tokens) -> Color32 {
    crate::theme::parse_color(&node.color).unwrap_or(tokens.text_muted)
}

fn text_on(color: Color32) -> Color32 {
    let luminance = 0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32;
    if luminance > 160.0 {
        Color32::from_rgb(28, 28, 28)
    } else {
        Color32::WHITE
    }
}

fn rect_edge_point(rect: Rect, toward: Pos2) -> Pos2 {
    let delta = toward - rect.center();
    let length = delta.length();
    if length < 0.001 {
        return rect.center();
    }
    let dir = delta / length;
    let scale = (rect.width() * 0.5 / dir.x.abs().max(0.001))
        .min(rect.height() * 0.5 / dir.y.abs().max(0.001));
    rect.center() + dir * scale
}

fn paint_arrow_head(painter: &egui::Painter, start: Pos2, end: Pos2, color: Color32) {
    let delta = end - start;
    let length = delta.length();
    if length < 0.001 {
        return;
    }
    let dir = delta / length;
    let back = end - dir * 10.0;
    let side = egui::vec2(-dir.y, dir.x) * 5.0;
    painter.add(egui::Shape::convex_polygon(
        vec![end, back + side, back - side],
        color,
        Stroke::NONE,
    ));
}

fn select_all_text(ui: &Ui, response: &egui::Response, text: &str) {
    if let Some(mut state) = TextEdit::load_state(ui.ctx(), response.id) {
        let end = egui::text::CCursor::new(text.chars().count());
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                end,
            )));
        state.store(ui.ctx(), response.id);
    }
}

fn small_pill(ui: &mut Ui, tokens: &Tokens, label: &str, tooltip: &str) -> egui::Response {
    let size = egui::vec2(24.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    let hovered = response.hovered();
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS_SM),
        if hovered {
            tokens.panel_hover
        } else {
            Color32::TRANSPARENT
        },
        if hovered {
            Stroke::new(1.0, tokens.border)
        } else {
            Stroke::NONE
        },
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        fonts::medium(15.0),
        tokens.text_muted,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}
