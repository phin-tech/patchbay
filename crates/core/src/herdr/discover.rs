//! Discovering Herdr mods and layouts in a fetched repository or local folder.
//!
//! Covers the real-world shapes used across `herdr.dev/mods`, `herdr.dev/layouts`, and `topic:herdr-mod` repos:
//! 1. Standard root: `mods/<name>/` and `layouts/<name>.json` (with optional `keys.json` / `RECIPE.md` beside them).
//! 2. Nested `mod/` folder: `mod/mods/<name>/`, `mod/layouts/<name>.json`, `mod/keys.json`.
//! 3. Multi-package repos: `packages/<pkg>/mods/<name>/`, `packages/<pkg>/layouts/<name>.json`, `packages/<pkg>/keys.json`.
//! 4. Standalone mod root: the folder itself contains `main.js` or `link.js` (and optionally `mod.json`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::skills::discover::Links;
use crate::skills::folder_name;

use super::validate::{self, ModMeta};

/// A mod discovered inside a source repository or folder.
#[derive(Debug, Clone)]
pub struct FoundMod {
    pub name: String,
    pub path: PathBuf,
    pub subpath: String,
    pub meta: ModMeta,
    /// Optional `keys.json` beside this mod's `mods/` container.
    pub keys_json: Option<PathBuf>,
    /// Optional `RECIPE.md` beside this mod's `mods/` container.
    pub recipe: Option<PathBuf>,
}

/// A layout discovered inside a source repository or folder.
#[derive(Debug, Clone)]
pub struct FoundLayout {
    pub name: String,
    pub path: PathBuf,
    pub subpath: String,
    /// Mod names referenced by this layout JSON.
    pub referenced_mods: Vec<String>,
    /// Optional preview asset (`<name>.svg` or `<name>.png`) beside the layout JSON.
    pub preview: Option<PathBuf>,
    pub keys_json: Option<PathBuf>,
    pub recipe: Option<PathBuf>,
}

/// Everything discovered in a source.
#[derive(Debug, Clone, Default)]
pub struct Discovered {
    pub mods: Vec<FoundMod>,
    pub layouts: Vec<FoundLayout>,
}

impl Discovered {
    pub fn is_empty(&self) -> bool {
        self.mods.is_empty() && self.layouts.is_empty()
    }
}

/// Discovers mods and layouts under `root` (or `root/subpath` if given).
pub fn discover(
    root: &Path,
    subpath: Option<&str>,
    fallback_name: Option<&str>,
    links: Links,
) -> std::io::Result<Discovered> {
    let base = match subpath {
        Some(sub) if !sub.is_empty() => root.join(sub),
        _ => root.to_path_buf(),
    };
    if !base.is_dir() {
        return Ok(Discovered::default());
    }
    let canonical_root = fs::canonicalize(root)?;

    let mut mods: BTreeMap<String, FoundMod> = BTreeMap::new();
    let mut layouts: BTreeMap<String, FoundLayout> = BTreeMap::new();

    // 1. Standard root container (`<base>/mods/*`, `<base>/layouts/*.json`).
    scan_container(&base, root, &canonical_root, links, &mut mods, &mut layouts);

    // 2. Nested `mod/` container (`<base>/mod/mods/*`).
    let mod_container = base.join("mod");
    if mod_container.is_dir() && safe_path(&mod_container, &canonical_root, links) {
        scan_container(
            &mod_container,
            root,
            &canonical_root,
            links,
            &mut mods,
            &mut layouts,
        );
    }

    // 3. Multi-package `packages/*/` containers (`<base>/packages/<pkg>/mods/*`).
    let packages_dir = base.join("packages");
    if packages_dir.is_dir()
        && safe_path(&packages_dir, &canonical_root, links)
        && let Ok(entries) = fs::read_dir(&packages_dir)
    {
        let mut pkg_dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && safe_path(path, &canonical_root, links))
            .collect();
        pkg_dirs.sort();
        for pkg in pkg_dirs {
            scan_container(&pkg, root, &canonical_root, links, &mut mods, &mut layouts);
        }
    }

    // 4. Standalone mod root: `<base>` itself has `main.js` or `link.js` (and wasn't already found).
    if mods.is_empty() && is_mod_dir(&base) {
        let name = fallback_name
            .map(folder_name)
            .filter(|n| !n.is_empty())
            .or_else(|| {
                base.file_name()
                    .and_then(|n| n.to_str())
                    .map(folder_name)
                    .filter(|n| !n.is_empty())
            })
            .unwrap_or_else(|| "mod".to_string());
        let rel = relative_to(&base, root);
        let keys_json = base
            .join("keys.json")
            .is_file()
            .then(|| base.join("keys.json"));
        let recipe = base
            .join("RECIPE.md")
            .is_file()
            .then(|| base.join("RECIPE.md"));
        mods.insert(
            name.clone(),
            FoundMod {
                name,
                meta: validate::read_mod_meta(&base),
                path: base,
                subpath: rel,
                keys_json,
                recipe,
            },
        );
    }

    Ok(Discovered {
        mods: mods.into_values().collect(),
        layouts: layouts.into_values().collect(),
    })
}

fn scan_container(
    container: &Path,
    repo_root: &Path,
    canonical_root: &Path,
    links: Links,
    mods: &mut BTreeMap<String, FoundMod>,
    layouts: &mut BTreeMap<String, FoundLayout>,
) {
    let keys_json = container
        .join("keys.json")
        .is_file()
        .then(|| container.join("keys.json"));
    let recipe = container
        .join("RECIPE.md")
        .is_file()
        .then(|| container.join("RECIPE.md"));

    let mods_dir = container.join("mods");
    if mods_dir.is_dir()
        && safe_path(&mods_dir, canonical_root, links)
        && let Ok(entries) = fs::read_dir(&mods_dir)
    {
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && safe_path(path, canonical_root, links))
            .collect();
        dirs.sort();
        for dir in dirs {
            if !is_mod_dir(&dir) {
                continue;
            }
            let Some(raw_name) = dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let name = folder_name(raw_name);
            if name.is_empty() || mods.contains_key(&name) {
                continue;
            }
            let mod_keys = dir
                .join("keys.json")
                .is_file()
                .then(|| dir.join("keys.json"))
                .or_else(|| keys_json.clone());
            let mod_recipe = dir
                .join("RECIPE.md")
                .is_file()
                .then(|| dir.join("RECIPE.md"))
                .or_else(|| recipe.clone());
            mods.insert(
                name.clone(),
                FoundMod {
                    name,
                    meta: validate::read_mod_meta(&dir),
                    subpath: relative_to(&dir, repo_root),
                    path: dir,
                    keys_json: mod_keys,
                    recipe: mod_recipe,
                },
            );
        }
    }

    let layouts_dir = container.join("layouts");
    if layouts_dir.is_dir()
        && safe_path(&layouts_dir, canonical_root, links)
        && let Ok(entries) = fs::read_dir(&layouts_dir)
    {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path.extension().and_then(|e| e.to_str()) == Some("json")
                    && safe_path(path, canonical_root, links)
            })
            .collect();
        files.sort();
        for file in files {
            let Some(stem) = file.file_stem().and_then(|n| n.to_str()) else {
                continue;
            };
            let name = folder_name(stem);
            if name.is_empty() || layouts.contains_key(&name) {
                continue;
            }
            let referenced_mods = fs::read_to_string(&file)
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .map(|value| {
                    validate::layout_referenced_mods(&value)
                        .into_iter()
                        .collect()
                })
                .unwrap_or_default();
            let preview = ["svg", "png"]
                .iter()
                .map(|ext| layouts_dir.join(format!("{stem}.{ext}")))
                .find(|candidate| candidate.is_file());
            layouts.insert(
                name.clone(),
                FoundLayout {
                    name,
                    subpath: relative_to(&file, repo_root),
                    path: file,
                    referenced_mods,
                    preview,
                    keys_json: keys_json.clone(),
                    recipe: recipe.clone(),
                },
            );
        }
    }
}

fn is_mod_dir(dir: &Path) -> bool {
    dir.join("main.js").is_file() || dir.join("link.js").is_file() || dir.join("mod.json").is_file()
}

fn safe_path(path: &Path, canonical_root: &Path, links: Links) -> bool {
    match links {
        Links::Followed => true,
        Links::StayInside => {
            fs::canonicalize(path).is_ok_and(|real| real.starts_with(canonical_root))
        }
    }
}

fn relative_to(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}
