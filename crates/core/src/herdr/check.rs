//! Running `herdr-app check <mod folder>` on demand against an installed mod.
//!
//! Per `defaults/AGENTS.md`, `init()` runs for real during a check (including `exec`, `hc`, and `writeTextFile`),
//! so Patchbay only runs this on installed mods when explicitly asked, never automatically on untrusted previews.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::HerdrError;

/// Maximum time to wait for `herdr-app check` before stopping it.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// Result of running `herdr-app check <mod folder>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckOutcome {
    pub mod_name: String,
    pub passed: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub warnings: Vec<String>,
}

/// Finds the `herdr-app` binary, checking an explicit override first, then `PATH`, `~/.local/bin/herdr-app`
/// (since Finder-launched apps don't inherit `~/.local/bin` in `PATH`), and `/Applications/Herdr.app`.
pub fn find_binary(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit
        && path.is_file()
    {
        return Some(path.to_path_buf());
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join("herdr-app");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let local_bin = PathBuf::from(home).join(".local/bin/herdr-app");
        if local_bin.is_file() {
            return Some(local_bin);
        }
    }
    let app_bundle = PathBuf::from("/Applications/Herdr.app/Contents/MacOS/herdr-app");
    if app_bundle.is_file() {
        return Some(app_bundle);
    }
    None
}

/// Runs `herdr-app check <mod_dir>` with `HERDR_APP_HOME` set to `herdr_home`.
pub fn run_check(
    binary: &Path,
    herdr_home: &Path,
    mod_name: &str,
    mod_dir: &Path,
) -> Result<CheckOutcome, HerdrError> {
    let mut child = Command::new(binary)
        .arg("check")
        .arg(mod_dir)
        .env("HERDR_APP_HOME", herdr_home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| HerdrError::Files {
            kind: error.kind(),
            message: format!("Couldn't start {}: {error}", binary.display()),
        })?;

    let deadline = Instant::now() + CHECK_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(HerdrError::CheckTimedOut {
                        name: mod_name.to_string(),
                        seconds: CHECK_TIMEOUT.as_secs(),
                    });
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(error.into()),
        }
    };

    let mut stdout = String::new();
    let mut stderr = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut stdout);
    }
    if let Some(mut err) = child.stderr.take() {
        let _ = err.read_to_string(&mut stderr);
    }

    let warnings = stdout
        .lines()
        .chain(stderr.lines())
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            lower.contains("warn") || lower.contains("during check")
        })
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(String::from)
        .collect();

    Ok(CheckOutcome {
        mod_name: mod_name.to_string(),
        passed: status.success(),
        exit_code: status.code(),
        stdout: stdout.trim().to_string(),
        stderr: stderr.trim().to_string(),
        warnings,
    })
}
