//! The global shortcut that brings Patchbay forward from any app (`hotkey` in `config.toml`, written as
//! `ctrl+alt+super+Space` so existing settings keep working). Converts between the stored string and Carbon's Mac
//! virtual key codes.

use patchbay_core::Settings;

use crate::{Core, FfiError};

/// A shortcut ready for Carbon's `RegisterEventHotKey`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Hotkey {
    pub key_code: u32,
    pub control: bool,
    pub option: bool,
    pub shift: bool,
    pub command: bool,
    /// Formatted in Mac menu order: `⌃⌥⌘Space`.
    pub said: String,
}

const KEYS: &[(&str, u32, &str)] = &[
    ("Space", 49, "Space"),
    ("Tab", 48, "⇥"),
    ("Enter", 36, "↩"),
    ("Backspace", 51, "⌫"),
    ("Delete", 117, "⌦"),
    ("Up", 126, "↑"),
    ("Down", 125, "↓"),
    ("Left", 123, "←"),
    ("Right", 124, "→"),
    ("Home", 115, "↖"),
    ("End", 119, "↘"),
    ("PageUp", 116, "⇞"),
    ("PageDown", 121, "⇟"),
    (",", 43, ","),
    (".", 47, "."),
    ("/", 44, "/"),
    (";", 41, ";"),
    ("'", 39, "'"),
    ("[", 33, "["),
    ("]", 30, "]"),
    ("Backslash", 42, "\\"),
    ("`", 50, "`"),
    ("Minus", 27, "-"),
    ("=", 24, "="),
    ("F1", 122, "F1"),
    ("F2", 120, "F2"),
    ("F3", 99, "F3"),
    ("F4", 118, "F4"),
    ("F5", 96, "F5"),
    ("F6", 97, "F6"),
    ("F7", 98, "F7"),
    ("F8", 100, "F8"),
    ("F9", 101, "F9"),
    ("F10", 109, "F10"),
    ("F11", 103, "F11"),
    ("F12", 111, "F12"),
    ("F13", 105, "F13"),
    ("F14", 107, "F14"),
    ("F15", 113, "F15"),
    ("F16", 106, "F16"),
    ("F17", 64, "F17"),
    ("F18", 79, "F18"),
    ("F19", 80, "F19"),
    ("F20", 90, "F20"),
];

const LETTERS: &[(char, u32)] = &[
    ('A', 0),
    ('S', 1),
    ('D', 2),
    ('F', 3),
    ('H', 4),
    ('G', 5),
    ('Z', 6),
    ('X', 7),
    ('C', 8),
    ('V', 9),
    ('B', 11),
    ('Q', 12),
    ('W', 13),
    ('E', 14),
    ('R', 15),
    ('Y', 16),
    ('T', 17),
    ('1', 18),
    ('2', 19),
    ('3', 20),
    ('4', 21),
    ('6', 22),
    ('5', 23),
    ('9', 25),
    ('7', 26),
    ('8', 28),
    ('0', 29),
    ('O', 31),
    ('U', 32),
    ('I', 34),
    ('P', 35),
    ('L', 37),
    ('J', 38),
    ('K', 40),
    ('N', 45),
    ('M', 46),
];

fn parse_key(name: &str) -> Option<(u32, String, String)> {
    let bare = name
        .strip_prefix("Key")
        .or_else(|| name.strip_prefix("Digit"))
        .filter(|rest| rest.chars().count() == 1)
        .unwrap_or(name);
    let mut chars = bare.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        let upper = c.to_ascii_uppercase();
        if let Some((_, code)) = LETTERS.iter().find(|(letter, _)| *letter == upper) {
            return Some((*code, upper.to_string(), upper.to_string()));
        }
    }
    let (named, code, said) = KEYS
        .iter()
        .find(|(named, _, _)| named.eq_ignore_ascii_case(bare))?;
    Some((*code, (*named).to_string(), (*said).to_string()))
}

/// Parses a stored shortcut (`ctrl+alt+super+Space`) into a Mac `Hotkey`. Requires at least one of Control, Option,
/// or Command so plain typing keys cannot be claimed globally.
#[uniffi::export]
pub fn read_hotkey(text: String) -> Option<Hotkey> {
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let (last, modifiers) = parts.split_last()?;
    let (key_code, _, said_key) = parse_key(last)?;
    let mut hotkey = Hotkey {
        key_code,
        control: false,
        option: false,
        shift: false,
        command: false,
        said: String::new(),
    };
    for modifier in modifiers {
        match modifier.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => hotkey.control = true,
            "alt" | "option" => hotkey.option = true,
            "shift" => hotkey.shift = true,
            "super" | "cmd" | "command" | "meta" => hotkey.command = true,
            _ => return None,
        }
    }
    if !(hotkey.control || hotkey.option || hotkey.command) {
        return None;
    }
    let mut said = String::new();
    for (held, sign) in [
        (hotkey.control, "⌃"),
        (hotkey.option, "⌥"),
        (hotkey.shift, "⇧"),
        (hotkey.command, "⌘"),
    ] {
        if held {
            said.push_str(sign);
        }
    }
    said.push_str(&said_key);
    hotkey.said = said;
    Some(hotkey)
}

/// Formats a recorded Mac virtual key code and modifiers into the stored `config.toml` format.
#[uniffi::export]
pub fn hotkey_from(
    key_code: u32,
    control: bool,
    option: bool,
    shift: bool,
    command: bool,
) -> Option<String> {
    if !(control || option || command) {
        return None;
    }
    let name = LETTERS
        .iter()
        .find(|(_, code)| *code == key_code)
        .map(|(letter, _)| letter.to_string())
        .or_else(|| {
            KEYS.iter()
                .find(|(_, code, _)| *code == key_code)
                .map(|(name, _, _)| (*name).to_string())
        })?;
    let mut parts = Vec::new();
    for (held, label) in [
        (control, "ctrl"),
        (option, "alt"),
        (shift, "shift"),
        (command, "super"),
    ] {
        if held {
            parts.push(label.to_string());
        }
    }
    parts.push(name);
    Some(parts.join("+"))
}

#[uniffi::export]
impl Core {
    /// Returns the stored global shortcut string.
    pub fn hotkey(&self) -> String {
        Settings::load(&self.home.settings()).hotkey
    }

    /// Validates and saves a new global shortcut to `config.toml`.
    pub fn set_hotkey(&self, hotkey: String) -> Result<(), FfiError> {
        if read_hotkey(hotkey.clone()).is_none() {
            return Err(FfiError::Other(format!("{hotkey} isn't a valid shortcut.")));
        }
        let mut settings = Settings::load(&self.home.settings());
        settings.hotkey = hotkey;
        settings
            .save(&self.home.settings())
            .map_err(|e| FfiError::Other(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkey_parses_as_control_option_command_space() {
        let hotkey = read_hotkey(Settings::default().hotkey).unwrap();
        assert_eq!(hotkey.key_code, 49);
        assert!(hotkey.control && hotkey.option && hotkey.command && !hotkey.shift);
        assert_eq!(hotkey.said, "⌃⌥⌘Space");
    }

    #[test]
    fn recorded_hotkeys_round_trip_through_settings() {
        let core = Core::in_memory();
        let written = hotkey_from(80, true, true, true, true).unwrap();
        assert_eq!(written, "ctrl+alt+shift+super+F19");
        core.set_hotkey(written.clone()).unwrap();
        assert_eq!(core.hotkey(), written);
        assert!(core.set_hotkey("Space".into()).is_err());
    }
}
