//! The main window, in Typecase's shell: a sidebar of places (Patch Bay, Servers, Clients, Skills, Agents, Instructions) on the window's
//! colour, then the patch bay, or a panel listing what's in the place chosen and a panel with the one chosen. The
//! cards over the window (the palette and Keys) are Typecase's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{
    ActiveTheme, Disableable as _, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use patchbay_core::clients::{Choice, Choices, Client, Entry, Layout};
use patchbay_core::definitions::Kind;
use patchbay_core::paste::Pasted;
use patchbay_gateway::{SecretNeeded, ServerStatus, Status, ToolStatus};
use rust_i18n::t;
use typecase::Toast;
use typecase::help::{HelpEvent, KeyHelp};
use typecase::overlay;
use typecase::palette::{CommandPalette, PaletteEvent};
use typecase::shell::{self, Lead};

use crate::commands::{self, COMMANDS};
use crate::gateway::Running;
use crate::shortcuts::{CONTEXT, RunAction};
use crate::{about, palette, restore, theme};
use query::Query;
use servers::ServerAction;

mod catalog;
mod clients;
mod definitions;
#[cfg(test)]
use clients::Given;
mod editor;
mod form;
mod herdr;
mod import;
mod query;
mod rack;
mod servers;
mod share;
mod skills;
mod teams;
mod tour;

pub(crate) use definitions::definition_folders;
pub use editor::Editing;
use editor::Editor;
pub(crate) use herdr::herdr_folders;
pub(crate) use skills::skill_folders;
pub use tour::run_in_front;
use typecase::tour::TourTargetExt as _;

/// A Typecase card over the window, which holds the keyboard until it's done.
enum Card {
    Palette(Entity<CommandPalette>),
    Keys(Entity<KeyHelp>),
}

/// The places in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The patch bay, unless it's turned off in Settings.
    PatchBay,
    Servers,
    Clients,
    Skills,
    Agents,
    Instructions,
    Herdr,
}

/// An AI client as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientRow {
    pub client: Client,
    pub installed: bool,
    /// Patchbay's entries in its config, by name.
    pub entries: Vec<String>,
    /// The servers it has of its own, not Patchbay's, by their names in its config.
    pub own: Vec<String>,
    pub choice: Choice,
}

impl ClientRow {
    pub fn connected(&self) -> bool {
        !self.entries.is_empty()
    }
}

/// The sidebar's width, and the list panel's, in rems, from points.
const SIDEBAR_WIDTH: f32 = 168. / 13.;
const LIST_WIDTH: f32 = 236. / 13.;

/// Opens a window on the app; with `remembered`, where the last one was when the app quit.
pub fn open(remembered: bool, cx: &mut App) -> Option<AnyWindowHandle> {
    open_with(remembered, cx, MainView::new)
}

/// Opens a window on the view `build` makes.
pub fn open_with(
    remembered: bool,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut Context<MainView>) -> MainView,
) -> Option<AnyWindowHandle> {
    // `PATCHBAY_WIDTH` narrows a capture, for checking a layout at a width of its own.
    let width = std::env::var("PATCHBAY_WIDTH")
        .ok()
        .filter(|_| cfg!(feature = "screenshot"))
        .and_then(|width| width.parse().ok())
        .unwrap_or(1000.);
    let centered = WindowBounds::Windowed(Bounds::centered(None, size(px(width), px(660.)), cx));
    let restored = remembered && !cfg!(feature = "screenshot");
    let bounds = restored.then(|| restore::bounds(cx)).flatten();
    let options = WindowOptions {
        window_bounds: Some(bounds.unwrap_or(centered)),
        window_min_size: Some(size(px(820.), px(420.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Patchbay".into()),
            ..gpui_kit::component::TitleBar::title_bar_options()
        }),
        // Captures run hidden, so they never take over the screen.
        show: !cfg!(feature = "screenshot"),
        focus: !cfg!(feature = "screenshot"),
        ..gpui_kit::component::TitleBar::window_options()
    };
    // Back in the Dock, if it left with the last window.
    crate::dock::show(cx);
    match gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| build(window, cx))) {
        Ok((handle, _view)) => Some(handle),
        Err(error) => {
            tracing::error!("no window: {error}");
            None
        }
    }
}

pub struct MainView {
    focus: FocusHandle,
    card: Option<Card>,
    pub place: Place,
    pub servers: Vec<ServerStatus>,
    pub clients: Vec<ClientRow>,
    /// The server or client chosen in the list.
    pub server: Option<String>,
    pub client: Option<Client>,
    /// A server being added or changed, shown in place of the chosen one.
    pub editor: Option<Editor>,
    /// Servers being chosen to export, shown in place of the chosen one.
    pub exporting: Option<share::Exporting>,
    /// What the clients have, being chosen to import, shown in place of the chosen server.
    pub importing: Option<import::Importing>,
    /// The skills on this Mac, the one chosen, and any being added.
    pub skills: skills::SkillsState,
    /// The agent definitions and the instructions on this Mac, the ones chosen, and any being added.
    pub agents: definitions::DefinitionsState,
    pub instructions: definitions::DefinitionsState,
    /// Herdr mods and layouts on this Mac, the one chosen, cached static audits, and check outcomes.
    pub herdr: herdr::HerdrState,
    /// Teams being subscribed to, and the changes teams have waiting to be looked at.
    pub teams: teams::TeamsState,
    /// The manifests' profiles, `default` first.
    profiles: Vec<String>,
    /// Each profile's servers.
    pub profile_servers: BTreeMap<String, Vec<String>>,
    problems: Vec<String>,
    /// A secret field for each Keychain account a server is waiting for.
    secrets: BTreeMap<String, Entity<InputState>>,
    /// Servers whose sign-in is open in the browser.
    signing_in: BTreeSet<String>,
    /// Servers whose secrets are shown to be replaced, as a wrong or expired key is.
    replacing: BTreeSet<String>,
    /// A client whose own servers the editor is adding, to take out of it once they're added.
    pub taking_over: Option<clients::TakingOver>,
    /// A field at the top of each place's list, narrowing it to what matches.
    filters: Filters,
    /// The patch bay: its Cables, hanging from frame to frame, and any being dragged.
    rack: rack::Rack,
    _fields: Vec<Subscription>,
    _filters: Vec<Subscription>,
    _watch: Task<()>,
    /// Checks the teams' repositories every so often, while `checking_teams` says so.
    _teams: Task<()>,
    checking_teams: bool,
    _appearance: Subscription,
    _bounds: Subscription,
    _settings: Subscription,
    /// The tour, while it runs over the window.
    tour: Option<(Entity<typecase::tour::Tour>, Subscription)>,
}

impl MainView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let appearance = theme::follow_system(window, cx);
        let bounds =
            cx.observe_window_bounds(window, |_, window, cx| restore::remember(window, cx));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // The gateway says when anything changes; the window reads it again then.
        let watch = match cx.try_global::<Running>() {
            Some(running) => {
                let mut changes = running.gateway.subscribe();
                cx.spawn_in(window, async move |this, cx| {
                    while changes.changed().await.is_ok() {
                        if this
                            .update_in(cx, |this, window, cx| this.sync(window, cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                })
            }
            None => Task::ready(()),
        };
        let filter = |placeholder: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let filters = Filters {
            servers: filter(
                t!("Filter (is:waiting, is:write, team:…)").into_owned(),
                window,
                cx,
            ),
            clients: filter(t!("Filter").into_owned(), window, cx),
            skills: filter(t!("Filter").into_owned(), window, cx),
            agents: filter(t!("Filter").into_owned(), window, cx),
            instructions: filter(t!("Filter").into_owned(), window, cx),
            herdr: filter(t!("Filter").into_owned(), window, cx),
        };
        // The list follows what's typed; Return gives the keyboard back to the window and its keys.
        let follow = |field: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>| {
            cx.subscribe_in(
                field,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.focus.focus(window, cx),
                    _ => {}
                },
            )
        };
        let filter_subscriptions = vec![
            follow(&filters.servers, window, cx),
            follow(&filters.clients, window, cx),
            follow(&filters.skills, window, cx),
            follow(&filters.agents, window, cx),
            follow(&filters.instructions, window, cx),
            follow(&filters.herdr, window, cx),
        ];
        let mut view = Self {
            focus,
            card: None,
            place: if crate::settings::current(cx).patch_bay {
                Place::PatchBay
            } else {
                Place::Servers
            },
            servers: Vec::new(),
            clients: Vec::new(),
            server: None,
            client: None,
            editor: None,
            exporting: None,
            importing: None,
            skills: skills::SkillsState::default(),
            agents: definitions::DefinitionsState::default(),
            instructions: definitions::DefinitionsState::default(),
            herdr: herdr::HerdrState::default(),
            teams: teams::TeamsState::default(),
            profiles: Vec::new(),
            profile_servers: BTreeMap::new(),
            problems: Vec::new(),
            secrets: BTreeMap::new(),
            signing_in: BTreeSet::new(),
            replacing: BTreeSet::new(),
            taking_over: None,
            filters,
            rack: rack::Rack::default(),
            _fields: Vec::new(),
            _filters: filter_subscriptions,
            _watch: watch,
            _teams: Task::ready(()),
            checking_teams: false,
            _appearance: appearance,
            _bounds: bounds,
            // A skills folder chosen in Settings changes where each client's skills are, so they're read again.
            _settings: cx.observe_global_in::<crate::settings::Prefs>(
                window,
                |this, window, cx| {
                    this.sync_skills(cx);
                    this.sync_herdr(cx);
                    this.follow_team_checks(window, cx);
                },
            ),
            tour: None,
        };
        view.sync(window, cx);
        view.follow_team_checks(window, cx);
        view
    }

    /// Starts or stops checking the teams every hour, as Settings says. Not in a test, which checks teams itself; a
    /// capture's team is a repository on this Mac.
    fn follow_team_checks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = cx
            .try_global::<Running>()
            .is_some_and(|running| running.background)
            && crate::settings::current(cx).check_teams;
        if wanted == self.checking_teams {
            return;
        }
        self.checking_teams = wanted;
        self._teams = if wanted {
            Self::watch_teams(window, cx)
        } else {
            Task::ready(())
        };
    }

    /// Reads the gateway and the clients' configs again: what's chosen stays chosen while it's there, a client
    /// given an entry for each server follows the servers, and each secret newly wanted gets a field.
    pub fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(running) = cx.try_global::<Running>() else {
            return;
        };
        self.servers = running.gateway.statuses();
        self.problems = running.gateway.problems();
        self.profile_servers = running.gateway.profiles();
        let mut profiles: Vec<String> = self.profile_servers.keys().cloned().collect();
        profiles.sort_by_key(|profile| (profile != "default", profile.clone()));
        self.profiles = profiles;
        if self
            .server
            .as_ref()
            .is_none_or(|name| !self.servers.iter().any(|server| &server.name == name))
        {
            self.server = self.servers.first().map(|server| server.name.clone());
        }
        self.sync_clients(cx);
        if self.client.is_none() {
            self.client = self
                .clients
                .iter()
                .find(|row| row.installed)
                .map(|row| row.client);
        }
        self.sync_secret_fields(window, cx);
        self.sync_skills(cx);
        self.sync_all_definitions(cx);
        self.sync_herdr(cx);
        cx.notify();
    }

    /// Does what a menu item or a shortcut named: the Commands that are this view's own, then the rest.
    fn run(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        match name {
            "servers.add" => self.start_editing(Editing::New, window, cx),
            "servers.add-team" => self.start_editing(Editing::Team, window, cx),
            "teams.subscribe" => self.start_subscribing(false, window, cx),
            "teams.subscribe-litellm" => self.start_subscribing(true, window, cx),
            "teams.init" => self.init_team_repo(window, cx),
            "teams.check" => self.check_teams(true, window, cx),
            "teams.review" => self.review_teams(window, cx),
            "servers.export" => self.start_export(window, cx),
            "servers.import" => self.start_import(cx),
            "servers.import-catalog" => self.import_catalog_json(window, cx),
            "servers.export-catalog" => self.export_catalog_json(window, cx),
            "clients.take-over" => self.start_taking_over(window, cx),
            "clients.connect" => self.power_chosen_client(true, window, cx),
            "clients.disconnect" => self.power_chosen_client(false, window, cx),
            "clients.layout-one" => self.lay_out_chosen_client(Layout::OneEntry, window, cx),
            "clients.layout-separate" => self.lay_out_chosen_client(Layout::PerServer, window, cx),
            "clients.layout-compact" => self.lay_out_chosen_client(Layout::Compact, window, cx),
            "servers.remove-team" => self.remove_chosen_team(window, cx),
            "servers.change" => self.act_on_chosen_server(ServerAction::Edit, window, cx),
            "servers.restart" => self.act_on_chosen_server(ServerAction::Restart, window, cx),
            "servers.remove" => self.act_on_chosen_server(ServerAction::Remove, window, cx),
            "servers.turn-on" => self.act_on_chosen_server(ServerAction::TurnOn, window, cx),
            "servers.turn-off" => self.act_on_chosen_server(ServerAction::TurnOff, window, cx),
            "servers.sign-in" => self.act_on_chosen_server(ServerAction::SignIn, window, cx),
            "servers.sign-out" => self.act_on_chosen_server(ServerAction::SignOut, window, cx),
            "servers.change-key" => self.act_on_chosen_server(ServerAction::ChangeKey, window, cx),
            "servers.reload" => self.reload(window, cx),
            "servers.edit" => edit_manifest(cx),
            "gateway.copy-url" => self.copy_url(window, cx),
            "view.patch-bay" => self.show(Place::PatchBay, cx),
            "view.servers" => self.show(Place::Servers, cx),
            "view.clients" => self.show(Place::Clients, cx),
            "view.skills" => self.show(Place::Skills, cx),
            "view.agents" => self.show(Place::Agents, cx),
            "view.instructions" => self.show(Place::Instructions, cx),
            "view.herdr" => self.show(Place::Herdr, cx),
            "view.filter" => self.focus_filter(window, cx),
            "skills.take-over" => self.take_over_skills(skills::Which::Chosen, window, cx),
            "skills.take-over-all" => self.take_over_skills(skills::Which::Every, window, cx),
            "skills.add" => self.start_adding_skills(window, cx),
            "skills.check" => self.check_skills(
                Vec::new(),
                patchbay_core::skills::Checking::Report,
                window,
                cx,
            ),
            "skills.update" => self.update_skills(None, window, cx),
            "skills.update-chosen" => self.update_chosen_skill(window, cx),
            "skills.edit" => self.edit_chosen_skill(window, cx),
            "skills.remove" => self.remove_chosen_skill(false, window, cx),
            "agents.add" => self.start_adding_definitions(Kind::Agent, window, cx),
            "agents.check" => self.check_definitions(
                Kind::Agent,
                Vec::new(),
                patchbay_core::definitions::Checking::Report,
                window,
                cx,
            ),
            "agents.update" => self.update_definitions(Kind::Agent, None, window, cx),
            "agents.update-chosen" => self.update_chosen_definition(Kind::Agent, window, cx),
            "agents.remove" => self.remove_chosen_definition(Kind::Agent, window, cx),
            "instructions.add" => self.start_adding_definitions(Kind::Instruction, window, cx),
            "instructions.check" => self.check_definitions(
                Kind::Instruction,
                Vec::new(),
                patchbay_core::definitions::Checking::Report,
                window,
                cx,
            ),
            "instructions.update" => self.update_definitions(Kind::Instruction, None, window, cx),
            "instructions.update-chosen" => {
                self.update_chosen_definition(Kind::Instruction, window, cx)
            }
            "instructions.remove" => self.remove_chosen_definition(Kind::Instruction, window, cx),
            "herdr.add" => self.start_adding_herdr(window, cx),
            "herdr.check" => self.check_herdr_updates(window, cx),
            "herdr.update" => self.update_herdr(None, Vec::new(), window, cx),
            "herdr.update-chosen" => self.update_chosen_herdr(window, cx),
            "herdr.verify" => self.verify_chosen_herdr_mod(window, cx),
            "herdr.verify-all" => self.verify_all_herdr_mods(window, cx),
            "herdr.remove" => self.remove_chosen_herdr(window, cx),
            "app.palette" => self.open_palette(window, cx),
            "app.keys" => self.open_keys(window, cx),
            "app.tour" => self.begin_tour(window, cx),
            _ => {
                let ran = commands::run(name, window, cx);
                debug_assert!(ran || !COMMANDS.contains(&name), "{name} has no case here");
            }
        }
    }

    pub fn show(&mut self, place: Place, cx: &mut Context<Self>) {
        self.place = place;
        self.rack.stop_dragging();
        cx.notify();
    }

    /// The place shown: the one chosen, or Servers in place of the patch bay while that's turned off.
    pub fn shown(&self, cx: &App) -> Place {
        match self.place {
            Place::PatchBay if !crate::settings::current(cx).patch_bay => Place::Servers,
            place => place,
        }
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        reload_gateway(cx);
        Toast::new(t!("Read your servers again"))
            .key("reload")
            .show(window, cx);
    }

    fn copy_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = cx.try_global::<Running>().and_then(Running::url) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(url));
        Toast::new(t!("Copied the gateway's URL"))
            .key("copy")
            .show(window, cx);
    }

    /// Shows the palette over the window. What's chosen runs here, as if from its menu, once the palette has gone
    /// and given focus back.
    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let palette = cx
            .new(|cx| CommandPalette::new(&t!("Run a command…"), palette::commands(), window, cx));
        cx.subscribe_in(
            &palette,
            window,
            |this, _, event: &PaletteEvent, window, cx| match event {
                PaletteEvent::Run(name) => {
                    this.close_card(cx);
                    this.run(&name.clone(), window, cx);
                }
                PaletteEvent::Dismissed => this.close_card(cx),
                _ => {}
            },
        )
        .detach();
        self.card = Some(Card::Palette(palette));
        cx.notify();
    }

    /// Shows Keys over the window: every key, by its menu, narrowed by typing.
    fn open_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys = cx.new(|cx| KeyHelp::new(&t!("Keys"), about::key_sections(), window, cx));
        cx.subscribe_in(&keys, window, |this, _, _: &HelpEvent, _, cx| {
            this.close_card(cx)
        })
        .detach();
        self.card = Some(Card::Keys(keys));
        cx.notify();
    }

    fn close_card(&mut self, cx: &mut Context<Self>) {
        self.card = None;
        cx.notify();
    }

    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let running = cx.try_global::<Running>();
        let connected = self.clients.iter().filter(|row| row.connected()).count();
        let waiting = self
            .servers
            .iter()
            .filter(|server| {
                matches!(
                    server.status,
                    Status::NeedsSecret { .. } | Status::NeedsSignIn | Status::Failed { .. }
                )
            })
            .count();
        let shown = self.shown(cx);
        let patch_bay = crate::settings::current(cx).patch_bay;
        let cables: usize = self
            .rack_clients()
            .iter()
            .map(|row| self.given(row).len())
            .sum();
        let place = |place: Place, label: String, count: usize, cx: &Context<Self>| {
            shell::sidebar_row(shown == place, cx)
                .id(SharedString::from(format!("place-{place:?}")))
                .child(label)
                .child(shell::count(count, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.show(place, cx)))
        };
        let (dot_color, gateway_line, gateway_error) =
            match running.map(|running| (&running.listening, running.url())) {
                Some((Ok(_), Some(url))) => (theme.success, url, false),
                Some((Err(error), _)) => (
                    theme.danger,
                    t!("Not listening: %{error}", error = error).into_owned(),
                    true,
                ),
                _ => (theme.warning, t!("Starting…").into_owned(), false),
            };
        let mut alerts = v_flex().gap_0p5().px_2().pb_1();
        if waiting > 0 {
            let hover = theme.list_hover;
            alerts = alerts.child(
                h_flex()
                    .id("sidebar-waiting")
                    .gap_1p5()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .hover(move |this| this.bg(hover))
                    .child(div().size(px(6.)).rounded_full().bg(theme.warning))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.warning)
                            .child(t!("%{count} need you", count = waiting).into_owned()),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.show_waiting(window, cx))),
            );
        }
        let team_updates = self.teams.updates.len();
        if team_updates > 0 {
            let hover = theme.list_hover;
            let label = match team_updates {
                1 => t!("A team has changed").into_owned(),
                count => t!("%{count} teams have changed", count = count).into_owned(),
            };
            alerts = alerts.child(
                h_flex()
                    .id("sidebar-team-updates")
                    .gap_1p5()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .hover(move |this| this.bg(hover))
                    .child(div().size(px(6.)).rounded_full().bg(theme.warning))
                    .child(div().text_sm().text_color(theme.warning).child(label))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.run("teams.review", window, cx)),
                    ),
            );
        }
        v_flex()
            .flex_none()
            .w(rems(SIDEBAR_WIDTH))
            .h_full()
            .child(
                v_flex().flex_1().gap_0p5().px_2().pt_1().child(
                    v_flex()
                        .gap_0p5()
                        .tour_target("places")
                        .when(patch_bay, |this| {
                            this.child(place(
                                Place::PatchBay,
                                t!("Patch Bay").into_owned(),
                                cables,
                                cx,
                            ))
                        })
                        .child(place(
                            Place::Servers,
                            t!("Servers").into_owned(),
                            self.servers.len(),
                            cx,
                        ))
                        .child(place(
                            Place::Clients,
                            t!("Clients").into_owned(),
                            connected,
                            cx,
                        ))
                        .child(place(
                            Place::Skills,
                            t!("Skills").into_owned(),
                            self.skills.list.len(),
                            cx,
                        ))
                        .child(place(
                            Place::Agents,
                            t!("Agents").into_owned(),
                            self.agents.list.len(),
                            cx,
                        ))
                        .child(place(
                            Place::Instructions,
                            t!("Instructions").into_owned(),
                            self.instructions.list.len(),
                            cx,
                        ))
                        .child(place(
                            Place::Herdr,
                            t!("Herdr").into_owned(),
                            self.herdr_visible_count(),
                            cx,
                        )),
                ),
            )
            .child(
                v_flex()
                    .tour_target("gateway")
                    .when(waiting > 0 || team_updates > 0, |this| this.child(alerts))
                    .child(
                        h_flex().px_2().pb_1().child(
                            Button::new("copy-url")
                                .ghost()
                                .xsmall()
                                .label(t!("Copy Gateway URL").into_owned())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.run("gateway.copy-url", window, cx);
                                })),
                        ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .px_3()
                            .py_2()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(div().flex_none().size(px(7.)).rounded_full().bg(dot_color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(if gateway_error {
                                        theme.danger
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .child(gateway_line),
                            ),
                    ),
            )
    }

    /// Jumps to Servers filtered to those waiting for a key, sign-in, or fix.
    fn show_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.place = Place::Servers;
        self.editor = None;
        self.exporting = None;
        self.importing = None;
        self.teams.subscribing = None;
        self.teams.reviewing = None;
        self.filters.servers.update(cx, |input, cx| {
            input.set_value("is:waiting".to_string(), window, cx);
        });
        if let Some(first) = self.servers.iter().find(|server| {
            matches!(
                server.status,
                Status::NeedsSecret { .. } | Status::NeedsSignIn | Status::Failed { .. }
            )
        }) {
            self.server = Some(first.name.clone());
        }
        cx.notify();
    }

    /// Steps the chosen row up (-1) or down (1) in the active place's filtered list.
    fn step_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let step = |len: usize, current: Option<usize>| -> Option<usize> {
            if len == 0 {
                return None;
            }
            Some(match current {
                Some(at) => (at as isize + delta).clamp(0, (len - 1) as isize) as usize,
                None if delta >= 0 => 0,
                None => len - 1,
            })
        };
        match self.shown(cx) {
            Place::PatchBay | Place::Agents | Place::Instructions | Place::Herdr => {}
            Place::Servers => {
                let query = Query::servers(&self.filter_text(Place::Servers, cx));
                let names: Vec<String> = self
                    .servers
                    .iter()
                    .filter(|server| query.keeps_server(server))
                    .map(|server| server.name.clone())
                    .collect();
                let current = self
                    .server
                    .as_deref()
                    .and_then(|chosen| names.iter().position(|name| name == chosen));
                if let Some(next) = step(names.len(), current) {
                    self.choose_server(&names[next], cx);
                }
            }
            Place::Clients => {
                let clients: Vec<Client> = self
                    .ordered_clients(cx)
                    .into_iter()
                    .map(|row| row.client)
                    .collect();
                let current = self
                    .client
                    .and_then(|chosen| clients.iter().position(|client| *client == chosen));
                if let Some(next) = step(clients.len(), current) {
                    self.client = Some(clients[next]);
                    cx.notify();
                }
            }
            Place::Skills => {
                let folders = self.ordered_skills(cx);
                let current = self
                    .skills
                    .chosen
                    .as_deref()
                    .and_then(|chosen| folders.iter().position(|folder| folder == chosen));
                if let Some(next) = step(folders.len(), current) {
                    self.skills.chosen = Some(folders[next].clone());
                    self.skills.adding = None;
                    cx.notify();
                }
            }
        }
    }

    /// A panel's heading row: its title, and what it offers on the right.
    fn panel_header(&self, title: impl Into<SharedString>, cx: &Context<Self>) -> Div {
        h_flex()
            .flex_none()
            .justify_between()
            .gap_2()
            .px_3()
            .h(rems(36. / 13.))
            .border_b_1()
            .border_color(cx.theme().border)
            // The title gives way to what's beside it, so a button is never pushed out of a narrow panel.
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_semibold()
                    .child(title.into()),
            )
    }

    /// A panel's heading with something beside its title, such as the state of what it shows.
    fn panel_header_beside(
        &self,
        title: impl Into<SharedString>,
        beside: impl IntoElement,
        cx: &Context<Self>,
    ) -> Div {
        h_flex()
            .flex_none()
            .justify_between()
            .gap_2()
            .px_3()
            .h(rems(36. / 13.))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .min_w_0()
                    .child(div().font_semibold().truncate().child(title.into()))
                    .child(beside),
            )
    }
}

/// The width of a detail panel's labels, in rems: 84 points.
const LABEL_WIDTH: f32 = 84. / 13.;

/// A row of a detail panel, as a form has them: a short label on the left, what it's about on the right.
fn field(label: impl Into<SharedString>, content: impl IntoElement, cx: &App) -> Div {
    h_flex()
        .items_start()
        .gap_4()
        .child(
            div()
                .flex_none()
                .w(rems(LABEL_WIDTH))
                .pt(rems(2. / 13.))
                .text_base()
                .text_color(cx.theme().muted_foreground)
                .child(label.into()),
        )
        .child(div().flex_1().min_w_0().child(content))
}

/// The filter field over each place's list.
struct Filters {
    servers: Entity<InputState>,
    clients: Entity<InputState>,
    skills: Entity<InputState>,
    agents: Entity<InputState>,
    instructions: Entity<InputState>,
    herdr: Entity<InputState>,
}

impl MainView {
    /// The filter over `place`'s list; the patch bay has no list, and so none.
    fn filter_for(&self, place: Place) -> Option<&Entity<InputState>> {
        match place {
            Place::PatchBay => None,
            Place::Servers => Some(&self.filters.servers),
            Place::Clients => Some(&self.filters.clients),
            Place::Skills => Some(&self.filters.skills),
            Place::Agents => Some(&self.filters.agents),
            Place::Instructions => Some(&self.filters.instructions),
            Place::Herdr => Some(&self.filters.herdr),
        }
    }

    /// What's typed in `place`'s filter.
    fn filter_text(&self, place: Place, cx: &App) -> String {
        self.filter_for(place)
            .map(|filter| filter.read(cx).value().trim().to_string())
            .unwrap_or_default()
    }

    /// The filter field, under a list's heading.
    fn filter_field(&self, place: Place, cx: &App) -> Div {
        div()
            .flex_none()
            .px_2()
            .py_1p5()
            .border_b_1()
            .border_color(cx.theme().border)
            .children(
                self.filter_for(place)
                    .map(|field| small_field(field).cleanable(true)),
            )
            .tour_target("filter")
    }

    /// Puts the keyboard in the filter of the place shown.
    fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(filter) = self.filter_for(self.shown(cx)) {
            filter.read(cx).focus_handle(cx).focus(window, cx);
        }
    }
}

/// A one-line field at the kit's small size. The kit's Input fills whatever height it's offered, so it's given one.
fn small_field(state: &Entity<InputState>) -> Input {
    Input::new(state).small().h(rems(24. / 13.))
}

/// A line saying what a choice means, small and quiet under it.
fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown(cx);
        let columns = shell::columns(Lead::Sidebar).child(self.sidebar(cx));
        let columns = match shown {
            Place::PatchBay => columns.child(
                shell::panel(false, cx)
                    .flex_1()
                    .child(self.patch_bay(window, cx))
                    .tour_target("rack"),
            ),
            Place::Servers
            | Place::Clients
            | Place::Skills
            | Place::Agents
            | Place::Instructions
            | Place::Herdr => {
                let (list, detail) = match shown {
                    Place::Clients => (self.client_list(cx), self.client_detail(cx)),
                    Place::Skills => (self.skill_list(cx), self.skill_detail(cx)),
                    Place::Agents => (
                        self.definition_list(Kind::Agent, cx),
                        self.definition_detail(Kind::Agent, cx),
                    ),
                    Place::Instructions => (
                        self.definition_list(Kind::Instruction, cx),
                        self.definition_detail(Kind::Instruction, cx),
                    ),
                    Place::Herdr => (self.herdr_list(cx), self.herdr_detail(cx)),
                    _ => (self.server_list(cx), self.server_detail(cx)),
                };
                columns
                    .child(
                        shell::panel(false, cx)
                            .flex_none()
                            .w(rems(LIST_WIDTH))
                            .child(list)
                            .tour_target("list"),
                    )
                    .child(
                        shell::panel(false, cx)
                            .flex_1()
                            .child(detail)
                            .tour_target("detail"),
                    )
            }
        };
        shell::window(cx)
            .relative()
            .track_focus(&self.focus)
            // The view's own keys only while it has focus itself: a binding here would otherwise take its letter
            // before a text field inside the view sees it.
            .key_context(if self.focus.is_focused(window) {
                CONTEXT
            } else {
                "Typing"
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if !this.focus.is_focused(window) || this.card.is_some() || this.tour.is_some() {
                    return;
                }
                let mods = &event.keystroke.modifiers;
                if mods.platform || mods.control || mods.alt {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "up" | "k" => {
                        this.step_selection(-1, cx);
                        cx.stop_propagation();
                    }
                    "down" | "j" => {
                        this.step_selection(1, cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .on_action(cx.listener(|this, action: &RunAction, window, cx| {
                this.run(action.name, window, cx);
            }))
            .child(shell::title_bar(cx).child("Patchbay"))
            .child(columns)
            // Last, so it's over everything; a click outside it closes it.
            .when_some(self.card.as_ref(), |this, card| {
                let card = match card {
                    Card::Palette(palette) => palette.clone().into_any_element(),
                    Card::Keys(keys) => keys.clone().into_any_element(),
                };
                this.child(
                    overlay(card).on_dismiss(cx.listener(|this, _, _, cx| this.close_card(cx))),
                )
            })
            // Last, so it's over everything else.
            .children(self.tour.as_ref().map(|(tour, _)| tour.clone()))
    }
}

/// A row of a list panel: the chosen one in the list's selection colour.
fn list_row(chosen: bool, cx: &App) -> Div {
    let theme = cx.theme();
    let hover = theme.list_hover;
    h_flex()
        .gap_2()
        .px_3()
        .py_2()
        .cursor_pointer()
        .when(chosen, |row| row.bg(theme.list_active))
        .when(!chosen, |row| row.hover(move |row| row.bg(hover)))
}

/// Something in a detail panel: a small heading and what's under it.
fn section(title: impl Into<SharedString>, cx: &App) -> Div {
    v_flex().gap_2().child(
        div()
            .text_sm()
            .font_semibold()
            .text_color(cx.theme().muted_foreground)
            .child(title.into()),
    )
}

/// Asks the gateway to read the manifests again and start what it can.
fn reload_gateway(cx: &App) {
    let Some(running) = cx
        .try_global::<Running>()
        .filter(|running| running.background)
    else {
        return;
    };
    let gateway = running.gateway.clone();
    running.spawn(async move {
        gateway.reload().await;
        gateway.start_all().await;
    });
}

/// Opens the person's manifest in their text editor.
fn edit_manifest(cx: &App) {
    let path = cx
        .try_global::<Running>()
        .map(|running| running.gateway.home().manifest());
    if let Some(path) = path {
        let _ = std::process::Command::new("open")
            .arg("-t")
            .arg(path)
            .status();
    }
}

/// The home folder whose clients the window shows: see [`Running::client_home`].
fn client_home(cx: &App) -> PathBuf {
    cx.try_global::<Running>()
        .map_or_else(|| PathBuf::from("."), |running| running.client_home.clone())
}

#[cfg(test)]
mod tests;
