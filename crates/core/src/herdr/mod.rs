//! Managing Herdr mods (`~/.config/herdr-app/mods/<name>/`) and layouts (`~/.config/herdr-app/layouts/<name>.json`).
//!
//! Works like Patchbay's skills and definitions: fetch from `owner/repo`, `herdr.dev/mods/<owner>/<repo>`, a git URL
//! or a local folder, audit statically before installing (without running JavaScript), track managed items in
//! `~/.config/patchbay/herdr-lock.json`, check for updates, and run `herdr-app check` on demand against installed mods.
//!
//! Herdr's own shipped mods and layouts (recorded in `~/.config/herdr-app/installed.json`) and a person's own
//! unmanaged or symlinked files are never overwritten or removed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::home::Home;
use crate::settings::Settings;
use crate::skills::fetch::{self, Fetched};
use crate::skills::source::{Kind as SourceKind, Source};
use crate::skills::{SkillsError, Stamp, folder_hash};

pub mod audit;
pub mod bundled;
pub mod check;
pub mod discover;
pub mod keys;
pub mod lock;
pub mod validate;

#[cfg(test)]
mod tests;

pub use audit::{AuditReport, Capabilities, ModFinding, ModRule, ModSeverity, approval_key};
pub use bundled::{
    BUNDLED_SOURCE_TYPE, BundledInstallOutcome, BundledInstallStatus, PATCHBAY_MOD_NAME,
    install_patchbay_mod, patchbay_mod_hash,
};
pub use check::{CheckOutcome, find_binary};
pub use discover::{Discovered, FoundLayout, FoundMod};
pub use keys::{KeyBinding, KeyConflict, KeysDiff};
pub use lock::{HerdrLock, LockEntry};
pub use validate::{ModMeta, ValidationIssue, ValidationLevel};

/// Whether an item is a Herdr mod or a layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArtifactKind {
    Mod,
    Layout,
}

impl ArtifactKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ArtifactKind::Mod => "mod",
            ArtifactKind::Layout => "layout",
        }
    }
}

/// Who owns a mod or layout on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keeper {
    /// Shipped by Herdr (listed in `installed.json`); overwritten by Herdr on every start.
    Shipped,
    /// Installed and tracked by Patchbay in `herdr-lock.json`.
    Managed,
    /// Put there by the person (or symlinked from a local checkout); Patchbay leaves it alone.
    Unmanaged,
}

/// Why a Herdr mod or layout operation failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HerdrError {
    #[error(transparent)]
    Source(#[from] SkillsError),
    #[error("There are no Herdr mods or layouts in {0}")]
    NoneIn(String),
    #[error("There's no {kind} called {name} in {from}", kind = kind.as_str())]
    NoSuch {
        kind: ArtifactKind,
        name: String,
        from: String,
    },
    #[error("{0} is shipped by Herdr, so Patchbay leaves it as it is")]
    Shipped(String),
    #[error("{0} wasn't installed by Patchbay, so it's left as it is")]
    NotOurs(String),
    #[error("{0} has been edited since Patchbay installed it, so it's left as it is")]
    Edited(String),
    #[error("There's no {kind} called {name} installed", kind = kind.as_str())]
    NotInstalled { kind: ArtifactKind, name: String },
    #[error("{0} can't be read, so it's left as it is: move it aside and try again")]
    UnreadableLock(String),
    #[error("keys.json couldn't be read: {0}")]
    InvalidKeys(String),
    #[error("herdr-app wasn't found on PATH, in ~/.local/bin, or in /Applications/Herdr.app")]
    BinaryNotFound,
    #[error("herdr-app check for {name} timed out after {seconds}s")]
    CheckTimedOut { name: String, seconds: u64 },
    #[error("{message}")]
    Files {
        kind: std::io::ErrorKind,
        message: String,
    },
}

impl From<std::io::Error> for HerdrError {
    fn from(error: std::io::Error) -> Self {
        HerdrError::Files {
            kind: error.kind(),
            message: error.to_string(),
        }
    }
}

/// Where Herdr keeps its mods/layouts and where Patchbay keeps its Herdr lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folders {
    pub herdr_home: PathBuf,
    pub lock: PathBuf,
    pub herdr_app_bin: Option<PathBuf>,
}

impl Folders {
    /// Everything under `root`, for tests and captures (never touches real `~/.config/herdr-app`).
    pub fn new(root: impl Into<PathBuf>) -> Folders {
        let root = root.into();
        Folders {
            herdr_home: root.join(".config/herdr-app"),
            lock: root.join(".config/patchbay/herdr-lock.json"),
            herdr_app_bin: None,
        }
    }

    /// Resolves folders from Patchbay's [`Home`], [`Settings`], and `HERDR_APP_HOME`.
    pub fn from_env(home: &Home, settings: &Settings) -> Folders {
        let user_home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
        let herdr_home = settings
            .herdr_home
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| expand_tilde(s, &user_home))
            .or_else(|| std::env::var_os("HERDR_APP_HOME").map(PathBuf::from))
            .unwrap_or_else(|| user_home.join(".config/herdr-app"));
        let herdr_app_bin = settings
            .herdr_app_bin
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| expand_tilde(s, &user_home));
        Folders {
            herdr_home,
            lock: home.herdr_lock(),
            herdr_app_bin,
        }
    }

    pub fn mods_dir(&self) -> PathBuf {
        self.herdr_home.join("mods")
    }

    pub fn layouts_dir(&self) -> PathBuf {
        self.herdr_home.join("layouts")
    }

    pub fn keys_path(&self) -> PathBuf {
        self.herdr_home.join("keys.json")
    }

    pub fn installed_json(&self) -> PathBuf {
        self.herdr_home.join("installed.json")
    }

    /// Resolves the `herdr-app` binary, if installed.
    pub fn binary(&self) -> Option<PathBuf> {
        check::find_binary(self.herdr_app_bin.as_deref())
    }
}

fn expand_tilde(path: &str, home: &Path) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if path == "~" => home.to_path_buf(),
        None => PathBuf::from(path),
    }
}

/// One mod currently in `~/.config/herdr-app/mods/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledMod {
    pub name: String,
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symlink: Option<PathBuf>,
    pub keeper: Keeper,
    pub meta: ModMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    pub edited: bool,
}

/// One layout currently in `~/.config/herdr-app/layouts/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledLayout {
    pub name: String,
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symlink: Option<PathBuf>,
    pub keeper: Keeper,
    pub referenced_mods: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    pub edited: bool,
}

/// All mods and layouts found in `herdr_home`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    pub mods: Vec<InstalledMod>,
    pub layouts: Vec<InstalledLayout>,
}

/// Shipped mod and layout names read from `<herdr-home>/installed.json`.
/// In Herdr's `installed.json`, shipped mods are top-level `"<name>"` keys and shipped layouts are `"layout:<name>"`.
fn read_shipped(installed_json: &Path) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut mods = BTreeSet::new();
    let mut layouts = BTreeSet::new();
    let Ok(text) = fs::read_to_string(installed_json) else {
        return (mods, layouts);
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&text) else {
        return (mods, layouts);
    };
    for key in map.keys() {
        if let Some(layout) = key.strip_prefix("layout:") {
            layouts.insert(layout.to_string());
        } else {
            mods.insert(key.clone());
        }
    }
    (mods, layouts)
}

/// Lists every mod and layout in `folders`.
pub fn list(folders: &Folders) -> Inventory {
    let (shipped_mods, shipped_layouts) = read_shipped(&folders.installed_json());
    let lock = HerdrLock::read(&folders.lock).unwrap_or_default();

    let mut mods = Vec::new();
    if let Ok(entries) = fs::read_dir(folders.mods_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = entry.file_name().to_str().map(String::from) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let symlink = fs::symlink_metadata(&path)
                .ok()
                .filter(|m| m.file_type().is_symlink())
                .and_then(|_| fs::read_link(&path).ok());
            if !path.is_dir() {
                continue;
            }
            let lock_entry = lock.mods.get(&name);
            let keeper = if symlink.is_some() {
                Keeper::Unmanaged
            } else if shipped_mods.contains(&name) {
                Keeper::Shipped
            } else if lock_entry.is_some() {
                Keeper::Managed
            } else {
                Keeper::Unmanaged
            };
            let current_hash = mod_folder_hash(&path).ok();
            let edited = match (keeper, lock_entry, current_hash.as_deref()) {
                (Keeper::Managed, Some(entry), Some(now)) => entry.hash != now,
                _ => false,
            };
            mods.push(InstalledMod {
                name,
                meta: validate::read_mod_meta(&path),
                path,
                symlink,
                keeper,
                source: lock_entry.map(|e| e.source.clone()),
                commit: lock_entry.and_then(|e| e.commit.clone()),
                hash: current_hash,
                edited,
            });
        }
    }
    mods.sort_by(|a, b| a.name.cmp(&b.name));

    let mut layouts = Vec::new();
    if let Ok(entries) = fs::read_dir(folders.layouts_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(file_name) = entry.file_name().to_str().map(String::from) else {
                continue;
            };
            if file_name.starts_with('.') || !file_name.ends_with(".json") {
                continue;
            }
            let Some(name) = file_name.strip_suffix(".json").map(String::from) else {
                continue;
            };
            let symlink = fs::symlink_metadata(&path)
                .ok()
                .filter(|m| m.file_type().is_symlink())
                .and_then(|_| fs::read_link(&path).ok());
            if !path.is_file() {
                continue;
            }
            let lock_entry = lock.layouts.get(&name);
            let keeper = if symlink.is_some() {
                Keeper::Unmanaged
            } else if shipped_layouts.contains(&name) {
                Keeper::Shipped
            } else if lock_entry.is_some() {
                Keeper::Managed
            } else {
                Keeper::Unmanaged
            };
            let current_hash = file_sha256(&path).ok();
            let edited = match (keeper, lock_entry, current_hash.as_deref()) {
                (Keeper::Managed, Some(entry), Some(now)) => entry.hash != now,
                _ => false,
            };
            let referenced_mods = fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .map(|value| {
                    validate::layout_referenced_mods(&value)
                        .into_iter()
                        .collect()
                })
                .unwrap_or_default();
            layouts.push(InstalledLayout {
                name,
                path,
                symlink,
                keeper,
                referenced_mods,
                source: lock_entry.map(|e| e.source.clone()),
                commit: lock_entry.and_then(|e| e.commit.clone()),
                hash: current_hash,
                edited,
            });
        }
    }
    layouts.sort_by(|a, b| a.name.cmp(&b.name));

    Inventory { mods, layouts }
}

/// A fetched source ready for inspection and installation. Dropping it removes any temporary clone.
pub struct Preview {
    pub source: Source,
    pub commit: Option<String>,
    pub mods: Vec<PreviewMod>,
    pub layouts: Vec<PreviewLayout>,
    _fetched: Fetched,
}

/// One discovered mod in a [`Preview`], with its static audit report and optional `keys.json` diff.
#[derive(Debug, Clone)]
pub struct PreviewMod {
    pub found: FoundMod,
    pub audit: AuditReport,
    pub keys_diff: Option<KeysDiff>,
}

/// One discovered layout in a [`Preview`], with its static audit report and optional `keys.json` diff.
#[derive(Debug, Clone)]
pub struct PreviewLayout {
    pub found: FoundLayout,
    pub audit: AuditReport,
    pub keys_diff: Option<KeysDiff>,
}

/// Options for [`install`].
#[derive(Debug, Clone, Default)]
pub struct InstallOptions {
    /// Merge non-conflicting entries from any bundled `keys.json` into `~/.config/herdr-app/keys.json`.
    pub merge_keys: bool,
}

/// What [`install`] wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallReport {
    pub mods: Vec<String>,
    pub layouts: Vec<String>,
    pub keys_merged: Vec<KeysDiff>,
}

/// Fetches `source`, discovers mods and layouts, and runs static audit + validation (never runs `herdr-app check`).
pub fn preview(source: &Source, folders: &Folders) -> Result<Preview, HerdrError> {
    let fetched = fetch::fetch(source)?;
    let fallback_name = source.skill.as_deref().or_else(|| {
        source
            .url
            .trim_end_matches('/')
            .trim_end_matches(".git")
            .rsplit('/')
            .next()
    });
    let discovered = discover::discover(
        &fetched.root,
        source.subpath.as_deref(),
        fallback_name,
        fetched.links(),
    )?;
    if discovered.is_empty() {
        return Err(HerdrError::NoneIn(source.lock_source()));
    }

    // Collect every mod name available (shipped + installed + in this source) for layout reference validation.
    let inventory = list(folders);
    let mut available_mods: BTreeSet<String> = inventory.mods.into_iter().map(|m| m.name).collect();
    for m in &discovered.mods {
        available_mods.insert(m.name.clone());
    }

    let mut mods = Vec::new();
    for found in discovered.mods {
        let mut report = audit::audit_mod(&found.name, &found.path)?;
        if let Some(recipe) = &found.recipe
            && let Ok(bytes) = fs::read(recipe)
        {
            for finding in crate::skills::audit::scan_text("RECIPE.md", &bytes) {
                report.findings.push(ModFinding {
                    rule: match finding.rule {
                        crate::skills::audit::Rule::Override => ModRule::Override,
                        crate::skills::audit::Rule::Conceal => ModRule::Conceal,
                        crate::skills::audit::Rule::HiddenText => ModRule::HiddenText,
                        crate::skills::audit::Rule::RunsDownload => ModRule::RunsDownload,
                        crate::skills::audit::Rule::RunsDecoded => ModRule::RunsDecoded,
                        crate::skills::audit::Rule::ReadsKeys => ModRule::ReadsKeys,
                        crate::skills::audit::Rule::SendsKeys => ModRule::SendsKeys,
                        crate::skills::audit::Rule::Destroys => ModRule::Destroys,
                        crate::skills::audit::Rule::Unguarded => ModRule::Unguarded,
                        crate::skills::audit::Rule::Sudo => ModRule::Sudo,
                        crate::skills::audit::Rule::Program => ModRule::Program,
                    },
                    severity: match finding.rule.severity() {
                        crate::skills::audit::Severity::High => ModSeverity::High,
                        crate::skills::audit::Severity::Medium => ModSeverity::Medium,
                    },
                    file: finding.file,
                    line: finding.line,
                    excerpt: finding.excerpt,
                });
            }
        }
        let keys_diff = found
            .keys_json
            .as_deref()
            .and_then(|path| keys::diff_keys(&folders.keys_path(), path).ok());
        mods.push(PreviewMod {
            found,
            audit: report,
            keys_diff,
        });
    }

    let mut layouts = Vec::new();
    for found in discovered.layouts {
        let file_label = format!("layouts/{}.json", found.name);
        let report = audit::audit_layout(&file_label, &found.path, Some(&available_mods))?;
        let keys_diff = found
            .keys_json
            .as_deref()
            .and_then(|path| keys::diff_keys(&folders.keys_path(), path).ok());
        layouts.push(PreviewLayout {
            found,
            audit: report,
            keys_diff,
        });
    }

    let commit = fetched.commit();
    Ok(Preview {
        source: source.clone(),
        commit,
        mods,
        layouts,
        _fetched: fetched,
    })
}

/// Installs the selected mods and/or layouts from `preview` into `folders`.
///
/// Installing a layout automatically installs any mods from the same `preview` that the layout references.
/// Refuses to overwrite shipped or unmanaged files.
pub fn install(
    preview: &Preview,
    mod_names: &[String],
    layout_names: &[String],
    folders: &Folders,
    options: &InstallOptions,
    stamp: &Stamp,
) -> Result<InstallReport, HerdrError> {
    let mut lock = HerdrLock::read(&folders.lock)?;
    let (shipped_mods, shipped_layouts) = read_shipped(&folders.installed_json());

    let mut wanted_layouts: Vec<&PreviewLayout> = Vec::new();
    for name in layout_names {
        let layout = preview
            .layouts
            .iter()
            .find(|l| l.found.name == *name)
            .ok_or_else(|| HerdrError::NoSuch {
                kind: ArtifactKind::Layout,
                name: name.clone(),
                from: preview.source.lock_source(),
            })?;
        wanted_layouts.push(layout);
    }

    let mut wanted_mod_names: BTreeSet<String> = mod_names.iter().cloned().collect();
    for layout in &wanted_layouts {
        for req in &layout.found.referenced_mods {
            if preview.mods.iter().any(|m| m.found.name == *req) {
                wanted_mod_names.insert(req.clone());
            }
        }
    }

    let mut wanted_mods: Vec<&PreviewMod> = Vec::new();
    for name in &wanted_mod_names {
        let item = preview
            .mods
            .iter()
            .find(|m| m.found.name == *name)
            .ok_or_else(|| HerdrError::NoSuch {
                kind: ArtifactKind::Mod,
                name: name.clone(),
                from: preview.source.lock_source(),
            })?;
        wanted_mods.push(item);
    }

    // Check collisions before writing anything so a partial install never leaves half a bundle.
    for item in &wanted_mods {
        let name = &item.found.name;
        if shipped_mods.contains(name) {
            return Err(HerdrError::Shipped(format!("mod {name}")));
        }
        let dest = folders.mods_dir().join(name);
        if dest.exists() || fs::symlink_metadata(&dest).is_ok() {
            if !lock.mods.contains_key(name) || is_symlink(&dest) {
                return Err(HerdrError::NotOurs(format!("mods/{name}")));
            }
            if let (Some(entry), Ok(now)) = (lock.mods.get(name), mod_folder_hash(&dest))
                && entry.hash != now
            {
                return Err(HerdrError::Edited(format!("mods/{name}")));
            }
        }
    }
    for layout in &wanted_layouts {
        let name = &layout.found.name;
        if shipped_layouts.contains(name) {
            return Err(HerdrError::Shipped(format!("layout {name}")));
        }
        let dest = folders.layouts_dir().join(format!("{name}.json"));
        if dest.exists() || fs::symlink_metadata(&dest).is_ok() {
            if !lock.layouts.contains_key(name) || is_symlink(&dest) {
                return Err(HerdrError::NotOurs(format!("layouts/{name}.json")));
            }
            if let (Some(entry), Ok(now)) = (lock.layouts.get(name), file_sha256(&dest))
                && entry.hash != now
            {
                return Err(HerdrError::Edited(format!("layouts/{name}.json")));
            }
        }
    }

    let mut report = InstallReport::default();
    let mut keys_files: BTreeSet<PathBuf> = BTreeSet::new();

    for item in &wanted_mods {
        let dest = folders.mods_dir().join(&item.found.name);
        copy_mod_folder(&item.found.path, &dest)?;
        let hash = mod_folder_hash(&dest)?;
        let installed_at = lock
            .mods
            .get(&item.found.name)
            .map_or_else(|| stamp.as_str().to_string(), |e| e.installed_at.clone());
        lock.mods.insert(
            item.found.name.clone(),
            LockEntry {
                source: preview.source.lock_source(),
                source_type: preview.source.kind.as_str().to_string(),
                source_url: preview.source.url.clone(),
                reference: preview.source.reference.clone(),
                subpath: (!item.found.subpath.is_empty()).then(|| item.found.subpath.clone()),
                commit: preview.commit.clone(),
                hash,
                installed_at,
                updated_at: stamp.as_str().to_string(),
                bundled_mods: Vec::new(),
            },
        );
        if let Some(keys) = &item.found.keys_json {
            keys_files.insert(keys.clone());
        }
        report.mods.push(item.found.name.clone());
    }

    for layout in &wanted_layouts {
        let dest = folders
            .layouts_dir()
            .join(format!("{}.json", layout.found.name));
        let bytes = fs::read(&layout.found.path)?;
        crate::write_atomically(&dest, &bytes)?;
        if let Some(preview_asset) = &layout.found.preview
            && let Some(ext) = preview_asset.extension().and_then(|e| e.to_str())
        {
            let asset_dest = folders
                .layouts_dir()
                .join(format!("{}.{ext}", layout.found.name));
            if let Ok(asset_bytes) = fs::read(preview_asset) {
                let _ = crate::write_atomically(&asset_dest, &asset_bytes);
            }
        }
        let hash = file_sha256(&dest)?;
        let installed_at = lock
            .layouts
            .get(&layout.found.name)
            .map_or_else(|| stamp.as_str().to_string(), |e| e.installed_at.clone());
        let bundled_mods: Vec<String> = layout
            .found
            .referenced_mods
            .iter()
            .filter(|m| report.mods.contains(m))
            .cloned()
            .collect();
        lock.layouts.insert(
            layout.found.name.clone(),
            LockEntry {
                source: preview.source.lock_source(),
                source_type: preview.source.kind.as_str().to_string(),
                source_url: preview.source.url.clone(),
                reference: preview.source.reference.clone(),
                subpath: (!layout.found.subpath.is_empty()).then(|| layout.found.subpath.clone()),
                commit: preview.commit.clone(),
                hash,
                installed_at,
                updated_at: stamp.as_str().to_string(),
                bundled_mods,
            },
        );
        if let Some(keys) = &layout.found.keys_json {
            keys_files.insert(keys.clone());
        }
        report.layouts.push(layout.found.name.clone());
    }

    lock.write(&folders.lock)?;

    if options.merge_keys {
        for keys_file in keys_files {
            let diff = keys::merge_keys(&folders.keys_path(), &keys_file)?;
            report.keys_merged.push(diff);
        }
    }

    Ok(report)
}

/// Removes a managed mod or layout, refusing shipped, unmanaged, or locally edited files.
pub fn remove(folders: &Folders, kind: ArtifactKind, name: &str) -> Result<(), HerdrError> {
    let mut lock = HerdrLock::read(&folders.lock)?;
    let (shipped_mods, shipped_layouts) = read_shipped(&folders.installed_json());

    match kind {
        ArtifactKind::Mod => {
            if shipped_mods.contains(name) {
                return Err(HerdrError::Shipped(format!("mod {name}")));
            }
            let dest = folders.mods_dir().join(name);
            let Some(entry) = lock.mods.get(name) else {
                if dest.exists() || is_symlink(&dest) {
                    return Err(HerdrError::NotOurs(format!("mods/{name}")));
                }
                return Err(HerdrError::NotInstalled {
                    kind,
                    name: name.to_string(),
                });
            };
            if is_symlink(&dest) {
                return Err(HerdrError::NotOurs(format!("mods/{name}")));
            }
            if dest.is_dir() {
                if let Ok(now) = mod_folder_hash(&dest)
                    && now != entry.hash
                {
                    return Err(HerdrError::Edited(format!("mods/{name}")));
                }
                fs::remove_dir_all(&dest)?;
            }
            lock.mods.remove(name);
        }
        ArtifactKind::Layout => {
            if shipped_layouts.contains(name) {
                return Err(HerdrError::Shipped(format!("layout {name}")));
            }
            let dest = folders.layouts_dir().join(format!("{name}.json"));
            let Some(entry) = lock.layouts.get(name) else {
                if dest.exists() || is_symlink(&dest) {
                    return Err(HerdrError::NotOurs(format!("layouts/{name}.json")));
                }
                return Err(HerdrError::NotInstalled {
                    kind,
                    name: name.to_string(),
                });
            };
            if is_symlink(&dest) {
                return Err(HerdrError::NotOurs(format!("layouts/{name}.json")));
            }
            if dest.is_file() {
                if let Ok(now) = file_sha256(&dest)
                    && now != entry.hash
                {
                    return Err(HerdrError::Edited(format!("layouts/{name}.json")));
                }
                fs::remove_file(&dest)?;
            }
            lock.layouts.remove(name);
        }
    }

    lock.write(&folders.lock)?;
    Ok(())
}

/// One available update for a managed mod or layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Update {
    pub kind: ArtifactKind,
    pub name: String,
    pub source: String,
    pub commit: Option<String>,
    pub new_hash: String,
    pub audit: AuditReport,
}

/// Result of checking managed mods and layouts against their sources.
#[derive(Debug, Clone, Default)]
pub struct Checked {
    pub updates: Vec<Update>,
    pub failed: Vec<(String, String)>,
}

/// Result of applying updates to managed Herdr mods and layouts.
pub type UpdateOutcome = (Vec<Update>, Vec<(String, String)>);

type SourceKey = (String, Option<String>, String);
type GroupedEntries = BTreeMap<SourceKey, Vec<(ArtifactKind, String, LockEntry)>>;

/// Checks every managed mod and layout in `folders` for upstream changes.
pub fn check_updates(folders: &Folders) -> Result<Checked, HerdrError> {
    let lock = HerdrLock::read(&folders.lock)?;
    let mut checked = Checked::default();

    // Group managed entries by (source_url, reference) so each remote is fetched at most once.
    let mut by_source: GroupedEntries = BTreeMap::new();
    for (name, entry) in &lock.mods {
        by_source
            .entry((
                entry.source_url.clone(),
                entry.reference.clone(),
                entry.source_type.clone(),
            ))
            .or_default()
            .push((ArtifactKind::Mod, name.clone(), entry.clone()));
    }
    for (name, entry) in &lock.layouts {
        by_source
            .entry((
                entry.source_url.clone(),
                entry.reference.clone(),
                entry.source_type.clone(),
            ))
            .or_default()
            .push((ArtifactKind::Layout, name.clone(), entry.clone()));
    }

    for ((url, reference, source_type), entries) in by_source {
        if source_type == BUNDLED_SOURCE_TYPE {
            if let Ok(new_hash) = patchbay_mod_hash() {
                let version = crate::version().to_string();
                for (art_kind, name, entry) in entries {
                    if art_kind == ArtifactKind::Mod
                        && name == PATCHBAY_MOD_NAME
                        && new_hash != entry.hash
                    {
                        checked.updates.push(Update {
                            kind: ArtifactKind::Mod,
                            name,
                            source: entry.source,
                            commit: Some(version.clone()),
                            new_hash: new_hash.clone(),
                            audit: AuditReport::default(),
                        });
                    }
                }
            }
            continue;
        }
        let kind = match source_type.as_str() {
            "github" => SourceKind::Github,
            "gitlab" => SourceKind::Gitlab,
            "local" => SourceKind::Local,
            _ => SourceKind::Git,
        };
        // Fast path: for git remotes where every entry has a recorded commit, ask ls-remote first.
        if kind != SourceKind::Local
            && entries.iter().all(|(_, _, e)| e.commit.is_some())
            && let Ok(remote_commit) = fetch::remote_head(&url, reference.as_deref())
            && entries
                .iter()
                .all(|(_, _, e)| e.commit.as_deref() == Some(remote_commit.as_str()))
        {
            continue;
        }
        let source = Source {
            kind,
            url: url.clone(),
            reference: reference.clone(),
            subpath: None,
            skill: None,
        };
        let preview = match preview(&source, folders) {
            Ok(p) => p,
            Err(error) => {
                checked.failed.push((url, error.to_string()));
                continue;
            }
        };
        for (art_kind, name, entry) in entries {
            match art_kind {
                ArtifactKind::Mod => {
                    if let Some(found) = preview.mods.iter().find(|m| m.found.name == name)
                        && let Ok(new_hash) = mod_folder_hash(&found.found.path)
                        && new_hash != entry.hash
                    {
                        checked.updates.push(Update {
                            kind: ArtifactKind::Mod,
                            name,
                            source: entry.source,
                            commit: preview.commit.clone(),
                            new_hash,
                            audit: found.audit.clone(),
                        });
                    }
                }
                ArtifactKind::Layout => {
                    if let Some(found) = preview.layouts.iter().find(|l| l.found.name == name)
                        && let Ok(new_hash) = file_sha256(&found.found.path)
                        && new_hash != entry.hash
                    {
                        checked.updates.push(Update {
                            kind: ArtifactKind::Layout,
                            name,
                            source: entry.source,
                            commit: preview.commit.clone(),
                            new_hash,
                            audit: found.audit.clone(),
                        });
                    }
                }
            }
        }
    }

    Ok(checked)
}

/// Applies updates for managed mods/layouts matching `names` (or all checked updates if `names` is empty).
pub fn update(
    folders: &Folders,
    kind_filter: Option<ArtifactKind>,
    names: &[String],
    stamp: &Stamp,
) -> Result<UpdateOutcome, HerdrError> {
    let checked = check_updates(folders)?;
    let mut lock = HerdrLock::read(&folders.lock)?;
    let mut applied = Vec::new();
    let mut failed = checked.failed;

    let targets: Vec<Update> = checked
        .updates
        .into_iter()
        .filter(|u| kind_filter.is_none_or(|k| u.kind == k))
        .filter(|u| names.is_empty() || names.iter().any(|n| n == &u.name))
        .collect();

    for upd in targets {
        let entry = match upd.kind {
            ArtifactKind::Mod => lock.mods.get(&upd.name).cloned(),
            ArtifactKind::Layout => lock.layouts.get(&upd.name).cloned(),
        };
        let Some(entry) = entry else { continue };
        if entry.source_type == BUNDLED_SOURCE_TYPE
            && upd.kind == ArtifactKind::Mod
            && upd.name == PATCHBAY_MOD_NAME
        {
            match install_patchbay_mod(folders, stamp) {
                Ok(_) => {
                    lock = HerdrLock::read(&folders.lock)?;
                    applied.push(upd);
                }
                Err(error) => failed.push((upd.name.clone(), error.to_string())),
            }
            continue;
        }
        let source = Source {
            kind: match entry.source_type.as_str() {
                "github" => SourceKind::Github,
                "gitlab" => SourceKind::Gitlab,
                "local" => SourceKind::Local,
                _ => SourceKind::Git,
            },
            url: entry.source_url.clone(),
            reference: entry.reference.clone(),
            subpath: None,
            skill: None,
        };
        let prev = match preview(&source, folders) {
            Ok(p) => p,
            Err(error) => {
                failed.push((upd.name.clone(), error.to_string()));
                continue;
            }
        };
        let res = match upd.kind {
            ArtifactKind::Mod => install(
                &prev,
                std::slice::from_ref(&upd.name),
                &[],
                folders,
                &InstallOptions::default(),
                stamp,
            ),
            ArtifactKind::Layout => install(
                &prev,
                &[],
                std::slice::from_ref(&upd.name),
                folders,
                &InstallOptions::default(),
                stamp,
            ),
        };
        match res {
            Ok(_) => {
                lock = HerdrLock::read(&folders.lock)?;
                applied.push(upd);
            }
            Err(error) => failed.push((upd.name.clone(), error.to_string())),
        }
    }

    Ok((applied, failed))
}

/// Static audit result for one installed mod or layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledAudit {
    pub kind: ArtifactKind,
    pub name: String,
    pub keeper: Keeper,
    pub hash: Option<String>,
    pub report: AuditReport,
}

/// Runs static audit + structural validation on installed mods and/or layouts.
/// By default skips Herdr's shipped items unless `include_shipped` is true or explicitly named.
pub fn audit_installed(
    folders: &Folders,
    kind_filter: Option<ArtifactKind>,
    names: &[String],
    include_shipped: bool,
) -> Result<Vec<InstalledAudit>, HerdrError> {
    let inventory = list(folders);
    let available_mods: BTreeSet<String> = inventory.mods.iter().map(|m| m.name.clone()).collect();
    let mut results = Vec::new();

    if kind_filter.is_none() || kind_filter == Some(ArtifactKind::Mod) {
        for item in &inventory.mods {
            let explicitly_named = names.iter().any(|n| n == &item.name);
            if !names.is_empty() && !explicitly_named {
                continue;
            }
            if item.keeper == Keeper::Shipped && !include_shipped && !explicitly_named {
                continue;
            }
            let report = audit::audit_mod(&item.name, &item.path)?;
            results.push(InstalledAudit {
                kind: ArtifactKind::Mod,
                name: item.name.clone(),
                keeper: item.keeper,
                hash: item.hash.clone(),
                report,
            });
        }
    }

    if kind_filter.is_none() || kind_filter == Some(ArtifactKind::Layout) {
        for item in &inventory.layouts {
            let explicitly_named = names.iter().any(|n| n == &item.name);
            if !names.is_empty() && !explicitly_named {
                continue;
            }
            if item.keeper == Keeper::Shipped && !include_shipped && !explicitly_named {
                continue;
            }
            let label = format!("layouts/{}.json", item.name);
            let report = audit::audit_layout(&label, &item.path, Some(&available_mods))?;
            results.push(InstalledAudit {
                kind: ArtifactKind::Layout,
                name: item.name.clone(),
                keeper: item.keeper,
                hash: item.hash.clone(),
                report,
            });
        }
    }

    Ok(results)
}

/// Runs `herdr-app check` on one installed mod (on demand).
pub fn verify_mod(folders: &Folders, name: &str) -> Result<CheckOutcome, HerdrError> {
    let mod_dir = folders.mods_dir().join(name);
    if !mod_dir.is_dir() {
        return Err(HerdrError::NotInstalled {
            kind: ArtifactKind::Mod,
            name: name.to_string(),
        });
    }
    let binary = folders.binary().ok_or(HerdrError::BinaryNotFound)?;
    check::run_check(&binary, &folders.herdr_home, name, &mod_dir)
}

/// Files excluded when copying or hashing a mod folder.
fn excluded_mod_entry(name: &str, is_dir: bool) -> bool {
    if name.starts_with('.') {
        return true;
    }
    if is_dir {
        return matches!(name, "node_modules" | "__pycache__");
    }
    matches!(
        name,
        "RECIPE.md" | "preview.png" | "jsconfig.json" | "keys.json"
    ) || name.ends_with(".d.ts")
        || name.ends_with(".test.mjs")
        || name.ends_with(".test.js")
}

/// Copies a mod folder from `src` to `dst`, excluding repo-only/test/generated files.
fn copy_mod_folder(src: &Path, dst: &Path) -> Result<(), HerdrError> {
    let parent = dst.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "mod destination has no parent",
        )
    })?;
    fs::create_dir_all(parent)?;
    let staging = parent.join(format!(
        ".patchbay-mod-staging-{}-{}",
        std::process::id(),
        dst.file_name().and_then(|n| n.to_str()).unwrap_or("mod")
    ));
    let _ = fs::remove_dir_all(&staging);
    let canonical_src = fs::canonicalize(src)?;
    copy_dir_filtered(src, &canonical_src, &staging)?;
    if dst.exists() {
        fs::remove_dir_all(dst)?;
    }
    fs::rename(&staging, dst)?;
    Ok(())
}

fn copy_dir_filtered(src: &Path, root: &Path, dst: &Path) -> Result<(), HerdrError> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let kind = entry.file_type()?;
        let is_dir = if kind.is_symlink() {
            match fs::canonicalize(&path) {
                Ok(target) if target.starts_with(root) => target.is_dir(),
                _ => continue,
            }
        } else {
            kind.is_dir()
        };
        if excluded_mod_entry(&name, is_dir) {
            continue;
        }
        let target = dst.join(&name);
        if is_dir {
            copy_dir_filtered(&path, root, &target)?;
        } else if path.is_file() {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

/// Content hash of a mod folder (reusing Patchbay's deterministic `folder_hash`).
pub fn mod_folder_hash(folder: &Path) -> std::io::Result<String> {
    folder_hash(folder)
}

/// SHA-256 hex digest of a single file (for layouts).
pub fn file_sha256(path: &Path) -> std::io::Result<String> {
    let bytes = fs::read(path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(format!("{:x}", hasher.finalize()))
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}
