//! Design tokens and egui style installation.
//!
//! The visual language is shadcn-inspired: neutral zinc surfaces, one violet
//! brand accent used sparingly, hairline borders, 6-10px radii, and a strict
//! 4px spacing scale. Components read these tokens rather than hard-coding
//! colours or paddings.

use egui::{
    epaint::Shadow, Color32, Context, CornerRadius, Margin, Stroke, Style, TextStyle,
    Theme as EguiTheme, ThemePreference, Visuals,
};
use maham_engine::{Priority, Status, Theme as AppTheme};

use crate::fonts;

// Spacing scale (4px base unit).
pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_5: f32 = 20.0;
pub const SPACE_6: f32 = 24.0;

// Shared component sizes.
pub const ROW_HEIGHT: f32 = 32.0;
pub const CONTROL_HEIGHT: f32 = 34.0;
pub const ICON_BUTTON_SIZE: f32 = 32.0;
pub const TOP_BAR_HEIGHT: f32 = 56.0;

pub const RADIUS_SM: u8 = 6;
pub const RADIUS_MD: u8 = 8;
pub const RADIUS_LG: u8 = 10;
pub const RADIUS_XL: u8 = 12;

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub dark: bool,
    /// The application canvas.
    pub bg: Color32,
    /// Sidebar and inspector chrome.
    pub panel: Color32,
    /// Raised cards, task rows, inputs on a muted surface.
    pub card: Color32,
    /// Muted surface used for inputs, hovers, and secondary fills.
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
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub danger_border: Color32,
    pub info: Color32,
    pub info_soft: Color32,
    pub overlay: Color32,
    pub shadow: Color32,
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
            bg: Color32::from_rgb(9, 9, 11),
            panel: Color32::from_rgb(12, 12, 15),
            card: Color32::from_rgb(17, 17, 20),
            panel_alt: Color32::from_rgb(24, 24, 27),
            panel_hover: Color32::from_rgb(31, 31, 35),
            border: Color32::from_rgb(39, 39, 42),
            border_strong: Color32::from_rgb(63, 63, 70),
            text: Color32::from_rgb(250, 250, 250),
            text_muted: Color32::from_rgb(161, 161, 170),
            text_faint: Color32::from_rgb(113, 113, 122),
            accent: Color32::from_rgb(139, 92, 246),
            accent_hover: Color32::from_rgb(159, 122, 234),
            accent_soft: Color32::from_rgba_unmultiplied(139, 92, 246, 30),
            accent_border: Color32::from_rgba_unmultiplied(139, 92, 246, 96),
            on_accent: Color32::WHITE,
            success: Color32::from_rgb(74, 222, 128),
            warning: Color32::from_rgb(251, 191, 36),
            warning_soft: Color32::from_rgba_unmultiplied(251, 191, 36, 26),
            danger: Color32::from_rgb(248, 113, 113),
            danger_soft: Color32::from_rgba_unmultiplied(248, 113, 113, 26),
            danger_border: Color32::from_rgba_unmultiplied(248, 113, 113, 80),
            info: Color32::from_rgb(96, 165, 250),
            info_soft: Color32::from_rgba_unmultiplied(96, 165, 250, 26),
            overlay: Color32::from_black_alpha(176),
            shadow: Color32::from_black_alpha(96),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg: Color32::WHITE,
            panel: Color32::from_rgb(250, 250, 250),
            card: Color32::WHITE,
            panel_alt: Color32::from_rgb(244, 244, 245),
            panel_hover: Color32::from_rgb(236, 236, 239),
            border: Color32::from_rgb(228, 228, 231),
            border_strong: Color32::from_rgb(212, 212, 216),
            text: Color32::from_rgb(9, 9, 11),
            text_muted: Color32::from_rgb(113, 113, 122),
            text_faint: Color32::from_rgb(161, 161, 170),
            accent: Color32::from_rgb(124, 58, 237),
            accent_hover: Color32::from_rgb(109, 40, 217),
            accent_soft: Color32::from_rgba_unmultiplied(124, 58, 237, 18),
            accent_border: Color32::from_rgba_unmultiplied(124, 58, 237, 58),
            on_accent: Color32::WHITE,
            success: Color32::from_rgb(22, 163, 74),
            warning: Color32::from_rgb(180, 83, 9),
            warning_soft: Color32::from_rgba_unmultiplied(180, 83, 9, 16),
            danger: Color32::from_rgb(220, 38, 38),
            danger_soft: Color32::from_rgba_unmultiplied(220, 38, 38, 16),
            danger_border: Color32::from_rgba_unmultiplied(220, 38, 38, 54),
            info: Color32::from_rgb(37, 99, 235),
            info_soft: Color32::from_rgba_unmultiplied(37, 99, 235, 16),
            overlay: Color32::from_black_alpha(88),
            shadow: Color32::from_black_alpha(28),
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
    visuals.window_fill = t.card;
    visuals.window_stroke = Stroke::new(1.0, t.border);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_shadow = Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: t.shadow,
    };
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_MD);
    visuals.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: t.shadow,
    };
    visuals.faint_bg_color = t.panel_alt;
    visuals.extreme_bg_color = t.panel_alt;
    visuals.code_bg_color = t.panel_alt;
    visuals.hyperlink_color = t.accent;
    visuals.warn_fg_color = t.warning;
    visuals.error_fg_color = t.danger;
    visuals.selection.bg_fill = t.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, t.accent);

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = t.panel;
    widgets.noninteractive.weak_bg_fill = t.panel;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text_muted);
    widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_SM);

    widgets.inactive.bg_fill = t.card;
    widgets.inactive.weak_bg_fill = t.panel_alt;
    widgets.inactive.bg_stroke = Stroke::new(1.0, t.border);
    widgets.inactive.fg_stroke = Stroke::new(1.0, t.text);
    widgets.inactive.corner_radius = CornerRadius::same(RADIUS_SM);

    widgets.hovered.bg_fill = t.panel_alt;
    widgets.hovered.weak_bg_fill = t.panel_hover;
    widgets.hovered.bg_stroke = Stroke::new(1.0, t.border_strong);
    widgets.hovered.fg_stroke = Stroke::new(1.0, t.text);
    widgets.hovered.corner_radius = CornerRadius::same(RADIUS_SM);

    widgets.active.bg_fill = t.panel_alt;
    widgets.active.weak_bg_fill = t.panel_hover;
    widgets.active.bg_stroke = Stroke::new(1.0, t.accent_border);
    widgets.active.fg_stroke = Stroke::new(1.0, t.text);
    widgets.active.corner_radius = CornerRadius::same(RADIUS_SM);

    widgets.open = widgets.hovered;
    visuals
}

fn configure_style(style: &mut Style, _t: &Tokens) {
    style.animation_time = 0.12;
    style.spacing.item_spacing = egui::vec2(SPACE_2, SPACE_2);
    style.spacing.button_padding = egui::vec2(SPACE_3, 6.0);
    style.spacing.interact_size = egui::vec2(32.0, CONTROL_HEIGHT);
    style.spacing.window_margin = Margin::same(12);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.indent = 16.0;
    style.spacing.combo_width = 200.0;
    style.spacing.text_edit_width = 260.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating_width = 4.0;
    style.spacing.scroll.floating_allocated_width = 0.0;
    style.spacing.scroll.dormant_handle_opacity = 0.0;
    style.spacing.scroll.active_handle_opacity = 0.45;
    style.spacing.scroll.interact_handle_opacity = 0.75;

    style
        .text_styles
        .insert(TextStyle::Small, fonts::regular(11.0));
    style
        .text_styles
        .insert(TextStyle::Body, fonts::regular(13.0));
    style
        .text_styles
        .insert(TextStyle::Button, fonts::medium(13.0));
    style
        .text_styles
        .insert(TextStyle::Heading, fonts::semibold(20.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, fonts::mono(12.5));
}
