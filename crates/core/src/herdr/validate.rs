//! Pure static validation of Herdr mods (`mod.json`, `main.js`, `link.js`, asset references) and layouts
//! (`layouts/<name>.json`). Nothing is executed here.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How severe a structural validation issue is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValidationLevel {
    Error,
    Warning,
}

/// One structural issue found in a mod or layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationIssue {
    pub level: ValidationLevel,
    pub file: String,
    pub message: String,
}

/// Summary of a mod's `mod.json` and entry points.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModMeta {
    pub place: Option<String>,
    pub size: Option<u64>,
    pub focusable: bool,
    pub palette_count: usize,
    pub link_handler_count: usize,
    pub has_main: bool,
    pub has_link: bool,
}

const VALID_PLACES: &[&str] = &["right", "left", "top", "bottom", "none"];
const VALID_LINK_KINDS: &[&str] = &["file", "url"];
const VALID_NODE_TYPES: &[&str] = &["block", "row", "column", "stack"];

static ASSET_CALL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\b(?:image|svg)\(\s*["']mods/([^/"']+)/([^"']+)["']\s*\)"#)
        .expect("asset regex is valid")
});

static HANDLE_LINK_EXPORT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bexport\s+(?:async\s+)?(?:function\s+handleLink\b|(?:const|let|var)\s+handleLink\b|\{[^}]*\bhandleLink\b)")
        .expect("handleLink export regex is valid")
});

/// Reads a mod's metadata summary from `folder`.
pub fn read_mod_meta(folder: &Path) -> ModMeta {
    let mut meta = ModMeta {
        has_main: folder.join("main.js").is_file(),
        has_link: folder.join("link.js").is_file(),
        ..Default::default()
    };
    let Ok(text) = fs::read_to_string(folder.join("mod.json")) else {
        return meta;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return meta;
    };
    let Some(obj) = value.as_object() else {
        return meta;
    };
    meta.place = obj.get("place").and_then(Value::as_str).map(String::from);
    meta.size = obj.get("size").and_then(Value::as_u64);
    meta.focusable = obj
        .get("focusable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    meta.palette_count = obj
        .get("palette")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    meta.link_handler_count = obj
        .get("link_handlers")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    meta
}

/// Validates a mod folder's structure without running any JavaScript.
pub fn validate_mod(name: &str, folder: &Path) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();
    let has_main = folder.join("main.js").is_file();
    let has_link = folder.join("link.js").is_file();
    if !has_main && !has_link {
        issues.push(ValidationIssue {
            level: ValidationLevel::Error,
            file: "main.js".to_string(),
            message: "Mod has neither main.js nor link.js".to_string(),
        });
    }

    let mut expects_link_handler = false;
    let mod_json_path = folder.join("mod.json");
    if mod_json_path.is_file() {
        match fs::read_to_string(&mod_json_path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        {
            None => issues.push(ValidationIssue {
                level: ValidationLevel::Error,
                file: "mod.json".to_string(),
                message: "mod.json is not valid JSON".to_string(),
            }),
            Some(value) => validate_mod_json(&value, &mut expects_link_handler, &mut issues),
        }
    }

    if expects_link_handler && !has_link {
        issues.push(ValidationIssue {
            level: ValidationLevel::Error,
            file: "link.js".to_string(),
            message: "mod.json declares link_handlers, but link.js is missing".to_string(),
        });
    }

    if has_link
        && let Ok(text) = fs::read_to_string(folder.join("link.js"))
        && !HANDLE_LINK_EXPORT.is_match(&text)
    {
        issues.push(ValidationIssue {
            level: ValidationLevel::Error,
            file: "link.js".to_string(),
            message: "link.js does not appear to export handleLink".to_string(),
        });
    }

    // Check `image("mods/<name>/...")` and `svg("mods/<name>/...")` asset references inside JS files.
    check_asset_refs(name, folder, folder, "", &mut issues);

    issues
}

fn validate_mod_json(
    value: &Value,
    expects_link_handler: &mut bool,
    issues: &mut Vec<ValidationIssue>,
) {
    let Some(obj) = value.as_object() else {
        issues.push(ValidationIssue {
            level: ValidationLevel::Error,
            file: "mod.json".to_string(),
            message: "mod.json must be a JSON object".to_string(),
        });
        return;
    };

    if let Some(place) = obj.get("place") {
        match place.as_str() {
            Some(s) if VALID_PLACES.contains(&s) => {}
            _ => issues.push(ValidationIssue {
                level: ValidationLevel::Error,
                file: "mod.json".to_string(),
                message: format!(
                    "Invalid place {place}: expected one of {}",
                    VALID_PLACES.join(", ")
                ),
            }),
        }
    }

    if let Some(size) = obj.get("size")
        && size.as_f64().is_none_or(|n| n <= 0.0)
    {
        issues.push(ValidationIssue {
            level: ValidationLevel::Error,
            file: "mod.json".to_string(),
            message: "size must be a positive number".to_string(),
        });
    }

    if let Some(focusable) = obj.get("focusable")
        && !focusable.is_boolean()
    {
        issues.push(ValidationIssue {
            level: ValidationLevel::Error,
            file: "mod.json".to_string(),
            message: "focusable must be true or false".to_string(),
        });
    }

    if let Some(handlers) = obj.get("link_handlers") {
        match handlers.as_array() {
            None => issues.push(ValidationIssue {
                level: ValidationLevel::Error,
                file: "mod.json".to_string(),
                message: "link_handlers must be an array".to_string(),
            }),
            Some(list) => {
                if !list.is_empty() {
                    *expects_link_handler = true;
                }
                for (index, item) in list.iter().enumerate() {
                    let Some(rule) = item.as_object() else {
                        issues.push(ValidationIssue {
                            level: ValidationLevel::Error,
                            file: "mod.json".to_string(),
                            message: format!("link_handlers[{index}] must be an object"),
                        });
                        continue;
                    };
                    match rule.get("kind").and_then(Value::as_str) {
                        Some(kind) if VALID_LINK_KINDS.contains(&kind) => {}
                        _ => issues.push(ValidationIssue {
                            level: ValidationLevel::Error,
                            file: "mod.json".to_string(),
                            message: format!(
                                "link_handlers[{index}].kind must be \"file\" or \"url\""
                            ),
                        }),
                    }
                    match rule.get("pattern").and_then(Value::as_str) {
                        Some(pattern) => {
                            if let Err(error) = Regex::new(pattern) {
                                issues.push(ValidationIssue {
                                    level: ValidationLevel::Error,
                                    file: "mod.json".to_string(),
                                    message: format!(
                                        "link_handlers[{index}].pattern is not a valid Rust regex: {error}"
                                    ),
                                });
                            }
                        }
                        None => issues.push(ValidationIssue {
                            level: ValidationLevel::Error,
                            file: "mod.json".to_string(),
                            message: format!("link_handlers[{index}].pattern must be a string"),
                        }),
                    }
                }
            }
        }
    }

    if let Some(palette) = obj.get("palette") {
        match palette.as_array() {
            None => issues.push(ValidationIssue {
                level: ValidationLevel::Error,
                file: "mod.json".to_string(),
                message: "palette must be an array".to_string(),
            }),
            Some(list) => {
                for (index, item) in list.iter().enumerate() {
                    let Some(entry) = item.as_object() else {
                        issues.push(ValidationIssue {
                            level: ValidationLevel::Warning,
                            file: "mod.json".to_string(),
                            message: format!(
                                "palette[{index}] is not an object (Herdr will skip it)"
                            ),
                        });
                        continue;
                    };
                    let title_ok = entry
                        .get("title")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty());
                    let cmd_ok = entry
                        .get("command")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty());
                    if !title_ok || !cmd_ok {
                        issues.push(ValidationIssue {
                            level: ValidationLevel::Warning,
                            file: "mod.json".to_string(),
                            message: format!("palette[{index}] needs non-empty title and command"),
                        });
                    }
                    if entry.get("group").and_then(Value::as_str) == Some("Recent") {
                        issues.push(ValidationIssue {
                            level: ValidationLevel::Warning,
                            file: "mod.json".to_string(),
                            message: format!("palette[{index}] uses reserved group \"Recent\""),
                        });
                    }
                }
            }
        }
    }
}

fn check_asset_refs(
    mod_name: &str,
    root: &Path,
    dir: &Path,
    prefix: &str,
    issues: &mut Vec<ValidationIssue>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.starts_with('.') || file_name == "node_modules" {
            continue;
        }
        let rel = if prefix.is_empty() {
            file_name.clone()
        } else {
            format!("{prefix}/{file_name}")
        };
        if path.is_dir() {
            check_asset_refs(mod_name, root, &path, &rel, issues);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| matches!(ext, "js" | "mjs"))
            && let Ok(text) = fs::read_to_string(&path)
        {
            for cap in ASSET_CALL.captures_iter(&text) {
                let target_mod = &cap[1];
                let asset = &cap[2];
                if target_mod == mod_name && !root.join(asset).is_file() {
                    issues.push(ValidationIssue {
                        level: ValidationLevel::Warning,
                        file: rel.clone(),
                        message: format!(
                            "References asset mods/{target_mod}/{asset}, which is missing"
                        ),
                    });
                }
            }
        }
    }
}

/// Extracts all mod names referenced by a layout JSON value.
pub fn layout_referenced_mods(value: &Value) -> BTreeSet<String> {
    let mut mods = BTreeSet::new();
    collect_layout_mods(value, true, &mut mods);
    mods
}

fn collect_layout_mods(value: &Value, is_root: bool, mods: &mut BTreeSet<String>) {
    let Some(obj) = value.as_object() else {
        return;
    };
    if is_root {
        if let Some(menu) = obj.get("terminal_menu").and_then(Value::as_str)
            && !menu.is_empty()
        {
            mods.insert(menu.to_string());
        }
        if let Some(toast) = obj.get("toast").and_then(Value::as_str)
            && !toast.is_empty()
        {
            mods.insert(toast.to_string());
        }
        if let Some(handlers) = obj.get("link_handlers").and_then(Value::as_array) {
            for item in handlers {
                if let Some(name) = item.as_str()
                    && !name.is_empty()
                {
                    mods.insert(name.to_string());
                }
            }
        }
    }
    if let Some(content) = obj.get("content").and_then(Value::as_object)
        && let Some(name) = content.get("mod").and_then(Value::as_str)
        && !name.is_empty()
    {
        mods.insert(name.to_string());
    }
    if let Some(header) = obj.get("header").and_then(Value::as_str)
        && header != "tabs"
        && !header.is_empty()
    {
        mods.insert(header.to_string());
    }
    if let Some(pane) = obj.get("pane").and_then(Value::as_object)
        && let Some(header) = pane.get("header").and_then(Value::as_str)
        && !header.is_empty()
    {
        mods.insert(header.to_string());
    }
    if let Some(children) = obj.get("children").and_then(Value::as_array) {
        for child in children {
            collect_layout_mods(child, false, mods);
        }
    }
    if let Some(floating) = obj.get("floating").and_then(Value::as_array) {
        for item in floating {
            collect_layout_mods(item, false, mods);
        }
    }
}

/// Validates a layout JSON file and checks that every referenced mod is in `available_mods` (if provided).
pub fn validate_layout(
    file_label: &str,
    text: &str,
    available_mods: Option<&BTreeSet<String>>,
) -> (BTreeSet<String>, Vec<ValidationIssue>) {
    let mut issues = Vec::new();
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            issues.push(ValidationIssue {
                level: ValidationLevel::Error,
                file: file_label.to_string(),
                message: format!("Layout is not valid JSON: {error}"),
            });
            return (BTreeSet::new(), issues);
        }
    };

    validate_layout_node(file_label, &value, &mut issues);
    let referenced = layout_referenced_mods(&value);
    if let Some(available) = available_mods {
        for mod_name in &referenced {
            if !available.contains(mod_name) {
                issues.push(ValidationIssue {
                    level: ValidationLevel::Warning,
                    file: file_label.to_string(),
                    message: format!(
                        "Layout references mod “{mod_name}”, which is not installed or bundled"
                    ),
                });
            }
        }
    }
    (referenced, issues)
}

fn validate_layout_node(file: &str, node: &Value, issues: &mut Vec<ValidationIssue>) {
    let Some(obj) = node.as_object() else {
        issues.push(ValidationIssue {
            level: ValidationLevel::Error,
            file: file.to_string(),
            message: "Layout node must be a JSON object".to_string(),
        });
        return;
    };
    if let Some(kind) = obj.get("type").and_then(Value::as_str) {
        if !VALID_NODE_TYPES.contains(&kind) {
            issues.push(ValidationIssue {
                level: ValidationLevel::Error,
                file: file.to_string(),
                message: format!("Unknown layout node type “{kind}”"),
            });
        }
    } else if let Some(root) = obj.get("root") {
        // Some layouts wrap the tree under `"root"`.
        validate_layout_node(file, root, issues);
        return;
    } else {
        issues.push(ValidationIssue {
            level: ValidationLevel::Error,
            file: file.to_string(),
            message: "Layout node is missing a valid “type” (block, row, column, or stack)"
                .to_string(),
        });
    }
    if let Some(children) = obj.get("children").and_then(Value::as_array) {
        for child in children {
            validate_layout_node(file, child, issues);
        }
    }
}
