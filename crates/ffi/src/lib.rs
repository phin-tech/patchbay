//! UniFFI seam between the SwiftUI macOS shell (`Sources/App/`) and Patchbay's UI-free Rust crates (`patchbay-core`,
//! `patchbay-gateway`, `patchbay-cli`, `typecase-keychain`).
//!
//! [`Core`] owns the active `Home`, stand-in or real `client_home`, `Secrets`, SQLite `Database`, and in-process
//! `Gateway` + Tokio runtime. Every exported record is flat and view-shaped; Swift invokes blocking calls off the main
//! actor via `@concurrent`.

#![allow(unsafe_code)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use patchbay_core::clients::Client;
use patchbay_core::database::Database;
use patchbay_core::secrets::{MemorySecrets, Secrets};
use patchbay_core::skills::Approvals;
use patchbay_core::{Home, Settings, write_atomically};
use patchbay_gateway::{Gateway, Status, gateway_token};

mod cli_install;
pub mod clients;
pub mod fixtures;
pub mod herdr;
mod hotkey;
pub mod library;
mod links;
mod logs;
pub mod query;
pub mod rack;
pub mod servers;
mod settings_ffi;
pub mod teams;

pub use cli_install::{CliInstallState, CliInstallStatus, cli_install_state, install_cli_link};
pub use clients::{
    ClientLayoutMode, ClientProfileMode, ClientReachKind, ClientRowView, ClientsSnapshotView,
    ProfileOptionView,
};
pub use herdr::{
    HerdrCheckOutcomeView, HerdrDiscoveredItemView, HerdrItemView, HerdrKeeper, HerdrKind,
    HerdrUpdateView, HerdrValidationIssueView,
};
pub use hotkey::{Hotkey, hotkey_from, read_hotkey};
pub use library::{
    DiscoveredSourceItemView, FindingFileGroupView, FindingLineView, LibraryClientLinkView,
    LibraryItemView, LibraryKind, LibraryUpdateView,
};
pub use links::{PatchbayLink, link_scheme, read_patchbay_link};
pub use logs::{LogLevel, LogSink, install_crash_reports, set_log_sink, unseen_crash_report};
pub use query::{FilterSuggestion, server_filter_suggestions};
pub use rack::{
    RackCableKind, RackCableView, RackClientView, RackServerView, RackSkillView, RackSnapshotView,
    StrandPoint, StrandSimulation, settled_strand_points,
};
pub use servers::{
    CatalogCategoryView, CatalogParamInput, CatalogParamView, CatalogServerView, CatalogSkillView,
    ClientImportCandidateView, ClientImportSelection, ClientImportVersionView,
    GatheredClientImportsView, PastedPreviewSecret, PastedPreviewServer, SecretFieldView,
    ServerEditFormView, ServerKeyValueRow, ServerRowView, ServerVisualState, ToolRowView,
};
pub use settings_ffi::{AppearanceMode, ClientSkillFolderRow, SettingsView, available_text_scales};
pub use teams::{
    ManifestDiffKind, ManifestDiffLine, PendingTeamChangeView, PendingTeamView, TeamSubscriptionRow,
};

uniffi::setup_scaffolding!();

static IN_MEMORY_COUNTER: AtomicUsize = AtomicUsize::new(1);

/// Errors returned across the UniFFI boundary to Swift.
#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum FfiError {
    #[error(transparent)]
    Database(#[from] patchbay_core::database::DatabaseError),
    #[error(transparent)]
    Client(#[from] patchbay_core::clients::ClientError),
    #[error(transparent)]
    Manifest(#[from] patchbay_core::manifest::ManifestError),
    #[error(transparent)]
    Paste(#[from] patchbay_core::paste::PasteError),
    #[error(transparent)]
    Fields(#[from] patchbay_core::form::FieldsError),
    #[error(transparent)]
    Team(#[from] patchbay_core::share::TeamError),
    #[error(transparent)]
    Skills(#[from] patchbay_core::skills::SkillsError),
    #[error(transparent)]
    Definitions(#[from] patchbay_core::definitions::DefinitionsError),
    #[error(transparent)]
    Herdr(#[from] patchbay_core::herdr::HerdrError),
    #[error(transparent)]
    Catalog(#[from] patchbay_core::catalog::CatalogError),
    #[error("{0}")]
    Other(String),
}

/// Top-level gateway status and actionable sidebar badge counts for `RootView`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GatewayOverview {
    pub listening: bool,
    /// `127.0.0.1:7357`, or empty when not listening.
    pub endpoint: String,
    /// `http://127.0.0.1:7357/mcp`, or empty when not listening.
    pub url: String,
    pub error: Option<String>,
    pub manifest_path: String,
    pub problems: Vec<String>,
    /// Actionable badge for `Servers`: servers needing a secret, sign-in, or failing, plus pending team updates.
    pub servers_attention: u32,
    /// Actionable badge for `Skills`: skills with unapproved audit findings.
    pub skills_attention: u32,
    /// Actionable badge for `Agents`: agent definitions with unapproved audit findings.
    pub agents_attention: u32,
    /// Actionable badge for `Instructions`: instructions with unapproved audit findings.
    pub instructions_attention: u32,
    /// Actionable badge for `Herdr`: non-shipped mods/layouts with unapproved warnings or validation errors.
    pub herdr_attention: u32,
    /// Number of clients currently connected to the gateway (for first-launch Welcome check).
    pub connected_clients: u32,
    /// Monotonic counter incremented whenever gateway statuses or pending updates change.
    pub change_tick: u64,
}

/// Runs `args` (excluding `argv[0]`) through `patchbay-cli` if they match a CLI command (`bridge`, `status`,
/// `skills`, `teams`, `--version`, `--help`, etc.), returning `Some(exit_code)`. Returns `None` when the app was
/// launched normally by macOS or Finder so the GUI should open.
#[uniffi::export]
pub fn try_run_cli(args: Vec<String>) -> Option<i32> {
    let command = patchbay_cli::parse(&args)?;
    let status = command.run(&mut std::io::stdout()).unwrap_or(1);
    Some(status)
}

/// Formatted version and build string (`0.3.4 (11)`) for About and Settings.
#[uniffi::export]
pub fn app_version() -> String {
    patchbay_core::version()
}

/// Patchbay's engine over one `Home` folder and in-process MCP `Gateway`.
#[derive(uniffi::Object)]
pub struct Core {
    home: Home,
    client_home: PathBuf,
    secrets: Arc<dyn Secrets>,
    #[allow(dead_code)]
    database: Mutex<Database>,
    gateway: Gateway,
    runtime: Arc<tokio::runtime::Runtime>,
    #[allow(dead_code)]
    token: Option<String>,
    listening: Result<SocketAddr, String>,
    pending_teams: Mutex<Vec<patchbay_core::subscription::Pending>>,
    previewed_teams: Mutex<teams::PreviewCache>,
    real: bool,
    tick_rx: Mutex<tokio::sync::watch::Receiver<u64>>,
    change_notify: Arc<tokio::sync::Notify>,
    extra_tick: AtomicUsize,
}

#[uniffi::export]
impl Core {
    /// Creates an isolated in-memory engine inside a temporary directory. Never touches real user configs or Keychain.
    #[uniffi::constructor]
    pub fn in_memory() -> Arc<Self> {
        let id = IN_MEMORY_COUNTER.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("patchbay-ffi-mem-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::create_dir_all(&root);
        let home = Home::new(&root);
        let client_home = root.join("client-home");
        let _ = std::fs::create_dir_all(&client_home);
        let database = Database::in_memory().expect("in-memory SQLite opens");
        let secrets: Arc<dyn Secrets> = Arc::new(MemorySecrets::default());
        Arc::new(Self::start(
            home,
            client_home,
            secrets,
            database,
            false,
            false,
        ))
    }

    /// Opens a driven, off-screen engine rooted in `folder` with in-memory secrets, ephemeral gateway port, and seeded
    /// stand-in client configs. Never touches `~/.config/patchbay`, `~/.agents`, `~/.claude*`, `~/.codex`, Cursor, or
    /// the real Keychain.
    #[uniffi::constructor]
    pub fn open_driven(folder: String, seed_team: bool) -> Result<Arc<Self>, FfiError> {
        let root = PathBuf::from(folder);
        std::fs::create_dir_all(&root).map_err(|e| FfiError::Other(e.to_string()))?;
        let home = Home::new(&root);
        let client_home = root.join("client-home");
        fixtures::seed_driven(&home, &client_home, seed_team);
        let database = Database::open(&home.root().join("data.sqlite"))?;
        let secrets: Arc<dyn Secrets> = Arc::new(MemorySecrets::default());
        let core = Self::start(home, client_home, secrets, database, false, false);
        core.gateway.seed_stand_in_tools(
            "fetch",
            &[
                ("fetch", "Fetch a URL", true),
                ("fetch_markdown", "Fetch URL as Markdown", true),
                ("save_snapshot", "Write fetched page to disk", false),
                ("clear_cache", "Clear local fetch cache", false),
            ],
        );
        core.runtime.block_on(core.gateway.start_all());
        if seed_team {
            core.check_teams_blocking();
        }
        Ok(Arc::new(core))
    }

    /// Opens the live engine for interactive use. Honors `patchbay_home` (and `PATCHBAY_CLIENT_HOME` /
    /// `PATCHBAY_SECRETS`) when supplied so sandboxed runs stay isolated.
    #[uniffi::constructor]
    pub fn open_live(patchbay_home: Option<String>) -> Result<Arc<Self>, FfiError> {
        let (home, custom_home) = match patchbay_home.filter(|s| !s.trim().is_empty()) {
            Some(dir) => (Home::new(dir), true),
            None => {
                let home = Home::from_env();
                for (path, error) in home.move_old_files() {
                    tracing::warn!(path = %path.display(), %error, "couldn't move old file to config folder");
                }
                (home, std::env::var_os("PATCHBAY_HOME").is_some())
            }
        };
        std::fs::create_dir_all(home.root()).map_err(|e| FfiError::Other(e.to_string()))?;
        std::fs::create_dir_all(home.config()).map_err(|e| FfiError::Other(e.to_string()))?;
        if !home.manifest().exists() {
            let _ = write_atomically(&home.manifest(), fixtures::STARTER.as_bytes());
        }
        let client_home = std::env::var_os("PATCHBAY_CLIENT_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                if custom_home {
                    None
                } else {
                    std::env::var_os("HOME").map(PathBuf::from)
                }
            })
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| home.root().join("client-home"));
        let database = Database::open(&home.root().join("data.sqlite"))?;
        let secrets = patchbay_core::secrets::from_env(&home);
        Ok(Arc::new(Self::start(
            home,
            client_home,
            secrets,
            database,
            !custom_home,
            true,
        )))
    }

    /// Snapshot of gateway status and actionable attention counts for the toolbar and sidebar.
    pub fn overview(&self) -> GatewayOverview {
        let statuses = self.gateway.statuses();
        let waiting_or_failed = statuses
            .iter()
            .filter(|s| {
                matches!(
                    s.status,
                    Status::NeedsSecret { .. } | Status::NeedsSignIn | Status::Failed { .. }
                )
            })
            .count();
        let pending_count = self.pending_teams().len();
        let servers_attention = (waiting_or_failed + pending_count) as u32;

        let approvals = Approvals::read(&self.home.audit_approvals());
        let settings = Settings::load(&self.home.settings());
        let skill_folders = self.skill_folders(&settings);
        let skills_attention = patchbay_core::skills::list(&skill_folders)
            .into_iter()
            .filter(|skill| {
                let Some(skill_md) = &skill.path else {
                    return false;
                };
                let Some(dir) = skill_md.parent() else {
                    return false;
                };
                let findings = patchbay_core::skills::audit::scan(dir).unwrap_or_default();
                if findings.is_empty() {
                    return false;
                }
                let hash = patchbay_core::skills::folder_hash(dir).ok();
                let key = format!("skill/{}", skill.folder);
                !approvals.is_approved(&key, hash.as_deref())
            })
            .count() as u32;

        let def_folders = self.definition_folders();
        let count_def_findings = |kind: patchbay_core::definitions::Kind| -> u32 {
            let defs = patchbay_core::definitions::list(&def_folders, kind);
            defs.into_iter()
                .filter(|def| {
                    let Some(first) = def.paths.first() else {
                        return false;
                    };
                    let Ok(bytes) = std::fs::read(first) else {
                        return false;
                    };
                    let label = first
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&def.name);
                    let findings = patchbay_core::skills::audit::scan_text(label, &bytes);
                    if findings.is_empty() {
                        return false;
                    }
                    let hash = def.content_hash();
                    let key = format!("{}/{}", kind.as_str(), def.name);
                    !approvals.is_approved(&key, hash.as_deref())
                })
                .count() as u32
        };
        let agents_attention = count_def_findings(patchbay_core::definitions::Kind::Agent);
        let instructions_attention =
            count_def_findings(patchbay_core::definitions::Kind::Instruction);
        let herdr_attention = self.count_herdr_attention(&settings, &approvals);

        let connected_clients = Client::ALL
            .iter()
            .filter(|client| client.connected(&self.client_home))
            .count() as u32;

        let (listening, endpoint, url, error) = match &self.listening {
            Ok(addr) => (true, addr.to_string(), format!("http://{addr}/mcp"), None),
            Err(err) => (false, String::new(), String::new(), Some(err.clone())),
        };

        let gw_tick = *self
            .tick_rx
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .borrow();
        let change_tick = gw_tick.wrapping_add(self.extra_tick.load(Ordering::Relaxed) as u64);

        GatewayOverview {
            listening,
            endpoint,
            url,
            error,
            manifest_path: self.home.manifest().display().to_string(),
            problems: self.gateway.problems(),
            servers_attention,
            skills_attention,
            agents_attention,
            instructions_attention,
            herdr_attention,
            connected_clients,
            change_tick,
        }
    }

    /// Reloads `patchbay.toml` and team layers, restarts servers that need attention or changed, and returns the
    /// updated overview.
    pub fn reload_gateway(&self) -> GatewayOverview {
        self.runtime.block_on(async {
            self.gateway.reload().await;
            self.gateway.start_all().await;
        });
        self.bump_tick();
        self.overview()
    }

    /// Waits up to `timeout_ms` for `change_tick` to advance beyond `since_tick`, returning the latest tick.
    pub fn wait_for_change(&self, since_tick: u64, timeout_ms: u32) -> u64 {
        let current = self.overview().change_tick;
        if current != since_tick {
            return current;
        }
        let mut rx = self.gateway.subscribe();
        let notify = Arc::clone(&self.change_notify);
        let timeout = std::time::Duration::from_millis(u64::from(timeout_ms.clamp(50, 10_000)));
        self.runtime.block_on(async {
            tokio::select! {
                _ = rx.changed() => {}
                _ = notify.notified() => {}
                _ = tokio::time::sleep(timeout) => {}
            }
        });
        self.overview().change_tick
    }

    /// Returns the stand-in or user home directory path used for AI client configurations and CLI installation.
    pub fn client_home_path(&self) -> String {
        self.client_home.display().to_string()
    }

    /// Returns the Patchbay data/config root path.
    pub fn patchbay_root_path(&self) -> String {
        self.home.root().display().to_string()
    }
}

impl Core {
    fn start(
        home: Home,
        client_home: PathBuf,
        secrets: Arc<dyn Secrets>,
        database: Database,
        real: bool,
        start_servers: bool,
    ) -> Self {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_name("patchbay-gateway")
                .build()
                .expect("tokio runtime starts"),
        );
        let gateway = Gateway::new(home.clone(), Arc::clone(&secrets));
        let tick_rx = gateway.subscribe();
        runtime.block_on(gateway.reload());
        let token = gateway_token(secrets.as_ref()).ok();
        let port = if real { patchbay_core::port() } else { 0 };
        let listening = match &token {
            Some(token) => runtime
                .block_on(patchbay_gateway::serve(
                    gateway.clone(),
                    port,
                    token.clone(),
                ))
                .map(|l| l.addr)
                .map_err(|e| format!("{e:#}")),
            None => Err("there's no gateway token in the Keychain".to_string()),
        };
        if listening.is_ok() && start_servers {
            // In driven mode with no secrets, `start_all` transitions servers immediately into `NeedsSecret` /
            // `NeedsSignIn` without reaching the network.
            if real {
                let starting = gateway.clone();
                runtime.spawn(async move { starting.start_all().await });
            } else {
                runtime.block_on(gateway.start_all());
            }
        }
        Self {
            home,
            client_home,
            secrets,
            database: Mutex::new(database),
            gateway,
            runtime,
            token,
            listening,
            pending_teams: Mutex::new(Vec::new()),
            previewed_teams: Mutex::default(),
            real,
            tick_rx: Mutex::new(tick_rx),
            change_notify: Arc::new(tokio::sync::Notify::new()),
            extra_tick: AtomicUsize::new(0),
        }
    }

    pub(crate) fn bump_tick(&self) {
        self.extra_tick.fetch_add(1, Ordering::Relaxed);
        self.change_notify.notify_waiters();
    }

    pub(crate) fn pending_teams(
        &self,
    ) -> MutexGuard<'_, Vec<patchbay_core::subscription::Pending>> {
        self.pending_teams
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn check_teams_blocking(&self) {
        if let Ok(subscriptions) = patchbay_core::subscription::Subscriptions::read(&self.home) {
            let mut found = Vec::new();
            for folder in subscriptions.teams.keys() {
                if let Ok(Some(pending)) =
                    patchbay_core::subscription::check(&self.home, self.secrets.as_ref(), folder)
                {
                    found.push(pending);
                }
            }
            *self.pending_teams() = found;
            self.bump_tick();
        }
    }

    pub(crate) fn base_skill_folders(&self) -> patchbay_core::skills::Folders {
        if self.real {
            patchbay_core::skills::Folders::from_env(&self.client_home)
        } else {
            patchbay_core::skills::Folders::new(&self.client_home)
        }
    }

    pub(crate) fn skill_folders(&self, settings: &Settings) -> patchbay_core::skills::Folders {
        self.base_skill_folders().chosen_in(settings)
    }

    pub(crate) fn definition_folders(&self) -> patchbay_core::definitions::Folders {
        if self.real {
            patchbay_core::definitions::Folders::from_env(&self.client_home)
        } else {
            patchbay_core::definitions::Folders::new(&self.client_home)
        }
    }

    pub(crate) fn tilde_path(&self, path: &Path) -> String {
        match path.strip_prefix(&self.client_home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_core_listens_on_an_ephemeral_port_without_touching_real_home() {
        let core = Core::in_memory();
        let overview = core.overview();
        assert!(overview.listening, "{overview:?}");
        assert!(overview.endpoint.starts_with("127.0.0.1:"));
        assert!(overview.url.ends_with("/mcp"));
        assert_eq!(overview.servers_attention, 0);
        assert_eq!(overview.connected_clients, 0);
    }

    #[test]
    fn driven_core_seeds_servers_skills_definitions_and_pending_team_updates_offline() {
        let folder =
            std::env::temp_dir().join(format!("patchbay-ffi-driven-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let core = Core::open_driven(folder.display().to_string(), true).unwrap();
        let overview = core.overview();
        assert!(overview.listening);
        // github + brave-search need secrets, linear needs sign-in, and Phin Tech has 1 pending team update.
        assert!(overview.servers_attention >= 3, "{overview:?}");
        // deploy-helper skill and setup-helper agent each contain unapproved audit findings.
        assert_eq!(overview.skills_attention, 1);
        assert_eq!(overview.agents_attention, 1);
        assert_eq!(overview.instructions_attention, 0);
        // pr-sidebar mod contains unapproved RunsProgram findings.
        assert_eq!(overview.herdr_attention, 1);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn cli_dispatch_handles_version_and_leaves_gui_launches_alone() {
        assert_eq!(try_run_cli(Vec::new()), None);
        assert_eq!(
            try_run_cli(vec!["-NSDocumentRevisionsDebugMode".into(), "YES".into()]),
            None
        );
        assert_eq!(try_run_cli(vec!["--version".into()]), Some(0));
    }
}
