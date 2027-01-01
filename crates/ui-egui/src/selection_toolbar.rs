//! Floating formatting toolbar shown while text is selected in the Doc and
//! task-description editors. The caller owns the selection and applies the
//! chosen format through its existing Markdown helpers, then restores
//! focus and selection to the text editor.

use egui::{CornerRadius, Frame, Margin, Pos2, Stroke};

use crate::theme::{Tokens, SPACE_1};
use crate::widgets::{self, ButtonStyle};

/// Inline formats offered by the floating toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionFormat {
    Bold,
    Italic,
    Strikethrough,
    InlineCode,
    Link,
    /// Task descriptions only: turn the selection into a subtask.
    CreateSubtask,
}

impl SelectionFormat {
    fn label(self) -> &'static str {
        match self {
            SelectionFormat::Bold => "B",
            SelectionFormat::Italic => "I",
            SelectionFormat::Strikethrough => "S",
            SelectionFormat::InlineCode => "</>",
            SelectionFormat::Link => "Link",
            SelectionFormat::CreateSubtask => "+Sub",
        }
    }

    fn name(self) -> &'static str {
        match self {
            SelectionFormat::Bold => "Bold",
            SelectionFormat::Italic => "Italic",
            SelectionFormat::Strikethrough => "Strikethrough",
            SelectionFormat::InlineCode => "Inline code",
            SelectionFormat::Link => "Link",
            SelectionFormat::CreateSubtask => "Create subtask from selection",
        }
    }
}

/// Draws the toolbar centred above `anchor` (the selection's top-centre),
/// clamped to the screen. Returns the clicked format, if any.
pub fn show_selection_toolbar(
    ctx: &egui::Context,
    tokens: &Tokens,
    anchor: Pos2,
    include_subtask: bool,
) -> Option<SelectionFormat> {
    let mut chosen = None;
    let screen = ctx.content_rect();
    let width = if include_subtask { 300.0 } else { 248.0 };
    let height = 44.0;
    let mut pos = Pos2::new(anchor.x - width / 2.0, anchor.y - height - 10.0);
    pos.x = pos.x.clamp(screen.left() + 8.0, (screen.right() - width - 8.0).max(screen.left() + 8.0));
    if pos.y < screen.top() + 8.0 {
        pos.y = anchor.y + 24.0;
    }
    egui::Area::new(egui::Id::unique("selection-toolbar"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(tokens.card)
                .stroke(Stroke::new(1.0, tokens.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(6))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: tokens.shadow,
                })
                .show(ui, |ui| {
                    ui.set_width(width - 12.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = SPACE_1;
                        let formats: &[SelectionFormat] = if include_subtask {
                            &[
                                SelectionFormat::Bold,
                                SelectionFormat::Italic,
                                SelectionFormat::Strikethrough,
                                SelectionFormat::InlineCode,
                                SelectionFormat::Link,
                                SelectionFormat::CreateSubtask,
                            ]
                        } else {
                            &[
                                SelectionFormat::Bold,
                                SelectionFormat::Italic,
                                SelectionFormat::Strikethrough,
                                SelectionFormat::InlineCode,
                                SelectionFormat::Link,
                            ]
                        };
                        for format in formats {
                            let response = widgets::button(
                                ui,
                                tokens,
                                format.label(),
                                ButtonStyle::Ghost,
                                false,
                            );
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    format.name(),
                                )
                            });
                            if response.clicked() {
                                chosen = Some(*format);
                            }
                        }
                    });
                });
        });
    chosen
}
