//! Every Command, by name, and the ones any window runs. A menu item or a shortcut names a Command; the focused
//! window's view runs what's its own (the palette and Keys are the main view's, drawn over it) and hands the rest to
//! [`run`].

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use typecase::theme::Appearance;

use crate::{about, logging, settings, view, welcome};
use rust_i18n::t;

/// Every Command, by name. Menus and shortcuts name these, and a test holds them to this list.
pub const COMMANDS: &[&str] = &[
    "agents.add",
    "agents.check",
    "agents.remove",
    "agents.update",
    "agents.update-chosen",
    "app.about",
    "app.check-updates",
    "app.hide",
    "app.hide-others",
    "app.install-cli",
    "app.keys",
    "app.logs",
    "app.palette",
    "app.quit",
    "app.settings",
    "app.show-all",
    "app.tour",
    "app.welcome",
    "clients.connect",
    "clients.disconnect",
    "clients.layout-compact",
    "clients.layout-one",
    "clients.layout-separate",
    "clients.take-over",
    "file.close",
    "file.new",
    "gateway.copy-url",
    "herdr.add",
    "herdr.check",
    "herdr.remove",
    "herdr.update",
    "herdr.update-chosen",
    "herdr.verify",
    "herdr.verify-all",
    "instructions.add",
    "instructions.check",
    "instructions.remove",
    "instructions.update",
    "instructions.update-chosen",
    "servers.add",
    "servers.add-team",
    "servers.change",
    "servers.change-key",
    "servers.edit",
    "servers.export",
    "servers.export-catalog",
    "servers.import",
    "servers.import-catalog",
    "servers.reload",
    "servers.remove",
    "servers.remove-team",
    "servers.restart",
    "servers.sign-in",
    "servers.sign-out",
    "servers.turn-off",
    "servers.turn-on",
    "skills.add",
    "skills.check",
    "skills.edit",
    "skills.remove",
    "skills.take-over",
    "skills.take-over-all",
    "skills.update",
    "skills.update-chosen",
    "teams.check",
    "teams.init",
    "teams.review",
    "teams.subscribe",
    "teams.subscribe-litellm",
    "view.actual-text",
    "view.agents",
    "view.bigger-text",
    "view.clients",
    "view.dark",
    "view.filter",
    "view.herdr",
    "view.instructions",
    "view.patch-bay",
    "view.patch-bay-servers",
    "view.patch-bay-skills",
    "view.servers",
    "view.skills",
    "view.smaller-text",
    "window.fullscreen",
    "window.front",
    "window.minimize",
    "window.zoom",
];

/// Runs a Command that isn't one window's own, in `window`. False if it's not one of these.
pub fn run(name: &str, window: &mut Window, cx: &mut App) -> bool {
    match name {
        "app.about" => about::about(window, cx),
        "app.check-updates" => {
            if !crate::update::check() {
                tell(
                    &t!("Updates come with the released app"),
                    &t!(
                        "%{app} updates itself once it's installed from a release, from apps.phin.tech.",
                        app = "Patchbay"
                    ),
                    window,
                    cx,
                );
            }
        }
        "app.logs" => logging::reveal(cx),
        "app.install-cli" => install_cli(window, cx),
        "app.welcome" => welcome::open(cx),
        // From a window with no tour of its own, the tour runs in a main window.
        "app.tour" => view::run_in_front("app.tour", cx),
        "app.settings" => settings::open(cx),
        "app.hide" => cx.hide(),
        "app.hide-others" => cx.hide_other_apps(),
        "app.show-all" => cx.unhide_other_apps(),
        "app.quit" => cx.quit(),
        "file.new" => {
            view::open(false, cx);
        }
        "file.close" => window.remove_window(),
        // A lasting choice, the same one as in Settings, which saves it.
        "view.dark" => {
            let appearance = if cx.theme().mode.is_dark() {
                Appearance::Light
            } else {
                Appearance::Dark
            };
            typecase::theme::set_appearance(appearance, cx);
            cx.refresh_windows();
        }
        "view.patch-bay-servers" => settings::toggle_patch_bay(settings::RackSection::Servers, cx),
        "view.patch-bay-skills" => settings::toggle_patch_bay(settings::RackSection::Skills, cx),
        "view.bigger-text" => settings::step_text(1, cx),
        "view.smaller-text" => settings::step_text(-1, cx),
        "view.actual-text" => settings::step_text(0, cx),
        "window.minimize" => window.minimize_window(),
        "window.zoom" => window.zoom_window(),
        "window.fullscreen" => window.toggle_fullscreen(),
        "window.front" => cx.activate(true),
        _ => return false,
    }
    true
}

/// Creates or updates `~/.local/bin/patchbay` pointing at the running app binary.
fn install_cli(window: &mut Window, cx: &mut App) {
    let result = (|| -> anyhow::Result<std::path::PathBuf> {
        let exe = std::env::current_exe()?;
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("HOME isn't set"))?;
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin)?;
        let link = bin.join("patchbay");
        if let Ok(meta) = std::fs::symlink_metadata(&link) {
            if meta.file_type().is_symlink() {
                std::fs::remove_file(&link)?;
            } else {
                anyhow::bail!(
                    "{} already exists and isn't a symlink; move it aside first",
                    link.display()
                );
            }
        }
        std::os::unix::fs::symlink(&exe, &link)?;
        Ok(link)
    })();
    match result {
        Ok(link) => tell(
            &t!("Installed the patchbay command"),
            &t!(
                "Linked %{path}. Make sure ~/.local/bin is on your PATH.",
                path = link.display().to_string()
            ),
            window,
            cx,
        ),
        Err(error) => tell(
            &t!("Couldn't install the patchbay command"),
            &format!("{error:#}"),
            window,
            cx,
        ),
    }
}

/// Shows a message on `window`, with an OK button.
pub fn tell(title: &str, detail: &str, window: &mut Window, cx: &mut App) {
    let answer = window.prompt(PromptLevel::Info, title, Some(detail), &[&*t!("OK")], cx);
    cx.background_spawn(async move {
        let _ = answer.await;
    })
    .detach();
}
