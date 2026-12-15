//! `patchbay catalog` and `patchbay add`: browsing the curated service catalog, sharing and loading catalog JSON
//! files, and adding common developer services to `patchbay.toml` in one command.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use patchbay_core::Home;
use patchbay_core::catalog::{Catalog, CatalogServer, ServerKind, Service};
use patchbay_core::manifest::{AuthKind, edit};
use patchbay_core::skills::{self, Folders, Preview, Request, Source, Stamp};

/// What `patchbay catalog` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogCommand {
    List { query: String },
    Export { ids: Vec<String> },
    Import { file: PathBuf },
}

/// What `patchbay add` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddCommand {
    pub id: String,
    pub params: BTreeMap<String, String>,
    pub all: bool,
    pub skills: bool,
}

pub const USAGE: &str =
    "  catalog [query]           list or search the curated developer services catalog
  catalog export [id…]      print shareable catalog JSON (all services, or only those named)
  catalog import <file>     add a shared catalog JSON into ~/.config/patchbay/catalogs/
  add <id> [--set k=v…] [--all] [--skills]
                            add a service or server from the catalog to patchbay.toml";

/// Reads what follows `catalog`.
pub fn parse_catalog(args: &[&str]) -> Result<CatalogCommand, String> {
    match args.first().copied() {
        None => Ok(CatalogCommand::List {
            query: String::new(),
        }),
        Some("list" | "ls") => Ok(CatalogCommand::List {
            query: args[1..].join(" "),
        }),
        Some("export") => Ok(CatalogCommand::Export {
            ids: args[1..].iter().map(|id| (*id).to_string()).collect(),
        }),
        Some("import") => {
            let file = args
                .get(1)
                .ok_or("give the path to the catalog JSON file")?;
            if args.len() > 2 {
                return Err("catalog import takes one file at a time".to_string());
            }
            Ok(CatalogCommand::Import {
                file: PathBuf::from(file),
            })
        }
        Some(flag) if flag.starts_with('-') => Err(format!("catalog doesn't take {flag}")),
        Some(_) => Ok(CatalogCommand::List {
            query: args.join(" "),
        }),
    }
}

/// Reads what follows `add`.
pub fn parse_add(args: &[&str]) -> Result<AddCommand, String> {
    let mut id = None;
    let mut params = BTreeMap::new();
    let mut all = false;
    let mut skills = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match *arg {
            "--set" | "-s" => {
                let pair = iter.next().ok_or("--set needs key=value")?;
                let (key, value) = pair
                    .split_once('=')
                    .ok_or_else(|| format!("--set expects key=value, not {pair}"))?;
                params.insert(key.to_string(), value.to_string());
            }
            "--all" => all = true,
            "--skills" => skills = true,
            flag if flag.starts_with('-') => return Err(format!("add doesn't take {flag}")),
            given if id.is_none() => id = Some((*given).to_string()),
            extra => return Err(format!("add takes one service or server ID, not {extra}")),
        }
    }
    let id = id.ok_or("name a service or server from `patchbay catalog`")?;
    Ok(AddCommand {
        id,
        params,
        all,
        skills,
    })
}

impl CatalogCommand {
    pub fn run(self, home: &Home, out: &mut impl Write) -> anyhow::Result<()> {
        match self {
            CatalogCommand::List { query } => {
                let (catalog, errors) = Catalog::load(home);
                for error in errors {
                    writeln!(out, "warning: {error}")?;
                }
                let shown = catalog.filter(&query, None);
                if shown.is_empty() {
                    writeln!(out, "No services match “{query}”.")?;
                    return Ok(());
                }
                for service in shown {
                    write_service(service, out)?;
                }
            }
            CatalogCommand::Export { ids } => {
                let (catalog, _) = Catalog::load(home);
                writeln!(out, "{}", catalog.export_json(&ids))?;
            }
            CatalogCommand::Import { file } => {
                let (stored, count) = Catalog::import_file(home, &file)?;
                writeln!(
                    out,
                    "Imported {count} service{} into {}.",
                    if count == 1 { "" } else { "s" },
                    home.catalogs().join(stored).display()
                )?;
            }
        }
        Ok(())
    }
}

impl AddCommand {
    /// Adds the chosen catalog server(s) to `patchbay.toml`, and optionally installs matching skills.
    /// Returns true if `patchbay.toml` changed and the gateway should reload.
    pub fn run(
        self,
        home: &Home,
        folders: &Folders,
        cwd: &Path,
        out: &mut impl Write,
    ) -> anyhow::Result<bool> {
        let (catalog, _) = Catalog::load(home);
        let (service, servers): (&Service, Vec<&CatalogServer>) = if let Some((service, server)) =
            catalog.server(&self.id)
        {
            if self.all {
                (service, service.servers.iter().collect())
            } else {
                (service, vec![server])
            }
        } else if let Some(service) = catalog.service(&self.id) {
            if service.servers.len() == 1 || self.all {
                (service, service.servers.iter().collect())
            } else {
                writeln!(
                    out,
                    "{} offers several servers. Pick one by ID, or pass --all:",
                    service.name
                )?;
                for server in &service.servers {
                    writeln!(
                        out,
                        "  {:<22} {:<7} {}",
                        server.id,
                        kind_label(server.kind()),
                        server.summary
                    )?;
                }
                return Ok(false);
            }
        } else {
            anyhow::bail!(
                "no service or server called “{}”. Run `patchbay catalog` to see what's available",
                self.id
            );
        };

        let mut pasted = Vec::new();
        for server in &servers {
            pasted.push(server.to_pasted(&self.params)?);
        }

        let path = home.manifest();
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        let changed = edit::add(&old, &pasted)?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        patchbay_core::write_atomically(&path, changed.as_bytes())?;

        let names: Vec<&str> = pasted.iter().map(|server| server.name.as_str()).collect();
        writeln!(out, "Added {} to {}.", names.join(", "), path.display())?;

        for server in &pasted {
            if server.spec.auth == Some(AuthKind::Oauth) {
                writeln!(out, "  Next: `patchbay sign-in {}`", server.name)?;
            }
            for secret in &server.secrets {
                let help = secret
                    .spec
                    .help
                    .as_deref()
                    .map(|url| format!(" ({url})"))
                    .unwrap_or_default();
                writeln!(out, "  Next: `patchbay secret me/{}`{help}", secret.name)?;
            }
        }

        if !service.skills.is_empty() {
            if self.skills {
                for skill in &service.skills {
                    let source = Source::parse(&skill.source, cwd)?;
                    let preview = Preview::fetch(source)?;
                    let chosen = if skill.skills.is_empty() {
                        preview.found.iter().collect()
                    } else {
                        preview.choose(&skill.skills)?
                    };
                    let clients = Request {
                        source: skill.source.clone(),
                        skills: skill.skills.clone(),
                        ..Request::default()
                    }
                    .clients_for(folders);
                    let installed =
                        skills::install(folders, &preview, &chosen, &clients, &Stamp::now())?;
                    writeln!(
                        out,
                        "Installed {} skill{} from {}.",
                        installed.len(),
                        if installed.len() == 1 { "" } else { "s" },
                        skill.source
                    )?;
                    // What to read first, as `skills add` says it, since a catalog's skills are someone else's.
                    for one in installed {
                        if !one.findings.is_empty() {
                            writeln!(out, "Read these in {} before you use it:", one.name)?;
                            crate::skills::report(&one.findings, out)?;
                        }
                    }
                }
            } else {
                for skill in &service.skills {
                    writeln!(
                        out,
                        "  Matching skills: `patchbay skills add {}`",
                        skill.source
                    )?;
                }
            }
        }

        Ok(true)
    }
}

fn write_service(service: &Service, out: &mut impl Write) -> std::io::Result<()> {
    let source = service
        .source
        .as_deref()
        .map(|src| format!(" [{src}]"))
        .unwrap_or_default();
    writeln!(
        out,
        "{} ({}, {}){source} — {}",
        service.name,
        service.id,
        service.category.label(),
        service.summary
    )?;
    for server in &service.servers {
        let params = if server.params.is_empty() {
            String::new()
        } else {
            let keys: Vec<&str> = server.params.iter().map(|p| p.key.as_str()).collect();
            format!(" [params: {}]", keys.join(", "))
        };
        writeln!(
            out,
            "  {:<22} {:<6} {}{params}",
            server.id,
            kind_label(server.kind()),
            server.summary
        )?;
    }
    for skill in &service.skills {
        writeln!(out, "  skill: {:<15} {}", skill.source, skill.description)?;
    }
    Ok(())
}

fn kind_label(kind: ServerKind) -> &'static str {
    match kind {
        ServerKind::OAuth => "oauth",
        ServerKind::Key => "key",
        ServerKind::Open => "open",
        ServerKind::Local => "local",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use patchbay_core::Home;
    use patchbay_core::skills::Folders;

    use super::{AddCommand, CatalogCommand, parse_add, parse_catalog};

    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "patchbay-cli-catalog-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn catalog_and_add_arguments_parse_cleanly() {
        assert_eq!(
            parse_catalog(&["cloud"]),
            Ok(CatalogCommand::List {
                query: "cloud".to_string()
            })
        );
        assert_eq!(
            parse_catalog(&["export", "github", "statsig"]),
            Ok(CatalogCommand::Export {
                ids: vec!["github".to_string(), "statsig".to_string()]
            })
        );
        assert_eq!(
            parse_add(&["aws-api", "--set", "aws_profile=dev", "--skills"]),
            Ok(AddCommand {
                id: "aws-api".to_string(),
                params: BTreeMap::from([("aws_profile".to_string(), "dev".to_string())]),
                all: false,
                skills: true,
            })
        );
    }

    #[test]
    fn patchbay_add_writes_catalog_servers_into_patchbay_toml() {
        let root = scratch("add");
        let home = Home::new(&root);
        let folders = Folders::new(&root);
        let mut out = Vec::new();

        let added = parse_add(&["statsig"])
            .unwrap()
            .run(&home, &folders, &root, &mut out)
            .unwrap();
        assert!(added);
        let output = String::from_utf8(out).unwrap();
        assert!(output.contains("patchbay sign-in statsig"), "{output}");
        let manifest = std::fs::read_to_string(home.manifest()).unwrap();
        assert!(manifest.contains("[servers.statsig]"), "{manifest}");
        assert!(
            manifest.contains("https://api.statsig.com/v3/mcp"),
            "{manifest}"
        );

        let mut out = Vec::new();
        let added = parse_add(&["aws-api", "--set", "aws_profile=staging"])
            .unwrap()
            .run(&home, &folders, &root, &mut out)
            .unwrap();
        assert!(added);
        let manifest = std::fs::read_to_string(home.manifest()).unwrap();
        assert!(manifest.contains("AWS_PROFILE = \"staging\""), "{manifest}");
        assert!(
            manifest.contains("AWS_REGION = \"us-east-1\""),
            "{manifest}"
        );

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn multi_server_service_lists_its_servers_unless_all_is_passed() {
        let root = scratch("multi");
        let home = Home::new(&root);
        let folders = Folders::new(&root);
        let mut out = Vec::new();

        let added = parse_add(&["aws"])
            .unwrap()
            .run(&home, &folders, &root, &mut out)
            .unwrap();
        assert!(!added);
        let output = String::from_utf8(out).unwrap();
        assert!(output.contains("aws-api"), "{output}");
        assert!(output.contains("aws-docs"), "{output}");

        let mut out = Vec::new();
        let added = parse_add(&["aws", "--all"])
            .unwrap()
            .run(&home, &folders, &root, &mut out)
            .unwrap();
        assert!(added);
        let manifest = std::fs::read_to_string(home.manifest()).unwrap();
        assert!(manifest.contains("[servers.aws-api]"), "{manifest}");
        assert!(manifest.contains("[servers.aws-docs]"), "{manifest}");

        std::fs::remove_dir_all(&root).unwrap();
    }
}
