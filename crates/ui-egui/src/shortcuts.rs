//! Keyboard shortcuts and the actions they trigger.
//!
//! Bindings are stored as canonical strings such as `"Ctrl+Shift+K"`. The
//! command modifier is always stored as `Ctrl`; [`Binding::display_for`] shows
//! `Cmd` on macOS so the Settings page matches the platform. The same binding
//! drives every input handler, so the editor and the app never duplicate key
//! logic.
//!
//! The Settings editor blocks duplicate bindings: a combination already used
//! by another action does not replace the current one until the user chooses a
//! different combination. Stored preferences are still normalized defensively;
//! if a hand-edited file contains duplicates, the action later in
//! [`ShortcutAction::ALL`] falls back to its default.

use std::collections::{BTreeMap, BTreeSet};

use egui::{os::OperatingSystem, Event, Key, Modifiers};

/// Every action that can have a keyboard binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShortcutAction {
    CommandPalette,
    SearchWorkspace,
    NewTask,
    OpenSettings,
    OpenWorkspaceFolder,
    SwitchWorkspace,
    SaveDoc,
    ToggleTheme,
    ToggleSidebar,
    OpenInbox,
    OpenDocs,
    OpenCalendar,
}

impl ShortcutAction {
    /// Display and normalization order. When two stored bindings collide, the
    /// action later in this list gets its default instead.
    pub const ALL: [Self; 12] = [
        Self::CommandPalette,
        Self::SearchWorkspace,
        Self::NewTask,
        Self::OpenSettings,
        Self::OpenWorkspaceFolder,
        Self::SwitchWorkspace,
        Self::SaveDoc,
        Self::ToggleTheme,
        Self::ToggleSidebar,
        Self::OpenInbox,
        Self::OpenDocs,
        Self::OpenCalendar,
    ];

    /// Stable key used in [`crate::Preferences::shortcuts`].
    pub const fn id(self) -> &'static str {
        match self {
            Self::CommandPalette => "command_palette",
            Self::SearchWorkspace => "search_workspace",
            Self::NewTask => "new_task",
            Self::OpenSettings => "open_settings",
            Self::OpenWorkspaceFolder => "open_workspace_folder",
            Self::SwitchWorkspace => "switch_workspace",
            Self::SaveDoc => "save_doc",
            Self::ToggleTheme => "toggle_theme",
            Self::ToggleSidebar => "toggle_sidebar",
            Self::OpenInbox => "open_inbox",
            Self::OpenDocs => "open_docs",
            Self::OpenCalendar => "open_calendar",
        }
    }

    /// Sentence-case label shown in Settings.
    pub const fn label(self) -> &'static str {
        match self {
            Self::CommandPalette => "Open command palette",
            Self::SearchWorkspace => "Search workspace",
            Self::NewTask => "New task",
            Self::OpenSettings => "Open settings",
            Self::OpenWorkspaceFolder => "Open workspace folder",
            Self::SwitchWorkspace => "Switch workspace",
            Self::SaveDoc => "Save doc",
            Self::ToggleTheme => "Toggle theme",
            Self::ToggleSidebar => "Toggle sidebar",
            Self::OpenInbox => "Open inbox",
            Self::OpenDocs => "Open Docs",
            Self::OpenCalendar => "Open Calendar",
        }
    }

    /// Default bindings. The first entry is the editable one; later entries are
    /// compatibility aliases used only while the action keeps its default.
    ///
    /// Actions that had no shortcut before this registry stay unbound, so
    /// adding the editor never takes over a key the app did not already use.
    pub const fn default_bindings(self) -> &'static [&'static str] {
        match self {
            Self::CommandPalette => &["Ctrl+K"],
            // `Ctrl+J` and bare `/` are the shortcuts the app already used.
            Self::SearchWorkspace => &["Ctrl+F", "Ctrl+J", "/"],
            Self::NewTask => &["Ctrl+N"],
            Self::OpenSettings => &["Ctrl+,"],
            Self::OpenWorkspaceFolder => &["Ctrl+O"],
            Self::SwitchWorkspace => &["Ctrl+Shift+O"],
            Self::SaveDoc => &["Ctrl+S"],
            Self::ToggleTheme
            | Self::ToggleSidebar
            | Self::OpenInbox
            | Self::OpenDocs
            | Self::OpenCalendar => &[],
        }
    }

    /// The primary default binding, or `None` when the action starts unbound.
    pub fn primary_default(self) -> Option<Binding> {
        self.default_bindings()
            .first()
            .and_then(|binding| Binding::parse(binding))
    }
}

/// A parsed keyboard combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Binding {
    ctrl: bool,
    shift: bool,
    alt: bool,
    key: Key,
}

impl Binding {
    /// Parses `Ctrl+K`, `Cmd+Shift+F2`, `Ctrl+,`, `/`, and similar forms.
    ///
    /// Modifier names and keys are case-insensitive. `Cmd` and `Command` are
    /// accepted as aliases for the platform command modifier, but the canonical
    /// form always says `Ctrl`. Only letters, digits, F1–F12, comma, slash, and
    /// brackets are accepted as keys.
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }

        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        let mut key = None;
        let tokens: Vec<&str> = raw.split('+').map(str::trim).collect();
        for (index, token) in tokens.iter().enumerate() {
            if token.is_empty() {
                return None;
            }
            if index + 1 == tokens.len() {
                key = Some(parse_key(token)?);
                continue;
            }
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" => {
                    if ctrl {
                        return None;
                    }
                    ctrl = true;
                }
                "shift" => {
                    if shift {
                        return None;
                    }
                    shift = true;
                }
                "alt" | "option" => {
                    if alt {
                        return None;
                    }
                    alt = true;
                }
                _ => return None,
            }
        }

        key.map(|key| Self {
            ctrl,
            shift,
            alt,
            key,
        })
    }

    /// Builds a binding from an egui key event. Returns `None` for keys the
    /// editor cannot represent.
    pub fn from_egui(key: Key, modifiers: Modifiers) -> Option<Self> {
        key_label(key)?;
        Some(Self {
            ctrl: modifiers.command || modifiers.ctrl || modifiers.mac_cmd,
            shift: modifiers.shift,
            alt: modifiers.alt,
            key,
        })
    }

    /// Canonical stored form, always using `Ctrl`.
    pub fn canonical(self) -> String {
        self.format("Ctrl")
    }

    /// Platform form for the host reported by egui.
    ///
    /// The browser build uses this with `Context::os`, which eframe fills from
    /// the user agent, so a Mac browser still shows `Cmd`.
    pub fn display_for(self, os: OperatingSystem) -> String {
        let command = if os == OperatingSystem::Mac {
            "Cmd"
        } else {
            "Ctrl"
        };
        self.format(command)
    }

    fn format(self, command: &str) -> String {
        let mut parts = Vec::with_capacity(4);
        if self.ctrl {
            parts.push(command);
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.alt {
            parts.push("Alt");
        }
        parts.push(key_label(self.key).unwrap_or("?"));
        parts.join("+")
    }

    fn modifiers(self) -> Modifiers {
        let mut modifiers = Modifiers::NONE;
        if self.ctrl {
            modifiers = modifiers.plus(Modifiers::COMMAND);
        }
        if self.shift {
            modifiers = modifiers.plus(Modifiers::SHIFT);
        }
        if self.alt {
            modifiers = modifiers.plus(Modifiers::ALT);
        }
        modifiers
    }

    /// Consumes one matching key press from egui's input queue.
    ///
    /// Unlike egui's `consume_key`, this requires the modifiers to match
    /// exactly, so `Ctrl+K` never fires for `Ctrl+Shift+K`. Printable bindings
    /// without Ctrl or Alt stay inactive while a text field has focus, which
    /// keeps bare keys such as `/` from interrupting typing.
    pub fn consume(self, ctx: &egui::Context) -> bool {
        if !self.ctrl && !self.alt && !is_function_key(self.key) && ctx.egui_wants_keyboard_input()
        {
            return false;
        }
        let pattern = self.modifiers();
        let mut pressed = false;
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                let matches = matches!(
                    event,
                    Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        ..
                    } if *key == self.key && modifiers.matches_exact(pattern)
                );
                pressed |= matches;
                !matches
            });
        });
        pressed
    }
}

/// All effective bindings for an action, primary first.
///
/// An override replaces the primary binding and its compatibility aliases. An
/// empty override means the action is unbound.
pub fn bindings(action: ShortcutAction, overrides: &BTreeMap<String, String>) -> Vec<Binding> {
    let Some(raw) = overrides.get(action.id()).map(|value| value.trim()) else {
        return defaults(action);
    };
    if raw.is_empty() {
        return Vec::new();
    }
    let Some(parsed) = Binding::parse(raw) else {
        return defaults(action);
    };
    if Some(parsed) == action.primary_default() {
        defaults(action)
    } else {
        vec![parsed]
    }
}

/// The binding shown in Settings, ignoring compatibility aliases.
pub fn primary_binding(
    action: ShortcutAction,
    overrides: &BTreeMap<String, String>,
) -> Option<Binding> {
    bindings(action, overrides).into_iter().next()
}

/// Compatibility aliases effective for an action, if any.
pub fn alias_bindings(
    action: ShortcutAction,
    overrides: &BTreeMap<String, String>,
) -> Vec<Binding> {
    bindings(action, overrides).into_iter().skip(1).collect()
}

/// Consumes a key press that matches any effective binding for `action`.
pub fn consume_action(
    ctx: &egui::Context,
    action: ShortcutAction,
    overrides: &BTreeMap<String, String>,
) -> bool {
    bindings(action, overrides)
        .into_iter()
        .any(|binding| binding.consume(ctx))
}

/// The action that already owns `binding`, excluding `action` itself.
pub fn conflict(
    action: ShortcutAction,
    binding: Binding,
    overrides: &BTreeMap<String, String>,
) -> Option<ShortcutAction> {
    ShortcutAction::ALL.into_iter().find(|other| {
        *other != action
            && bindings(*other, overrides)
                .into_iter()
                .any(|candidate| candidate == binding)
    })
}

/// Keeps known, valid, unique overrides and discards everything else.
///
/// Missing and invalid entries fall back to the action's default. When two
/// actions claim the same combination, the later action in
/// [`ShortcutAction::ALL`] falls back to its default; if the default is also
/// taken, the action becomes unbound and an empty override records that.
pub fn normalize_overrides(raw: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut used = BTreeSet::new();
    let mut normalized = BTreeMap::new();

    for action in ShortcutAction::ALL {
        let raw_value = raw.get(action.id()).map(|value| value.trim());
        let parsed = raw_value.and_then(Binding::parse);
        let explicit_unbound = matches!(raw_value, Some(""));
        let default = action.primary_default();
        let mut effective = if explicit_unbound {
            None
        } else {
            parsed.or(default)
        };

        if let Some(current) = effective {
            if used.contains(&current) {
                // Keep the earlier action's binding and give this one its
                // default. If the default is taken too, leave it unbound.
                effective = default;
                if effective.is_some_and(|fallback| used.contains(&fallback)) {
                    effective = None;
                }
            }
        }

        let uses_default = effective.is_some() && effective == default;
        if let Some(current) = effective {
            used.insert(current);
        }
        if uses_default {
            for alias in action.default_bindings().iter().skip(1) {
                if let Some(alias) = Binding::parse(alias) {
                    if !used.contains(&alias) {
                        used.insert(alias);
                    }
                }
            }
        }

        match (default, effective) {
            (Some(default), Some(current)) if default == current => {}
            (_, Some(current)) => {
                normalized.insert(action.id().to_owned(), current.canonical());
            }
            (Some(_), None) => {
                normalized.insert(action.id().to_owned(), String::new());
            }
            (None, None) => {}
        }
    }

    normalized
}

fn defaults(action: ShortcutAction) -> Vec<Binding> {
    action
        .default_bindings()
        .iter()
        .filter_map(|binding| Binding::parse(binding))
        .collect()
}

fn parse_key(raw: &str) -> Option<Key> {
    let token = raw.trim();
    if token.len() == 1 {
        let ch = token.chars().next()?;
        if ch.is_ascii_alphabetic() {
            return letter_key(ch);
        }
        if ch.is_ascii_digit() {
            return digit_key(ch);
        }
        return match ch {
            ',' => Some(Key::Comma),
            '/' => Some(Key::Slash),
            '[' => Some(Key::OpenBracket),
            ']' => Some(Key::CloseBracket),
            _ => None,
        };
    }

    let lower = token.to_ascii_lowercase();
    match lower.as_str() {
        "comma" => Some(Key::Comma),
        "slash" => Some(Key::Slash),
        "openbracket" | "leftbracket" => Some(Key::OpenBracket),
        "closebracket" | "rightbracket" => Some(Key::CloseBracket),
        _ => {
            let marker = lower.strip_prefix('f')?;
            let number: u8 = marker.parse().ok()?;
            function_key(number)
        }
    }
}

fn letter_key(ch: char) -> Option<Key> {
    Some(match ch.to_ascii_uppercase() {
        'A' => Key::A,
        'B' => Key::B,
        'C' => Key::C,
        'D' => Key::D,
        'E' => Key::E,
        'F' => Key::F,
        'G' => Key::G,
        'H' => Key::H,
        'I' => Key::I,
        'J' => Key::J,
        'K' => Key::K,
        'L' => Key::L,
        'M' => Key::M,
        'N' => Key::N,
        'O' => Key::O,
        'P' => Key::P,
        'Q' => Key::Q,
        'R' => Key::R,
        'S' => Key::S,
        'T' => Key::T,
        'U' => Key::U,
        'V' => Key::V,
        'W' => Key::W,
        'X' => Key::X,
        'Y' => Key::Y,
        'Z' => Key::Z,
        _ => return None,
    })
}

fn digit_key(ch: char) -> Option<Key> {
    Some(match ch {
        '0' => Key::Num0,
        '1' => Key::Num1,
        '2' => Key::Num2,
        '3' => Key::Num3,
        '4' => Key::Num4,
        '5' => Key::Num5,
        '6' => Key::Num6,
        '7' => Key::Num7,
        '8' => Key::Num8,
        '9' => Key::Num9,
        _ => return None,
    })
}

fn function_key(number: u8) -> Option<Key> {
    Some(match number {
        1 => Key::F1,
        2 => Key::F2,
        3 => Key::F3,
        4 => Key::F4,
        5 => Key::F5,
        6 => Key::F6,
        7 => Key::F7,
        8 => Key::F8,
        9 => Key::F9,
        10 => Key::F10,
        11 => Key::F11,
        12 => Key::F12,
        _ => return None,
    })
}

fn key_label(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        Key::Comma => ",",
        Key::Slash => "/",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        _ => return None,
    })
}

fn is_function_key(key: Key) -> bool {
    matches!(
        key,
        Key::F1
            | Key::F2
            | Key::F3
            | Key::F4
            | Key::F5
            | Key::F6
            | Key::F7
            | Key::F8
            | Key::F9
            | Key::F10
            | Key::F11
            | Key::F12
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overrides(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(action, binding)| ((*action).to_owned(), (*binding).to_owned()))
            .collect()
    }

    fn round_trip(raw: &str, canonical: &str) {
        let binding = Binding::parse(raw).unwrap_or_else(|| panic!("{raw} should parse"));
        assert_eq!(binding.canonical(), canonical, "{raw}");
    }

    #[test]
    fn bindings_parse_and_format_canonically() {
        round_trip("ctrl+k", "Ctrl+K");
        round_trip("Cmd+K", "Ctrl+K");
        round_trip("command+k", "Ctrl+K");
        round_trip("SHIFT+CTRL+F12", "Ctrl+Shift+F12");
        round_trip("Alt+Shift+3", "Shift+Alt+3");
        round_trip("Ctrl+,", "Ctrl+,");
        round_trip("Ctrl+Comma", "Ctrl+,");
        round_trip("Ctrl+/", "Ctrl+/");
        round_trip("Ctrl+Slash", "Ctrl+/");
        round_trip("Ctrl+[", "Ctrl+[");
        round_trip("Ctrl+]", "Ctrl+]");
        round_trip("F2", "F2");
        round_trip("/", "/");
        round_trip("Ctrl+0", "Ctrl+0");
    }

    #[test]
    fn bindings_reject_unsupported_keys_and_malformed_modifiers() {
        for raw in [
            "",
            "Ctrl",
            "Ctrl+",
            "+K",
            "Ctrl+Ctrl+K",
            "Ctrl+Space",
            "Ctrl+Hyper+K",
            "Ctrl+Shift",
            "Ctrl+F13",
            "Ctrl+Plus",
        ] {
            assert!(Binding::parse(raw).is_none(), "{raw:?} should not parse");
        }
    }

    #[test]
    fn display_uses_the_platform_command_name() {
        let binding = Binding::parse("Ctrl+K").expect("binding");
        assert_eq!(
            binding.display_for(OperatingSystem::from_target_os()),
            if cfg!(target_os = "macos") {
                "Cmd+K"
            } else {
                "Ctrl+K"
            }
        );
        assert_eq!(
            binding.display_for(OperatingSystem::Mac),
            "Cmd+K",
            "macOS shows Cmd"
        );
        assert_eq!(
            binding.display_for(OperatingSystem::Windows),
            "Ctrl+K",
            "Windows and Linux show Ctrl"
        );
        assert_eq!(binding.canonical(), "Ctrl+K");
    }

    #[test]
    fn defaults_keep_the_existing_shortcuts() {
        let palette = ShortcutAction::CommandPalette
            .primary_default()
            .expect("palette");
        assert_eq!(palette.canonical(), "Ctrl+K");
        let search = ShortcutAction::SearchWorkspace;
        assert_eq!(
            search.primary_default().map(Binding::canonical),
            Some("Ctrl+F".to_owned())
        );
        assert_eq!(
            search
                .default_bindings()
                .iter()
                .map(|binding| Binding::parse(binding).expect("alias").canonical())
                .collect::<Vec<_>>(),
            vec!["Ctrl+F", "Ctrl+J", "/"]
        );
        assert_eq!(
            ShortcutAction::OpenSettings
                .primary_default()
                .map(Binding::canonical),
            Some("Ctrl+,".to_owned())
        );
        assert!(ShortcutAction::OpenInbox.primary_default().is_none());
    }

    fn consume_event(binding: &str, key: Key, modifiers: Modifiers) -> bool {
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.events.push(Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        let mut output = ctx.run_ui(input, |_| {});
        output.textures_delta.clear();
        Binding::parse(binding).expect("test binding").consume(&ctx)
    }

    #[test]
    fn binding_matching_requires_exact_modifiers() {
        assert!(consume_event("Ctrl+K", Key::K, Modifiers::COMMAND));
        assert!(!consume_event(
            "Ctrl+K",
            Key::K,
            Modifiers::COMMAND | Modifiers::SHIFT
        ));
        assert!(consume_event(
            "Ctrl+Shift+K",
            Key::K,
            Modifiers::COMMAND | Modifiers::SHIFT
        ));
        assert!(consume_event("/", Key::Slash, Modifiers::NONE));
        assert!(consume_event("F2", Key::F2, Modifiers::NONE));
    }

    fn consume_action_event(
        action: ShortcutAction,
        overrides: &BTreeMap<String, String>,
        key: Key,
        modifiers: Modifiers,
    ) -> bool {
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.events.push(Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        let mut output = ctx.run_ui(input, |_| {});
        output.textures_delta.clear();
        consume_action(&ctx, action, overrides)
    }

    #[test]
    fn search_alias_is_consumed_by_the_registry() {
        let empty = BTreeMap::new();
        assert!(consume_action_event(
            ShortcutAction::SearchWorkspace,
            &empty,
            Key::J,
            Modifiers::COMMAND
        ));
        assert!(consume_action_event(
            ShortcutAction::SearchWorkspace,
            &empty,
            Key::Slash,
            Modifiers::NONE
        ));
        assert!(!consume_action_event(
            ShortcutAction::SearchWorkspace,
            &empty,
            Key::K,
            Modifiers::COMMAND
        ));
    }

    #[test]
    fn duplicate_detection_sees_defaults_and_aliases() {
        let empty = BTreeMap::new();
        let palette = ShortcutAction::CommandPalette
            .primary_default()
            .expect("palette");
        assert_eq!(
            conflict(ShortcutAction::NewTask, palette, &empty),
            Some(ShortcutAction::CommandPalette)
        );
        let alias = Binding::parse("Ctrl+J").expect("alias");
        assert_eq!(
            conflict(ShortcutAction::NewTask, alias, &empty),
            Some(ShortcutAction::SearchWorkspace)
        );
        let slash = Binding::parse("/").expect("slash");
        assert_eq!(
            conflict(ShortcutAction::NewTask, slash, &empty),
            Some(ShortcutAction::SearchWorkspace)
        );

        let overrides = overrides(&[("new_task", "Ctrl+Shift+K")]);
        assert_eq!(
            conflict(
                ShortcutAction::CommandPalette,
                Binding::parse("Ctrl+Shift+K").expect("binding"),
                &overrides
            ),
            Some(ShortcutAction::NewTask)
        );
    }

    #[test]
    fn normalization_drops_unknown_and_invalid_entries() {
        let normalized = normalize_overrides(&overrides(&[
            ("mystery", "Ctrl+M"),
            ("new_task", "Ctrl+Space"),
            ("open_settings", "Ctrl+Shift+,"),
        ]));
        assert_eq!(normalized, overrides(&[("open_settings", "Ctrl+Shift+,")]));
    }

    #[test]
    fn normalization_gives_the_later_duplicate_its_default() {
        let normalized = normalize_overrides(&overrides(&[
            ("command_palette", "Ctrl+Shift+K"),
            ("new_task", "ctrl+shift+k"),
        ]));
        assert_eq!(
            normalized,
            overrides(&[("command_palette", "Ctrl+Shift+K")])
        );
        assert_eq!(
            primary_binding(ShortcutAction::NewTask, &normalized)
                .expect("default")
                .canonical(),
            "Ctrl+N"
        );
    }

    #[test]
    fn normalization_keeps_an_explicit_unbound_action() {
        let normalized = normalize_overrides(&overrides(&[("open_settings", "")]));
        assert_eq!(normalized, overrides(&[("open_settings", "")]));
        assert!(primary_binding(ShortcutAction::OpenSettings, &normalized).is_none());
    }

    #[test]
    fn reset_all_restores_every_default() {
        let changed = overrides(&[
            ("command_palette", "Ctrl+Shift+P"),
            ("open_settings", ""),
            ("search_workspace", "Ctrl+Shift+F"),
        ]);
        let mut prefs = crate::settings::Preferences {
            shortcuts: changed,
            ..crate::settings::Preferences::default()
        };
        prefs.shortcuts.clear();

        for action in ShortcutAction::ALL {
            assert_eq!(
                bindings(action, &prefs.shortcuts),
                defaults(action),
                "{}",
                action.id()
            );
        }
    }

    #[test]
    fn stored_defaults_fall_back_when_a_later_action_claims_them() {
        let normalized = normalize_overrides(&overrides(&[
            ("command_palette", "Ctrl+F"),
            ("search_workspace", "Ctrl+F"),
        ]));
        assert_eq!(
            normalized,
            overrides(&[("command_palette", "Ctrl+F"), ("search_workspace", "")])
        );
        assert!(primary_binding(ShortcutAction::SearchWorkspace, &normalized).is_none());
    }
}
