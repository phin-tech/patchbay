//! Patchbay's record of managed Herdr mods and layouts (`~/.config/patchbay/herdr-lock.json`).
//!
//! Unlike skills, Herdr has no package manager CLI to share a lock with. An unreadable lock is left as it is and
//! reported rather than overwritten.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::HerdrError;

const LOCK_VERSION: u32 = 1;

/// One managed mod or layout recorded in `herdr-lock.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockEntry {
    pub source: String,
    pub source_type: String,
    pub source_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub hash: String,
    pub installed_at: String,
    pub updated_at: String,
    /// For layouts, the mod names installed alongside the layout from the same source.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bundled_mods: Vec<String>,
}

/// The lock file on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HerdrLock {
    pub version: u32,
    #[serde(default)]
    pub mods: BTreeMap<String, LockEntry>,
    #[serde(default)]
    pub layouts: BTreeMap<String, LockEntry>,
}

impl Default for HerdrLock {
    fn default() -> Self {
        Self {
            version: LOCK_VERSION,
            mods: BTreeMap::new(),
            layouts: BTreeMap::new(),
        }
    }
}

impl HerdrLock {
    /// Reads `path`, returning an empty lock if it doesn't exist, or [`HerdrError::UnreadableLock`] if it does and
    /// can't be parsed.
    pub fn read(path: &Path) -> Result<HerdrLock, HerdrError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(HerdrLock::default());
            }
            Err(error) => return Err(error.into()),
        };
        serde_json::from_str(&text)
            .map_err(|_| HerdrError::UnreadableLock(path.display().to_string()))
    }

    /// Writes the lock atomically to `path`.
    pub fn write(&self, path: &Path) -> Result<(), HerdrError> {
        let mut text =
            serde_json::to_string_pretty(self).expect("HerdrLock always serializes as JSON");
        text.push('\n');
        crate::write_atomically(path, text.as_bytes())?;
        Ok(())
    }
}
