//! Agent definitions and instructions, kept from git as skills are: added from a source (`owner/repo`, a git URL or a
//! folder), recorded in a lock with the commit and a hash, checked against the source for changes and updated, and
//! shared by a team's repository.
//!
//! An **agent definition** is one Markdown file (frontmatter `name` and `description`, then the prompt) that a client
//! hands work to. An **instruction** is one Markdown file of standing advice every session reads. Neither has a
//! store or a CLI of its own to share a lock with, so the lock is Patchbay's (`~/.config/patchbay`), and each is
//! written where each client reads it:
//!
//! | | agents | instructions |
//! | --- | --- | --- |
//! | Claude Code | `~/.claude/agents/<name>.md`, as it is | `~/.claude/rules/<name>.md`, as it is |
//! | Codex | `~/.codex/agents/<name>.toml` | a marked block in `~/.codex/AGENTS.md` |
//! | Gemini CLI | `~/.gemini/agents/<name>.md` | a marked block in `~/.gemini/GEMINI.md` |
//! | opencode | `~/.config/opencode/agents/<name>.md` | a marked block in `~/.config/opencode/AGENTS.md` |
//! | Antigravity | `~/.gemini/config/agents/<name>.md` | reads Gemini CLI's `~/.gemini/GEMINI.md` |
//! | Cursor | reads Claude Code's | `~/.cursor/rules/<name>.mdc` |
//! | VS Code | reads Claude Code's | `~/.copilot/instructions/<name>.instructions.md` |
//! | pi | none | a marked block in `~/.pi/agent/AGENTS.md` |
//!
//! Only clients found on this Mac are written to. Where a client has fields of its own (tools, model) only Claude Code
//! gets them, since they don't carry between clients; the others get `name`, `description` and the prompt. A file a
//! person wrote, or edited after Patchbay wrote it, is never overwritten: it's reported and left.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::skills::audit::{self, Finding};
use crate::skills::discover::{self, Links};
use crate::skills::source::{Kind as SourceKind, Source};
use crate::skills::{SkillsError, Stamp, fetch, folder_name};

#[cfg(test)]
mod tests;

/// Which of the two a definition is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Agent,
    Instruction,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Agent, Kind::Instruction];

    /// The word for one, as the command line and the lock have it.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Agent => "agent",
            Kind::Instruction => "instruction",
        }
    }

    /// Where a repository keeps them, in the order they're looked.
    fn folders(self) -> &'static [&'static str] {
        match self {
            Kind::Agent => &[
                "agents",
                ".claude/agents",
                ".github/agents",
                ".cursor/agents",
                ".gemini/agents",
                ".opencode/agents",
            ],
            Kind::Instruction => &[
                "instructions",
                "rules",
                ".claude/rules",
                ".github/instructions",
            ],
        }
    }
}

/// Why a definition couldn't be fetched, installed or removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DefinitionsError {
    #[error(transparent)]
    Source(#[from] SkillsError),
    #[error("There are no {kind}s in {from}", kind = .0.as_str(), from = .1)]
    NoneIn(Kind, String),
    #[error("There's no {kind} called {name} in {from}", kind = kind.as_str())]
    NoSuch {
        kind: Kind,
        name: String,
        from: String,
    },
    #[error("{0} wasn't written by Patchbay, so it's left as it is")]
    NotOurs(String),
    #[error("{0} has been edited since Patchbay wrote it, so it's left as it is")]
    Edited(String),
    #[error("There's no {kind} called {name} installed", kind = kind.as_str())]
    NotInstalled { kind: Kind, name: String },
    #[error("{0} can't be read, so it's left as it is: move it aside and try again")]
    UnreadableLock(String),
    #[error("{message}")]
    Files {
        kind: std::io::ErrorKind,
        message: String,
    },
}

impl From<std::io::Error> for DefinitionsError {
    fn from(error: std::io::Error) -> Self {
        DefinitionsError::Files {
            kind: error.kind(),
            message: error.to_string(),
        }
    }
}

/// The folders definitions are written to and the lock is kept in.
#[derive(Debug, Clone)]
pub struct Folders {
    home: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    config: PathBuf,
}

impl Folders {
    /// Every folder under `home`, ignoring the environment.
    pub fn new(home: impl Into<PathBuf>) -> Folders {
        let home = home.into();
        Folders {
            claude: home.join(".claude"),
            codex: home.join(".codex"),
            config: home.join(".config"),
            home,
        }
    }

    /// The folders under `home`, moved where the clients' environment variables move them.
    pub fn from_env(home: impl Into<PathBuf>) -> Folders {
        let mut folders = Folders::new(home);
        let set = |name: &str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        if let Some(claude) = set("CLAUDE_CONFIG_DIR") {
            folders.claude = claude;
        }
        if let Some(codex) = set("CODEX_HOME") {
            folders.codex = codex;
        }
        if let Some(config) = set("XDG_CONFIG_HOME") {
            folders.config = config;
        }
        folders
    }

    /// Patchbay's own record of what it wrote.
    pub fn lock(&self) -> PathBuf {
        self.config.join("patchbay/definitions-lock.json")
    }
}

// What the lock records ---------------------------------------------------------------------------------------------

/// One file, or one block of a file, Patchbay wrote, and what it wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Written {
    path: String,
    /// The SHA-256 of what was written: the file, or the text between a block's markers.
    hash: String,
    /// Whether it's a block in a file of the person's, rather than a file of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    block: bool,
}

/// One definition in the lock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// `owner/repo` for GitHub, otherwise the URL or folder.
    pub source: String,
    pub source_type: String,
    pub source_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "ref")]
    pub reference: Option<String>,
    /// The file within the source.
    pub path: String,
    /// The SHA-256 of that file as it was when installed.
    pub hash: String,
    /// The commit it was fetched at, which says there's nothing to fetch when the remote is still there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub installed_at: String,
    pub updated_at: String,
    written: Vec<Written>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct LockFile {
    version: u64,
    #[serde(default)]
    definitions: BTreeMap<String, Entry>,
}

/// The lock, as read.
#[derive(Debug, Default)]
pub struct Lock {
    file: LockFile,
}

fn key(kind: Kind, name: &str) -> String {
    format!("{}/{}", kind.as_str(), name)
}

impl Lock {
    /// Reads the lock; one that's missing reads as empty, and one that's there but broken is an error, so that
    /// writing never loses what's in it.
    pub fn read(folders: &Folders) -> Result<Lock, DefinitionsError> {
        let path = folders.lock();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Lock::default());
            }
            Err(_) => return Err(DefinitionsError::UnreadableLock(path.display().to_string())),
        };
        let mut file: LockFile = serde_json::from_str(&text)
            .map_err(|_| DefinitionsError::UnreadableLock(path.display().to_string()))?;
        file.version = 1;
        Ok(Lock { file })
    }

    pub fn get(&self, kind: Kind, name: &str) -> Option<&Entry> {
        self.file.definitions.get(&key(kind, name))
    }

    /// The names of each of `kind` recorded, in order.
    pub fn names(&self, kind: Kind) -> Vec<String> {
        let prefix = format!("{}/", kind.as_str());
        self.file
            .definitions
            .keys()
            .filter_map(|key| key.strip_prefix(&prefix).map(str::to_string))
            .collect()
    }

    fn set(&mut self, kind: Kind, name: &str, entry: Entry) {
        self.file.definitions.insert(key(kind, name), entry);
    }

    fn remove(&mut self, kind: Kind, name: &str) {
        self.file.definitions.remove(&key(kind, name));
    }

    fn write(&self, folders: &Folders) -> Result<(), DefinitionsError> {
        let file = LockFile {
            version: 1,
            definitions: self.file.definitions.clone(),
        };
        let mut text = serde_json::to_string_pretty(&file).expect("a lock is always JSON");
        text.push('\n');
        crate::write_atomically(&folders.lock(), text.as_bytes())?;
        Ok(())
    }
}

// Finding them in a source ------------------------------------------------------------------------------------------

/// A definition found in a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    pub name: String,
    /// Required of an agent; an instruction may not have one.
    pub description: Option<String>,
    /// Its file.
    pub path: PathBuf,
    /// Its file within the source.
    pub relative: String,
    text: String,
}

/// The biggest file read, since each is read whole.
const LARGEST: u64 = 256 * 1024;

/// The definitions of `kind` in `root`, or in `subpath` under it: in each of the folders a repository keeps them in,
/// or the folder `subpath` is, and the first of a name wins.
pub fn discover(kind: Kind, root: &Path, subpath: Option<&str>, links: Links) -> Vec<Found> {
    let base = match subpath {
        Some(subpath) => root.join(subpath),
        None => root.to_path_buf(),
    };
    let inside = fs::canonicalize(root).ok();
    let mut folders: Vec<PathBuf> = kind.folders().iter().map(|f| base.join(f)).collect();
    if subpath.is_some() {
        folders.insert(0, base.clone());
    }
    let mut found: Vec<Found> = Vec::new();
    for folder in folders {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        files.sort();
        for path in files {
            let Some(file) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !file.ends_with(".md") || file.eq_ignore_ascii_case("README.md") {
                continue;
            }
            let Ok(real) = fs::canonicalize(&path) else {
                continue;
            };
            // Someone's repository can't make a link in it read a file elsewhere on this Mac.
            if links == Links::StayInside
                && inside
                    .as_ref()
                    .is_some_and(|inside| !real.starts_with(inside))
            {
                continue;
            }
            if !real.is_file() || fs::metadata(&real).is_ok_and(|meta| meta.len() > LARGEST) {
                continue;
            }
            let Ok(text) = fs::read_to_string(&real) else {
                continue;
            };
            let stem = file
                .trim_end_matches(".md")
                .trim_end_matches(".agent")
                .trim_end_matches(".instructions");
            let description = discover::field(&text, "description");
            let name = match kind {
                Kind::Agent => {
                    // An agent without both is one no client would list.
                    let Some(name) = discover::field(&text, "name") else {
                        continue;
                    };
                    if description.is_none() {
                        continue;
                    }
                    name
                }
                Kind::Instruction => discover::field(&text, "name").unwrap_or(stem.to_string()),
            };
            if found
                .iter()
                .any(|f| folder_name(&f.name) == folder_name(&name))
            {
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .map(|path| path.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| file.to_string());
            found.push(Found {
                kind,
                name,
                description,
                path,
                relative,
                text,
            });
        }
    }
    found
}

/// A source, fetched, and the definitions of one kind in it.
pub struct Preview {
    pub source: Source,
    pub kind: Kind,
    pub found: Vec<Found>,
    fetched: fetch::Fetched,
}

impl Preview {
    pub fn fetch(kind: Kind, source: Source) -> Result<Preview, DefinitionsError> {
        let fetched = fetch::fetch(&source)?;
        let found = discover(
            kind,
            &fetched.root,
            source.subpath.as_deref(),
            fetched.links(),
        );
        if found.is_empty() {
            return Err(DefinitionsError::NoneIn(kind, source.lock_source()));
        }
        Ok(Preview {
            source,
            kind,
            found,
            fetched,
        })
    }

    /// The ones `names` asks for: every one for `*`, the one the source names if `names` is empty.
    pub fn choose(&self, names: &[String]) -> Result<Vec<&Found>, DefinitionsError> {
        let wanted: Vec<&str> = match (&self.source.skill, names.is_empty()) {
            (Some(one), true) => vec![one.as_str()],
            _ => names.iter().map(String::as_str).collect(),
        };
        if wanted.contains(&"*") {
            return Ok(self.found.iter().collect());
        }
        wanted
            .into_iter()
            .map(|name| {
                self.found
                    .iter()
                    .find(|found| folder_name(&found.name) == folder_name(name))
                    .ok_or_else(|| DefinitionsError::NoSuch {
                        kind: self.kind,
                        name: name.to_string(),
                        from: self.source.lock_source(),
                    })
            })
            .collect()
    }

    /// What a look through `found` turns up, before it's installed.
    pub fn audit(&self, found: &Found) -> Vec<Finding> {
        audit::scan_text(&found.relative, found.text.as_bytes())
    }
}

// Writing them where clients read them ------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Claude,
    Codex,
    Gemini,
    OpenCode,
    Cursor,
    Antigravity,
    Copilot,
    Pi,
}

const TOOLS: [Tool; 8] = [
    Tool::Claude,
    Tool::Codex,
    Tool::Gemini,
    Tool::OpenCode,
    Tool::Cursor,
    Tool::Antigravity,
    Tool::Copilot,
    Tool::Pi,
];

/// What one tool is given.
enum Plan {
    File {
        path: PathBuf,
        bytes: Vec<u8>,
    },
    Block {
        path: PathBuf,
        name: String,
        text: String,
    },
}

impl Plan {
    fn path(&self) -> &Path {
        match self {
            Plan::File { path, .. } | Plan::Block { path, .. } => path,
        }
    }

    fn hash(&self) -> String {
        match self {
            Plan::File { bytes, .. } => sha(bytes),
            Plan::Block { text, .. } => sha(text.as_bytes()),
        }
    }
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

impl Tool {
    fn folder(self, folders: &Folders) -> PathBuf {
        match self {
            Tool::Claude => folders.claude.clone(),
            Tool::Codex => folders.codex.clone(),
            Tool::Gemini => folders.home.join(".gemini"),
            Tool::OpenCode => folders.config.join("opencode"),
            Tool::Cursor => folders.home.join(".cursor"),
            // Antigravity keeps its user config beside Gemini CLI's, in a folder of its own.
            Tool::Antigravity => folders.home.join(".gemini/config"),
            Tool::Copilot => folders.home.join(".copilot"),
            Tool::Pi => folders.home.join(".pi"),
        }
    }

    /// What this tool is given of `found`, if anything.
    fn plan(self, folders: &Folders, name: &str, found: &Found) -> Option<Plan> {
        let file = folder_name(name);
        let root = self.folder(folders);
        let body = discover::body(&found.text).trim();
        let description = found.description.clone().unwrap_or_default();
        // The fields that carry between clients, which is all but Claude Code's own are given.
        let plain = || {
            format!(
                "---\nname: {}\ndescription: {}\n---\n\n{body}\n",
                serde_json::to_string(name).unwrap_or_default(),
                serde_json::to_string(&description).unwrap_or_default(),
            )
        };
        let block = |path: PathBuf| Plan::Block {
            path,
            name: file.clone(),
            text: body.to_string(),
        };
        match (found.kind, self) {
            (Kind::Agent, Tool::Claude) => Some(Plan::File {
                path: root.join(format!("agents/{file}.md")),
                bytes: found.text.clone().into_bytes(),
            }),
            (Kind::Agent, Tool::Codex) => {
                #[derive(Serialize)]
                struct Agent<'a> {
                    name: &'a str,
                    description: &'a str,
                    developer_instructions: &'a str,
                }
                let text = toml::to_string(&Agent {
                    name,
                    description: &description,
                    developer_instructions: body,
                })
                .ok()?;
                Some(Plan::File {
                    path: root.join(format!("agents/{file}.toml")),
                    bytes: text.into_bytes(),
                })
            }
            (Kind::Agent, Tool::Gemini | Tool::OpenCode | Tool::Antigravity) => Some(Plan::File {
                path: root.join(format!("agents/{file}.md")),
                bytes: plain().into_bytes(),
            }),
            (Kind::Agent, Tool::Copilot | Tool::Pi | Tool::Cursor) => None,
            // It reads `~/.gemini/GEMINI.md`, where Gemini CLI's block already is.
            (Kind::Instruction, Tool::Antigravity) => None,
            (Kind::Instruction, Tool::Cursor) => Some(Plan::File {
                path: root.join(format!("rules/{file}.mdc")),
                bytes: format!(
                    "---\ndescription: {}\nalwaysApply: true\n---\n\n{body}\n",
                    serde_json::to_string(found.description.as_deref().unwrap_or(name))
                        .unwrap_or_default(),
                )
                .into_bytes(),
            }),
            (Kind::Instruction, Tool::Claude) => Some(Plan::File {
                path: root.join(format!("rules/{file}.md")),
                bytes: found.text.clone().into_bytes(),
            }),
            (Kind::Instruction, Tool::Copilot) => Some(Plan::File {
                path: root.join(format!("instructions/{file}.instructions.md")),
                bytes: found.text.clone().into_bytes(),
            }),
            (Kind::Instruction, Tool::Codex) => Some(block(root.join("AGENTS.md"))),
            (Kind::Instruction, Tool::Gemini) => Some(block(root.join("GEMINI.md"))),
            (Kind::Instruction, Tool::OpenCode) => Some(block(root.join("AGENTS.md"))),
            (Kind::Instruction, Tool::Pi) => Some(block(root.join("agent/AGENTS.md"))),
        }
    }
}

/// What every tool on this Mac is given of `found`; Claude Code's if no tool is found, since it's the one most have.
fn plans(folders: &Folders, name: &str, found: &Found) -> Vec<Plan> {
    let mut plans: Vec<Plan> = TOOLS
        .iter()
        .filter(|tool| tool.folder(folders).is_dir())
        .filter_map(|tool| tool.plan(folders, name, found))
        .collect();
    if plans.is_empty() {
        plans.extend(Tool::Claude.plan(folders, name, found));
    }
    plans
}

fn begin(name: &str) -> String {
    format!("<!-- patchbay:begin {name} -->")
}

fn end(name: &str) -> String {
    format!("<!-- patchbay:end {name} -->")
}

/// Where a block is in `text`: from its first marker to the end of its last, and what's between.
fn find_block<'a>(text: &'a str, name: &str) -> Option<(usize, usize, &'a str)> {
    let (open, close) = (begin(name), end(name));
    let start = text.find(&open)?;
    let inner_start = start + open.len();
    let close_at = inner_start + text[inner_start..].find(&close)?;
    Some((
        start,
        close_at + close.len(),
        text[inner_start..close_at].trim(),
    ))
}

/// What is there now at the place `plan` writes: its hash, if anything is.
fn current(plan: &Plan) -> Option<String> {
    match plan {
        Plan::File { path, .. } => fs::read(path).ok().map(|bytes| sha(&bytes)),
        Plan::Block { path, name, .. } => {
            let text = fs::read_to_string(path).ok()?;
            find_block(&text, name).map(|(_, _, inner)| sha(inner.as_bytes()))
        }
    }
}

/// Whether `plan` may be written over what's there: nothing, or what the lock says Patchbay wrote.
fn free(plan: &Plan, recorded: &[Written]) -> Result<(), DefinitionsError> {
    let Some(there) = current(plan) else {
        return Ok(());
    };
    let path = plan.path().display().to_string();
    match recorded.iter().find(|written| written.path == path) {
        Some(written) if written.hash == there => Ok(()),
        Some(_) => Err(DefinitionsError::Edited(path)),
        None => Err(DefinitionsError::NotOurs(path)),
    }
}

fn apply(plan: &Plan) -> Result<Written, DefinitionsError> {
    match plan {
        Plan::File { path, bytes } => crate::write_atomically(path, bytes)?,
        Plan::Block { path, name, text } => {
            let old = fs::read_to_string(path).unwrap_or_default();
            // Keeps the person's file as it was, once, before the first block goes into it.
            let backup = backup_of(path);
            if !old.is_empty() && !backup.exists() {
                crate::write_atomically(&backup, old.as_bytes())?;
            }
            let block = format!("{}\n{text}\n{}", begin(name), end(name));
            let new = match find_block(&old, name) {
                Some((start, stop, _)) => format!("{}{block}{}", &old[..start], &old[stop..]),
                None if old.trim().is_empty() => format!("{block}\n"),
                None => format!("{}\n\n{block}\n", old.trim_end()),
            };
            crate::write_atomically(path, new.as_bytes())?;
        }
    }
    Ok(Written {
        path: plan.path().display().to_string(),
        hash: plan.hash(),
        block: matches!(plan, Plan::Block { .. }),
    })
}

fn backup_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".patchbay-backup");
    path.with_file_name(name)
}

/// Takes what Patchbay wrote at `written` away, if it's still as it was written: whether it did.
fn take_away(written: &Written, name: &str) -> Result<bool, DefinitionsError> {
    let path = Path::new(&written.path);
    if written.block {
        let Ok(text) = fs::read_to_string(path) else {
            return Ok(true);
        };
        let Some((start, stop, inner)) = find_block(&text, name) else {
            return Ok(true);
        };
        if sha(inner.as_bytes()) != written.hash {
            return Ok(false);
        }
        let head = text[..start].trim_end();
        let tail = text[stop..].trim_start();
        let new = match (head.is_empty(), tail.is_empty()) {
            (true, true) => String::new(),
            (true, false) => tail.to_string(),
            (false, true) => format!("{head}\n"),
            (false, false) => format!("{head}\n\n{tail}"),
        };
        crate::write_atomically(path, new.as_bytes())?;
        return Ok(true);
    }
    match fs::read(path) {
        Ok(bytes) if sha(&bytes) == written.hash => {
            fs::remove_file(path)?;
            Ok(true)
        }
        Ok(_) => Ok(false),
        Err(_) => Ok(true),
    }
}

// Installing, listing, removing -------------------------------------------------------------------------------------

/// What installing one definition did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub kind: Kind,
    pub name: String,
    /// Each file written, or file a block was written into.
    pub written: Vec<PathBuf>,
    /// What a look through it turned up.
    pub findings: Vec<Finding>,
}

fn entry_for(preview: &Preview, found: &Found, written: Vec<Written>, now: &Stamp) -> Entry {
    Entry {
        source: preview.source.lock_source(),
        source_type: preview.source.kind.as_str().to_string(),
        source_url: preview.source.url.clone(),
        reference: preview.source.reference.clone(),
        path: found.relative.clone(),
        hash: sha(found.text.as_bytes()),
        commit: preview.fetched.commit(),
        installed_at: now.as_str().to_string(),
        updated_at: now.as_str().to_string(),
        written,
    }
}

/// Writes `chosen` where each tool on this Mac reads it, and records them. Each is checked before any is written,
/// so a refusal leaves nothing half done: a file of the person's own by that name, or one they edited, is reported.
pub fn install(
    folders: &Folders,
    preview: &Preview,
    chosen: &[&Found],
    now: &Stamp,
) -> Result<Vec<Installed>, DefinitionsError> {
    let mut lock = Lock::read(folders)?;
    let mut work = Vec::new();
    for found in chosen {
        let recorded = lock
            .get(found.kind, &found.name)
            .map(|entry| entry.written.clone())
            .unwrap_or_default();
        let plans = plans(folders, &found.name, found);
        for plan in &plans {
            free(plan, &recorded)?;
        }
        work.push((*found, plans));
    }
    let mut installed = Vec::new();
    for (found, plans) in work {
        let mut written = Vec::new();
        for plan in &plans {
            written.push(apply(plan)?);
        }
        let entry = {
            let mut entry = entry_for(preview, found, written, now);
            if let Some(old) = lock.get(found.kind, &found.name) {
                entry.installed_at.clone_from(&old.installed_at);
            }
            entry
        };
        installed.push(Installed {
            kind: found.kind,
            name: found.name.clone(),
            written: entry
                .written
                .iter()
                .map(|w| PathBuf::from(&w.path))
                .collect(),
            findings: preview.audit(found),
        });
        lock.set(found.kind, &found.name, entry);
        // Written as each goes in, so one that fails leaves the rest recorded.
        lock.write(folders)?;
    }
    Ok(installed)
}

/// One definition, Patchbay's or the person's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    pub kind: Kind,
    pub name: String,
    pub description: Option<String>,
    /// Where it came from, if Patchbay installed it.
    pub source: Option<String>,
    /// Each place it's written.
    pub paths: Vec<PathBuf>,
}

impl Definition {
    pub fn managed(&self) -> bool {
        self.source.is_some()
    }

    /// SHA-256 hex digest of the definition's first readable file, for detecting edits or updates.
    pub fn content_hash(&self) -> Option<String> {
        self.paths
            .iter()
            .find_map(|path| fs::read(path).ok())
            .map(|bytes| sha(&bytes))
    }
}

/// Every one of `kind`: those in the lock, then the person's own files in Claude Code's folder.
pub fn list(folders: &Folders, kind: Kind) -> Vec<Definition> {
    let lock = Lock::read(folders).unwrap_or_default();
    let mut all: Vec<Definition> = lock
        .names(kind)
        .into_iter()
        .filter_map(|name| {
            let entry = lock.get(kind, &name)?;
            let paths: Vec<PathBuf> = entry
                .written
                .iter()
                .map(|w| PathBuf::from(&w.path))
                .collect();
            let description = paths
                .iter()
                .find_map(|path| fs::read_to_string(path).ok())
                .and_then(|text| discover::field(&text, "description"));
            Some(Definition {
                kind,
                name,
                description,
                source: Some(entry.source.clone()),
                paths,
            })
        })
        .collect();
    let own = folders.claude.join(match kind {
        Kind::Agent => "agents",
        Kind::Instruction => "rules",
    });
    if let Ok(entries) = fs::read_dir(own) {
        let mut files: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        files.sort();
        for path in files {
            let Some(file) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Some(stem) = file.strip_suffix(".md") else {
                continue;
            };
            if all
                .iter()
                .any(|d| d.paths.contains(&path) || folder_name(&d.name) == stem)
            {
                continue;
            }
            let text = fs::read_to_string(&path).unwrap_or_default();
            all.push(Definition {
                kind,
                name: discover::field(&text, "name").unwrap_or_else(|| stem.to_string()),
                description: discover::field(&text, "description"),
                source: None,
                paths: vec![path],
            });
        }
    }
    all
}

/// What removing one did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub removed: Vec<PathBuf>,
    /// Each place it was edited since Patchbay wrote it, left as it is.
    pub kept: Vec<PathBuf>,
}

/// Takes `name` away from every place Patchbay wrote it, and out of the lock. A file the person has edited since is
/// left, and said so.
pub fn remove(folders: &Folders, kind: Kind, name: &str) -> Result<Removed, DefinitionsError> {
    let mut lock = Lock::read(folders)?;
    let entry = lock
        .get(kind, name)
        .cloned()
        .ok_or_else(|| DefinitionsError::NotInstalled {
            kind,
            name: name.to_string(),
        })?;
    let mut done = Removed {
        removed: Vec::new(),
        kept: Vec::new(),
    };
    for written in &entry.written {
        let path = PathBuf::from(&written.path);
        if take_away(written, &folder_name(name))? {
            done.removed.push(path);
        } else {
            done.kept.push(path);
        }
    }
    lock.remove(kind, name);
    lock.write(folders)?;
    Ok(done)
}

/// What a look through each installed definition of `kind` (or only `names`) turns up, for those it turns up
/// anything in.
pub fn audit_installed(
    folders: &Folders,
    kind: Kind,
    names: &[String],
) -> Result<Vec<(String, Vec<Finding>)>, DefinitionsError> {
    let lock = Lock::read(folders)?;
    let mut all = Vec::new();
    for name in lock.names(kind) {
        if !names.is_empty() && !names.iter().any(|n| folder_name(n) == folder_name(&name)) {
            continue;
        }
        let Some(entry) = lock.get(kind, &name) else {
            continue;
        };
        let Some(text) = entry
            .written
            .iter()
            .find_map(|written| fs::read_to_string(&written.path).ok())
        else {
            continue;
        };
        let findings = audit::scan_text(&entry.path, text.as_bytes());
        if !findings.is_empty() {
            all.push((name, findings));
        }
    }
    Ok(all)
}

// Checking for changes ----------------------------------------------------------------------------------------------

/// A definition whose source has moved on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub kind: Kind,
    pub name: String,
    pub source: String,
    /// The hash of the file as it was found, so applying it puts in place what was listed and nothing newer.
    pub hash: String,
    /// What a look through the new file turns up.
    pub findings: Vec<Finding>,
}

/// What [`check`] found: the updates, and what it couldn't check and why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checked {
    pub updates: Vec<Update>,
    pub unchecked: Vec<(String, String)>,
}

/// What [`check`] does with a change it finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checking {
    Report,
    /// Puts in place the updates a report listed, and only those.
    Apply(Vec<Update>),
}

/// The definitions in the lock from one source (URL, ref and type) at once, so they share one fetch.
type BySource = Vec<((String, Option<String>, String), Vec<(String, Entry)>)>;

/// Fetches the source of each definition in the lock (or only `names`) and says which have changed. Those from one
/// source share a fetch, and a remote still at the commit the lock holds isn't fetched at all.
pub fn check(
    folders: &Folders,
    kind: Kind,
    names: &[String],
    checking: Checking,
    now: &Stamp,
) -> Result<Checked, DefinitionsError> {
    let mut lock = Lock::read(folders)?;
    let applying = match &checking {
        Checking::Report => None,
        Checking::Apply(updates) => Some(updates),
    };
    let mut checked = Checked::default();
    let wanted: Vec<String> = lock
        .names(kind)
        .into_iter()
        .filter(|name| {
            (names.is_empty() || names.iter().any(|n| folder_name(n) == folder_name(name)))
                && applying
                    .is_none_or(|updates| updates.iter().any(|u| u.kind == kind && u.name == *name))
        })
        .collect();
    let mut by_source: BySource = Vec::new();
    for name in wanted {
        let Some(entry) = lock.get(kind, &name).cloned() else {
            continue;
        };
        let key = (
            entry.source_url.clone(),
            entry.reference.clone(),
            entry.source_type.clone(),
        );
        match by_source.iter_mut().find(|(k, _)| *k == key) {
            Some((_, list)) => list.push((name, entry)),
            None => by_source.push((key, vec![(name, entry)])),
        }
    }
    for ((url, reference, source_type), list) in by_source {
        let source_kind = match source_type.as_str() {
            "github" => SourceKind::Github,
            "gitlab" => SourceKind::Gitlab,
            "local" => SourceKind::Local,
            _ => SourceKind::Git,
        };
        if applying.is_none()
            && source_kind != SourceKind::Local
            && list.iter().all(|(_, entry)| entry.commit.is_some())
            && fetch::remote_head(&url, reference.as_deref())
                .ok()
                .as_deref()
                == list[0].1.commit.as_deref()
            && list.iter().all(|(_, e)| e.commit == list[0].1.commit)
        {
            continue;
        }
        let source = Source {
            kind: source_kind,
            url,
            reference,
            subpath: None,
            skill: None,
        };
        let fetched = match fetch::fetch(&source) {
            Ok(fetched) => fetched,
            Err(error) => {
                for (name, _) in list {
                    checked.unchecked.push((name, error.to_string()));
                }
                continue;
            }
        };
        let commit = fetched.commit();
        for (name, entry) in list {
            match changed(&fetched, kind, &name, &entry) {
                Err(why) => checked.unchecked.push((name, why)),
                Ok(None) => {
                    // Nothing changed, but the commit moved: remember it, so the next check can skip the fetch.
                    if applying.is_none() {
                        continue;
                    }
                }
                Ok(Some(found)) => {
                    let hash = sha(found.text.as_bytes());
                    match applying {
                        None => checked.updates.push(Update {
                            kind,
                            name: name.clone(),
                            source: entry.source.clone(),
                            hash,
                            findings: audit::scan_text(&found.relative, found.text.as_bytes()),
                        }),
                        Some(listed) => {
                            let listed = listed.iter().find(|u| u.kind == kind && u.name == name);
                            if listed.is_none_or(|listed| listed.hash != hash) {
                                checked.unchecked.push((
                                    name,
                                    "its source has moved on since it was listed, so check again"
                                        .to_string(),
                                ));
                                continue;
                            }
                            let plans = plans(folders, &name, &found);
                            if let Some(why) = plans
                                .iter()
                                .find_map(|plan| free(plan, &entry.written).err())
                            {
                                checked.unchecked.push((name, why.to_string()));
                                continue;
                            }
                            let mut written = Vec::new();
                            for plan in &plans {
                                written.push(apply(plan)?);
                            }
                            // What an earlier install wrote where nothing is written now stays recorded.
                            for old in &entry.written {
                                if !written.iter().any(|w| w.path == old.path) {
                                    written.push(old.clone());
                                }
                            }
                            lock.set(
                                kind,
                                &name,
                                Entry {
                                    hash,
                                    commit: commit.clone(),
                                    updated_at: now.as_str().to_string(),
                                    written,
                                    ..entry
                                },
                            );
                            lock.write(folders)?;
                        }
                    }
                }
            }
        }
    }
    Ok(checked)
}

/// The definition `entry` records as it is in `fetched`, if its file has changed; why not, if it can't be read.
fn changed(
    fetched: &fetch::Fetched,
    kind: Kind,
    name: &str,
    entry: &Entry,
) -> Result<Option<Found>, String> {
    let relative = Path::new(&entry.path);
    if relative.is_absolute()
        || relative
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("its place in the source is outside it".to_string());
    }
    let path = fetched.root.join(relative);
    let real = fs::canonicalize(&path).map_err(|_| "it's no longer in its source".to_string())?;
    if fetched.links() == Links::StayInside
        && fs::canonicalize(&fetched.root).is_ok_and(|root| !real.starts_with(root))
    {
        return Err("it's a link out of its source".to_string());
    }
    let text = fs::read_to_string(&real).map_err(|_| "it can't be read".to_string())?;
    if sha(text.as_bytes()) == entry.hash {
        return Ok(None);
    }
    Ok(Some(Found {
        kind,
        name: name.to_string(),
        description: discover::field(&text, "description"),
        path,
        relative: entry.path.clone(),
        text,
    }))
}
