//! Bundled typography.
//!
//! IBM Plex Sans is the UI face; IBM Plex Mono is used for the Markdown
//! editor. Both are SIL Open Font License (see `assets/fonts/OFL-*.txt`).

use std::sync::{Arc, LazyLock};

use egui::{FontData, FontDefinitions, FontFamily, FontId};

pub const SANS_REGULAR: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf");
pub const SANS_MEDIUM: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf");
pub const SANS_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf");
pub const MONO_REGULAR: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf");
pub const MONO_MEDIUM: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Medium.ttf");

static MEDIUM_FAMILY: LazyLock<FontFamily> =
    LazyLock::new(|| FontFamily::Name("maham-medium".into()));
static SEMIBOLD_FAMILY: LazyLock<FontFamily> =
    LazyLock::new(|| FontFamily::Name("maham-semibold".into()));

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

/// Installs the bundled families while keeping egui's default fallbacks so
/// symbols and emoji outside IBM Plex still render.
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

    let insert = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    insert(&mut fonts, "plex-sans", SANS_REGULAR);
    insert(&mut fonts, "plex-sans-medium", SANS_MEDIUM);
    insert(&mut fonts, "plex-sans-semibold", SANS_SEMIBOLD);
    insert(&mut fonts, "plex-mono", MONO_REGULAR);
    insert(&mut fonts, "plex-mono-medium", MONO_MEDIUM);

    let mut proportional = vec!["plex-sans".to_owned()];
    proportional.extend(fallback_proportional.clone());
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);

    let mut monospace = vec!["plex-mono".to_owned()];
    monospace.extend(fallback_monospace.clone());
    fonts.families.insert(FontFamily::Monospace, monospace);

    let mut medium = vec!["plex-sans-medium".to_owned(), "plex-sans".to_owned()];
    medium.extend(fallback_proportional.clone());
    fonts.families.insert(MEDIUM_FAMILY.clone(), medium);

    let mut semibold = vec!["plex-sans-semibold".to_owned(), "plex-sans".to_owned()];
    semibold.extend(fallback_proportional);
    fonts.families.insert(SEMIBOLD_FAMILY.clone(), semibold);

    ctx.set_fonts(fonts);
}
