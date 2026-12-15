//! Installing `~/.local/bin/patchbay` pointing at the signed `Patchbay` binary so terminals and AI clients can run
//! `patchbay` commands directly.

use std::fs;
use std::path::{Path, PathBuf};

use crate::FfiError;

/// Whether the `~/.local/bin/patchbay` symlink points at this app.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum CliInstallStatus {
    NotInstalled,
    Current,
    Other { target: String },
}

/// State of the command-line symlink under `<home>/.local/bin/patchbay`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CliInstallState {
    pub status: CliInstallStatus,
    pub link_path: String,
    pub binary_path: String,
}

fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Inspects `<home>/.local/bin/patchbay` against `binary`.
#[uniffi::export]
pub fn cli_install_state(binary: String, home: String) -> CliInstallState {
    let home_path = PathBuf::from(&home);
    let link = home_path.join(".local/bin/patchbay");
    let status = match fs::read_link(&link) {
        Ok(target) if target == Path::new(&binary) => CliInstallStatus::Current,
        Ok(target) => CliInstallStatus::Other {
            target: target.display().to_string(),
        },
        Err(_) => {
            if link.exists() {
                CliInstallStatus::Other {
                    target: "regular file (not a symlink)".into(),
                }
            } else {
                CliInstallStatus::NotInstalled
            }
        }
    };
    CliInstallState {
        status,
        link_path: tilde(&link, &home_path),
        binary_path: binary,
    }
}

/// Creates or updates `<home>/.local/bin/patchbay` -> `binary`. Refuses to overwrite a non-symlink file.
#[uniffi::export]
pub fn install_cli_link(binary: String, home: String) -> Result<String, FfiError> {
    let binary_path = PathBuf::from(&binary);
    if !binary_path.is_file() {
        return Err(FfiError::Other(format!(
            "There's no Patchbay binary at {}.",
            binary_path.display()
        )));
    }
    let home_path = PathBuf::from(&home);
    let bin_dir = home_path.join(".local/bin");
    fs::create_dir_all(&bin_dir).map_err(|e| FfiError::Other(e.to_string()))?;
    let link = bin_dir.join("patchbay");
    if let Ok(meta) = fs::symlink_metadata(&link) {
        if meta.file_type().is_symlink() {
            fs::remove_file(&link).map_err(|e| FfiError::Other(e.to_string()))?;
        } else {
            return Err(FfiError::Other(format!(
                "{} already exists and isn't a symlink; move it aside first.",
                link.display()
            )));
        }
    }
    std::os::unix::fs::symlink(&binary_path, &link).map_err(|e| FfiError::Other(e.to_string()))?;
    Ok(format!(
        "Linked {}. Make sure ~/.local/bin is on your PATH.",
        tilde(&link, &home_path)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installing_cli_links_into_stand_in_home_and_refuses_missing_binaries() {
        let root = std::env::temp_dir().join(format!("patchbay-ffi-cli-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let fake_bin = root.join("Patchbay");
        fs::write(&fake_bin, "#!/bin/sh\n").unwrap();

        let before = cli_install_state(fake_bin.display().to_string(), root.display().to_string());
        assert_eq!(before.status, CliInstallStatus::NotInstalled);
        assert_eq!(before.link_path, "~/.local/bin/patchbay");

        let msg =
            install_cli_link(fake_bin.display().to_string(), root.display().to_string()).unwrap();
        assert!(msg.contains("~/.local/bin/patchbay"), "{msg}");

        let after = cli_install_state(fake_bin.display().to_string(), root.display().to_string());
        assert_eq!(after.status, CliInstallStatus::Current);

        assert!(
            install_cli_link("/nonexistent/Patchbay".into(), root.display().to_string()).is_err()
        );
        let _ = fs::remove_dir_all(&root);
    }
}
