//! The Agents and Instructions places: agent definitions and standing instructions kept from git, as skills are, and
//! the person's own files beside them. One implementation serves both, over `definitions::Kind`. Adding takes an
//! `owner/repo`, a git URL or a folder, fetches it off the window's thread, shows what a look through each one found,
//! and installs the ones ticked.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::component::checkbox::Checkbox;
use patchbay_core::definitions::{
    self, Checked, Checking, Definition, DefinitionsError, Folders, Kind, Preview, Update,
};
use patchbay_core::skills::{Finding, Source, Stamp};

use super::skills::findings;
use super::*;

/// The text of one of the two, picked by kind. Each is its own sentence, so a translation can say it either way.
macro_rules! per {
    ($kind:expr, $agent:literal, $instruction:literal $(, $key:ident = $value:expr)* $(,)?) => {
        match $kind {
            Kind::Agent => t!($agent $(, $key = $value)*).into_owned(),
            Kind::Instruction => t!($instruction $(, $key = $value)*).into_owned(),
        }
    };
}

/// A source being added, in place of the chosen definition.
pub struct Adding {
    pub(super) field: Entity<InputState>,
    pub state: Step,
    _changed: Subscription,
    _task: Option<Task<()>>,
}

/// Where adding has got to.
pub enum Step {
    /// Waiting for a source.
    Typing,
    Fetching(String),
    /// What the source has, the ones ticked to install, and what a look through each turned up.
    Found {
        preview: Box<Preview>,
        chosen: BTreeSet<String>,
        findings: BTreeMap<String, Vec<Finding>>,
    },
    Failed(String),
}

/// The definitions of one kind on this Mac, the one chosen and any being added.
#[derive(Default)]
pub struct DefinitionsState {
    pub list: Vec<Definition>,
    /// The chosen one, by name.
    pub chosen: Option<String>,
    pub adding: Option<Adding>,
    /// What a look through each installed one turned up, where it turned up anything. Read when they are, rather
    /// than at every frame.
    pub findings: BTreeMap<String, Vec<Finding>>,
    /// Those whose sources have changed, by name.
    pub updates: BTreeMap<String, Update>,
    pub checking: bool,
    _task: Option<Task<()>>,
}

/// Where definitions are written: the person's own folders when the app runs for real, the stand-in home otherwise.
pub(crate) fn definition_folders(cx: &App) -> Folders {
    cx.try_global::<Running>().map_or_else(
        || Folders::new(client_home(cx)),
        |running| running.definition_folders.clone(),
    )
}

/// The place that lists `kind`.
pub fn place_of(kind: Kind) -> Place {
    match kind {
        Kind::Agent => Place::Agents,
        Kind::Instruction => Place::Instructions,
    }
}

/// An error as it's shown: a file that's the person's own or that they edited is said plainly, as the message
/// reads; anything else says what was being done.
pub(super) fn plain(error: &DefinitionsError, doing: &str) -> String {
    match error {
        DefinitionsError::NotOurs(_) | DefinitionsError::Edited(_) => error.to_string(),
        _ => format!("{doing}: {error}"),
    }
}

impl MainView {
    pub fn definitions(&self, kind: Kind) -> &DefinitionsState {
        match kind {
            Kind::Agent => &self.agents,
            Kind::Instruction => &self.instructions,
        }
    }

    pub(super) fn definitions_mut(&mut self, kind: Kind) -> &mut DefinitionsState {
        match kind {
            Kind::Agent => &mut self.agents,
            Kind::Instruction => &mut self.instructions,
        }
    }

    /// Reads both kinds again.
    pub(super) fn sync_all_definitions(&mut self, cx: &mut Context<Self>) {
        for kind in Kind::ALL {
            self.sync_definitions(kind, cx);
        }
    }

    /// Reads the folders again; what's chosen stays chosen while it's there.
    pub(super) fn sync_definitions(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let folders = definition_folders(cx);
        let state = self.definitions_mut(kind);
        state.list = definitions::list(&folders, kind);
        state.findings = definitions::audit_installed(&folders, kind, &[])
            .unwrap_or_default()
            .into_iter()
            .collect();
        if state
            .chosen
            .as_ref()
            .is_none_or(|name| !state.list.iter().any(|one| &one.name == name))
        {
            state.chosen = state.list.first().map(|one| one.name.clone());
        }
        cx.notify();
    }

    fn choose_definition(&mut self, kind: Kind, name: String, cx: &mut Context<Self>) {
        let state = self.definitions_mut(kind);
        state.chosen = Some(name);
        state.adding = None;
        cx.notify();
    }

    fn chosen_definition(&self, kind: Kind) -> Option<&Definition> {
        let name = self.definitions(kind).chosen.as_ref()?;
        self.definitions(kind)
            .list
            .iter()
            .find(|one| &one.name == name)
    }

    /// Shows a field for a source in place of the chosen one.
    pub(super) fn start_adding_definitions(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("owner/repo, a git URL, or a folder").into_owned())
        });
        let changed = cx.subscribe_in(
            &field,
            window,
            move |this, _, event: &InputEvent, window, cx| {
                match event {
                    InputEvent::PressEnter { .. } => this.find_definitions(kind, window, cx),
                    InputEvent::Change => {
                        // A new source starts again from what's typed.
                        if let Some(adding) = &mut this.definitions_mut(kind).adding
                            && !matches!(adding.state, Step::Fetching(_))
                        {
                            adding.state = Step::Typing;
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            },
        );
        field.read(cx).focus_handle(cx).focus(window, cx);
        self.place = place_of(kind);
        self.definitions_mut(kind).adding = Some(Adding {
            field,
            state: Step::Typing,
            _changed: changed,
            _task: None,
        });
        cx.notify();
    }

    /// Reads the field as a source and fetches it on the background executor.
    pub(super) fn find_definitions(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let home = client_home(cx);
        let Some(adding) = &mut self.definitions_mut(kind).adding else {
            return;
        };
        let text = adding.field.read(cx).value().to_string();
        let source = match Source::parse(&text, &home) {
            Ok(source) => source,
            Err(error) => {
                adding.state = Step::Failed(error.to_string());
                cx.notify();
                return;
            }
        };
        adding.state = Step::Fetching(source.lock_source());
        let fetching = cx.background_spawn(async move {
            let preview = Preview::fetch(kind, source)?;
            let findings = preview
                .found
                .iter()
                .map(|found| (found.name.clone(), preview.audit(found)))
                .collect::<BTreeMap<_, _>>();
            Ok::<_, DefinitionsError>((preview, findings))
        });
        adding._task = Some(cx.spawn_in(window, async move |this, cx| {
            let fetched = fetching.await;
            let _ = this.update(cx, |this, cx| {
                let Some(adding) = &mut this.definitions_mut(kind).adding else {
                    return;
                };
                adding.state = match fetched {
                    Ok((preview, findings)) => {
                        // The one the source names is ticked, or the only one there is.
                        let chosen: BTreeSet<String> = match preview.choose(&[]) {
                            Ok(chosen) if !chosen.is_empty() => {
                                chosen.iter().map(|found| found.name.clone()).collect()
                            }
                            _ if preview.found.len() == 1 => preview
                                .found
                                .iter()
                                .map(|found| found.name.clone())
                                .collect(),
                            _ => BTreeSet::new(),
                        };
                        Step::Found {
                            preview: Box::new(preview),
                            chosen,
                            findings,
                        }
                    }
                    Err(error) => Step::Failed(error.to_string()),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn tick_definition(
        &mut self,
        kind: Kind,
        name: String,
        ticked: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(Adding {
            state: Step::Found { chosen, .. },
            ..
        }) = &mut self.definitions_mut(kind).adding
        {
            if ticked {
                chosen.insert(name);
            } else {
                chosen.remove(&name);
            }
            cx.notify();
        }
    }

    /// Whether they're being checked or updated, said so if they are. The lock is written as each update goes in,
    /// so installing or removing meanwhile waits for it rather than racing it.
    fn still_checking_definitions(&self, kind: Kind, window: &mut Window, cx: &mut App) -> bool {
        let checking = self.definitions(kind).checking;
        if checking {
            Toast::new(per!(
                kind,
                "Wait for the agents to finish updating",
                "Wait for the instructions to finish updating"
            ))
            .show(window, cx);
        }
        checking
    }

    /// Installs the ones ticked.
    pub(super) fn install_definitions(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.still_checking_definitions(kind, window, cx) {
            return;
        }
        let folders = definition_folders(cx);
        let Some(Adding {
            state: Step::Found {
                preview, chosen, ..
            },
            ..
        }) = &self.definitions(kind).adding
        else {
            return;
        };
        let found: Vec<_> = preview
            .found
            .iter()
            .filter(|found| chosen.contains(&found.name))
            .collect();
        match definitions::install(&folders, preview, &found, &Stamp::now()) {
            Ok(installed) => {
                let first = installed.first().map(|one| one.name.clone());
                let said = match installed.as_slice() {
                    [one] => t!("Installed %{name}", name = one.name).into_owned(),
                    many => per!(
                        kind,
                        "Installed %{count} agents",
                        "Installed %{count} instructions",
                        count = many.len()
                    ),
                };
                Toast::new(said).show(window, cx);
                let state = self.definitions_mut(kind);
                state.adding = None;
                state.chosen = first;
                self.sync_definitions(kind, cx);
            }
            Err(error) => Toast::error(plain(&error, &t!("Couldn't install"))).show(window, cx),
        }
    }

    fn cancel_adding_definitions(&mut self, kind: Kind, cx: &mut Context<Self>) {
        self.definitions_mut(kind).adding = None;
        cx.notify();
    }

    /// Removes the chosen one, if Patchbay installed it.
    pub(super) fn remove_chosen_definition(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.still_checking_definitions(kind, window, cx) {
            return;
        }
        let Some(name) = self
            .chosen_definition(kind)
            .filter(|one| one.managed())
            .map(|one| one.name.clone())
        else {
            Toast::new(per!(
                kind,
                "Choose an agent Patchbay installed",
                "Choose an instruction Patchbay installed"
            ))
            .show(window, cx);
            return;
        };
        match definitions::remove(&definition_folders(cx), kind, &name) {
            Ok(done) => {
                self.definitions_mut(kind).updates.remove(&name);
                Toast::new(t!("Removed %{name}", name = name)).show(window, cx);
                if !done.kept.is_empty() {
                    // A file that differs is someone's edit; it's never thrown away.
                    Toast::new(t!(
                        "%{count} files were edited since Patchbay wrote them, so they're left as they are",
                        count = done.kept.len()
                    ))
                    .show(window, cx);
                }
            }
            Err(error) => {
                Toast::error(plain(&error, &t!("Couldn't remove it"))).show(window, cx);
            }
        }
        self.sync_definitions(kind, cx);
    }

    /// Puts in place the updates listed for every one, or for the one named, as the last check found them. With none
    /// listed it checks instead, so what changes is always shown before it's applied.
    pub(super) fn update_definitions(
        &mut self,
        kind: Kind,
        name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let listed: Vec<Update> = self
            .definitions(kind)
            .updates
            .values()
            .filter(|update| name.as_ref().is_none_or(|name| *name == update.name))
            .cloned()
            .collect();
        let names: Vec<String> = name.into_iter().collect();
        if listed.is_empty() {
            self.check_definitions(kind, names, Checking::Report, window, cx);
        } else {
            self.check_definitions(kind, names, Checking::Apply(listed), window, cx);
        }
    }

    /// Puts in place the update listed for the chosen one.
    pub(super) fn update_chosen_definition(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self
            .chosen_definition(kind)
            .filter(|one| one.managed())
            .map(|one| one.name.clone())
        else {
            Toast::new(per!(
                kind,
                "Choose an agent Patchbay installed",
                "Choose an instruction Patchbay installed"
            ))
            .show(window, cx);
            return;
        };
        self.update_definitions(kind, Some(name), window, cx);
    }

    /// Fetches the sources of each one, or only `names`, off the window's thread, and says which have changed or
    /// applies the changes.
    pub(super) fn check_definitions(
        &mut self,
        kind: Kind,
        names: Vec<String>,
        checking: Checking,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.definitions(kind).checking {
            return;
        }
        self.definitions_mut(kind).checking = true;
        let folders = definition_folders(cx);
        let applying = matches!(checking, Checking::Apply(_));
        let work = cx.background_spawn(async move {
            definitions::check(&folders, kind, &names, checking, &Stamp::now())
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            let checked = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.definitions_mut(kind).checking = false;
                this.finish_definition_check(kind, checked, applying, window, cx);
            });
        });
        self.definitions_mut(kind)._task = Some(task);
        cx.notify();
    }

    fn finish_definition_check(
        &mut self,
        kind: Kind,
        checked: Result<Checked, DefinitionsError>,
        applying: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match checked {
            Ok(checked) => {
                let count = checked.updates.len();
                let said = match (applying, count) {
                    (_, 0) if checked.unchecked.is_empty() => per!(
                        kind,
                        "Every agent is up to date",
                        "Every instruction is up to date"
                    ),
                    (_, 0) => t!("No updates found").into_owned(),
                    (true, 1) => per!(kind, "Updated 1 agent", "Updated 1 instruction"),
                    (true, count) => per!(
                        kind,
                        "Updated %{count} agents",
                        "Updated %{count} instructions",
                        count = count
                    ),
                    (false, 1) => {
                        per!(kind, "1 agent has an update", "1 instruction has an update")
                    }
                    (false, count) => per!(
                        kind,
                        "%{count} agents have updates",
                        "%{count} instructions have updates",
                        count = count
                    ),
                };
                Toast::new(said)
                    .key(format!("{}-check", kind.as_str()))
                    .show(window, cx);
                // Offline, or a private repository, isn't the same as up to date.
                if let Some((name, why)) = checked.unchecked.first() {
                    let said = match checked.unchecked.len() {
                        1 => t!("Couldn't check %{name}: %{why}", name = name, why = why)
                            .into_owned(),
                        count => per!(
                            kind,
                            "Couldn't check %{count} agents, %{name} among them: %{why}",
                            "Couldn't check %{count} instructions, %{name} among them: %{why}",
                            count = count,
                            name = name,
                            why = why
                        ),
                    };
                    Toast::error(said)
                        .key(format!("{}-unchecked", kind.as_str()))
                        .show(window, cx);
                }
                let state = self.definitions_mut(kind);
                if applying {
                    for update in &checked.updates {
                        state.updates.remove(&update.name);
                    }
                    // One that moved on again since it was listed is no longer what the list says.
                    for (name, _) in &checked.unchecked {
                        state.updates.remove(name);
                    }
                } else {
                    state.updates = checked
                        .updates
                        .into_iter()
                        .map(|update| (update.name.clone(), update))
                        .collect();
                }
            }
            Err(error) => Toast::error(plain(&error, &t!("Couldn't check"))).show(window, cx),
        }
        self.sync_definitions(kind, cx);
    }

    pub(super) fn definition_list(&self, kind: Kind, cx: &Context<Self>) -> AnyElement {
        let place = place_of(kind);
        let state = self.definitions(kind);
        let header = self
            .panel_header(
                match kind {
                    Kind::Agent => t!("Agents"),
                    Kind::Instruction => t!("Instructions"),
                },
                cx,
            )
            .child(
                Button::new(SharedString::from(format!("add-{}s", kind.as_str())))
                    .ghost()
                    .xsmall()
                    .label(t!("Add…").into_owned())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run(
                            match kind {
                                Kind::Agent => "agents.add",
                                Kind::Instruction => "instructions.add",
                            },
                            window,
                            cx,
                        );
                    })),
            );
        let query = Query::plain(&self.filter_text(place, cx));
        let from = |one: &Definition| {
            one.source
                .clone()
                .unwrap_or_else(|| t!("Your own").into_owned())
        };
        let mut shown: Vec<(&Definition, String)> = state
            .list
            .iter()
            .map(|one| (one, from(one)))
            .filter(|(one, from)| {
                query.matches(&[&one.name, one.description.as_deref().unwrap_or(""), from])
            })
            .collect();
        // Those whose name matches come before those only their description or source does.
        shown.sort_by_key(|(one, _)| !query.matches(&[&one.name]));
        let nothing_matches = shown.is_empty() && !state.list.is_empty();
        let rows =
            shown.into_iter().map(|(one, from)| {
                let name = one.name.clone();
                let chosen = state.adding.is_none() && state.chosen.as_ref() == Some(&name);
                list_row(chosen, cx)
                    .id(SharedString::from(format!("{}-row-{name}", kind.as_str())))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(one.name.clone()))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(from),
                            ),
                    )
                    .when(state.updates.contains_key(&one.name), |row| {
                        row.child(
                            shell::badge(Tag::warning())
                                .xsmall()
                                .child(t!("Update").into_owned()),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.choose_definition(kind, name.clone(), cx)
                    }))
            });
        v_flex()
            .size_full()
            .child(header)
            .child(self.filter_field(place, cx))
            .child(
                div()
                    .id(SharedString::from(format!("{}-list", kind.as_str())))
                    .flex_1()
                    .overflow_y_scroll()
                    .child(v_flex().children(rows))
                    .when(nothing_matches, |this| {
                        this.child(div().p_3().child(hint(
                            per!(kind, "No agents match.", "No instructions match."),
                            cx,
                        )))
                    })
                    .when(state.list.is_empty(), |this| {
                        this.child(div().p_3().child(hint(
                            per!(
                                kind,
                                "No agents yet. Add some from a repository.",
                                "No instructions yet. Add some from a repository."
                            ),
                            cx,
                        )))
                    }),
            )
            .into_any_element()
    }

    pub(super) fn definition_detail(&self, kind: Kind, cx: &Context<Self>) -> AnyElement {
        let state = self.definitions(kind);
        if let Some(adding) = &state.adding {
            return self.adding_definitions_panel(kind, adding, cx);
        }
        let Some(one) = self.chosen_definition(kind) else {
            return div().into_any_element();
        };
        let update = state.updates.get(&one.name);
        let badge = match (&one.source, update) {
            (Some(_), Some(_)) => {
                shell::badge(Tag::warning()).child(t!("Update available").into_owned())
            }
            (Some(_), None) => shell::badge(Tag::success()).child(t!("Installed").into_owned()),
            (None, _) => shell::badge(Tag::secondary()).child(t!("Your own").into_owned()),
        };
        let (update_command, remove_command) = match kind {
            Kind::Agent => ("agents.update-chosen", "agents.remove"),
            Kind::Instruction => ("instructions.update-chosen", "instructions.remove"),
        };
        let header = self
            .panel_header_beside(one.name.clone(), badge.xsmall(), cx)
            .child(
                h_flex()
                    .gap_1()
                    .when(update.is_some(), |row| {
                        row.child(
                            Button::new(SharedString::from(format!("update-{}", kind.as_str())))
                                .primary()
                                .xsmall()
                                .disabled(state.checking)
                                .label(t!("Update").into_owned())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.run(update_command, window, cx);
                                })),
                        )
                    })
                    .when_some(one.paths.first().cloned(), |row, path| {
                        row.child(
                            Button::new(SharedString::from(format!("edit-{}", kind.as_str())))
                                .ghost()
                                .xsmall()
                                .label(t!("Edit…").into_owned())
                                .on_click(move |_, _, _| {
                                    let _ = std::process::Command::new("open")
                                        .arg("-t")
                                        .arg(&path)
                                        .status();
                                }),
                        )
                    })
                    .when(one.managed(), |row| {
                        row.child(
                            Button::new(SharedString::from(format!("remove-{}", kind.as_str())))
                                .ghost()
                                .xsmall()
                                .label(t!("Remove").into_owned())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.run(remove_command, window, cx);
                                })),
                        )
                    }),
            );
        let source = match &one.source {
            Some(source) => h_flex().child(shell::code_chip(source.clone(), cx)),
            None => h_flex().child(hint(t!("Your own: not installed by Patchbay."), cx)),
        };
        // Under the home folder it's written from `~`, as a terminal shows it.
        let home = client_home(cx);
        let written = v_flex().gap_1().children(one.paths.iter().map(|path| {
            let shown = match path.strip_prefix(&home) {
                Ok(inside) => format!("~/{}", inside.display()),
                Err(_) => path.display().to_string(),
            };
            h_flex().child(shell::code_chip(shown, cx))
        }));
        let own_findings = state
            .findings
            .get(&one.name)
            .filter(|found| !found.is_empty());
        let def_hash = one.content_hash();
        let approval_key = format!("{}s:global:{}", kind.as_str(), one.name);
        let approved = cx
            .try_global::<Running>()
            .map(|r| patchbay_core::skills::Approvals::read(&r.gateway.home().audit_approvals()))
            .is_some_and(|a| a.is_approved(&approval_key, def_hash.as_deref()));
        let def_name = one.name.clone();
        let body = v_flex()
            .gap_4()
            .p_4()
            .when_some(one.description.clone(), |this, description| {
                this.child(div().text_base().child(description))
            })
            .child(field(t!("Source"), source, cx))
            .child(field(t!("Written to"), written, cx))
            .when_some(own_findings, |this, found| {
                let controls = if approved {
                    let key = approval_key.clone();
                    let label = def_name.clone();
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            shell::badge(Tag::success())
                                .xsmall()
                                .child(t!("Approved for this version").into_owned()),
                        )
                        .child(
                            Button::new(SharedString::from(format!(
                                "revoke-{}-audit",
                                kind.as_str()
                            )))
                            .ghost()
                            .xsmall()
                            .label(t!("Revoke").into_owned())
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.set_audit_approval(
                                        key.clone(),
                                        None,
                                        label.clone(),
                                        window,
                                        cx,
                                    );
                                },
                            )),
                        )
                } else if let Some(hash) = def_hash.clone() {
                    let key = approval_key.clone();
                    let label = def_name.clone();
                    h_flex().gap_2().items_center().child(
                        Button::new(SharedString::from(format!(
                            "approve-{}-audit",
                            kind.as_str()
                        )))
                        .ghost()
                        .xsmall()
                        .label(t!("Approve This Version").into_owned())
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.set_audit_approval(
                                    key.clone(),
                                    Some(hash.clone()),
                                    label.clone(),
                                    window,
                                    cx,
                                );
                            },
                        )),
                    )
                } else {
                    h_flex()
                };
                this.child(field(
                    t!("To read first"),
                    v_flex().gap_2().child(controls).child(findings(found, cx)),
                    cx,
                ))
            })
            .when_some(update, |this, update| {
                this.child(field(
                    t!("Changes"),
                    hint(t!("Its source has a newer version."), cx),
                    cx,
                ))
                .when(!update.findings.is_empty(), |this| {
                    this.child(field(t!("New to read"), findings(&update.findings, cx), cx))
                })
            });
        v_flex()
            .size_full()
            .child(header)
            .child(
                div()
                    .id(SharedString::from(format!("{}-detail", kind.as_str())))
                    .flex_1()
                    .overflow_y_scroll()
                    .child(body),
            )
            .into_any_element()
    }

    fn adding_definitions_panel(
        &self,
        kind: Kind,
        adding: &Adding,
        cx: &Context<Self>,
    ) -> AnyElement {
        let word = kind.as_str();
        let ticked = match &adding.state {
            Step::Found { chosen, .. } => chosen.len(),
            _ => 0,
        };
        let install_label = match ticked {
            0 | 1 => t!("Install").into_owned(),
            count => t!("Install %{count}", count = count).into_owned(),
        };
        let header = self
            .panel_header(
                match kind {
                    Kind::Agent => t!("Add Agents"),
                    Kind::Instruction => t!("Add Instructions"),
                },
                cx,
            )
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("cancel-{word}s")))
                            .ghost()
                            .xsmall()
                            .label(t!("Cancel").into_owned())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cancel_adding_definitions(kind, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("install-{word}s")))
                            .primary()
                            .xsmall()
                            .disabled(ticked == 0)
                            .label(install_label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.install_definitions(kind, window, cx);
                            })),
                    ),
            );
        let found = match &adding.state {
            Step::Typing => hint(
                per!(
                    kind,
                    "Press Return to find the agents in it.",
                    "Press Return to find the instructions in it."
                ),
                cx,
            ),
            Step::Fetching(source) => hint(t!("Fetching %{source}…", source = source), cx),
            Step::Failed(error) => div()
                .text_base()
                .text_color(cx.theme().danger)
                .child(error.clone()),
            Step::Found {
                preview,
                chosen,
                findings: found_by_name,
            } => v_flex().gap_2().children(preview.found.iter().map(|found| {
                let name = found.name.clone();
                v_flex()
                    .gap_0p5()
                    .child(
                        Checkbox::new(SharedString::from(format!("found-{word}-{name}")))
                            .checked(chosen.contains(&name))
                            .label(name.clone())
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                this.tick_definition(kind, name.clone(), *checked, cx);
                            })),
                    )
                    .when_some(found.description.clone(), |this, description| {
                        this.child(div().pl_6().child(hint(description, cx)))
                    })
                    .when_some(
                        found_by_name
                            .get(&found.name)
                            .filter(|found| !found.is_empty()),
                        |this, found| {
                            this.child(
                                div()
                                    .pl_6()
                                    .pt_1()
                                    .child(hint(t!("To read first"), cx))
                                    .child(findings(found, cx)),
                            )
                        },
                    )
            })),
        };
        let body = v_flex()
            .gap_5()
            .p_4()
            .child(
                section(t!("Source"), cx).child(
                    h_flex()
                        .gap_2()
                        .child(div().flex_1().child(small_field(&adding.field)))
                        .child(
                            Button::new(SharedString::from(format!("find-{word}s")))
                                .xsmall()
                                .disabled(matches!(adding.state, Step::Fetching(_)))
                                .label(match kind {
                                    Kind::Agent => t!("Find Agents").into_owned(),
                                    Kind::Instruction => t!("Find Instructions").into_owned(),
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.find_definitions(kind, window, cx);
                                })),
                        ),
                ),
            )
            .child(
                section(
                    match kind {
                        Kind::Agent => t!("Agents"),
                        Kind::Instruction => t!("Instructions"),
                    },
                    cx,
                )
                .child(found),
            );
        v_flex()
            .size_full()
            .child(header)
            .child(
                div()
                    .id(SharedString::from(format!("adding-{word}s")))
                    .flex_1()
                    .overflow_y_scroll()
                    .child(body),
            )
            .into_any_element()
    }
}
