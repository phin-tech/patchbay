//! Inspecting and safely merging a mod's optional `keys.json` into `~/.config/herdr-app/keys.json`.
//!
//! Herdr's `keys.json` is a JSON object mapping section names (`"global"`, `"terminal"`, …) to objects mapping key
//! chords (`"cmd-p"`) to command strings or objects. Patchbay never overwrites a key the person already uses unless
//! explicitly asked, and backs up `keys.json` to `keys.json.patchbay-backup` once before its first write.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::HerdrError;

/// One key binding in a `keys.json` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBinding {
    pub section: String,
    pub key: String,
    pub command: String,
}

/// A key in an incoming `keys.json` that is already bound to something else in the user's `keys.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyConflict {
    pub section: String,
    pub key: String,
    pub existing: String,
    pub incoming: String,
}

/// What merging an incoming `keys.json` would do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeysDiff {
    pub added: Vec<KeyBinding>,
    pub unchanged: Vec<KeyBinding>,
    pub conflicts: Vec<KeyConflict>,
}

impl KeysDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.unchanged.is_empty() && self.conflicts.is_empty()
    }
}

/// Renders a command value in `keys.json` (usually a string, occasionally an object) as a short display string.
fn display_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Parses a `keys.json` text into `section -> (key -> value)`.
fn parse_sections(text: &str) -> Result<BTreeMap<String, BTreeMap<String, Value>>, String> {
    let root: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let Some(object) = root.as_object() else {
        return Err("keys.json must be a JSON object".to_string());
    };
    let mut sections = BTreeMap::new();
    for (section, bindings) in object {
        let Some(map) = bindings.as_object() else {
            return Err(format!("keys.json section “{section}” must be an object"));
        };
        let mut entries = BTreeMap::new();
        for (key, value) in map {
            entries.insert(key.clone(), value.clone());
        }
        sections.insert(section.clone(), entries);
    }
    Ok(sections)
}

/// Compares `incoming_path` against `existing_path` (which may not exist yet).
pub fn diff_keys(existing_path: &Path, incoming_path: &Path) -> Result<KeysDiff, String> {
    let incoming_text = fs::read_to_string(incoming_path).map_err(|error| error.to_string())?;
    let incoming = parse_sections(&incoming_text)?;
    let existing = match fs::read_to_string(existing_path) {
        Ok(text) => parse_sections(&text)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(error) => return Err(error.to_string()),
    };

    let mut diff = KeysDiff::default();
    for (section, bindings) in incoming {
        let existing_section = existing.get(&section);
        for (key, value) in bindings {
            let incoming_str = display_value(&value);
            match existing_section.and_then(|map| map.get(&key)) {
                None => diff.added.push(KeyBinding {
                    section: section.clone(),
                    key,
                    command: incoming_str,
                }),
                Some(current) if current == &value => diff.unchanged.push(KeyBinding {
                    section: section.clone(),
                    key,
                    command: incoming_str,
                }),
                Some(current) => diff.conflicts.push(KeyConflict {
                    section: section.clone(),
                    key,
                    existing: display_value(current),
                    incoming: incoming_str,
                }),
            }
        }
    }
    Ok(diff)
}

/// Merges non-conflicting bindings from `incoming_path` into `existing_path`.
///
/// Conflicting keys are left as the person set them. Before the first write to an existing `keys.json`, a one-time
/// backup is saved beside it as `keys.json.patchbay-backup`.
pub fn merge_keys(existing_path: &Path, incoming_path: &Path) -> Result<KeysDiff, HerdrError> {
    let diff = diff_keys(existing_path, incoming_path).map_err(HerdrError::InvalidKeys)?;
    if diff.added.is_empty() {
        return Ok(diff);
    }

    let incoming_text = fs::read_to_string(incoming_path)?;
    let incoming: Value = serde_json::from_str(&incoming_text)
        .map_err(|error| HerdrError::InvalidKeys(error.to_string()))?;
    let incoming_obj = incoming
        .as_object()
        .ok_or_else(|| HerdrError::InvalidKeys("keys.json must be a JSON object".to_string()))?;

    let mut root: Map<String, Value> = match fs::read_to_string(existing_path) {
        Ok(text) => {
            // Back up the person's keys.json once before our first modification.
            let backup = existing_path.with_file_name("keys.json.patchbay-backup");
            if !backup.exists() {
                let _ = crate::write_atomically(&backup, text.as_bytes());
            }
            serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default()
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(error) => return Err(error.into()),
    };

    for (section, bindings) in incoming_obj {
        let Some(bindings_obj) = bindings.as_object() else {
            continue;
        };
        let target = root
            .entry(section.clone())
            .or_insert_with(|| Value::Object(Map::new()));
        let Some(target_obj) = target.as_object_mut() else {
            continue;
        };
        for (key, value) in bindings_obj {
            target_obj
                .entry(key.clone())
                .or_insert_with(|| value.clone());
        }
    }

    let mut out =
        serde_json::to_string_pretty(&Value::Object(root)).expect("JSON object always serializes");
    out.push('\n');
    crate::write_atomically(existing_path, out.as_bytes())?;
    Ok(diff)
}
