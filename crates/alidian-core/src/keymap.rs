//! Keys. A chord is written like `Ctrl+Shift+K`, `F`, `]` or `Space`:
//! modifiers in the order Ctrl, Alt, Shift, Meta, then one key.

use crate::command;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const CTRL: u8 = 1;
pub const ALT: u8 = 2;
pub const SHIFT: u8 = 4;
pub const META: u8 = 8;

fn compose(mods: u8, key: &str) -> String {
    let mut out = String::new();
    for (bit, name) in [(CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+"), (META, "Meta+")] {
        if mods & bit != 0 {
            out.push_str(name);
        }
    }
    out.push_str(key);
    out
}

fn single_digit(text: &str) -> Option<char> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_digit() => Some(c),
        _ => None,
    }
}

/// The chord for a key press, from what the browser reports: the `key` and
/// `code` of the event and which modifiers are down. `None` for presses that
/// are not a chord, such as a modifier on its own.
pub fn chord(key: &str, code: &str, mods: u8) -> Option<String> {
    const NOT_KEYS: [&str; 13] = ["", "Control", "Shift", "Alt", "Meta", "AltGraph", "CapsLock", "NumLock", "ScrollLock", "Fn", "OS", "Dead", "Process"];
    if NOT_KEYS.contains(&key) || key == "Unidentified" {
        return None;
    }
    // Digits are named by the key, so Shift+1 is not "!" on one keyboard and
    // something else on another.
    if let Some(d) = code.strip_prefix("Numpad").and_then(single_digit) {
        return Some(compose(mods, &format!("Num{d}")));
    }
    if let Some(d) = code.strip_prefix("Digit").and_then(single_digit) {
        return Some(compose(mods, &d.to_string()));
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(' '), None) => Some(compose(mods, "Space")),
        (Some(c), None) if c.is_alphabetic() => Some(compose(mods, &c.to_uppercase().collect::<String>())),
        // A symbol already says whether Shift was needed to type it.
        (Some(_), None) => Some(compose(mods & !SHIFT, key)),
        _ => Some(compose(mods, key)),
    }
}

fn named_key(lower: &str) -> Option<String> {
    let fixed = match lower {
        "space" | "spacebar" => "Space",
        "esc" | "escape" => "Escape",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "delete" | "del" => "Delete",
        "backspace" => "Backspace",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdn" => "PageDown",
        "arrowup" | "up" => "ArrowUp",
        "arrowdown" | "down" => "ArrowDown",
        "arrowleft" | "left" => "ArrowLeft",
        "arrowright" | "right" => "ArrowRight",
        _ => "",
    };
    if !fixed.is_empty() {
        return Some(fixed.to_string());
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=24).contains(n)) {
        return Some(format!("F{n}"));
    }
    lower.strip_prefix("num").and_then(single_digit).map(|d| format!("Num{d}"))
}

/// Tidy a chord a person typed (`ctrl + k`, `cmd+alt+up`) into standard form.
/// `None` when it is not a chord.
pub fn normalize(text: &str) -> Option<String> {
    let text = text.trim();
    // The key itself may be "+".
    let (mods_part, key_part) = if text == "+" {
        ("", "+")
    } else if let Some(rest) = text.strip_suffix("++") {
        (rest, "+")
    } else if text.ends_with('+') {
        return None;
    } else {
        match text.rfind('+') {
            Some(at) => (&text[..at], &text[at + 1..]),
            None => ("", text),
        }
    };
    let mut mods = 0u8;
    if !mods_part.trim().is_empty() {
        for name in mods_part.split('+') {
            mods |= match name.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "control" => CTRL,
                "alt" | "option" => ALT,
                "shift" => SHIFT,
                "meta" | "cmd" | "command" | "win" | "super" => META,
                _ => return None,
            };
        }
    }
    let key = key_part.trim();
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (None, _) => None,
        (Some(c), None) if c.is_alphanumeric() => Some(compose(mods, &c.to_uppercase().collect::<String>())),
        (Some(_), None) => Some(compose(mods & !SHIFT, key)),
        _ => named_key(&key.to_ascii_lowercase()).map(|name| compose(mods, &name)),
    }
}

type Bindings = BTreeMap<String, Vec<String>>;

/// Which keys run which commands: the defaults from the command list, plus
/// what the user changed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keymap {
    /// Commands whose keys differ from the defaults, each with its full list.
    overrides: Bindings,
    /// Saved sets of overrides, by name.
    profiles: BTreeMap<String, Bindings>,
}

fn keys_in(overrides: &Bindings, id: &str) -> Vec<String> {
    match overrides.get(id) {
        Some(keys) => keys.clone(),
        None => command::find(id).map(|spec| spec.keys.iter().map(|k| k.to_string()).collect()).unwrap_or_default(),
    }
}

fn owner_in(overrides: &Bindings, chord: &str) -> Option<&'static str> {
    command::all().iter().find(|spec| keys_in(overrides, spec.id).iter().any(|k| k == chord)).map(|spec| spec.id)
}

/// Drop what cannot be honoured: unknown commands, things that are not
/// chords, and chords another command already holds.
fn tidy(raw: &Bindings) -> Bindings {
    let mut known = Bindings::new();
    for (id, chords) in raw {
        if command::find(id).is_some() {
            let mut keys: Vec<String> = Vec::new();
            for chord in chords.iter().filter_map(|c| normalize(c)) {
                if !keys.contains(&chord) {
                    keys.push(chord);
                }
            }
            known.insert(id.clone(), keys);
        }
    }
    let mut out = known.clone();
    for spec in command::all() {
        let Some(keys) = known.get(spec.id) else {
            continue;
        };
        let kept: Vec<String> = keys.iter().filter(|chord| owner_in(&out, chord).is_none_or(|owner| owner == spec.id) && owner_before(&known, spec.id, chord).is_none()).cloned().collect();
        out.insert(spec.id.to_string(), kept);
    }
    out.retain(|id, keys| command::find(id).is_some_and(|spec| spec.keys.iter().map(|k| k.to_string()).collect::<Vec<_>>() != *keys));
    out
}

/// A command listed before `id` that holds `chord` through a key it has
/// without the user having asked for it.
fn owner_before(known: &Bindings, id: &str, chord: &str) -> Option<&'static str> {
    command::all().iter().find(|spec| spec.id != id && !known.contains_key(spec.id) && spec.keys.contains(&chord)).map(|spec| spec.id)
}

impl Keymap {
    /// The chords that run a command now.
    pub fn keys_of(&self, id: &str) -> Vec<String> {
        keys_in(&self.overrides, id)
    }

    /// The command a chord runs.
    pub fn resolve(&self, chord: &str) -> Option<&'static str> {
        owner_in(&self.overrides, chord)
    }

    fn set(&mut self, spec: &command::Spec, keys: Vec<String>) {
        if spec.keys.iter().map(|k| k.to_string()).eq(keys.iter().cloned()) {
            self.overrides.remove(spec.id);
        } else {
            self.overrides.insert(spec.id.to_string(), keys);
        }
    }

    /// Give a command one more key. Refused when another command has it.
    pub fn bind(&mut self, id: &str, chord: &str) -> Result<(), String> {
        let spec = command::find(id).ok_or_else(|| format!("There is no command \"{id}\"."))?;
        let chord = normalize(chord).ok_or_else(|| format!("\"{chord}\" is not a key."))?;
        match self.resolve(&chord) {
            Some(owner) if owner == id => return Ok(()),
            Some(owner) => {
                let title = command::find(owner).map_or(owner, |s| s.title);
                return Err(format!("\"{chord}\" is already used by \"{title}\"."));
            }
            None => {}
        }
        let mut keys = self.keys_of(id);
        keys.push(chord);
        self.set(spec, keys);
        Ok(())
    }

    pub fn unbind(&mut self, id: &str, chord: &str) -> Result<(), String> {
        let spec = command::find(id).ok_or_else(|| format!("There is no command \"{id}\"."))?;
        let chord = normalize(chord).ok_or_else(|| format!("\"{chord}\" is not a key."))?;
        let mut keys = self.keys_of(id);
        let before = keys.len();
        keys.retain(|k| *k != chord);
        if keys.len() == before {
            return Err(format!("\"{chord}\" is not a key for \"{}\".", spec.title));
        }
        self.set(spec, keys);
        Ok(())
    }

    /// Put one command's keys, or everyone's, back to the defaults. A default
    /// key that another command has since been given stays with that command.
    pub fn reset(&mut self, id: Option<&str>) {
        let Some(id) = id else {
            self.overrides.clear();
            return;
        };
        let Some(spec) = command::find(id) else {
            return;
        };
        self.overrides.remove(id);
        let free: Vec<String> = spec.keys.iter().filter(|chord| !command::all().iter().any(|other| other.id != id && self.keys_of(other.id).iter().any(|k| k == *chord))).map(|k| k.to_string()).collect();
        self.set(spec, free);
    }

    pub fn profiles(&self) -> Vec<String> {
        self.profiles.keys().cloned().collect()
    }

    /// Save the keys in use under a name.
    pub fn profile_save(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A key profile needs a name.".into());
        }
        self.profiles.insert(name.to_string(), self.overrides.clone());
        Ok(())
    }

    /// Switch to a saved set of keys.
    pub fn profile_use(&mut self, name: &str) -> Result<(), String> {
        let saved = self.profiles.get(name.trim()).ok_or_else(|| format!("There is no key profile \"{}\".", name.trim()))?;
        self.overrides = tidy(saved);
        Ok(())
    }

    pub fn profile_delete(&mut self, name: &str) {
        self.profiles.remove(name.trim());
    }

    /// The same keymap with everything that cannot be honoured removed. Used
    /// on keymaps read back from storage.
    pub fn sanitized(self) -> Keymap {
        let profiles = self.profiles.iter().filter(|(name, _)| !name.trim().is_empty()).map(|(name, set)| (name.trim().to_string(), tidy(set))).collect();
        Keymap { overrides: tidy(&self.overrides), profiles }
    }
}
