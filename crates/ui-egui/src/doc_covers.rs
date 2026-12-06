//! Docs cover presets and picker.
//!
//! A cover is stored as a small frontmatter string: `preset:<id>` for a
//! theme-aware gradient, `color:#RRGGBB` for a solid colour, or a path under
//! `.maham/assets/` for a workspace image. Unknown values fall back to the first
//! gradient instead of breaking the page.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, Painter, Rect, RichText, Sense, Stroke, Ui,
    WidgetInfo,
};

use crate::fonts;
use crate::gallery;
use crate::theme::{self, Tokens};
use crate::widgets;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverTone {
    Accent,
    Info,
    Success,
    Warning,
    Danger,
    TextFaint,
    BorderStrong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GradientPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub start: CoverTone,
    pub end: CoverTone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SolidPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub hex: &'static str,
}

pub const GRADIENT_PRESETS: [GradientPreset; 8] = [
    GradientPreset {
        id: "aurora",
        label: "Aurora",
        start: CoverTone::Accent,
        end: CoverTone::Info,
    },
    GradientPreset {
        id: "ocean",
        label: "Ocean",
        start: CoverTone::Info,
        end: CoverTone::Accent,
    },
    GradientPreset {
        id: "sunset",
        label: "Sunset",
        start: CoverTone::Warning,
        end: CoverTone::Danger,
    },
    GradientPreset {
        id: "ember",
        label: "Ember",
        start: CoverTone::Danger,
        end: CoverTone::Warning,
    },
    GradientPreset {
        id: "forest",
        label: "Forest",
        start: CoverTone::Success,
        end: CoverTone::Accent,
    },
    GradientPreset {
        id: "mint",
        label: "Mint",
        start: CoverTone::Success,
        end: CoverTone::Info,
    },
    GradientPreset {
        id: "berry",
        label: "Berry",
        start: CoverTone::Danger,
        end: CoverTone::Info,
    },
    GradientPreset {
        id: "graphite",
        label: "Graphite",
        start: CoverTone::TextFaint,
        end: CoverTone::BorderStrong,
    },
];

pub const SOLID_PRESETS: [SolidPreset; 6] = [
    SolidPreset {
        id: "blue",
        label: "Blue",
        hex: "#3B82F6",
    },
    SolidPreset {
        id: "teal",
        label: "Teal",
        hex: "#14B8A6",
    },
    SolidPreset {
        id: "green",
        label: "Green",
        hex: "#22C55E",
    },
    SolidPreset {
        id: "amber",
        label: "Amber",
        hex: "#F59E0B",
    },
    SolidPreset {
        id: "rose",
        label: "Rose",
        hex: "#F43F5E",
    },
    SolidPreset {
        id: "purple",
        label: "Purple",
        hex: "#8B5CF6",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverSpec<'a> {
    Gradient(GradientPreset),
    Solid(Color32),
    Asset(&'a str),
}

impl<'a> CoverSpec<'a> {
    pub fn fallback_gradient(self) -> GradientPreset {
        match self {
            Self::Gradient(preset) => preset,
            Self::Solid(_) | Self::Asset(_) => GRADIENT_PRESETS[0],
        }
    }
}

/// Parses a stored cover. Empty values mean no cover; unknown presets, colours,
/// and paths fall back to the first gradient so old data still renders.
pub fn parse_cover(raw: Option<&str>) -> Option<CoverSpec<'_>> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(id) = raw.strip_prefix("preset:") {
        return Some(CoverSpec::Gradient(
            GRADIENT_PRESETS
                .iter()
                .find(|preset| preset.id.eq_ignore_ascii_case(id.trim()))
                .copied()
                .unwrap_or(GRADIENT_PRESETS[0]),
        ));
    }
    if let Some(hex) = raw.strip_prefix("color:") {
        return Some(
            theme::parse_color(hex)
                .map(CoverSpec::Solid)
                .unwrap_or(CoverSpec::Gradient(GRADIENT_PRESETS[0])),
        );
    }
    if is_cover_asset(raw) {
        return Some(CoverSpec::Asset(raw));
    }
    Some(CoverSpec::Gradient(GRADIENT_PRESETS[0]))
}

pub fn gradient_value(preset: GradientPreset) -> String {
    format!("preset:{}", preset.id)
}

pub fn solid_value(preset: SolidPreset) -> String {
    format!("color:{}", preset.hex)
}

pub fn is_cover_asset(path: &str) -> bool {
    let path = path.trim();
    if !path.starts_with(".maham/assets/") || path.contains("..") {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".bmp"]
        .iter()
        .any(|extension| lower.ends_with(extension))
}

pub fn gradient_colors(preset: GradientPreset, tokens: &Tokens) -> (Color32, Color32) {
    let start = mix_toward(tone_color(preset.start, tokens), tokens.panel_alt, 0.18);
    let end = mix_toward(tone_color(preset.end, tokens), tokens.card, 0.22);
    (start, end)
}

fn tone_color(tone: CoverTone, tokens: &Tokens) -> Color32 {
    match tone {
        CoverTone::Accent => tokens.accent,
        CoverTone::Info => tokens.info,
        CoverTone::Success => tokens.success,
        CoverTone::Warning => tokens.warning,
        CoverTone::Danger => tokens.danger,
        CoverTone::TextFaint => tokens.text_faint,
        CoverTone::BorderStrong => tokens.border_strong,
    }
}

fn mix_toward(from: Color32, to: Color32, t: f32) -> Color32 {
    gallery::mix_color(from, to, t)
}

pub fn paint_gradient(
    painter: &Painter,
    rect: Rect,
    preset: GradientPreset,
    tokens: &Tokens,
    radius: f32,
) {
    let (top, bottom) = gradient_colors(preset, tokens);
    gallery::paint_cover_gradient(painter, rect, radius, radius, top, bottom);
}

/// Paints the selected cover. Missing image bytes fall back to a gradient.
pub fn paint_cover(
    painter: &Painter,
    rect: Rect,
    spec: CoverSpec<'_>,
    texture: Option<&egui::TextureHandle>,
    tokens: &Tokens,
    radius: f32,
) {
    match spec {
        CoverSpec::Gradient(preset) => paint_gradient(painter, rect, preset, tokens, radius),
        CoverSpec::Solid(color) => {
            painter.rect_filled(rect, CornerRadius::same(radius as u8), color);
        }
        CoverSpec::Asset(_) => match texture {
            Some(texture) => paint_cover_image(painter, rect, texture),
            None => paint_gradient(painter, rect, spec.fallback_gradient(), tokens, radius),
        },
    }
}

fn paint_cover_image(painter: &Painter, rect: Rect, texture: &egui::TextureHandle) {
    let texture_size = texture.size_vec2();
    if texture_size.x <= 0.0 || texture_size.y <= 0.0 || rect.width() <= 0.0 {
        return;
    }
    let target_ratio = rect.width() / rect.height().max(1.0);
    let texture_ratio = texture_size.x / texture_size.y;
    let uv = if texture_ratio > target_ratio {
        let width = target_ratio / texture_ratio;
        Rect::from_min_max(
            pos2((1.0 - width) / 2.0, 0.0),
            pos2((1.0 + width) / 2.0, 1.0),
        )
    } else {
        let height = texture_ratio / target_ratio;
        Rect::from_min_max(
            pos2(0.0, (1.0 - height) / 2.0),
            pos2(1.0, (1.0 + height) / 2.0),
        )
    };
    painter.image(texture.id(), rect, uv, Color32::WHITE);
}

pub enum CoverPickerAction {
    Set(String),
    Remove,
}

pub fn cover_picker(
    ui: &mut Ui,
    tokens: &Tokens,
    assets: &[String],
    assets_open: &mut bool,
) -> Option<CoverPickerAction> {
    let mut action = None;
    ui.set_width(372.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Doc cover")
                .font(fonts::semibold(13.0))
                .color(tokens.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::icon_button(ui, tokens, widgets::Icon::Close, "Close", false).clicked() {
                ui.close();
            }
        });
    });
    ui.add_space(8.0);

    ui.label(
        RichText::new("Gradients")
            .font(fonts::medium(10.5))
            .color(tokens.text_muted),
    );
    ui.add_space(3.0);
    for row in GRADIENT_PRESETS.chunks(4) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for preset in row {
                if gradient_swatch(ui, tokens, *preset) {
                    action = Some(CoverPickerAction::Set(gradient_value(*preset)));
                }
            }
        });
        ui.add_space(2.0);
    }

    ui.add_space(6.0);
    ui.label(
        RichText::new("Solid colours")
            .font(fonts::medium(10.5))
            .color(tokens.text_muted),
    );
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for preset in SOLID_PRESETS {
            if solid_swatch(ui, tokens, preset) {
                action = Some(CoverPickerAction::Set(solid_value(preset)));
            }
        }
    });

    ui.add_space(8.0);
    if widgets::button(ui, tokens, "None", widgets::ButtonStyle::Ghost, true).clicked() {
        action = Some(CoverPickerAction::Remove);
    }

    ui.add_space(4.0);
    widgets::divider(ui, tokens);
    ui.add_space(4.0);
    let toggle = ui.add(
        egui::Button::new(
            RichText::new("Use workspace image…")
                .font(fonts::medium(11.5))
                .color(tokens.text_muted),
        )
        .frame(false),
    );
    if toggle.clicked() {
        *assets_open = !*assets_open;
    }
    if *assets_open {
        ui.add_space(4.0);
        if assets.is_empty() {
            ui.label(
                RichText::new("No images in .maham/assets yet")
                    .font(fonts::regular(11.0))
                    .color(tokens.text_faint),
            );
        } else {
            egui::ScrollArea::vertical()
                .id_salt("doc-cover-assets")
                .max_height(150.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for asset in assets {
                        if asset_row(ui, tokens, asset) {
                            action = Some(CoverPickerAction::Set(asset.clone()));
                        }
                    }
                });
        }
    }

    action
}

fn gradient_swatch(ui: &mut Ui, tokens: &Tokens, preset: GradientPreset) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(84.0, 42.0), Sense::click());
    let label = format!("{} gradient", preset.label);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
    paint_gradient(ui.painter(), rect, preset, tokens, 5.0);
    if response.hovered() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.5, tokens.text),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        pos2(rect.left() + 7.0, rect.bottom() - 9.0),
        Align2::LEFT_CENTER,
        preset.label,
        fonts::medium(9.5),
        Color32::WHITE,
    );
    response.on_hover_text(label).clicked()
}

fn solid_swatch(ui: &mut Ui, tokens: &Tokens, preset: SolidPreset) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(56.0, 30.0), Sense::click());
    let color = theme::parse_color(preset.hex).unwrap_or(tokens.accent);
    let label = format!("{} colour", preset.label);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
    ui.painter().rect_filled(rect, CornerRadius::same(5), color);
    if response.hovered() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.5, tokens.text),
            egui::StrokeKind::Inside,
        );
    }
    response.on_hover_text(label).clicked()
}

fn asset_row(ui: &mut Ui, tokens: &Tokens, asset: &str) -> bool {
    let name = asset.rsplit('/').next().unwrap_or(asset);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, asset));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), tokens.panel_alt);
    }
    ui.painter().text(
        pos2(rect.left() + 8.0, rect.top() + 11.0),
        Align2::LEFT_CENTER,
        name,
        fonts::regular(11.5),
        tokens.text,
    );
    ui.painter().text(
        pos2(rect.left() + 8.0, rect.top() + 26.0),
        Align2::LEFT_CENTER,
        asset,
        fonts::regular(9.5),
        tokens.text_faint,
    );
    response.on_hover_text(asset).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(id: &str) -> GradientPreset {
        GRADIENT_PRESETS
            .iter()
            .find(|preset| preset.id == id)
            .copied()
            .expect("known gradient")
    }

    #[test]
    fn parses_gradient_and_solid_covers() {
        assert_eq!(
            parse_cover(Some("preset:ocean")),
            Some(CoverSpec::Gradient(gradient("ocean")))
        );
        assert_eq!(
            parse_cover(Some("preset:missing")),
            Some(CoverSpec::Gradient(GRADIENT_PRESETS[0]))
        );
        assert_eq!(parse_cover(Some("")), None);
        assert_eq!(parse_cover(None), None);

        assert_eq!(
            parse_cover(Some("color:#3b82f6")),
            Some(CoverSpec::Solid(Color32::from_rgb(59, 130, 246)))
        );
        assert_eq!(
            parse_cover(Some("color:not-a-colour")),
            Some(CoverSpec::Gradient(GRADIENT_PRESETS[0]))
        );
        assert_eq!(GRADIENT_PRESETS.len(), 8);
        assert_eq!(SOLID_PRESETS.len(), 6);
    }

    #[test]
    fn cover_assets_stay_inside_the_workspace_asset_store() {
        assert_eq!(
            parse_cover(Some(".maham/assets/42-cover.png")),
            Some(CoverSpec::Asset(".maham/assets/42-cover.png"))
        );
        assert!(is_cover_asset(".maham/assets/42-cover.WEBP"));
        assert!(!is_cover_asset(".maham/assets/../outside.png"));
        assert!(!is_cover_asset("/tmp/cover.png"));
        assert!(!is_cover_asset("https://example.com/cover.png"));
        assert!(!is_cover_asset(".maham/assets/notes.txt"));
        assert_eq!(
            parse_cover(Some("https://example.com/cover.png")),
            Some(CoverSpec::Gradient(GRADIENT_PRESETS[0]))
        );
    }
}
