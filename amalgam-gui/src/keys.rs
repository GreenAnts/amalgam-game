//! The single keybinding table (spec 11_KEYBOARD). Bindings are data: they
//! can be rebound (conflicts are rejected, never resolved by hidden
//! precedence, KEY-15) and saved. Escape (KEY-10) is contextual and
//! deliberately not in the table.

use crate::game::{piece_name, Ability, Command};
use amalgam_engine::PieceKind;
use eframe::egui::{InputState, Key};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub key: Key,
    /// Ctrl (Cmd on macOS).
    pub command: bool,
    pub shift: bool,
}

impl Binding {
    const fn plain(key: Key) -> Self {
        Self {
            key,
            command: false,
            shift: false,
        }
    }

    const fn ctrl(key: Key) -> Self {
        Self {
            key,
            command: true,
            shift: false,
        }
    }

    fn matches(&self, input: &InputState) -> bool {
        input.key_pressed(self.key)
            && input.modifiers.command == self.command
            && input.modifiers.shift == self.shift
            && !input.modifiers.alt
    }

    /// How the binding reads in the interface ("Ctrl+Z", "/").
    pub fn label(&self) -> String {
        let mut label = String::new();
        if self.command {
            label.push_str("Ctrl+");
        }
        if self.shift {
            label.push_str("Shift+");
        }
        label.push_str(self.key.symbol_or_name());
        label
    }

    /// The stable text form stored in the settings file: modifiers, then
    /// egui's own key name.
    pub fn to_config(self) -> String {
        let mut text = String::new();
        if self.command {
            text.push_str("Ctrl+");
        }
        if self.shift {
            text.push_str("Shift+");
        }
        text.push_str(self.key.name());
        text
    }

    pub fn from_config(text: &str) -> Option<Binding> {
        let (mut command, mut shift, mut key) = (false, false, None);
        for part in text.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "cmd" | "command" => command = true,
                "shift" => shift = true,
                _ if key.is_none() => key = Some(Key::from_name(part)?),
                _ => return None,
            }
        }
        Some(Binding {
            key: key?,
            command,
            shift,
        })
    }
}

/// What a binding triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Game(Command),
    /// Switch to sidebar tab `n` (0-based, visible order; KEY-12).
    Tab(usize),
}

impl KeyAction {
    /// Human-readable name for the shortcuts lists.
    pub fn describe(self) -> String {
        match self {
            KeyAction::Game(Command::Pick(kind)) => format!("Place {}", piece_name(kind)),
            KeyAction::Game(Command::Ability(ability)) => ability.label().to_owned(),
            KeyAction::Game(Command::EndTurn) => "End turn".to_owned(),
            KeyAction::Game(Command::Undo) => "Undo".to_owned(),
            KeyAction::Game(Command::Redo) => "Redo".to_owned(),
            KeyAction::Game(Command::Cancel) => "Cancel".to_owned(),
            KeyAction::Game(Command::UseOpening(_)) => "Use opening".to_owned(),
            KeyAction::Game(Command::CancelOpening) => "Stop auto setup".to_owned(),
            KeyAction::Game(Command::Click(_) | Command::ClickArea(_)) => {
                "Select on board".to_owned()
            }
            KeyAction::Tab(n) => format!("Open sidebar tab {}", n + 1),
        }
    }

    /// Stable identifier used in the settings file.
    pub fn id(self) -> String {
        match self {
            KeyAction::Game(Command::Pick(kind)) => {
                format!("place-{}", piece_name(kind).to_ascii_lowercase())
            }
            KeyAction::Game(Command::Ability(a)) => {
                format!("ability-{}", a.label().to_ascii_lowercase())
            }
            KeyAction::Game(Command::EndTurn) => "end-turn".to_owned(),
            KeyAction::Game(Command::Undo) => "undo".to_owned(),
            KeyAction::Game(Command::Redo) => "redo".to_owned(),
            KeyAction::Game(Command::Cancel) => "cancel".to_owned(),
            KeyAction::Game(Command::UseOpening(_)) => "use-opening".to_owned(),
            KeyAction::Game(Command::CancelOpening) => "cancel-opening".to_owned(),
            KeyAction::Game(Command::Click(_) | Command::ClickArea(_)) => "click".to_owned(),
            KeyAction::Tab(n) => format!("tab-{}", n + 1),
        }
    }

    pub fn from_id(id: &str) -> Option<KeyAction> {
        KeyMap::standard()
            .entries()
            .iter()
            .map(|(action, _)| *action)
            .find(|action| action.id() == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingConflict {
    pub binding: Binding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RebindError {
    /// The key is already used by another action.
    Conflict { with: KeyAction },
}

#[derive(Debug, Clone)]
pub struct KeyMap {
    entries: Vec<(KeyAction, Binding)>,
}

impl KeyMap {
    pub fn standard() -> Self {
        use Command::{Ability as Abl, EndTurn, Pick, Redo, Undo};
        let g = KeyAction::Game;
        let mut entries = vec![
            (g(Pick(PieceKind::Ruby)), Binding::plain(Key::Num1)),
            (g(Pick(PieceKind::Pearl)), Binding::plain(Key::Num2)),
            (g(Pick(PieceKind::Amber)), Binding::plain(Key::Num3)),
            (g(Pick(PieceKind::Jade)), Binding::plain(Key::Num4)),
            (g(Abl(Ability::Fire)), Binding::plain(Key::F)),
            (g(Abl(Ability::Wave)), Binding::plain(Key::W)),
            (g(Abl(Ability::Sap)), Binding::plain(Key::S)),
            (g(Abl(Ability::Launch)), Binding::plain(Key::L)),
            (g(Abl(Ability::Swap)), Binding::plain(Key::X)),
            (g(EndTurn), Binding::plain(Key::Slash)),
            (g(Undo), Binding::ctrl(Key::Z)),
            (
                g(Redo),
                Binding {
                    key: Key::Z,
                    command: true,
                    shift: true,
                },
            ),
        ];
        let tab_keys = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
        ];
        entries.extend(
            tab_keys
                .into_iter()
                .enumerate()
                .map(|(n, key)| (KeyAction::Tab(n), Binding::ctrl(key))),
        );
        let map = Self { entries };
        debug_assert!(map.validate().is_ok(), "standard bindings must not collide");
        map
    }

    /// KEY-15: duplicate bindings are rejected, never resolved by hidden
    /// precedence.
    pub fn validate(&self) -> Result<(), BindingConflict> {
        for (i, (_, a)) in self.entries.iter().enumerate() {
            if self.entries[i + 1..].iter().any(|(_, b)| a == b) {
                return Err(BindingConflict { binding: *a });
            }
        }
        Ok(())
    }

    pub fn pressed(&self, input: &InputState) -> Vec<KeyAction> {
        self.entries
            .iter()
            .filter(|(_, binding)| binding.matches(input))
            .map(|(action, _)| *action)
            .collect()
    }

    pub fn label(&self, action: KeyAction) -> Option<String> {
        self.binding(action).map(|binding| binding.label())
    }

    pub fn binding(&self, action: KeyAction) -> Option<Binding> {
        self.entries
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, binding)| *binding)
    }

    pub fn entries(&self) -> &[(KeyAction, Binding)] {
        &self.entries
    }

    /// Gives `action` a new binding, unless another action already has it.
    /// The map is left untouched on error.
    pub fn rebind(&mut self, action: KeyAction, binding: Binding) -> Result<(), RebindError> {
        if let Some((other, _)) = self
            .entries
            .iter()
            .find(|(a, b)| *a != action && *b == binding)
        {
            return Err(RebindError::Conflict { with: *other });
        }
        if let Some(entry) = self.entries.iter_mut().find(|(a, _)| *a == action) {
            entry.1 = binding;
        }
        Ok(())
    }

    pub fn reset(&mut self) {
        *self = KeyMap::standard();
    }

    /// The settings-file text for the current bindings.
    pub fn to_config(&self) -> String {
        let mut text = String::from("# Amalgam keyboard shortcuts: `action = key`.\n");
        for (action, binding) in &self.entries {
            text.push_str(&format!("{} = {}\n", action.id(), binding.to_config()));
        }
        text
    }

    /// Applies settings-file text on top of the defaults, all or nothing:
    /// swapping two keys in the file is fine, but any conflict falls back to
    /// the defaults. Returns a warning for everything it could not honour.
    pub fn apply_config(&mut self, text: &str) -> Vec<String> {
        let mut warnings = Vec::new();
        let mut candidate = KeyMap::standard();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let at = n + 1;
            let Some((id, key)) = line.split_once('=') else {
                warnings.push(format!("keys.conf line {at}: expected `action = key`"));
                continue;
            };
            let Some(action) = KeyAction::from_id(id.trim()) else {
                warnings.push(format!(
                    "keys.conf line {at}: unknown action `{}`",
                    id.trim()
                ));
                continue;
            };
            let Some(binding) = Binding::from_config(key.trim()) else {
                warnings.push(format!(
                    "keys.conf line {at}: unreadable key `{}`",
                    key.trim()
                ));
                continue;
            };
            if let Some(entry) = candidate.entries.iter_mut().find(|(a, _)| *a == action) {
                entry.1 = binding;
            }
        }
        if candidate.validate().is_ok() {
            *self = candidate;
        } else {
            warnings.push(
                "keys.conf gives two actions the same key; using the default shortcuts".to_owned(),
            );
        }
        warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRE: KeyAction = KeyAction::Game(Command::Ability(Ability::Fire));
    const WAVE: KeyAction = KeyAction::Game(Command::Ability(Ability::Wave));

    #[test]
    fn standard_bindings_have_no_conflicts() {
        // KEY-15
        assert_eq!(KeyMap::standard().validate(), Ok(()));
    }

    #[test]
    fn defaults_match_the_spec() {
        // KEY-05..11, KEY-16/17
        let map = KeyMap::standard();
        let label = |c| map.label(KeyAction::Game(c)).unwrap();
        assert_eq!(label(Command::Ability(Ability::Fire)), "F");
        assert_eq!(label(Command::Ability(Ability::Swap)), "X");
        assert_eq!(label(Command::EndTurn), "/");
        assert_eq!(label(Command::Undo), "Ctrl+Z");
        assert_eq!(label(Command::Redo), "Ctrl+Shift+Z");
        assert_eq!(label(Command::Pick(PieceKind::Jade)), "4");
    }

    #[test]
    fn rebinding_to_a_free_key_works_and_a_taken_key_is_rejected() {
        let mut map = KeyMap::standard();
        assert_eq!(map.rebind(FIRE, Binding::plain(Key::G)), Ok(()));
        assert_eq!(map.label(FIRE).as_deref(), Some("G"));
        let before = map.to_config();
        assert_eq!(
            map.rebind(WAVE, Binding::plain(Key::G)),
            Err(RebindError::Conflict { with: FIRE })
        );
        assert_eq!(map.to_config(), before, "a rejected rebind changes nothing");
        assert_eq!(
            map.rebind(WAVE, map.binding(WAVE).unwrap()),
            Ok(()),
            "same key again is fine"
        );
    }

    #[test]
    fn every_binding_round_trips_through_the_settings_text() {
        for (_, binding) in KeyMap::standard().entries() {
            assert_eq!(Binding::from_config(&binding.to_config()), Some(*binding));
        }
    }

    #[test]
    fn a_saved_map_loads_back_identically_including_a_swap() {
        let mut map = KeyMap::standard();
        let (fire, wave) = (map.binding(FIRE).unwrap(), map.binding(WAVE).unwrap());
        // A swap cannot be done one rebind at a time (each step conflicts),
        // but a saved file may legitimately contain one.
        map.rebind(FIRE, Binding::plain(Key::G)).unwrap();
        map.rebind(WAVE, fire).unwrap();
        map.rebind(FIRE, wave).unwrap();
        let mut loaded = KeyMap::standard();
        assert!(loaded.apply_config(&map.to_config()).is_empty());
        assert_eq!(loaded.to_config(), map.to_config());
    }

    #[test]
    fn a_bad_or_conflicting_file_is_reported_and_never_half_applied() {
        let mut map = KeyMap::standard();
        let warnings =
            map.apply_config("ability-fire = Z\nbogus = F\nability-wave = ???\nnot a line\n");
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        assert_eq!(
            map.label(FIRE).as_deref(),
            Some("Z"),
            "good lines still apply"
        );

        let mut map = KeyMap::standard();
        let warnings = map.apply_config("ability-fire = W\n"); // wave also has W
        assert!(
            warnings.iter().any(|w| w.contains("same key")),
            "{warnings:?}"
        );
        assert_eq!(
            map.to_config(),
            KeyMap::standard().to_config(),
            "falls back to defaults"
        );
    }

    #[test]
    fn action_ids_are_unique_and_round_trip() {
        let map = KeyMap::standard();
        let mut ids: Vec<String> = map.entries().iter().map(|(a, _)| a.id()).collect();
        for (action, _) in map.entries() {
            assert_eq!(KeyAction::from_id(&action.id()), Some(*action));
        }
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), map.entries().len());
    }
}
