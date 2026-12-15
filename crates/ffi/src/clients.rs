//! UniFFI exports for the `Clients` place: client detection, gateway connection/disconnection, profile and
//! custom server selection, 3-stop endpoint layout (`Single Entry` | `Per Server` | `Compact`), and Take Over of
//! unmanaged MCP servers.

use patchbay_core::clients::{Choice, Choices, Client, Layout, Reach, bridge_env};
use patchbay_core::manifest::{Scope, edit};
use patchbay_core::{paste, write_atomically};
use patchbay_gateway::{GatewayFile, client_entries, gateway_token};

use crate::query::Query;
use crate::{Core, FfiError};

/// How a client reaches the local Patchbay gateway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ClientReachKind {
    Http,
    Bridge,
}

/// How the gateway's tools are exposed inside a client's config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ClientLayoutMode {
    OneEntry,
    PerServer,
    Compact,
}

/// Whether a client uses the default profile, a named profile, or its own per-client custom server list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ClientProfileMode {
    Default,
    Named,
    Custom,
}

/// Named profile option shown in the `Clients` detail `Servers` pop-up picker.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProfileOptionView {
    pub name: String,
    pub servers: Vec<String>,
}

/// Flat view model for one AI client in the `Clients` master list and detail form.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClientRowView {
    pub slug: String,
    pub name: String,
    pub detected: bool,
    pub connected: bool,
    pub reach_kind: ClientReachKind,
    pub reach_label: String,
    pub config_path: String,
    pub raw_config_path: String,
    pub profile_mode: ClientProfileMode,
    pub profile_name: String,
    pub custom_servers: Vec<String>,
    pub layout: ClientLayoutMode,
    pub unmanaged_servers: Vec<String>,
    pub entries_preview: Vec<String>,
}

/// Full `Clients` place payload: filtered clients, named profiles, and enabled server names.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClientsSnapshotView {
    pub clients: Vec<ClientRowView>,
    pub profiles: Vec<ProfileOptionView>,
    pub available_servers: Vec<String>,
}

#[uniffi::export]
impl Core {
    /// Lists all AI clients matching `filter`, grouped in SwiftUI into `Installed` and `Not Found on This Mac`.
    pub fn list_clients(&self, filter: String) -> ClientsSnapshotView {
        let query = Query::plain(&filter);
        let choices = Choices::load(&self.home);
        let profiles_map = self.gateway.profiles();
        let enabled_servers: Vec<String> = self
            .gateway
            .statuses()
            .into_iter()
            .filter(|s| !matches!(s.status, patchbay_gateway::Status::Off))
            .map(|s| s.name)
            .collect();

        let profiles: Vec<ProfileOptionView> = profiles_map
            .iter()
            .filter(|(name, _)| {
                *name != "default" && !Client::ALL.iter().any(|c| c.slug() == *name)
            })
            .map(|(name, servers)| ProfileOptionView {
                name: name.clone(),
                servers: servers.clone(),
            })
            .collect();

        let clients = Client::ALL
            .into_iter()
            .filter(|client| query.matches(&[client.name(), client.slug()]))
            .map(|client| {
                let detected = client.detected(&self.client_home);
                let connected = client.connected(&self.client_home);
                let choice = choices.get(client);
                let raw_path = client.config_path(&self.client_home);
                let config_path = self.tilde_path(&raw_path);
                let own = client.own_servers(&self.client_home);
                let unmanaged_servers: Vec<String> =
                    own.into_iter().map(|(name, _)| name).collect();
                let entries_preview = client.entries_in(&self.client_home);

                let (profile_mode, custom_servers) = if choice.profile == client.slug() {
                    (
                        ClientProfileMode::Custom,
                        profiles_map.get(client.slug()).cloned().unwrap_or_default(),
                    )
                } else if choice.profile == "default" {
                    (ClientProfileMode::Default, Vec::new())
                } else {
                    (ClientProfileMode::Named, Vec::new())
                };

                let reach_kind = match client.reach() {
                    Reach::Http => ClientReachKind::Http,
                    Reach::Bridge => ClientReachKind::Bridge,
                };
                let reach_label = match client.reach() {
                    Reach::Http => "HTTP endpoint",
                    Reach::Bridge => "Local bridge",
                }
                .to_string();

                ClientRowView {
                    slug: client.slug().to_string(),
                    name: client.name().to_string(),
                    detected,
                    connected,
                    reach_kind,
                    reach_label,
                    config_path,
                    raw_config_path: raw_path.display().to_string(),
                    profile_mode,
                    profile_name: choice.profile,
                    custom_servers,
                    layout: match choice.layout {
                        Layout::OneEntry => ClientLayoutMode::OneEntry,
                        Layout::PerServer => ClientLayoutMode::PerServer,
                        Layout::Compact => ClientLayoutMode::Compact,
                    },
                    unmanaged_servers,
                    entries_preview,
                }
            })
            .collect();

        ClientsSnapshotView {
            clients,
            profiles,
            available_servers: enabled_servers,
        }
    }

    /// Connects `slug` to the local gateway using its saved `Choice`.
    pub fn connect_client(&self, slug: String) -> Result<(), FfiError> {
        let client = Client::from_slug(&slug)
            .ok_or_else(|| FfiError::Other(format!("Unknown client “{slug}”")))?;
        let choices = Choices::load(&self.home);
        let choice = choices.get(client);
        self.write_client_entries(client, &choice)?;
        self.bump_tick();
        Ok(())
    }

    /// Disconnects `slug` from the local gateway, leaving any of the client's own servers untouched.
    pub fn disconnect_client(&self, slug: String) -> Result<(), FfiError> {
        let client = Client::from_slug(&slug)
            .ok_or_else(|| FfiError::Other(format!("Unknown client “{slug}”")))?;
        client.disconnect(&self.client_home)?;
        self.bump_tick();
        Ok(())
    }

    /// Sets `slug`'s profile (`"default"` or a named profile) and rewrites its config if currently connected.
    pub fn set_client_profile(&self, slug: String, profile_name: String) -> Result<(), FfiError> {
        let client = Client::from_slug(&slug)
            .ok_or_else(|| FfiError::Other(format!("Unknown client “{slug}”")))?;
        let mut choices = Choices::load(&self.home);
        let mut choice = choices.get(client);
        choice.profile = profile_name;
        choices.set(client, choice.clone());
        choices
            .save(&self.home)
            .map_err(|e| FfiError::Other(e.to_string()))?;

        // Remove any old per-client custom profile table if switching away from custom.
        if choice.profile != client.slug() {
            let current = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
            if let Ok(cleaned) = edit::remove_profile(&current, client.slug())
                && cleaned != current
            {
                write_atomically(&self.home.manifest(), cleaned.as_bytes())
                    .map_err(|e| FfiError::Other(e.to_string()))?;
                self.runtime.block_on(self.gateway.reload());
            }
        }

        if client.connected(&self.client_home) {
            self.write_client_entries(client, &choice)?;
        }
        self.bump_tick();
        Ok(())
    }

    /// Sets a custom per-client server selection (`[profiles.<slug>]` in `patchbay.toml`) and rewrites its config if
    /// connected.
    pub fn set_client_custom_servers(
        &self,
        slug: String,
        servers: Vec<String>,
    ) -> Result<(), FfiError> {
        let client = Client::from_slug(&slug)
            .ok_or_else(|| FfiError::Other(format!("Unknown client “{slug}”")))?;
        let current = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
        let updated = edit::set_profile(&current, client.slug(), &servers)?;
        write_atomically(&self.home.manifest(), updated.as_bytes())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        self.runtime.block_on(self.gateway.reload());

        let mut choices = Choices::load(&self.home);
        let mut choice = choices.get(client);
        choice.profile = client.slug().to_string();
        choices.set(client, choice.clone());
        choices
            .save(&self.home)
            .map_err(|e| FfiError::Other(e.to_string()))?;

        if client.connected(&self.client_home) {
            self.write_client_entries(client, &choice)?;
        }
        self.bump_tick();
        Ok(())
    }

    /// Changes `slug`'s endpoint layout (`OneEntry` | `PerServer` | `Compact`) and rewrites its config if connected.
    pub fn set_client_layout(
        &self,
        slug: String,
        layout: ClientLayoutMode,
    ) -> Result<(), FfiError> {
        let client = Client::from_slug(&slug)
            .ok_or_else(|| FfiError::Other(format!("Unknown client “{slug}”")))?;
        let mut choices = Choices::load(&self.home);
        let mut choice = choices.get(client);
        choice.layout = match layout {
            ClientLayoutMode::OneEntry => Layout::OneEntry,
            ClientLayoutMode::PerServer => Layout::PerServer,
            ClientLayoutMode::Compact => Layout::Compact,
        };
        choices.set(client, choice.clone());
        choices
            .save(&self.home)
            .map_err(|e| FfiError::Other(e.to_string()))?;
        if client.connected(&self.client_home) {
            self.write_client_entries(client, &choice)?;
        }
        self.bump_tick();
        Ok(())
    }

    /// Takes over all unmanaged servers in `slug`'s config into `patchbay.toml` + `Secrets`, backs up and removes them
    /// from `slug`'s config, and keeps `slug` connected to the gateway.
    pub fn take_over_client_servers(&self, slug: String) -> Result<String, FfiError> {
        let client = Client::from_slug(&slug)
            .ok_or_else(|| FfiError::Other(format!("Unknown client “{slug}”")))?;
        let kept: Vec<String> = self
            .gateway
            .statuses()
            .into_iter()
            .map(|s| s.name)
            .collect();
        let Some(own) = client.own_servers_pasted(&self.client_home, &kept) else {
            return Ok(format!("{} has no unmanaged servers left", client.name()));
        };

        let mut moved = 0usize;
        if !own.names.is_empty() && !own.pasted.trim().is_empty() {
            let parsed = paste::read(&own.pasted)?;
            for server in &parsed {
                for secret in &server.secrets {
                    if let Some(value) = &secret.value {
                        self.secrets
                            .set(&Scope::Me.account(&secret.name), value)
                            .map_err(|e| FfiError::Other(format!("{e:#}")))?;
                    }
                }
            }
            let current = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
            let updated = edit::add(&current, &parsed)?;
            write_atomically(&self.home.manifest(), updated.as_bytes())
                .map_err(|e| FfiError::Other(e.to_string()))?;
            moved = parsed.len();
        }

        let all_own: Vec<String> = own.names.iter().chain(own.left.iter()).cloned().collect();
        client.remove_own(&self.client_home, &all_own)?;

        let mut choices = Choices::load(&self.home);
        let mut choice = choices.get(client);
        choice.offered_take_over = true;
        choices.set(client, choice.clone());
        let _ = choices.save(&self.home);

        self.reload_and_start();
        if client.connected(&self.client_home) {
            self.write_client_entries(client, &choice)?;
        }
        Ok(format!(
            "Moved {moved} servers from {} into Patchbay",
            client.name()
        ))
    }
}

impl Core {
    pub(crate) fn write_client_entries(
        &self,
        client: Client,
        choice: &Choice,
    ) -> Result<(), FfiError> {
        let port = match &self.listening {
            Ok(addr) => addr.port(),
            Err(_) => patchbay_core::port(),
        };
        let file = GatewayFile {
            port,
            pid: std::process::id(),
        };
        let token =
            gateway_token(self.secrets.as_ref()).map_err(|e| FfiError::Other(format!("{e:#}")))?;
        let profiles = self.gateway.profiles();
        let servers = profiles
            .get(&choice.profile)
            .cloned()
            .or_else(|| profiles.get("default").cloned())
            .unwrap_or_default();
        let binary = std::env::current_exe()
            .unwrap_or_else(|_| std::path::PathBuf::from("/usr/local/bin/patchbay"));
        let env = bridge_env();
        let entries = client_entries(choice, &servers, &file, &token, &binary, &env);
        client.connect(&self.client_home, &entries)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_connect_change_layout_and_take_over_servers_in_memory() {
        let core = Core::in_memory();
        let codex_dir = core.client_home.join(".codex");
        std::fs::create_dir_all(&codex_dir).unwrap();
        std::fs::write(
            codex_dir.join("config.toml"),
            "[mcp_servers.sentry]\nurl = \"https://mcp.sentry.dev/mcp\"\n",
        )
        .unwrap();

        let snap = core.list_clients(String::new());
        let codex = snap.clients.iter().find(|c| c.slug == "codex").unwrap();
        assert!(codex.detected);
        assert!(!codex.connected);
        assert_eq!(codex.unmanaged_servers, vec!["sentry"]);

        core.connect_client("codex".into()).unwrap();
        core.set_client_layout("codex".into(), ClientLayoutMode::Compact)
            .unwrap();
        let msg = core.take_over_client_servers("codex".into()).unwrap();
        assert!(msg.contains("Moved 1 servers"));

        let after = core.list_clients(String::new());
        let codex_after = after.clients.iter().find(|c| c.slug == "codex").unwrap();
        assert!(codex_after.connected);
        assert_eq!(codex_after.layout, ClientLayoutMode::Compact);
        assert!(codex_after.unmanaged_servers.is_empty());
        assert!(
            core.list_servers(String::new())
                .iter()
                .any(|s| s.name == "sentry")
        );
    }
}
