//! Teams kept from a git repository: subscribing by its URL, checking each one in the background, and showing what a
//! team changed for the person to accept, in place of the chosen server. Nothing fetched reaches the gateway until it's
//! accepted, and accepting takes the commit that was shown. A LiteLLM proxy's servers are subscribed to the same way,
//! with the person's key in place of a branch.

use std::sync::Arc;
use std::time::Duration;

use patchbay_core::Home;
use patchbay_core::secrets::Secrets;
use patchbay_core::share::TeamError;
use patchbay_core::skills::Stamp;
use patchbay_core::subscription::{
    self, Accepted, Asked, Change, How, Origin, Part, Pending, Subscriptions, TeamDefinitions,
    TeamSkills, litellm,
};

use super::*;

/// How often every team is checked while the app runs.
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);

/// Teams being subscribed to, and the changes teams have waiting.
#[derive(Default)]
pub struct TeamsState {
    pub subscribing: Option<Subscribing>,
    /// Each team's changes, fetched and waiting to be looked at, by the folder it's kept under.
    pub updates: BTreeMap<String, Pending>,
    /// The team whose changes are shown, by folder.
    pub reviewing: Option<String>,
    /// Whether teams are being checked or a team's changes taken in, which each wait for the other.
    pub busy: bool,
    _work: Option<Task<()>>,
}

/// A team's repository, or a LiteLLM proxy, being subscribed to, in place of the chosen server.
pub struct Subscribing {
    /// Whether it's a LiteLLM proxy, which takes a key where a repository takes a branch.
    litellm: bool,
    url: Entity<InputState>,
    branch: Entity<InputState>,
    key: Entity<InputState>,
    name: Entity<InputState>,
    pub state: Fetch,
    _changed: Vec<Subscription>,
    _task: Option<Task<()>>,
}

/// Where subscribing has got to.
pub enum Fetch {
    Typing,
    Fetching,
    Found(Box<Pending>),
    Failed(String),
}

impl MainView {
    /// Prompts for a folder and initializes a new Patchbay team repository there.
    pub(super) fn init_team_repo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("Initialize Team Repository").into_owned().into()),
        });
        cx.spawn_in(window, async move |_this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { patchbay_core::subscription::init_repo(&dir, None) })
                .await;
            let _ = cx.update(|window, cx| match result {
                Ok(created) => {
                    Toast::new(t!(
                        "Initialized team repository “%{name}”",
                        name = created.name
                    ))
                    .show(window, cx);
                }
                Err(error) => {
                    Toast::error(t!(
                        "Couldn't initialize team repository: %{error}",
                        error = error.to_string()
                    ))
                    .show(window, cx);
                }
            });
        })
        .detach();
    }

    /// Shows fields for a team's repository in place of the chosen server.
    pub(super) fn start_subscribing(
        &mut self,
        litellm: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = |placeholder: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let url = if litellm {
            field(t!("https://litellm.example.com").into_owned(), window, cx)
        } else {
            field(
                t!("A git URL, or owner/repo on GitHub").into_owned(),
                window,
                cx,
            )
        };
        let branch = field(t!("The default branch").into_owned(), window, cx);
        let key = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(t!("Your LiteLLM key, sk-…").into_owned())
        });
        let name = if litellm {
            field(t!("LiteLLM").into_owned(), window, cx)
        } else {
            field(t!("The name in its [team]").into_owned(), window, cx)
        };
        let changed = [&url, &branch, &key, &name]
            .into_iter()
            .map(|field| {
                cx.subscribe_in(field, window, |this, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::PressEnter { .. } => this.fetch_team(window, cx),
                        // What's typed now is another repository, or another name for it.
                        InputEvent::Change => {
                            if let Some(subscribing) = &mut this.teams.subscribing
                                && !matches!(subscribing.state, Fetch::Fetching)
                            {
                                subscribing.state = Fetch::Typing;
                                cx.notify();
                            }
                        }
                        _ => {}
                    }
                })
            })
            .collect();
        url.read(cx).focus_handle(cx).focus(window, cx);
        self.editor = None;
        self.exporting = None;
        self.importing = None;
        self.teams.reviewing = None;
        self.place = Place::Servers;
        self.teams.subscribing = Some(Subscribing {
            litellm,
            url,
            branch,
            key,
            name,
            state: Fetch::Typing,
            _changed: changed,
            _task: None,
        });
        cx.notify();
    }

    /// Fetches the repository typed, off the window's thread, to show what subscribing would add.
    pub(super) fn fetch_team(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(home) = cx
            .try_global::<Running>()
            .map(|running| running.gateway.home().clone())
        else {
            return;
        };
        let Some(subscribing) = &mut self.teams.subscribing else {
            return;
        };
        let value = |field: &Entity<InputState>| field.read(cx).value().trim().to_string();
        let (url, branch, key, name) = (
            value(&subscribing.url),
            value(&subscribing.branch),
            value(&subscribing.key),
            value(&subscribing.name),
        );
        if url.is_empty() || matches!(subscribing.state, Fetch::Fetching) {
            return;
        }
        subscribing.state = Fetch::Fetching;
        let litellm = subscribing.litellm;
        let fetching = cx.background_spawn(async move {
            let asked = Asked {
                branch: Some(branch.as_str()).filter(|branch| !branch.is_empty()),
                name: Some(name.as_str()).filter(|name| !name.is_empty()),
                at: None,
            };
            if litellm {
                subscription::subscribe_litellm(&home, &url, &key, asked)
            } else {
                subscription::subscribe(&home, &url, asked)
            }
        });
        subscribing._task = Some(cx.spawn_in(window, async move |this, cx| {
            let fetched = fetching.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(subscribing) = &mut this.teams.subscribing {
                    subscribing.state = match fetched {
                        Ok(pending) => Fetch::Found(Box::new(pending)),
                        Err(error) => Fetch::Failed(error.to_string()),
                    };
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn cancel_subscribing(&mut self, cx: &mut Context<Self>) {
        self.teams.subscribing = None;
        cx.notify();
    }

    /// Checks every team now, and then every hour while the window's open. A check that finds changes shows them in
    /// the list; one that fails is quiet, since the person didn't ask for it.
    pub(super) fn watch_teams(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                if this
                    .update_in(cx, |this, window, cx| this.check_teams(false, window, cx))
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        })
    }

    /// Asks each team's repository whether it has moved on, off the window's thread, and keeps what changed to look
    /// at. `said` says how it went, for a check the person asked for.
    pub(super) fn check_teams(&mut self, said: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((home, secrets)) = cx.try_global::<Running>().map(|running| {
            (
                running.gateway.home().clone(),
                Arc::clone(running.gateway.secrets()),
            )
        }) else {
            return;
        };
        if self.teams.busy {
            if said {
                Toast::new(t!("Wait for the teams to finish")).show(window, cx);
            }
            return;
        }
        self.teams.busy = true;
        let checking =
            cx.background_spawn(async move { check_every_team(&home, secrets.as_ref()) });
        self.teams._work = Some(cx.spawn_in(window, async move |this, cx| {
            let checked = checking.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.teams.busy = false;
                let Checked {
                    teams,
                    failed,
                    moved,
                } = checked;
                // A commit that changed only comments was taken in by the check itself.
                if moved {
                    reload_gateway(cx);
                }
                let none = teams.is_empty() && failed.is_empty();
                for (folder, found) in teams {
                    match found {
                        Some(pending) => {
                            this.teams.updates.insert(folder, pending);
                        }
                        None => {
                            this.teams.updates.remove(&folder);
                        }
                    }
                }
                if said {
                    let waiting = this.teams.updates.len();
                    let message = match (none, waiting) {
                        (true, _) => t!("You don't subscribe to any team yet").into_owned(),
                        (false, 0) => t!("Every team is up to date").into_owned(),
                        (false, 1) => t!("A team has changes to look at").into_owned(),
                        (false, count) => {
                            t!("%{count} teams have changes to look at", count = count).into_owned()
                        }
                    };
                    Toast::new(message).key("teams-check").show(window, cx);
                    if let Some((team, error)) = failed.first() {
                        Toast::error(t!(
                            "Couldn't check %{team}: %{error}",
                            team = team,
                            error = error
                        ))
                        .show(window, cx);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Shows the changes of the first team that has some, or checks when none has.
    pub(super) fn review_teams(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.teams.updates.keys().next().cloned() else {
            self.check_teams(true, window, cx);
            return;
        };
        self.review_team(folder, cx);
    }

    fn review_team(&mut self, folder: String, cx: &mut Context<Self>) {
        self.editor = None;
        self.exporting = None;
        self.importing = None;
        self.teams.subscribing = None;
        self.teams.reviewing = Some(folder);
        self.place = Place::Servers;
        cx.notify();
    }

    fn review_later(&mut self, cx: &mut Context<Self>) {
        self.teams.reviewing = None;
        cx.notify();
    }

    /// Takes in what was shown: a new team's manifest, or a team's changes, and then the skills it adds, off the
    /// window's thread since those are fetched. A new LiteLLM's `key` is kept first, where its servers look for it.
    pub(super) fn accept_team(
        &mut self,
        pending: Pending,
        key: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((home, secrets)) = cx.try_global::<Running>().map(|running| {
            (
                running.gateway.home().clone(),
                Arc::clone(running.gateway.secrets()),
            )
        }) else {
            return;
        };
        if self.teams.busy {
            Toast::new(t!("Wait for the teams to finish")).show(window, cx);
            return;
        }
        self.teams.busy = true;
        let folders = skill_folders(cx);
        let definition_folders = definition_folders(cx);
        let herdr_folders = herdr_folders(cx);
        let accepting = cx.background_spawn(async move {
            if let Some(key) = key.filter(|_| pending.origin == Origin::LiteLlm) {
                secrets
                    .set(&litellm::account(&pending.folder), &key)
                    .map_err(|error| TeamError::Files(error.to_string()))?;
            }
            let accepted = subscription::accept(&home, &pending)?;
            let skills = subscription::install_skills(&folders, &pending, &Stamp::now());
            let definitions =
                subscription::install_definitions(&definition_folders, &pending, &Stamp::now());
            let _herdr = subscription::install_herdr(&herdr_folders, &pending, &Stamp::now());
            Ok::<_, TeamError>((pending, accepted, skills, definitions))
        });
        self.teams._work = Some(cx.spawn_in(window, async move |this, cx| {
            let done = accepting.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.teams.busy = false;
                match done {
                    Ok((pending, accepted, skills, definitions)) => {
                        this.sync_herdr(cx);
                        this.accepted(&pending, &accepted, &skills, &definitions, window, cx);
                    }
                    Err(error) => Toast::error(t!(
                        "Couldn't take in the team: %{error}",
                        error = error.to_string()
                    ))
                    .show(window, cx),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Says what accepting did, and shows the team's servers.
    fn accepted(
        &mut self,
        pending: &Pending,
        accepted: &Accepted,
        skills: &TeamSkills,
        definitions: &TeamDefinitions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.teams.updates.remove(&accepted.folder);
        self.teams.subscribing = None;
        self.teams.reviewing = None;
        reload_gateway(cx);
        let said = match pending.since {
            None => t!("Subscribed to %{team}", team = pending.name),
            Some(_) => t!("Took in %{team}'s changes", team = pending.name),
        };
        Toast::new(said).key("team-accepted").show(window, cx);
        if !skills.findings.is_empty() {
            let names: Vec<&str> = skills
                .findings
                .iter()
                .map(|(name, _)| name.as_str())
                .collect();
            Toast::new(t!(
                "Read what was found in %{skills}, under Skills",
                skills = names.join(", ")
            ))
            .show(window, cx);
        }
        if !skills.installed.is_empty() {
            Toast::new(t!(
                "Installed the team's skills: %{skills}",
                skills = skills.installed.join(", ")
            ))
            .show(window, cx);
        }
        if !skills.own.is_empty() {
            Toast::new(t!(
                "Skills of your own were left as they are: %{skills}",
                skills = skills.own.join(", ")
            ))
            .show(window, cx);
        }
        if let Some((skill, why)) = skills.failed.first() {
            Toast::error(t!(
                "Couldn't install %{skill}: %{error}",
                skill = skill,
                error = why
            ))
            .show(window, cx);
        }
        self.said_definitions(definitions, window, cx);
        // The team's first server, where its secrets are asked for.
        self.server = subscription_server(pending).or(self.server.take());
        self.sync_skills(cx);
        self.sync_all_definitions(cx);
    }

    /// Says what installing a team's agents and instructions did, as it says what its skills did.
    fn said_definitions(
        &self,
        definitions: &TeamDefinitions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let named = |list: &[(Kind, String)]| {
            list.iter()
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        if !definitions.findings.is_empty() {
            let names: Vec<&str> = definitions
                .findings
                .iter()
                .map(|(name, _)| name.as_str())
                .collect();
            Toast::new(t!(
                "Read what was found in %{names}, under Agents and Instructions",
                names = names.join(", ")
            ))
            .show(window, cx);
        }
        if !definitions.installed.is_empty() {
            Toast::new(t!(
                "Installed the team's agents and instructions: %{names}",
                names = named(&definitions.installed)
            ))
            .show(window, cx);
        }
        if !definitions.own.is_empty() {
            Toast::new(t!(
                "Agents and instructions of your own were left as they are: %{names}",
                names = named(&definitions.own)
            ))
            .show(window, cx);
        }
        if let Some((name, why)) = definitions.failed.first() {
            Toast::error(t!(
                "Couldn't install %{name}: %{error}",
                name = name,
                error = why
            ))
            .show(window, cx);
        }
    }

    /// What's shown in place of the chosen server while a team is being subscribed to or its changes looked at.
    pub(super) fn teams_panel(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if let Some(subscribing) = &self.teams.subscribing {
            return Some(self.subscribe_panel(subscribing, cx));
        }
        let pending = self
            .teams
            .reviewing
            .as_ref()
            .and_then(|folder| self.teams.updates.get(folder))?;
        Some(self.review_panel(pending, cx))
    }

    fn subscribe_panel(&self, subscribing: &Subscribing, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let found = match &subscribing.state {
            Fetch::Found(pending) => Some((**pending).clone()),
            _ => None,
        };
        let litellm = subscribing.litellm;
        // The key as it was when LiteLLM was asked: typing another since sends the sheet back to Typing.
        let key = litellm.then(|| subscribing.key.read(cx).value().trim().to_string());
        let title = if litellm {
            t!("Subscribe to LiteLLM")
        } else {
            t!("Subscribe to a Team")
        };
        let header = self.panel_header(title, cx).child(
            h_flex()
                .gap_1()
                .child(
                    Button::new("cancel-subscribe")
                        .ghost()
                        .xsmall()
                        .label(t!("Cancel").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_subscribing(cx))),
                )
                .child(
                    Button::new("subscribe")
                        .primary()
                        .xsmall()
                        .disabled(found.is_none() || self.teams.busy)
                        .label(t!("Subscribe").into_owned())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(pending) = found.clone() {
                                this.accept_team(pending, key.clone(), window, cx);
                            }
                        })),
                ),
        );
        let state = match &subscribing.state {
            Fetch::Typing if litellm => hint(
                t!(
                    "Press Return to fetch its servers: the MCP servers your key can use there, each reached through LiteLLM."
                ),
                cx,
            ),
            Fetch::Typing => hint(
                t!(
                    "Press Return to fetch it. The repository has a patchbay.toml at its top, naming the team's servers, the secrets each needs and its skills."
                ),
                cx,
            ),
            Fetch::Fetching if litellm => hint(t!("Asking LiteLLM for its servers…"), cx),
            Fetch::Fetching => hint(t!("Fetching the team…"), cx),
            Fetch::Failed(error) => div()
                .text_base()
                .text_color(theme.danger)
                .child(error.clone()),
            Fetch::Found(pending) => self.changes_list(pending, cx),
        };
        let (place, second, second_field, warning) = if litellm {
            (
                t!("LiteLLM"),
                t!("Key"),
                &subscribing.key,
                t!(
                    "These servers run where LiteLLM runs, which holds their own keys. Your LiteLLM key is kept in your Keychain, and Patchbay asks LiteLLM again for its servers as it checks teams."
                ),
            )
        } else {
            (
                t!("Repository"),
                t!("Branch"),
                &subscribing.branch,
                t!(
                    "A team's servers run on your Mac, so look at what each one runs. Its secrets are yours: Patchbay asks for each when its server starts and keeps it in your Keychain."
                ),
            )
        };
        let body =
            v_flex()
                .gap_5()
                .p_4()
                .child(
                    section(place, cx).child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().child(small_field(&subscribing.url)))
                            .child(
                                Button::new("fetch-team")
                                    .xsmall()
                                    .disabled(matches!(subscribing.state, Fetch::Fetching))
                                    .label(t!("Fetch").into_owned())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.fetch_team(window, cx)
                                    })),
                            ),
                    ),
                )
                .child(
                    h_flex()
                        .gap_4()
                        .child(
                            div()
                                .flex_1()
                                .child(section(second, cx).child(small_field(second_field))),
                        )
                        .child(div().flex_1().child(
                            section(t!("Kept as"), cx).child(small_field(&subscribing.name)),
                        )),
                )
                .child(section(t!("What subscribing adds"), cx).child(state))
                .child(hint(warning, cx));
        v_flex()
            .size_full()
            .child(header)
            .child(
                div()
                    .id("subscribe")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(body),
            )
            .into_any_element()
    }

    fn review_panel(&self, pending: &Pending, cx: &Context<Self>) -> AnyElement {
        let title = t!("%{team} has changed", team = pending.name).into_owned();
        let accepting = pending.clone();
        let header = self
            .panel_header_beside(
                title,
                shell::code_chip(pending.short_commit().to_string(), cx),
                cx,
            )
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new("review-later")
                            .ghost()
                            .xsmall()
                            .label(t!("Later").into_owned())
                            .on_click(cx.listener(|this, _, _, cx| this.review_later(cx))),
                    )
                    .child(
                        Button::new("accept-team")
                            .primary()
                            .xsmall()
                            .disabled(self.teams.busy)
                            .label(t!("Accept").into_owned())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.accept_team(accepting.clone(), None, window, cx);
                            })),
                    ),
            );
        let body = v_flex()
            .gap_5()
            .p_4()
            .child(
                section(t!("From"), cx)
                    .child(h_flex().child(shell::code_chip(pending.url.clone(), cx))),
            )
            .child(section(t!("What changes"), cx).child(self.changes_list(pending, cx)))
            .child(hint(
                t!(
                    "Nothing changes until you accept. A team's servers run on your Mac, so look at what each one runs; what it drops goes, with your switches for it."
                ),
                cx,
            ));
        v_flex()
            .size_full()
            .child(header)
            .child(
                div()
                    .id("review-team")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(body),
            )
            .into_any_element()
    }

    /// Each change a team makes, with the fields it touches as the manifest writes them.
    fn changes_list(&self, pending: &Pending, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        if pending.changes.is_empty() {
            return hint(t!("Nothing in its manifest changes."), cx);
        }
        v_flex()
            .gap_3()
            .children(pending.changes.iter().map(|change| {
                v_flex()
                    .gap_1()
                    .p_3()
                    .rounded(theme.radius)
                    .bg(theme.group_box)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(how_badge(change.how).xsmall())
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(part_name(change.part)),
                            )
                            .child(div().font_semibold().child(change.name.clone()))
                            .when(change.offered, |row| {
                                row.child(hint(t!("Offered: off until you turn it on"), cx))
                            }),
                    )
                    .children(change.fields.iter().map(|field| {
                        let line = match (&field.before, &field.after) {
                            (None, Some(after)) => format!("{} = {after}", field.key),
                            (Some(before), None) => format!("{} = {before}  ✕", field.key),
                            (Some(before), Some(after)) => {
                                format!("{}: {before} → {after}", field.key)
                            }
                            (None, None) => String::new(),
                        };
                        div()
                            .font_family(theme.mono_font_family.clone())
                            .text_sm()
                            .child(line)
                    }))
            }))
    }

    /// A line under the servers' heading for each team with changes to look at.
    pub(super) fn team_updates_banner(&self, cx: &Context<Self>) -> Option<Div> {
        if self.teams.updates.is_empty() {
            return None;
        }
        let theme = cx.theme();
        Some(
            v_flex()
                .flex_none()
                .gap_1()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border)
                .children(self.teams.updates.iter().map(|(folder, pending)| {
                    let folder = folder.clone();
                    h_flex()
                        .justify_between()
                        .gap_2()
                        .child(div().text_sm().text_color(theme.warning).child(
                            t!("%{team} has changes to look at", team = pending.name).into_owned(),
                        ))
                        .child(
                            Button::new(SharedString::from(format!("review-{folder}")))
                                .ghost()
                                .xsmall()
                                .label(t!("Review").into_owned())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.review_team(folder.clone(), cx);
                                })),
                        )
                })),
        )
    }
}

/// What checking every team found.
struct Checked {
    /// Each team checked, with its changes if it has any.
    teams: Vec<(String, Option<Pending>)>,
    failed: Vec<(String, String)>,
    /// Whether a check took in a commit by itself, as one that changes only comments is.
    moved: bool,
}

fn check_every_team(home: &Home, secrets: &dyn Secrets) -> Checked {
    let before = Subscriptions::read(home).unwrap_or_default();
    let mut checked = Checked {
        teams: Vec::new(),
        failed: Vec::new(),
        moved: false,
    };
    for folder in before.teams.keys() {
        match subscription::check(home, secrets, folder) {
            Ok(found) => checked.teams.push((folder.clone(), found)),
            Err(error) => {
                tracing::info!(team = %folder, %error, "team not checked");
                checked.failed.push((folder.clone(), error.to_string()));
            }
        }
    }
    checked.moved = Subscriptions::read(home).unwrap_or_default() != before;
    checked
}

/// The first server a team adds, to show once it's accepted.
fn subscription_server(pending: &Pending) -> Option<String> {
    pending
        .changes
        .iter()
        .find(|change| change.part == Part::Server && change.how == How::Added)
        .map(|change: &Change| change.name.clone())
}

fn how_badge(how: How) -> Tag {
    match how {
        How::Added => shell::badge(Tag::success()).child(t!("Added").into_owned()),
        How::Removed => shell::badge(Tag::danger()).child(t!("Removed").into_owned()),
        How::Changed => shell::badge(Tag::warning()).child(t!("Changed").into_owned()),
    }
}

fn part_name(part: Part) -> String {
    match part {
        Part::Team => t!("Team"),
        Part::Secret => t!("Secret"),
        Part::Server => t!("Server"),
        Part::Profile => t!("Profile"),
        Part::SkillSource => t!("Skills from"),
        Part::Skill => t!("Skill"),
        Part::AgentSource => t!("Agents from"),
        Part::Agent => t!("Agent"),
        Part::InstructionSource => t!("Instructions from"),
        Part::Instruction => t!("Instruction"),
        Part::ModSource => t!("Herdr mods from"),
        Part::Mod => t!("Herdr mod"),
        Part::LayoutSource => t!("Herdr layouts from"),
        Part::Layout => t!("Herdr layout"),
    }
    .into_owned()
}
