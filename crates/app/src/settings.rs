//! The Settings window (⌘,) and the settings behind it, which `patchbay_core::Settings` keeps in
//! `~/.config/patchbay/config.toml` (`patchbay_core::Home::settings`). `PATCHBAY_SETTINGS` points somewhere else.
//! The window is Typecase's frame, a sidebar of sections; its Appearance section is Typecase's theme picker.

use std::path::{Path, PathBuf};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Selectable as _, Sizable as _, StyledExt as _,
    button::Button, button::ButtonVariants as _, h_flex, switch::Switch, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use patchbay_core::clients::Client;
use patchbay_core::{Settings, step_text_scale};
use rust_i18n::t;
use typecase::settings::{Section, SettingsFrame};

use crate::login_item;
use crate::shortcuts::RunAction;
use crate::update;
use crate::{commands, theme};

/// The settings, where they're kept, and the Settings window if it's open.
pub(crate) struct Prefs {
    settings: Settings,
    path: Option<PathBuf>,
    window: Option<AnyWindowHandle>,
}

impl Global for Prefs {}

/// A file the app keeps between runs, `name` in Application Support: `state.toml`, `data.sqlite`; or
/// `settings.toml`, the settings, which are in the config folder instead. They go beside `PATCHBAY_SETTINGS` when
/// that's set. Captures keep none otherwise, so a frame never depends on, or changes, what's kept.
pub fn file(name: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PATCHBAY_SETTINGS") {
        let path = PathBuf::from(path);
        return Some(match name {
            "settings.toml" => path,
            _ => path.with_file_name(name),
        });
    }
    if cfg!(feature = "screenshot") {
        return None;
    }
    let home = patchbay_core::Home::from_env();
    Some(match name {
        "settings.toml" => home.settings(),
        _ => home.root().join(name),
    })
}

/// Reads the settings and shows the theme they choose. After `theme::init`, before any window opens.
pub fn init(cx: &mut App) {
    init_at(file("settings.toml"), cx);
}

/// [`init`], with the settings kept at `path`, or nowhere.
pub(crate) fn init_at(path: Option<PathBuf>, cx: &mut App) {
    let settings = path.as_deref().map(Settings::load).unwrap_or_default();
    update::set_beta(settings.beta_updates);
    theme::set_text_scale(settings.text_scale, cx);
    typecase::theme::apply(theme::from_settings(&settings), cx);
    cx.set_global(Prefs {
        settings,
        path,
        window: None,
    });
    // The picker in Settings and View ▸ Dark Mode change the theme through Typecase, which says so here.
    typecase::theme::on_change(cx, |shown, cx| {
        change(cx, |settings| theme::into_settings(shown, settings))
    });
}

/// The settings as they stand, or the defaults before [`init`].
pub fn current(cx: &App) -> Settings {
    cx.try_global::<Prefs>()
        .map(|prefs| prefs.settings.clone())
        .unwrap_or_default()
}

/// Changes the settings, saves them, and redraws every window with them.
fn change(cx: &mut App, edit: impl FnOnce(&mut Settings)) {
    let mut settings = current(cx);
    edit(&mut settings);
    let Some(prefs) = cx.try_global::<Prefs>() else {
        return;
    };
    if prefs.settings == settings {
        return;
    }
    let prefs = cx.global_mut::<Prefs>();
    prefs.settings = settings;
    if let Some(path) = &prefs.path {
        save(&prefs.settings, path);
    }
    cx.refresh_windows();
}

fn save(settings: &Settings, path: &Path) {
    if let Err(error) = settings.save(path) {
        tracing::warn!("settings not saved to {}: {error}", path.display());
    }
}

/// The shortcut that brings Patchbay forward from any app, as the settings file writes it.
pub fn current_hotkey(cx: &App) -> String {
    current(cx).hotkey
}

/// Keeps the shortcut that brings Patchbay forward; `menu_bar::change` gives it to macOS.
pub fn set_hotkey(written: String, cx: &mut App) {
    change(cx, |settings| settings.hotkey = written);
}

/// Whether Patchbay leaves the Dock while no window is open; with one open now, it stays until that closes.
pub fn set_hide_dock(on: bool, cx: &mut App) {
    change(cx, |settings| settings.hide_dock = on);
}

/// Links skills for `client` into `folder` from now on, or with none, into the folder it usually reads.
pub fn set_skills_folder(client: Client, folder: Option<PathBuf>, cx: &mut App) {
    change(cx, |settings| match folder {
        Some(folder) => {
            settings
                .skills_folders
                .insert(client.slug().to_string(), shown_path(&folder, &user_home()));
        }
        None => {
            settings.skills_folders.remove(client.slug());
        }
    });
}

/// `path`, with `home` as `~`, as the settings file keeps it and Settings shows it.
fn shown_path(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

fn user_home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

pub fn set_herdr_home(folder: Option<PathBuf>, cx: &mut App) {
    change(cx, |settings| {
        settings.herdr_home = folder.map(|path| shown_path(&path, &user_home()));
    });
}

pub fn set_herdr_app_bin(binary: Option<PathBuf>, cx: &mut App) {
    change(cx, |settings| {
        settings.herdr_app_bin = binary.map(|path| shown_path(&path, &user_home()));
    });
}

fn choose_herdr_home(cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(t!("Choose").into_owned().into()),
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = chosen.await else {
            return;
        };
        if let Some(folder) = paths.into_iter().next() {
            cx.update(|cx| set_herdr_home(Some(folder), cx));
        }
    })
    .detach();
}

fn choose_herdr_app_bin(cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t!("Choose").into_owned().into()),
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = chosen.await else {
            return;
        };
        if let Some(file) = paths.into_iter().next() {
            cx.update(|cx| set_herdr_app_bin(Some(file), cx));
        }
    })
    .detach();
}

/// Asks for a folder to link `client`'s skills into.
fn choose_skills_folder(client: Client, cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(t!("Choose").into_owned().into()),
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = chosen.await else {
            return;
        };
        if let Some(folder) = paths.into_iter().next() {
            cx.update(|cx| set_skills_folder(client, Some(folder), cx));
        }
    })
    .detach();
}

/// Shows or hides the servers on the patch bay, or with `RackSection::Skills`, the skills.
pub fn toggle_patch_bay(section: RackSection, cx: &mut App) {
    change(cx, |settings| match section {
        RackSection::Servers => settings.patch_bay_servers = !settings.patch_bay_servers,
        RackSection::Skills => settings.patch_bay_skills = !settings.patch_bay_skills,
    });
}

/// A part of the patch bay that can be hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RackSection {
    Servers,
    Skills,
}

/// Whether the main window checks the teams' repositories every hour.
pub fn set_check_teams(on: bool, cx: &mut App) {
    change(cx, |settings| settings.check_teams = on);
}

/// Whether the main window has the patch bay, and opens on it.
pub fn set_patch_bay(on: bool, cx: &mut App) {
    change(cx, |settings| settings.patch_bay = on);
}

pub fn set_beta_updates(on: bool, cx: &mut App) {
    update::set_beta(on);
    change(cx, |settings| settings.beta_updates = on);
}

/// Makes text a step bigger (1), smaller (-1), or with 0, its actual size.
pub fn step_text(steps: isize, cx: &mut App) {
    change(cx, |settings| {
        settings.text_scale = if steps == 0 {
            patchbay_core::DEFAULT_TEXT_SCALE
        } else {
            step_text_scale(settings.text_scale, steps)
        };
    });
    theme::set_text_scale(current(cx).text_scale, cx);
    cx.refresh_windows();
}

/// Opens the Settings window, or brings it forward if it's open.
pub fn open(cx: &mut App) {
    let open = cx.try_global::<Prefs>().and_then(|prefs| prefs.window);
    if let Some(handle) = open
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let bounds = Bounds::centered(None, size(px(760.), px(600.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(560.), px(360.))),
        is_minimizable: false,
        titlebar: Some(TitlebarOptions {
            title: Some(t!("%{app} Settings", app = "Patchbay").into_owned().into()),
            ..Default::default()
        }),
        show: !cfg!(feature = "screenshot"),
        focus: !cfg!(feature = "screenshot"),
        ..Default::default()
    };
    match gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| SettingsWindow::new(window, cx))
    }) {
        Ok((handle, _)) => {
            if cx.has_global::<Prefs>() {
                cx.global_mut::<Prefs>().window = Some(handle);
            }
        }
        Err(error) => tracing::error!("the Settings window didn't open: {error}"),
    }
}

/// The sections, in the sidebar's order.
fn sections() -> Vec<Section> {
    vec![
        Section::new(t!("General").into_owned(), |_, cx| general(cx))
            .icon(IconName::Settings2)
            .keywords(["text", "size"]),
        Section::appearance(),
        Section::new(t!("Skills").into_owned(), |_, cx| skills(cx))
            .icon(IconName::BookOpen)
            .keywords(["folders", "agents"]),
        Section::new(t!("Herdr").into_owned(), |_, cx| herdr_section(cx))
            .icon(IconName::LayoutDashboard)
            .keywords(["mods", "layouts", "herdr-app", "check"]),
        Section::new(t!("Subscriptions").into_owned(), subscriptions)
            .icon(IconName::Globe)
            .keywords([
                "teams",
                "subscribe",
                "git",
                "repository",
                "check",
                "litellm",
                "key",
            ]),
        Section::new(t!("Updates").into_owned(), |_, cx| updates(cx))
            .icon(IconName::RefreshCw)
            .keywords(["beta", "sparkle"]),
    ]
}

/// The window's root: Typecase's frame, with the app's Commands, so ⌘W and ⌘Q work here too.
pub struct SettingsWindow {
    frame: Entity<SettingsFrame>,
    focus: FocusHandle,
}

impl SettingsWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let frame = cx.new(|cx| {
            #[cfg_attr(
                not(feature = "screenshot"),
                expect(unused_mut, reason = "only shots open on a section")
            )]
            let mut frame = SettingsFrame::new(sections(), window, cx);
            // A shot can't click in this window, since its keys go to the main one, so it names the section to show.
            #[cfg(feature = "screenshot")]
            if let Ok(section) = std::env::var("PATCHBAY_SETTINGS_SECTION") {
                frame.show(&section, cx);
            }
            frame
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.set_global(Recording {
            focus: Some(focus.clone()),
            ..Recording::default()
        });
        Self { frame, focus }
    }

    /// The keys pressed for the shortcut waiting for them: Escape leaves it as it was.
    fn pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !cx
            .try_global::<Recording>()
            .is_some_and(|recording| recording.waiting)
        {
            return;
        }
        cx.stop_propagation();
        let keystroke = &event.keystroke;
        let plain = !(keystroke.modifiers.control
            || keystroke.modifiers.alt
            || keystroke.modifiers.platform);
        let outcome = if keystroke.key == "escape" && plain {
            Ok(())
        } else {
            crate::menu_bar::written(keystroke)
                .and_then(|written| crate::menu_bar::change(&written, cx))
        };
        let recording = cx.global_mut::<Recording>();
        match outcome {
            Ok(()) => {
                recording.waiting = false;
                recording.refused = None;
            }
            // It goes on waiting, to be tried again.
            Err(refused) => recording.refused = Some(refused),
        }
        window.refresh();
    }
}

/// The menu bar shortcut while it's being chosen: waiting for keys, and why the last were refused.
#[derive(Default)]
struct Recording {
    waiting: bool,
    refused: Option<crate::menu_bar::Refused>,
    /// The Settings window's own focus, which takes the keys so no field there does.
    focus: Option<FocusHandle>,
}

impl Global for Recording {}

/// Waits for the shortcut's new keys: the next ones pressed in the Settings window.
fn record_hotkey(window: &mut Window, cx: &mut App) {
    let recording = cx.default_global::<Recording>();
    recording.waiting = true;
    recording.refused = None;
    if let Some(focus) = recording.focus.clone() {
        focus.focus(window, cx);
    }
    window.refresh();
}

impl Render for SettingsWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .track_focus(&self.focus)
            .key_context("Settings")
            // Before any field or binding, so a shortcut being chosen takes the keys, ⌘Q's included.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.pressed(event, window, cx);
            }))
            .on_action(cx.listener(|_, action: &RunAction, window, cx| {
                commands::run(action.name, window, cx);
            }))
            .child(self.frame.clone())
    }
}

/// A titled part of a section.
fn part(title: std::borrow::Cow<str>, body: impl IntoElement) -> impl IntoElement {
    v_flex()
        .gap_2()
        .child(div().text_sm().font_semibold().child(title.into_owned()))
        .child(body)
}

fn text_button(id: &'static str, label: std::borrow::Cow<str>, steps: isize) -> Button {
    Button::new(id)
        .outline()
        .label(label.into_owned())
        .on_click(move |_, _, cx| step_text(steps, cx))
}

fn general(cx: &mut App) -> Div {
    let muted = cx.theme().muted_foreground;
    let settings = current(cx);
    v_flex()
        .p_4()
        .gap_5()
        .child(part(
            t!("Startup"),
            v_flex()
                .gap_2()
                .child(
                    Switch::new("login")
                        .label(t!("Open %{app} at login", app = "Patchbay").into_owned())
                        .checked(login_item::is_on())
                        .on_click(|on, window, _| {
                            if let Err(error) = login_item::set(*on) {
                                tracing::warn!("open at login not changed: {error:#}");
                            }
                            window.refresh();
                        }),
                )
                .child(
                    Switch::new("hide-dock")
                        .label(t!("Leave the Dock while no window is open").into_owned())
                        .checked(settings.hide_dock)
                        .on_click(|on, _, cx| set_hide_dock(*on, cx)),
                )
                .child(
                    Switch::new("patch-bay")
                        .label(t!("Show the patch bay, and open on it").into_owned())
                        .checked(settings.patch_bay)
                        .on_click(|on, _, cx| set_patch_bay(*on, cx)),
                )
                .child(
                    v_flex()
                        .pl_6()
                        .gap_2()
                        .child(
                            Switch::new("patch-bay-servers")
                                .label(t!("Show the servers on it").into_owned())
                                .checked(settings.patch_bay_servers)
                                .disabled(!settings.patch_bay)
                                .on_click(|_, _, cx| toggle_patch_bay(RackSection::Servers, cx)),
                        )
                        .child(
                            Switch::new("patch-bay-skills")
                                .label(t!("Show the skills on it").into_owned())
                                .checked(settings.patch_bay_skills)
                                .disabled(!settings.patch_bay)
                                .on_click(|_, _, cx| toggle_patch_bay(RackSection::Skills, cx)),
                        ),
                )
                .when(login_item::needs_approval(), |this| {
                    this.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(muted)
                                    .child(t!("macOS asks you to allow it first.").into_owned()),
                            )
                            .child(
                                Button::new("login-items")
                                    .outline()
                                    .label(t!("Open Login Items").into_owned())
                                    .on_click(|_, _, _| login_item::open_system_settings()),
                            ),
                    )
                }),
        ))
        .child(part(t!("Menu Bar Shortcut"), hotkey(cx)))
        .child(part(
            t!("Text Size"),
            h_flex()
                .gap_2()
                .items_center()
                .child(text_button("smaller", t!("Smaller"), -1))
                .child(text_button("actual", t!("Actual Size"), 0))
                .child(text_button("bigger", t!("Bigger"), 1))
                .child(
                    div()
                        .pl_2()
                        .text_sm()
                        .text_color(muted)
                        .child(format!("{:.0}%", settings.text_scale * 100.)),
                ),
        ))
        .child(part(
            t!("Getting Started"),
            v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("welcome")
                                .outline()
                                .label(t!("Show Welcome Again").into_owned())
                                .on_click(|_, _, cx| crate::welcome::open(cx)),
                        )
                        .child(
                            Button::new("tour")
                                .outline()
                                .label(t!("Take the Tour").into_owned())
                                .on_click(|_, _, cx| crate::view::run_in_front("app.tour", cx)),
                        ),
                )
                .child(
                    div().text_sm().text_color(muted).child(
                        t!("What Patchbay is and where to start, and a walk through the window. Both are in the Help menu too.")
                            .into_owned(),
                    ),
                ),
        ))
}

/// The shortcut that brings Patchbay forward from any app: its keys on a button, which waits for new ones.
fn hotkey(cx: &mut App) -> Div {
    let theme = cx.theme();
    let (muted, danger) = (theme.muted_foreground, theme.danger);
    let (waiting, refused) = cx
        .try_global::<Recording>()
        .map_or((false, None), |recording| {
            (recording.waiting, recording.refused)
        });
    let label = if waiting {
        t!("Press the keys…").into_owned()
    } else {
        crate::menu_bar::shown(&current(cx).hotkey)
    };
    let hint = match (refused, waiting) {
        (Some(refused), _) => div().text_sm().text_color(danger).child(refused.said()),
        (None, true) => div().text_sm().text_color(muted).child(
            t!("Press the new shortcut, with ⌃, ⌥ or ⌘. Escape leaves it as it was.").into_owned(),
        ),
        (None, false) => div().text_sm().text_color(muted).child(
            t!(
                "Brings %{app} forward from any app, as the menu bar icon does.",
                app = "Patchbay"
            )
            .into_owned(),
        ),
    };
    v_flex()
        .gap_2()
        .child(
            h_flex().child(
                Button::new("hotkey")
                    .outline()
                    .selected(waiting)
                    .label(label)
                    .on_click(|_, window, cx| record_hotkey(window, cx)),
            ),
        )
        .child(hint)
}

/// Every subscription, a team's repository or a LiteLLM proxy, and whether they're checked for changes by themselves. A
/// LiteLLM's key can be replaced here, since it's the one secret all its servers share.
fn subscriptions(window: &mut Window, cx: &mut App) -> Div {
    use patchbay_core::subscription::{Origin, Subscriptions};

    let muted = cx.theme().muted_foreground;
    let settings = current(cx);
    let subscribed = cx
        .try_global::<crate::gateway::Running>()
        .map(|running| Subscriptions::read(running.gateway.home()));
    let rows = match subscribed {
        Some(Ok(subscriptions)) if subscriptions.teams.is_empty() => vec![
            div()
                .text_sm()
                .text_color(muted)
                .child(t!("You haven't subscribed to a team or a LiteLLM.").into_owned())
                .into_any_element(),
        ],
        Some(Ok(subscriptions)) => subscriptions
            .teams
            .into_iter()
            .map(|(folder, team)| {
                let commit: String = team.commit.chars().take(7).collect();
                let followed = match (&team.kind, &team.branch) {
                    (Origin::LiteLlm, _) => t!("LiteLLM, at %{commit}", commit = commit),
                    (Origin::Git, Some(branch)) => {
                        t!("%{branch}, at %{commit}", branch = branch, commit = commit)
                    }
                    (Origin::Git, None) => t!("At %{commit}", commit = commit),
                };
                let row = v_flex()
                    .min_w_0()
                    .gap_1()
                    .child(div().text_sm().child(folder.clone()))
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .truncate()
                            .child(format!("{} · {followed}", team.url)),
                    );
                match team.kind {
                    Origin::LiteLlm => row.child(litellm_key(&folder, window, cx)),
                    Origin::Git => row,
                }
                .into_any_element()
            })
            .collect(),
        Some(Err(error)) => vec![
            div()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(
                    t!(
                        "Couldn't read your subscriptions: %{error}",
                        error = error.to_string()
                    )
                    .into_owned(),
                )
                .into_any_element(),
        ],
        None => Vec::new(),
    };
    v_flex()
        .p_4()
        .gap_5()
        .child(part(
            t!("Changes"),
            v_flex()
                .gap_2()
                .child(
                    Switch::new("check-teams")
                        .label(t!("Check subscriptions for changes when Patchbay opens, and every hour").into_owned())
                        .checked(settings.check_teams)
                        .on_click(|on, _, cx| set_check_teams(*on, cx)),
                )
                .child(
                    h_flex().child(
                        Button::new("check-teams-now")
                            .outline()
                            .label(t!("Check Now").into_owned())
                            .on_click(|_, _, cx| crate::view::run_in_front("teams.check", cx)),
                    ),
                )
                .child(div().text_sm().text_color(muted).child(
                    t!("Nothing a subscription changes reaches you until you've reviewed it, above your servers.")
                        .into_owned(),
                )),
        ))
        .child(part(
            t!("Subscribed"),
            v_flex()
                .gap_4()
                .children(rows)
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("subscribe")
                                .outline()
                                .label(t!("Subscribe to a Team…").into_owned())
                                .on_click(|_, _, cx| crate::view::run_in_front("teams.subscribe", cx)),
                        )
                        .child(
                            Button::new("subscribe-litellm")
                                .outline()
                                .label(t!("Subscribe to LiteLLM…").into_owned())
                                .on_click(|_, _, cx| {
                                    crate::view::run_in_front("teams.subscribe-litellm", cx);
                                }),
                        ),
                ),
        ))
}

/// A LiteLLM subscription's key field, kept while Settings shows it, and what saving it last said.
struct KeyField {
    input: Entity<InputState>,
    said: Option<Result<String, String>>,
    _enter: Subscription,
}

/// A field to replace the key of the LiteLLM kept under `folder`. The key isn't shown, or read from the Keychain to
/// draw this: a new one replaces it.
fn litellm_key(folder: &str, window: &mut Window, cx: &mut App) -> Div {
    let account = patchbay_core::subscription::litellm::account(folder);
    let field = window.use_keyed_state(
        SharedString::from(format!("litellm-key-{folder}")),
        cx,
        |window, cx| {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(true)
                    .placeholder(t!("Paste a new key to replace yours").into_owned())
            });
            let save = account.clone();
            let enter = cx.subscribe_in(
                &input,
                window,
                move |_, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        save_litellm_key(cx.entity(), save.clone(), window, cx);
                    }
                },
            );
            KeyField {
                input,
                said: None,
                _enter: enter,
            }
        },
    );
    let theme = cx.theme();
    let said = match &field.read(cx).said {
        Some(Ok(said)) => Some(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(said.clone()),
        ),
        Some(Err(said)) => Some(div().text_sm().text_color(theme.danger).child(said.clone())),
        None => None,
    };
    let saving = field.clone();
    v_flex()
        .gap_1()
        .child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .child(Input::new(&field.read(cx).input).small().h(rems(24. / 13.))),
                )
                .child(
                    Button::new(SharedString::from(format!("save-key-{folder}")))
                        .xsmall()
                        .outline()
                        .label(t!("Replace Key").into_owned())
                        .on_click(move |_, window, cx| {
                            save_litellm_key(saving.clone(), account.clone(), window, cx);
                        }),
                ),
        )
        .children(said)
}

/// Keeps what's typed in `field` as the key at `account`, through the gateway, which starts the LiteLLM's servers
/// again with it, and empties the field.
fn save_litellm_key(field: Entity<KeyField>, account: String, window: &mut Window, cx: &mut App) {
    let input = field.read(cx).input.clone();
    let key = input.read(cx).value().trim().to_string();
    if key.is_empty() {
        return;
    }
    let Some(running) = cx.try_global::<crate::gateway::Running>() else {
        return;
    };
    let gateway = running.gateway.clone();
    let saving = running.spawn(async move { gateway.set_secret(&account, &key).await });
    window
        .spawn(cx, async move |cx| {
            let said = match saving.await {
                Ok(Ok(())) => Ok(t!("Kept the new key in the Keychain").into_owned()),
                Ok(Err(error)) => {
                    Err(t!("Couldn't keep it: %{error}", error = format!("{error:#}")).into_owned())
                }
                Err(_) => return,
            };
            let _ = cx.update(|window, cx| {
                if said.is_ok() {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                }
                field.update(cx, |field, cx| {
                    field.said = Some(said);
                    cx.notify();
                });
                window.refresh();
            });
        })
        .detach();
}

/// Each client's skills folder, which Patchbay links skills into, and a folder of the person's choosing in its place.
fn skills(cx: &mut App) -> Div {
    let muted = cx.theme().muted_foreground;
    let settings = current(cx);
    let folders = crate::view::skill_folders(cx);
    let rows = patchbay_core::skills::clients_with_skills()
        .into_iter()
        .map(|client| {
            let chosen = settings.skills_folders.contains_key(client.slug());
            let folder = folders
                .client(client)
                .map(|folder| shown_path(&folder, folders.home()))
                .unwrap_or_default();
            let slug = client.slug();
            h_flex()
                .gap_3()
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().child(client.name()))
                        .child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .truncate()
                                .child(if chosen {
                                    folder
                                } else {
                                    t!("%{folder}, as usual", folder = folder).into_owned()
                                }),
                        ),
                )
                .when(chosen, |row| {
                    row.child(
                        Button::new(SharedString::from(format!("skills-usual-{slug}")))
                            .ghost()
                            .label(t!("Use Usual").into_owned())
                            .on_click(move |_, _, cx| set_skills_folder(client, None, cx)),
                    )
                })
                .child(
                    Button::new(SharedString::from(format!("skills-choose-{slug}")))
                        .outline()
                        .label(t!("Choose…").into_owned())
                        .on_click(move |_, _, cx| choose_skills_folder(client, cx)),
                )
        });
    v_flex()
        .p_4()
        .gap_3()
        .child(
            div().text_sm().text_color(muted).child(
                t!("Skills are kept once, in ~/.agents/skills, and linked into each tool's own folder. Choose another for a tool that reads its skills elsewhere. Skills linked already stay where they are, and patchbay skills in a terminal uses the same folders.")
                    .into_owned(),
            ),
        )
        .children(rows)
}

fn herdr_section(cx: &mut App) -> Div {
    let muted = cx.theme().muted_foreground;
    let settings = current(cx);
    let folders = crate::view::herdr_folders(cx);
    let home = user_home();
    let home_chosen = settings.herdr_home.is_some();
    let home_shown = shown_path(&folders.herdr_home, &home);
    let bin_chosen = settings.herdr_app_bin.is_some();
    let bin_shown = folders
        .binary()
        .map(|p| shown_path(&p, &home))
        .unwrap_or_else(|| t!("Not found").into_owned());

    v_flex()
        .p_4()
        .gap_3()
        .child(
            div().text_sm().text_color(muted).child(
                t!("Patchbay manages Herdr mods and layouts in ~/.config/herdr-app and runs herdr-app check on demand. Choose another folder or binary if yours live elsewhere.")
                    .into_owned(),
            ),
        )
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().child(t!("Herdr Home").into_owned()))
                        .child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .truncate()
                                .child(if home_chosen {
                                    home_shown
                                } else {
                                    t!("%{folder}, as usual", folder = home_shown).into_owned()
                                }),
                        ),
                )
                .when(home_chosen, |row| {
                    row.child(
                        Button::new("herdr-home-usual")
                            .ghost()
                            .label(t!("Use Usual").into_owned())
                            .on_click(|_, _, cx| set_herdr_home(None, cx)),
                    )
                })
                .child(
                    Button::new("herdr-home-choose")
                        .outline()
                        .label(t!("Choose…").into_owned())
                        .on_click(|_, _, cx| choose_herdr_home(cx)),
                ),
        )
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().child(t!("herdr-app Binary").into_owned()))
                        .child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .truncate()
                                .child(bin_shown),
                        ),
                )
                .when(bin_chosen, |row| {
                    row.child(
                        Button::new("herdr-bin-usual")
                            .ghost()
                            .label(t!("Use Usual").into_owned())
                            .on_click(|_, _, cx| set_herdr_app_bin(None, cx)),
                    )
                })
                .child(
                    Button::new("herdr-bin-choose")
                        .outline()
                        .label(t!("Choose…").into_owned())
                        .on_click(|_, _, cx| choose_herdr_app_bin(cx)),
                ),
        )
}

fn updates(cx: &mut App) -> Div {
    let muted = cx.theme().muted_foreground;
    let settings = current(cx);
    let sparkle = update::available();
    v_flex()
        .p_4()
        .gap_3()
        .child(
            Switch::new("automatic")
                .label(t!("Check for updates automatically").into_owned())
                .checked(update::automatic())
                .disabled(!sparkle)
                .on_click(|on, window, _| {
                    update::set_automatic(*on);
                    window.refresh();
                }),
        )
        .child(
            Switch::new("beta")
                .label(t!("Get beta versions, which come before a release").into_owned())
                .checked(settings.beta_updates)
                .on_click(|on, _, cx| set_beta_updates(*on, cx)),
        )
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .child(
                    Button::new("check")
                        .outline()
                        .label(t!("Check Now").into_owned())
                        .disabled(!sparkle)
                        .on_click(|_, _, _| {
                            update::check();
                        }),
                )
                .child(
                    div().text_sm().text_color(muted).child(
                        if sparkle {
                            t!(
                                "Once a day, %{app} looks for a newer release on apps.phin.tech.",
                                app = "Patchbay"
                            )
                        } else {
                            t!("Updates come with the released app.")
                        }
                        .into_owned(),
                    ),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::{current, init_at, step_text};
    use crate::theme;
    use gpui_kit::TestAppContext;
    use gpui_kit::component::ActiveTheme as _;
    use patchbay_core::{Appearance as Chosen, Settings};
    use typecase::theme::{Appearance, set_appearance, set_theme};

    fn scratch(name: &str) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("patchbay-{name}-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[gpui_kit::test]
    fn choosing_an_appearance_or_a_theme_saves_it_and_shows_it(cx: &mut TestAppContext) {
        let path = scratch("settings");
        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            init_at(Some(path.clone()), cx);
            set_appearance(Appearance::Dark, cx);
            assert_eq!(current(cx).appearance, Chosen::Dark);
            assert!(cx.theme().mode.is_dark());
            set_theme(gpui_kit::component::ThemeMode::Dark, "Nightbrew Cove", cx);
            assert_eq!(current(cx).dark_theme, "Nightbrew Cove");
        });
        let saved = Settings::load(&path);
        assert_eq!(saved.appearance, Chosen::Dark);
        assert_eq!(saved.dark_theme, "Nightbrew Cove");
        cx.update(|cx| {
            set_appearance(Appearance::Light, cx);
            assert!(!cx.theme().mode.is_dark());
        });
        let _ = std::fs::remove_file(&path);
    }

    #[gpui_kit::test]
    fn the_menu_bar_shortcut_takes_the_keys_pressed_after_its_button_and_escape_leaves_it(
        cx: &mut TestAppContext,
    ) {
        use super::{Recording, SettingsWindow, record_hotkey};
        use gpui_kit::AppContext as _;
        let path = scratch("hotkey");
        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            init_at(Some(path.clone()), cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| SettingsWindow::new(window, cx));
            gpui_kit::base::Root::new(view, window, cx)
        });
        let waiting = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| cx.global::<Recording>().waiting)
        };
        cx.update(record_hotkey);
        cx.simulate_keystrokes("ctrl-alt-cmd-k");
        cx.update(|_, cx| assert_eq!(current(cx).hotkey, "ctrl+alt+super+KeyK"));
        assert_eq!(Settings::load(&path).hotkey, "ctrl+alt+super+KeyK");
        assert!(!waiting(cx));

        // A key with no modifier is refused, and it waits on until Escape, which leaves the shortcut as it was.
        cx.update(record_hotkey);
        cx.simulate_keystrokes("k");
        assert!(waiting(cx));
        assert!(cx.update(|_, cx| cx.global::<Recording>().refused.is_some()));
        cx.simulate_keystrokes("escape");
        assert!(!waiting(cx));
        cx.update(|_, cx| assert_eq!(current(cx).hotkey, "ctrl+alt+super+KeyK"));
        let _ = std::fs::remove_file(&path);
    }

    #[gpui_kit::test]
    fn text_size_steps_scale_the_theme_and_are_saved(cx: &mut TestAppContext) {
        let path = scratch("text");
        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            init_at(Some(path.clone()), cx);
            let actual = cx.theme().font_size;
            step_text(1, cx);
            assert!(cx.theme().font_size > actual);
            // A change of theme keeps the size.
            set_appearance(Appearance::Dark, cx);
            assert!(cx.theme().font_size > actual);
            step_text(0, cx);
            assert_eq!(cx.theme().font_size, actual);
        });
        assert_eq!(
            Settings::load(&path).text_scale,
            patchbay_core::DEFAULT_TEXT_SCALE
        );
        let _ = std::fs::remove_file(&path);
    }
}
