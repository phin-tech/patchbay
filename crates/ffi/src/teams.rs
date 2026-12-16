//! UniFFI exports for team subscriptions (`patchbay.lock`), LiteLLM proxies, and unified TOML manifest diff
//! reviews for pending team updates.

use std::collections::BTreeMap;
use std::path::Path;

use patchbay_core::manifest::Manifest;
use patchbay_core::skills::Stamp;
use patchbay_core::subscription::{self, Asked, How, Origin, Pending, Subscriptions, litellm};
use patchbay_core::{Settings, share};

use crate::{Core, FfiError};

/// Line kind in a unified TOML manifest diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ManifestDiffKind {
    Context,
    Added,
    Removed,
}

/// One line in the unified TOML diff shown when reviewing a pending team update (`docs/visual-design.md` §5.3).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ManifestDiffLine {
    pub kind: ManifestDiffKind,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub text: String,
    /// True for lines defining execution (`command`, `args`, `env`), highlighted clearly before acceptance.
    pub highlights_execution: bool,
}

/// High-level summary of one added, changed, or removed manifest entry.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PendingTeamChangeView {
    pub kind: String,
    pub summary: String,
}

/// Subscribed team row for Settings and `Servers` team management.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TeamSubscriptionRow {
    pub folder: String,
    pub name: String,
    pub origin: String,
    pub url: String,
    pub branch: Option<String>,
    pub commit: String,
    pub short_commit: String,
    pub accepted: String,
}

/// Pending team manifest update or new subscription preview ready for user review.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PendingTeamView {
    pub folder: String,
    pub name: String,
    pub is_new_subscription: bool,
    pub origin: String,
    pub url: String,
    pub branch: Option<String>,
    pub commit: String,
    pub short_commit: String,
    pub since_short: Option<String>,
    pub added_count: u32,
    pub changed_count: u32,
    pub removed_count: u32,
    pub changes: Vec<PendingTeamChangeView>,
    pub diff_lines: Vec<ManifestDiffLine>,
    pub raw_toml: String,
}

#[uniffi::export]
impl Core {
    /// Lists all accepted team subscriptions from `patchbay.lock`.
    pub fn list_teams(&self) -> Vec<TeamSubscriptionRow> {
        let Ok(subs) = Subscriptions::read(&self.home) else {
            return Vec::new();
        };
        subs.teams
            .into_iter()
            .map(|(folder, sub)| {
                let name = std::fs::read_to_string(share::manifest_path(&self.home, &folder))
                    .ok()
                    .and_then(|t| Manifest::from_toml(&t).ok())
                    .and_then(|m| m.team.map(|t| t.name))
                    .unwrap_or_else(|| folder.clone());
                let short_commit = sub.commit.get(..7).unwrap_or(&sub.commit).to_string();
                TeamSubscriptionRow {
                    folder,
                    name,
                    origin: match sub.kind {
                        Origin::Git => "Git".into(),
                        Origin::LiteLlm => "LiteLLM".into(),
                    },
                    url: sub.url,
                    branch: sub.branch,
                    commit: sub.commit,
                    short_commit,
                    accepted: sub.accepted,
                }
            })
            .collect()
    }

    /// Returns all currently cached pending team updates.
    pub fn pending_team_updates(&self) -> Vec<PendingTeamView> {
        self.pending_teams()
            .iter()
            .map(|p| self.build_pending_view(p))
            .collect()
    }

    /// Checks all subscribed teams for new commits or LiteLLM updates and returns any pending changes.
    pub fn check_teams(&self) -> Result<Vec<PendingTeamView>, FfiError> {
        let subs = Subscriptions::read(&self.home)?;
        let mut found = Vec::new();
        let mut first_error = None;
        for folder in subs.teams.keys() {
            match subscription::check(&self.home, self.secrets.as_ref(), folder) {
                Ok(Some(pending)) => found.push(pending),
                Ok(None) => {}
                Err(err) if first_error.is_none() => first_error = Some(err),
                Err(_) => {}
            }
        }
        *self.pending_teams() = found.clone();
        self.bump_tick();
        if found.is_empty()
            && let Some(err) = first_error
        {
            return Err(err.into());
        }
        Ok(found.iter().map(|p| self.build_pending_view(p)).collect())
    }

    /// Fetches a team git repository's `patchbay.toml` for review without writing it under `teams/`.
    pub fn preview_team_subscription(
        &self,
        url: String,
        branch: Option<String>,
        custom_name: Option<String>,
    ) -> Result<PendingTeamView, FfiError> {
        let pending = subscription::subscribe(
            &self.home,
            &url,
            Asked {
                branch: branch.as_deref(),
                name: custom_name.as_deref(),
                at: None,
            },
        )?;
        let view = self.build_pending_view(&pending);
        self.store_preview(pending, None);
        Ok(view)
    }

    /// Fetches a LiteLLM proxy's MCP server list for review without writing it under `teams/` or storing the key yet.
    pub fn preview_litellm_subscription(
        &self,
        url: String,
        custom_name: Option<String>,
        api_key: String,
    ) -> Result<PendingTeamView, FfiError> {
        let pending = subscription::subscribe_litellm(
            &self.home,
            &url,
            &api_key,
            Asked {
                branch: None,
                name: custom_name.as_deref(),
                at: None,
            },
        )?;
        let view = self.build_pending_view(&pending);
        self.store_preview(pending, Some(api_key.trim().to_string()));
        Ok(view)
    }

    /// Accepts a reviewed pending team update or new subscription at `commit`, installs its shared skills and
    /// definitions, and reloads the gateway.
    pub fn accept_pending_team(&self, folder: String, commit: String) -> Result<String, FfiError> {
        let (pending, preview_key) =
            self.take_pending_or_preview(&folder, &commit)
                .ok_or_else(|| {
                    FfiError::Other(format!(
                        "No reviewed update matches {folder} at {commit}. Check the team again."
                    ))
                })?;

        if let Some(key) = preview_key
            && pending.origin == Origin::LiteLlm
        {
            self.secrets
                .set(&litellm::account(&pending.folder), &key)
                .map_err(|e| FfiError::Other(format!("{e:#}")))?;
        }

        subscription::accept(&self.home, &pending)?;

        let now = Stamp::now();
        let settings = Settings::load(&self.home.settings());
        let skill_folders = self.skill_folders(&settings);
        let _ = subscription::install_skills(&skill_folders, &pending, &now);
        let def_folders = self.definition_folders();
        let _ = subscription::install_definitions(&def_folders, &pending, &now);
        let herdr_folders = self.herdr_folders(&settings);
        let _ = subscription::install_herdr(&herdr_folders, &pending, &now);

        self.reload_and_start();
        Ok(format!("Accepted {}", pending.name))
    }

    /// Dismisses a pending team update banner without modifying `teams/`.
    pub fn dismiss_pending_team(&self, folder: String) {
        self.pending_teams().retain(|p| p.folder != folder);
        self.bump_tick();
    }

    /// Removes a subscribed team's layer and forgets switches that only turned its servers off.
    pub fn remove_team(&self, folder: String) -> Result<(), FfiError> {
        share::remove(&self.home, &folder)?;
        self.pending_teams().retain(|p| p.folder != folder);
        self.reload_and_start();
        Ok(())
    }

    /// Scaffolds a new team repository in `folder_path` with `patchbay.toml`, `skills/`, `agents/`, `rules/`, and
    /// `README.md`.
    pub fn init_team_repository(
        &self,
        folder_path: String,
        team_name: Option<String>,
    ) -> Result<String, FfiError> {
        let initialized = subscription::init_repo(Path::new(&folder_path), team_name.as_deref())?;
        Ok(initialized.manifest.display().to_string())
    }
}

impl Core {
    fn store_preview(&self, pending: Pending, litellm_key: Option<String>) {
        let mut previews = self
            .previewed_teams
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        previews.insert(pending.folder.clone(), (pending, litellm_key));
    }

    fn take_pending_or_preview(
        &self,
        folder: &str,
        commit: &str,
    ) -> Option<(Pending, Option<String>)> {
        {
            let mut pending = self.pending_teams();
            if let Some(pos) = pending
                .iter()
                .position(|p| p.folder == folder && p.commit == commit)
            {
                return Some((pending.remove(pos), None));
            }
        }
        let mut previews = self
            .previewed_teams
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((pending, _)) = previews.get(folder)
            && pending.commit == commit
        {
            return previews.remove(folder);
        }
        None
    }

    fn build_pending_view(&self, pending: &Pending) -> PendingTeamView {
        let before_text =
            std::fs::read_to_string(share::manifest_path(&self.home, &pending.folder))
                .unwrap_or_default();
        let diff_lines = unified_toml_diff(&before_text, &pending.text);

        let mut added_count = 0u32;
        let mut changed_count = 0u32;
        let mut removed_count = 0u32;
        let mut changes = Vec::new();
        for change in &pending.changes {
            let (kind, mark) = match change.how {
                How::Added => {
                    added_count += 1;
                    ("added", "+")
                }
                How::Changed => {
                    changed_count += 1;
                    ("changed", "~")
                }
                How::Removed => {
                    removed_count += 1;
                    ("removed", "−")
                }
            };
            let offered = if change.offered { " (offered)" } else { "" };
            changes.push(PendingTeamChangeView {
                kind: kind.into(),
                summary: format!("{mark} {} {}{offered}", change.part.as_str(), change.name),
            });
        }

        PendingTeamView {
            folder: pending.folder.clone(),
            name: pending.name.clone(),
            is_new_subscription: pending.since.is_none(),
            origin: match pending.origin {
                Origin::Git => "Git".into(),
                Origin::LiteLlm => "LiteLLM".into(),
            },
            url: pending.url.clone(),
            branch: pending.branch.clone(),
            commit: pending.commit.clone(),
            short_commit: pending.short_commit().to_string(),
            since_short: pending
                .since
                .as_deref()
                .map(|s| s.get(..7).unwrap_or(s).to_string()),
            added_count,
            changed_count,
            removed_count,
            changes,
            diff_lines,
            raw_toml: pending.text.clone(),
        }
    }
}

/// Computes a unified line diff between `before` and `after`, flagging lines that specify command execution (`command`,
/// `args`, `env`).
pub fn unified_toml_diff(before: &str, after: &str) -> Vec<ManifestDiffLine> {
    let old_lines: Vec<&str> = if before.is_empty() {
        Vec::new()
    } else {
        before.lines().collect()
    };
    let new_lines: Vec<&str> = if after.is_empty() {
        Vec::new()
    } else {
        after.lines().collect()
    };

    let n = old_lines.len();
    let m = new_lines.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if old_lines[i] == new_lines[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut result = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            result.push(diff_line(
                ManifestDiffKind::Context,
                Some((i + 1) as u32),
                Some((j + 1) as u32),
                old_lines[i],
            ));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            result.push(diff_line(
                ManifestDiffKind::Removed,
                Some((i + 1) as u32),
                None,
                old_lines[i],
            ));
            i += 1;
        } else {
            result.push(diff_line(
                ManifestDiffKind::Added,
                None,
                Some((j + 1) as u32),
                new_lines[j],
            ));
            j += 1;
        }
    }
    while i < n {
        result.push(diff_line(
            ManifestDiffKind::Removed,
            Some((i + 1) as u32),
            None,
            old_lines[i],
        ));
        i += 1;
    }
    while j < m {
        result.push(diff_line(
            ManifestDiffKind::Added,
            None,
            Some((j + 1) as u32),
            new_lines[j],
        ));
        j += 1;
    }
    result
}

fn diff_line(
    kind: ManifestDiffKind,
    old_line: Option<u32>,
    new_line: Option<u32>,
    text: &str,
) -> ManifestDiffLine {
    let trimmed = text.trim_start();
    let highlights_execution = kind != ManifestDiffKind::Context
        && (trimmed.starts_with("command")
            || trimmed.starts_with("args")
            || trimmed.starts_with("env"));
    ManifestDiffLine {
        kind,
        old_line,
        new_line,
        text: text.to_string(),
        highlights_execution,
    }
}

pub type PreviewCache = BTreeMap<String, (Pending, Option<String>)>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_diff_flags_changed_command_args_and_env_lines() {
        let before = "[team]\nname = \"Phin Tech\"\n\n[servers.brave-search]\ncommand = \"npx\"\nargs = [\"-y\", \"@brave/brave-search-mcp-server@1.2.0\"]\n";
        let after = "[team]\nname = \"Phin Tech\"\n\n[servers.brave-search]\ncommand = \"npx\"\nargs = [\"-y\", \"@brave/brave-search-mcp-server@1.3.1\"]\n";
        let lines = unified_toml_diff(before, after);
        assert!(lines.iter().any(|l| {
            l.kind == ManifestDiffKind::Removed
                && l.highlights_execution
                && l.text.contains("1.2.0")
        }));
        assert!(lines.iter().any(|l| {
            l.kind == ManifestDiffKind::Added && l.highlights_execution && l.text.contains("1.3.1")
        }));
    }

    #[test]
    fn driven_core_accepts_pending_team_update_and_reloads_servers() {
        let folder =
            std::env::temp_dir().join(format!("patchbay-ffi-team-accept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let core = Core::open_driven(folder.display().to_string(), true).unwrap();

        let pending = core.pending_team_updates();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].folder, "phin-tech");
        assert!(pending[0].added_count >= 1);
        assert!(pending[0].removed_count >= 1);

        core.accept_pending_team("phin-tech".into(), pending[0].commit.clone())
            .unwrap();
        assert!(core.pending_team_updates().is_empty());

        // `notion` was offered by the accepted Phin Tech update and `sentry` was removed.
        let servers = core.list_servers(String::new());
        let notion = servers.iter().find(|s| s.name == "notion").unwrap();
        assert!(notion.offered);
        assert!(servers.iter().all(|s| s.name != "sentry"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
