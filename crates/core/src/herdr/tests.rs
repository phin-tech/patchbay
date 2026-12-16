use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::skills::{Approvals, Source, Stamp};

use super::audit::{ModRule, ModSeverity, approval_key, audit_mod};
use super::keys::{diff_keys, merge_keys};
use super::validate::{ValidationLevel, validate_layout, validate_mod};
use super::{
    ArtifactKind, Folders, HerdrError, InstallOptions, Keeper, audit_installed, install, list,
    preview, remove, verify_mod,
};

fn temp_dir(label: &str) -> PathBuf {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "patchbay-herdr-test-{label}-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

#[test]
fn herdr_dev_urls_parse_to_github_sources() {
    let cwd = Path::new(".");
    let m = Source::parse("https://herdr.dev/mods/acme/cool-mod", cwd).unwrap();
    assert_eq!(m.url, "https://github.com/acme/cool-mod.git");
    let l = Source::parse("herdr.dev/layouts/acme/desk", cwd).unwrap();
    assert_eq!(l.url, "https://github.com/acme/desk.git");
}

#[test]
fn discovery_finds_standard_nested_packages_and_standalone_mods() {
    // 1. Standard mods/ + layouts/
    let repo1 = temp_dir("discover-std");
    write(
        &repo1.join("mods/hello/main.js"),
        "export default class Hello {}\n",
    );
    write(
        &repo1.join("mods/hello/mod.json"),
        r#"{"place":"right","size":320}"#,
    );
    write(
        &repo1.join("layouts/desk.json"),
        r#"{"type":"block","content":{"mod":"hello"}}"#,
    );
    let folders = Folders::new(temp_dir("home-std"));
    let src = Source::parse(repo1.to_str().unwrap(), Path::new(".")).unwrap();
    let prev = preview(&src, &folders).unwrap();
    assert_eq!(prev.mods.len(), 1);
    assert_eq!(prev.mods[0].found.name, "hello");
    assert_eq!(prev.layouts.len(), 1);
    assert_eq!(prev.layouts[0].found.name, "desk");
    assert_eq!(prev.layouts[0].found.referenced_mods, vec!["hello"]);

    // 2. Nested mod/mods/ (e.g. herdr-auto-title)
    let repo2 = temp_dir("discover-nested");
    write(
        &repo2.join("mod/mods/auto-title/main.js"),
        "export default class AutoTitle {}\n",
    );
    write(
        &repo2.join("mod/keys.json"),
        r#"{"global":{"cmd-shift-t":"auto-title.refresh"}}"#,
    );
    let src2 = Source::parse(repo2.to_str().unwrap(), Path::new(".")).unwrap();
    let prev2 = preview(&src2, &folders).unwrap();
    assert_eq!(prev2.mods.len(), 1);
    assert_eq!(prev2.mods[0].found.name, "auto-title");
    assert!(prev2.mods[0].keys_diff.is_some());

    // 3. Multi-package packages/*/mods/ (e.g. herdr-powertools)
    let repo3 = temp_dir("discover-pkgs");
    write(
        &repo3.join("packages/alpha/mods/alpha/main.js"),
        "export default class Alpha {}\n",
    );
    write(
        &repo3.join("packages/beta/mods/beta/link.js"),
        "export function handleLink() { return 'pass'; }\n",
    );
    let src3 = Source::parse(repo3.to_str().unwrap(), Path::new(".")).unwrap();
    let prev3 = preview(&src3, &folders).unwrap();
    let names: Vec<&str> = prev3.mods.iter().map(|m| m.found.name.as_str()).collect();
    assert_eq!(names, vec!["alpha", "beta"]);

    // 4. Standalone root mod
    let repo4 = temp_dir("discover-standalone");
    write(&repo4.join("main.js"), "export default class Solo {}\n");
    let src4 = Source::parse(repo4.to_str().unwrap(), Path::new(".")).unwrap();
    let prev4 = preview(&src4, &folders).unwrap();
    assert_eq!(prev4.mods.len(), 1);

    let _ = fs::remove_dir_all(&repo1);
    let _ = fs::remove_dir_all(&repo2);
    let _ = fs::remove_dir_all(&repo3);
    let _ = fs::remove_dir_all(&repo4);
}

#[test]
fn static_audit_detects_capabilities_dangerous_js_and_unchecked_init() {
    let dir = temp_dir("audit");
    write(
        &dir.join("main.js"),
        r#"
import { exec, fetch, readTextFile, writeTextFile, run } from "herdr";
export default class Risky {
  init(_props, cx) {
    exec("git", ["status"]);
  }
  async load() {
    const r = await fetch("https://example.com");
    const t = await readTextFile("/tmp/a");
    await writeTextFile("/tmp/b", t);
    run("agent.next");
    eval("1+1");
  }
}
"#,
    );
    write(&dir.join("helper.sh"), "#!/bin/sh\necho hi\n");

    let report = audit_mod("risky", &dir).unwrap();
    assert!(report.capabilities.network);
    assert!(report.capabilities.runs_programs);
    assert!(report.capabilities.reads_files);
    assert!(report.capabilities.writes_files);
    assert!(report.capabilities.app_commands);
    assert!(report.capabilities.host_scripts);

    let rules: Vec<ModRule> = report.findings.iter().map(|f| f.rule).collect();
    assert!(rules.contains(&ModRule::DynamicCode));
    assert!(rules.contains(&ModRule::HostScript));
    assert!(rules.contains(&ModRule::RunsProgram));
    assert!(rules.contains(&ModRule::WritesFiles));
    assert!(rules.contains(&ModRule::UncheckedInitSideEffect));
    assert!(rules.contains(&ModRule::NetworkAccess));
    assert!(report.has_warnings());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn static_audit_leaves_guarded_init_and_comments_alone() {
    let dir = temp_dir("audit-clean");
    write(
        &dir.join("main.js"),
        r#"
import { checking, exec } from "herdr";
// eval("comment") and fetch("comment") are ignored in comments
export default class Clean {
  init(_props, cx) {
    if (checking()) return;
    exec("git", ["status"]);
  }
}
"#,
    );
    let report = audit_mod("clean", &dir).unwrap();
    let rules: Vec<ModRule> = report.findings.iter().map(|f| f.rule).collect();
    assert!(!rules.contains(&ModRule::DynamicCode));
    assert!(!rules.contains(&ModRule::NetworkAccess));
    assert!(!rules.contains(&ModRule::UncheckedInitSideEffect));
    assert!(rules.contains(&ModRule::RunsProgram));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mod_and_layout_validation_catches_bad_manifest_regex_and_missing_mods() {
    let dir = temp_dir("validate");
    write(&dir.join("main.js"), "export default class X {}\n");
    write(
        &dir.join("mod.json"),
        r#"{
  "place": "middle",
  "size": -10,
  "link_handlers": [{"kind": "file", "pattern": "[unclosed"}],
  "palette": [{"title": "Hi", "command": "x.hi", "group": "Recent"}]
}"#,
    );
    let issues = validate_mod("x", &dir);
    assert!(issues.iter().any(|i| i.message.contains("Invalid place")));
    assert!(issues.iter().any(|i| i.message.contains("positive number")));
    assert!(issues.iter().any(|i| i.message.contains("Rust regex")));
    assert!(
        issues
            .iter()
            .any(|i| i.message.contains("link.js is missing"))
    );
    assert!(issues.iter().any(|i| i.message.contains("Recent")));

    let avail: BTreeSet<String> = ["present".to_string()].into_iter().collect();
    let (_, layout_issues) = validate_layout(
        "layouts/bad.json",
        r#"{"type":"row","children":[{"type":"block","content":{"mod":"missing"}}]}"#,
        Some(&avail),
    );
    assert!(
        layout_issues
            .iter()
            .any(|i| i.level == ValidationLevel::Warning && i.message.contains("missing"))
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn keys_diff_and_merge_preserves_existing_bindings_and_backs_up() {
    let dir = temp_dir("keys");
    let existing = dir.join("keys.json");
    let incoming = dir.join("incoming.json");
    write(
        &existing,
        r#"{"global":{"cmd-p":"mod.open:picker","cmd-t":"tab.new"}}"#,
    );
    write(
        &incoming,
        r#"{"global":{"cmd-p":"other.open","cmd-k":"my-mod.open"}}"#,
    );

    let diff = diff_keys(&existing, &incoming).unwrap();
    assert_eq!(diff.added.len(), 1);
    assert_eq!(diff.added[0].key, "cmd-k");
    assert_eq!(diff.conflicts.len(), 1);
    assert_eq!(diff.conflicts[0].key, "cmd-p");

    merge_keys(&existing, &incoming).unwrap();
    assert!(dir.join("keys.json.patchbay-backup").is_file());
    let merged: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&existing).unwrap()).unwrap();
    assert_eq!(merged["global"]["cmd-p"], "mod.open:picker");
    assert_eq!(merged["global"]["cmd-k"], "my-mod.open");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn install_list_approve_protect_shipped_and_remove() {
    let home = temp_dir("home-lifecycle");
    let folders = Folders::new(&home);
    // Simulate Herdr's installed.json with a shipped mod and layout.
    write(
        &folders.installed_json(),
        r#"{"files":{"main.js":"abc"},"layout:main":{"json":"def"}}"#,
    );
    write(
        &folders.mods_dir().join("files/main.js"),
        "export default class Files {}\n",
    );
    write(
        &folders.layouts_dir().join("main.json"),
        r#"{"type":"block","content":{"tab":"active"}}"#,
    );

    let repo = temp_dir("repo-lifecycle");
    write(
        &repo.join("mods/board/main.js"),
        "import { exec } from 'herdr';\nexport default class Board { run() { exec('ls', []); } }\n",
    );
    write(&repo.join("mods/board/mod.json"), r#"{"place":"right"}"#);
    write(&repo.join("mods/board/RECIPE.md"), "# Board\n");
    write(
        &repo.join("mods/files/main.js"),
        "export default class ClashingFiles {}\n",
    );

    let src = Source::parse(repo.to_str().unwrap(), Path::new(".")).unwrap();
    let prev = preview(&src, &folders).unwrap();

    // Refuses to overwrite shipped mod `files`.
    let clash = install(
        &prev,
        &["files".to_string()],
        &[],
        &folders,
        &InstallOptions::default(),
        &Stamp::from("2026-12-15T00:00:00Z"),
    );
    assert!(matches!(clash, Err(HerdrError::Shipped(_))));

    // Installs `board` cleanly, excluding RECIPE.md.
    let rep = install(
        &prev,
        &["board".to_string()],
        &[],
        &folders,
        &InstallOptions::default(),
        &Stamp::from("2026-12-15T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(rep.mods, vec!["board"]);
    assert!(!folders.mods_dir().join("board/RECIPE.md").exists());

    let inv = list(&folders);
    assert_eq!(
        inv.mods.iter().find(|m| m.name == "files").unwrap().keeper,
        Keeper::Shipped
    );
    let board = inv.mods.iter().find(|m| m.name == "board").unwrap();
    assert_eq!(board.keeper, Keeper::Managed);
    assert!(!board.edited);

    // Version-pinned approval clears until edited.
    let mut approvals = Approvals::default();
    let key = approval_key(ArtifactKind::Mod, "board");
    approvals.approve(
        key.clone(),
        board.hash.clone().unwrap(),
        "2026-12-15T00:00:00Z",
    );
    assert!(approvals.is_approved(&key, board.hash.as_deref()));

    // Static audit skips shipped by default, audits managed.
    let audited = audit_installed(&folders, Some(ArtifactKind::Mod), &[], false).unwrap();
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0].name, "board");
    assert_eq!(audited[0].report.findings[0].severity, ModSeverity::Medium);

    // Local edit protects against removal.
    write(
        &folders.mods_dir().join("board/main.js"),
        "// edited locally\n",
    );
    assert!(matches!(
        remove(&folders, ArtifactKind::Mod, "board"),
        Err(HerdrError::Edited(_))
    ));

    // Restore original and remove cleanly.
    fs::copy(
        repo.join("mods/board/main.js"),
        folders.mods_dir().join("board/main.js"),
    )
    .unwrap();
    remove(&folders, ArtifactKind::Mod, "board").unwrap();
    assert!(!folders.mods_dir().join("board").exists());

    let _ = fs::remove_dir_all(&home);
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn verify_mod_runs_herdr_app_check_binary_and_captures_output() {
    use std::os::unix::fs::PermissionsExt;

    let home = temp_dir("verify");
    let mut folders = Folders::new(&home);
    write(
        &folders.mods_dir().join("ok-mod/main.js"),
        "export default class Ok {}\n",
    );
    let fake_bin = home.join("fake-herdr-app");
    write(&fake_bin, "#!/bin/sh\necho \"checked $2\"\nexit 0\n");
    fs::set_permissions(&fake_bin, fs::Permissions::from_mode(0o755)).unwrap();
    folders.herdr_app_bin = Some(fake_bin);

    let outcome = verify_mod(&folders, "ok-mod").unwrap();
    assert!(outcome.passed);
    assert!(outcome.stdout.contains("checked"));

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn install_patchbay_mod_writes_bundled_files_and_refuses_to_overwrite_unmanaged_or_edited() {
    use super::{BundledInstallStatus, PATCHBAY_MOD_NAME, install_patchbay_mod};

    let home = temp_dir("bundled-self");
    let folders = Folders::new(&home);
    let stamp = Stamp::now();

    let first = install_patchbay_mod(&folders, &stamp).unwrap();
    assert_eq!(first.status, BundledInstallStatus::Installed);
    assert_eq!(first.name, PATCHBAY_MOD_NAME);
    assert!(folders.mods_dir().join("patchbay/mod.json").is_file());
    assert!(folders.mods_dir().join("patchbay/main.js").is_file());

    let items = list(&folders);
    let patchbay_item = items
        .mods
        .iter()
        .find(|item| item.name == PATCHBAY_MOD_NAME)
        .expect("patchbay mod is listed");
    assert_eq!(patchbay_item.keeper, Keeper::Managed);
    assert!(!patchbay_item.edited);

    // Re-running with no changes is a no-op.
    let second = install_patchbay_mod(&folders, &stamp).unwrap();
    assert_eq!(second.status, BundledInstallStatus::AlreadyUpToDate);

    // Local edits are never overwritten.
    write(
        &folders.mods_dir().join("patchbay/main.js"),
        "// user edit\n",
    );
    assert!(matches!(
        install_patchbay_mod(&folders, &stamp),
        Err(HerdrError::Edited(_))
    ));

    // Unmanaged folder with the same name is left alone.
    let unmanaged_home = temp_dir("bundled-unmanaged");
    let unmanaged_folders = Folders::new(&unmanaged_home);
    write(
        &unmanaged_folders.mods_dir().join("patchbay/main.js"),
        "// custom\n",
    );
    assert!(matches!(
        install_patchbay_mod(&unmanaged_folders, &stamp),
        Err(HerdrError::NotOurs(_))
    ));

    let _ = fs::remove_dir_all(&home);
    let _ = fs::remove_dir_all(&unmanaged_home);
}
