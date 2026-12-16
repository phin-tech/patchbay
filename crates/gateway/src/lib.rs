//! Patchbay's MCP gateway: one endpoint in front of every server the manifests name. It runs or reaches each
//! server with its secrets from the Keychain, signs in to OAuth servers, and exposes their tools to AI clients
//! under each server's namespace (`github__create_issue`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use patchbay_core::Home;
use patchbay_core::manifest::{Auth, Launch, Resolved, SecretPrompt, Server, ToolPolicy, resolve};
use patchbay_core::secrets::Secrets;
use rmcp::model::Tool;
use rmcp::{Peer, RoleClient};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, oneshot, watch};

mod bridge;
mod downstream;
mod endpoint;
mod entries;
mod handler;
pub mod oauth;
mod view;

pub use bridge::bridge;
pub use downstream::ConnectError;
pub use endpoint::{GatewayFile, Listening, serve};
pub use entries::client_entries;
pub use handler::Handler;
pub use view::{Exposes, Layout, View};

/// Separates a server's namespace from its tool's own name.
pub const SEPARATOR: &str = "__";

/// Where a server is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Status {
    /// Turned off in a manifest.
    Off,
    /// Not started yet; it starts when a client first asks for tools.
    Idle,
    Starting,
    Running,
    NeedsSecret {
        secrets: Vec<SecretNeeded>,
    },
    NeedsSignIn,
    Failed {
        reason: String,
    },
}

/// A secret a server is waiting for, and how to ask for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretNeeded {
    pub account: String,
    pub prompt: String,
    pub help: Option<String>,
}

impl From<SecretPrompt> for SecretNeeded {
    fn from(prompt: SecretPrompt) -> SecretNeeded {
        SecretNeeded {
            account: prompt.account,
            prompt: prompt.prompt,
            help: prompt.help,
        }
    }
}

/// One server as the app and `patchbay status` show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerStatus {
    pub name: String,
    pub namespace: String,
    /// `npx -y …` or the URL.
    pub target: String,
    pub oauth: bool,
    pub status: Status,
    /// Its tools' own names, the exposed ones first.
    pub tools: Vec<ToolStatus>,
    /// Every secret it uses, kept or not, so one can be replaced.
    pub secrets: Vec<SecretNeeded>,
    /// The team whose manifest it comes from, or none for the person's own.
    pub team: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolStatus {
    pub name: String,
    pub exposed: bool,
    pub policy: ToolPolicy,
    /// Whether the server says the tool only reads (MCP's `readOnlyHint`). One that says nothing may write, as MCP
    /// takes it.
    pub read_only: bool,
    pub description: Option<String>,
}

/// Full metadata for one MCP tool, fetched on demand when inspecting it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolDetail {
    pub name: String,
    pub namespaced_name: String,
    pub policy: ToolPolicy,
    pub read_only: bool,
    pub description: Option<String>,
    pub input_schema: serde_json::Value,
    pub destructive: Option<bool>,
    pub idempotent: Option<bool>,
    pub open_world: Option<bool>,
}

/// A tool call waiting for the person to approve or deny it in Patchbay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PendingApproval {
    pub id: u64,
    pub server: String,
    pub tool: String,
    pub namespaced_name: String,
    pub description: Option<String>,
    pub arguments_json: String,
    pub read_only: bool,
    pub destructive: Option<bool>,
}

/// What the person chose for a pending tool approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalDecision {
    AllowOnce,
    AllowForSession,
    Deny,
}

struct PendingApprovalEntry {
    info: PendingApproval,
    responder: oneshot::Sender<ApprovalDecision>,
}

/// How long a tool call waits for the person to respond before timing out.
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

/// The gateway, shared by the HTTP endpoint, the app and its sheets.
#[derive(Clone)]
pub struct Gateway(Arc<Inner>);

struct Inner {
    home: Home,
    secrets: Arc<dyn Secrets>,
    resolved: RwLock<Resolved>,
    slots: RwLock<BTreeMap<String, Arc<Slot>>>,
    stand_in_tools: RwLock<BTreeMap<String, Vec<Tool>>>,
    problems: RwLock<Vec<String>>,
    next_approval_id: AtomicU64,
    pending_approvals: RwLock<BTreeMap<u64, PendingApprovalEntry>>,
    session_approvals: RwLock<BTreeSet<(String, String)>>,
    changed: watch::Sender<u64>,
}

/// A server and its connection.
struct Slot {
    server: Server,
    status: RwLock<Status>,
    /// Its tools, under their own names: with the server's `tool_prefix` taken off any that had it.
    tools: RwLock<Vec<Tool>>,
    /// The tools that had the prefix taken off, so a call puts it back on only those.
    unprefixed: RwLock<BTreeSet<String>>,
    peer: RwLock<Option<Peer<RoleClient>>>,
    /// Held while starting, so two clients asking at once start it once; holds the connection, which stops the
    /// server when it's dropped.
    client: Mutex<Option<downstream::Client>>,
}

pub(crate) struct ApprovalRequest<'a> {
    pub server: &'a str,
    pub namespace: &'a str,
    pub tool: &'a str,
    pub description: Option<String>,
    pub arguments: Option<&'a serde_json::Map<String, serde_json::Value>>,
    pub read_only: bool,
    pub destructive: Option<bool>,
}

impl Gateway {
    /// A gateway over `home`'s manifests, with no server started yet; [`Gateway::reload`] reads them.
    pub fn new(home: Home, secrets: Arc<dyn Secrets>) -> Gateway {
        let (changed, _) = watch::channel(0);
        Gateway(Arc::new(Inner {
            home,
            secrets,
            resolved: RwLock::default(),
            slots: RwLock::default(),
            stand_in_tools: RwLock::default(),
            problems: RwLock::default(),
            next_approval_id: AtomicU64::new(1),
            pending_approvals: RwLock::default(),
            session_approvals: RwLock::default(),
            changed,
        }))
    }

    pub fn home(&self) -> &Home {
        &self.0.home
    }

    pub fn secrets(&self) -> &Arc<dyn Secrets> {
        &self.0.secrets
    }

    /// Every tool call currently waiting for approval.
    pub fn pending_approvals(&self) -> Vec<PendingApproval> {
        read(&self.0.pending_approvals)
            .values()
            .map(|entry| entry.info.clone())
            .collect()
    }

    /// Resolves a pending tool approval by id, returning whether one was waiting.
    pub fn respond_to_approval(&self, id: u64, decision: ApprovalDecision) -> bool {
        let entry = write(&self.0.pending_approvals).remove(&id);
        let Some(entry) = entry else {
            return false;
        };
        let _ = entry.responder.send(decision);
        self.changed();
        true
    }

    /// Clears all session-scoped tool approvals so `Ask` tools prompt again.
    pub fn clear_session_approvals(&self) {
        write(&self.0.session_approvals).clear();
        self.changed();
    }

    /// Waits for the person to approve a tool call with `ToolPolicy::Ask`, unless already approved for this session.
    pub(crate) async fn request_approval(&self, req: ApprovalRequest<'_>) -> Result<(), String> {
        let key = (req.server.to_string(), req.tool.to_string());
        if read(&self.0.session_approvals).contains(&key) {
            return Ok(());
        }
        let id = self.0.next_approval_id.fetch_add(1, Ordering::Relaxed);
        let arguments_json = match req.arguments {
            Some(map) if !map.is_empty() => {
                serde_json::to_string_pretty(map).unwrap_or_else(|_| "{}".into())
            }
            _ => "{}".into(),
        };
        let (tx, rx) = oneshot::channel();
        let info = PendingApproval {
            id,
            server: req.server.to_string(),
            tool: req.tool.to_string(),
            namespaced_name: format!("{}{SEPARATOR}{}", req.namespace, req.tool),
            description: req.description,
            arguments_json,
            read_only: req.read_only,
            destructive: req.destructive,
        };
        write(&self.0.pending_approvals).insert(
            id,
            PendingApprovalEntry {
                info,
                responder: tx,
            },
        );
        self.changed();

        let decision = match tokio::time::timeout(APPROVAL_TIMEOUT, rx).await {
            Ok(Ok(decision)) => decision,
            Ok(Err(_)) => {
                write(&self.0.pending_approvals).remove(&id);
                self.changed();
                return Err("Tool approval was cancelled in Patchbay.".into());
            }
            Err(_) => {
                write(&self.0.pending_approvals).remove(&id);
                self.changed();
                return Err("Timed out waiting for approval in Patchbay.".into());
            }
        };

        match decision {
            ApprovalDecision::AllowOnce => Ok(()),
            ApprovalDecision::AllowForSession => {
                write(&self.0.session_approvals).insert(key);
                self.changed();
                Ok(())
            }
            ApprovalDecision::Deny => Err(format!(
                "Denied by user in Patchbay ({}{SEPARATOR}{}).",
                req.server, req.tool
            )),
        }
    }

    /// Ticks whenever a server's status, its tools or the manifests change.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.0.changed.subscribe()
    }

    fn changed(&self) {
        self.0
            .changed
            .send_modify(|tick| *tick = tick.wrapping_add(1));
    }

    /// Reads the manifests again. Servers whose definition changed are stopped and start again when next asked
    /// for; the rest keep running.
    pub async fn reload(&self) {
        let (layers, mut problems) = self.0.home.layers();
        let resolved = resolve(&layers);
        problems.extend(resolved.problems.iter().map(ToString::to_string));
        let mut stopped = Vec::new();
        {
            let mut slots = write(&self.0.slots);
            let old = std::mem::take(&mut *slots);
            for (name, server) in &resolved.servers {
                let kept = old.get(name).filter(|slot| slot.server == *server).cloned();
                // A secret or a sign-in may have been added from the command line since; try again.
                if let Some(slot) = &kept
                    && matches!(
                        *read(&slot.status),
                        Status::NeedsSecret { .. } | Status::NeedsSignIn | Status::Failed { .. }
                    )
                {
                    slot.set_status(Status::Idle);
                }
                let slot = kept.unwrap_or_else(|| {
                    Arc::new(Slot {
                        server: server.clone(),
                        status: RwLock::new(if server.enabled {
                            Status::Idle
                        } else {
                            Status::Off
                        }),
                        tools: RwLock::default(),
                        unprefixed: RwLock::default(),
                        peer: RwLock::default(),
                        client: Mutex::default(),
                    })
                });
                slots.insert(name.clone(), slot);
            }
            for (name, slot) in old {
                if slots
                    .get(&name)
                    .is_none_or(|kept| !Arc::ptr_eq(kept, &slot))
                {
                    stopped.push(slot);
                }
            }
        }
        *write(&self.0.resolved) = resolved;
        *write(&self.0.problems) = problems;
        for slot in stopped {
            slot.stop().await;
        }
        self.changed();
    }

    /// What's wrong in the manifests, as sentences.
    pub fn problems(&self) -> Vec<String> {
        read(&self.0.problems).clone()
    }

    /// The profiles and the servers in each.
    pub fn profiles(&self) -> BTreeMap<String, Vec<String>> {
        read(&self.0.resolved).profiles.clone()
    }

    fn slot(&self, name: &str) -> Option<Arc<Slot>> {
        read(&self.0.slots).get(name).cloned()
    }

    fn slots(&self) -> Vec<Arc<Slot>> {
        read(&self.0.slots).values().cloned().collect()
    }

    /// Full metadata and input schema for one tool on `server_name`, fetched on demand.
    pub fn tool_detail(&self, server_name: &str, tool_name: &str) -> Option<ToolDetail> {
        let slot = self.slot(server_name)?;
        let server = &slot.server;
        let tools = read(&slot.tools);
        let tool = tools.iter().find(|t| t.name == tool_name)?;
        let policy = server.tools.policy(&tool.name);
        let annotations = tool.annotations.as_ref();
        Some(ToolDetail {
            name: tool.name.to_string(),
            namespaced_name: format!("{}{SEPARATOR}{}", server.namespace, tool.name),
            policy,
            read_only: annotations.and_then(|a| a.read_only_hint).unwrap_or(false),
            description: tool.description.as_deref().map(str::to_string),
            input_schema: serde_json::Value::Object((*tool.input_schema).clone()),
            destructive: annotations.and_then(|a| a.destructive_hint),
            idempotent: annotations.and_then(|a| a.idempotent_hint),
            open_world: annotations.and_then(|a| a.open_world_hint),
        })
    }

    /// Every server and where it is.
    pub fn statuses(&self) -> Vec<ServerStatus> {
        self.slots()
            .iter()
            .map(|slot| {
                let server = &slot.server;
                let mut tools: Vec<ToolStatus> = read(&slot.tools)
                    .iter()
                    .map(|tool| {
                        let policy = server.tools.policy(&tool.name);
                        let annotations = tool.annotations.as_ref();
                        ToolStatus {
                            name: tool.name.to_string(),
                            exposed: policy != ToolPolicy::Deny,
                            policy,
                            read_only: annotations.and_then(|a| a.read_only_hint).unwrap_or(false),
                            description: tool.description.as_deref().map(str::to_string),
                        }
                    })
                    .collect();
                tools.sort_by_key(|tool| !tool.exposed);
                let (target, oauth) = match &server.launch {
                    Launch::Stdio { command, args, .. } => (
                        std::iter::once(command.clone())
                            .chain(args.iter().map(|arg| arg.value.to_string()))
                            .collect::<Vec<_>>()
                            .join(" "),
                        false,
                    ),
                    Launch::Http { url, auth, .. } => {
                        (url.clone(), matches!(auth, Auth::OAuth { .. }))
                    }
                };
                let prompts = &read(&self.0.resolved).secrets;
                let secrets = server
                    .accounts()
                    .into_iter()
                    .filter_map(|account| prompts.get(&account).cloned())
                    .map(SecretNeeded::from)
                    .collect();
                ServerStatus {
                    secrets,
                    team: match &server.from {
                        patchbay_core::manifest::Scope::Team(team) => Some(team.clone()),
                        patchbay_core::manifest::Scope::Me => None,
                    },
                    name: server.name.clone(),
                    namespace: server.namespace.clone(),
                    target,
                    oauth,
                    status: read(&slot.status).clone(),
                    tools,
                }
            })
            .collect()
    }

    /// Starts every enabled server that isn't running, at once, as the app does at launch.
    pub async fn start_all(&self) {
        let starts = self
            .slots()
            .into_iter()
            .filter(|slot| slot.server.enabled)
            .map(|slot| {
                let gateway = self.clone();
                tokio::spawn(async move { gateway.start(&slot.server.name).await })
            })
            .collect::<Vec<_>>();
        for start in starts {
            let _ = start.await;
        }
    }

    /// Populates stand-in tools for `name` in offline tests and UI drives so `start` transitions it to `Running`
    /// once its secrets or OAuth sign-in are present, without spawning subprocesses or reaching the network.
    pub fn seed_stand_in_tools(&self, name: &str, specs: &[(&str, &str, bool)]) {
        let tools: Vec<Tool> = specs
            .iter()
            .filter_map(|(tool_name, desc, read_only)| {
                serde_json::from_value(serde_json::json!({
                    "name": tool_name,
                    "description": desc,
                    "inputSchema": { "type": "object" },
                    "annotations": { "readOnlyHint": read_only }
                }))
                .ok()
            })
            .collect();
        write(&self.0.stand_in_tools).insert(name.to_string(), tools);
    }

    /// Starts `name` if it isn't running, and says where it ended up.
    pub async fn start(&self, name: &str) -> Option<Status> {
        let slot = self.slot(name)?;
        if !slot.server.enabled {
            return Some(Status::Off);
        }
        let mut client = slot.client.lock().await;
        if client.is_some() && *read(&slot.status) == Status::Running {
            return Some(Status::Running);
        }
        let missing = read(&self.0.resolved).missing_secrets(&slot.server, |account| {
            self.0.secrets.get(account).is_some()
        });
        if !missing.is_empty() {
            let status = Status::NeedsSecret {
                secrets: missing.into_iter().map(SecretNeeded::from).collect(),
            };
            slot.set_status(status.clone());
            self.changed();
            return Some(status);
        }
        if matches!(
            &slot.server.launch,
            Launch::Http {
                auth: Auth::OAuth { .. },
                ..
            }
        ) && self.0.secrets.get(&slot.server.oauth_account()).is_none()
        {
            slot.set_status(Status::NeedsSignIn);
            self.changed();
            return Some(Status::NeedsSignIn);
        }
        if let Some(tools) = read(&self.0.stand_in_tools).get(name).cloned() {
            *write(&slot.tools) = tools;
            slot.set_status(Status::Running);
            self.changed();
            return Some(Status::Running);
        }
        slot.set_status(Status::Starting);
        self.changed();
        let status = match downstream::connect(&slot.server, &self.0.secrets).await {
            Ok(connected) => {
                let peer = connected.peer().clone();
                match peer.list_all_tools().await {
                    Ok(tools) => {
                        tracing::info!(server = name, tools = tools.len(), "connected");
                        let (tools, unprefixed) =
                            without_prefix(slot.server.tool_prefix.as_deref(), tools);
                        *write(&slot.tools) = tools;
                        *write(&slot.unprefixed) = unprefixed;
                        *write(&slot.peer) = Some(peer);
                        *client = Some(connected);
                        Status::Running
                    }
                    Err(error) => Status::Failed {
                        reason: format!("it didn't list its tools: {error}"),
                    },
                }
            }
            Err(ConnectError::SignIn) => Status::NeedsSignIn,
            Err(ConnectError::Missing(missing)) => {
                let prompt = read(&self.0.resolved).secrets.get(&missing.0).cloned();
                Status::NeedsSecret {
                    secrets: prompt.into_iter().map(SecretNeeded::from).collect(),
                }
            }
            Err(error) => {
                tracing::warn!(server = name, %error, "couldn't connect");
                Status::Failed {
                    reason: error.to_string(),
                }
            }
        };
        slot.set_status(status.clone());
        self.changed();
        Some(status)
    }

    /// Stops `name` and starts it again.
    pub async fn restart(&self, name: &str) -> Option<Status> {
        self.slot(name)?.stop().await;
        self.start(name).await
    }

    /// Keeps a secret in the Keychain and starts again every server that was waiting for it.
    pub async fn set_secret(&self, account: &str, secret: &str) -> anyhow::Result<()> {
        self.0.secrets.set(account, secret)?;
        let waiting: Vec<String> = self
            .slots()
            .iter()
            .filter(|slot| {
                slot.server
                    .accounts()
                    .iter()
                    .any(|needed| needed == account)
            })
            .map(|slot| slot.server.name.clone())
            .collect();
        for name in waiting {
            self.restart(&name).await;
        }
        Ok(())
    }

    /// Signs in to `name` in the browser (`open` shows the page), then connects to it.
    pub async fn sign_in(&self, name: &str, open: impl FnOnce(&str)) -> anyhow::Result<Status> {
        let slot = self
            .slot(name)
            .ok_or_else(|| anyhow::anyhow!("there's no server called {name}"))?;
        oauth::sign_in(&slot.server, &self.0.secrets, open).await?;
        Ok(self.restart(name).await.unwrap_or(Status::Idle))
    }

    /// Forgets `name`'s sign-in.
    pub async fn sign_out(&self, name: &str) {
        if let Some(slot) = self.slot(name) {
            self.0.secrets.remove(&slot.server.oauth_account());
            slot.stop().await;
            slot.set_status(Status::NeedsSignIn);
            self.changed();
        }
    }
}

impl Slot {
    fn set_status(&self, status: Status) {
        *write(&self.status) = status;
    }

    /// The name the server itself knows `tool` by, with its prefix put back if Patchbay took it off.
    fn downstream_name(&self, tool: &str) -> String {
        match &self.server.tool_prefix {
            Some(prefix) if read(&self.unprefixed).contains(tool) => format!("{prefix}{tool}"),
            _ => tool.to_string(),
        }
    }

    async fn stop(&self) {
        let mut client = self.client.lock().await;
        *write(&self.peer) = None;
        if let Some(client) = client.take() {
            let _ = client.cancel().await;
        }
        if self.server.enabled {
            self.set_status(Status::Idle);
        }
    }
}

/// `tools` with `prefix` taken off the names that start with it, and which those were. A name that would be left
/// empty, or that another tool already has without the prefix, keeps its prefix, so no two tools share a name.
fn without_prefix(prefix: Option<&str>, mut tools: Vec<Tool>) -> (Vec<Tool>, BTreeSet<String>) {
    let mut unprefixed = BTreeSet::new();
    let Some(prefix) = prefix else {
        return (tools, unprefixed);
    };
    let names: BTreeSet<String> = tools.iter().map(|tool| tool.name.to_string()).collect();
    for tool in &mut tools {
        let Some(short) = tool.name.strip_prefix(prefix) else {
            continue;
        };
        if short.is_empty() || names.contains(short) || unprefixed.contains(short) {
            continue;
        }
        let short = short.to_string();
        unprefixed.insert(short.clone());
        tool.name = short.into();
    }
    (tools, unprefixed)
}

/// The gateway's own token, which clients send to reach it, made the first time it's asked for.
pub fn gateway_token(secrets: &dyn Secrets) -> anyhow::Result<String> {
    const ACCOUNT: &str = "gateway/token";
    if let Some(token) = secrets.get(ACCOUNT) {
        return Ok(token);
    }
    let mut bytes = [0u8; 24];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut random| std::io::Read::read_exact(&mut random, &mut bytes))?;
    let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    secrets.set(ACCOUNT, &token)?;
    Ok(token)
}

fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rmcp::model::Tool;

    use super::without_prefix;

    fn named(names: &[&str]) -> Vec<Tool> {
        names
            .iter()
            .map(|name| Tool::new(name.to_string(), "", Arc::new(serde_json::Map::new())))
            .collect()
    }

    fn names(tools: &[Tool]) -> Vec<&str> {
        tools.iter().map(|tool| tool.name.as_ref()).collect()
    }

    #[test]
    fn a_servers_own_prefix_comes_off_its_tools_names() {
        let (tools, unprefixed) = without_prefix(
            Some("Clock_MCP-"),
            named(&["Clock_MCP-now", "Clock_MCP-echo", "other"]),
        );
        assert_eq!(names(&tools), ["now", "echo", "other"]);
        assert_eq!(unprefixed.into_iter().collect::<Vec<_>>(), ["echo", "now"]);
    }

    #[test]
    fn a_name_keeps_its_prefix_rather_than_be_empty_or_taken() {
        let (tools, unprefixed) =
            without_prefix(Some("x-"), named(&["x-", "x-now", "now", "x-a", "x-x-a"]));
        assert_eq!(names(&tools), ["x-", "x-now", "now", "a", "x-x-a"]);
        assert_eq!(unprefixed.into_iter().collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn without_a_prefix_the_tools_are_as_the_server_names_them() {
        let (tools, unprefixed) = without_prefix(None, named(&["Clock_MCP-now"]));
        assert_eq!(names(&tools), ["Clock_MCP-now"]);
        assert!(unprefixed.is_empty());
    }
}
