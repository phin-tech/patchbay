//! UniFFI exports for the `Patch Bay` studio rack (`PatchBayView`) and Verlet catenary cable physics
//! (`patchbay_core::strand::Strand`).

use std::sync::{Arc, Mutex};

use patchbay_core::clients::{Choices, Client, Layout};
use patchbay_core::manifest::edit;
use patchbay_core::skills::{self, Approvals, Reach as SkillReach};
use patchbay_core::strand::{Point, STEP, Strand};
use patchbay_core::{Settings, write_atomically};
use patchbay_gateway::Status;

use crate::clients::ClientLayoutMode;
use crate::servers::{ServerVisualState, strip_summary};
use crate::{Core, FfiError};

/// 2D point on the Patch Bay canvas.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct StrandPoint {
    pub x: f32,
    pub y: f32,
}

/// Live Verlet catenary cable simulation backed by `patchbay_core::strand::Strand`.
#[derive(uniffi::Object)]
pub struct StrandSimulation {
    strand: Mutex<Strand>,
}

#[uniffi::export]
impl StrandSimulation {
    #[uniffi::constructor]
    pub fn new(from_x: f32, from_y: f32, to_x: f32, to_y: f32, settled: bool) -> Arc<Self> {
        let from = Point::new(from_x, from_y);
        let to = Point::new(to_x, to_y);
        let strand = if settled {
            Strand::at_rest(from, to)
        } else {
            Strand::new(from, to)
        };
        Arc::new(Self {
            strand: Mutex::new(strand),
        })
    }

    pub fn pin(&self, from_x: f32, from_y: f32, to_x: f32, to_y: f32) {
        let mut strand = self
            .strand
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        strand.pin(Point::new(from_x, from_y), Point::new(to_x, to_y));
    }

    pub fn settle(&self) {
        let mut strand = self
            .strand
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        strand.settle();
    }

    /// Advances the cable by `dt_seconds` using fixed `STEP` (1/120s) sub-steps and returns whether it is still.
    pub fn step_dt(&self, dt_seconds: f32) -> bool {
        let mut strand = self
            .strand
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let steps = ((dt_seconds / STEP).round() as usize).clamp(1, 6);
        for _ in 0..steps {
            if strand.is_still() {
                break;
            }
            strand.step();
        }
        strand.is_still()
    }

    pub fn is_still(&self) -> bool {
        let strand = self
            .strand
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        strand.is_still()
    }

    pub fn points(&self) -> Vec<StrandPoint> {
        let strand = self
            .strand
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        strand
            .points()
            .iter()
            .map(|p| StrandPoint { x: p.x, y: p.y })
            .collect()
    }
}

/// Computes settled catenary points immediately (for Reduce Motion or initial static layout).
#[uniffi::export]
pub fn settled_strand_points(from_x: f32, from_y: f32, to_x: f32, to_y: f32) -> Vec<StrandPoint> {
    Strand::at_rest(Point::new(from_x, from_y), Point::new(to_x, to_y))
        .points()
        .iter()
        .map(|p| StrandPoint { x: p.x, y: p.y })
        .collect()
}

/// Client module on the left column of the Patch Bay.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RackClientView {
    pub slug: String,
    pub name: String,
    pub keycap: String,
    pub connected: bool,
    pub layout: ClientLayoutMode,
    pub layout_caption: String,
    pub profile_name: String,
    pub connected_servers: Vec<String>,
}

/// Server module on the right column of the Patch Bay.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RackServerView {
    pub name: String,
    pub keycap: String,
    pub summary: String,
    pub state: ServerVisualState,
    pub enabled: bool,
}

/// Skill module on the right column of the Patch Bay.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RackSkillView {
    pub folder: String,
    pub name: String,
    pub keycap: String,
    pub has_unapproved_findings: bool,
    pub linked_clients: Vec<String>,
    pub hard_wired_clients: Vec<String>,
}

/// Whether a cable connects a client to a server, a symlinked skill, or a hard-wired store-reader skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RackCableKind {
    ServerPatched,
    SkillPatched,
    SkillHardWired,
}

/// One patch cable rendered on the Patch Bay `Canvas`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RackCableView {
    pub id: String,
    pub client_slug: String,
    pub target_id: String,
    pub target_name: String,
    pub kind: RackCableKind,
    pub color_index: u32,
}

/// Complete Patch Bay rack snapshot.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RackSnapshotView {
    pub clients: Vec<RackClientView>,
    pub servers: Vec<RackServerView>,
    pub skills: Vec<RackSkillView>,
    pub cables: Vec<RackCableView>,
    pub show_servers: bool,
    pub show_skills: bool,
}

#[uniffi::export]
impl Core {
    /// Returns the full Patch Bay rack snapshot: detected/connected clients, enabled servers, stored skills, and
    /// active/hard-wired cables.
    pub fn rack_snapshot(&self) -> RackSnapshotView {
        let settings = Settings::load(&self.home.settings());
        let choices = Choices::load(&self.home);
        let profiles = self.gateway.profiles();
        let statuses = self.gateway.statuses();

        let servers: Vec<RackServerView> = statuses
            .iter()
            .filter(|s| !matches!(s.status, Status::Off))
            .enumerate()
            .map(|(idx, s)| {
                let is_remote = s.target.starts_with("https://") || s.target.starts_with("http://");
                let state = match &s.status {
                    Status::Running => ServerVisualState::Running,
                    Status::Starting => ServerVisualState::Starting,
                    Status::Idle => ServerVisualState::Idle,
                    Status::NeedsSecret { .. } => ServerVisualState::NeedsSecret,
                    Status::NeedsSignIn => ServerVisualState::NeedsSignIn,
                    Status::Failed { .. } => ServerVisualState::Failed,
                    Status::Off => ServerVisualState::Off,
                };
                RackServerView {
                    name: s.name.clone(),
                    keycap: (idx + 1).to_string(),
                    summary: strip_summary(&s.target, is_remote),
                    state,
                    enabled: true,
                }
            })
            .collect();

        let enabled_server_names: Vec<String> = servers.iter().map(|s| s.name.clone()).collect();

        let detected_clients: Vec<Client> = Client::ALL
            .into_iter()
            .filter(|c| c.detected(&self.client_home) || c.connected(&self.client_home))
            .collect();

        let mut cables = Vec::new();
        let clients: Vec<RackClientView> = detected_clients
            .iter()
            .enumerate()
            .map(|(idx, &client)| {
                let connected = client.connected(&self.client_home);
                let choice = choices.get(client);
                let layout = match choice.layout {
                    Layout::OneEntry => ClientLayoutMode::OneEntry,
                    Layout::PerServer => ClientLayoutMode::PerServer,
                    Layout::Compact => ClientLayoutMode::Compact,
                };
                let layout_caption = match layout {
                    ClientLayoutMode::OneEntry => "1-endpoint",
                    ClientLayoutMode::PerServer => "Per-server",
                    ClientLayoutMode::Compact => "Compact",
                }
                .to_string();

                let connected_servers: Vec<String> = if connected {
                    profiles
                        .get(&choice.profile)
                        .cloned()
                        .or_else(|| profiles.get("default").cloned())
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|s| enabled_server_names.contains(s))
                        .collect()
                } else {
                    Vec::new()
                };

                for (s_idx, server_name) in connected_servers.iter().enumerate() {
                    cables.push(RackCableView {
                        id: format!("srv:{}:{server_name}", client.slug()),
                        client_slug: client.slug().to_string(),
                        target_id: server_name.clone(),
                        target_name: server_name.clone(),
                        kind: RackCableKind::ServerPatched,
                        color_index: (idx + s_idx) as u32,
                    });
                }

                let letter = ((b'A' + (idx as u8 % 26)) as char).to_string();
                RackClientView {
                    slug: client.slug().to_string(),
                    name: client.name().to_string(),
                    keycap: letter,
                    connected,
                    layout,
                    layout_caption,
                    profile_name: choice.profile,
                    connected_servers,
                }
            })
            .collect();

        let skill_folders = self.skill_folders(&settings);
        let approvals = Approvals::read(&self.home.audit_approvals());
        let skills: Vec<RackSkillView> = skills::list(&skill_folders)
            .into_iter()
            .filter(|sk| sk.stored)
            .enumerate()
            .map(|(idx, sk)| {
                let raw_dir = sk.path.as_ref().and_then(|p| p.parent());
                let findings = raw_dir
                    .and_then(|d| patchbay_core::skills::audit::scan(d).ok())
                    .unwrap_or_default();
                let hash = raw_dir.and_then(|d| skills::folder_hash(d).ok());
                let key = format!("skill/{}", sk.folder);
                let has_unapproved_findings =
                    !findings.is_empty() && !approvals.is_approved(&key, hash.as_deref());

                let mut linked_clients = Vec::new();
                let mut hard_wired_clients = Vec::new();
                for &client in &detected_clients {
                    if skill_folders.reads_store(client) {
                        hard_wired_clients.push(client.slug().to_string());
                        if settings.patch_bay_skills {
                            cables.push(RackCableView {
                                id: format!("sk-hw:{}:{}", client.slug(), sk.folder),
                                client_slug: client.slug().to_string(),
                                target_id: sk.folder.clone(),
                                target_name: sk.name.clone(),
                                kind: RackCableKind::SkillHardWired,
                                color_index: idx as u32,
                            });
                        }
                    } else if sk
                        .clients
                        .iter()
                        .any(|(c, r)| *c == client && *r == SkillReach::Linked)
                    {
                        linked_clients.push(client.slug().to_string());
                        if settings.patch_bay_skills {
                            cables.push(RackCableView {
                                id: format!("sk:{}:{}", client.slug(), sk.folder),
                                client_slug: client.slug().to_string(),
                                target_id: sk.folder.clone(),
                                target_name: sk.name.clone(),
                                kind: RackCableKind::SkillPatched,
                                color_index: (idx + 3) as u32,
                            });
                        }
                    }
                }

                RackSkillView {
                    folder: sk.folder,
                    name: sk.name,
                    keycap: format!("S{}", idx + 1),
                    has_unapproved_findings,
                    linked_clients,
                    hard_wired_clients,
                }
            })
            .collect();

        if !settings.patch_bay_servers {
            cables.retain(|c| c.kind != RackCableKind::ServerPatched);
        }

        RackSnapshotView {
            clients,
            servers,
            skills,
            cables,
            show_servers: settings.patch_bay_servers,
            show_skills: settings.patch_bay_skills,
        }
    }

    /// Patches or unplugs a server cable between `client_slug` and `server_name`. Returns `true` if now patched.
    pub fn toggle_server_cable(
        &self,
        client_slug: String,
        server_name: String,
    ) -> Result<bool, FfiError> {
        let client = Client::from_slug(&client_slug)
            .ok_or_else(|| FfiError::Other(format!("Unknown client “{client_slug}”")))?;
        let mut choices = Choices::load(&self.home);
        let mut choice = choices.get(client);
        let profiles = self.gateway.profiles();
        let connected = client.connected(&self.client_home);

        let mut servers: Vec<String> = if connected {
            profiles
                .get(&choice.profile)
                .cloned()
                .or_else(|| profiles.get("default").cloned())
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let now_patched = if servers.contains(&server_name) {
            servers.retain(|s| s != &server_name);
            false
        } else {
            servers.push(server_name);
            true
        };

        if servers.is_empty() {
            client.disconnect(&self.client_home)?;
            self.bump_tick();
            return Ok(false);
        }

        let current = std::fs::read_to_string(self.home.manifest()).unwrap_or_default();
        let updated = edit::set_profile(&current, client.slug(), &servers)?;
        write_atomically(&self.home.manifest(), updated.as_bytes())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        self.runtime.block_on(self.gateway.reload());

        choice.profile = client.slug().to_string();
        choices.set(client, choice.clone());
        choices
            .save(&self.home)
            .map_err(|e| FfiError::Other(e.to_string()))?;

        self.write_client_entries(client, &choice)?;
        self.bump_tick();
        Ok(now_patched)
    }

    /// Patches or unplugs a symlink skill cable between `client_slug` and `skill_folder`. Returns `true` if now linked.
    pub fn toggle_skill_cable(
        &self,
        client_slug: String,
        skill_folder: String,
    ) -> Result<bool, FfiError> {
        let client = Client::from_slug(&client_slug)
            .ok_or_else(|| FfiError::Other(format!("Unknown client “{client_slug}”")))?;
        let settings = Settings::load(&self.home.settings());
        let folders = self.skill_folders(&settings);
        let currently_linked = skills::list(&folders)
            .into_iter()
            .find(|s| s.folder == skill_folder)
            .is_some_and(|s| {
                s.clients
                    .iter()
                    .any(|(c, r)| *c == client && *r == SkillReach::Linked)
            });

        if currently_linked {
            skills::unlink_client(&folders, &skill_folder, client)?;
            self.bump_tick();
            Ok(false)
        } else {
            skills::link_client(&folders, &skill_folder, client)?;
            self.bump_tick();
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strand_simulation_settles_with_catenary_sag() {
        let sim = StrandSimulation::new(40.0, 60.0, 320.0, 60.0, false);
        assert!(!sim.is_still());
        sim.settle();
        assert!(sim.is_still());
        let pts = sim.points();
        assert!(pts.len() >= 10);
        let mid_y = pts[pts.len() / 2].y;
        assert!(mid_y > 80.0, "expected sag below endpoints, got {mid_y}");
    }

    #[test]
    fn rack_toggles_server_and_skill_cables_in_memory() {
        let folder = std::env::temp_dir().join(format!("patchbay-ffi-rack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let core = Core::open_driven(folder.display().to_string(), false).unwrap();

        let patched = core
            .toggle_server_cable("codex".into(), "github".into())
            .unwrap();
        assert!(patched);
        let snap = core.rack_snapshot();
        assert!(
            snap.cables
                .iter()
                .any(|c| c.client_slug == "codex" && c.target_id == "github")
        );

        let unpatched = core
            .toggle_server_cable("codex".into(), "github".into())
            .unwrap();
        assert!(!unpatched);
        let after = core.rack_snapshot();
        assert!(
            !after
                .cables
                .iter()
                .any(|c| c.client_slug == "codex" && c.target_id == "github")
        );

        // Unlinking and re-linking code-review for Claude Code toggles its skill cable.
        let unlinked = core
            .toggle_skill_cable("claude-code".into(), "code-review".into())
            .unwrap();
        assert!(!unlinked);
        let relinked = core
            .toggle_skill_cable("claude-code".into(), "code-review".into())
            .unwrap();
        assert!(relinked);

        let _ = std::fs::remove_dir_all(&folder);
    }
}
