//! `patchbay agents` and `patchbay instructions`, which take what `patchbay skills` takes: `add`, `list`, `remove`,
//! `check`, `update` and `audit`, over agent definitions or instructions kept from git.

use std::io::{self, Write};
use std::path::Path;

use patchbay_core::definitions::{
    Checking, Definition, Folders, Kind, Preview, audit_installed, check, install, list, remove,
};
use patchbay_core::skills::{Source, Stamp};

/// What `patchbay agents` or `patchbay instructions` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definitions {
    pub kind: Kind,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Add {
        source: String,
        names: Vec<String>,
        list: bool,
    },
    List,
    Remove(Vec<String>),
    Check,
    Update(Vec<String>),
    Audit(Vec<String>),
}

pub const USAGE: &str = "  agents add <source> [--name <name>…|'*'] [--list]
                            keep agent definitions from owner/repo, a git URL or a folder, where each client
                            on this Mac reads them (~/.claude/agents, ~/.codex/agents …)
  agents list|remove <name>…|check|update [name…]|audit [name…]
  instructions …            the same for instructions (~/.claude/rules, a block in each client's AGENTS.md …)";

/// Reads what follows `agents` or `instructions`.
pub fn parse(kind: Kind, args: &[&str]) -> Result<Definitions, String> {
    let word = kind.as_str();
    let rest = || {
        args[1..]
            .iter()
            .map(|name| (*name).to_string())
            .collect::<Vec<_>>()
    };
    let action = match args.first().copied() {
        Some("add" | "a" | "install" | "i") => {
            let mut source = None;
            let mut names = Vec::new();
            let mut list = false;
            let mut args = args[1..].iter();
            while let Some(arg) = args.next() {
                match *arg {
                    "--list" | "-l" => list = true,
                    "--name" | "-n" => {
                        let name = args.next().ok_or("name it after --name")?;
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
            }
        }
        Some("list" | "ls") => Action::List,
        Some("remove" | "rm" | "r") if args.len() > 1 => Action::Remove(rest()),
        Some("remove" | "rm" | "r") => return Err(format!("name the {word}s to remove")),
        Some("check") => Action::Check,
        Some("update" | "upgrade") => Action::Update(rest()),
        Some("audit") => Action::Audit(rest()),
        Some(other) => return Err(format!("{word}s doesn't do {other}")),
        None => {
            return Err(format!(
                "say what to do with {word}s: add, list, remove, check, update or audit"
            ));
        }
    };
    Ok(Definitions { kind, action })
}

impl Definitions {
    /// Runs it over `folders`, reading a relative folder source from `cwd`.
    pub fn run(self, folders: &Folders, cwd: &Path, out: &mut impl Write) -> anyhow::Result<()> {
        self.run_formatted(folders, cwd, false, out)
    }

    /// Runs it over `folders`, writing JSON when `json` is set.
    pub fn run_formatted(
        self,
        folders: &Folders,
        cwd: &Path,
        json: bool,
        out: &mut impl Write,
    ) -> anyhow::Result<()> {
        let kind = self.kind;
        let word = kind.as_str();
        match self.action {
            Action::Add {
                source,
                names,
                list,
            } => add(
                AddArgs {
                    kind,
                    source: &source,
                    names: &names,
                    only_list: list,
                    json,
                },
                folders,
                cwd,
                out,
            )?,
            Action::List => show(&list(folders, kind), kind, json, out)?,
            Action::Remove(names) => {
                for name in names {
                    let done = remove(folders, kind, &name)?;
                    writeln!(out, "Removed {name} from {} places.", done.removed.len())?;
                    for path in done.kept {
                        writeln!(
                            out,
                            "  {} was edited since Patchbay wrote it, so it's left as it is.",
                            path.display()
                        )?;
                    }
                }
            }
            Action::Check => {
                let checked = check(folders, kind, &[], Checking::Report, &Stamp::now())?;
                if json {
                    let payload = serde_json::json!({
                        "updates": checked.updates.iter().map(|update| serde_json::json!({
                            "name": update.name,
                            "source": update.source,
                            "findings": crate::skills::findings_json(&update.findings),
                        })).collect::<Vec<_>>(),
                        "unchecked": checked.unchecked.iter().map(|(name, reason)| serde_json::json!({
                            "name": name,
                            "reason": reason,
                        })).collect::<Vec<_>>(),
                    });
                    writeln!(out, "{payload}")?;
                    return Ok(());
                }
                for update in &checked.updates {
                    writeln!(out, "{} ({}): changed", update.name, update.source)?;
                    crate::skills::report(&update.findings, out)?;
                }
                for (name, why) in &checked.unchecked {
                    writeln!(out, "{name}: not checked, {why}")?;
                }
                if checked.updates.is_empty() {
                    writeln!(out, "Every {word} is up to date.")?;
                } else {
                    writeln!(out, "`patchbay {word}s update` applies them.")?;
                }
            }
            Action::Update(names) => {
                // What changes is listed before it's put in place, and only what was listed is.
                let listed = check(folders, kind, &names, Checking::Report, &Stamp::now())?;
                for update in &listed.updates {
                    writeln!(out, "{} ({}): changed", update.name, update.source)?;
                    crate::skills::report(&update.findings, out)?;
                }
                let mut unchecked = listed.unchecked;
                if listed.updates.is_empty() {
                    writeln!(out, "Every {word} is up to date.")?;
                } else {
                    let applied = check(
                        folders,
                        kind,
                        &names,
                        Checking::Apply(listed.updates.clone()),
                        &Stamp::now(),
                    )?;
                    for update in &listed.updates {
                        if !applied
                            .unchecked
                            .iter()
                            .any(|(name, _)| *name == update.name)
                        {
                            writeln!(out, "Updated {}.", update.name)?;
                        }
                    }
                    unchecked.extend(applied.unchecked);
                }
                for (name, why) in &unchecked {
                    writeln!(out, "{name}: not checked, {why}")?;
                }
            }
            Action::Audit(names) => {
                let audited = audit_installed(folders, kind, &names)?;
                if json {
                    let items: Vec<serde_json::Value> = audited
                        .iter()
                        .map(|(name, findings)| {
                            serde_json::json!({
                                "name": name,
                                "findings": crate::skills::findings_json(findings),
                            })
                        })
                        .collect();
                    writeln!(out, "{}", serde_json::Value::Array(items))?;
                    return Ok(());
                }
                for (name, findings) in &audited {
                    writeln!(out, "{name}")?;
                    crate::skills::report(findings, out)?;
                }
                writeln!(
                    out,
                    "{} {word}s have something to read. It finds known shapes only, so none found isn't a promise.",
                    audited.len()
                )?;
            }
        }
        Ok(())
    }
}

struct AddArgs<'a> {
    kind: Kind,
    source: &'a str,
    names: &'a [String],
    only_list: bool,
    json: bool,
}

fn add(
    args: AddArgs<'_>,
    folders: &Folders,
    cwd: &Path,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    let AddArgs {
        kind,
        source,
        names,
        only_list,
        json,
    } = args;
    let word = kind.as_str();
    let source = Source::parse(source, cwd)?;
    if !json {
        writeln!(out, "Fetching {}…", source.lock_source())?;
        out.flush()?;
    }
    let preview = Preview::fetch(kind, source)?;
    let named = !names.is_empty() || preview.source.skill.is_some();
    if only_list || !named && preview.found.len() > 1 {
        if json {
            let items: Vec<serde_json::Value> = preview
                .found
                .iter()
                .map(|found| {
                    serde_json::json!({
                        "name": found.name,
                        "description": found.description,
                        "findings": crate::skills::findings_json(&preview.audit(found)),
                    })
                })
                .collect();
            let payload = serde_json::json!({
                "source": preview.source.lock_source(),
                "kind": word,
                "items": items,
            });
            writeln!(out, "{payload}")?;
            return Ok(());
        }
        writeln!(
            out,
            "{} has {} {word}s:",
            preview.source.lock_source(),
            preview.found.len()
        )?;
        for found in &preview.found {
            writeln!(
                out,
                "  {:<24} {}",
                found.name,
                found.description.as_deref().unwrap_or("")
            )?;
            crate::skills::report(&preview.audit(found), out)?;
        }
        if !only_list {
            writeln!(
                out,
                "Choose with --name <name>, or --name '*' for every one."
            )?;
        }
        return Ok(());
    }
    let chosen = if named {
        preview.choose(names)?
    } else {
        preview.found.iter().collect()
    };
    for one in install(folders, &preview, &chosen, &Stamp::now())? {
        writeln!(out, "Installed {}:", one.name)?;
        for path in &one.written {
            writeln!(out, "  {}", path.display())?;
        }
        crate::skills::report(&one.findings, out)?;
    }
    Ok(())
}

fn show(all: &[Definition], kind: Kind, json: bool, out: &mut impl Write) -> io::Result<()> {
    if json {
        let items: Vec<serde_json::Value> = all
            .iter()
            .map(|one| {
                serde_json::json!({
                    "kind": one.kind.as_str(),
                    "name": one.name,
                    "description": one.description,
                    "source": one.source,
                    "managed": one.managed(),
                    "hash": one.content_hash(),
                    "paths": one.paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
                })
            })
            .collect();
        return writeln!(out, "{}", serde_json::Value::Array(items));
    }
    if all.is_empty() {
        return writeln!(
            out,
            "No {0}s yet: `patchbay {0}s add <owner/repo>` adds some.",
            kind.as_str()
        );
    }
    for one in all {
        writeln!(
            out,
            "  {:<28} {}",
            one.name,
            one.source.as_deref().unwrap_or("(your own)")
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use patchbay_core::definitions::{Folders, Kind};

    use super::{Action, parse};

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!(
            "patchbay-cli-definitions-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// A git repository with two agents and an instruction, as a `file://` URL.
    fn repo(name: &str) -> String {
        let repo = folder(name);
        fs::create_dir_all(repo.join("agents")).unwrap();
        fs::create_dir_all(repo.join("rules")).unwrap();
        for name in ["reviewer", "planner"] {
            fs::write(
                repo.join(format!("agents/{name}.md")),
                format!("---\nname: {name}\ndescription: Helps with {name}\n---\nBe careful.\n"),
            )
            .unwrap();
        }
        fs::write(repo.join("rules/style.md"), "Write in plain sentences.\n").unwrap();
        for args in [
            &["init", "-q"][..],
            &["add", "-A"],
            &["commit", "-q", "-m", "x"],
        ] {
            let status = Command::new("git")
                .current_dir(&repo)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .status()
                .unwrap();
            assert!(status.success());
        }
        format!("file://{}", repo.display())
    }

    fn run(kind: Kind, args: &[&str], folders: &Folders, url: &str, home: &Path) -> String {
        let mut out = Vec::new();
        parse(kind, args)
            .unwrap()
            .run(folders, Path::new("/"), &mut out)
            .unwrap();
        String::from_utf8(out)
            .unwrap()
            .replace(url, "<repo>")
            .replace(&home.display().to_string(), "~")
    }

    #[test]
    fn agents_add_lists_a_sources_agents_then_installs_the_ones_named() {
        let home = folder("home");
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(home.join(".codex")).unwrap();
        let folders = Folders::new(&home);
        let url = repo("agents-repo");
        let agents = |args: &[&str]| run(Kind::Agent, args, &folders, &url, &home);
        let mut said = agents(&["add", &url]);
        said += &agents(&["add", &url, "--name", "reviewer"]);
        said += &agents(&["list"]);
        said += &agents(&["check"]);
        said += &agents(&["remove", "reviewer"]);
        said += &agents(&["list"]);
        insta::assert_snapshot!(said);
    }

    #[test]
    fn instructions_add_writes_a_file_for_claude_code_and_a_block_for_codex() {
        let home = folder("instructions-home");
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(home.join(".codex")).unwrap();
        let folders = Folders::new(&home);
        let url = repo("instructions-repo");
        let said = run(Kind::Instruction, &["add", &url], &folders, &url, &home);
        insta::assert_snapshot!(said);
        assert!(
            fs::read_to_string(home.join(".codex/AGENTS.md"))
                .unwrap()
                .contains("Write in plain sentences.")
        );
    }

    #[test]
    fn agents_commands_read_their_arguments() {
        let agents = |args: &[&str]| parse(Kind::Agent, args);
        assert_eq!(agents(&["ls"]).unwrap().action, Action::List);
        assert_eq!(agents(&["update"]).unwrap().action, Action::Update(vec![]));
        assert_eq!(
            agents(&["add", "owner/repo", "-n", "a", "--list"])
                .unwrap()
                .action,
            Action::Add {
                source: "owner/repo".to_string(),
                names: vec!["a".to_string()],
                list: true
            }
        );
        assert!(agents(&["add"]).is_err());
        assert!(agents(&["remove"]).is_err());
        assert!(agents(&["frobnicate"]).is_err());
    }
}
