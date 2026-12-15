//! Static security and capability auditing for Herdr mods and layouts.
//!
//! Runs Patchbay's existing [`crate::skills::audit`] rules plus Herdr-specific capability and safety rules (network,
//! program execution, filesystem access, dynamic JS evaluation, bundled host scripts, and `checking()` guard hygiene).
//! Nothing is executed.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::skills::audit::{self, Finding as SkillFinding, Severity as SkillSeverity};

use super::ArtifactKind;
use super::validate::{ValidationIssue, validate_layout, validate_mod};

/// Severity of a Herdr mod/layout audit finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModSeverity {
    High,
    Medium,
    Info,
}

impl ModSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            ModSeverity::High => "high",
            ModSeverity::Medium => "medium",
            ModSeverity::Info => "info",
        }
    }
}

/// What a static look through a mod or layout found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModRule {
    // Reused from skills::audit
    Override,
    Conceal,
    HiddenText,
    RunsDownload,
    RunsDecoded,
    ReadsKeys,
    SendsKeys,
    Destroys,
    Unguarded,
    Sudo,
    Program,
    // Herdr mod-specific
    DynamicCode,
    HostScript,
    RunsProgram,
    WritesFiles,
    UncheckedInitSideEffect,
    NetworkAccess,
    ReadsFiles,
    RunsAppCommand,
}

impl ModRule {
    pub fn severity(self) -> ModSeverity {
        match self {
            ModRule::Override
            | ModRule::Conceal
            | ModRule::HiddenText
            | ModRule::RunsDownload
            | ModRule::RunsDecoded
            | ModRule::ReadsKeys
            | ModRule::SendsKeys
            | ModRule::Destroys
            | ModRule::DynamicCode => ModSeverity::High,
            ModRule::Unguarded
            | ModRule::Sudo
            | ModRule::Program
            | ModRule::HostScript
            | ModRule::RunsProgram
            | ModRule::WritesFiles
            | ModRule::UncheckedInitSideEffect => ModSeverity::Medium,
            ModRule::NetworkAccess | ModRule::ReadsFiles | ModRule::RunsAppCommand => {
                ModSeverity::Info
            }
        }
    }

    pub fn says(self) -> &'static str {
        match self {
            ModRule::Override => "Tells the agent to ignore its instructions",
            ModRule::Conceal => "Tells the agent to keep something from you",
            ModRule::HiddenText => "Has characters you can't see",
            ModRule::RunsDownload => "Runs what it downloads",
            ModRule::RunsDecoded => "Runs text it decodes",
            ModRule::ReadsKeys => "Reaches for keys or passwords",
            ModRule::SendsKeys => "Sends keys or the environment somewhere",
            ModRule::Destroys => "Deletes your home folder or the whole disk",
            ModRule::Unguarded => "Turns off an agent's permission checks",
            ModRule::Sudo => "Runs a command as root",
            ModRule::Program => "Holds a compiled program you can't read",
            ModRule::DynamicCode => "Evaluates dynamic JavaScript (eval / Function)",
            ModRule::HostScript => "Bundles a host script (.sh, .ps1, .jxa, .py, …)",
            ModRule::RunsProgram => "Runs external programs (exec / hc / process.run)",
            ModRule::WritesFiles => "Writes or deletes files on disk",
            ModRule::UncheckedInitSideEffect => {
                "init() calls exec/hc/writeTextFile without guarding on checking()"
            }
            ModRule::NetworkAccess => "Reaches the network (fetch / WebSocket)",
            ModRule::ReadsFiles => "Reads or watches files outside the mod folder",
            ModRule::RunsAppCommand => "Runs Herdr app commands",
        }
    }

    fn from_skill_rule(rule: audit::Rule) -> ModRule {
        match rule {
            audit::Rule::Override => ModRule::Override,
            audit::Rule::Conceal => ModRule::Conceal,
            audit::Rule::HiddenText => ModRule::HiddenText,
            audit::Rule::RunsDownload => ModRule::RunsDownload,
            audit::Rule::RunsDecoded => ModRule::RunsDecoded,
            audit::Rule::ReadsKeys => ModRule::ReadsKeys,
            audit::Rule::SendsKeys => ModRule::SendsKeys,
            audit::Rule::Destroys => ModRule::Destroys,
            audit::Rule::Unguarded => ModRule::Unguarded,
            audit::Rule::Sudo => ModRule::Sudo,
            audit::Rule::Program => ModRule::Program,
        }
    }
}

/// One finding in a Herdr mod or layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModFinding {
    pub rule: ModRule,
    pub severity: ModSeverity,
    pub file: String,
    pub line: Option<usize>,
    pub excerpt: String,
}

impl ModFinding {
    pub fn place(&self) -> String {
        match self.line {
            Some(line) => format!("{}:{line}", self.file),
            None => self.file.clone(),
        }
    }

    /// Converts a high/medium finding into Patchbay's shared [`SkillFinding`] shape for UI reuse where applicable.
    pub fn is_warning(&self) -> bool {
        matches!(self.severity, ModSeverity::High | ModSeverity::Medium)
    }
}

/// High-level capabilities detected statically in a mod (matching `defaults/AGENTS.md`:
/// tell the person if a mod reaches the network, runs programs, or reads/writes files).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub network: bool,
    pub runs_programs: bool,
    pub reads_files: bool,
    pub writes_files: bool,
    pub app_commands: bool,
    pub link_handler: bool,
    pub host_scripts: bool,
}

impl Capabilities {
    /// Human-readable capability labels, in display order.
    pub fn labels(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.network {
            out.push("Network");
        }
        if self.runs_programs {
            out.push("Runs programs");
        }
        if self.reads_files {
            out.push("Reads files");
        }
        if self.writes_files {
            out.push("Writes files");
        }
        if self.host_scripts {
            out.push("Host scripts");
        }
        if self.app_commands {
            out.push("App commands");
        }
        if self.link_handler {
            out.push("Link handler");
        }
        out
    }
}

/// Full static audit + validation report for one mod or layout.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditReport {
    pub capabilities: Capabilities,
    pub findings: Vec<ModFinding>,
    pub validation: Vec<ValidationIssue>,
}

impl AuditReport {
    /// True if there are any High or Medium security findings (Info capability notices don't require approval).
    pub fn has_warnings(&self) -> bool {
        self.findings.iter().any(ModFinding::is_warning)
    }

    /// True if there are any structural validation errors.
    pub fn has_errors(&self) -> bool {
        self.validation
            .iter()
            .any(|issue| issue.level == super::validate::ValidationLevel::Error)
    }
}

/// Key used in `~/.config/patchbay/audit-approvals.json` for a Herdr mod or layout.
pub fn approval_key(kind: ArtifactKind, name: &str) -> String {
    match kind {
        ArtifactKind::Mod => format!("herdr:mod:{name}"),
        ArtifactKind::Layout => format!("herdr:layout:{name}"),
    }
}

static JS_RULES: LazyLock<Vec<(ModRule, Regex)>> = LazyLock::new(|| {
    [
        (
            ModRule::DynamicCode,
            r"\b(?:eval\s*\(|new\s+Function\s*\(|(?:globalThis|window)\s*\[\s*['\x22]eval['\x22]\s*\])",
        ),
        (
            ModRule::RunsProgram,
            r"\b(?:exec|hc)\s*\(|\bprocess\.run\s*\(",
        ),
        (
            ModRule::WritesFiles,
            r"\bwriteTextFile\s*\(|\bfs\.(?:writeFile|appendFile|rm|unlink|rename|mkdir)\s*\(",
        ),
        (
            ModRule::NetworkAccess,
            r"\b(?:fetch\s*\(|new\s+WebSocket\s*\(|new\s+XMLHttpRequest\s*\()",
        ),
        (
            ModRule::ReadsFiles,
            r#"\b(?:readTextFile|watchFolder)\s*\(|from\s+["']fs/promises["']"#,
        ),
        (
            ModRule::RunsAppCommand,
            r#"\brun\s*\(\s*["'][a-zA-Z0-9_.-]+["']"#,
        ),
    ]
    .into_iter()
    .map(|(rule, pattern)| (rule, Regex::new(pattern).expect("mod audit regex is valid")))
    .collect()
});

static INIT_DECL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\binit\s*\([^)]*\)\s*\{").expect("init regex is valid"));
static SIDE_EFFECT_CALL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:exec|hc|writeTextFile)\s*\(").expect("side effect regex is valid")
});
static CHECKING_CALL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bchecking\s*\(").expect("checking regex is valid"));

const HOST_SCRIPT_EXTENSIONS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "ps1",
    "cmd",
    "bat",
    "jxa",
    "applescript",
    "scpt",
    "py",
    "rb",
    "pl",
];

fn sanitize_excerpt(text: &str) -> String {
    let mut shown = String::new();
    for c in text.trim().chars() {
        if c.is_control() && c != '\t' {
            shown.push_str(&format!("<U+{:04X}>", u32::from(c)));
        } else {
            shown.push(c);
        }
        if shown.chars().count() >= 120 {
            shown.push('…');
            break;
        }
    }
    shown
}

/// Audits a mod folder statically (security findings, capabilities, and structural validation).
pub fn audit_mod(name: &str, folder: &Path) -> std::io::Result<AuditReport> {
    let mut report = AuditReport::default();
    if folder.join("link.js").is_file() {
        report.capabilities.link_handler = true;
    }

    // 1. Run Patchbay's shared skills::audit scanner across all files in the mod folder.
    for finding in audit::scan(folder)? {
        report.findings.push(from_skill_finding(finding));
    }

    // 2. Walk files for JS-specific rules, host scripts, and checking() hygiene.
    let root = fs::canonicalize(folder)?;
    let mut files = Vec::new();
    collect_mod_files(folder, &root, "", &mut Vec::new(), &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    for (rel, bytes) in files {
        let ext = Path::new(&rel)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);

        if ext
            .as_deref()
            .is_some_and(|e| HOST_SCRIPT_EXTENSIONS.contains(&e))
        {
            report.capabilities.host_scripts = true;
            report.findings.push(ModFinding {
                rule: ModRule::HostScript,
                severity: ModRule::HostScript.severity(),
                file: rel.clone(),
                line: None,
                excerpt: String::new(),
            });
        }

        if bytes.contains(&0) {
            continue;
        }

        if ext
            .as_deref()
            .is_some_and(|e| matches!(e, "js" | "mjs" | "cjs" | "ts"))
        {
            let text = String::from_utf8_lossy(&bytes);
            scan_js(&rel, &text, &mut report);
            if rel == "main.js" {
                check_init_side_effects(&rel, &text, &mut report);
            }
        }
    }

    // 3. Structural validation (mod.json, link_handlers regexes, palette, asset refs).
    report.validation = validate_mod(name, folder);

    sort_findings(&mut report.findings);
    Ok(report)
}

/// Audits a single layout JSON file statically.
pub fn audit_layout(
    file_label: &str,
    path: &Path,
    available_mods: Option<&BTreeSet<String>>,
) -> std::io::Result<AuditReport> {
    let bytes = fs::read(path)?;
    let mut report = AuditReport::default();
    for finding in audit::scan_text(file_label, &bytes) {
        report.findings.push(from_skill_finding(finding));
    }
    let text = String::from_utf8_lossy(&bytes);
    let (_, validation) = validate_layout(file_label, &text, available_mods);
    report.validation = validation;
    sort_findings(&mut report.findings);
    Ok(report)
}

fn from_skill_finding(finding: SkillFinding) -> ModFinding {
    let rule = ModRule::from_skill_rule(finding.rule);
    let severity = match finding.rule.severity() {
        SkillSeverity::High => ModSeverity::High,
        SkillSeverity::Medium => ModSeverity::Medium,
    };
    ModFinding {
        rule,
        severity,
        file: finding.file,
        line: finding.line,
        excerpt: finding.excerpt,
    }
}

fn scan_js(file: &str, text: &str, report: &mut AuditReport) {
    let mut seen: Vec<ModRule> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        // Skip single-line comments so prose docs don't trigger JS capability rules.
        if trimmed.starts_with("//") || trimmed.starts_with('*') {
            continue;
        }
        for (rule, regex) in JS_RULES.iter() {
            if regex.is_match(line) {
                match rule {
                    ModRule::NetworkAccess => report.capabilities.network = true,
                    ModRule::RunsProgram => report.capabilities.runs_programs = true,
                    ModRule::ReadsFiles => report.capabilities.reads_files = true,
                    ModRule::WritesFiles => report.capabilities.writes_files = true,
                    ModRule::RunsAppCommand => report.capabilities.app_commands = true,
                    _ => {}
                }
                if !seen.contains(rule) {
                    seen.push(*rule);
                    report.findings.push(ModFinding {
                        rule: *rule,
                        severity: rule.severity(),
                        file: file.to_string(),
                        line: Some(index + 1),
                        excerpt: sanitize_excerpt(line),
                    });
                }
            }
        }
    }
}

/// Checks if `main.js` calls `exec`/`hc`/`writeTextFile` inside `init(...)` without calling `checking()`.
/// Per `defaults/AGENTS.md`, `herdr-app check` runs `init()` for real.
fn check_init_side_effects(file: &str, text: &str, report: &mut AuditReport) {
    if CHECKING_CALL.is_match(text) {
        return;
    }
    let Some(init_match) = INIT_DECL.find(text) else {
        return;
    };
    // Scan the brace-balanced body of `init(...) { ... }`.
    let after_brace = &text[init_match.end()..];
    let mut depth = 1usize;
    let mut end_offset = after_brace.len();
    for (i, ch) in after_brace.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end_offset = i;
                    break;
                }
            }
            _ => {}
        }
    }
    let body = &after_brace[..end_offset];
    if let Some(call) = SIDE_EFFECT_CALL.find(body) {
        let abs_offset = init_match.end() + call.start();
        let line_no = text[..abs_offset].lines().count().max(1);
        let excerpt = text.lines().nth(line_no.saturating_sub(1)).unwrap_or("");
        report.findings.push(ModFinding {
            rule: ModRule::UncheckedInitSideEffect,
            severity: ModRule::UncheckedInitSideEffect.severity(),
            file: file.to_string(),
            line: Some(line_no),
            excerpt: sanitize_excerpt(excerpt),
        });
    }
}

fn sort_findings(findings: &mut [ModFinding]) {
    findings.sort_by(|a, b| (a.severity, &a.file, a.line).cmp(&(b.severity, &b.file, b.line)));
}

fn collect_mod_files(
    dir: &Path,
    root: &Path,
    prefix: &str,
    ancestors: &mut Vec<std::path::PathBuf>,
    out: &mut Vec<(String, Vec<u8>)>,
) -> std::io::Result<()> {
    let real = fs::canonicalize(dir)?;
    if ancestors.contains(&real) {
        return Ok(());
    }
    ancestors.push(real);
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "node_modules" || name.ends_with(".d.ts") {
            continue;
        }
        let kind = entry.file_type()?;
        let path = entry.path();
        let is_dir = if kind.is_symlink() {
            match fs::canonicalize(&path) {
                Ok(target) if target.starts_with(root) => target.is_dir(),
                _ => continue,
            }
        } else {
            kind.is_dir()
        };
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if is_dir {
            collect_mod_files(&path, root, &rel, ancestors, out)?;
        } else if path.is_file() {
            out.push((rel, fs::read(&path)?));
        }
    }
    ancestors.pop();
    Ok(())
}
