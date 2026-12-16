//! Settings exposed to the native macOS Settings window (`⌘,`), backed by `patchbay_core::Settings` (`config.toml`).

use std::path::PathBuf;

use patchbay_core::clients::Client;
use patchbay_core::{Appearance, Settings, TEXT_SCALES, step_text_scale};

use crate::{Core, FfiError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppearanceMode {
    System,
    Light,
    Dark,
}

impl From<Appearance> for AppearanceMode {
    fn from(value: Appearance) -> Self {
        match value {
            Appearance::System => Self::System,
            Appearance::Light => Self::Light,
            Appearance::Dark => Self::Dark,
        }
    }
}

impl From<AppearanceMode> for Appearance {
    fn from(value: AppearanceMode) -> Self {
        match value {
            AppearanceMode::System => Self::System,
            AppearanceMode::Light => Self::Light,
            AppearanceMode::Dark => Self::Dark,
        }
    }
}

/// Flat view of `patchbay_core::Settings` for SwiftUI.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SettingsView {
    pub appearance: AppearanceMode,
    pub text_scale: f32,
    pub hotkey: String,
    pub beta_updates: bool,
    pub hide_dock: bool,
    pub patch_bay: bool,
    pub patch_bay_servers: bool,
    pub patch_bay_skills: bool,
    pub check_teams: bool,
    pub settings_path: String,
    pub manifest_path: String,
    pub store_path: String,
    pub herdr_home: Option<String>,
    pub herdr_app_bin: Option<String>,
    pub default_herdr_home: String,
    pub resolved_herdr_bin: Option<String>,
}

/// Per-client skills folder override shown in Settings › Paths.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClientSkillFolderRow {
    pub slug: String,
    pub name: String,
    pub default_path: String,
    pub custom_path: Option<String>,
    pub reads_store_directly: bool,
}

#[uniffi::export]
pub fn available_text_scales() -> Vec<f32> {
    TEXT_SCALES.to_vec()
}

#[uniffi::export]
impl Core {
    /// Reads the current `SettingsView`.
    pub fn load_settings(&self) -> SettingsView {
        let settings = Settings::load(&self.home.settings());
        let folders = self.skill_folders(&settings);
        let herdr_folders = self.herdr_folders(&settings);
        let default_herdr_home = self.tilde_path(&self.client_home.join(".config/herdr-app"));
        let resolved_herdr_bin = herdr_folders.binary().map(|p| self.tilde_path(&p));
        SettingsView {
            appearance: settings.appearance.into(),
            text_scale: settings.text_scale,
            hotkey: settings.hotkey,
            beta_updates: settings.beta_updates,
            hide_dock: settings.hide_dock,
            patch_bay: settings.patch_bay,
            patch_bay_servers: settings.patch_bay_servers,
            patch_bay_skills: settings.patch_bay_skills,
            check_teams: settings.check_teams,
            settings_path: self.tilde_path(&self.home.settings()),
            manifest_path: self.tilde_path(&self.home.manifest()),
            store_path: self.tilde_path(&folders.store()),
            herdr_home: settings.herdr_home,
            herdr_app_bin: settings.herdr_app_bin,
            default_herdr_home,
            resolved_herdr_bin,
        }
    }

    /// Saves changes from `SettingsView` back to `config.toml`, preserving unknown keys and theme strings.
    pub fn save_settings(&self, updated: SettingsView) -> Result<SettingsView, FfiError> {
        let mut settings = Settings::load(&self.home.settings());
        settings.appearance = updated.appearance.into();
        settings.text_scale = updated.text_scale;
        settings.hotkey = updated.hotkey;
        settings.beta_updates = updated.beta_updates;
        settings.hide_dock = updated.hide_dock;
        settings.patch_bay = updated.patch_bay;
        settings.patch_bay_servers = updated.patch_bay_servers;
        settings.patch_bay_skills = updated.patch_bay_skills;
        settings.check_teams = updated.check_teams;
        settings.herdr_home = updated
            .herdr_home
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(|s| self.tilde_path(&PathBuf::from(s)));
        settings.herdr_app_bin = updated
            .herdr_app_bin
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(|s| self.tilde_path(&PathBuf::from(s)));
        settings
            .save(&self.home.settings())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        Ok(self.load_settings())
    }

    /// Steps `text_scale` up (`1`), down (`-1`), or resets to standard (`0` -> `1.0`).
    pub fn step_text_size(&self, steps: i32) -> Result<f32, FfiError> {
        let mut settings = Settings::load(&self.home.settings());
        settings.text_scale = if steps == 0 {
            1.0
        } else {
            step_text_scale(settings.text_scale, steps as isize)
        };
        settings
            .save(&self.home.settings())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        Ok(settings.text_scale)
    }

    /// Lists every client that supports skills folders, with its default folder and any custom override.
    pub fn client_skill_folders(&self) -> Vec<ClientSkillFolderRow> {
        let settings = Settings::load(&self.home.settings());
        let defaults = self.base_skill_folders();
        Client::ALL
            .iter()
            .filter_map(|&client| {
                let default_folder = defaults.client(client)?;
                let reads_store = defaults.reads_store(client);
                Some(ClientSkillFolderRow {
                    slug: client.slug().to_string(),
                    name: client.name().to_string(),
                    default_path: self.tilde_path(&default_folder),
                    custom_path: settings.skills_folders.get(client.slug()).cloned(),
                    reads_store_directly: reads_store,
                })
            })
            .collect()
    }

    /// Sets or clears (`folder = None`) a client's custom skills folder override in `config.toml`.
    pub fn set_client_skill_folder(
        &self,
        client_slug: String,
        folder: Option<String>,
    ) -> Result<Vec<ClientSkillFolderRow>, FfiError> {
        let client = Client::from_slug(&client_slug)
            .ok_or_else(|| FfiError::Other(format!("Unknown client {client_slug}")))?;
        let mut settings = Settings::load(&self.home.settings());
        match folder
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            Some(path) => {
                let shown = self.tilde_path(&PathBuf::from(path));
                settings
                    .skills_folders
                    .insert(client.slug().to_string(), shown);
            }
            None => {
                settings.skills_folders.remove(client.slug());
            }
        }
        settings
            .save(&self.home.settings())
            .map_err(|e| FfiError::Other(e.to_string()))?;
        Ok(self.client_skill_folders())
    }

    /// Whether the first-launch Welcome window has already been shown or dismissed.
    pub fn was_welcomed(&self) -> bool {
        patchbay_core::State::load(&self.home.root().join("state.toml")).welcomed
    }

    /// Records that the first-launch Welcome window has been shown.
    pub fn mark_welcomed(&self) {
        let path = self.home.root().join("state.toml");
        let mut state = patchbay_core::State::load(&path);
        if !state.welcomed {
            state.welcomed = true;
            let _ = state.save(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_step_text_size_in_memory() {
        let core = Core::in_memory();
        let mut view = core.load_settings();
        assert!(view.patch_bay);
        view.patch_bay = false;
        view.check_teams = false;
        let saved = core.save_settings(view).unwrap();
        assert!(!saved.patch_bay);
        assert!(!saved.check_teams);

        let reset = core.step_text_size(0).unwrap();
        assert!((reset - 1.0).abs() < f32::EPSILON);
        let bigger = core.step_text_size(1).unwrap();
        assert!((bigger - 1.15).abs() < f32::EPSILON);
    }

    #[test]
    fn custom_client_skill_folders_save_and_clear() {
        let core = Core::in_memory();
        let rows = core
            .set_client_skill_folder("cursor".into(), Some("~/dotfiles/skills".into()))
            .unwrap();
        let cursor = rows.iter().find(|r| r.slug == "cursor").unwrap();
        assert_eq!(cursor.custom_path.as_deref(), Some("~/dotfiles/skills"));

        let cleared = core.set_client_skill_folder("cursor".into(), None).unwrap();
        let cursor = cleared.iter().find(|r| r.slug == "cursor").unwrap();
        assert_eq!(cursor.custom_path, None);
    }
}
