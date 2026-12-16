//! Logging sink and crash report detection shared with the Swift shell. Panics in Rust write `crash-*.log` into the
//! app's Logs folder, and the next launch reports any unseen crash log or macOS `.ips` diagnostic report.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use jiff::Zoned;
use patchbay_core::{crash, write_atomically};

/// Severity of an engine log message forwarded to Swift's `os.Logger`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LogLevel {
    Info,
    Warning,
    Error,
}

/// Sink implemented in Swift (`AppLog`) so Rust background work logs to the same destination.
#[uniffi::export(with_foreign)]
pub trait LogSink: Send + Sync {
    fn log(&self, level: LogLevel, message: String);
}

static SINK: Mutex<Option<Arc<dyn LogSink>>> = Mutex::new(None);

/// Registers the Swift log sink.
#[uniffi::export]
pub fn set_log_sink(sink: Arc<dyn LogSink>) {
    *SINK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sink);
}

pub(crate) fn log_message(level: LogLevel, message: impl Into<String>) {
    let message = message.into();
    let sink = SINK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if let Some(sink) = sink {
        sink.log(level, message);
    }
}

/// Installs a panic hook that writes `crash-<timestamp>.log` into `folder` before continuing unwinding.
#[uniffi::export]
pub fn install_crash_reports(folder: String) {
    let folder = PathBuf::from(folder);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let location = info.location().map(ToString::to_string);
        let now = Zoned::now();
        let text = crash::report(
            &now,
            crash::message(info.payload()),
            location.as_deref(),
            &backtrace,
        );
        let path = folder.join(crash::file_name(now.timestamp()));
        if fs::create_dir_all(&folder).is_ok() && write_atomically(&path, text.as_bytes()).is_ok() {
            log_message(
                LogLevel::Error,
                format!("crash report written to {}", path.display()),
            );
        }
        usual(info);
    }));
}

fn modified_epoch(path: &Path) -> Option<f64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs_f64())
}

fn matching_reports(folder: &Path, predicate: impl Fn(&str) -> bool) -> Vec<(f64, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_str().is_some_and(&predicate))
        .filter_map(|entry| Some((modified_epoch(&entry.path())?, entry.path())))
        .collect()
}

/// Returns the newest unseen crash report in `logs` or `diagnostics` (`<process>-*.ips`), recording `.seen` so each
/// report is announced at most once.
#[uniffi::export]
pub fn unseen_crash_report(logs: String, diagnostics: String, process: String) -> Option<String> {
    let logs = PathBuf::from(logs);
    let marker = logs.join(".seen");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs_f64())
        .unwrap_or_default();
    let Some(seen) = fs::read_to_string(&marker)
        .ok()
        .and_then(|text| text.trim().parse::<f64>().ok())
    else {
        let _ = fs::create_dir_all(&logs);
        let _ = write_atomically(&marker, now.to_string().as_bytes());
        return None;
    };
    let prefix = format!("{process}-");
    let newest = matching_reports(&logs, crash::is_report)
        .into_iter()
        .chain(matching_reports(Path::new(&diagnostics), |name| {
            name.starts_with(&prefix) && name.ends_with(".ips")
        }))
        .filter(|(at, _)| *at > seen)
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    let _ = write_atomically(&marker, newest.0.to_string().as_bytes());
    Some(newest.1.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unseen_crash_reports_are_announced_once_after_first_launch() {
        let root = std::env::temp_dir().join(format!("patchbay-ffi-logs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let logs = root.join("logs");
        let diag = root.join("diag");
        fs::create_dir_all(&logs).unwrap();
        fs::create_dir_all(&diag).unwrap();

        assert_eq!(
            unseen_crash_report(
                logs.display().to_string(),
                diag.display().to_string(),
                "Patchbay".into()
            ),
            None
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        let crash_file = logs.join("crash-20261215-120000.log");
        fs::write(&crash_file, "Panicked").unwrap();
        assert_eq!(
            unseen_crash_report(
                logs.display().to_string(),
                diag.display().to_string(),
                "Patchbay".into()
            ),
            Some(crash_file.display().to_string())
        );
        assert_eq!(
            unseen_crash_report(
                logs.display().to_string(),
                diag.display().to_string(),
                "Patchbay".into()
            ),
            None
        );
        let _ = fs::remove_dir_all(&root);
    }
}
