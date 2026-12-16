//! `patchbay mods` and `patchbay layouts`: managing Herdr mods (`~/.config/herdr-app/mods/`) and layouts
//! (`~/.config/herdr-app/layouts/`), with static security/capability auditing, structural validation, `keys.json`
//! conflict checking, and on-demand `herdr-app check` verification.

use std::io::Write;
use std::path::Path;

use patchbay_core::herdr::{
    self, ArtifactKind, AuditReport, Folders, InstallOptions, Keeper, KeysDiff, ModSeverity,
    ValidationLevel, approval_key,
};
use patchbay_core::skills::{Approvals, Source, Stamp};

/// What `patchbay mods` or `patchbay layouts` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Herdr {
    pub kind: ArtifactKind,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Add {
        source: String,
        names: Vec<String>,
        list: bool,
        merge_keys: bool,
    },
    List {
        all: bool,
    },
    Remove(Vec<String>),
    Check,
    Update(Vec<String>),
    Audit {
        names: Vec<String>,
        all: bool,
    },
    Verify(Vec<String>),
    InstallSelf,
}

pub const USAGE: &str = "  mods add <source> [--name <name>…|'*'] [--list] [--merge-keys]
                            install Herdr mods from owner/repo, herdr.dev/mods/…, a git URL or a folder
  mods install-self         install or update Patchbay's own bundled Herdr mod
  mods list [--all]|remove <name>…|check|update [name…]|audit [name…] [--all]|verify [name…]
  layouts …                 the same for Herdr layouts (~/.config/herdr-app/layouts/*.json)";

/// Parses what follows `mods` or `layouts`.
pub fn parse(kind: ArtifactKind, args: &[&str]) -> Result<Herdr, String> {
    let word = kind.as_str();
    let rest = |start: usize| -> Vec<String> {
        args[start..]
            .iter()
            .map(|value| (*value).to_string())
            .collect()
    };

    let action = match args.first().copied() {
        Some("add" | "a" | "install" | "i") => {
            let mut source = None;
            let mut names = Vec::new();
            let mut list = false;
            let mut merge_keys = false;
            let mut iter = args[1..].iter();
            while let Some(arg) = iter.next() {
                match *arg {
                    "--list" | "-l" => list = true,
                    "--merge-keys" => merge_keys = true,
                    "--name" | "-n" => {
                        let name = iter.next().ok_or("name it after --name")?;
                        names.push((*name).to_string());
                    }
                    flag if flag.starts_with('-') && flag != "-" => {
                        return Err(format!("{word}s add doesn't take {flag}"));
                    }
                    value if source.is_none() => source = Some(value.to_string()),
                    _ => return Err("give one source to add from".to_string()),
                }
            }
            Action::Add {
                source: source.ok_or_else(|| format!("say where to add {word}s from"))?,
                names,
                list,
                merge_keys,
            }
        }
        Some("list" | "ls") => {
            let mut all = false;
            for arg in &args[1..] {
                match *arg {
                    "--all" | "-a" => all = true,
                    other => return Err(format!("{word}s list doesn't take {other}")),
                }
            }
            Action::List { all }
        }
        Some("remove" | "rm" | "r") if args.len() > 1 => Action::Remove(rest(1)),
        Some("remove" | "rm" | "r") => return Err(format!("name the {word}s to remove")),
        Some("check") => Action::Check,
        Some("update" | "upgrade") => Action::Update(rest(1)),
        Some("audit") => {
            let mut all = false;
            let mut names = Vec::new();
            for arg in &args[1..] {
                match *arg {
                    "--all" | "-a" => all = true,
                    flag if flag.starts_with('-') => {
                        return Err(format!("{word}s audit doesn't take {flag}"));
                    }
                    name => names.push((*name).to_string()),
                }
            }
            Action::Audit { names, all }
        }
        Some("verify") => {
            if kind == ArtifactKind::Layout {
                return Err(
                    "layouts don't run herdr-app check; use `patchbay layouts audit`".into(),
                );
            }
            Action::Verify(rest(1))
        }
        Some("install-self") => {
            if kind == ArtifactKind::Layout {
                return Err(
                    "use `patchbay mods install-self` to install Patchbay's Herdr mod".into(),
                );
            }
            if args.len() > 1 {
                return Err(format!("mods install-self doesn't take {}", args[1]));
            }
            Action::InstallSelf
        }
        Some(other) => return Err(format!("{word}s doesn't do {other}")),
        None => {
            return Err(format!(
                "say what to do with {word}s: add, list, remove, check, update, audit{}",
                if kind == ArtifactKind::Mod {
                    " or verify"
                } else {
                    ""
                }
            ));
        }
    };

    Ok(Herdr { kind, action })
}

impl Herdr {
    /// Runs the command against `folders`, returning the process exit code (0 on success, 1 on verify failure).
    pub fn run_formatted(
        self,
        folders: &Folders,
        approvals_path: &Path,
        cwd: &Path,
        json: bool,
        out: &mut impl Write,
    ) -> anyhow::Result<i32> {
        let kind = self.kind;
        match self.action {
            Action::InstallSelf => {
                let outcome = herdr::install_patchbay_mod(folders, &Stamp::now())?;
                if json {
                    writeln!(out, "{}", serde_json::to_string_pretty(&outcome)?)?;
                } else {
                    let verb = match outcome.status {
                        herdr::BundledInstallStatus::Installed => "Installed",
                        herdr::BundledInstallStatus::Updated => "Updated",
                        herdr::BundledInstallStatus::AlreadyUpToDate => "Already up to date:",
                    };
                    writeln!(
                        out,
                        "{verb} Patchbay Herdr mod ({}) at {}",
                        outcome.version,
                        outcome.path.display()
                    )?;
                }
                Ok(0)
            }
            Action::Add {
                source,
                names,
                list,
                merge_keys,
            } => {
                let parsed = Source::parse(&source, cwd)?;
                let preview = herdr::preview(&parsed, folders)?;

                if list || names.is_empty() {
                    if json {
                        let summary = serde_json::json!({
                            "source": preview.source.lock_source(),
                            "commit": preview.commit,
                            "mods": preview.mods.iter().map(|m| serde_json::json!({
                                "name": m.found.name,
                                "meta": m.found.meta,
                                "audit": m.audit,
                                "keysDiff": m.keys_diff,
                            })).collect::<Vec<_>>(),
                            "layouts": preview.layouts.iter().map(|l| serde_json::json!({
                                "name": l.found.name,
                                "referencedMods": l.found.referenced_mods,
                                "audit": l.audit,
                                "keysDiff": l.keys_diff,
                            })).collect::<Vec<_>>(),
                        });
                        writeln!(out, "{}", serde_json::to_string_pretty(&summary)?)?;
                        return Ok(0);
                    }
                    writeln!(out, "In {}:", preview.source.lock_source())?;
                    for item in &preview.mods {
                        write_preview_item(
                            out,
                            "mod",
                            &item.found.name,
                            &item.audit,
                            item.keys_diff.as_ref(),
                        )?;
                    }
                    for item in &preview.layouts {
                        write_preview_item(
                            out,
                            "layout",
                            &item.found.name,
                            &item.audit,
                            item.keys_diff.as_ref(),
                        )?;
                    }
                    if !list {
                        writeln!(
                            out,
                            "\nInstall with --name <name> (or --name '*'), and --merge-keys to add non-conflicting keys."
                        )?;
                    }
                    return Ok(0);
                }

                let all_selected = names.iter().any(|n| n == "*");
                let (mod_names, layout_names) = match kind {
                    ArtifactKind::Mod => {
                        let selected = if all_selected {
                            preview.mods.iter().map(|m| m.found.name.clone()).collect()
                        } else {
                            names
                        };
                        (selected, Vec::new())
                    }
                    ArtifactKind::Layout => {
                        let selected = if all_selected {
                            preview
                                .layouts
                                .iter()
                                .map(|l| l.found.name.clone())
                                .collect()
                        } else {
                            names
                        };
                        (Vec::new(), selected)
                    }
                };

                let report = herdr::install(
                    &preview,
                    &mod_names,
                    &layout_names,
                    folders,
                    &InstallOptions { merge_keys },
                    &Stamp::now(),
                )?;

                for name in &report.mods {
                    writeln!(out, "Installed Herdr mod {name}.")?;
                    if let Some(item) = preview.mods.iter().find(|m| m.found.name == *name) {
                        write_audit_details(out, &item.audit)?;
                    }
                }
                for name in &report.layouts {
                    writeln!(out, "Installed Herdr layout {name}.")?;
                    if let Some(item) = preview.layouts.iter().find(|l| l.found.name == *name) {
                        write_audit_details(out, &item.audit)?;
                    }
                }
                for diff in &report.keys_merged {
                    if !diff.added.is_empty() {
                        writeln!(
                            out,
                            "Added {} key binding(s) to keys.json.",
                            diff.added.len()
                        )?;
                    }
                    for conflict in &diff.conflicts {
                        writeln!(
                            out,
                            "Kept your {} {} ({}); incoming wanted {}.",
                            conflict.section, conflict.key, conflict.existing, conflict.incoming
                        )?;
                    }
                }
                Ok(0)
            }
            Action::List { all } => {
                let inv = herdr::list(folders);
                if json {
                    match kind {
                        ArtifactKind::Mod => {
                            let items: Vec<_> = inv
                                .mods
                                .into_iter()
                                .filter(|m| all || m.keeper != Keeper::Shipped)
                                .collect();
                            writeln!(out, "{}", serde_json::to_string_pretty(&items)?)?;
                        }
                        ArtifactKind::Layout => {
                            let items: Vec<_> = inv
                                .layouts
                                .into_iter()
                                .filter(|l| all || l.keeper != Keeper::Shipped)
                                .collect();
                            writeln!(out, "{}", serde_json::to_string_pretty(&items)?)?;
                        }
                    }
                    return Ok(0);
                }

                match kind {
                    ArtifactKind::Mod => {
                        let shown: Vec<_> = inv
                            .mods
                            .iter()
                            .filter(|m| all || m.keeper != Keeper::Shipped)
                            .collect();
                        if shown.is_empty() {
                            writeln!(
                                out,
                                "No Herdr mods found (pass --all to include shipped mods)."
                            )?;
                            return Ok(0);
                        }
                        for item in shown {
                            let tag =
                                keeper_label(item.keeper, item.symlink.is_some(), item.edited);
                            let from = item.source.as_deref().unwrap_or("");
                            writeln!(out, "  {:<24} {:<16} {from}", item.name, tag)?;
                        }
                    }
                    ArtifactKind::Layout => {
                        let shown: Vec<_> = inv
                            .layouts
                            .iter()
                            .filter(|l| all || l.keeper != Keeper::Shipped)
                            .collect();
                        if shown.is_empty() {
                            writeln!(
                                out,
                                "No Herdr layouts found (pass --all to include shipped layouts)."
                            )?;
                            return Ok(0);
                        }
                        for item in shown {
                            let tag =
                                keeper_label(item.keeper, item.symlink.is_some(), item.edited);
                            let from = item.source.as_deref().unwrap_or("");
                            writeln!(out, "  {:<24} {:<16} {from}", item.name, tag)?;
                        }
                    }
                }
                Ok(0)
            }
            Action::Remove(names) => {
                for name in names {
                    herdr::remove(folders, kind, &name)?;
                    writeln!(out, "Removed Herdr {} {name}.", kind.as_str())?;
                }
                Ok(0)
            }
            Action::Check => {
                let checked = herdr::check_updates(folders)?;
                let matching: Vec<_> = checked
                    .updates
                    .into_iter()
                    .filter(|u| u.kind == kind)
                    .collect();
                if json {
                    writeln!(out, "{}", serde_json::to_string_pretty(&matching)?)?;
                    return Ok(0);
                }
                if matching.is_empty() {
                    writeln!(out, "Every managed Herdr {} is up to date.", kind.as_str())?;
                } else {
                    for upd in matching {
                        writeln!(out, "  {} ({}) has an update", upd.name, upd.source)?;
                        write_audit_details(out, &upd.audit)?;
                    }
                }
                for (src, why) in checked.failed {
                    writeln!(out, "Couldn't check {src}: {why}")?;
                }
                Ok(0)
            }
            Action::Update(names) => {
                let (applied, failed) = herdr::update(folders, Some(kind), &names, &Stamp::now())?;
                if applied.is_empty() && failed.is_empty() {
                    writeln!(out, "Every managed Herdr {} is up to date.", kind.as_str())?;
                }
                for upd in applied {
                    writeln!(out, "Updated Herdr {} {}.", kind.as_str(), upd.name)?;
                    write_audit_details(out, &upd.audit)?;
                }
                for (name, why) in failed {
                    writeln!(out, "Couldn't update {name}: {why}")?;
                }
                Ok(0)
            }
            Action::Audit { names, all } => {
                let results = herdr::audit_installed(folders, Some(kind), &names, all)?;
                let approvals = Approvals::read(approvals_path);
                if json {
                    let payload: Vec<_> = results
                        .iter()
                        .map(|item| {
                            let key = approval_key(item.kind, &item.name);
                            let approved = approvals.is_approved(&key, item.hash.as_deref());
                            serde_json::json!({
                                "kind": item.kind,
                                "name": item.name,
                                "keeper": item.keeper,
                                "hash": item.hash,
                                "approvalKey": key,
                                "approved": approved,
                                "report": item.report,
                            })
                        })
                        .collect();
                    writeln!(out, "{}", serde_json::to_string_pretty(&payload)?)?;
                    return Ok(0);
                }
                if results.is_empty() {
                    writeln!(
                        out,
                        "No Herdr {}s to audit (pass --all to include shipped items).",
                        kind.as_str()
                    )?;
                    return Ok(0);
                }
                for item in results {
                    let key = approval_key(item.kind, &item.name);
                    let approved = approvals.is_approved(&key, item.hash.as_deref());
                    let caps = item.report.capabilities.labels().join(", ");
                    let status = if !item.report.has_warnings() && !item.report.has_errors() {
                        "clean"
                    } else if approved {
                        "approved"
                    } else {
                        "review"
                    };
                    if caps.is_empty() {
                        writeln!(out, "{} [{}]", item.name, status)?;
                    } else {
                        writeln!(out, "{} [{}] — {}", item.name, status, caps)?;
                    }
                    write_audit_details(out, &item.report)?;
                }
                Ok(0)
            }
            Action::Verify(names) => {
                let targets: Vec<String> = if names.is_empty() {
                    herdr::list(folders)
                        .mods
                        .into_iter()
                        .filter(|m| m.keeper != Keeper::Shipped)
                        .map(|m| m.name)
                        .collect()
                } else {
                    names
                };
                if targets.is_empty() {
                    writeln!(out, "No non-shipped Herdr mods installed to verify.")?;
                    return Ok(0);
                }
                let mut outcomes = Vec::new();
                let mut any_failed = false;
                for name in targets {
                    let outcome = herdr::verify_mod(folders, &name)?;
                    if !outcome.passed {
                        any_failed = true;
                    }
                    outcomes.push(outcome);
                }
                if json {
                    writeln!(out, "{}", serde_json::to_string_pretty(&outcomes)?)?;
                } else {
                    for outcome in &outcomes {
                        let mark = if outcome.passed { "ok" } else { "FAILED" };
                        writeln!(out, "  {:<24} {mark}", outcome.mod_name)?;
                        if !outcome.passed && !outcome.stderr.is_empty() {
                            for line in outcome.stderr.lines() {
                                writeln!(out, "    {line}")?;
                            }
                        }
                        for warn in &outcome.warnings {
                            writeln!(out, "    warning: {warn}")?;
                        }
                    }
                }
                Ok(if any_failed { 1 } else { 0 })
            }
        }
    }
}

fn keeper_label(keeper: Keeper, symlink: bool, edited: bool) -> &'static str {
    if symlink {
        "linked"
    } else if edited {
        "managed (edited)"
    } else {
        match keeper {
            Keeper::Shipped => "shipped",
            Keeper::Managed => "managed",
            Keeper::Unmanaged => "your own",
        }
    }
}

fn write_preview_item(
    out: &mut impl Write,
    kind: &str,
    name: &str,
    audit: &AuditReport,
    keys_diff: Option<&KeysDiff>,
) -> anyhow::Result<()> {
    let caps = audit.capabilities.labels().join(", ");
    if caps.is_empty() {
        writeln!(out, "  {kind} {name}")?;
    } else {
        writeln!(out, "  {kind} {name}  [{caps}]")?;
    }
    write_audit_details(out, audit)?;
    if let Some(diff) = keys_diff
        && !diff.is_empty()
    {
        writeln!(
            out,
            "    keys.json: +{} binding(s), {} conflict(s)",
            diff.added.len(),
            diff.conflicts.len()
        )?;
        for conflict in &diff.conflicts {
            writeln!(
                out,
                "      conflict: {} {} (yours: {}, incoming: {})",
                conflict.section, conflict.key, conflict.existing, conflict.incoming
            )?;
        }
    }
    Ok(())
}

fn write_audit_details(out: &mut impl Write, audit: &AuditReport) -> anyhow::Result<()> {
    for issue in &audit.validation {
        let lvl = match issue.level {
            ValidationLevel::Error => "error",
            ValidationLevel::Warning => "warn",
        };
        writeln!(out, "    [{lvl}] {}: {}", issue.file, issue.message)?;
    }
    for finding in &audit.findings {
        if finding.severity == ModSeverity::Info {
            continue;
        }
        writeln!(
            out,
            "    [{}] {} — {}",
            finding.severity.as_str(),
            finding.place(),
            finding.rule.says()
        )?;
        if !finding.excerpt.is_empty() {
            writeln!(out, "      {}", finding.excerpt)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_and_layouts_cli_arguments_parse_as_expected() {
        assert_eq!(
            parse(
                ArtifactKind::Mod,
                &["add", "acme/board", "--name", "board", "--merge-keys"]
            ),
            Ok(Herdr {
                kind: ArtifactKind::Mod,
                action: Action::Add {
                    source: "acme/board".to_string(),
                    names: vec!["board".to_string()],
                    list: false,
                    merge_keys: true,
                },
            })
        );
        assert_eq!(
            parse(ArtifactKind::Mod, &["list", "--all"]),
            Ok(Herdr {
                kind: ArtifactKind::Mod,
                action: Action::List { all: true },
            })
        );
        assert_eq!(
            parse(ArtifactKind::Mod, &["verify", "board"]),
            Ok(Herdr {
                kind: ArtifactKind::Mod,
                action: Action::Verify(vec!["board".to_string()]),
            })
        );
        assert!(parse(ArtifactKind::Layout, &["verify"]).is_err());
    }
}
