//! UniFFI exports for the `Servers` place: listing servers, stripped host/command summaries, secrets and OAuth
//! actions, per-tool exposure toggles, the curated service catalog, paste/edit forms, and client server imports.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use patchbay_core::catalog::{Catalog, Category, ServerKind};
use patchbay_core::form::{Reach, ServerFields};
use patchbay_core::import::{self, Found, Kept, Known, Origin as ImportOrigin, Summary};
use patchbay_core::manifest::{
    Manifest, Scope, ServerSpec, ToolFilter, ToolPolicy, ToolsSpec, edit, enabled_beneath,
    is_server_name,
};
use patchbay_core::paste::{self, Pasted};
use patchbay_core::{share, skills, write_atomically};
use patchbay_gateway::{ApprovalDecision, SEPARATOR, ServerStatus, Status};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, Value as TomlValue};

use crate::query::Query;
use crate::{Core, FfiError};

/// Visual status category for a server row and detail header (`docs/visual-design.md` §4.2, §5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ServerVisualState {
    Running,
    Starting,
    Idle,
    NeedsSecret,
    NeedsSignIn,
    Failed,
    Offered,
    Off,
}

/// One secret a server needs or already uses.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SecretFieldView {
    pub account: String,
    pub prompt: String,
    pub help: Option<String>,
}

/// Per-tool policy exposed in the native `Servers` detail UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ToolPolicyView {
    Allow,
    Ask,
    Deny,
}

impl From<ToolPolicy> for ToolPolicyView {
    fn from(policy: ToolPolicy) -> Self {
        match policy {
            ToolPolicy::Allow => ToolPolicyView::Allow,
            ToolPolicy::Ask => ToolPolicyView::Ask,
            ToolPolicy::Deny => ToolPolicyView::Deny,
        }
    }
}

impl From<ToolPolicyView> for ToolPolicy {
    fn from(policy: ToolPolicyView) -> Self {
        match policy {
            ToolPolicyView::Allow => ToolPolicy::Allow,
            ToolPolicyView::Ask => ToolPolicy::Ask,
            ToolPolicyView::Deny => ToolPolicy::Deny,
        }
    }
}

/// One parameter parsed from a tool's JSON input schema.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ToolParameterView {
    pub name: String,
    pub type_label: String,
    pub required: bool,
    pub description: Option<String>,
}

/// One MCP tool row in the native `Servers` detail `Table`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ToolRowView {
    pub name: String,
    pub namespaced_name: String,
    pub read_only: bool,
    pub exposed: bool,
    pub policy: ToolPolicyView,
    pub description: Option<String>,
}

/// Full metadata for one MCP tool, loaded on demand when inspecting it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ToolDetailView {
    pub name: String,
    pub namespaced_name: String,
    pub read_only: bool,
    pub policy: ToolPolicyView,
    pub description: Option<String>,
    pub parameters: Vec<ToolParameterView>,
    pub input_schema_json: String,
    pub destructive: Option<bool>,
    pub idempotent: Option<bool>,
    pub open_world: Option<bool>,
}

/// A tool call waiting for the person to approve or deny it in Patchbay.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PendingApprovalView {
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ApprovalDecisionView {
    AllowOnce,
    AllowForSession,
    Deny,
}

/// Flat view model for one server in the `Servers` master list and detail pane.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ServerRowView {
    pub name: String,
    pub namespace: String,
    pub target: String,
    pub is_remote: bool,
    /// Stripped host (`api.githubcopilot.com`) or clean command (`uvx mcp-server-fetch`) for list row line 2.
    pub summary: String,
    pub state: ServerVisualState,
    pub status_text: String,
    pub failure_reason: Option<String>,
    pub enabled: bool,
    pub offered: bool,
    pub oauth: bool,
    /// Human-readable team name (`Phin Tech`) when the server comes from a team layer.
    pub team: Option<String>,
    /// Team folder slug (`phin-tech`) when the server comes from a team layer.
    pub team_folder: Option<String>,
    pub missing_secrets: Vec<SecretFieldView>,
    pub all_secrets: Vec<SecretFieldView>,
    pub tools: Vec<ToolRowView>,
    pub total_tool_count: u32,
    pub enabled_tool_count: u32,
    pub tools_narrowed_by_filter: bool,
}

/// Secret preview row shown in the `Add Server › Paste Config or URL` live preview.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PastedPreviewSecret {
    pub name: String,
    pub prompt: String,
    pub has_value: bool,
}

/// Server preview row shown in the `Add Server › Paste Config or URL` live preview.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PastedPreviewServer {
    pub name: String,
    pub summary: String,
    pub toml_preview: String,
    pub secrets: Vec<PastedPreviewSecret>,
}

/// Key-value row for command environment variables or HTTP headers in `EditServerSheet`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ServerKeyValueRow {
    pub key: String,
    pub value: String,
}

/// Form values for editing one of the person's own servers.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ServerEditFormView {
    pub name: String,
    pub is_url: bool,
    pub command: String,
    pub args_lines: String,
    pub cwd: String,
    pub url: String,
    pub sign_in: bool,
    pub pairs: Vec<ServerKeyValueRow>,
}

/// Parameter field for a catalog server (`${param:<key>}`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CatalogParamView {
    pub key: String,
    pub label: String,
    pub default_value: String,
    pub placeholder: String,
    pub hint: String,
    pub required: bool,
}

/// Parameter key-value input passed when adding a catalog server.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CatalogParamInput {
    pub key: String,
    pub value: String,
}

/// Paired skills repository offered alongside a catalog service.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CatalogSkillView {
    pub source: String,
    pub skills: Vec<String>,
    pub description: String,
}

/// Category filter pill in the `Add Server › Catalog` tab.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CatalogCategoryView {
    pub id: String,
    pub label: String,
    pub count: u32,
}

/// One catalog server entry flattened for the `Add Server › Catalog` browser.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CatalogServerView {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub service_id: String,
    pub service_name: String,
    pub service_summary: String,
    pub category_id: String,
    pub category_label: String,
    pub badge: String,
    pub already_added: bool,
    pub one_click: bool,
    pub params: Vec<CatalogParamView>,
    pub paired_skills: Vec<CatalogSkillView>,
}

/// One distinct configuration version found for a server across local AI clients.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClientImportVersionView {
    pub index: u32,
    pub target: String,
    pub keys: Vec<String>,
    pub origins_label: String,
}

/// A server discovered in local AI client configs (`Servers › Import from Your Clients…`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClientImportCandidateView {
    pub name: String,
    pub already_in_patchbay: Option<String>,
    pub versions: Vec<ClientImportVersionView>,
}

/// What `gather_client_imports` found across installed client configs.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GatheredClientImportsView {
    pub candidates: Vec<ClientImportCandidateView>,
    pub unreadable: Vec<String>,
}

/// Selection row sent to `apply_client_imports`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClientImportSelection {
    pub name: String,
    pub version_index: u32,
}

#[uniffi::export]
impl Core {
    /// Lists servers matching `filter` (supporting `is:waiting`, `is:running`, `is:failing`, `is:off`, `is:write`,
    /// `is:read`, `server:`, `team:`, and `-excluded` terms).
    pub fn list_servers(&self, filter: String) -> Vec<ServerRowView> {
        let (layers, _) = self.home.layers();
        let team_names = team_display_names(&layers);
        let query = Query::servers(&filter);
        let narrows_tools = query.narrows_tools();

        self.gateway
            .statuses()
            .into_iter()
            .filter(|server| match &server.team {
                Some(folder) if filter.to_ascii_lowercase().contains("team:") => {
                    // Allow matching either `team:phin-tech` or `team:"phin tech"`.
                    if query.keeps_server(server) {
                        true
                    } else if let Some(display) = team_names.get(folder) {
                        let mut aliased = server.clone();
                        aliased.team = Some(display.clone());
                        query.keeps_server(&aliased)
                    } else {
                        false
                    }
                }
                _ => query.keeps_server(server),
            })
            .map(|server| build_server_row(server, &layers, &team_names, &query, narrows_tools))
            .collect()
    }

    /// Turns `name` on or off in the person's `patchbay.toml` (leaving team manifests untouched) and reloads the
    /// gateway.
    pub fn set_server_enabled(&self, name: String, enabled: bool) -> Result<(), FfiError> {
        let (layers, _) = self.home.layers();
        let beneath = enabled_beneath(&layers, &name);
        let current = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
        let updated = edit::set_enabled(&current, &name, enabled, beneath)?;
        write_atomically(&self.home.manifest(), updated.as_bytes())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        self.reload_and_start();
        Ok(())
    }

    /// Saves `secret` in Keychain (or in-memory store during tests/drives) under `account` and restarts every server
    /// waiting for it.
    pub fn save_secret(&self, account: String, secret: String) -> Result<(), FfiError> {
        let trimmed = secret.trim().to_string();
        if trimmed.is_empty() {
            return Err(FfiError::Other("Paste a key before saving.".into()));
        }
        self.runtime
            .block_on(self.gateway.set_secret(&account, &trimmed))
            .map_err(|e| FfiError::Other(format!("{e:#}")))?;
        self.bump_tick();
        Ok(())
    }

    /// Restarts `name`.
    pub fn restart_server(&self, name: String) {
        let _ = self.runtime.block_on(self.gateway.restart(&name));
        self.bump_tick();
    }

    /// Signs in to an OAuth server in the default browser (refused in hidden driven runs so no browser opens).
    pub fn sign_in_server(&self, name: String) -> Result<(), FfiError> {
        if !self.real {
            return Err(FfiError::Other(
                "Browser sign-in is disabled during automated runs.".into(),
            ));
        }
        self.runtime
            .block_on(self.gateway.sign_in(&name, |url| {
                let _ = std::process::Command::new("open").arg(url).status();
            }))
            .map_err(|e| FfiError::Other(format!("{e:#}")))?;
        self.bump_tick();
        Ok(())
    }

    /// Forgets the OAuth token for `name` and transitions it back to `Sign in needed`.
    pub fn sign_out_server(&self, name: String) {
        self.runtime.block_on(self.gateway.sign_out(&name));
        self.bump_tick();
    }

    /// Removes a personal server from `patchbay.toml`, or turns off a team server in `patchbay.toml`.
    pub fn remove_server(&self, name: String) -> Result<String, FfiError> {
        let is_team = self
            .gateway
            .statuses()
            .iter()
            .find(|s| s.name == name)
            .and_then(|s| s.team.as_ref())
            .is_some();
        if is_team {
            self.set_server_enabled(name.clone(), false)?;
            Ok(format!("Turned {name} off"))
        } else {
            let current = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
            let updated = edit::remove(&current, &name)?;
            write_atomically(&self.home.manifest(), updated.as_bytes())
                .map_err(|e| FfiError::Other(e.to_string()))?;
            self.reload_and_start();
            Ok(format!("Removed {name}"))
        }
    }

    /// Enables or disables a single MCP tool on `server_name` in `patchbay.toml`, preserving existing comments and
    /// fields.
    pub fn set_tool_exposed(
        &self,
        server_name: String,
        tool_name: String,
        exposed: bool,
    ) -> Result<(), FfiError> {
        self.set_tool_policy(
            server_name,
            tool_name,
            if exposed {
                ToolPolicyView::Allow
            } else {
                ToolPolicyView::Deny
            },
        )
    }

    /// Sets the policy (`Allow`, `Ask`, or `Deny`) for a single MCP tool on `server_name` in `patchbay.toml`,
    /// preserving existing comments and fields.
    pub fn set_tool_policy(
        &self,
        server_name: String,
        tool_name: String,
        policy: ToolPolicyView,
    ) -> Result<(), FfiError> {
        let (layers, _) = self.home.layers();
        let known_tools: Vec<String> = self
            .gateway
            .statuses()
            .into_iter()
            .find(|s| s.name == server_name)
            .map(|s| s.tools.into_iter().map(|t| t.name).collect())
            .unwrap_or_default();

        let effective = effective_tools_spec(&layers, &server_name);
        let next = updated_tools_spec(effective, &tool_name, policy.into(), &known_tools);
        let team_sets_tools = team_layer_sets_tools(&layers, &server_name);
        let current = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
        let updated =
            write_server_tools_spec(&current, &server_name, Some(&next), team_sets_tools)?;
        write_atomically(&self.home.manifest(), updated.as_bytes())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        self.reload_and_start();
        Ok(())
    }

    /// Loads full metadata and input schema for one tool on `server_name`.
    pub fn tool_detail(&self, server_name: String, tool_name: String) -> Option<ToolDetailView> {
        let detail = self.gateway.tool_detail(&server_name, &tool_name)?;
        let parameters = extract_tool_parameters(&detail.input_schema);
        let input_schema_json =
            serde_json::to_string_pretty(&detail.input_schema).unwrap_or_else(|_| "{}".into());
        Some(ToolDetailView {
            name: detail.name,
            namespaced_name: detail.namespaced_name,
            read_only: detail.read_only,
            policy: detail.policy.into(),
            description: detail.description,
            parameters,
            input_schema_json,
            destructive: detail.destructive,
            idempotent: detail.idempotent,
            open_world: detail.open_world,
        })
    }

    /// Lists tool calls currently waiting for approval in Patchbay.
    pub fn list_pending_approvals(&self) -> Vec<PendingApprovalView> {
        self.gateway
            .pending_approvals()
            .into_iter()
            .map(|item| PendingApprovalView {
                id: item.id,
                server: item.server,
                tool: item.tool,
                namespaced_name: item.namespaced_name,
                description: item.description,
                arguments_json: item.arguments_json,
                read_only: item.read_only,
                destructive: item.destructive,
            })
            .collect()
    }

    /// Resolves a pending tool approval by id.
    pub fn respond_to_approval(&self, id: u64, decision: ApprovalDecisionView) -> bool {
        let mapped = match decision {
            ApprovalDecisionView::AllowOnce => ApprovalDecision::AllowOnce,
            ApprovalDecisionView::AllowForSession => ApprovalDecision::AllowForSession,
            ApprovalDecisionView::Deny => ApprovalDecision::Deny,
        };
        self.gateway.respond_to_approval(id, mapped)
    }

    /// Clears all session-scoped tool approvals so `Ask` tools prompt again.
    pub fn clear_session_tool_approvals(&self) {
        self.gateway.clear_session_approvals();
    }

    /// Re-enables every tool on `server_name` by clearing `allow`/`deny` restrictions in `patchbay.toml`.
    pub fn allow_all_tools(&self, server_name: String) -> Result<(), FfiError> {
        let (layers, _) = self.home.layers();
        let team_sets_tools = team_layer_sets_tools(&layers, &server_name);
        let current = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
        let updated = write_server_tools_spec(&current, &server_name, None, team_sets_tools)?;
        write_atomically(&self.home.manifest(), updated.as_bytes())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        self.reload_and_start();
        Ok(())
    }

    /// Parses pasted JSON, TOML, CLI command (`npx …` / `claude mcp add …`), or URL and returns a live preview without
    /// modifying disk or Keychain.
    pub fn preview_paste_servers(
        &self,
        text: String,
    ) -> Result<Vec<PastedPreviewServer>, FfiError> {
        let parsed = paste::read(&text)?;
        parsed
            .into_iter()
            .map(|pasted| {
                let toml_preview = edit::add("", std::slice::from_ref(&pasted))?;
                let is_remote = pasted.spec.url.is_some();
                let target = spec_target(&pasted.spec);
                let secrets = pasted
                    .secrets
                    .iter()
                    .map(|s| PastedPreviewSecret {
                        name: s.name.clone(),
                        prompt: s
                            .spec
                            .prompt
                            .clone()
                            .unwrap_or_else(|| format!("{}'s {}", pasted.name, s.name)),
                        has_value: s.value.is_some(),
                    })
                    .collect();
                Ok(PastedPreviewServer {
                    name: pasted.name,
                    summary: strip_summary(&target, is_remote),
                    toml_preview: toml_preview.trim().to_string(),
                    secrets,
                })
            })
            .collect()
    }

    /// Adds the pasted servers to `patchbay.toml`, stores any extracted literal keys in `Secrets`, and starts them.
    pub fn add_pasted_servers(
        &self,
        text: String,
        override_single_name: Option<String>,
    ) -> Result<Vec<String>, FfiError> {
        let mut parsed = paste::read(&text)?;
        if parsed.len() == 1
            && let Some(custom) = override_single_name
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        {
            if !is_server_name(&custom) {
                return Err(FfiError::Other(format!(
                    "“{custom}” isn't a valid server name: use lowercase letters, digits, hyphens, and underscores."
                )));
            }
            parsed[0].name = custom;
        }
        self.persist_pasted_servers(&parsed)
    }

    /// Returns the form fields for editing one of the person's own servers.
    pub fn server_edit_form(&self, name: String) -> Result<ServerEditFormView, FfiError> {
        let text = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
        let manifest = Manifest::from_toml(&text)?;
        let spec = manifest
            .servers
            .get(&name)
            .ok_or_else(|| FfiError::Other(format!("{name} isn't in your own patchbay.toml")))?;
        let fields = ServerFields::of(spec);
        let (is_url, command, args_lines, cwd, url, sign_in) = match fields.reach {
            Reach::Command { command, args, cwd } => {
                (false, command, args, cwd, String::new(), false)
            }
            Reach::Url { url, sign_in } => (
                true,
                String::new(),
                String::new(),
                String::new(),
                url,
                sign_in,
            ),
        };
        let pairs = fields
            .pairs
            .into_iter()
            .map(|(key, value)| ServerKeyValueRow { key, value })
            .collect();
        Ok(ServerEditFormView {
            name,
            is_url,
            command,
            args_lines,
            cwd,
            url,
            sign_in,
            pairs,
        })
    }

    /// Saves `form` back into `patchbay.toml` (renaming `original_name` if `form.name` changed), moves any newly typed
    /// literal secret values into `Secrets`, and reloads the gateway.
    pub fn save_server_edit_form(
        &self,
        original_name: String,
        form: ServerEditFormView,
    ) -> Result<String, FfiError> {
        let target_name = form.name.trim().to_string();
        if !is_server_name(&target_name) {
            return Err(FfiError::Other(format!(
                "“{target_name}” isn't a valid server name: use lowercase letters, digits, hyphens, and underscores."
            )));
        }
        let current = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
        let manifest = Manifest::from_toml(&current)?;
        let mut original = manifest
            .servers
            .get(&original_name)
            .cloned()
            .unwrap_or_default();
        // Clear opposing transport fields when switching between Command and URL.
        if form.is_url {
            original.command = None;
            original.args = None;
            original.cwd = None;
            original.env = None;
        } else {
            original.url = None;
            original.headers = None;
            original.auth = None;
            original.transport = None;
        }
        let fields = ServerFields {
            reach: if form.is_url {
                Reach::Url {
                    url: form.url,
                    sign_in: form.sign_in,
                }
            } else {
                Reach::Command {
                    command: form.command,
                    args: form.args_lines,
                    cwd: form.cwd,
                }
            },
            pairs: form.pairs.into_iter().map(|r| (r.key, r.value)).collect(),
        };
        let pasted = fields.server(&target_name, &original)?;
        for secret in &pasted.secrets {
            if let Some(val) = &secret.value {
                self.secrets
                    .set(&Scope::Me.account(&secret.name), val)
                    .map_err(|e| FfiError::Other(format!("{e:#}")))?;
            }
        }
        let base = if target_name != original_name {
            edit::remove(&current, &original_name)?
        } else {
            current
        };
        let updated = edit::add(&base, &[pasted])?;
        write_atomically(&self.home.manifest(), updated.as_bytes())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        self.reload_and_start();
        Ok(target_name)
    }

    /// Standalone TOML block for `name` and any `[secrets]` it references.
    pub fn server_toml_block(&self, name: String) -> Option<String> {
        let text = std::fs::read_to_string(self.home.manifest()).ok()?;
        edit::server_toml(&text, &name)
    }

    /// Reads the person's `patchbay.toml` text (for reversible Undo snapshots).
    pub fn manifest_text(&self) -> String {
        std::fs::read_to_string(self.home.manifest()).unwrap_or_default()
    }

    /// Restores the person's `patchbay.toml` to `text` and reloads the gateway (used by Undo).
    pub fn restore_manifest_text(&self, text: String) -> Result<(), FfiError> {
        write_atomically(&self.home.manifest(), text.as_bytes())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        self.reload_and_start();
        Ok(())
    }

    /// Lists categories in the loaded service catalog with counts.
    pub fn catalog_categories(&self) -> Vec<CatalogCategoryView> {
        let (catalog, _) = Catalog::load(&self.home);
        let total: u32 = catalog
            .services
            .iter()
            .map(|s| s.servers.len() as u32)
            .sum();
        let mut out = vec![CatalogCategoryView {
            id: "all".into(),
            label: "All".into(),
            count: total,
        }];
        for category in Category::ALL {
            let count: u32 = catalog
                .services
                .iter()
                .filter(|s| s.category == category)
                .map(|s| s.servers.len() as u32)
                .sum();
            if count > 0 {
                out.push(CatalogCategoryView {
                    id: category_id(category).into(),
                    label: category.label().into(),
                    count,
                });
            }
        }
        out
    }

    /// Lists catalog servers matching `query` and optional `category_id` (`"all"` or empty for all categories).
    pub fn list_catalog(
        &self,
        query: String,
        category_id_filter: Option<String>,
    ) -> Vec<CatalogServerView> {
        let (catalog, _) = Catalog::load(&self.home);
        let existing: BTreeSet<String> = self
            .gateway
            .statuses()
            .into_iter()
            .map(|s| s.name)
            .collect();
        let category = category_id_filter
            .as_deref()
            .filter(|id| !id.is_empty() && *id != "all")
            .and_then(parse_category);

        let mut rows = Vec::new();
        for service in catalog.filter(&query, category) {
            let paired_skills: Vec<CatalogSkillView> = service
                .skills
                .iter()
                .map(|sk| CatalogSkillView {
                    source: sk.source.clone(),
                    skills: sk.skills.clone(),
                    description: sk.description.clone(),
                })
                .collect();
            for server in &service.servers {
                let badge = match server.kind() {
                    ServerKind::OAuth => "OAuth",
                    ServerKind::Key => "Key",
                    ServerKind::Open => "Open",
                    ServerKind::Local => "Local",
                };
                let params = server
                    .params
                    .iter()
                    .map(|p| CatalogParamView {
                        key: p.key.clone(),
                        label: p.label.clone(),
                        default_value: p.default.clone().unwrap_or_default(),
                        placeholder: p.placeholder.clone().unwrap_or_default(),
                        hint: p.hint.clone().unwrap_or_default(),
                        required: p.required,
                    })
                    .collect();
                rows.push(CatalogServerView {
                    id: server.id.clone(),
                    name: server.name.clone(),
                    summary: server.summary.clone(),
                    service_id: service.id.clone(),
                    service_name: service.name.clone(),
                    service_summary: service.summary.clone(),
                    category_id: category_id(service.category).into(),
                    category_label: service.category.label().into(),
                    badge: badge.into(),
                    already_added: existing.contains(&server.id),
                    one_click: service.is_one_click(),
                    params,
                    paired_skills: paired_skills.clone(),
                });
            }
        }
        rows
    }

    /// Adds a server from the curated catalog to `patchbay.toml` (filling in `params`) and optionally installs its
    /// paired skills when `install_paired_skills` is true.
    pub fn add_catalog_server(
        &self,
        server_id: String,
        params: Vec<CatalogParamInput>,
        install_paired_skills: bool,
    ) -> Result<String, FfiError> {
        let (catalog, _) = Catalog::load(&self.home);
        let (service, server) = catalog
            .server(&server_id)
            .ok_or_else(|| FfiError::Other(format!("Catalog has no server “{server_id}”")))?;
        let map: BTreeMap<String, String> = params.into_iter().map(|p| (p.key, p.value)).collect();
        let pasted = server.to_pasted(&map)?;
        let added_name = pasted.name.clone();
        self.persist_pasted_servers(&[pasted])?;

        if install_paired_skills && self.real && !service.skills.is_empty() {
            let settings = patchbay_core::Settings::load(&self.home.settings());
            let folders = self.skill_folders(&settings);
            let clients: Vec<_> = skills::clients_with_skills()
                .into_iter()
                .filter(|c| c.detected(folders.home()))
                .collect();
            let now = skills::Stamp::now();
            for paired in &service.skills {
                if let Ok(source) = skills::Source::parse(&paired.source, Path::new("."))
                    && let Ok(preview) = skills::Preview::fetch(source)
                {
                    let wanted: Vec<String> = if paired.skills.is_empty() {
                        preview.found.iter().map(|f| f.name.clone()).collect()
                    } else {
                        paired.skills.clone()
                    };
                    if let Ok(chosen) = preview.choose(&wanted) {
                        let _ = skills::install(&folders, &preview, &chosen, &clients, &now);
                    }
                }
            }
            self.bump_tick();
        }
        Ok(added_name)
    }

    /// Imports a shared catalog JSON file into `~/.config/patchbay/catalogs/`.
    pub fn import_catalog_file(&self, path: String) -> Result<String, FfiError> {
        let (filename, count) = Catalog::import_file(&self.home, Path::new(&path))?;
        self.bump_tick();
        Ok(format!("Imported {count} services from {filename}"))
    }

    /// Exports the merged service catalog as pretty-printed JSON.
    pub fn export_catalog_json(&self) -> String {
        let (catalog, _) = Catalog::load(&self.home);
        catalog.export_json(&[])
    }

    /// Gathers unmanaged MCP servers across installed AI client configs (`~/.claude.json`, `.mcp.json`,
    /// `~/.cursor/mcp.json`, `~/.codex/config.toml`, …).
    pub fn gather_client_imports(&self) -> GatheredClientImportsView {
        let known: Vec<Known> = self
            .gateway
            .statuses()
            .into_iter()
            .map(|s| Known {
                name: s.name,
                target: s.target,
            })
            .collect();
        let gathered = import::gather(&self.client_home, &known);
        let candidates = gathered
            .found
            .into_iter()
            .map(|found| build_import_candidate(found, &self.client_home))
            .collect();
        GatheredClientImportsView {
            candidates,
            unreadable: gathered.unreadable,
        }
    }

    /// Imports the selected client servers into `patchbay.toml` (extracting keys into `Secrets`) and optionally removes
    /// them from the original client configs (with automatic `.patchbay-take-over-backup` backups).
    pub fn apply_client_imports(
        &self,
        selections: Vec<ClientImportSelection>,
        remove_from_clients: bool,
    ) -> Result<String, FfiError> {
        if selections.is_empty() {
            return Err(FfiError::Other(
                "Select at least one server to import.".into(),
            ));
        }
        let known: Vec<Known> = self
            .gateway
            .statuses()
            .into_iter()
            .map(|s| Known {
                name: s.name,
                target: s.target,
            })
            .collect();
        let gathered = import::gather(&self.client_home, &known);
        let mut chosen: Vec<(&Found, usize)> = Vec::new();
        let mut to_remove: Vec<(ImportOrigin, String)> = Vec::new();

        for sel in &selections {
            if let Some(found) = gathered.found.iter().find(|f| f.name == sel.name) {
                let idx = (sel.version_index as usize).min(found.versions.len().saturating_sub(1));
                if let Some(ver) = found.versions.get(idx) {
                    if found.patchbay_has.is_none() {
                        chosen.push((found, idx));
                    }
                    if remove_from_clients {
                        for origin in &ver.origins {
                            to_remove.push((origin.clone(), found.name.clone()));
                        }
                    }
                }
            }
        }

        let mut added_count = 0usize;
        if !chosen.is_empty() {
            let block = import::pasted(&chosen);
            let parsed = paste::read(&block)?;
            added_count = self.persist_pasted_servers(&parsed)?.len();
        }

        if remove_from_clients && !to_remove.is_empty() {
            let backups = self.home.root().join("backups");
            let _ = std::fs::create_dir_all(&backups);
            let failures = import::take_out(&self.client_home, &backups, &to_remove);
            if !failures.is_empty() {
                let (_, first_err) = &failures[0];
                return Err(FfiError::Other(first_err.to_string()));
            }
        }

        self.reload_and_start();
        Ok(match (added_count, remove_from_clients) {
            (n, true) => format!("Imported {n} servers and cleaned up client configs"),
            (n, false) => format!("Imported {n} servers"),
        })
    }

    /// Exports selected personal servers as a shareable `patchbay.toml` with secret values stripped to `[secrets.*]`
    /// descriptions.
    pub fn export_servers_toml(
        &self,
        names: Vec<String>,
        team_name: Option<String>,
    ) -> Result<String, FfiError> {
        let text = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
        Ok(share::export(&text, &names, team_name.as_deref())?)
    }
}

impl Core {
    pub(crate) fn reload_and_start(&self) {
        self.runtime.block_on(async {
            self.gateway.reload().await;
            self.gateway.start_all().await;
        });
        self.bump_tick();
    }

    fn persist_pasted_servers(&self, servers: &[Pasted]) -> Result<Vec<String>, FfiError> {
        for server in servers {
            for secret in &server.secrets {
                if let Some(value) = &secret.value {
                    self.secrets
                        .set(&Scope::Me.account(&secret.name), value)
                        .map_err(|e| FfiError::Other(format!("{e:#}")))?;
                }
            }
        }
        let current = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
        let updated = edit::add(&current, servers)?;
        write_atomically(&self.home.manifest(), updated.as_bytes())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        self.reload_and_start();
        Ok(servers.iter().map(|s| s.name.clone()).collect())
    }
}

fn team_display_names(layers: &[patchbay_core::manifest::Layer]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for layer in layers {
        if let Scope::Team(folder) = &layer.scope {
            let display = layer
                .manifest
                .team
                .as_ref()
                .map(|t| t.name.clone())
                .unwrap_or_else(|| folder.clone());
            map.insert(folder.clone(), display);
        }
    }
    map
}

fn build_server_row(
    server: ServerStatus,
    layers: &[patchbay_core::manifest::Layer],
    team_names: &BTreeMap<String, String>,
    query: &Query,
    narrows_tools: bool,
) -> ServerRowView {
    let is_remote = server.target.starts_with("https://") || server.target.starts_with("http://");
    let beneath_enabled = enabled_beneath(layers, &server.name);
    let is_off = matches!(server.status, Status::Off);
    let offered = is_off && server.team.is_some() && !beneath_enabled;

    let (state, status_text, failure_reason, missing_secrets) = match &server.status {
        Status::Running => (
            ServerVisualState::Running,
            "Running".into(),
            None,
            Vec::new(),
        ),
        Status::Starting => (
            ServerVisualState::Starting,
            "Starting…".into(),
            None,
            Vec::new(),
        ),
        Status::Idle => (ServerVisualState::Idle, "Idle".into(), None, Vec::new()),
        Status::NeedsSecret { secrets } => (
            ServerVisualState::NeedsSecret,
            "Needs a secret".into(),
            None,
            secrets
                .iter()
                .map(|s| SecretFieldView {
                    account: s.account.clone(),
                    prompt: s.prompt.clone(),
                    help: s.help.clone(),
                })
                .collect(),
        ),
        Status::NeedsSignIn => (
            ServerVisualState::NeedsSignIn,
            "Sign in needed".into(),
            None,
            Vec::new(),
        ),
        Status::Failed { reason } => (
            ServerVisualState::Failed,
            "Failed".into(),
            Some(reason.clone()),
            Vec::new(),
        ),
        Status::Off if offered => (
            ServerVisualState::Offered,
            "Offered".into(),
            None,
            Vec::new(),
        ),
        Status::Off => (ServerVisualState::Off, "Off".into(), None, Vec::new()),
    };

    let all_secrets = server
        .secrets
        .iter()
        .map(|s| SecretFieldView {
            account: s.account.clone(),
            prompt: s.prompt.clone(),
            help: s.help.clone(),
        })
        .collect();

    let total_tool_count = server.tools.len() as u32;
    let enabled_tool_count = server.tools.iter().filter(|t| t.exposed).count() as u32;
    let namespace = server.namespace.clone();
    let tools: Vec<ToolRowView> = server
        .tools
        .into_iter()
        .filter(|tool| !narrows_tools || query.keeps_tool(tool))
        .map(|tool| ToolRowView {
            namespaced_name: format!("{namespace}{SEPARATOR}{}", tool.name),
            name: tool.name,
            read_only: tool.read_only,
            exposed: tool.exposed,
            policy: tool.policy.into(),
            description: tool.description,
        })
        .collect();

    let team_folder = server.team.clone();
    let team_display = team_folder
        .as_ref()
        .map(|f| team_names.get(f).cloned().unwrap_or_else(|| f.clone()));

    let summary = if offered {
        match &team_display {
            Some(team) => format!("Offered by {team}"),
            None => strip_summary(&server.target, is_remote),
        }
    } else {
        strip_summary(&server.target, is_remote)
    };

    ServerRowView {
        name: server.name,
        namespace,
        target: server.target,
        is_remote,
        summary,
        state,
        status_text,
        failure_reason,
        enabled: !is_off,
        offered,
        oauth: server.oauth,
        team: team_display,
        team_folder,
        missing_secrets,
        all_secrets,
        tools,
        total_tool_count,
        enabled_tool_count,
        tools_narrowed_by_filter: narrows_tools,
    }
}

/// Strips `https://`, `http://`, and trailing `/mcp` or `/` from remote URLs, or `-y` / `--yes` boilerplate from
/// `npx` commands (`docs/visual-design.md` §5.3).
pub fn strip_summary(target: &str, is_remote: bool) -> String {
    let trimmed = target.trim();
    if is_remote {
        let without_scheme = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .unwrap_or(trimmed)
            .trim_end_matches('/');
        let without_mcp = without_scheme
            .strip_suffix("/mcp")
            .unwrap_or(without_scheme)
            .trim_end_matches('/');
        without_mcp.to_string()
    } else {
        let mut parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.first().copied() == Some("npx")
            && parts
                .get(1)
                .is_some_and(|arg| *arg == "-y" || *arg == "--yes")
        {
            parts.remove(1);
        }
        parts.join(" ")
    }
}

fn spec_target(spec: &ServerSpec) -> String {
    if let Some(url) = &spec.url {
        return url.clone();
    }
    std::iter::once(spec.command.clone().unwrap_or_default())
        .chain(spec.args.iter().flatten().cloned())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn effective_tools_spec(layers: &[patchbay_core::manifest::Layer], server_name: &str) -> ToolsSpec {
    layers
        .iter()
        .rev()
        .find_map(|layer| layer.manifest.servers.get(server_name)?.tools.clone())
        .unwrap_or_default()
}

fn team_layer_sets_tools(layers: &[patchbay_core::manifest::Layer], server_name: &str) -> bool {
    layers
        .iter()
        .filter(|layer| layer.scope != Scope::Me)
        .any(|layer| {
            layer
                .manifest
                .servers
                .get(server_name)
                .and_then(|s| s.tools.as_ref())
                .is_some()
        })
}

fn extract_tool_parameters(schema: &serde_json::Value) -> Vec<ToolParameterView> {
    let required: BTreeSet<&str> = schema
        .get("required")
        .and_then(serde_json::Value::as_array)
        .map(|items| items.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let Some(properties) = schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
    else {
        return Vec::new();
    };
    let mut params: Vec<ToolParameterView> = properties
        .iter()
        .map(|(name, prop)| {
            let type_label = match prop.get("type") {
                Some(serde_json::Value::String(t)) => t.clone(),
                Some(serde_json::Value::Array(arr)) => arr
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" | "),
                _ => "any".into(),
            };
            let description = prop
                .get("description")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string);
            ToolParameterView {
                name: name.clone(),
                type_label,
                required: required.contains(name.as_str()),
                description,
            }
        })
        .collect();
    params.sort_by(|a, b| {
        b.required
            .cmp(&a.required)
            .then_with(|| a.name.cmp(&b.name))
    });
    params
}

fn remove_matching_patterns(
    patterns: &[String],
    tool_name: &str,
    known_tools: &[String],
) -> Vec<String> {
    let mut next = Vec::new();
    for pattern in patterns {
        let single = ToolFilter::new(&ToolsSpec {
            allow: None,
            ask: Vec::new(),
            deny: vec![pattern.clone()],
        });
        if !single.allows(tool_name) {
            if pattern.contains('*') {
                for known in known_tools {
                    if known != tool_name && !single.allows(known) && !next.contains(known) {
                        next.push(known.clone());
                    }
                }
            }
        } else {
            next.push(pattern.clone());
        }
    }
    next
}

fn updated_tools_spec(
    mut spec: ToolsSpec,
    tool_name: &str,
    policy: ToolPolicy,
    known_tools: &[String],
) -> ToolsSpec {
    match policy {
        ToolPolicy::Allow => {
            spec.deny = remove_matching_patterns(&spec.deny, tool_name, known_tools);
            spec.ask = remove_matching_patterns(&spec.ask, tool_name, known_tools);
            if let Some(allow) = &mut spec.allow {
                let allow_filter = ToolFilter::new(&ToolsSpec {
                    allow: Some(allow.clone()),
                    ask: Vec::new(),
                    deny: Vec::new(),
                });
                if !allow_filter.allows(tool_name) {
                    allow.push(tool_name.to_string());
                }
            }
        }
        ToolPolicy::Ask => {
            spec.deny = remove_matching_patterns(&spec.deny, tool_name, known_tools);
            if let Some(allow) = &mut spec.allow {
                let allow_filter = ToolFilter::new(&ToolsSpec {
                    allow: Some(allow.clone()),
                    ask: Vec::new(),
                    deny: Vec::new(),
                });
                if !allow_filter.allows(tool_name) {
                    allow.push(tool_name.to_string());
                }
            }
            let ask_filter = ToolFilter::new(&ToolsSpec {
                allow: None,
                ask: spec.ask.clone(),
                deny: Vec::new(),
            });
            if ask_filter.policy(tool_name) != ToolPolicy::Ask {
                spec.ask.push(tool_name.to_string());
            }
        }
        ToolPolicy::Deny => {
            spec.ask = remove_matching_patterns(&spec.ask, tool_name, known_tools);
            if !spec.deny.iter().any(|d| d == tool_name) {
                spec.deny.push(tool_name.to_string());
            }
        }
    }
    spec
}

fn write_server_tools_spec(
    manifest_text: &str,
    server_name: &str,
    spec: Option<&ToolsSpec>,
    team_sets_tools: bool,
) -> Result<String, FfiError> {
    let mut doc = manifest_text
        .parse::<DocumentMut>()
        .map_err(|e| FfiError::Other(e.to_string()))?;
    let servers = doc
        .entry("servers")
        .or_insert_with(|| {
            let mut t = Table::new();
            t.set_implicit(true);
            Item::Table(t)
        })
        .as_table_mut()
        .ok_or_else(|| FfiError::Other("`servers` isn't a table".into()))?;

    let is_unrestricted =
        spec.is_none_or(|s| s.allow.is_none() && s.ask.is_empty() && s.deny.is_empty());

    if is_unrestricted && !team_sets_tools {
        if let Some(server_table) = servers.get_mut(server_name).and_then(Item::as_table_mut) {
            server_table.remove("tools");
            if server_table.is_empty() {
                servers.remove(server_name);
            }
        }
        return Ok(doc.to_string());
    }

    let server_table = servers
        .entry(server_name)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| FfiError::Other(format!("`servers.{server_name}` isn't a table")))?;

    let mut inline = InlineTable::new();
    if let Some(spec) = spec {
        if let Some(allow) = &spec.allow {
            let mut arr = Array::new();
            for item in allow {
                arr.push(item.as_str());
            }
            inline.insert("allow", TomlValue::Array(arr));
        }
        if !spec.ask.is_empty() {
            let mut arr = Array::new();
            for item in &spec.ask {
                arr.push(item.as_str());
            }
            inline.insert("ask", TomlValue::Array(arr));
        }
        if !spec.deny.is_empty() {
            let mut arr = Array::new();
            for item in &spec.deny {
                arr.push(item.as_str());
            }
            inline.insert("deny", TomlValue::Array(arr));
        }
    }
    server_table.insert("tools", Item::Value(TomlValue::InlineTable(inline)));
    Ok(doc.to_string())
}

fn build_import_candidate(found: Found, client_home: &Path) -> ClientImportCandidateView {
    let versions = found
        .versions
        .iter()
        .enumerate()
        .map(|(index, version)| {
            let summary = Summary::of(&version.server);
            let origins_label = version
                .origins
                .iter()
                .map(|origin| match &origin.kept {
                    Kept::User => origin.client.name().to_string(),
                    Kept::InProject(dir) => {
                        let short = dir
                            .strip_prefix(client_home)
                            .map(|p| format!("~/{}", p.display()))
                            .unwrap_or_else(|_| dir.display().to_string());
                        format!("{} ({short})", origin.client.name())
                    }
                    Kept::ProjectFile(dir) => {
                        let short = dir
                            .strip_prefix(client_home)
                            .map(|p| format!("~/{}/.mcp.json", p.display()))
                            .unwrap_or_else(|_| format!("{}/.mcp.json", dir.display()));
                        format!("{} ({short})", origin.client.name())
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            ClientImportVersionView {
                index: index as u32,
                target: summary.target,
                keys: summary.keys,
                origins_label,
            }
        })
        .collect();

    ClientImportCandidateView {
        name: found.name,
        already_in_patchbay: found.patchbay_has,
        versions,
    }
}

fn category_id(category: Category) -> &'static str {
    match category {
        Category::Cloud => "cloud",
        Category::Code => "code",
        Category::Observability => "observability",
        Category::Databases => "databases",
        Category::Docs => "docs",
        Category::Productivity => "productivity",
        Category::Browser => "browser",
    }
}

fn parse_category(id: &str) -> Option<Category> {
    Some(match id {
        "cloud" => Category::Cloud,
        "code" => Category::Code,
        "observability" => Category::Observability,
        "databases" => Category::Databases,
        "docs" => Category::Docs,
        "productivity" => Category::Productivity,
        "browser" => Category::Browser,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_strip_https_trailing_mcp_and_npx_yes_flags() {
        assert_eq!(
            strip_summary("https://api.githubcopilot.com/mcp/", true),
            "api.githubcopilot.com"
        );
        assert_eq!(
            strip_summary("https://mcp.linear.app/mcp", true),
            "mcp.linear.app"
        );
        assert_eq!(
            strip_summary("npx -y @brave/brave-search-mcp-server@1.2.0", false),
            "npx @brave/brave-search-mcp-server@1.2.0"
        );
        assert_eq!(
            strip_summary("uvx mcp-server-fetch", false),
            "uvx mcp-server-fetch"
        );
    }

    #[test]
    fn pasting_a_server_extracts_secrets_into_memory_and_toggles_individual_tools() {
        let core = Core::in_memory();
        core.gateway.seed_stand_in_tools(
            "github",
            &[
                ("create_issue", "Create an issue", false),
                ("list_issues", "List issues", true),
                ("delete_repo", "Delete a repo", false),
            ],
        );

        let pasted_json = r#"{"mcpServers": {"github": {"url": "https://api.githubcopilot.com/mcp/", "headers": {"Authorization": "Bearer <YOUR_GITHUB_TOKEN>"}}}}"#;
        let preview = core.preview_paste_servers(pasted_json.into()).unwrap();
        assert_eq!(preview.len(), 1);
        assert_eq!(preview[0].name, "github");
        assert_eq!(preview[0].summary, "api.githubcopilot.com");
        assert_eq!(preview[0].secrets.len(), 1);
        assert!(!preview[0].secrets[0].has_value);

        core.add_pasted_servers(pasted_json.into(), None).unwrap();
        let waiting = core.list_servers("is:waiting".into());
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].state, ServerVisualState::NeedsSecret);
        let account = waiting[0].missing_secrets[0].account.clone();

        // Saving the secret in memory transitions github immediately to Running with its 3 tools.
        core.save_secret(account, "ghp_secret_in_memory_123".into())
            .unwrap();
        let rows = core.list_servers(String::new());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].state, ServerVisualState::Running);
        assert!(rows[0].missing_secrets.is_empty());
        assert_eq!(rows[0].enabled_tool_count, 3);
        assert_eq!(rows[0].total_tool_count, 3);

        // Denying delete_repo lowers enabled count to 2 of 3; `is:write is:off` finds it.
        core.set_tool_exposed("github".into(), "delete_repo".into(), false)
            .unwrap();
        let after_deny = core.list_servers(String::new());
        assert_eq!(after_deny[0].enabled_tool_count, 2);
        let write_off = core.list_servers("is:write is:off".into());
        assert_eq!(write_off.len(), 1);
        assert_eq!(write_off[0].tools.len(), 1);
        assert_eq!(write_off[0].tools[0].name, "delete_repo");

        // Allow All restores 3 of 3 and cleans out `[servers.github].tools`.
        core.allow_all_tools("github".into()).unwrap();
        let restored = core.list_servers(String::new());
        assert_eq!(restored[0].enabled_tool_count, 3);
    }

    #[test]
    fn catalog_lists_builtin_services_and_adds_one_click_server() {
        let core = Core::in_memory();
        let categories = core.catalog_categories();
        assert!(categories.len() >= 4);
        let linear = core
            .list_catalog("linear".into(), None)
            .into_iter()
            .find(|s| s.id == "linear")
            .expect("built-in catalog includes linear");
        assert_eq!(linear.badge, "OAuth");
        assert!(!linear.already_added);

        let added = core
            .add_catalog_server("linear".into(), Vec::new(), false)
            .unwrap();
        assert_eq!(added, "linear");
        let again = core
            .list_catalog("linear".into(), None)
            .into_iter()
            .find(|s| s.id == "linear")
            .unwrap();
        assert!(again.already_added);
    }
}
