//! Headless visual lab for Maham's egui frontend.
//!
//! Runs the real [`MahamApp`] in an offscreen egui harness, so there is no
//! window and no operating-system cursor involved. Widgets are found through
//! AccessKit (the same tree screen readers use) and clicked by name, which is
//! both faster and less brittle than moving a real mouse.
//!
//! ```text
//! cargo run -p maham-ui --features ui-lab --example ui_lab -- \
//!     --script target/ui-lab/script.txt --out target/ui-lab
//! ```
//!
//! A script is a line-oriented list of steps:
//!
//! ```text
//! # comments are ignored
//! resize 1440x900
//! click "New task"
//! type "Buy oat milk"
//! key Enter
//! shot after-create
//! ```
//!
//! Screenshots are written to the `--out` directory (default
//! `target/ui-lab`). Run with `--dump` to print the accessible widget tree.

#![cfg(feature = "ui-lab")]

use std::path::{Path, PathBuf};

use eframe::egui;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use egui_kittest::Harness;
use maham_engine::Engine;
use maham_ui::{MahamApp, Platform};

/// Platform hooks for the lab: a fixed workspace, real desktop preferences,
/// and no persistence (so experiments never overwrite user settings).
struct LabPlatform {
    workspace: Option<PathBuf>,
    preferences: Option<String>,
    /// Fake newer release tag from `MAHAM_UI_FAKE_UPDATE`, for banner shots.
    fake_update: Option<String>,
    pending_update: Option<Result<Option<String>, String>>,
}

impl Platform for LabPlatform {
    fn supports_folder_picking(&self) -> bool {
        false
    }

    fn supports_update_checks(&self) -> bool {
        self.fake_update.is_some()
    }

    fn begin_update_check(&mut self) {
        self.pending_update = Some(Ok(self.fake_update.clone()));
    }

    fn poll_update_check(&mut self) -> Option<Result<Option<String>, String>> {
        self.pending_update.take()
    }

    fn update_via_reload(&self) -> bool {
        std::env::var_os("MAHAM_UI_FAKE_UPDATE_RELOAD").is_some()
    }

    fn reload_for_update(&mut self) -> bool {
        // The lab has no page to reload; report success so the banner
        // action path stays exercised.
        true
    }

    fn supports_file_export(&self) -> bool {
        true
    }

    fn pick_export_folder(&mut self) -> Option<PathBuf> {
        Some(PathBuf::from("target/ui-lab/backups-export"))
    }

    fn supports_text_save(&self) -> bool {
        true
    }

    fn save_text_file(&mut self, suggested_name: &str, contents: &str) -> Option<PathBuf> {
        let path = PathBuf::from("target/ui-lab").join(suggested_name);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&path, contents).ok()?;
        Some(path)
    }

    fn last_workspace(&mut self) -> Option<PathBuf> {
        self.workspace.take()
    }

    fn load_preferences(&mut self) -> Option<String> {
        self.preferences.clone()
    }

    fn preferences_path(&self) -> Option<PathBuf> {
        // A neutral demo path keeps a developer's username out of checked-in
        // UI-lab screenshots. The desktop platform reports the real file.
        #[cfg(target_os = "windows")]
        {
            Some(PathBuf::from(
                r"C:\Users\Alex\AppData\Roaming\Maham\preferences.json",
            ))
        }
        #[cfg(not(target_os = "windows"))]
        {
            Some(PathBuf::from("/home/alex/.config/maham/preferences.json"))
        }
    }
}

struct Args {
    workspace: Option<PathBuf>,
    script: Option<PathBuf>,
    out_dir: PathBuf,
    shot: Option<PathBuf>,
    size: egui::Vec2,
    scale: f32,
    dump: bool,
    cursor: bool,
    theme: Option<String>,
    contrast: bool,
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut args = Self {
            workspace: std::env::var_os("MAHAM_UI_WORKSPACE").map(PathBuf::from),
            script: None,
            out_dir: PathBuf::from("target/ui-lab"),
            shot: None,
            size: egui::vec2(1920.0, 1040.0),
            scale: 1.0,
            dump: false,
            cursor: false,
            theme: None,
            contrast: false,
        };

        let mut iter = std::env::args().skip(1);
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--workspace" => args.workspace = Some(next_path(&mut iter, "--workspace")?),
                "--script" => args.script = Some(next_path(&mut iter, "--script")?),
                "--out" => args.out_dir = PathBuf::from(next(&mut iter, "--out")?),
                "--shot" => args.shot = Some(PathBuf::from(next(&mut iter, "--shot")?)),
                "--dump" => args.dump = true,
                "--cursor" => args.cursor = true,
                "--theme" => args.theme = Some(next(&mut iter, "--theme")?),
                "--contrast" => args.contrast = true,
                "--size" => {
                    let value = next(&mut iter, "--size")?;
                    let (width, height) = value
                        .split_once(['x', 'X'])
                        .ok_or_else(|| format!("--size expects WIDTHxHEIGHT, got {value:?}"))?;
                    args.size = egui::vec2(
                        width.parse().map_err(|_| format!("bad width {width:?}"))?,
                        height
                            .parse()
                            .map_err(|_| format!("bad height {height:?}"))?,
                    );
                }
                "--scale" => {
                    args.scale = next(&mut iter, "--scale")?
                        .parse()
                        .map_err(|_| "--scale expects a number".to_owned())?;
                }
                "--help" | "-h" => {
                    println!(
                        "Usage: ui_lab [--workspace DIR] [--script FILE] [--out DIR] [--shot FILE]\n\
                         \x20            [--size WIDTHxHEIGHT] [--scale FACTOR] [--dump] [--cursor]\n\
                         \n\
                         Without --script the lab opens the workspace (or the demo workspace)\n\
                         and takes one screenshot."
                    );
                    std::process::exit(0);
                }
                other => return Err(format!("unknown argument {other:?}")),
            }
        }

        if let Some(workspace) = &args.workspace {
            if !workspace.is_dir() {
                return Err(format!(
                    "workspace {} is not a directory",
                    workspace.display()
                ));
            }
        }
        Ok(args)
    }
}

fn next(iter: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    iter.next().ok_or_else(|| format!("{flag} expects a value"))
}

fn next_path(iter: &mut impl Iterator<Item = String>, flag: &str) -> Result<PathBuf, String> {
    Ok(PathBuf::from(next(iter, flag)?))
}

/// Desktop preferences live next to the workspace file. Reading them makes the
/// lab render in the same theme, accent and scale as the installed app.
fn desktop_preferences() -> Option<String> {
    let appdata = std::env::var_os("APPDATA")?;
    std::fs::read_to_string(
        PathBuf::from(appdata)
            .join("Maham")
            .join("preferences.json"),
    )
    .ok()
}

fn main() {
    if let Err(message) = run() {
        eprintln!("ui_lab: {message}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    // wgpu's DX12 backend crashes (0xC0000005) when rendering offscreen
    // without a window on some Windows drivers. Vulkan is reliable here;
    // set `WGPU_BACKEND` to override (e.g. `dx12` or `gl`).
    if std::env::var_os("WGPU_BACKEND").is_none() {
        std::env::set_var("WGPU_BACKEND", "vulkan");
    }

    let args = Args::parse()?;

    if std::env::var_os("MAHAM_UI_SMOKE").is_some() {
        let mut smoke = Harness::builder()
            .with_size(egui::vec2(320.0, 120.0))
            .with_pixels_per_point(1.0)
            .wgpu()
            .build_ui(|ui| {
                ui.heading("smoke");
                ui.label("hello");
            });
        smoke.run();
        let image = smoke.render()?;
        image
            .save("target/ui-lab/smoke.png")
            .map_err(|e| e.to_string())?;
        println!("smoke ok {}x{}", image.width(), image.height());
        return Ok(());
    }

    // A real workspace exercises the file store; without one the lab uses the
    // same deterministic demo data as the browser build.
    let engine = if args.workspace.is_some() {
        Engine::new()
    } else {
        Engine::sample()
    };
    let preferences = if args.theme.is_some() || args.contrast {
        let mut value: serde_json::Value = desktop_preferences()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        if let Some(object) = value.as_object_mut() {
            if let Some(theme) = &args.theme {
                object.insert(
                    "theme".to_owned(),
                    serde_json::Value::String(theme.to_lowercase()),
                );
            }
            if args.contrast {
                object.insert("high_contrast".to_owned(), serde_json::Value::Bool(true));
            }
        }
        Some(value.to_string())
    } else {
        desktop_preferences()
    };
    let platform = LabPlatform {
        workspace: args.workspace.clone(),
        preferences,
        fake_update: std::env::var("MAHAM_UI_FAKE_UPDATE").ok().filter(|tag| !tag.is_empty()),
        pending_update: None,
    };

    let mut harness = Harness::builder()
        .with_size(args.size)
        .with_pixels_per_point(args.scale)
        // The custom-painted widgets do not all expose accessible names yet;
        // screenshots matter more than the name check while iterating.
        .with_accessibility_check(false)
        // The synthetic pointer marks where the last click landed; it is useful
        // while debugging a script but distracting in design screenshots.
        .with_render_cursor(args.cursor)
        .wgpu()
        .build_eframe(move |cc| MahamApp::new(cc, engine, Box::new(platform)));

    harness.run();
    // User content may contain emoji or rare scripts. Production draws tofu
    // for missing glyphs instead of panicking, so the lab should too.
    harness
        .ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    harness.run();

    if args.dump {
        print_tree(&harness);
    }

    match args.script {
        Some(script) => run_script(&mut harness, &script, &args.out_dir)?,
        None => {
            let path = args.shot.unwrap_or_else(|| args.out_dir.join("ui-lab.png"));
            save_shot(&mut harness, &path)?;
        }
    }

    Ok(())
}

fn run_script(
    harness: &mut Harness<'_, MahamApp>,
    script: &Path,
    out_dir: &Path,
) -> Result<(), String> {
    let source = std::fs::read_to_string(script)
        .map_err(|err| format!("could not read {}: {err}", script.display()))?;

    for (index, raw) in source.lines().enumerate() {
        let line_no = index + 1;
        // Tolerate a UTF-8 BOM from editors that add one.
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let tokens =
            tokenize(line).map_err(|err| format!("{}:{line_no}: {err}", script.display()))?;
        let Some((command, rest)) = tokens.split_first() else {
            continue;
        };

        let result = match command.as_str() {
            "click" => {
                let label = one_arg(rest, "click")?;
                run_node_action(harness, &label, 0, NodeAction::Click)
            }
            "assert_widget" => {
                let label = one_arg(rest, "assert_widget")?;
                for _ in 0..3 {
                    harness.run();
                }
                let total = harness.query_all_by_label(&label).count();
                if total == 0 {
                    Err(format!("no widget labelled {label:?}"))
                } else {
                    println!("  assert_widget {label:?}: {total} widget(s) found");
                    Ok(())
                }
            }
            "click_nth" => {
                let [label, index] = rest else {
                    return Err("click_nth expects LABEL INDEX".to_owned());
                };
                let index: usize = index
                    .parse()
                    .map_err(|_| "click_nth: bad index".to_owned())?;
                run_node_action(harness, label, index, NodeAction::Click)
            }
            "right_click" => {
                let label = one_arg(rest, "right_click")?;
                run_node_action(harness, &label, 0, NodeAction::RightClick)
            }
            "right_click_nth" => {
                let [label, index] = rest else {
                    return Err("right_click_nth expects LABEL INDEX".to_owned());
                };
                let index: usize = index
                    .parse()
                    .map_err(|_| "right_click_nth: bad index".to_owned())?;
                run_node_action(harness, label, index, NodeAction::RightClick)
            }
            "drag" => {
                let [label, dx, dy] = rest else {
                    return Err("drag expects LABEL DX DY".to_owned());
                };
                let delta = egui::vec2(
                    dx.parse().map_err(|_| "drag: bad dx".to_owned())?,
                    dy.parse().map_err(|_| "drag: bad dy".to_owned())?,
                );
                drag_node(harness, label, 0, delta)
            }
            "drag_nth" => {
                let [label, index, dx, dy] = rest else {
                    return Err("drag_nth expects LABEL INDEX DX DY".to_owned());
                };
                let index: usize = index
                    .parse()
                    .map_err(|_| "drag_nth: bad index".to_owned())?;
                let delta = egui::vec2(
                    dx.parse().map_err(|_| "drag_nth: bad dx".to_owned())?,
                    dy.parse().map_err(|_| "drag_nth: bad dy".to_owned())?,
                );
                drag_node(harness, label, index, delta)
            }
            "drag_at" => {
                let [x, y, dx, dy] = rest else {
                    return Err("drag_at expects X Y DX DY".to_owned());
                };
                let pos = egui::pos2(
                    x.parse().map_err(|_| "drag_at: bad x".to_owned())?,
                    y.parse().map_err(|_| "drag_at: bad y".to_owned())?,
                );
                let delta = egui::vec2(
                    dx.parse().map_err(|_| "drag_at: bad dx".to_owned())?,
                    dy.parse().map_err(|_| "drag_at: bad dy".to_owned())?,
                );
                drag_from(harness, pos, delta)
            }
            "press" => {
                let label = one_arg(rest, "press")?;
                press_node(harness, &label, 0)
            }
            "release_at" => {
                let [x, y] = rest else {
                    return Err("release_at expects X Y".to_owned());
                };
                let pos = egui::pos2(
                    x.parse().map_err(|_| "release_at: bad x".to_owned())?,
                    y.parse().map_err(|_| "release_at: bad y".to_owned())?,
                );
                harness.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                });
                harness.run();
                Ok(())
            }
            "scroll" => {
                let [label, dy] = rest else {
                    return Err("scroll expects LABEL DY".to_owned());
                };
                let dy = dy.parse().map_err(|_| "scroll: bad dy".to_owned())?;
                scroll_node(harness, label, dy)
            }
            "scroll_x" => {
                let [label, dx] = rest else {
                    return Err("scroll_x expects LABEL DX".to_owned());
                };
                let dx = dx.parse().map_err(|_| "scroll_x: bad dx".to_owned())?;
                scroll_node_x(harness, label, dx)
            }
            "click_contains" => {
                let text = one_arg(rest, "click_contains")?;
                harness.get_by_label_contains(&text).click();
                harness.run();
                Ok(())
            }
            "type" => {
                let text = one_arg(rest, "type")?;
                // Types into whatever currently has keyboard focus.
                harness.event(egui::Event::Text(text));
                harness.run();
                Ok(())
            }
            "focus" => {
                let label = one_arg(rest, "focus")?;
                run_node_action(harness, &label, 0, NodeAction::Focus)
            }
            "key" => {
                let name = one_arg(rest, "key")?;
                let key = parse_key(&name)?;
                harness.key_press(key);
                harness.run();
                Ok(())
            }
            "hotkey" => {
                let spec = one_arg(rest, "hotkey")?;
                let (modifiers, key) = parse_hotkey(&spec)?;
                harness.key_press_modifiers(modifiers, key);
                harness.run();
                Ok(())
            }
            "move_to" => {
                let [x, y] = rest else {
                    return Err("move_to expects X Y".to_owned());
                };
                let pos = egui::pos2(
                    x.parse().map_err(|_| "move_to: bad x".to_owned())?,
                    y.parse().map_err(|_| "move_to: bad y".to_owned())?,
                );
                harness.event(egui::Event::PointerMoved(pos));
                harness.run();
                Ok(())
            }
            "click_at" => {
                let [x, y] = rest else {
                    return Err("click_at expects X Y".to_owned());
                };
                let pos = egui::pos2(
                    x.parse().map_err(|_| "click_at: bad x".to_owned())?,
                    y.parse().map_err(|_| "click_at: bad y".to_owned())?,
                );
                harness.event(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    harness.event(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                harness.run();
                Ok(())
            }
            "right_click_at" => {
                let [x, y] = rest else {
                    return Err("right_click_at expects X Y".to_owned());
                };
                let pos = egui::pos2(
                    x.parse()
                        .map_err(|_| "right_click_at: bad x".to_owned())?,
                    y.parse()
                        .map_err(|_| "right_click_at: bad y".to_owned())?,
                );
                harness.event(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    harness.event(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Secondary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                harness.run();
                Ok(())
            }
            "hover" => {
                let label = one_arg(rest, "hover")?;
                run_node_action(harness, &label, 0, NodeAction::Hover)
            }
            "shot" => {
                let name = one_arg(rest, "shot")?;
                let path = out_dir.join(format!("{name}.png"));
                save_shot(harness, &path)?;
                Ok(())
            }
            "dump" => {
                print_tree(harness);
                Ok(())
            }
            "resize" => {
                let value = one_arg(rest, "resize")?;
                let (width, height) = value
                    .split_once(['x', 'X'])
                    .ok_or_else(|| "resize expects WIDTHxHEIGHT".to_owned())?;
                let width: f32 = width.parse().map_err(|_| "resize: bad width".to_owned())?;
                let height: f32 = height
                    .parse()
                    .map_err(|_| "resize: bad height".to_owned())?;
                harness.set_size(egui::vec2(width, height));
                harness.run();
                Ok(())
            }
            other => Err(format!("unknown step {other:?}")),
        };

        result.map_err(|err| format!("{}:{line_no}: {err}", script.display()))?;
    }

    Ok(())
}

enum NodeAction {
    Click,
    RightClick,
    Hover,
    Focus,
}

/// Acts on the n-th widget with the exact label. Clicking the first match keeps
/// scripts short when a label (such as "Settings") appears in more than one
/// place; the lab prints how many matches it saw.
fn run_node_action(
    harness: &mut Harness<'_, MahamApp>,
    label: &str,
    index: usize,
    action: NodeAction,
) -> Result<(), String> {
    // Bring the widget into view first: clicking the centre of a widget that
    // is scrolled out of its container would otherwise hit whatever covers it
    // (for example, a modal's backdrop).
    {
        let nodes: Vec<_> = harness.query_all_by_label(label).collect();
        let total = nodes.len();
        if total == 0 {
            return Err(format!("no widget labelled {label:?}"));
        }
        if total > 1 {
            println!("  {total} widgets labelled {label:?}, using #{index}");
        }
        if let Some(node) = nodes.get(index) {
            node.scroll_to_me();
        }
    }
    // Let scroll animations settle before re-querying the node position;
    // one frame can leave the click point mid-animation on the wrong widget.
    for _ in 0..6 {
        harness.run();
    }

    {
        let nodes: Vec<_> = harness.query_all_by_label(label).collect();
        let total = nodes.len();
        let node = nodes
            .into_iter()
            .nth(index)
            .ok_or_else(|| format!("only {total} widget(s) labelled {label:?}"))?;
        match action {
            NodeAction::Click => node.click(),
            NodeAction::RightClick => node.click_secondary(),
            NodeAction::Hover => node.hover(),
            NodeAction::Focus => node.focus(),
        }
    }
    harness.run();
    Ok(())
}

fn drag_node(
    harness: &mut Harness<'_, MahamApp>,
    label: &str,
    index: usize,
    delta: egui::Vec2,
) -> Result<(), String> {
    {
        let nodes: Vec<_> = harness.query_all_by_label(label).collect();
        let total = nodes.len();
        if total == 0 {
            return Err(format!("no widget labelled {label:?}"));
        }
        if total > 1 {
            println!("  {total} widgets labelled {label:?}, using #{index}");
        }
        if let Some(node) = nodes.get(index) {
            node.scroll_to_me();
        }
    }
    // Let scroll animations settle before re-querying the node position;
    // one frame can leave the click point mid-animation on the wrong widget.
    for _ in 0..6 {
        harness.run();
    }

    let center = {
        let nodes: Vec<_> = harness.query_all_by_label(label).collect();
        nodes
            .into_iter()
            .nth(index)
            .map(|node| node.rect().center())
            .ok_or_else(|| format!("no widget labelled {label:?}"))?
    };
    drag_from(harness, center, delta)
}

/// Presses the primary button on a widget without releasing it, so a script can
/// move the pointer, take a screenshot, and release separately.
fn press_node(
    harness: &mut Harness<'_, MahamApp>,
    label: &str,
    index: usize,
) -> Result<(), String> {
    {
        let nodes: Vec<_> = harness.query_all_by_label(label).collect();
        let total = nodes.len();
        if total == 0 {
            return Err(format!("no widget labelled {label:?}"));
        }
        if total > 1 {
            println!("  {total} widgets labelled {label:?}, using #{index}");
        }
        if let Some(node) = nodes.get(index) {
            node.scroll_to_me();
        }
    }
    // Let scroll animations settle before re-querying the node position;
    // one frame can leave the click point mid-animation on the wrong widget.
    for _ in 0..6 {
        harness.run();
    }

    let center = {
        let nodes: Vec<_> = harness.query_all_by_label(label).collect();
        nodes
            .into_iter()
            .nth(index)
            .map(|node| node.rect().center())
            .ok_or_else(|| format!("no widget labelled {label:?}"))?
    };
    harness.event(egui::Event::PointerMoved(center));
    harness.run();
    harness.event(egui::Event::PointerButton {
        pos: center,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    Ok(())
}

/// Presses at `start` and drags by `delta` in eight steps, then releases.
fn drag_from(
    harness: &mut Harness<'_, MahamApp>,
    start: egui::Pos2,
    delta: egui::Vec2,
) -> Result<(), String> {
    harness.event(egui::Event::PointerMoved(start));
    harness.run();
    harness.event(egui::Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    for step in 1..=8 {
        let pos = start + delta * (step as f32 / 8.0);
        harness.event(egui::Event::PointerMoved(pos));
        harness.run();
    }
    harness.event(egui::Event::PointerButton {
        pos: start + delta,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    Ok(())
}

/// Moves the pointer over a widget and sends a vertical mouse-wheel event so
/// screenshots can show content below the fold of a scroll area.
fn scroll_node(harness: &mut Harness<'_, MahamApp>, label: &str, dy: f32) -> Result<(), String> {
    let center = {
        let node = harness
            .query_all_by_label(label)
            .next()
            .ok_or_else(|| format!("no widget labelled {label:?}"))?;
        node.rect().center()
    };
    harness.event(egui::Event::PointerMoved(center));
    harness.run();
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    Ok(())
}

/// Moves the pointer over a widget and sends a horizontal mouse-wheel event so
/// screenshots can show columns beyond the right edge of a table.
fn scroll_node_x(harness: &mut Harness<'_, MahamApp>, label: &str, dx: f32) -> Result<(), String> {
    let center = {
        let node = harness
            .query_all_by_label(label)
            .next()
            .ok_or_else(|| format!("no widget labelled {label:?}"))?;
        node.rect().center()
    };
    harness.event(egui::Event::PointerMoved(center));
    harness.run();
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(dx, 0.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    Ok(())
}

fn save_shot(harness: &mut Harness<'_, MahamApp>, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
    }
    let image = harness.render()?;
    image
        .save(path)
        .map_err(|err| format!("could not save {}: {err}", path.display()))?;
    println!("{} ({}x{})", path.display(), image.width(), image.height());
    Ok(())
}

fn one_arg(args: &[String], command: &str) -> Result<String, String> {
    match args {
        [only] => Ok(only.clone()),
        _ => Err(format!("{command} expects exactly one argument")),
    }
}

fn print_tree(harness: &Harness<'_, MahamApp>) {
    fn walk(node: &egui_kittest::Node<'_>, depth: usize) {
        let accesskit = node.accesskit_node();
        let label = accesskit.label().unwrap_or_default();
        let role = format!("{:?}", accesskit.role());
        if !label.is_empty() || role != "Unknown" {
            match accesskit.raw_bounds() {
                Some(bounds) => println!(
                    "{:indent$}{role} {label:?} @ {:.0},{:.0} {:.0}x{:.0}",
                    "",
                    bounds.min_x(),
                    bounds.min_y(),
                    bounds.width(),
                    bounds.height(),
                    indent = depth * 2
                ),
                None => println!("{:indent$}{role} {label:?}", "", indent = depth * 2),
            }
        }
        for child in node.children() {
            walk(&child, depth + 1);
        }
    }
    walk(&harness.root(), 0);
}

fn parse_hotkey(spec: &str) -> Result<(egui::Modifiers, egui::Key), String> {
    let mut modifiers = egui::Modifiers::NONE;
    let mut key = None;
    for part in spec.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => {
                modifiers.ctrl = true;
                // egui's `Modifiers::COMMAND` is what app shortcuts consume on
                // non-Apple platforms, so make ctrl satisfy it.
                if !cfg!(target_os = "macos") {
                    modifiers.command = true;
                }
            }
            "shift" => modifiers.shift = true,
            "alt" | "option" => modifiers.alt = true,
            "cmd" | "meta" | "win" | "super" => modifiers.command = true,
            other => key = Some(parse_key(other)?),
        }
    }
    let key = key.ok_or_else(|| format!("hotkey {spec:?} has no key"))?;
    Ok((modifiers, key))
}

fn parse_key(name: &str) -> Result<egui::Key, String> {
    let key = match name.to_ascii_lowercase().as_str() {
        "enter" | "return" => egui::Key::Enter,
        "escape" | "esc" => egui::Key::Escape,
        "tab" => egui::Key::Tab,
        "space" => egui::Key::Space,
        "backspace" => egui::Key::Backspace,
        "delete" => egui::Key::Delete,
        "up" => egui::Key::ArrowUp,
        "down" => egui::Key::ArrowDown,
        "left" => egui::Key::ArrowLeft,
        "right" => egui::Key::ArrowRight,
        "home" => egui::Key::Home,
        "end" => egui::Key::End,
        single if single.chars().count() == 1 => {
            let ch = single.chars().next().unwrap();
            egui::Key::from_name(&ch.to_ascii_uppercase().to_string())
                .ok_or_else(|| format!("unknown key {name:?}"))?
        }
        _ => return Err(format!("unknown key {name:?}")),
    };
    Ok(key)
}

/// Split a line into whitespace-separated tokens, keeping double-quoted
/// strings together and supporting `\"`, `\\` and `\n` inside them.
fn tokenize(line: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '"' => quoted = !quoted,
            '\\' if quoted => {
                let escaped = chars.next().ok_or("dangling escape")?;
                current.push(match escaped {
                    'n' => '\n',
                    't' => '\t',
                    other => other,
                });
            }
            ch if ch.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            ch => current.push(ch),
        }
    }

    if quoted {
        return Err("unterminated string".to_owned());
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Ok(tokens)
}
