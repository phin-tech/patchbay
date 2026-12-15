//! The Herdr place: managing Herdr mods (`~/.config/herdr-app/mods/`) and layouts
//! (`~/.config/herdr-app/layouts/*.json`), with static capability/security auditing, structural validation,
//! version-pinned audit approvals, `keys.json` conflict preview, and on-demand `herdr-app check`.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::component::checkbox::Checkbox;
use patchbay_core::herdr::{
    self, ArtifactKind, AuditReport, CheckOutcome, Folders, HerdrError, InstallOptions, Inventory,
    Keeper, ModSeverity, Preview, Update, ValidationLevel, approval_key,
};
use patchbay_core::skills::{Approvals, Source, Stamp};

use super::*;

/// A source being added in the Herdr place.
pub struct Adding {
    pub(super) field: Entity<InputState>,
    pub state: Step,
    pub merge_keys: bool,
    _changed: Subscription,
    _task: Option<Task<()>>,
}

/// Where adding has got to.
pub enum Step {
    Typing,
    Fetching(String),
    Found {
        preview: Box<Preview>,
        chosen_mods: BTreeSet<String>,
        chosen_layouts: BTreeSet<String>,
    },
    Failed(String),
}

/// Herdr mods and layouts on this Mac, the chosen one, cached static audits, and any check/update state.
#[derive(Default)]
pub struct HerdrState {
    pub inventory: Inventory,
    pub chosen: Option<(ArtifactKind, String)>,
    pub show_shipped: bool,
    pub adding: Option<Adding>,
    pub audits: BTreeMap<(ArtifactKind, String), AuditReport>,
    pub updates: BTreeMap<(ArtifactKind, String), Update>,
    pub checks: BTreeMap<String, CheckOutcome>,
    pub checking: bool,
    pub verifying: bool,
    _task: Option<Task<()>>,
    _verify_task: Option<Task<()>>,
}

/// Where Herdr keeps its mods/layouts and lock: the person's real folders (with Settings overrides) when running
/// for real, or the stand-in home in tests and captures.
pub(crate) fn herdr_folders(cx: &App) -> Folders {
    let settings = crate::settings::current(cx);
    cx.try_global::<Running>().map_or_else(
        || Folders::new(client_home(cx)),
        |running| {
            let mut folders = running.herdr_folders.clone();
            if running.background && !cfg!(feature = "screenshot") {
                folders = Folders::from_env(running.gateway.home(), &settings);
            }
            folders
        },
    )
}

fn plain(error: &HerdrError, doing: &str) -> String {
    match error {
        HerdrError::Shipped(_) | HerdrError::NotOurs(_) | HerdrError::Edited(_) => {
            error.to_string()
        }
        _ => format!("{doing}: {error}"),
    }
}

impl MainView {
    /// Reads Herdr's mods and layouts from disk and refreshes static audit reports.
    pub(super) fn sync_herdr(&mut self, cx: &mut Context<Self>) {
        let folders = herdr_folders(cx);
        let inventory = herdr::list(&folders);
        let audits: BTreeMap<(ArtifactKind, String), AuditReport> =
            herdr::audit_installed(&folders, None, &[], true)
                .unwrap_or_default()
                .into_iter()
                .map(|item| ((item.kind, item.name), item.report))
                .collect();

        let still_there = self
            .herdr
            .chosen
            .as_ref()
            .is_some_and(|(kind, name)| match kind {
                ArtifactKind::Mod => inventory.mods.iter().any(|m| m.name == *name),
                ArtifactKind::Layout => inventory.layouts.iter().any(|l| l.name == *name),
            });
        if !still_there {
            self.herdr.chosen = inventory
                .mods
                .iter()
                .find(|m| self.herdr.show_shipped || m.keeper != Keeper::Shipped)
                .map(|m| (ArtifactKind::Mod, m.name.clone()))
                .or_else(|| {
                    inventory
                        .layouts
                        .iter()
                        .find(|l| self.herdr.show_shipped || l.keeper != Keeper::Shipped)
                        .map(|l| (ArtifactKind::Layout, l.name.clone()))
                });
        }
        self.herdr.inventory = inventory;
        self.herdr.audits = audits;
        cx.notify();
    }

    pub(super) fn herdr_visible_count(&self) -> usize {
        let mods = self
            .herdr
            .inventory
            .mods
            .iter()
            .filter(|m| m.keeper != Keeper::Shipped)
            .count();
        let layouts = self
            .herdr
            .inventory
            .layouts
            .iter()
            .filter(|l| l.keeper != Keeper::Shipped)
            .count();
        mods + layouts
    }

    pub(super) fn start_adding_herdr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Place::Herdr, cx);
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("owner/repo, herdr.dev/mods/…, git URL or folder").into_owned())
        });
        let changed = cx.subscribe_in(&field, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.fetch_herdr(window, cx);
            }
        });
        field.read(cx).focus_handle(cx).focus(window, cx);
        self.herdr.adding = Some(Adding {
            field,
            state: Step::Typing,
            merge_keys: false,
            _changed: changed,
            _task: None,
        });
        cx.notify();
    }

    fn fetch_herdr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(adding) = self.herdr.adding.as_mut() else {
            return;
        };
        let raw = adding.field.read(cx).value().trim().to_string();
        if raw.is_empty() {
            return;
        }
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let source = match Source::parse(&raw, &cwd) {
            Ok(source) => source,
            Err(error) => {
                adding.state = Step::Failed(error.to_string());
                cx.notify();
                return;
            }
        };
        let folders = herdr_folders(cx);
        adding.state = Step::Fetching(source.lock_source());
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { herdr::preview(&source, &folders) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(adding) = this.herdr.adding.as_mut() else {
                    return;
                };
                match result {
                    Ok(preview) => {
                        let chosen_mods: BTreeSet<String> =
                            preview.mods.iter().map(|m| m.found.name.clone()).collect();
                        let chosen_layouts: BTreeSet<String> = preview
                            .layouts
                            .iter()
                            .map(|l| l.found.name.clone())
                            .collect();
                        adding.state = Step::Found {
                            preview: Box::new(preview),
                            chosen_mods,
                            chosen_layouts,
                        };
                    }
                    Err(error) => {
                        adding.state = Step::Failed(error.to_string());
                    }
                }
                cx.notify();
            });
        });
        adding._task = Some(task);
        cx.notify();
    }

    fn install_herdr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(adding) = self.herdr.adding.as_ref() else {
            return;
        };
        let Step::Found {
            preview,
            chosen_mods,
            chosen_layouts,
        } = &adding.state
        else {
            return;
        };
        let mod_names: Vec<String> = chosen_mods.iter().cloned().collect();
        let layout_names: Vec<String> = chosen_layouts.iter().cloned().collect();
        if mod_names.is_empty() && layout_names.is_empty() {
            return;
        }
        let folders = herdr_folders(cx);
        let options = InstallOptions {
            merge_keys: adding.merge_keys,
        };
        match herdr::install(
            preview,
            &mod_names,
            &layout_names,
            &folders,
            &options,
            &Stamp::now(),
        ) {
            Ok(report) => {
                let first = report
                    .mods
                    .first()
                    .map(|n| (ArtifactKind::Mod, n.clone()))
                    .or_else(|| {
                        report
                            .layouts
                            .first()
                            .map(|n| (ArtifactKind::Layout, n.clone()))
                    });
                self.herdr.adding = None;
                self.sync_herdr(cx);
                if let Some(pick) = first {
                    self.herdr.chosen = Some(pick);
                }
                let total = report.mods.len() + report.layouts.len();
                Toast::new(t!("Installed %{count} Herdr item(s)", count = total).into_owned())
                    .show(window, cx);
            }
            Err(error) => {
                Toast::error(plain(&error, &t!("Couldn't install"))).show(window, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn check_herdr_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.herdr.checking {
            return;
        }
        self.herdr.checking = true;
        let folders = herdr_folders(cx);
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { herdr::check_updates(&folders) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.herdr.checking = false;
                match result {
                    Ok(checked) => {
                        this.herdr.updates = checked
                            .updates
                            .into_iter()
                            .map(|u| ((u.kind, u.name.clone()), u))
                            .collect();
                        let count = this.herdr.updates.len();
                        if count == 0 {
                            Toast::new(
                                t!("Every managed Herdr mod and layout is up to date").into_owned(),
                            )
                            .show(window, cx);
                        } else {
                            Toast::new(
                                t!("%{count} Herdr update(s) available", count = count)
                                    .into_owned(),
                            )
                            .show(window, cx);
                        }
                    }
                    Err(error) => {
                        Toast::error(plain(&error, &t!("Couldn't check for Herdr updates")))
                            .show(window, cx);
                    }
                }
                cx.notify();
            });
        });
        self.herdr._task = Some(task);
        cx.notify();
    }

    pub(super) fn update_chosen_herdr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((kind, name)) = self.herdr.chosen.clone() else {
            return;
        };
        self.update_herdr(Some(kind), vec![name], window, cx);
    }

    pub(super) fn update_herdr(
        &mut self,
        kind: Option<ArtifactKind>,
        names: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.herdr.checking {
            return;
        }
        self.herdr.checking = true;
        let folders = herdr_folders(cx);
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { herdr::update(&folders, kind, &names, &Stamp::now()) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.herdr.checking = false;
                match result {
                    Ok((applied, failed)) => {
                        for upd in &applied {
                            this.herdr.updates.remove(&(upd.kind, upd.name.clone()));
                        }
                        this.sync_herdr(cx);
                        if !failed.is_empty() {
                            let summary = failed
                                .into_iter()
                                .map(|(n, why)| format!("{n}: {why}"))
                                .collect::<Vec<_>>()
                                .join("; ");
                            Toast::error(summary).show(window, cx);
                        } else if applied.is_empty() {
                            Toast::new(
                                t!("Every managed Herdr mod and layout is up to date").into_owned(),
                            )
                            .show(window, cx);
                        } else {
                            Toast::new(
                                t!("Updated %{count} Herdr item(s)", count = applied.len())
                                    .into_owned(),
                            )
                            .show(window, cx);
                        }
                    }
                    Err(error) => {
                        Toast::error(plain(&error, &t!("Couldn't update"))).show(window, cx);
                    }
                }
                cx.notify();
            });
        });
        self.herdr._task = Some(task);
        cx.notify();
    }

    pub(super) fn verify_chosen_herdr_mod(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ArtifactKind::Mod, name)) = self.herdr.chosen.clone() else {
            return;
        };
        self.verify_herdr_mods(vec![name], window, cx);
    }

    pub(super) fn verify_all_herdr_mods(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let names: Vec<String> = self
            .herdr
            .inventory
            .mods
            .iter()
            .filter(|m| m.keeper != Keeper::Shipped)
            .map(|m| m.name.clone())
            .collect();
        if names.is_empty() {
            Toast::new(t!("No non-shipped Herdr mods installed to check").into_owned())
                .show(window, cx);
            return;
        }
        self.verify_herdr_mods(names, window, cx);
    }

    fn verify_herdr_mods(
        &mut self,
        names: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.herdr.verifying {
            return;
        }
        self.herdr.verifying = true;
        let folders = herdr_folders(cx);
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcomes: Result<Vec<CheckOutcome>, HerdrError> = cx
                .background_executor()
                .spawn(async move {
                    let mut out = Vec::new();
                    for name in names {
                        out.push(herdr::verify_mod(&folders, &name)?);
                    }
                    Ok(out)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.herdr.verifying = false;
                match outcomes {
                    Ok(list) => {
                        let failed = list.iter().filter(|o| !o.passed).count();
                        let total = list.len();
                        for outcome in list {
                            this.herdr.checks.insert(outcome.mod_name.clone(), outcome);
                        }
                        if failed == 0 {
                            Toast::new(
                                t!("herdr-app check passed for %{count} mod(s)", count = total)
                                    .into_owned(),
                            )
                            .show(window, cx);
                        } else {
                            Toast::error(
                                t!(
                                    "herdr-app check failed for %{failed} of %{total} mod(s)",
                                    failed = failed,
                                    total = total
                                )
                                .into_owned(),
                            )
                            .show(window, cx);
                        }
                    }
                    Err(error) => {
                        Toast::error(plain(&error, &t!("Couldn't run herdr-app check")))
                            .show(window, cx);
                    }
                }
                cx.notify();
            });
        });
        self.herdr._verify_task = Some(task);
        cx.notify();
    }

    pub(super) fn remove_chosen_herdr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((kind, name)) = self.herdr.chosen.clone() else {
            return;
        };
        let folders = herdr_folders(cx);
        match herdr::remove(&folders, kind, &name) {
            Ok(()) => {
                self.herdr.updates.remove(&(kind, name.clone()));
                if kind == ArtifactKind::Mod {
                    self.herdr.checks.remove(&name);
                }
                self.sync_herdr(cx);
                Toast::new(t!("Removed %{name}", name = name).into_owned()).show(window, cx);
            }
            Err(error) => {
                Toast::error(plain(&error, &t!("Couldn't remove"))).show(window, cx);
            }
        }
    }

    /// The list column for the Herdr place.
    pub(super) fn herdr_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let query = Query::plain(&self.filter_text(Place::Herdr, cx));
        let approvals = cx
            .try_global::<Running>()
            .map(|r| Approvals::read(&r.gateway.home().audit_approvals()))
            .unwrap_or_default();

        let header = self
            .panel_header(t!("Herdr"), cx)
            .child(
                Button::new("herdr-toggle-shipped")
                    .ghost()
                    .xsmall()
                    .label(if self.herdr.show_shipped {
                        t!("Hide Shipped").into_owned()
                    } else {
                        t!("Shipped").into_owned()
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.herdr.show_shipped = !this.herdr.show_shipped;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("herdr-add")
                    .ghost()
                    .xsmall()
                    .label(t!("Add…").into_owned())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.run("herdr.add", window, cx);
                    })),
            );

        let mut rows = v_flex();

        let visible_mods: Vec<_> = self
            .herdr
            .inventory
            .mods
            .iter()
            .filter(|m| self.herdr.show_shipped || m.keeper != Keeper::Shipped)
            .filter(|m| query.matches(&[m.name.as_str(), m.source.as_deref().unwrap_or("")]))
            .collect();

        if !visible_mods.is_empty() {
            rows = rows.child(
                div()
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .text_xs()
                    .font_semibold()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("Mods").into_owned()),
            );
            for item in visible_mods {
                let selected = self.herdr.adding.is_none()
                    && self
                        .herdr
                        .chosen
                        .as_ref()
                        .is_some_and(|(k, n)| *k == ArtifactKind::Mod && n == &item.name);
                let key = approval_key(ArtifactKind::Mod, &item.name);
                let approved = approvals.is_approved(&key, item.hash.as_deref());
                let has_warn = self
                    .herdr
                    .audits
                    .get(&(ArtifactKind::Mod, item.name.clone()))
                    .is_some_and(|r| (r.has_warnings() && !approved) || r.has_errors());
                let has_update = self
                    .herdr
                    .updates
                    .contains_key(&(ArtifactKind::Mod, item.name.clone()));
                let check_failed = self.herdr.checks.get(&item.name).is_some_and(|c| !c.passed);
                let name = item.name.clone();
                let sub = keeper_short(item.keeper, item.symlink.is_some(), item.edited);
                rows = rows.child(
                    list_row(selected, cx)
                        .id(SharedString::from(format!("herdr-mod-{}", item.name)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.herdr.adding = None;
                            this.herdr.chosen = Some((ArtifactKind::Mod, name.clone()));
                            cx.notify();
                        }))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().child(item.name.clone()))
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(sub),
                                ),
                        )
                        .when(has_update, |r| {
                            r.child(
                                shell::badge(Tag::info())
                                    .xsmall()
                                    .child(t!("Update").into_owned()),
                            )
                        })
                        .when(check_failed, |r| {
                            r.child(
                                shell::badge(Tag::danger())
                                    .xsmall()
                                    .child(t!("Check").into_owned()),
                            )
                        })
                        .when(has_warn && !check_failed, |r| {
                            r.child(shell::badge(Tag::warning()).xsmall().child("!"))
                        }),
                );
            }
        }

        let visible_layouts: Vec<_> = self
            .herdr
            .inventory
            .layouts
            .iter()
            .filter(|l| self.herdr.show_shipped || l.keeper != Keeper::Shipped)
            .filter(|l| query.matches(&[l.name.as_str(), l.source.as_deref().unwrap_or("")]))
            .collect();

        if !visible_layouts.is_empty() {
            rows = rows.child(
                div()
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .text_xs()
                    .font_semibold()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("Layouts").into_owned()),
            );
            for item in visible_layouts {
                let selected = self.herdr.adding.is_none()
                    && self
                        .herdr
                        .chosen
                        .as_ref()
                        .is_some_and(|(k, n)| *k == ArtifactKind::Layout && n == &item.name);
                let has_update = self
                    .herdr
                    .updates
                    .contains_key(&(ArtifactKind::Layout, item.name.clone()));
                let name = item.name.clone();
                let sub = keeper_short(item.keeper, item.symlink.is_some(), item.edited);
                rows = rows.child(
                    list_row(selected, cx)
                        .id(SharedString::from(format!("herdr-layout-{}", item.name)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.herdr.adding = None;
                            this.herdr.chosen = Some((ArtifactKind::Layout, name.clone()));
                            cx.notify();
                        }))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().child(item.name.clone()))
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(sub),
                                ),
                        )
                        .when(has_update, |r| {
                            r.child(
                                shell::badge(Tag::info())
                                    .xsmall()
                                    .child(t!("Update").into_owned()),
                            )
                        }),
                );
            }
        }

        v_flex()
            .size_full()
            .child(header)
            .child(self.filter_field(Place::Herdr, cx))
            .child(
                div()
                    .id("herdr-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(rows),
            )
            .into_any_element()
    }

    /// The detail column for the Herdr place.
    pub(super) fn herdr_detail(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(adding) = &self.herdr.adding {
            return self.herdr_adding_detail(adding, cx).into_any_element();
        }
        let Some((kind, name)) = &self.herdr.chosen else {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .p_6()
                .child(
                    div()
                        .text_base()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("No Herdr mod or layout selected").into_owned()),
                )
                .child(
                    Button::new("herdr-empty-add")
                        .primary()
                        .label(t!("Add Herdr Mod or Layout…").into_owned())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.run("herdr.add", window, cx);
                        })),
                )
                .into_any_element();
        };

        match kind {
            ArtifactKind::Mod => {
                let Some(item) = self.herdr.inventory.mods.iter().find(|m| m.name == *name) else {
                    return v_flex().size_full().into_any_element();
                };
                self.herdr_mod_detail(item, cx).into_any_element()
            }
            ArtifactKind::Layout => {
                let Some(item) = self
                    .herdr
                    .inventory
                    .layouts
                    .iter()
                    .find(|l| l.name == *name)
                else {
                    return v_flex().size_full().into_any_element();
                };
                self.herdr_layout_detail(item, cx).into_any_element()
            }
        }
    }

    fn herdr_mod_detail(&self, item: &herdr::InstalledMod, cx: &mut Context<Self>) -> Div {
        let audit = self
            .herdr
            .audits
            .get(&(ArtifactKind::Mod, item.name.clone()));
        let update = self
            .herdr
            .updates
            .get(&(ArtifactKind::Mod, item.name.clone()));
        let check_outcome = self.herdr.checks.get(&item.name);
        let key = approval_key(ArtifactKind::Mod, &item.name);
        let approved = cx
            .try_global::<Running>()
            .map(|r| Approvals::read(&r.gateway.home().audit_approvals()))
            .is_some_and(|a| a.is_approved(&key, item.hash.as_deref()));

        let header = self
            .panel_header(item.name.clone(), cx)
            .child(shell::badge(Tag::secondary()).xsmall().child(keeper_short(
                item.keeper,
                item.symlink.is_some(),
                item.edited,
            )))
            .when(update.is_some(), |h| {
                h.child(
                    Button::new("herdr-update-one")
                        .primary()
                        .xsmall()
                        .label(t!("Update").into_owned())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.run("herdr.update-chosen", window, cx);
                        })),
                )
            })
            .child(
                Button::new("herdr-run-check")
                    .outline()
                    .xsmall()
                    .disabled(self.herdr.verifying)
                    .label(if self.herdr.verifying {
                        t!("Checking…").into_owned()
                    } else {
                        t!("Run Check").into_owned()
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.run("herdr.verify", window, cx);
                    })),
            )
            .when(item.keeper == Keeper::Managed && !item.edited, |h| {
                h.child(
                    Button::new("herdr-remove-one")
                        .danger()
                        .xsmall()
                        .label(t!("Remove").into_owned())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.run("herdr.remove", window, cx);
                        })),
                )
            });

        let home = client_home(cx);
        let shown_path = match item.path.strip_prefix(&home) {
            Ok(inside) => format!("~/{}", inside.display()),
            Err(_) => item.path.display().to_string(),
        };

        let mut meta_parts = Vec::new();
        if let Some(place) = &item.meta.place {
            meta_parts.push(format!("place: {place}"));
        }
        if let Some(size) = item.meta.size {
            meta_parts.push(format!("size: {size}px"));
        }
        if item.meta.focusable {
            meta_parts.push("focusable".to_string());
        }
        if item.meta.palette_count > 0 {
            meta_parts.push(format!("{} palette entry(s)", item.meta.palette_count));
        }
        if item.meta.link_handler_count > 0 {
            meta_parts.push(format!("{} link handler(s)", item.meta.link_handler_count));
        }

        let mut body = v_flex()
            .gap_4()
            .p_4()
            .when_some(item.source.clone(), |b, src| {
                b.child(field(t!("Source"), div().text_sm().child(src), cx))
            })
            .child(field(
                t!("Folder"),
                h_flex().child(shell::code_chip(shown_path, cx)),
                cx,
            ))
            .when_some(item.symlink.clone(), |b, target| {
                b.child(field(
                    t!("Linked to"),
                    h_flex().child(shell::code_chip(target.display().to_string(), cx)),
                    cx,
                ))
            })
            .when(!meta_parts.is_empty(), |b| {
                b.child(field(
                    t!("Manifest"),
                    div().text_sm().child(meta_parts.join(" · ")),
                    cx,
                ))
            });

        if let Some(report) = audit {
            let caps = report.capabilities.labels();
            if !caps.is_empty() {
                let mut strip = h_flex().gap_1p5().flex_wrap();
                for cap in caps {
                    strip = strip.child(shell::badge(Tag::secondary()).xsmall().child(cap));
                }
                body = body.child(field(t!("Capabilities"), strip, cx));
            }
            if report.has_warnings() || report.has_errors() || !report.validation.is_empty() {
                let label = item.name.clone();
                let controls = if approved {
                    let k = key.clone();
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            shell::badge(Tag::success())
                                .xsmall()
                                .child(t!("Approved for this version").into_owned()),
                        )
                        .child(
                            Button::new("revoke-herdr-audit")
                                .ghost()
                                .xsmall()
                                .label(t!("Revoke").into_owned())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.set_audit_approval(
                                        k.clone(),
                                        None,
                                        label.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        )
                } else if let Some(hash) = item.hash.clone() {
                    let k = key.clone();
                    h_flex().gap_2().items_center().child(
                        Button::new("approve-herdr-audit")
                            .ghost()
                            .xsmall()
                            .label(t!("Approve This Version").into_owned())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_audit_approval(
                                    k.clone(),
                                    Some(hash.clone()),
                                    label.clone(),
                                    window,
                                    cx,
                                );
                            })),
                    )
                } else {
                    h_flex()
                };
                body = body.child(field(
                    t!("To read first"),
                    v_flex()
                        .gap_2()
                        .child(controls)
                        .child(render_audit_report(report, cx)),
                    cx,
                ));
            }
        }

        if let Some(outcome) = check_outcome {
            let mut panel = v_flex().gap_1p5().child(
                h_flex().gap_2().items_center().child(
                    shell::badge(if outcome.passed {
                        Tag::success()
                    } else {
                        Tag::danger()
                    })
                    .xsmall()
                    .child(if outcome.passed {
                        t!("Passed").into_owned()
                    } else {
                        t!("Failed").into_owned()
                    }),
                ),
            );
            if !outcome.stderr.is_empty() {
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(outcome.stderr.clone()),
                );
            }
            if !outcome.stdout.is_empty() {
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(outcome.stdout.clone()),
                );
            }
            body = body.child(field(t!("herdr-app check"), panel, cx));
        }

        v_flex().size_full().child(header).child(
            div()
                .id("herdr-detail")
                .flex_1()
                .overflow_y_scroll()
                .child(body),
        )
    }

    fn herdr_layout_detail(&self, item: &herdr::InstalledLayout, cx: &mut Context<Self>) -> Div {
        let audit = self
            .herdr
            .audits
            .get(&(ArtifactKind::Layout, item.name.clone()));
        let update = self
            .herdr
            .updates
            .get(&(ArtifactKind::Layout, item.name.clone()));

        let header = self
            .panel_header(item.name.clone(), cx)
            .child(shell::badge(Tag::secondary()).xsmall().child(keeper_short(
                item.keeper,
                item.symlink.is_some(),
                item.edited,
            )))
            .when(update.is_some(), |h| {
                h.child(
                    Button::new("herdr-layout-update")
                        .primary()
                        .xsmall()
                        .label(t!("Update").into_owned())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.run("herdr.update-chosen", window, cx);
                        })),
                )
            })
            .when(item.keeper == Keeper::Managed && !item.edited, |h| {
                h.child(
                    Button::new("herdr-layout-remove")
                        .danger()
                        .xsmall()
                        .label(t!("Remove").into_owned())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.run("herdr.remove", window, cx);
                        })),
                )
            });

        let home = client_home(cx);
        let shown_path = match item.path.strip_prefix(&home) {
            Ok(inside) => format!("~/{}", inside.display()),
            Err(_) => item.path.display().to_string(),
        };

        let mut body = v_flex()
            .gap_4()
            .p_4()
            .when_some(item.source.clone(), |b, src| {
                b.child(field(t!("Source"), div().text_sm().child(src), cx))
            })
            .child(field(
                t!("File"),
                h_flex().child(shell::code_chip(shown_path, cx)),
                cx,
            ))
            .when(!item.referenced_mods.is_empty(), |b| {
                b.child(field(
                    t!("Mods used"),
                    div().text_sm().child(item.referenced_mods.join(", ")),
                    cx,
                ))
            });

        if let Some(report) = audit
            && (report.has_warnings() || !report.validation.is_empty())
        {
            body = body.child(field(
                t!("To read first"),
                render_audit_report(report, cx),
                cx,
            ));
        }

        v_flex().size_full().child(header).child(
            div()
                .id("herdr-layout-detail")
                .flex_1()
                .overflow_y_scroll()
                .child(body),
        )
    }

    fn herdr_adding_detail(&self, adding: &Adding, cx: &mut Context<Self>) -> Div {
        let header = self
            .panel_header(t!("Add Herdr Mods or Layouts"), cx)
            .child(
                Button::new("herdr-add-cancel")
                    .ghost()
                    .xsmall()
                    .label(t!("Cancel").into_owned())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.herdr.adding = None;
                        cx.notify();
                    })),
            );

        let input_row = h_flex()
            .gap_2()
            .items_center()
            .child(div().flex_1().child(small_field(&adding.field)))
            .child(
                Button::new("herdr-fetch")
                    .primary()
                    .small()
                    .label(t!("Fetch").into_owned())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.fetch_herdr(window, cx);
                    })),
            );

        let mut body = v_flex().gap_4().p_4().child(input_row).child(hint(
            t!("Static audit runs before install. herdr-app check never runs automatically on untrusted previews."),
            cx,
        ));

        match &adding.state {
            Step::Typing => {}
            Step::Fetching(src) => {
                body = body.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("Fetching %{src}…", src = src).into_owned()),
                );
            }
            Step::Failed(message) => {
                body = body.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(message.clone()),
                );
            }
            Step::Found {
                preview,
                chosen_mods,
                chosen_layouts,
            } => {
                let mut list = v_flex().gap_3();
                let mut has_keys = false;

                for item in &preview.mods {
                    if item.keys_diff.is_some() {
                        has_keys = true;
                    }
                    let checked = chosen_mods.contains(&item.found.name);
                    let name = item.found.name.clone();
                    let caps = item.audit.capabilities.labels().join(", ");
                    list = list.child(
                        v_flex()
                            .gap_1()
                            .child(
                                Checkbox::new(SharedString::from(format!("pick-mod-{name}")))
                                    .checked(checked)
                                    .label(if caps.is_empty() {
                                        format!("mod {name}")
                                    } else {
                                        format!("mod {name} — {caps}")
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(Adding {
                                            state: Step::Found { chosen_mods, .. },
                                            ..
                                        }) = this.herdr.adding.as_mut()
                                        {
                                            if !chosen_mods.remove(&name) {
                                                chosen_mods.insert(name.clone());
                                            }
                                            cx.notify();
                                        }
                                    })),
                            )
                            .when(
                                item.audit.has_warnings() || !item.audit.validation.is_empty(),
                                |v| v.child(render_audit_report(&item.audit, cx)),
                            ),
                    );
                }

                for item in &preview.layouts {
                    if item.keys_diff.is_some() {
                        has_keys = true;
                    }
                    let checked = chosen_layouts.contains(&item.found.name);
                    let name = item.found.name.clone();
                    list = list.child(
                        v_flex()
                            .gap_1()
                            .child(
                                Checkbox::new(SharedString::from(format!("pick-layout-{name}")))
                                    .checked(checked)
                                    .label(format!("layout {name}"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(Adding {
                                            state: Step::Found { chosen_layouts, .. },
                                            ..
                                        }) = this.herdr.adding.as_mut()
                                        {
                                            if !chosen_layouts.remove(&name) {
                                                chosen_layouts.insert(name.clone());
                                            }
                                            cx.notify();
                                        }
                                    })),
                            )
                            .when(
                                item.audit.has_warnings() || !item.audit.validation.is_empty(),
                                |v| v.child(render_audit_report(&item.audit, cx)),
                            ),
                    );
                }

                if has_keys {
                    list = list.child(
                        Checkbox::new("herdr-merge-keys")
                            .checked(adding.merge_keys)
                            .label(t!("Merge non-conflicting bindings from keys.json").into_owned())
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(adding) = this.herdr.adding.as_mut() {
                                    adding.merge_keys = !adding.merge_keys;
                                    cx.notify();
                                }
                            })),
                    );
                }

                let total = chosen_mods.len() + chosen_layouts.len();
                body = body.child(list).child(
                    h_flex().gap_2().child(
                        Button::new("herdr-install-chosen")
                            .primary()
                            .disabled(total == 0)
                            .label(t!("Install (%{count})", count = total).into_owned())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.install_herdr(window, cx);
                            })),
                    ),
                );
            }
        }

        v_flex().size_full().child(header).child(
            div()
                .id("herdr-adding")
                .flex_1()
                .overflow_y_scroll()
                .child(body),
        )
    }
}

fn keeper_short(keeper: Keeper, symlink: bool, edited: bool) -> String {
    if symlink {
        t!("Linked").into_owned()
    } else if edited {
        t!("Managed (edited)").into_owned()
    } else {
        match keeper {
            Keeper::Shipped => t!("Shipped by Herdr").into_owned(),
            Keeper::Managed => t!("Managed").into_owned(),
            Keeper::Unmanaged => t!("Your own").into_owned(),
        }
    }
}

fn render_audit_report(report: &AuditReport, cx: &App) -> Div {
    let mut list = v_flex().gap_1p5();
    for issue in &report.validation {
        let tag = match issue.level {
            ValidationLevel::Error => shell::badge(Tag::danger()).xsmall().child("error"),
            ValidationLevel::Warning => shell::badge(Tag::warning()).xsmall().child("warn"),
        };
        list = list.child(
            h_flex().gap_1p5().items_center().child(tag).child(
                div()
                    .text_xs()
                    .child(format!("{}: {}", issue.file, issue.message)),
            ),
        );
    }
    for finding in &report.findings {
        if finding.severity == ModSeverity::Info {
            continue;
        }
        let tag = match finding.severity {
            ModSeverity::High => shell::badge(Tag::danger()).xsmall().child("high"),
            ModSeverity::Medium => shell::badge(Tag::warning()).xsmall().child("medium"),
            ModSeverity::Info => shell::badge(Tag::secondary()).xsmall().child("info"),
        };
        list = list.child(
            v_flex()
                .gap_0p5()
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(tag)
                        .child(div().text_xs().font_semibold().child(finding.place()))
                        .child(div().text_xs().child(finding.rule.says())),
                )
                .when(!finding.excerpt.is_empty(), |v| {
                    v.child(
                        div()
                            .pl_4()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(finding.excerpt.clone()),
                    )
                }),
        );
    }
    list
}
