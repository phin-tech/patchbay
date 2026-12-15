//! The `patchbay` command. It's the app's own binary: given a command it knows, `main` runs it here and exits
//! before any window opens. Anything else opens the app, since macOS starts apps with arguments of its own.
//!
//! Being the app's binary matters for the Keychain: the secrets the command line keeps are the app's, with no
//! second program to allow.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

use patchbay_core::clients::{Choices, Client, Layout};
use patchbay_core::manifest::resolve;
use patchbay_core::secrets::Secrets;
use patchbay_core::{Home, version};
use patchbay_gateway::{Gateway, GatewayFile, View, client_entries, gateway_token, oauth};

mod catalog;
mod definitions;
mod herdr;
mod skills;
mod teams;

/// What a command line asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Version,
    Help,
    /// Runs the gateway without the app, until interrupted.
    Serve,
    /// The gateway over stdio, for clients that only run commands, at a route under `/mcp/` (`default`,
    /// `server/linear`, `small/compact`).
    Bridge {
        route: String,
    },
    Status,
    /// Keeps a secret, read from stdin, under a Keychain account (`me/github-token`).
    Secret {
        account: String,
    },
    SignIn {
        server: String,
    },
    SignOut {
        server: String,
    },
    Restart {
        server: Option<String>,
    },
    /// `server add [--name <name>] <paste…>` — adds a server from a URL, command, JSON or TOML snippet.
    ServerAdd {
        name: Option<String>,
        snippet: String,
    },
    /// `server remove <name>` — removes a server from `~/.config/patchbay/patchbay.toml`.
    ServerRemove {
        name: String,
    },
    /// `import [--apply]` — gather MCP servers from AI clients and optionally adopt them into Patchbay.
    Import {
        apply: bool,
    },
    /// `audit approvals`, `audit approve <key> <hash>`, `audit revoke <key>` — shared version-pinned approvals.
    AuditApprovals,
    AuditApprove {
        key: String,
        hash: String,
    },
    AuditRevoke {
        key: String,
    },
    /// Points a client at the gateway; a profile or a layout not given keeps the one chosen before.
    Connect {
        client: Client,
        profile: Option<String>,
        layout: Option<Layout>,
        /// Only these servers, in a profile of the client's own; `all` for every one.
        servers: Option<Vec<String>>,
    },
    Disconnect {
        client: Client,
    },
    Clients,
    /// `catalog [query]`, `catalog export`, `catalog import <file>`.
    Catalog(catalog::CatalogCommand),
    /// `add <id> [--set key=val…] [--all] [--skills]`: add a service from the catalog.
    Add(catalog::AddCommand),
    /// `skills add`, `list`, `remove`, `check` and `update`, as `npx skills` takes them.
    Skills(skills::Skills),
    /// `agents` and `instructions`: `add`, `list`, `remove`, `check`, `update` and `audit`, kept from git.
    Definitions(definitions::Definitions),
    /// `mods` and `layouts`: Herdr mods and layouts, with static audit and `herdr-app check`.
    Herdr(herdr::Herdr),
    /// `teams`, `teams add`, `check` and `update`: a team's servers and skills from its git repository.
    Teams(teams::Teams),
    /// Any of the read commands, formatted as JSON (`--json`).
    Json(Box<Command>),
    /// A command it knows, said wrongly.
    Wrong(String),
}

const USAGE: &str = "usage: patchbay <command>

  status                    the gateway's servers and what each needs
  secret <account>          keep a secret (read from stdin) in the Keychain, as `me/<name>`
  sign-in <server>          sign in to an OAuth server in the browser
  sign-out <server>         forget a server's sign-in
  restart [server]          restart one server on the running gateway, or reload every server
  server add [--name <name>] <url|command|json>
                            add or update an MCP server in patchbay.toml and reload the gateway
  server remove <name>      remove an MCP server from patchbay.toml and reload the gateway
  import [--apply]          list servers found in your AI clients; --apply adopts them into Patchbay
  clients                   the AI clients Patchbay knows and whether each is connected
  connect <client> [--servers a,b|all] [--profile <name>] [--layout one|per-server|compact]
                            point a client at the gateway: one entry (every server's tools under its
                            name), an entry for each server, or three tools that find and call the rest
  disconnect <client>       take Patchbay's entries out of a client
{CATALOG}
{SKILLS}
{DEFINITIONS}
{HERDR}
{TEAMS}
  serve                     run the gateway without the app
  bridge [route]            the gateway over stdio, for a client to run: default, server/<name>,
                            <profile>, <profile>/compact
  --version, --help

With no arguments, opens Patchbay. Your servers are in ~/.config/patchbay/patchbay.toml
(PATCHBAY_HOME moves it).";

/// The usage, with the skills commands in their place.
fn usage() -> String {
    USAGE
        .replace("{CATALOG}", catalog::USAGE)
        .replace("{SKILLS}", skills::USAGE)
        .replace("{DEFINITIONS}", definitions::USAGE)
        .replace("{HERDR}", herdr::USAGE)
        .replace("{TEAMS}", teams::USAGE)
}

/// The command `args` (without the program's name) ask for, or none, to open the app.
pub fn parse<S: AsRef<str>>(args: &[S]) -> Option<Command> {
    let raw: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
    let json = raw.contains(&"--json");
    let args: Vec<&str> = raw.into_iter().filter(|arg| *arg != "--json").collect();
    let route = |at: usize| args.get(at).map_or("default", |p| *p).to_string();
    let client = |at: usize| {
        args.get(at)
            .and_then(|slug| Client::from_slug(slug))
            .ok_or_else(|| {
                let known: Vec<&str> = Client::ALL.iter().map(|client| client.slug()).collect();
                format!("name a client: {}", known.join(", "))
            })
    };
    let named = |at: usize, what: &str| {
        args.get(at)
            .map(|name| (*name).to_string())
            .ok_or_else(|| format!("name the {what}"))
    };
    let command = match *args.first()? {
        "--version" | "-v" | "version" => Ok(Command::Version),
        "--help" | "-h" | "help" => Ok(Command::Help),
        "serve" => Ok(Command::Serve),
        "bridge" => Ok(Command::Bridge { route: route(1) }),
        "status" => Ok(Command::Status),
        "clients" => Ok(Command::Clients),
        "secret" => named(1, "secret's account, like me/github-token")
            .map(|account| Command::Secret { account }),
        "sign-in" => named(1, "server").map(|server| Command::SignIn { server }),
        "sign-out" => named(1, "server").map(|server| Command::SignOut { server }),
        "restart" => Ok(Command::Restart {
            server: args.get(1).map(|name| (*name).to_string()),
        }),
        "server" | "servers" => parse_server(&args[1..]),
        "import" => {
            let apply = args[1..]
                .iter()
                .any(|a| matches!(*a, "--apply" | "--all" | "-y"));
            Ok(Command::Import { apply })
        }
        "audit" => parse_audit(&args[1..]),
        "connect" => client(1).and_then(|client| connect_options(client, &args[2..])),
        "disconnect" => client(1).map(|client| Command::Disconnect { client }),
        "catalog" | "services" => catalog::parse_catalog(&args[1..]).map(Command::Catalog),
        "add" => catalog::parse_add(&args[1..]).map(Command::Add),
        "skills" => skills::parse(&args[1..]).map(Command::Skills),
        "agents" | "agent" => {
            definitions::parse(patchbay_core::definitions::Kind::Agent, &args[1..])
                .map(Command::Definitions)
        }
        "instructions" | "instruction" => {
            definitions::parse(patchbay_core::definitions::Kind::Instruction, &args[1..])
                .map(Command::Definitions)
        }
        "mods" | "mod" => {
            herdr::parse(patchbay_core::herdr::ArtifactKind::Mod, &args[1..]).map(Command::Herdr)
        }
        "layouts" | "layout" => {
            herdr::parse(patchbay_core::herdr::ArtifactKind::Layout, &args[1..]).map(Command::Herdr)
        }
        "teams" | "team" => teams::parse(&args[1..]).map(Command::Teams),
        _ => return None,
    };
    let command = command.unwrap_or_else(Command::Wrong);
    Some(if json && !matches!(command, Command::Wrong(_)) {
        Command::Json(Box::new(command))
    } else {
        command
    })
}

fn parse_audit(args: &[&str]) -> Result<Command, String> {
    match args.first().copied() {
        None | Some("approvals" | "list" | "ls") => Ok(Command::AuditApprovals),
        Some("approve") => {
            let key = args
                .get(1)
                .ok_or("give the item key to approve")?
                .to_string();
            let hash = args
                .get(2)
                .ok_or("give the content hash to approve")?
                .to_string();
            Ok(Command::AuditApprove { key, hash })
        }
        Some("revoke") => {
            let key = args
                .get(1)
                .ok_or("give the item key to revoke")?
                .to_string();
            Ok(Command::AuditRevoke { key })
        }
        Some(other) => Err(format!("audit doesn't do {other}")),
    }
}

fn parse_server(args: &[&str]) -> Result<Command, String> {
    match args.first().copied() {
        Some("add" | "a") => {
            let mut name = None;
            let mut rest = Vec::new();
            let mut iter = args[1..].iter();
            while let Some(arg) = iter.next() {
                match *arg {
                    "--name" | "-n" => {
                        let val = iter.next().ok_or("--name needs a server name")?;
                        name = Some((*val).to_string());
                    }
                    other => rest.push(other),
                }
            }
            let snippet = rest.join(" ").trim().to_string();
            if snippet.is_empty() {
                return Err("give a server URL, command, or JSON snippet".to_string());
            }
            Ok(Command::ServerAdd { name, snippet })
        }
        Some("remove" | "rm" | "delete") => {
            let name = args.get(1).ok_or("name the server to remove")?.to_string();
            Ok(Command::ServerRemove { name })
        }
        Some("adopt" | "import") => {
            let apply = args[1..]
                .iter()
                .any(|a| matches!(*a, "--apply" | "--all" | "-y"));
            Ok(Command::Import { apply })
        }
        Some(other) => Err(format!("server doesn't do {other}")),
        None => Err("say what to do with server: add or remove".to_string()),
    }
}

/// `connect`'s `--profile` and `--layout`.
fn connect_options(client: Client, args: &[&str]) -> Result<Command, String> {
    let (mut profile, mut layout, mut servers) = (None, None, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match *arg {
            "--profile" => profile = Some(args.next().ok_or("name the profile")?.to_string()),
            "--servers" => {
                let names = args.next().ok_or("name the servers, or all")?;
                servers = Some(names.split(',').map(str::to_string).collect());
            }
            "--layout" => {
                layout = Some(match *args.next().ok_or("name the layout")? {
                    "one" | "one-entry" => Layout::OneEntry,
                    "per-server" => Layout::PerServer,
                    "compact" => Layout::Compact,
                    other => {
                        return Err(format!(
                            "{other} isn't a layout: one, per-server or compact"
                        ));
                    }
                });
            }
            other => return Err(format!("connect doesn't take {other}")),
        }
    }
    Ok(Command::Connect {
        client,
        profile,
        layout,
        servers,
    })
}

impl Command {
    /// Runs the command, writing to `out`, and gives the exit status.
    pub fn run(self, out: &mut impl Write) -> io::Result<i32> {
        match self {
            Command::Json(inner) => inner.run_formatted(true, out),
            other => other.run_formatted(false, out),
        }
    }

    fn run_formatted(self, json: bool, out: &mut impl Write) -> io::Result<i32> {
        match self {
            Command::Json(inner) => return inner.run_formatted(true, out),
            Command::Version => writeln!(out, "patchbay {}", version())?,
            Command::Help => writeln!(out, "{}", usage())?,
            Command::Wrong(reason) => {
                writeln!(out, "patchbay: {reason}\n\n{}", usage())?;
                return Ok(2);
            }
            Command::Catalog(command) => {
                let home = Home::from_env();
                if let Err(error) = command.run(&home, out) {
                    writeln!(out, "patchbay: {error:#}")?;
                    return Ok(1);
                }
            }
            // Skills need no gateway or Keychain, so they run here, without the runtime.
            Command::Skills(command) => {
                // The folders chosen in Settings, which the app links into too, so the two keep one set.
                let settings = patchbay_core::Settings::load(&Home::from_env().settings());
                let folders =
                    patchbay_core::skills::Folders::from_env(user_home()).chosen_in(&settings);
                let cwd = std::env::current_dir()?;
                if let Err(error) = command.run_formatted(&folders, &cwd, json, out) {
                    writeln!(out, "patchbay: {error:#}")?;
                    return Ok(1);
                }
            }
            Command::AuditApprovals => {
                let path = Home::from_env().audit_approvals();
                let approvals = patchbay_core::skills::Approvals::read(&path);
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::to_string(&approvals.entries).unwrap_or_else(|_| "{}".into())
                    )?;
                } else if approvals.entries.is_empty() {
                    writeln!(out, "No audit approvals yet.")?;
                } else {
                    for (key, entry) in &approvals.entries {
                        writeln!(
                            out,
                            "  {key:<36} {} ({})",
                            entry.hash.get(..12).unwrap_or(&entry.hash),
                            entry.approved_at
                        )?;
                    }
                }
            }
            Command::AuditApprove { key, hash } => {
                let path = Home::from_env().audit_approvals();
                let mut approvals = patchbay_core::skills::Approvals::read(&path);
                approvals.approve(&key, &hash, patchbay_core::skills::Stamp::now().as_str());
                if let Err(error) = approvals.write(&path) {
                    writeln!(out, "patchbay: couldn't save audit approvals: {error}")?;
                    return Ok(1);
                }
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::json!({ "approved": key, "hash": hash })
                    )?;
                } else {
                    writeln!(out, "Approved {key} for this version.")?;
                }
            }
            Command::AuditRevoke { key } => {
                let path = Home::from_env().audit_approvals();
                let mut approvals = patchbay_core::skills::Approvals::read(&path);
                let removed = approvals.revoke(&key);
                if let Err(error) = approvals.write(&path) {
                    writeln!(out, "patchbay: couldn't save audit approvals: {error}")?;
                    return Ok(1);
                }
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::json!({ "revoked": key, "existed": removed })
                    )?;
                } else {
                    writeln!(out, "Revoked approval for {key}.")?;
                }
            }
            Command::Definitions(command) => {
                let folders = patchbay_core::definitions::Folders::from_env(user_home());
                let cwd = std::env::current_dir()?;
                if let Err(error) = command.run_formatted(&folders, &cwd, json, out) {
                    writeln!(out, "patchbay: {error:#}")?;
                    return Ok(1);
                }
            }
            Command::Herdr(command) => {
                let home = Home::from_env();
                let settings = patchbay_core::Settings::load(&home.settings());
                let folders = patchbay_core::herdr::Folders::from_env(&home, &settings);
                let cwd = std::env::current_dir()?;
                match command.run_formatted(&folders, &home.audit_approvals(), &cwd, json, out) {
                    Ok(code) if code != 0 => return Ok(code),
                    Ok(_) => {}
                    Err(error) => {
                        writeln!(out, "patchbay: {error:#}")?;
                        return Ok(1);
                    }
                }
            }
            command => {
                let runtime = tokio::runtime::Runtime::new()?;
                if let Err(error) = runtime.block_on(command.run_async(json, out)) {
                    writeln!(out, "patchbay: {error:#}")?;
                    return Ok(1);
                }
            }
        }
        Ok(0)
    }

    async fn run_async(self, json: bool, out: &mut impl Write) -> anyhow::Result<()> {
        let home = Home::from_env();
        // Standard error, since `bridge` speaks to its client on standard output.
        for (path, error) in home.move_old_files() {
            eprintln!(
                "patchbay: couldn't move {} to {}: {error}",
                path.display(),
                home.config().display()
            );
        }
        let secrets: Arc<dyn Secrets> = patchbay_core::secrets::from_env(&home);
        match self {
            Command::Serve => {
                let gateway = Gateway::new(home, Arc::clone(&secrets));
                gateway.reload().await;
                for problem in gateway.problems() {
                    writeln!(out, "problem: {problem}")?;
                }
                let token = gateway_token(secrets.as_ref())?;
                let listening =
                    patchbay_gateway::serve(gateway.clone(), patchbay_core::port(), token).await?;
                writeln!(
                    out,
                    "Patchbay's gateway is at http://{}/mcp",
                    listening.addr
                )?;
                out.flush()?;
                gateway.start_all().await;
                for server in gateway.statuses() {
                    writeln!(out, "  {}: {}", server.name, describe(&server.status))?;
                }
                out.flush()?;
                tokio::signal::ctrl_c().await?;
                listening.shutdown.cancel();
            }
            Command::Bridge { route } => {
                let view = View::parse(&route)
                    .ok_or_else(|| anyhow::anyhow!("{route} isn't a route of the gateway's"))?;
                let file = running_or_launch(&home).await?;
                let token = gateway_token(secrets.as_ref())?;
                patchbay_gateway::bridge(&file.url(&view), &token).await?;
            }
            Command::Status => {
                let file = running(&home)?;
                let token = gateway_token(secrets.as_ref())?;
                let mut report: serde_json::Value = serde_json::from_str(
                    &reqwest::Client::new()
                        .get(format!("http://127.0.0.1:{}/patchbay/status", file.port))
                        .bearer_auth(token)
                        .send()
                        .await?
                        .error_for_status()?
                        .text()
                        .await?,
                )?;
                let gateway_url = file.url(&View::parse("").expect("the default view"));
                if json {
                    if let Some(object) = report.as_object_mut() {
                        object.insert(
                            "gateway".to_string(),
                            serde_json::Value::String(gateway_url),
                        );
                        object.insert(
                            "version".to_string(),
                            serde_json::Value::String(version().to_string()),
                        );
                        object.insert(
                            "manifest".to_string(),
                            serde_json::Value::String(home.manifest().display().to_string()),
                        );
                    }
                    writeln!(out, "{report}")?;
                    return Ok(());
                }
                writeln!(out, "Gateway: {gateway_url}")?;
                for server in report["servers"].as_array().into_iter().flatten() {
                    let status: patchbay_gateway::Status =
                        serde_json::from_value(server["status"].clone())
                            .unwrap_or(patchbay_gateway::Status::Idle);
                    let tools = server["tools"].as_array().map_or(0, Vec::len);
                    writeln!(
                        out,
                        "  {} ({}): {}{}",
                        server["name"].as_str().unwrap_or_default(),
                        server["target"].as_str().unwrap_or_default(),
                        describe(&status),
                        if tools > 0 {
                            format!(", {tools} tools")
                        } else {
                            String::new()
                        }
                    )?;
                }
                for problem in report["problems"].as_array().into_iter().flatten() {
                    writeln!(out, "  problem: {}", problem.as_str().unwrap_or_default())?;
                }
            }
            Command::Secret { account } => {
                writeln!(out, "Paste the secret for {account}, then press Return:")?;
                out.flush()?;
                let mut line = String::new();
                io::stdin().lock().read_line(&mut line)?;
                anyhow::ensure!(!line.trim().is_empty(), "nothing was pasted");
                secrets.set(&account, &line)?;
                writeln!(out, "Kept {account}.")?;
                reload(&home, secrets.as_ref(), out).await;
            }
            Command::SignIn { server } => {
                let (layers, _) = home.layers();
                let resolved = resolve(&layers);
                let found = resolved
                    .servers
                    .get(&server)
                    .ok_or_else(|| anyhow::anyhow!("there's no server called {server}"))?;
                writeln!(out, "Opening {server}'s sign-in in your browser…")?;
                out.flush()?;
                oauth::sign_in(found, &secrets, |url| {
                    let _ = std::process::Command::new("open").arg(url).status();
                })
                .await?;
                writeln!(out, "Signed in to {server}.")?;
                reload(&home, secrets.as_ref(), out).await;
            }
            Command::Add(command) => {
                let settings = patchbay_core::Settings::load(&home.settings());
                let folders =
                    patchbay_core::skills::Folders::from_env(user_home()).chosen_in(&settings);
                let cwd = std::env::current_dir()?;
                if command.run(&home, &folders, &cwd, out)? {
                    reload(&home, secrets.as_ref(), out).await;
                }
            }
            Command::Teams(command) => {
                let settings = patchbay_core::Settings::load(&home.settings());
                let folders =
                    patchbay_core::skills::Folders::from_env(user_home()).chosen_in(&settings);
                // git can take a while, and blocks; the runtime has nothing else to do meanwhile.
                if command.run_formatted(&home, &folders, secrets.as_ref(), json, out)? {
                    reload(&home, secrets.as_ref(), out).await;
                }
            }
            Command::SignOut { server } => {
                secrets.remove(&format!("oauth/{server}"));
                writeln!(out, "Forgot the sign-in to {server}.")?;
                reload(&home, secrets.as_ref(), out).await;
            }
            Command::Restart { server } => {
                let file = running(&home)?;
                let token = gateway_token(secrets.as_ref())?;
                match server {
                    Some(name) => {
                        let response = reqwest::Client::new()
                            .post(format!(
                                "http://127.0.0.1:{}/patchbay/restart/{name}",
                                file.port
                            ))
                            .bearer_auth(token)
                            .send()
                            .await?;
                        if response.status() == reqwest::StatusCode::NOT_FOUND {
                            anyhow::bail!("there's no server called {name}");
                        }
                        let status: patchbay_gateway::Status =
                            response.error_for_status()?.json().await?;
                        if json {
                            writeln!(
                                out,
                                "{}",
                                serde_json::json!({
                                    "server": name,
                                    "status": status,
                                })
                            )?;
                        } else {
                            writeln!(out, "Restarted {name}: {}.", describe(&status))?;
                        }
                    }
                    None => {
                        reqwest::Client::new()
                            .post(format!("http://127.0.0.1:{}/patchbay/reload", file.port))
                            .bearer_auth(token)
                            .send()
                            .await?
                            .error_for_status()?;
                        if json {
                            writeln!(out, "{}", serde_json::json!({ "reloaded": true }))?;
                        } else {
                            writeln!(out, "Reloaded the gateway.")?;
                        }
                    }
                }
            }
            Command::Clients => {
                let user_home = user_home();
                if json {
                    let items: Vec<serde_json::Value> = Client::ALL
                        .iter()
                        .map(|client| {
                            let state = if client.connected(&user_home) {
                                "connected"
                            } else if client.detected(&user_home) {
                                "not_connected"
                            } else {
                                "not_installed"
                            };
                            serde_json::json!({
                                "slug": client.slug(),
                                "name": client.name(),
                                "state": state,
                            })
                        })
                        .collect();
                    writeln!(out, "{}", serde_json::Value::Array(items))?;
                    return Ok(());
                }
                for client in Client::ALL {
                    let state = if client.connected(&user_home) {
                        "connected"
                    } else if client.detected(&user_home) {
                        "not connected"
                    } else {
                        "not installed"
                    };
                    writeln!(out, "  {:<15} {:<15} {state}", client.slug(), client.name())?;
                }
            }
            Command::Connect {
                client,
                profile,
                layout,
                servers,
            } => {
                let mut choices = Choices::load(&home);
                let mut choice = choices.get(client);
                if let Some(profile) = profile {
                    choice.profile = profile;
                }
                if let Some(servers) = servers {
                    let path = home.manifest();
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    let text = if servers == ["all"] {
                        choice.profile = "default".to_string();
                        patchbay_core::manifest::edit::remove_profile(&text, client.slug())?
                    } else {
                        choice.profile = client.slug().to_string();
                        patchbay_core::manifest::edit::set_profile(&text, client.slug(), &servers)?
                    };
                    patchbay_core::write_atomically(&path, text.as_bytes())?;
                    reload(&home, secrets.as_ref(), out).await;
                }
                if let Some(layout) = layout {
                    choice.layout = layout;
                }
                let (layers, _) = home.layers();
                let resolved = resolve(&layers);
                let servers = resolved
                    .profiles
                    .get(&choice.profile)
                    .cloned()
                    .ok_or_else(|| {
                        anyhow::anyhow!("there's no profile called {}", choice.profile)
                    })?;
                choices.set(client, choice.clone());
                choices.save(&home)?;
                let token = gateway_token(secrets.as_ref())?;
                let port =
                    GatewayFile::read(&home).map_or_else(patchbay_core::port, |file| file.port);
                let entries = client_entries(
                    &choice,
                    &servers,
                    &GatewayFile { port, pid: 0 },
                    &token,
                    &std::env::current_exe()?,
                    &patchbay_core::clients::bridge_env(),
                );
                let path = client.connect(&user_home(), &entries)?;
                let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
                writeln!(
                    out,
                    "Connected {} to Patchbay ({}) in {}. Restart it to pick the change up.",
                    client.name(),
                    names.join(", "),
                    path.display()
                )?;
            }
            Command::Disconnect { client } => {
                let path = client.disconnect(&user_home())?;
                writeln!(
                    out,
                    "Took Patchbay out of {} ({}).",
                    client.name(),
                    path.display()
                )?;
            }
            Command::ServerAdd { name, snippet } => {
                let mut pasted = patchbay_core::paste::read(&snippet)
                    .map_err(|error| anyhow::anyhow!("{error}"))?;
                if let Some(override_name) = name
                    && pasted.len() == 1
                {
                    pasted[0].name = override_name;
                }
                let path = home.manifest();
                let current = std::fs::read_to_string(&path).unwrap_or_default();
                let updated = patchbay_core::manifest::edit::add(&current, &pasted)
                    .map_err(|error| anyhow::anyhow!("{error}"))?;
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                for server in &pasted {
                    for secret in &server.secrets {
                        if let Some(value) = &secret.value {
                            secrets.set(&format!("me/{}", secret.name), value)?;
                        }
                    }
                }
                patchbay_core::write_atomically(&path, updated.as_bytes())?;
                let names: Vec<&str> = pasted.iter().map(|s| s.name.as_str()).collect();
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::json!({ "added": names, "manifest": path.display().to_string() })
                    )?;
                } else {
                    writeln!(out, "Added {} to {}.", names.join(", "), path.display())?;
                }
                reload(&home, secrets.as_ref(), out).await;
            }
            Command::ServerRemove { name } => {
                let path = home.manifest();
                let current = std::fs::read_to_string(&path)
                    .map_err(|_| anyhow::anyhow!("no manifest at {}", path.display()))?;
                let updated = patchbay_core::manifest::edit::remove(&current, &name)
                    .map_err(|error| anyhow::anyhow!("{error}"))?;
                patchbay_core::write_atomically(&path, updated.as_bytes())?;
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::json!({ "removed": name, "manifest": path.display().to_string() })
                    )?;
                } else {
                    writeln!(out, "Removed {name} from {}.", path.display())?;
                }
                reload(&home, secrets.as_ref(), out).await;
            }
            Command::Import { apply } => {
                let (layers, _) = home.layers();
                let resolved = resolve(&layers);
                let known: Vec<patchbay_core::import::Known> = resolved
                    .servers
                    .iter()
                    .map(|(name, server)| {
                        let target = match &server.launch {
                            patchbay_core::manifest::Launch::Http { url, .. } => url.clone(),
                            patchbay_core::manifest::Launch::Stdio { command, args, .. } => {
                                if args.is_empty() {
                                    command.clone()
                                } else {
                                    let joined: Vec<String> =
                                        args.iter().map(|a| a.value.to_string()).collect();
                                    format!("{command} {}", joined.join(" "))
                                }
                            }
                        };
                        patchbay_core::import::Known {
                            name: name.clone(),
                            target,
                        }
                    })
                    .collect();
                let user = user_home();
                let gathered = patchbay_core::import::gather(&user, &known);
                let adoptable: Vec<&patchbay_core::import::Found> = gathered
                    .found
                    .iter()
                    .filter(|f| f.patchbay_has.is_none() && !f.versions.is_empty())
                    .collect();

                if !apply {
                    if json {
                        let items: Vec<serde_json::Value> = gathered
                            .found
                            .iter()
                            .map(|f| {
                                let summary = f
                                    .versions
                                    .first()
                                    .map(|v| patchbay_core::import::Summary::of(&v.server));
                                let clients: Vec<String> = f
                                    .versions
                                    .iter()
                                    .flat_map(|v| v.origins.iter())
                                    .map(|o| o.client.name().to_string())
                                    .collect();
                                serde_json::json!({
                                    "name": f.name,
                                    "target": summary.as_ref().map(|s| s.target.as_str()).unwrap_or(""),
                                    "keys": summary.map(|s| s.keys).unwrap_or_default(),
                                    "clients": clients,
                                    "already_in_patchbay": f.patchbay_has,
                                })
                            })
                            .collect();
                        writeln!(
                            out,
                            "{}",
                            serde_json::json!({
                                "servers": items,
                                "unreadable": gathered.unreadable,
                            })
                        )?;
                        return Ok(());
                    }
                    if gathered.found.is_empty() {
                        writeln!(out, "No servers found in your AI clients.")?;
                        return Ok(());
                    }
                    for f in &gathered.found {
                        let target = f
                            .versions
                            .first()
                            .map(|v| patchbay_core::import::Summary::of(&v.server).target)
                            .unwrap_or_default();
                        let status = match &f.patchbay_has {
                            Some(has) => format!("already in Patchbay as {has}"),
                            None => "ready to adopt".to_string(),
                        };
                        writeln!(out, "  {:<24} {:<40} ({status})", f.name, target)?;
                    }
                    if !adoptable.is_empty() {
                        writeln!(
                            out,
                            "Run `patchbay import --apply` to adopt {} server{}.",
                            adoptable.len(),
                            if adoptable.len() == 1 { "" } else { "s" }
                        )?;
                    }
                    return Ok(());
                }

                if adoptable.is_empty() {
                    if json {
                        writeln!(out, "{}", serde_json::json!({ "adopted": [] }))?;
                    } else {
                        writeln!(out, "No new servers to adopt.")?;
                    }
                    return Ok(());
                }
                let chosen: Vec<(&patchbay_core::import::Found, usize)> =
                    adoptable.iter().map(|f| (*f, 0)).collect();
                let snippet = patchbay_core::import::pasted(&chosen);
                let pasted = patchbay_core::paste::read(&snippet)
                    .map_err(|error| anyhow::anyhow!("{error}"))?;
                let path = home.manifest();
                let current = std::fs::read_to_string(&path).unwrap_or_default();
                let updated = patchbay_core::manifest::edit::add(&current, &pasted)
                    .map_err(|error| anyhow::anyhow!("{error}"))?;
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                for server in &pasted {
                    for secret in &server.secrets {
                        if let Some(value) = &secret.value {
                            secrets.set(&format!("me/{}", secret.name), value)?;
                        }
                    }
                }
                patchbay_core::write_atomically(&path, updated.as_bytes())?;

                // Only remove user-level copies from clients; leave shared `.mcp.json` project files untouched.
                let taken: Vec<(patchbay_core::import::Origin, String)> = adoptable
                    .iter()
                    .flat_map(|f| {
                        f.versions[0]
                            .origins
                            .iter()
                            .filter(|o| matches!(o.kept, patchbay_core::import::Kept::User))
                            .map(|o| (o.clone(), f.name.clone()))
                    })
                    .collect();
                let backups = home.root().join("backups");
                let failed = patchbay_core::import::take_out(&user, &backups, &taken);
                let adopted_names: Vec<&str> = pasted.iter().map(|s| s.name.as_str()).collect();
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::json!({
                            "adopted": adopted_names,
                            "cleanup_errors": failed.iter().map(|(o, e)| format!("{}: {e}", o.client.name())).collect::<Vec<_>>(),
                        })
                    )?;
                } else {
                    writeln!(
                        out,
                        "Adopted {} server{}: {}.",
                        adopted_names.len(),
                        if adopted_names.len() == 1 { "" } else { "s" },
                        adopted_names.join(", ")
                    )?;
                }
                reload(&home, secrets.as_ref(), out).await;
            }
            Command::Version
            | Command::Help
            | Command::Wrong(_)
            | Command::Catalog(_)
            | Command::Skills(_)
            | Command::Definitions(_)
            | Command::Herdr(_)
            | Command::AuditApprovals
            | Command::AuditApprove { .. }
            | Command::AuditRevoke { .. }
            | Command::Json(_) => {}
        }
        Ok(())
    }
}

/// The running gateway, or why there isn't one.
fn running(home: &Home) -> anyhow::Result<GatewayFile> {
    GatewayFile::read(home).ok_or_else(|| {
        anyhow::anyhow!("Patchbay's gateway isn't running: open Patchbay, or run `patchbay serve`")
    })
}

/// How long the bridge waits for Patchbay it launched to have its gateway up.
const LAUNCH_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The running gateway, launching Patchbay in the background (no window, and out of the Dock if the settings say so)
/// when it isn't, as a client starting the bridge expects to find it.
async fn running_or_launch(home: &Home) -> anyhow::Result<GatewayFile> {
    if let Some(file) = answering(home).await {
        return Ok(file);
    }
    // Patchbay launched from Finder wouldn't see a folder moved for a trial, so it isn't launched for one.
    if std::env::var_os("PATCHBAY_HOME").is_some() {
        return running(home);
    }
    launch()?;
    let deadline = tokio::time::Instant::now() + LAUNCH_WAIT;
    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        if let Some(file) = answering(home).await {
            return Ok(file);
        }
    }
    anyhow::bail!(
        "Patchbay didn't start its gateway within {} seconds",
        LAUNCH_WAIT.as_secs()
    )
}

/// The gateway in `gateway.toml`, if something is listening on its port: a gateway that quit leaves the file behind.
async fn answering(home: &Home) -> Option<GatewayFile> {
    let file = GatewayFile::read(home)?;
    tokio::net::TcpStream::connect(("127.0.0.1", file.port))
        .await
        .ok()
        .map(|_| file)
}

/// Opens Patchbay in the background: the bundle this binary is in, so a development build opens itself, or the
/// installed app by its identifier.
fn launch() -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let bundle = exe
        .ancestors()
        .find(|path| path.extension().is_some_and(|extension| extension == "app"));
    let mut open = std::process::Command::new("open");
    open.arg("-g");
    match bundle {
        Some(bundle) => open.arg(bundle),
        None => open.args(["-b", "tech.phin.patchbay"]),
    };
    let status = open.args(["--args", "--background"]).status()?;
    anyhow::ensure!(status.success(), "couldn't open Patchbay");
    Ok(())
}

/// Asks a running gateway to read the manifests again, so what was just kept is used.
async fn reload(home: &Home, secrets: &dyn Secrets, out: &mut impl Write) {
    let (Some(file), Ok(token)) = (GatewayFile::read(home), gateway_token(secrets)) else {
        return;
    };
    let reloaded = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{}/patchbay/reload", file.port))
        .bearer_auth(token)
        .send()
        .await
        .is_ok_and(|response| response.status().is_success());
    if reloaded {
        let _ = writeln!(out, "The gateway has it.");
    }
}

fn user_home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from)
}

fn describe(status: &patchbay_gateway::Status) -> String {
    use patchbay_gateway::Status;
    match status {
        Status::Off => "off".to_string(),
        Status::Idle => "idle".to_string(),
        Status::Starting => "starting".to_string(),
        Status::Running => "running".to_string(),
        Status::NeedsSecret { secrets } => format!(
            "needs {} (`patchbay secret {}`)",
            secrets
                .iter()
                .map(|secret| secret.prompt.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            secrets.first().map_or("", |secret| secret.account.as_str())
        ),
        Status::NeedsSignIn => "needs you to sign in (`patchbay sign-in <server>`)".to_string(),
        Status::Failed { reason } => format!("failed: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use patchbay_core::clients::{Client, Layout};

    use super::{Command, parse};

    fn output(command: Command) -> String {
        let mut out = Vec::new();
        assert_eq!(command.run(&mut out).unwrap(), 0);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn version_prints_the_version_and_build() {
        assert_eq!(parse(&["--version"]), Some(Command::Version));
        let printed = output(Command::Version);
        assert_eq!(
            printed.trim(),
            format!("patchbay {}", patchbay_core::version())
        );
    }

    #[test]
    fn help_says_how_to_use_it() {
        assert_eq!(parse(&["-h"]), Some(Command::Help));
        assert!(output(Command::Help).starts_with("usage: patchbay"));
    }

    #[test]
    fn commands_read_their_arguments() {
        assert_eq!(
            parse(&["connect", "cursor"]),
            Some(Command::Connect {
                client: Client::Cursor,
                profile: None,
                layout: None,
                servers: None,
            })
        );
        assert_eq!(
            parse(&[
                "connect",
                "pi",
                "--layout",
                "per-server",
                "--profile",
                "small"
            ]),
            Some(Command::Connect {
                client: Client::Pi,
                profile: Some("small".to_string()),
                layout: Some(Layout::PerServer),
                servers: None,
            })
        );
        assert_eq!(
            parse(&["connect", "cursor", "--servers", "linear,github"]),
            Some(Command::Connect {
                client: Client::Cursor,
                profile: None,
                layout: None,
                servers: Some(vec!["linear".to_string(), "github".to_string()]),
            })
        );
        assert!(matches!(
            parse(&["connect", "pi", "--layout", "sideways"]),
            Some(Command::Wrong(_))
        ));
        assert_eq!(
            parse(&["bridge", "server/linear"]),
            Some(Command::Bridge {
                route: "server/linear".to_string()
            })
        );
        assert_eq!(
            parse(&["sign-in", "linear"]),
            Some(Command::SignIn {
                server: "linear".to_string()
            })
        );
        assert_eq!(
            parse(&["restart", "linear"]),
            Some(Command::Restart {
                server: Some("linear".to_string())
            })
        );
        assert_eq!(parse(&["restart"]), Some(Command::Restart { server: None }));
        assert!(matches!(
            parse(&["connect", "emacs"]),
            Some(Command::Wrong(_))
        ));
        assert!(matches!(parse(&["secret"]), Some(Command::Wrong(_))));
    }

    #[test]
    fn json_flag_wraps_known_commands_and_leaves_bare_flag_to_the_app() {
        assert_eq!(parse(&["--json"]), None);
        assert_eq!(
            parse(&["status", "--json"]),
            Some(Command::Json(Box::new(Command::Status)))
        );
        assert_eq!(
            parse(&["--json", "clients"]),
            Some(Command::Json(Box::new(Command::Clients)))
        );
        assert!(matches!(
            parse(&["skills", "list", "--json"]),
            Some(Command::Json(_))
        ));
    }

    #[test]
    fn anything_else_opens_the_app() {
        assert_eq!(parse::<&str>(&[]), None);
        assert_eq!(parse(&["-psn_0_12345"]), None);
        assert_eq!(parse(&["-NSDocumentRevisionsDebugMode", "YES"]), None);
        assert_eq!(parse(&["notes.txt"]), None);
    }
}
