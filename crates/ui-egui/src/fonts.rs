//! Bundled typography.
//!
//! The desktop build prefers the operating system UI face (Segoe UI on Windows,
//! which is what ClickUp renders with). The web build and other platforms fall
//! back to the bundled IBM Plex Sans, which is SIL Open Font License (see
//! `assets/fonts/OFL-*.txt`). IBM Plex Mono stays bundled for Markdown.

use std::sync::{Arc, LazyLock};

use egui::{FontData, FontDefinitions, FontFamily, FontId};

pub const SANS_REGULAR: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf");
pub const SANS_MEDIUM: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf");
pub const SANS_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf");
/// Arabic-script fallbacks with the same Plex design and OFL licence. Windows
/// resolves Arabic through Segoe UI; these keep WebAssembly and other
/// platforms from rendering Arabic as tofu.
pub const SANS_ARABIC_REGULAR: &[u8] =
    include_bytes!("../assets/fonts/IBMPlexSansArabic-Regular.ttf");
pub const SANS_ARABIC_SEMIBOLD: &[u8] =
    include_bytes!("../assets/fonts/IBMPlexSansArabic-SemiBold.ttf");
pub const MONO_REGULAR: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf");
pub const MONO_MEDIUM: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Medium.ttf");

static MEDIUM_FAMILY: LazyLock<FontFamily> =
    LazyLock::new(|| FontFamily::Name("maham-medium".into()));
static SEMIBOLD_FAMILY: LazyLock<FontFamily> =
    LazyLock::new(|| FontFamily::Name("maham-semibold".into()));
static ICON_FAMILY: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("maham-icons".into()));

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, MEDIUM_FAMILY.clone())
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, SEMIBOLD_FAMILY.clone())
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// The Lucide icon font. Icons are glyphs, so they tint with the text colour
/// and stay crisp at any size without an SVG rasterizer.
pub fn icon(size: f32) -> FontId {
    FontId::new(size, ICON_FAMILY.clone())
}

/// The UI face ClickUp uses on Windows: Segoe UI regular + semibold.
///
/// The fonts are read from the operating system at runtime; nothing is
/// redistributed. Other platforms use the bundled Plex faces for now.
#[cfg(target_os = "windows")]
fn system_ui_fonts() -> Option<(FontData, FontData)> {
    let dir = std::path::Path::new("C:/Windows/Fonts");
    let regular = std::fs::read(dir.join("segoeui.ttf")).ok()?;
    let semibold = std::fs::read(dir.join("seguisb.ttf")).ok()?;
    Some((
        FontData::from_owned(regular),
        FontData::from_owned(semibold),
    ))
}

#[cfg(not(target_os = "windows"))]
fn system_ui_fonts() -> Option<(FontData, FontData)> {
    None
}

/// Windows ships the symbols and emoji in separate faces. Adding them as
/// fallbacks keeps the custom UI typeface from turning `✓`, `×` or arrows into
/// tofu, which is also how the ClickUp desktop renderer behaves.
#[cfg(target_os = "windows")]
fn system_symbol_fonts() -> Vec<(&'static str, FontData)> {
    let dir = std::path::Path::new("C:/Windows/Fonts");
    let mut fonts = Vec::new();
    for (name, file) in [("ui-symbols", "seguisym.ttf"), ("ui-emoji", "seguiemj.ttf")] {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            fonts.push((name, FontData::from_owned(bytes)));
        }
    }
    fonts
}

#[cfg(not(target_os = "windows"))]
fn system_symbol_fonts() -> Vec<(&'static str, FontData)> {
    Vec::new()
}

/// Installs the UI families while keeping egui's default fallbacks so symbols
/// and emoji outside the UI face still render.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let fallback_proportional = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let fallback_monospace = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let insert = |fonts: &mut FontDefinitions, name: &str, data: FontData| {
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
    };

    insert(
        &mut fonts,
        "plex-sans-arabic",
        FontData::from_static(SANS_ARABIC_REGULAR),
    );
    insert(
        &mut fonts,
        "plex-sans-arabic-semibold",
        FontData::from_static(SANS_ARABIC_SEMIBOLD),
    );

    let (regular_family, medium_family, semibold_family) =
        if let Some((regular, semibold)) = system_ui_fonts() {
            insert(&mut fonts, "ui-regular", regular);
            insert(&mut fonts, "ui-semibold", semibold);
            let symbols: Vec<String> = system_symbol_fonts()
                .into_iter()
                .map(|(name, data)| {
                    insert(&mut fonts, name, data);
                    name.to_owned()
                })
                .collect();

            let mut regular_family = vec!["ui-regular".to_owned()];
            regular_family.extend(fallback_proportional.clone());
            regular_family.extend(symbols.clone());
            regular_family.push("plex-sans-arabic".to_owned());
            let mut medium_family = vec!["ui-semibold".to_owned(), "ui-regular".to_owned()];
            medium_family.extend(fallback_proportional.clone());
            medium_family.extend(symbols.clone());
            medium_family.push("plex-sans-arabic".to_owned());
            let mut semibold_family = vec!["ui-semibold".to_owned()];
            semibold_family.extend(fallback_proportional.clone());
            semibold_family.extend(symbols);
            semibold_family.push("plex-sans-arabic".to_owned());
            (regular_family, medium_family, semibold_family)
        } else {
            insert(&mut fonts, "plex-sans", FontData::from_static(SANS_REGULAR));
            insert(
                &mut fonts,
                "plex-sans-medium",
                FontData::from_static(SANS_MEDIUM),
            );
            insert(
                &mut fonts,
                "plex-sans-semibold",
                FontData::from_static(SANS_SEMIBOLD),
            );

            let mut regular_family = vec!["plex-sans".to_owned(), "plex-sans-arabic".to_owned()];
            regular_family.extend(fallback_proportional.clone());
            let mut medium_family = vec![
                "plex-sans-medium".to_owned(),
                "plex-sans".to_owned(),
                "plex-sans-arabic".to_owned(),
            ];
            medium_family.extend(fallback_proportional.clone());
            let mut semibold_family = vec![
                "plex-sans-semibold".to_owned(),
                "plex-sans".to_owned(),
                "plex-sans-arabic-semibold".to_owned(),
                "plex-sans-arabic".to_owned(),
            ];
            semibold_family.extend(fallback_proportional.clone());
            (regular_family, medium_family, semibold_family)
        };

    insert(&mut fonts, "plex-mono", FontData::from_static(MONO_REGULAR));
    insert(
        &mut fonts,
        "plex-mono-medium",
        FontData::from_static(MONO_MEDIUM),
    );

    fonts
        .families
        .insert(FontFamily::Proportional, regular_family);
    fonts.families.insert(MEDIUM_FAMILY.clone(), medium_family);
    fonts
        .families
        .insert(SEMIBOLD_FAMILY.clone(), semibold_family);

    let mut monospace = vec!["plex-mono".to_owned()];
    monospace.extend(fallback_monospace);
    monospace.push("plex-sans-arabic".to_owned());
    fonts.families.insert(FontFamily::Monospace, monospace);

    fonts.font_data.insert(
        "lucide".to_owned(),
        Arc::new(FontData::from_static(lucide_icons::LUCIDE_FONT_BYTES)),
    );
    fonts
        .families
        .insert(ICON_FAMILY.clone(), vec!["lucide".to_owned()]);

    ctx.set_fonts(fonts);
}
