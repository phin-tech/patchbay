//! UniFFI exports for Herdr mods and layouts (`~/.config/herdr-app/mods/` and `layouts/`): inventory, static
//! capability and security auditing, structural validation, source discovery, installation with optional `keys.json`
//! merging, updates, removal, and on-demand `herdr-app check`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use patchbay_core::Settings;
use patchbay_core::herdr::{
    self, ArtifactKind, AuditReport, CheckOutcome, HerdrError, InstallOptions, Keeper, ModFinding,
    ModSeverity, ValidationLevel,
};
use patchbay_core::skills::audit::Approvals;
use patchbay_core::skills::{SkillsError, Source, Stamp};

use crate::library::{FindingFileGroupView, FindingLineView};
use crate::query::Query;
use crate::{Core, FfiError};

/// Whether a Herdr item is a mod or a layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HerdrKind {
    Mod,
    Layout,
}

impl From<ArtifactKind> for HerdrKind {
    fn from(kind: ArtifactKind) -> Self {
        match kind {
            ArtifactKind::Mod => Self::Mod,
            ArtifactKind::Layout => Self::Layout,
        }
    }
}

impl From<HerdrKind> for ArtifactKind {
    fn from(kind: HerdrKind) -> Self {
        match kind {
            HerdrKind::Mod => Self::Mod,
            HerdrKind::Layout => Self::Layout,
        }
    }
}

/// Who owns a Herdr mod or layout on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HerdrKeeper {
    Shipped,
    Managed,
    Unmanaged,
}

impl From<Keeper> for HerdrKeeper {
    fn from(keeper: Keeper) -> Self {
        match keeper {
            Keeper::Shipped => Self::Shipped,
            Keeper::Managed => Self::Managed,
            Keeper::Unmanaged => Self::Unmanaged,
        }
    }
}

/// One structural validation issue in a mod's `mod.json`/`link.js` or a layout JSON.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HerdrValidationIssueView {
    pub is_error: bool,
    pub message: String,
}

/// Flat master-detail model for an installed Herdr mod or layout.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HerdrItemView {
    pub id: String,
    pub kind: HerdrKind,
    pub name: String,
    pub keeper: HerdrKeeper,
    pub provenance: String,
    pub commit: Option<String>,
    pub edited: bool,
    pub path: String,
    pub reveal_path: String,
    pub place: Option<String>,
    pub size: Option<u32>,
    pub focusable: bool,
    pub has_link_handler: bool,
    pub referenced_mods: Vec<String>,
    pub capabilities: Vec<String>,
    pub approval_key: String,
    pub content_hash: Option<String>,
    pub approved: bool,
    pub warning_count: u32,
    pub unapproved_warning_count: u32,
    pub finding_groups: Vec<FindingFileGroupView>,
    pub validation_issues: Vec<HerdrValidationIssueView>,
    pub has_validation_errors: bool,
    pub body_preview: String,
}

/// One mod or layout discovered in a remote or local source before installation.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HerdrDiscoveredItemView {
    pub id: String,
    pub kind: HerdrKind,
    pub name: String,
    pub already_installed: bool,
    pub capabilities: Vec<String>,
    pub warning_count: u32,
    pub validation_error_count: u32,
    pub referenced_mods: Vec<String>,
    pub keys_to_add: u32,
    pub keys_conflicts: u32,
    pub finding_groups: Vec<FindingFileGroupView>,
}

/// Pending upstream update for a managed Herdr mod or layout.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HerdrUpdateView {
    pub id: String,
    pub kind: HerdrKind,
    pub name: String,
    pub source: String,
    pub commit: Option<String>,
    pub warning_count: u32,
    pub finding_groups: Vec<FindingFileGroupView>,
}

/// Result of running `herdr-app check` on demand against an installed mod.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HerdrCheckOutcomeView {
    pub mod_name: String,
    pub passed: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub warnings: Vec<String>,
}

impl From<CheckOutcome> for HerdrCheckOutcomeView {
    fn from(outcome: CheckOutcome) -> Self {
        Self {
            mod_name: outcome.mod_name,
            passed: outcome.passed,
            exit_code: outcome.exit_code,
            stdout: outcome.stdout,
            stderr: outcome.stderr,
            warnings: outcome.warnings,
        }
    }
}

#[uniffi::export]
impl Core {
    /// Lists every installed Herdr mod and layout matching `filter`, with static capabilities, findings, and
    /// structural validation.
    pub fn list_herdr(&self, filter: String) -> Vec<HerdrItemView> {
        let query = Query::plain(&filter);
        let settings = Settings::load(&self.home.settings());
        let folders = self.herdr_folders(&settings);
        let approvals = Approvals::read(&self.home.audit_approvals());
        let inventory = herdr::list(&folders);
        let available_mods: BTreeSet<String> =
            inventory.mods.iter().map(|m| m.name.clone()).collect();

        let mut out = Vec::new();

        for item in inventory.mods {
            let provenance = match item.keeper {
                Keeper::Shipped => "Shipped by Herdr".to_string(),
                Keeper::Managed => item
                    .source
                    .clone()
                    .unwrap_or_else(|| "Managed by Patchbay".to_string()),
                Keeper::Unmanaged => match &item.symlink {
                    Some(target) => format!("Linked — {}", self.tilde_path(target)),
                    None => "Local — your own".to_string(),
                },
            };
            if !query.matches(&[&item.name, &provenance, "mod"]) {
                continue;
            }
            let report = herdr::audit::audit_mod(&item.name, &item.path).unwrap_or_default();
            let key = herdr::approval_key(ArtifactKind::Mod, &item.name);
            let approved = approvals.is_approved(&key, item.hash.as_deref());
            let warning_count = warning_finding_count(&report);
            let unapproved_warning_count = if item.keeper == Keeper::Shipped || approved {
                0
            } else {
                warning_count
            };
            let has_validation_errors = report.has_errors();
            let reveal_path = item.path.display().to_string();
            let path = self.tilde_path(&item.path);
            let body_preview = mod_body_preview(&item.path);

            out.push(HerdrItemView {
                id: format!("mod:{}", item.name),
                kind: HerdrKind::Mod,
                name: item.name,
                keeper: item.keeper.into(),
                provenance,
                commit: item.commit.as_deref().map(short_commit),
                edited: item.edited,
                path,
                reveal_path,
                place: item.meta.place,
                size: item.meta.size.map(|s| s as u32),
                focusable: item.meta.focusable,
                has_link_handler: report.capabilities.link_handler,
                referenced_mods: Vec::new(),
                capabilities: report
                    .capabilities
                    .labels()
                    .into_iter()
                    .map(String::from)
                    .collect(),
                approval_key: key,
                content_hash: item.hash,
                approved,
                warning_count,
                unapproved_warning_count,
                finding_groups: group_mod_findings(report.findings),
                validation_issues: map_validation(report.validation),
                has_validation_errors,
                body_preview,
            });
        }

        for item in inventory.layouts {
            let provenance = match item.keeper {
                Keeper::Shipped => "Shipped by Herdr".to_string(),
                Keeper::Managed => item
                    .source
                    .clone()
                    .unwrap_or_else(|| "Managed by Patchbay".to_string()),
                Keeper::Unmanaged => match &item.symlink {
                    Some(target) => format!("Linked — {}", self.tilde_path(target)),
                    None => "Local — your own".to_string(),
                },
            };
            if !query.matches(&[&item.name, &provenance, "layout"]) {
                continue;
            }
            let label = format!("layouts/{}.json", item.name);
            let report = herdr::audit::audit_layout(&label, &item.path, Some(&available_mods))
                .unwrap_or_default();
            let key = herdr::approval_key(ArtifactKind::Layout, &item.name);
            let approved = approvals.is_approved(&key, item.hash.as_deref());
            let warning_count = warning_finding_count(&report);
            let unapproved_warning_count = if item.keeper == Keeper::Shipped || approved {
                0
            } else {
                warning_count
            };
            let has_validation_errors = report.has_errors();
            let reveal_path = item.path.display().to_string();
            let path = self.tilde_path(&item.path);
            let body_preview = std::fs::read_to_string(&item.path)
                .map(|t| t.trim().chars().take(800).collect())
                .unwrap_or_default();

            out.push(HerdrItemView {
                id: format!("layout:{}", item.name),
                kind: HerdrKind::Layout,
                name: item.name,
                keeper: item.keeper.into(),
                provenance,
                commit: item.commit.as_deref().map(short_commit),
                edited: item.edited,
                path,
                reveal_path,
                place: None,
                size: None,
                focusable: false,
                has_link_handler: false,
                referenced_mods: item.referenced_mods,
                capabilities: Vec::new(),
                approval_key: key,
                content_hash: item.hash,
                approved,
                warning_count,
                unapproved_warning_count,
                finding_groups: group_mod_findings(report.findings),
                validation_issues: map_validation(report.validation),
                has_validation_errors,
                body_preview,
            });
        }

        out
    }

    /// Returns the resolved `herdr-app` binary path, if installed on this Mac.
    pub fn herdr_binary_path(&self) -> Option<String> {
        let settings = Settings::load(&self.home.settings());
        let folders = self.herdr_folders(&settings);
        folders.binary().map(|p| self.tilde_path(&p))
    }

    /// Fetches `source_input` (`owner/repo`, `herdr.dev/mods/owner/repo`, git URL, or local path) and discovers mods
    /// and layouts with static audit reports without installing or running any JavaScript.
    pub fn preview_herdr_source(
        &self,
        source_input: String,
    ) -> Result<Vec<HerdrDiscoveredItemView>, FfiError> {
        let source = Source::parse(&source_input, Path::new("."))
            .map_err(|e| FfiError::Skills(SkillsError::Source(e)))?;
        let settings = Settings::load(&self.home.settings());
        let folders = self.herdr_folders(&settings);
        let inventory = herdr::list(&folders);
        let installed_mods: BTreeSet<String> = inventory.mods.into_iter().map(|m| m.name).collect();
        let installed_layouts: BTreeSet<String> =
            inventory.layouts.into_iter().map(|l| l.name).collect();

        let prev = herdr::preview(&source, &folders)?;
        let mut out = Vec::new();

        for item in prev.mods {
            let warning_count = warning_finding_count(&item.audit);
            let validation_error_count = item
                .audit
                .validation
                .iter()
                .filter(|v| v.level == ValidationLevel::Error)
                .count() as u32;
            let (keys_to_add, keys_conflicts) = item
                .keys_diff
                .as_ref()
                .map(|d| (d.added.len() as u32, d.conflicts.len() as u32))
                .unwrap_or((0, 0));
            out.push(HerdrDiscoveredItemView {
                id: format!("mod:{}", item.found.name),
                kind: HerdrKind::Mod,
                already_installed: installed_mods.contains(&item.found.name),
                name: item.found.name,
                capabilities: item
                    .audit
                    .capabilities
                    .labels()
                    .into_iter()
                    .map(String::from)
                    .collect(),
                warning_count,
                validation_error_count,
                referenced_mods: Vec::new(),
                keys_to_add,
                keys_conflicts,
                finding_groups: group_mod_findings(item.audit.findings),
            });
        }

        for item in prev.layouts {
            let warning_count = warning_finding_count(&item.audit);
            let validation_error_count = item
                .audit
                .validation
                .iter()
                .filter(|v| v.level == ValidationLevel::Error)
                .count() as u32;
            let (keys_to_add, keys_conflicts) = item
                .keys_diff
                .as_ref()
                .map(|d| (d.added.len() as u32, d.conflicts.len() as u32))
                .unwrap_or((0, 0));
            out.push(HerdrDiscoveredItemView {
                id: format!("layout:{}", item.found.name),
                kind: HerdrKind::Layout,
                already_installed: installed_layouts.contains(&item.found.name),
                name: item.found.name,
                capabilities: Vec::new(),
                warning_count,
                validation_error_count,
                referenced_mods: item.found.referenced_mods,
                keys_to_add,
                keys_conflicts,
                finding_groups: group_mod_findings(item.audit.findings),
            });
        }

        Ok(out)
    }

    /// Installs selected mods and/or layouts from `source_input`, optionally merging non-conflicting `keys.json`
    /// bindings.
    pub fn install_herdr_from_source(
        &self,
        source_input: String,
        mod_names: Vec<String>,
        layout_names: Vec<String>,
        merge_keys: bool,
    ) -> Result<String, FfiError> {
        if mod_names.is_empty() && layout_names.is_empty() {
            return Err(FfiError::Other(
                "Select at least one mod or layout to install.".into(),
            ));
        }
        let source = Source::parse(&source_input, Path::new("."))
            .map_err(|e| FfiError::Skills(SkillsError::Source(e)))?;
        let settings = Settings::load(&self.home.settings());
        let folders = self.herdr_folders(&settings);
        let prev = herdr::preview(&source, &folders)?;
        let report = herdr::install(
            &prev,
            &mod_names,
            &layout_names,
            &folders,
            &InstallOptions { merge_keys },
            &Stamp::now(),
        )?;
        self.bump_tick();
        Ok(format_install_summary(
            report.mods.len(),
            report.layouts.len(),
        ))
    }

    /// Checks all managed Herdr mods and layouts for upstream updates.
    pub fn check_herdr_updates(&self) -> Result<Vec<HerdrUpdateView>, FfiError> {
        let settings = Settings::load(&self.home.settings());
        let folders = self.herdr_folders(&settings);
        let checked = herdr::check_updates(&folders)?;
        if checked.updates.is_empty()
            && let Some((source, err)) = checked.failed.first()
        {
            return Err(FfiError::Other(format!("{source}: {err}")));
        }
        Ok(checked
            .updates
            .into_iter()
            .map(|u| {
                let kind: HerdrKind = u.kind.into();
                let warning_count = warning_finding_count(&u.audit);
                HerdrUpdateView {
                    id: format!("{}:{}", u.kind.as_str(), u.name),
                    kind,
                    name: u.name,
                    source: u.source,
                    commit: u.commit.as_deref().map(short_commit),
                    warning_count,
                    finding_groups: group_mod_findings(u.audit.findings),
                }
            })
            .collect())
    }

    /// Applies upstream updates for the selected managed mods and/or layouts.
    pub fn apply_herdr_updates(
        &self,
        mod_names: Vec<String>,
        layout_names: Vec<String>,
    ) -> Result<String, FfiError> {
        if mod_names.is_empty() && layout_names.is_empty() {
            return Err(FfiError::Other(
                "Select at least one update to apply.".into(),
            ));
        }
        let settings = Settings::load(&self.home.settings());
        let folders = self.herdr_folders(&settings);
        let now = Stamp::now();
        let mut updated_mods = 0usize;
        let mut updated_layouts = 0usize;
        let mut first_failure: Option<String> = None;

        if !mod_names.is_empty() {
            let (applied, failed) =
                herdr::update(&folders, Some(ArtifactKind::Mod), &mod_names, &now)?;
            updated_mods = applied.len();
            if let Some((name, err)) = failed.first() {
                first_failure = Some(format!("{name}: {err}"));
            }
        }
        if !layout_names.is_empty() {
            let (applied, failed) =
                herdr::update(&folders, Some(ArtifactKind::Layout), &layout_names, &now)?;
            updated_layouts = applied.len();
            if first_failure.is_none()
                && let Some((name, err)) = failed.first()
            {
                first_failure = Some(format!("{name}: {err}"));
            }
        }
        self.bump_tick();
        if updated_mods == 0
            && updated_layouts == 0
            && let Some(err) = first_failure
        {
            return Err(FfiError::Other(err));
        }
        Ok(format_update_summary(updated_mods, updated_layouts))
    }

    /// Runs `herdr-app check` on demand against one installed mod.
    pub fn verify_herdr_mod(&self, name: String) -> Result<HerdrCheckOutcomeView, FfiError> {
        let settings = Settings::load(&self.home.settings());
        let folders = self.herdr_folders(&settings);
        let outcome = herdr::verify_mod(&folders, &name)?;
        Ok(outcome.into())
    }

    /// Runs `herdr-app check` on demand against every installed non-shipped mod (or all mods if none are non-shipped).
    pub fn verify_all_herdr_mods(&self) -> Result<Vec<HerdrCheckOutcomeView>, FfiError> {
        let settings = Settings::load(&self.home.settings());
        let folders = self.herdr_folders(&settings);
        let inventory = herdr::list(&folders);
        let mut targets: Vec<String> = inventory
            .mods
            .iter()
            .filter(|m| m.keeper != Keeper::Shipped)
            .map(|m| m.name.clone())
            .collect();
        if targets.is_empty() {
            targets = inventory.mods.into_iter().map(|m| m.name).collect();
        }
        if targets.is_empty() {
            return Err(FfiError::Herdr(HerdrError::NotInstalled {
                kind: ArtifactKind::Mod,
                name: "any".into(),
            }));
        }
        let mut outcomes = Vec::with_capacity(targets.len());
        for name in targets {
            outcomes.push(herdr::verify_mod(&folders, &name)?.into());
        }
        Ok(outcomes)
    }

    /// Removes a managed Herdr mod or layout, leaving shipped, unmanaged, and locally edited items untouched.
    pub fn remove_herdr_item(&self, kind: HerdrKind, name: String) -> Result<String, FfiError> {
        let settings = Settings::load(&self.home.settings());
        let folders = self.herdr_folders(&settings);
        herdr::remove(&folders, kind.into(), &name)?;
        self.bump_tick();
        Ok(format!("Removed {name}"))
    }

    /// Installs or updates Patchbay's own bundled Herdr mod into `~/.config/herdr-app/mods/patchbay/`.
    pub fn install_patchbay_herdr_mod(&self) -> Result<String, FfiError> {
        let settings = Settings::load(&self.home.settings());
        let folders = self.herdr_folders(&settings);
        let outcome = herdr::install_patchbay_mod(&folders, &Stamp::now())?;
        self.bump_tick();
        let message = match outcome.status {
            herdr::BundledInstallStatus::Installed => {
                format!("Installed Patchbay Herdr mod ({})", outcome.version)
            }
            herdr::BundledInstallStatus::Updated => {
                format!("Updated Patchbay Herdr mod to {}", outcome.version)
            }
            herdr::BundledInstallStatus::AlreadyUpToDate => {
                format!(
                    "Patchbay Herdr mod ({}) is already up to date",
                    outcome.version
                )
            }
        };
        Ok(message)
    }
}

impl Core {
    pub(crate) fn herdr_folders(&self, settings: &Settings) -> herdr::Folders {
        if self.real {
            herdr::Folders::from_env(&self.home, settings)
        } else {
            herdr::Folders::new(&self.client_home)
        }
    }

    /// Counts non-shipped Herdr mods and layouts that have unapproved High/Medium findings or validation errors.
    pub(crate) fn count_herdr_attention(&self, settings: &Settings, approvals: &Approvals) -> u32 {
        let folders = self.herdr_folders(settings);
        let Ok(audits) = herdr::audit_installed(&folders, None, &[], false) else {
            return 0;
        };
        audits
            .into_iter()
            .filter(|item| {
                let key = herdr::approval_key(item.kind, &item.name);
                let approved = approvals.is_approved(&key, item.hash.as_deref());
                (item.report.has_warnings() && !approved) || item.report.has_errors()
            })
            .count() as u32
    }
}

fn warning_finding_count(report: &AuditReport) -> u32 {
    report.findings.iter().filter(|f| f.is_warning()).count() as u32
}

fn map_validation(issues: Vec<herdr::ValidationIssue>) -> Vec<HerdrValidationIssueView> {
    issues
        .into_iter()
        .map(|issue| HerdrValidationIssueView {
            is_error: issue.level == ValidationLevel::Error,
            message: issue.message,
        })
        .collect()
}

type FindingLineBucket = (String, Vec<String>, bool);
type FindingsByFile = BTreeMap<String, BTreeMap<Option<usize>, FindingLineBucket>>;

/// Groups Herdr `ModFinding`s by file and line number so multi-rule matches on the same line render once.
pub fn group_mod_findings(findings: Vec<ModFinding>) -> Vec<FindingFileGroupView> {
    let mut by_file: FindingsByFile = BTreeMap::new();

    for finding in findings {
        if !finding.is_warning() {
            continue;
        }
        let file_map = by_file.entry(finding.file).or_default();
        let entry = file_map
            .entry(finding.line)
            .or_insert_with(|| (finding.excerpt.clone(), Vec::new(), false));
        let rule_text = finding.rule.says().to_string();
        if !entry.1.contains(&rule_text) {
            entry.1.push(rule_text);
        }
        if finding.severity == ModSeverity::High {
            entry.2 = true;
        }
    }

    by_file
        .into_iter()
        .map(|(file, lines_map)| {
            let line_nums: Vec<usize> = lines_map.keys().flatten().copied().collect();
            let span_label = match (line_nums.first(), line_nums.last()) {
                (Some(first), Some(last)) if first == last => format!("line {first}"),
                (Some(first), Some(last)) => format!("lines {first}–{last}"),
                _ => "whole file".to_string(),
            };
            let lines = lines_map
                .into_iter()
                .map(
                    |(line_num, (excerpt, rules, high_severity))| FindingLineView {
                        line_number: line_num.map(|n| n as u32),
                        excerpt,
                        rules,
                        high_severity,
                    },
                )
                .collect();
            FindingFileGroupView {
                file,
                span_label,
                lines,
            }
        })
        .collect()
}

fn mod_body_preview(dir: &Path) -> String {
    for file in ["main.js", "link.js", "mod.json"] {
        let candidate = dir.join(file);
        if let Ok(text) = std::fs::read_to_string(&candidate) {
            return text.trim().chars().take(800).collect();
        }
    }
    String::new()
}

fn short_commit(commit: &str) -> String {
    commit.get(..7).unwrap_or(commit).to_string()
}

fn format_install_summary(mods: usize, layouts: usize) -> String {
    match (mods, layouts) {
        (m, 0) => format!("Installed {m} {}", if m == 1 { "mod" } else { "mods" }),
        (0, l) => format!(
            "Installed {l} {}",
            if l == 1 { "layout" } else { "layouts" }
        ),
        (m, l) => format!(
            "Installed {m} {} and {l} {}",
            if m == 1 { "mod" } else { "mods" },
            if l == 1 { "layout" } else { "layouts" }
        ),
    }
}

fn format_update_summary(mods: usize, layouts: usize) -> String {
    match (mods, layouts) {
        (m, 0) => format!("Updated {m} {}", if m == 1 { "mod" } else { "mods" }),
        (0, l) => format!("Updated {l} {}", if l == 1 { "layout" } else { "layouts" }),
        (m, l) => format!(
            "Updated {m} {} and {l} {}",
            if m == 1 { "mod" } else { "mods" },
            if l == 1 { "layout" } else { "layouts" }
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driven_herdr_lists_shipped_managed_and_layout_items_and_approves_findings() {
        let folder =
            std::env::temp_dir().join(format!("patchbay-ffi-herdr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let core = Core::open_driven(folder.display().to_string(), false).unwrap();

        let items = core.list_herdr(String::new());
        assert!(items.iter().any(|i| i.kind == HerdrKind::Mod
            && i.name == "files"
            && i.keeper == HerdrKeeper::Shipped));
        let pr = items
            .iter()
            .find(|i| i.kind == HerdrKind::Mod && i.name == "pr-sidebar")
            .unwrap();
        assert_eq!(pr.keeper, HerdrKeeper::Managed);
        assert_eq!(pr.place.as_deref(), Some("right"));
        assert_eq!(pr.size, Some(320));
        assert!(pr.capabilities.contains(&"Network".to_string()));
        assert!(pr.capabilities.contains(&"Runs programs".to_string()));
        assert!(pr.unapproved_warning_count > 0);
        assert_eq!(core.overview().herdr_attention, 1);

        let layout = items
            .iter()
            .find(|i| i.kind == HerdrKind::Layout && i.name == "desk")
            .unwrap();
        assert_eq!(layout.keeper, HerdrKeeper::Unmanaged);
        assert_eq!(layout.referenced_mods, vec!["pr-sidebar"]);

        let hash = pr.content_hash.clone().unwrap();
        core.approve_library_audit(pr.approval_key.clone(), hash)
            .unwrap();
        let after = core.list_herdr(String::new());
        let pr_after = after
            .iter()
            .find(|i| i.kind == HerdrKind::Mod && i.name == "pr-sidebar")
            .unwrap();
        assert!(pr_after.approved);
        assert_eq!(pr_after.unapproved_warning_count, 0);
        assert_eq!(core.overview().herdr_attention, 0);

        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn preview_install_and_remove_herdr_from_local_folder_round_trips() {
        let folder =
            std::env::temp_dir().join(format!("patchbay-ffi-herdr-local-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let core = Core::open_driven(folder.display().to_string(), false).unwrap();

        let src = folder.join("sample-repo");
        std::fs::create_dir_all(src.join("mods/hello")).unwrap();
        std::fs::write(
            src.join("mods/hello/main.js"),
            "export default class Hello {}\n",
        )
        .unwrap();
        std::fs::write(
            src.join("mods/hello/mod.json"),
            r#"{"place":"left","size":240}"#,
        )
        .unwrap();

        let discovered = core
            .preview_herdr_source(src.display().to_string())
            .unwrap();
        assert_eq!(discovered.len(), 1);
        assert_eq!(discovered[0].name, "hello");
        assert!(!discovered[0].already_installed);

        let msg = core
            .install_herdr_from_source(
                src.display().to_string(),
                vec!["hello".into()],
                Vec::new(),
                false,
            )
            .unwrap();
        assert_eq!(msg, "Installed 1 mod");

        let items = core.list_herdr(String::new());
        assert!(items.iter().any(|i| i.kind == HerdrKind::Mod
            && i.name == "hello"
            && i.keeper == HerdrKeeper::Managed));

        let removed = core
            .remove_herdr_item(HerdrKind::Mod, "hello".into())
            .unwrap();
        assert_eq!(removed, "Removed hello");
        assert!(
            core.list_herdr(String::new())
                .iter()
                .all(|i| i.name != "hello")
        );

        let _ = std::fs::remove_dir_all(&folder);
    }
}
