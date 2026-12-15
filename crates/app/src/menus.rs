//! The Mac menu bar. Each item names a Command from [`crate::commands`], and the menus show whatever key is bound to
//! it. Labels go through `t!`, so they're in the language the app chose; built after it has.

use std::borrow::Cow;

use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::*;
use rust_i18n::t;

use crate::shortcuts::RunAction;

const APP: &str = "Patchbay";

fn run(label: Cow<str>, name: &'static str) -> MenuItem {
    MenuItem::action(label.into_owned(), RunAction { name })
}

fn edit(label: Cow<str>, action: impl Action, os: OsAction) -> MenuItem {
    MenuItem::os_action(label.into_owned(), action, os)
}

fn menu(name: Cow<str>, items: Vec<MenuItem>) -> Menu {
    Menu {
        name: name.into_owned().into(),
        items,
        disabled: false,
    }
}

pub fn menus() -> Vec<Menu> {
    vec![
        menu(
            APP.into(),
            vec![
                run(t!("About %{app}", app = APP), "app.about"),
                run(t!("Check for Updates…"), "app.check-updates"),
                run(t!("Install Command Line Tool…"), "app.install-cli"),
                MenuItem::separator(),
                run(t!("Settings…"), "app.settings"),
                MenuItem::separator(),
                MenuItem::os_submenu(t!("Services").into_owned(), SystemMenuType::Services),
                MenuItem::separator(),
                run(t!("Hide %{app}", app = APP), "app.hide"),
                run(t!("Hide Others"), "app.hide-others"),
                run(t!("Show All"), "app.show-all"),
                MenuItem::separator(),
                run(t!("Quit %{app}", app = APP), "app.quit"),
            ],
        ),
        menu(
            t!("File"),
            vec![
                run(t!("New Window"), "file.new"),
                MenuItem::separator(),
                run(t!("Close Window"), "file.close"),
            ],
        ),
        // The kit's own actions, which every Input handles, and which the system needs to recognise.
        menu(
            t!("Edit"),
            vec![
                edit(t!("Undo"), Undo, OsAction::Undo),
                edit(t!("Redo"), Redo, OsAction::Redo),
                MenuItem::separator(),
                edit(t!("Cut"), Cut, OsAction::Cut),
                edit(t!("Copy"), Copy, OsAction::Copy),
                edit(t!("Paste"), Paste, OsAction::Paste),
                edit(t!("Select All"), SelectAll, OsAction::SelectAll),
            ],
        ),
        menu(
            t!("View"),
            vec![
                run(t!("Patch Bay"), "view.patch-bay"),
                run(t!("Servers"), "view.servers"),
                run(t!("Clients"), "view.clients"),
                run(t!("Skills"), "view.skills"),
                run(t!("Agents"), "view.agents"),
                run(t!("Instructions"), "view.instructions"),
                run(t!("Herdr"), "view.herdr"),
                run(t!("Filter"), "view.filter"),
                MenuItem::separator(),
                run(t!("Servers on the Patch Bay"), "view.patch-bay-servers"),
                run(t!("Skills on the Patch Bay"), "view.patch-bay-skills"),
                MenuItem::separator(),
                run(t!("Command Palette…"), "app.palette"),
                MenuItem::separator(),
                run(t!("Bigger Text"), "view.bigger-text"),
                run(t!("Smaller Text"), "view.smaller-text"),
                run(t!("Actual Text Size"), "view.actual-text"),
                MenuItem::separator(),
                run(t!("Dark Mode"), "view.dark"),
                // macOS adds Enter Full Screen here itself; ⌃⌘F stays bound to window.fullscreen for it.
            ],
        ),
        menu(
            t!("Servers"),
            vec![
                run(t!("Add Server…"), "servers.add"),
                run(t!("Add Team…"), "servers.add-team"),
                run(t!("Import from Your Clients…"), "servers.import"),
                run(t!("Export Servers…"), "servers.export"),
                run(t!("Load Service Catalog JSON…"), "servers.import-catalog"),
                run(t!("Export Service Catalog JSON…"), "servers.export-catalog"),
                MenuItem::separator(),
                // The chosen server, as the buttons in its panel do.
                run(t!("Edit Server…"), "servers.change"),
                run(t!("Turn Server On"), "servers.turn-on"),
                run(t!("Turn Server Off"), "servers.turn-off"),
                run(t!("Restart Server"), "servers.restart"),
                run(t!("Sign In to Server…"), "servers.sign-in"),
                run(t!("Sign Out of Server"), "servers.sign-out"),
                run(t!("Change Server's Key…"), "servers.change-key"),
                run(t!("Remove Server"), "servers.remove"),
                MenuItem::separator(),
                run(t!("Subscribe to a Team…"), "teams.subscribe"),
                run(t!("Subscribe to LiteLLM…"), "teams.subscribe-litellm"),
                run(t!("Init Team Repository…"), "teams.init"),
                run(t!("Review Team Changes…"), "teams.review"),
                run(t!("Check Teams for Changes"), "teams.check"),
                run(t!("Remove Team"), "servers.remove-team"),
                MenuItem::separator(),
                run(t!("Reload Servers"), "servers.reload"),
                run(t!("Edit patchbay.toml…"), "servers.edit"),
                run(t!("Copy Gateway URL"), "gateway.copy-url"),
            ],
        ),
        menu(
            t!("Clients"),
            vec![
                run(t!("Connect Client"), "clients.connect"),
                run(t!("Disconnect Client"), "clients.disconnect"),
                run(t!("Take Over the Client's Servers…"), "clients.take-over"),
                MenuItem::separator(),
                run(t!("One Entry"), "clients.layout-one"),
                run(t!("An Entry for Each Server"), "clients.layout-separate"),
                run(t!("Compact"), "clients.layout-compact"),
            ],
        ),
        menu(
            t!("Skills"),
            vec![
                run(t!("Add Skills…"), "skills.add"),
                run(t!("Check for Skill Updates"), "skills.check"),
                run(t!("Update Skill"), "skills.update-chosen"),
                run(t!("Update All Skills"), "skills.update"),
                MenuItem::separator(),
                run(t!("Take Over Skill"), "skills.take-over"),
                run(t!("Take Over Every Skill"), "skills.take-over-all"),
                MenuItem::separator(),
                run(t!("Edit Skill…"), "skills.edit"),
                run(t!("Remove Skill"), "skills.remove"),
            ],
        ),
        menu(
            t!("Agents"),
            vec![
                run(t!("Add Agents…"), "agents.add"),
                run(t!("Check for Agent Updates"), "agents.check"),
                run(t!("Update Agent"), "agents.update-chosen"),
                run(t!("Update All Agents"), "agents.update"),
                MenuItem::separator(),
                run(t!("Remove Agent"), "agents.remove"),
            ],
        ),
        menu(
            t!("Instructions"),
            vec![
                run(t!("Add Instructions…"), "instructions.add"),
                run(t!("Check for Instruction Updates"), "instructions.check"),
                run(t!("Update Instruction"), "instructions.update-chosen"),
                run(t!("Update All Instructions"), "instructions.update"),
                MenuItem::separator(),
                run(t!("Remove Instruction"), "instructions.remove"),
            ],
        ),
        menu(
            t!("Herdr"),
            vec![
                run(t!("Add Herdr Mods or Layouts…"), "herdr.add"),
                run(t!("Check for Herdr Updates"), "herdr.check"),
                run(t!("Update Herdr Item"), "herdr.update-chosen"),
                run(t!("Update All Herdr Items"), "herdr.update"),
                MenuItem::separator(),
                run(t!("Run herdr-app check"), "herdr.verify"),
                run(t!("Run herdr-app check on All Mods"), "herdr.verify-all"),
                MenuItem::separator(),
                run(t!("Remove Herdr Item"), "herdr.remove"),
            ],
        ),
        // GPUI finds the Window menu by this name to make it the system's, so it stays as it is.
        menu(
            "Window".into(),
            vec![
                run(t!("Minimize"), "window.minimize"),
                run(t!("Zoom"), "window.zoom"),
                MenuItem::separator(),
                run(t!("Bring All to Front"), "window.front"),
            ],
        ),
        menu(
            t!("Help"),
            vec![
                run(t!("Welcome to %{app}", app = APP), "app.welcome"),
                run(t!("Take the Tour"), "app.tour"),
                MenuItem::separator(),
                run(t!("Keys…"), "app.keys"),
                run(t!("Show Logs in Finder"), "app.logs"),
            ],
        ),
    ]
}
