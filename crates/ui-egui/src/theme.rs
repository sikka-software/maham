//! Design tokens and egui style installation.

use egui::{
    Color32, Context, CornerRadius, Margin, Stroke, Style, TextStyle, Theme as EguiTheme,
    ThemePreference, Visuals,
};
use maham_engine::{Priority, Status, Theme as AppTheme};

use crate::fonts;

pub const RADIUS_SM: u8 = 6;
pub const RADIUS_MD: u8 = 9;
pub const RADIUS_LG: u8 = 12;

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub panel_alt: Color32,
    pub panel_hover: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub on_success: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub danger_border: Color32,
    pub info: Color32,
    pub info_soft: Color32,
    pub overlay: Color32,
}

impl Tokens {
    pub fn for_theme(theme: AppTheme) -> Self {
        match theme {
            AppTheme::Dark => Self::dark(),
            AppTheme::Light => Self::light(),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: Color32::from_rgb(11, 13, 17),
            panel: Color32::from_rgb(15, 19, 25),
            panel_alt: Color32::from_rgb(21, 26, 34),
            panel_hover: Color32::from_rgb(27, 34, 44),
            border: Color32::from_rgb(36, 44, 55),
            border_strong: Color32::from_rgb(51, 64, 78),
            text: Color32::from_rgb(233, 238, 245),
            text_muted: Color32::from_rgb(147, 160, 176),
            text_faint: Color32::from_rgb(93, 106, 122),
            accent: Color32::from_rgb(167, 139, 250),
            accent_hover: Color32::from_rgb(185, 165, 255),
            accent_soft: Color32::from_rgba_unmultiplied(167, 139, 250, 28),
            accent_border: Color32::from_rgba_unmultiplied(167, 139, 250, 76),
            on_accent: Color32::from_rgb(20, 15, 36),
            success: Color32::from_rgb(90, 211, 155),
            on_success: Color32::from_rgb(7, 19, 15),
            warning: Color32::from_rgb(242, 196, 109),
            warning_soft: Color32::from_rgba_unmultiplied(242, 196, 109, 26),
            danger: Color32::from_rgb(240, 117, 131),
            danger_soft: Color32::from_rgba_unmultiplied(240, 117, 131, 26),
            danger_border: Color32::from_rgba_unmultiplied(240, 117, 131, 70),
            info: Color32::from_rgb(110, 168, 254),
            info_soft: Color32::from_rgba_unmultiplied(110, 168, 254, 26),
            overlay: Color32::from_black_alpha(140),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg: Color32::from_rgb(246, 246, 248),
            panel: Color32::from_rgb(252, 252, 253),
            panel_alt: Color32::from_rgb(240, 241, 244),
            panel_hover: Color32::from_rgb(233, 235, 240),
            border: Color32::from_rgb(225, 228, 234),
            border_strong: Color32::from_rgb(203, 209, 218),
            text: Color32::from_rgb(27, 31, 39),
            text_muted: Color32::from_rgb(103, 112, 127),
            text_faint: Color32::from_rgb(148, 156, 170),
            accent: Color32::from_rgb(109, 90, 230),
            accent_hover: Color32::from_rgb(91, 73, 214),
            accent_soft: Color32::from_rgba_unmultiplied(109, 90, 230, 22),
            accent_border: Color32::from_rgba_unmultiplied(109, 90, 230, 62),
            on_accent: Color32::WHITE,
            success: Color32::from_rgb(31, 157, 108),
            on_success: Color32::WHITE,
            warning: Color32::from_rgb(183, 121, 31),
            warning_soft: Color32::from_rgba_unmultiplied(183, 121, 31, 22),
            danger: Color32::from_rgb(201, 74, 90),
            danger_soft: Color32::from_rgba_unmultiplied(201, 74, 90, 20),
            danger_border: Color32::from_rgba_unmultiplied(201, 74, 90, 60),
            info: Color32::from_rgb(47, 114, 208),
            info_soft: Color32::from_rgba_unmultiplied(47, 114, 208, 20),
            overlay: Color32::from_black_alpha(80),
        }
    }

    pub fn priority_color(&self, priority: Priority) -> Color32 {
        match priority {
            Priority::Low => self.info,
            Priority::Medium => self.warning,
            Priority::High => self.danger,
        }
    }

    pub fn priority_soft(&self, priority: Priority) -> Color32 {
        match priority {
            Priority::Low => self.info_soft,
            Priority::Medium => self.warning_soft,
            Priority::High => self.danger_soft,
        }
    }

    pub fn status_color(&self, status: Status) -> Color32 {
        match status {
            Status::Todo => self.text_muted,
            Status::InProgress => self.warning,
            Status::Done => self.success,
        }
    }

    pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
    }
}

/// Installs both theme styles and switches egui to the requested one.
pub fn apply(ctx: &Context, theme: AppTheme) {
    let preference = match theme {
        AppTheme::Dark => ThemePreference::Dark,
        AppTheme::Light => ThemePreference::Light,
    };
    ctx.set_theme(preference);

    for (egui_theme, tokens) in [
        (EguiTheme::Dark, Tokens::dark()),
        (EguiTheme::Light, Tokens::light()),
    ] {
        ctx.set_visuals_of(egui_theme, visuals(&tokens));
        ctx.style_mut_of(egui_theme, |style| configure_style(style, &tokens));
    }
}

fn visuals(t: &Tokens) -> Visuals {
    let mut visuals = if t.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.dark_mode = t.dark;
    visuals.override_text_color = Some(t.text);
    visuals.panel_fill = t.bg;
    visuals.window_fill = t.panel;
    visuals.window_stroke = Stroke::new(1.0, t.border_strong);
    visuals.faint_bg_color = t.panel_alt;
    visuals.extreme_bg_color = t.panel_alt;
    visuals.hyperlink_color = t.accent;
    visuals.selection.bg_fill = t.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, t.accent);

    visuals.widgets.noninteractive.bg_fill = t.panel;
    visuals.widgets.noninteractive.weak_bg_fill = t.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text_muted);

    visuals.widgets.inactive.bg_fill = t.panel_alt;
    visuals.widgets.inactive.weak_bg_fill = t.panel_alt;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, t.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.hovered.bg_fill = t.panel_hover;
    visuals.widgets.hovered.weak_bg_fill = t.panel_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, t.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.active.bg_fill = t.panel_hover;
    visuals.widgets.active.weak_bg_fill = t.panel_hover;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, t.accent_border);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.open = visuals.widgets.hovered;
    visuals
}

fn configure_style(style: &mut Style, t: &Tokens) {
    style.animation_time = 0.16;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size = egui::vec2(32.0, 30.0);
    style.spacing.window_margin = Margin::same(14);
    style.spacing.menu_margin = Margin::same(10);
    style.spacing.indent = 16.0;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);

    style
        .text_styles
        .insert(TextStyle::Small, fonts::regular(11.0));
    style
        .text_styles
        .insert(TextStyle::Body, fonts::regular(13.5));
    style
        .text_styles
        .insert(TextStyle::Button, fonts::medium(12.5));
    style
        .text_styles
        .insert(TextStyle::Heading, fonts::semibold(22.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, fonts::mono(12.5));
}
