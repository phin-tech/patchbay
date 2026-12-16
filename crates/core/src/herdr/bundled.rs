//! Patchbay's own bundled Herdr mod (`herdr/patchbay-mod/mods/patchbay/`), compiled into the binary so it can be
//! installed offline from the app or CLI without reaching GitHub.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{Folders, HerdrError, HerdrLock, LockEntry, mod_folder_hash, read_shipped};
use crate::skills::Stamp;

/// The mod folder name under `~/.config/herdr-app/mods/`.
pub const PATCHBAY_MOD_NAME: &str = "patchbay";

/// Lock `sourceType` value for mods bundled inside Patchbay.
pub const BUNDLED_SOURCE_TYPE: &str = "bundled";

const BUNDLED_FILES: &[(&str, &[u8])] = &[
    (
        "mod.json",
        include_bytes!("../../../../herdr/patchbay-mod/mods/patchbay/mod.json"),
    ),
    (
        "main.js",
        include_bytes!("../../../../herdr/patchbay-mod/mods/patchbay/main.js"),
    ),
    (
        "model.js",
        include_bytes!("../../../../herdr/patchbay-mod/mods/patchbay/model.js"),
    ),
    (
        "jobs.js",
        include_bytes!("../../../../herdr/patchbay-mod/mods/patchbay/jobs.js"),
    ),
    (
        "channel.js",
        include_bytes!("../../../../herdr/patchbay-mod/mods/patchbay/channel.js"),
    ),
    (
        "loader.js",
        include_bytes!("../../../../herdr/patchbay-mod/mods/patchbay/loader.js"),
    ),
    (
        "operations.js",
        include_bytes!("../../../../herdr/patchbay-mod/mods/patchbay/operations.js"),
    ),
    (
        "version.js",
        include_bytes!("../../../../herdr/patchbay-mod/mods/patchbay/version.js"),
    ),
    (
        "mark.svg",
        include_bytes!("../../../../herdr/patchbay-mod/mods/patchbay/mark.svg"),
    ),
];

/// Whether installing Patchbay's bundled Herdr mod installed it fresh, updated it, or found it already current.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BundledInstallStatus {
    Installed,
    Updated,
    AlreadyUpToDate,
}

/// Outcome of installing Patchbay's own bundled Herdr mod.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BundledInstallOutcome {
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    pub hash: String,
    pub status: BundledInstallStatus,
}

/// Writes the bundled `patchbay` mod files into `dest`, creating parent directories as needed.
fn write_bundled_files(dest: &Path) -> Result<(), HerdrError> {
    fs::create_dir_all(dest)?;
    for (rel, bytes) in BUNDLED_FILES {
        let target = dest.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        crate::write_atomically(&target, bytes)?;
    }
    Ok(())
}

/// Computes the deterministic folder hash of the bundled `patchbay` mod.
pub fn patchbay_mod_hash() -> Result<String, HerdrError> {
    let unique = format!(
        "patchbay-bundled-mod-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let root = std::env::temp_dir().join(unique);
    let staged = root.join(PATCHBAY_MOD_NAME);
    let result = write_bundled_files(&staged).and_then(|()| Ok(mod_folder_hash(&staged)?));
    let _ = fs::remove_dir_all(&root);
    result
}

/// Installs (or updates) Patchbay's own bundled Herdr mod into `folders.mods_dir()/patchbay`.
///
/// Refuses to overwrite a Herdr-shipped mod, an unmanaged user folder/symlink, or a locally edited managed mod.
pub fn install_patchbay_mod(
    folders: &Folders,
    stamp: &Stamp,
) -> Result<BundledInstallOutcome, HerdrError> {
    let (shipped_mods, _) = read_shipped(&folders.herdr_home);
    if shipped_mods.contains(PATCHBAY_MOD_NAME) {
        return Err(HerdrError::Shipped(PATCHBAY_MOD_NAME.to_string()));
    }

    let mut lock = HerdrLock::read(&folders.lock)?;
    let dest = folders.mods_dir().join(PATCHBAY_MOD_NAME);
    let existing_entry = lock.mods.get(PATCHBAY_MOD_NAME).cloned();
    let exists_on_disk = dest.exists() || dest.symlink_metadata().is_ok();

    if exists_on_disk {
        match &existing_entry {
            None => return Err(HerdrError::NotOurs(PATCHBAY_MOD_NAME.to_string())),
            Some(entry) => {
                if let Ok(current_hash) = mod_folder_hash(&dest)
                    && current_hash != entry.hash
                {
                    return Err(HerdrError::Edited(PATCHBAY_MOD_NAME.to_string()));
                }
            }
        }
    }

    let version = crate::version().to_string();
    let bundled_hash = patchbay_mod_hash()?;

    if exists_on_disk
        && let Some(entry) = &existing_entry
        && entry.source_type == BUNDLED_SOURCE_TYPE
        && entry.hash == bundled_hash
    {
        return Ok(BundledInstallOutcome {
            name: PATCHBAY_MOD_NAME.to_string(),
            version,
            path: dest,
            hash: bundled_hash,
            status: BundledInstallStatus::AlreadyUpToDate,
        });
    }

    let was_installed = existing_entry.is_some() && exists_on_disk;
    if exists_on_disk {
        fs::remove_dir_all(&dest)?;
    }
    write_bundled_files(&dest)?;

    let installed_at = existing_entry
        .as_ref()
        .map(|e| e.installed_at.clone())
        .unwrap_or_else(|| stamp.as_str().to_string());

    lock.mods.insert(
        PATCHBAY_MOD_NAME.to_string(),
        LockEntry {
            source: "Bundled with Patchbay".to_string(),
            source_type: BUNDLED_SOURCE_TYPE.to_string(),
            source_url: "patchbay".to_string(),
            reference: None,
            subpath: None,
            commit: Some(version.clone()),
            hash: bundled_hash.clone(),
            installed_at,
            updated_at: stamp.as_str().to_string(),
            bundled_mods: Vec::new(),
        },
    );
    lock.write(&folders.lock)?;

    Ok(BundledInstallOutcome {
        name: PATCHBAY_MOD_NAME.to_string(),
        version,
        path: dest,
        hash: bundled_hash,
        status: if was_installed {
            BundledInstallStatus::Updated
        } else {
            BundledInstallStatus::Installed
        },
    })
}
