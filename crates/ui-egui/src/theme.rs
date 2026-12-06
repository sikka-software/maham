//! Design tokens and egui style installation.
//!
//! The visual language is shadcn-inspired: neutral zinc surfaces, one brand
//! accent used sparingly, hairline borders, 6-10px radii, and a strict 4px
//! spacing scale. Components read these tokens rather than hard-coding colours
//! or paddings.

use egui::{
    epaint::Shadow, Color32, Context, CornerRadius, Margin, Stroke, Style, TextStyle,
    Theme as EguiTheme, ThemePreference, Visuals,
};
use maham_engine::{Priority, Status, Task, Theme as AppTheme};
use serde::{Deserialize, Serialize};

use crate::fonts;

// Spacing scale (4px base unit).
pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_5: f32 = 20.0;
pub const SPACE_6: f32 = 24.0;

// Shared component sizes.
pub const CONTROL_HEIGHT: f32 = 32.0;
pub const ICON_BUTTON_SIZE: f32 = 28.0;

// ClickUp desktop shell measurements, read from the 1920x1040 client area.
pub const TITLE_BAR_HEIGHT: f32 = 23.0;
pub const MENU_BAR_HEIGHT: f32 = 26.0;
pub const WORKSPACE_BAR_HEIGHT: f32 = 42.0;
/// The strip between the workspace bar and the content panels. ClickUp keeps
/// its recent-item chips there and starts the rail, sidebar, and task panel
/// 28 px below the workspace bar.
pub const RECENT_STRIP_HEIGHT: f32 = 28.0;
/// Width of the icon rail panel, including the 6 px canvas gutter on each
/// side. The painted rail is 52 px wide.
pub const RAIL_WIDTH: f32 = 64.0;
pub const SIDEBAR_WIDTH: f32 = 256.0;
pub const SIDEBAR_ROW_HEIGHT: f32 = 30.0;
pub const INSPECTOR_WIDTH: f32 = 601.0;
/// Wide task panel used by the Labs experiment, about 18% wider.
pub const INSPECTOR_WIDTH_WIDE: f32 = INSPECTOR_WIDTH * 1.18;

pub const RADIUS_SM: u8 = 4;
pub const RADIUS_MD: u8 = 6;
pub const RADIUS_LG: u8 = 8;
pub const RADIUS_XL: u8 = 10;

/// The brand colour used for buttons, selections, and highlights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentScheme {
    #[default]
    Violet,
    Blue,
    Teal,
    Green,
    Amber,
    Rose,
}

impl AccentScheme {
    pub const ALL: [AccentScheme; 6] = [
        AccentScheme::Violet,
        AccentScheme::Blue,
        AccentScheme::Teal,
        AccentScheme::Green,
        AccentScheme::Amber,
        AccentScheme::Rose,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AccentScheme::Violet => "Violet",
            AccentScheme::Blue => "Blue",
            AccentScheme::Teal => "Teal",
            AccentScheme::Green => "Green",
            AccentScheme::Amber => "Amber",
            AccentScheme::Rose => "Rose",
        }
    }

    /// The representative colour shown in settings.
    pub fn color(self, dark: bool) -> Color32 {
        self.colors(dark).0
    }

    fn colors(self, dark: bool) -> (Color32, Color32) {
        match (self, dark) {
            (AccentScheme::Violet, true) => (rgb(123, 104, 238), rgb(140, 123, 255)),
            (AccentScheme::Violet, false) => (rgb(123, 104, 238), rgb(101, 84, 224)),
            (AccentScheme::Blue, true) => (rgb(59, 130, 246), rgb(96, 165, 250)),
            (AccentScheme::Blue, false) => (rgb(37, 99, 235), rgb(29, 78, 216)),
            (AccentScheme::Teal, true) => (rgb(20, 184, 166), rgb(45, 212, 191)),
            (AccentScheme::Teal, false) => (rgb(13, 148, 136), rgb(15, 118, 110)),
            (AccentScheme::Green, true) => (rgb(5, 150, 105), rgb(16, 185, 129)),
            (AccentScheme::Green, false) => (rgb(5, 150, 105), rgb(4, 120, 87)),
            (AccentScheme::Amber, true) => (rgb(217, 119, 6), rgb(245, 158, 11)),
            (AccentScheme::Amber, false) => (rgb(180, 83, 9), rgb(146, 64, 14)),
            (AccentScheme::Rose, true) => (rgb(225, 29, 72), rgb(244, 63, 94)),
            (AccentScheme::Rose, false) => (rgb(225, 29, 72), rgb(190, 18, 60)),
        }
    }

    fn on_accent(self, dark: bool) -> Color32 {
        match (self, dark) {
            (AccentScheme::Teal | AccentScheme::Green, _) => Color32::from_rgb(9, 9, 11),
            (AccentScheme::Amber, true) => Color32::from_rgb(9, 9, 11),
            _ => Color32::WHITE,
        }
    }
}

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub dark: bool,
    /// Whether the palette was strengthened for low-vision use.
    pub high_contrast: bool,
    /// Stroke width for focus rings and selection outlines.
    pub outline_width: f32,
    /// The application canvas.
    pub bg: Color32,
    /// The custom title bar above the menu.
    pub chrome_title: Color32,
    /// The menu strip under the title bar.
    pub chrome_menu: Color32,
    /// Notification badges on the icon rail.
    pub badge: Color32,
    /// Sidebar and inspector chrome.
    pub panel: Color32,
    /// Raised cards, task rows, inputs on a muted surface.
    pub card: Color32,
    /// Muted surface used for inputs, hovers, and secondary fills.
    pub panel_alt: Color32,
    pub panel_hover: Color32,
    /// Search field fill.
    pub input: Color32,
    /// Workspace switcher pill and recent-item chips.
    pub pill: Color32,
    pub pill_border: Color32,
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
    pub fn for_theme(theme: AppTheme, accent: AccentScheme, high_contrast: bool) -> Self {
        match theme {
            AppTheme::Dark => Self::dark_palette(accent, high_contrast),
            AppTheme::Light => Self::light_palette(accent, high_contrast),
        }
    }

    fn dark_palette(accent: AccentScheme, high_contrast: bool) -> Self {
        let scheme = accent;
        let (accent, accent_hover) = scheme.colors(true);
        let mut tokens = Self {
            dark: true,
            high_contrast: false,
            outline_width: 1.0,
            bg: Color32::from_rgb(17, 17, 17),
            chrome_title: Color32::BLACK,
            chrome_menu: Color32::from_rgb(31, 31, 31),
            badge: Color32::from_rgb(233, 61, 130),
            panel: Color32::from_rgb(25, 25, 25),
            card: Color32::from_rgb(25, 25, 25),
            panel_alt: Color32::from_rgb(31, 31, 31),
            panel_hover: Color32::from_rgb(38, 38, 38),
            input: Color32::from_rgb(42, 42, 42),
            pill: Color32::from_rgb(34, 34, 34),
            pill_border: Color32::from_rgb(42, 42, 42),
            border: Color32::from_rgb(42, 42, 42),
            border_strong: Color32::from_rgb(58, 58, 58),
            text: Color32::from_rgb(238, 238, 238),
            text_muted: Color32::from_rgb(180, 180, 180),
            text_faint: Color32::from_rgb(123, 123, 123),
            accent,
            accent_hover,
            accent_soft: Self::with_alpha(accent, 30),
            accent_border: Self::with_alpha(accent, 96),
            on_accent: scheme.on_accent(true),
            success: Color32::from_rgb(46, 204, 113),
            warning: Color32::from_rgb(249, 214, 72),
            warning_soft: Color32::from_rgba_unmultiplied(249, 214, 72, 26),
            danger: Color32::from_rgb(255, 133, 137),
            danger_soft: Color32::from_rgba_unmultiplied(255, 133, 137, 26),
            danger_border: Color32::from_rgba_unmultiplied(255, 133, 137, 80),
            info: Color32::from_rgb(95, 95, 255),
            info_soft: Color32::from_rgba_unmultiplied(95, 95, 255, 26),
            overlay: Color32::from_black_alpha(176),
            shadow: Color32::from_black_alpha(120),
        };
        if high_contrast {
            tokens.apply_high_contrast();
        }
        tokens
    }

    fn light_palette(accent: AccentScheme, high_contrast: bool) -> Self {
        let scheme = accent;
        let (accent, accent_hover) = scheme.colors(false);
        let mut tokens = Self {
            dark: false,
            high_contrast: false,
            outline_width: 1.0,
            bg: Color32::WHITE,
            chrome_title: Color32::from_rgb(243, 243, 243),
            chrome_menu: Color32::WHITE,
            badge: Color32::from_rgb(233, 61, 130),
            panel: Color32::from_rgb(247, 247, 247),
            card: Color32::WHITE,
            panel_alt: Color32::from_rgb(240, 240, 240),
            panel_hover: Color32::from_rgb(232, 232, 232),
            input: Color32::from_rgb(240, 240, 240),
            pill: Color32::from_rgb(235, 235, 235),
            pill_border: Color32::from_rgb(212, 212, 212),
            border: Color32::from_rgb(228, 228, 228),
            border_strong: Color32::from_rgb(212, 212, 212),
            text: Color32::from_rgb(30, 30, 30),
            text_muted: Color32::from_rgb(102, 102, 102),
            text_faint: Color32::from_rgb(153, 153, 153),
            accent,
            accent_hover,
            accent_soft: Self::with_alpha(accent, 20),
            accent_border: Self::with_alpha(accent, 64),
            on_accent: scheme.on_accent(false),
            success: Color32::from_rgb(31, 157, 85),
            warning: Color32::from_rgb(183, 121, 31),
            warning_soft: Color32::from_rgba_unmultiplied(183, 121, 31, 16),
            danger: Color32::from_rgb(198, 42, 47),
            danger_soft: Color32::from_rgba_unmultiplied(198, 42, 47, 16),
            danger_border: Color32::from_rgba_unmultiplied(214, 69, 69, 54),
            info: Color32::from_rgb(79, 70, 229),
            info_soft: Color32::from_rgba_unmultiplied(79, 70, 229, 16),
            overlay: Color32::from_black_alpha(88),
            shadow: Color32::from_black_alpha(36),
        };
        if high_contrast {
            tokens.apply_high_contrast();
        }
        tokens
    }

    /// Strengthens the shared palette without changing the hue family.
    ///
    /// Every surface, border, text tone, and selection fill moves further from
    /// its neighbour, so the shell, table, board, task panel, menus, modals,
    /// inputs, and disabled states all inherit the change from the same tokens.
    fn apply_high_contrast(&mut self) {
        self.high_contrast = true;
        self.outline_width = 2.0;
        if self.dark {
            self.bg = Color32::BLACK;
            self.chrome_title = Color32::BLACK;
            self.chrome_menu = Color32::from_rgb(12, 12, 12);
            self.panel = Color32::from_rgb(22, 22, 22);
            self.card = Color32::from_rgb(28, 28, 28);
            self.panel_alt = Color32::from_rgb(44, 44, 44);
            self.panel_hover = Color32::from_rgb(60, 60, 60);
            self.input = Color32::from_rgb(52, 52, 52);
            self.pill = Color32::from_rgb(44, 44, 44);
            self.pill_border = Color32::from_rgb(110, 110, 110);
            self.border = Color32::from_rgb(100, 100, 100);
            self.border_strong = Color32::from_rgb(150, 150, 150);
            self.text = Color32::WHITE;
            self.text_muted = Color32::from_rgb(226, 226, 226);
            self.text_faint = Color32::from_rgb(178, 178, 178);
            self.accent_soft = Self::with_alpha(self.accent, 64);
            self.accent_border = Self::with_alpha(self.accent, 180);
            self.warning_soft = Self::with_alpha(self.warning, 48);
            self.danger_soft = Self::with_alpha(self.danger, 48);
            self.danger_border = Self::with_alpha(self.danger, 160);
            self.info_soft = Self::with_alpha(self.info, 48);
            self.overlay = Color32::from_black_alpha(220);
            self.shadow = Color32::from_black_alpha(160);
        } else {
            self.bg = Color32::WHITE;
            self.chrome_title = Color32::from_rgb(235, 235, 235);
            self.chrome_menu = Color32::WHITE;
            self.panel = Color32::from_rgb(234, 234, 234);
            self.card = Color32::WHITE;
            self.panel_alt = Color32::from_rgb(226, 226, 226);
            self.panel_hover = Color32::from_rgb(214, 214, 214);
            self.input = Color32::from_rgb(224, 224, 224);
            self.pill = Color32::from_rgb(226, 226, 226);
            self.pill_border = Color32::from_rgb(140, 140, 140);
            self.border = Color32::from_rgb(156, 156, 156);
            self.border_strong = Color32::from_rgb(110, 110, 110);
            self.text = Color32::BLACK;
            self.text_muted = Color32::from_rgb(40, 40, 40);
            self.text_faint = Color32::from_rgb(80, 80, 80);
            self.accent_soft = Self::with_alpha(self.accent, 52);
            self.accent_border = Self::with_alpha(self.accent, 150);
            self.warning_soft = Self::with_alpha(self.warning, 32);
            self.danger_soft = Self::with_alpha(self.danger, 32);
            self.danger_border = Self::with_alpha(self.danger, 140);
            self.info_soft = Self::with_alpha(self.info, 32);
            self.overlay = Color32::from_black_alpha(130);
            self.shadow = Color32::from_black_alpha(60);
        }
    }

    pub fn priority_color(&self, priority: Priority) -> Color32 {
        match priority {
            Priority::Urgent => self.danger,
            Priority::High => self.warning,
            Priority::Normal => self.info,
            Priority::Low => Color32::from_rgb(138, 138, 138),
            Priority::None => self.text_faint,
        }
    }

    pub fn priority_soft(&self, priority: Priority) -> Color32 {
        match priority {
            Priority::Urgent => self.danger_soft,
            Priority::High => self.warning_soft,
            Priority::Normal => self.info_soft,
            Priority::Low => self.panel_alt,
            Priority::None => self.panel_alt,
        }
    }

    pub fn status_color(&self, status: Status) -> Color32 {
        match status {
            Status::Todo => Color32::from_rgb(138, 138, 138),
            Status::InProgress => self.info,
            Status::Done => self.success,
        }
    }

    /// Colour for a task's catalogue status, falling back to its kind.
    pub fn task_status_color(&self, task: &Task) -> Color32 {
        parse_hex_color(&task.status_color).unwrap_or_else(|| self.status_color(task.status_kind))
    }

    pub fn status_def_color(&self, status: &maham_engine::StatusDef) -> Color32 {
        parse_hex_color(&status.color).unwrap_or_else(|| self.status_color(status.kind))
    }

    pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
    }
}

/// Installs both theme styles and switches egui to the requested one.
pub fn apply(ctx: &Context, theme: AppTheme, accent: AccentScheme, high_contrast: bool) {
    let preference = match theme {
        AppTheme::Dark => ThemePreference::Dark,
        AppTheme::Light => ThemePreference::Light,
    };
    ctx.set_theme(preference);

    for (egui_theme, app_theme) in [
        (EguiTheme::Dark, AppTheme::Dark),
        (EguiTheme::Light, AppTheme::Light),
    ] {
        let tokens = Tokens::for_theme(app_theme, accent, high_contrast);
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
    let line = if t.high_contrast { 1.5 } else { 1.0 };

    visuals.dark_mode = t.dark;
    visuals.override_text_color = Some(t.text);
    visuals.panel_fill = t.bg;
    visuals.window_fill = t.card;
    visuals.window_stroke = Stroke::new(line, t.border_strong);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_shadow = Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: t.shadow,
    };
    // ClickUp: 12 px menu radius with a soft two-layer elevation shadow.
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(64),
    };
    visuals.faint_bg_color = t.panel_alt;
    visuals.extreme_bg_color = t.panel_alt;
    visuals.code_bg_color = t.panel_alt;
    visuals.hyperlink_color = t.accent;
    visuals.warn_fg_color = t.warning;
    visuals.error_fg_color = t.danger;
    visuals.selection.bg_fill = t.accent_soft;
    visuals.selection.stroke = Stroke::new(t.outline_width, t.accent);

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = t.panel;
    widgets.noninteractive.weak_bg_fill = t.panel;
    widgets.noninteractive.bg_stroke = Stroke::new(line, t.border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text_muted);
    widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_SM);

    widgets.inactive.bg_fill = t.card;
    widgets.inactive.weak_bg_fill = t.panel_alt;
    widgets.inactive.bg_stroke = Stroke::new(line, t.border);
    widgets.inactive.fg_stroke = Stroke::new(1.0, t.text);
    widgets.inactive.corner_radius = CornerRadius::same(RADIUS_SM);

    widgets.hovered.bg_fill = t.panel_alt;
    widgets.hovered.weak_bg_fill = t.panel_hover;
    widgets.hovered.bg_stroke = Stroke::new(line, t.border_strong);
    widgets.hovered.fg_stroke = Stroke::new(1.0, t.text);
    widgets.hovered.corner_radius = CornerRadius::same(RADIUS_SM);

    widgets.active.bg_fill = t.panel_alt;
    widgets.active.weak_bg_fill = t.panel_hover;
    widgets.active.bg_stroke = Stroke::new(t.outline_width, t.accent_border);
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
    style.spacing.menu_margin = Margin {
        left: 0,
        right: 0,
        top: 8,
        bottom: 8,
    };
    style.spacing.indent = 16.0;
    style.spacing.combo_width = 200.0;
    style.spacing.text_edit_width = 260.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating_width = 6.0;
    style.spacing.scroll.floating_allocated_width = 0.0;
    style.spacing.scroll.dormant_handle_opacity = 0.0;
    style.spacing.scroll.active_handle_opacity = 0.65;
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

pub(crate) fn parse_color(raw: &str) -> Option<Color32> {
    parse_hex_color(raw)
}

fn parse_hex_color(raw: &str) -> Option<Color32> {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(Color32::from_rgb(
        ((value >> 16) & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        (value & 0xFF) as u8,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG relative luminance for an opaque sRGB colour.
    fn luminance(color: Color32) -> f32 {
        fn channel(value: u8) -> f32 {
            let value = value as f32 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f32 {
        let (lighter, darker) = {
            let (a, b) = (luminance(a), luminance(b));
            if a >= b {
                (a, b)
            } else {
                (b, a)
            }
        };
        (lighter + 0.05) / (darker + 0.05)
    }

    #[test]
    fn high_contrast_strengthens_both_palettes() {
        for theme in [AppTheme::Light, AppTheme::Dark] {
            let normal = Tokens::for_theme(theme, AccentScheme::Violet, false);
            let contrast = Tokens::for_theme(theme, AccentScheme::Violet, true);

            assert!(!normal.high_contrast);
            assert!(contrast.high_contrast);
            assert!(contrast.outline_width > normal.outline_width);
            assert!(
                contrast_ratio(contrast.text, contrast.bg) > contrast_ratio(normal.text, normal.bg),
                "text contrast should increase in {theme:?}"
            );
            assert!(
                contrast_ratio(contrast.text_muted, contrast.bg)
                    > contrast_ratio(normal.text_muted, normal.bg),
                "muted text contrast should increase in {theme:?}"
            );
            assert!(
                contrast_ratio(contrast.border, contrast.card)
                    > contrast_ratio(normal.border, normal.card),
                "border contrast should increase in {theme:?}"
            );
            assert!(
                contrast_ratio(contrast.border_strong, contrast.card)
                    > contrast_ratio(normal.border_strong, normal.card),
                "strong border contrast should increase in {theme:?}"
            );
            assert!(
                contrast_ratio(contrast.panel, contrast.bg)
                    > contrast_ratio(normal.panel, normal.bg),
                "panel separation should increase in {theme:?}"
            );
            assert!(
                contrast.accent_border.a() > normal.accent_border.a(),
                "selection outline should be more opaque in {theme:?}"
            );
            assert!(
                contrast.accent_soft.a() > normal.accent_soft.a(),
                "selection fill should be more opaque in {theme:?}"
            );
        }
    }
}
