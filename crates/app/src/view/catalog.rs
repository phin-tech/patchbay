//! The curated Services catalog inside Add Server: browse or search common developer services (GitHub, AWS,
//! Google Cloud, Cloudflare, Statsig, …), pick servers from multi-server providers, fill in any setup parameters,
//! jump to matching agent skills, and load or export shareable catalog JSON files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use gpui_kit::component::checkbox::Checkbox;
use patchbay_core::Home;
use patchbay_core::catalog::{Catalog, CatalogServer, Category, ServerKind, Service};

use super::editor::{Body, NewTab};
use super::*;

/// The catalog browser state while Add Server is open.
pub struct CatalogPicker {
    pub catalog: Catalog,
    /// Non-fatal problems in custom JSON catalogs under `~/.config/patchbay/catalogs/`.
    pub errors: Vec<String>,
    pub search: Entity<InputState>,
    pub category: Option<Category>,
    /// The service currently opened for choosing servers, filling params or browsing matching skills.
    pub picked: Option<PickedService>,
    _search: Subscription,
}

/// A service opened from the catalog list.
pub struct PickedService {
    pub service_id: String,
    /// Checked servers, by server ID.
    pub selected: BTreeSet<String>,
    /// Parameter input fields, keyed by `(server_id, param_key)`.
    pub params: BTreeMap<(String, String), Entity<InputState>>,
    _params: Vec<Subscription>,
}

impl CatalogPicker {
    pub(super) fn new(
        home: Option<&Home>,
        window: &mut Window,
        cx: &mut Context<MainView>,
    ) -> Self {
        let (catalog, errors) = match home {
            Some(home) => Catalog::load(home),
            None => (Catalog::builtin(), Vec::new()),
        };
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("Search GitHub, AWS, Cloudflare, Statsig…").into_owned())
        });
        let subscription = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        CatalogPicker {
            catalog,
            errors,
            search,
            category: None,
            picked: None,
            _search: subscription,
        }
    }

    pub(super) fn reload(&mut self, home: &Home) {
        let (catalog, errors) = Catalog::load(home);
        self.catalog = catalog;
        self.errors = errors;
        if let Some(picked) = &self.picked
            && self.catalog.service(&picked.service_id).is_none()
        {
            self.picked = None;
        }
    }

    /// Builds the servers checked in the opened service, ready to add to `patchbay.toml`.
    pub(super) fn selected_servers(&self, cx: &App) -> Result<Vec<Pasted>, String> {
        let Some(picked) = &self.picked else {
            return Err(String::new());
        };
        let Some(service) = self.catalog.service(&picked.service_id) else {
            return Err(String::new());
        };
        let mut out = Vec::new();
        for server in &service.servers {
            if !picked.selected.contains(&server.id) {
                continue;
            }
            let values: BTreeMap<String, String> = server
                .params
                .iter()
                .map(|param| {
                    let value = picked
                        .params
                        .get(&(server.id.clone(), param.key.clone()))
                        .map(|field| field.read(cx).value().to_string())
                        .or_else(|| param.default.clone())
                        .unwrap_or_default();
                    (param.key.clone(), value)
                })
                .collect();
            out.push(
                server
                    .to_pasted(&values)
                    .map_err(|error| error.to_string())?,
            );
        }
        if out.is_empty() {
            Err(t!("Choose at least one server to add").into_owned())
        } else {
            Ok(out)
        }
    }
}

impl MainView {
    pub(super) fn catalog_picker_mut(&mut self) -> Option<&mut CatalogPicker> {
        match &mut self.editor.as_mut()?.body {
            Body::Paste {
                catalog: Some(picker),
                ..
            } => Some(picker),
            _ => None,
        }
    }

    pub(super) fn set_new_tab(&mut self, tab: NewTab, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match &mut self.editor.as_mut().map(|editor| &mut editor.body) {
            Some(Body::Paste {
                tab: current,
                field,
                catalog,
                ..
            }) => {
                *current = tab;
                match tab {
                    NewTab::Services => catalog
                        .as_ref()
                        .map(|picker| picker.search.read(cx).focus_handle(cx)),
                    NewTab::Paste => Some(field.read(cx).focus_handle(cx)),
                }
            }
            _ => None,
        };
        if let Some(handle) = focus {
            handle.focus(window, cx);
        }
        self.reread(cx);
    }

    pub(super) fn set_catalog_category(
        &mut self,
        category: Option<Category>,
        cx: &mut Context<Self>,
    ) {
        if let Some(picker) = self.catalog_picker_mut() {
            picker.category = category;
            cx.notify();
        }
    }

    /// Opens a service from the catalog to choose its servers, fill in setup parameters, or browse its skills.
    pub(super) fn open_catalog_service(
        &mut self,
        service_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing: BTreeSet<String> = self
            .servers
            .iter()
            .map(|server| server.name.clone())
            .collect();
        let service = {
            let Some(picker) = self.catalog_picker_mut() else {
                return;
            };
            let Some(service) = picker.catalog.service(service_id).cloned() else {
                return;
            };
            service
        };

        // Pre-select the single server, or for multi-server providers pre-select the first one not already added
        // (or the first overall if all are added) so adding takes one click without dumping 5 servers unasked.
        let mut selected = BTreeSet::new();
        if service.servers.len() == 1 {
            selected.insert(service.servers[0].id.clone());
        } else if let Some(first_new) = service
            .servers
            .iter()
            .find(|server| !existing.contains(&server.id))
        {
            selected.insert(first_new.id.clone());
        } else if let Some(first) = service.servers.first() {
            selected.insert(first.id.clone());
        }

        let mut params = BTreeMap::new();
        let mut subscriptions = Vec::new();
        for server in &service.servers {
            for param in &server.params {
                let placeholder = param
                    .placeholder
                    .clone()
                    .unwrap_or_else(|| param.label.clone());
                let default_value = param.default.clone().unwrap_or_default();
                let field = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(placeholder)
                        .default_value(default_value)
                });
                subscriptions.push(cx.subscribe_in(
                    &field,
                    window,
                    |this, _, event: &InputEvent, window, cx| match event {
                        InputEvent::Change => this.reread(cx),
                        InputEvent::PressEnter { .. } => this.save_editor(window, cx),
                        _ => {}
                    },
                ));
                params.insert((server.id.clone(), param.key.clone()), field);
            }
        }

        let first_param = service.servers.iter().find_map(|server| {
            selected.contains(&server.id).then(|| {
                server.params.first().and_then(|param| {
                    params
                        .get(&(server.id.clone(), param.key.clone()))
                        .map(|field| field.read(cx).focus_handle(cx))
                })
            })?
        });

        if let Some(picker) = self.catalog_picker_mut() {
            picker.picked = Some(PickedService {
                service_id: service.id,
                selected,
                params,
                _params: subscriptions,
            });
        }
        if let Some(handle) = first_param {
            handle.focus(window, cx);
        }
        self.reread(cx);
    }

    pub(super) fn close_catalog_service(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = if let Some(picker) = self.catalog_picker_mut() {
            picker.picked = None;
            Some(picker.search.read(cx).focus_handle(cx))
        } else {
            None
        };
        if let Some(handle) = search {
            handle.focus(window, cx);
        }
        self.reread(cx);
    }

    pub(super) fn toggle_catalog_server(
        &mut self,
        server_id: &str,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(picker) = self.catalog_picker_mut()
            && let Some(picked) = &mut picker.picked
        {
            if checked {
                picked.selected.insert(server_id.to_string());
            } else {
                picked.selected.remove(server_id);
            }
        }
        self.reread(cx);
    }

    /// Adds a one-click catalog service straight into `patchbay.toml` without opening an intermediate form.
    pub(super) fn quick_add_catalog_service(
        &mut self,
        service_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let built = {
            let Some(picker) = self.catalog_picker_mut() else {
                return;
            };
            let Some(service) = picker.catalog.service(service_id) else {
                return;
            };
            let Some(server) = service.servers.first() else {
                return;
            };
            server.to_pasted(&server.default_params())
        };
        match built {
            Ok(server) => self.save_servers(vec![server], Editing::New, window, cx),
            Err(error) => Toast::error(error.to_string()).show(window, cx),
        }
    }

    /// Lets the person pick a shared catalog JSON file and copies it into `~/.config/patchbay/catalogs/`.
    pub(super) fn import_catalog_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(home) = cx
            .try_global::<Running>()
            .map(|running| running.gateway.home().clone())
        else {
            return;
        };
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!("Load Catalog JSON").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let imported = Catalog::import_file(&home, &path);
            let _ = this.update_in(cx, |this, window, cx| match imported {
                Ok((filename, count)) => {
                    let stored = home.catalogs().join(&filename);
                    if let Some(picker) = this.catalog_picker_mut() {
                        picker.reload(&home);
                    } else {
                        this.start_editing(Editing::New, window, cx);
                    }
                    let said = if count == 1 {
                        t!("Loaded 1 service from %{file}", file = filename)
                    } else {
                        t!(
                            "Loaded %{count} services from %{file}",
                            count = count,
                            file = filename
                        )
                    };
                    Toast::new(said)
                        .key("catalog-import")
                        .undo(move |_, _| {
                            let _ = std::fs::remove_file(&stored);
                        })
                        .show(window, cx);
                    cx.notify();
                }
                Err(error) => Toast::error(error.to_string()).show(window, cx),
            });
        })
        .detach();
    }

    /// Saves the current catalog (built-in plus any loaded custom JSONs) as a shareable `catalog.json`.
    pub(super) fn export_catalog_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let json = {
            let home = cx
                .try_global::<Running>()
                .map(|running| running.gateway.home().clone());
            let (catalog, _) = match home.as_ref() {
                Some(home) => Catalog::load(home),
                None => (Catalog::builtin(), Vec::new()),
            };
            catalog.export_json(&[])
        };
        let folder = std::env::var_os("HOME").map_or_else(
            || PathBuf::from("/"),
            |home| PathBuf::from(home).join("Desktop"),
        );
        let chosen = cx.prompt_for_new_path(&folder, Some("patchbay-catalog.json"));
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let written = patchbay_core::write_atomically(&path, json.as_bytes());
            let _ = cx.update(|window, cx| match written {
                Ok(()) => Toast::new(t!("Saved %{file}", file = path.display().to_string()))
                    .key("catalog-export")
                    .show(window, cx),
                Err(error) => {
                    Toast::error(t!("Couldn't save it: %{error}", error = error.to_string()))
                        .show(window, cx)
                }
            });
        })
        .detach();
    }

    /// Renders either the searchable Services browser or the detail view for a picked service.
    pub(super) fn catalog_panel(&self, picker: &CatalogPicker, cx: &Context<Self>) -> Div {
        if let Some(picked) = &picker.picked
            && let Some(service) = picker.catalog.service(&picked.service_id)
        {
            return self.catalog_service_detail(service, picked, cx);
        }
        self.catalog_browser(picker, cx)
    }

    fn catalog_browser(&self, picker: &CatalogPicker, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let query = picker.search.read(cx).value().trim().to_string();
        let shown = picker.catalog.filter(&query, picker.category);
        let existing: BTreeSet<&str> = self
            .servers
            .iter()
            .map(|server| server.name.as_str())
            .collect();

        let chip = |id: &'static str, label: String, active: bool, category: Option<Category>| {
            let button = Button::new(id).xsmall().label(label);
            let button = if active {
                button.outline()
            } else {
                button.ghost()
            };
            button.on_click(cx.listener(move |this, _, _, cx| {
                this.set_catalog_category(category, cx);
            }))
        };

        let categories = h_flex()
            .gap_1()
            .flex_wrap()
            .child(chip(
                "cat-all",
                t!("All").into_owned(),
                picker.category.is_none(),
                None,
            ))
            .children(Category::ALL.into_iter().map(|category| {
                let id = match category {
                    Category::Cloud => "cat-cloud",
                    Category::Code => "cat-code",
                    Category::Observability => "cat-observability",
                    Category::Databases => "cat-databases",
                    Category::Docs => "cat-docs",
                    Category::Productivity => "cat-productivity",
                    Category::Browser => "cat-browser",
                };
                chip(
                    id,
                    t!(category.label()).into_owned(),
                    picker.category == Some(category),
                    Some(category),
                )
            }));

        v_flex()
            .gap_3()
            .p_4()
            .when(!picker.errors.is_empty(), |this| {
                this.child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(theme.radius)
                        .border_1()
                        .border_color(theme.warning)
                        .children(picker.errors.iter().map(|error| {
                            div()
                                .text_sm()
                                .text_color(theme.warning)
                                .child(error.clone())
                        })),
                )
            })
            .child(small_field(&picker.search))
            .child(categories)
            .when(shown.is_empty(), |this| {
                this.child(
                    v_flex()
                        .gap_2()
                        .py_6()
                        .items_center()
                        .child(hint(t!("No services match that search."), cx))
                        .child(
                            Button::new("switch-to-paste")
                                .outline()
                                .xsmall()
                                .label(t!("Paste JSON, Command or URL Instead").into_owned())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_new_tab(NewTab::Paste, window, cx);
                                })),
                        ),
                )
            })
            .child(
                v_flex().gap_2().children(
                    shown
                        .into_iter()
                        .map(|service| self.service_card(service, &existing, cx)),
                ),
            )
            .child(
                h_flex()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .justify_between()
                    .gap_2()
                    .flex_wrap()
                    .child(hint(
                        t!("Curated services JSON. Share yours or load one from your team."),
                        cx,
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("catalog-import-footer")
                                    .link()
                                    .xsmall()
                                    .label(t!("Load JSON…").into_owned())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.import_catalog_json(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("catalog-export-footer")
                                    .link()
                                    .xsmall()
                                    .label(t!("Export JSON…").into_owned())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.export_catalog_json(window, cx);
                                    })),
                            ),
                    ),
            )
    }

    fn service_card(
        &self,
        service: &Service,
        existing: &BTreeSet<&str>,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let hover = theme.list_hover;
        let id = service.id.clone();
        let added_count = service
            .servers
            .iter()
            .filter(|server| existing.contains(server.id.as_str()))
            .count();
        let total = service.servers.len();
        let all_added = total > 0 && added_count == total;

        let kind_tag = if total == 1 {
            Some(kind_badge(service.servers[0].kind()))
        } else {
            Some(
                shell::badge(Tag::secondary())
                    .xsmall()
                    .child(t!("%{count} servers", count = total).into_owned()),
            )
        };

        let one_click = service.is_one_click();
        let action_button = if one_click && !all_added {
            Button::new(SharedString::from(format!("quick-add-{id}")))
                .outline()
                .xsmall()
                .label(t!("Add").into_owned())
                .on_click(cx.listener({
                    let id = id.clone();
                    move |this, _, window, cx| this.quick_add_catalog_service(&id, window, cx)
                }))
        } else if one_click && all_added {
            Button::new(SharedString::from(format!("open-svc-{id}")))
                .ghost()
                .xsmall()
                .label(t!("Details").into_owned())
                .on_click(cx.listener({
                    let id = id.clone();
                    move |this, _, window, cx| this.open_catalog_service(&id, window, cx)
                }))
        } else {
            Button::new(SharedString::from(format!("open-svc-{id}")))
                .outline()
                .xsmall()
                .label(t!("Choose…").into_owned())
                .on_click(cx.listener({
                    let id = id.clone();
                    move |this, _, window, cx| this.open_catalog_service(&id, window, cx)
                }))
        };

        h_flex()
            .id(SharedString::from(format!("service-card-{id}")))
            .items_center()
            .justify_between()
            .gap_3()
            .px_3()
            .py_2p5()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .hover(move |card| card.bg(hover))
            .cursor_pointer()
            .on_click(cx.listener({
                let id = id.clone();
                move |this, _, window, cx| this.open_catalog_service(&id, window, cx)
            }))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .items_center()
                            .child(div().font_semibold().child(service.name.clone()))
                            .children(kind_tag)
                            .when(!service.skills.is_empty(), |row| {
                                row.child(
                                    shell::badge(Tag::secondary())
                                        .xsmall()
                                        .child(t!("+ Skills").into_owned()),
                                )
                            })
                            .when(all_added, |row| {
                                row.child(
                                    shell::badge(Tag::success())
                                        .xsmall()
                                        .child(t!("Added").into_owned()),
                                )
                            })
                            .when(!all_added && added_count > 0, |row| {
                                row.child(
                                    shell::badge(Tag::success()).xsmall().child(
                                        t!(
                                            "%{added} of %{total} added",
                                            added = added_count,
                                            total = total
                                        )
                                        .into_owned(),
                                    ),
                                )
                            })
                            .when_some(service.source.clone(), |row, source| {
                                row.child(shell::badge(Tag::secondary()).xsmall().child(source))
                            }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(service.summary.clone()),
                    ),
            )
            .child(div().flex_none().child(action_button))
            .into_any_element()
            // Wrap back into Div for uniform layout composition.
            .pipe(|el| div().child(el))
    }

    fn catalog_service_detail(
        &self,
        service: &Service,
        picked: &PickedService,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let existing: BTreeSet<&str> = self
            .servers
            .iter()
            .map(|server| server.name.as_str())
            .collect();
        let multi = service.servers.len() > 1;
        let read_error = self
            .editor
            .as_ref()
            .and_then(|editor| editor.read.as_ref().err())
            .filter(|reason| !reason.is_empty())
            .cloned();

        v_flex()
            .gap_4()
            .p_4()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("catalog-back")
                            .ghost()
                            .xsmall()
                            .label(t!("← All Services").into_owned())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_catalog_service(window, cx);
                            })),
                    )
                    .when_some(service.website.clone(), |row, website| {
                        row.child(
                            Button::new("catalog-website")
                                .link()
                                .xsmall()
                                .label(t!("Website").into_owned())
                                .on_click(move |_, _, cx| cx.open_url(&website)),
                        )
                    }),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().text_lg().font_semibold().child(service.name.clone()))
                            .when_some(service.source.clone(), |row, source| {
                                row.child(shell::badge(Tag::secondary()).xsmall().child(source))
                            }),
                    )
                    .child(hint(service.summary.clone(), cx)),
            )
            .child(
                section(
                    if multi {
                        t!("Servers to add")
                    } else {
                        t!("Server")
                    },
                    cx,
                )
                .children(service.servers.iter().map(|server| {
                    self.catalog_server_row(
                        server,
                        picked,
                        multi,
                        existing.contains(server.id.as_str()),
                        cx,
                    )
                })),
            )
            .when_some(read_error, |this, reason| {
                this.child(div().text_sm().text_color(theme.danger).child(reason))
            })
            .when(!service.skills.is_empty(), |this| {
                this.child(section(t!("Matching agent skills"), cx).children(
                    service.skills.iter().enumerate().map(|(index, skill)| {
                        let source = skill.source.clone();
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .p_3()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.group_box)
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(h_flex().child(shell::code_chip(source.clone(), cx)))
                                    .child(hint(skill.description.clone(), cx)),
                            )
                            .child(
                                Button::new(("browse-skill", index))
                                    .outline()
                                    .xsmall()
                                    .label(t!("Browse Skills…").into_owned())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.start_adding_skills_from(&source, window, cx);
                                    })),
                            )
                    }),
                ))
            })
    }

    fn catalog_server_row(
        &self,
        server: &CatalogServer,
        picked: &PickedService,
        multi: bool,
        already_added: bool,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let checked = picked.selected.contains(&server.id);
        let server_id = server.id.clone();
        let target = match (&server.url, &server.command) {
            (Some(url), _) => url.clone(),
            (None, Some(command)) => std::iter::once(command.clone())
                .chain(server.args.iter().cloned())
                .collect::<Vec<_>>()
                .join(" "),
            (None, None) => String::new(),
        };

        let header = h_flex()
            .gap_2()
            .items_center()
            .flex_wrap()
            .when(multi, |row| {
                row.child(
                    Checkbox::new(SharedString::from(format!("pick-{server_id}")))
                        .checked(checked)
                        .on_click(cx.listener({
                            let server_id = server_id.clone();
                            move |this, on: &bool, _, cx| {
                                this.toggle_catalog_server(&server_id, *on, cx);
                            }
                        })),
                )
            })
            .child(div().font_semibold().child(server.name.clone()))
            .child(kind_badge(server.kind()))
            .when(already_added, |row| {
                row.child(
                    shell::badge(Tag::warning())
                        .xsmall()
                        .child(t!("Already added").into_owned()),
                )
            });

        let mut notes: Vec<String> = Vec::new();
        if server.kind() == ServerKind::OAuth {
            notes.push(t!("Signs in with your browser once it's added.").into_owned());
        }
        for secret in server.secrets.values() {
            if let Some(prompt) = &secret.prompt {
                notes.push(
                    t!(
                        "Asks you for %{secret} and keeps it in the Keychain.",
                        secret = prompt
                    )
                    .into_owned(),
                );
            }
        }
        if already_added && checked {
            notes.push(t!("Replaces the %{server} you have.", server = server.id).into_owned());
        }

        v_flex()
            .gap_2()
            .p_3()
            .rounded(theme.radius)
            .border_1()
            .border_color(if checked { theme.primary } else { theme.border })
            .bg(theme.group_box)
            .child(header)
            .child(hint(server.summary.clone(), cx))
            .child(h_flex().child(shell::code_chip(target, cx)))
            .when(checked && !server.params.is_empty(), |card| {
                card.child(
                    v_flex()
                        .gap_2()
                        .pt_1()
                        .children(server.params.iter().map(|param| {
                            let key = (server.id.clone(), param.key.clone());
                            let input = picked.params.get(&key);
                            let label = if param.required {
                                param.label.clone()
                            } else {
                                t!("%{label} (optional)", label = param.label).into_owned()
                            };
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(theme.muted_foreground)
                                        .child(label),
                                )
                                .children(input.map(small_field))
                                .when_some(param.hint.clone(), |col, text| {
                                    col.child(hint(text, cx))
                                })
                        })),
                )
            })
            .children(notes.into_iter().map(|note| {
                div()
                    .text_sm()
                    .text_color(if note.starts_with(&*t!("Replaces")) {
                        theme.warning
                    } else {
                        theme.muted_foreground
                    })
                    .child(note)
            }))
    }
}

fn kind_badge(kind: ServerKind) -> Tag {
    let (tag, label) = match kind {
        ServerKind::OAuth => (Tag::secondary(), t!("OAuth")),
        ServerKind::Key => (Tag::warning(), t!("API Key")),
        ServerKind::Open => (Tag::success(), t!("No auth")),
        ServerKind::Local => (Tag::secondary(), t!("Local")),
    };
    shell::badge(tag).xsmall().child(label.into_owned())
}

trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}

impl<T> Pipe for T {}
