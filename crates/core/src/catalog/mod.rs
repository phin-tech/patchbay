//! A curated, shareable JSON catalog of common developer services (MCP servers and matching agent skills).
//!
//! Patchbay ships with a built-in `catalog.json` compiled into the binary and merges any extra JSON files the
//! person drops into `~/.config/patchbay/catalog.json` or `~/.config/patchbay/catalogs/*.json`. Anyone can export,
//! edit and share a catalog JSON with teammates.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Home;
use crate::manifest::{
    AuthKind, SecretSpec, ServerSpec, Template, ToolsSpec, Transport, is_server_name,
};
use crate::paste::{Pasted, PastedSecret};

/// The catalog JSON schema version this build reads and writes.
pub const VERSION: u32 = 1;

/// The built-in curated catalog, compiled into the binary so the app needs no extra files in its bundle.
pub const BUILTIN_JSON: &str = include_str!("catalog.json");

/// A catalog JSON file, as read from disk or shared with someone else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogFile {
    pub version: u32,
    #[serde(default)]
    pub services: Vec<Service>,
}

/// The loaded catalog: built-in services merged with any custom JSON catalogs from the config folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    pub services: Vec<Service>,
}

/// One developer service or provider (GitHub, AWS, Cloudflare, Statsig, …), grouping its MCP servers and any
/// matching agent skills.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub category: Category,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub servers: Vec<CatalogServer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<CatalogSkill>,
    /// Which custom JSON file added or replaced this service; none for built-in entries.
    #[serde(skip)]
    pub source: Option<String>,
}

/// How services are grouped in the catalog browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Cloud,
    Code,
    Observability,
    Databases,
    Docs,
    Productivity,
    Browser,
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Cloud,
        Category::Code,
        Category::Observability,
        Category::Databases,
        Category::Docs,
        Category::Productivity,
        Category::Browser,
    ];

    /// Short human label for filter pills and CLI listings.
    pub fn label(self) -> &'static str {
        match self {
            Category::Cloud => "Cloud",
            Category::Code => "Code & Issues",
            Category::Observability => "Observability",
            Category::Databases => "Databases",
            Category::Docs => "Docs & Search",
            Category::Productivity => "Design & Docs",
            Category::Browser => "Dev & Local",
        }
    }
}

/// How a catalog server authenticates or runs, shown as a small badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerKind {
    OAuth,
    Key,
    Open,
    Local,
}

/// One MCP server offered by a service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogServer {
    pub id: String,
    pub name: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<Transport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<AuthKind>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<ToolsSpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub secrets: BTreeMap<String, SecretSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<ParamSpec>,
}

/// A configurable value filled in before a catalog server is added (`${param:<key>}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamSpec {
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default = "default_required")]
    pub required: bool,
}

fn default_required() -> bool {
    true
}

/// An agent skills repository paired with a service, written as `npx skills add` takes it (`owner/repo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogSkill {
    pub source: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    pub description: String,
}

/// Why a catalog JSON file couldn't be read or a server couldn't be built from it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CatalogError {
    #[error("That isn't valid catalog JSON: {0}")]
    Json(String),
    #[error("This catalog is version {0}, which this Patchbay doesn't understand yet")]
    UnsupportedVersion(u32),
    #[error("Catalog has no services")]
    Empty,
    #[error("“{0}” isn't a valid service or server ID")]
    BadId(String),
    #[error("Server “{0}” must have either a url or a command")]
    NoLaunch(String),
    #[error("Give a value for {0}")]
    MissingParam(String),
    #[error("Couldn't save catalog: {0}")]
    Io(String),
}

impl CatalogFile {
    /// Parses and validates a catalog JSON string.
    pub fn from_json(text: &str) -> Result<CatalogFile, CatalogError> {
        let file: CatalogFile =
            serde_json::from_str(text).map_err(|error| CatalogError::Json(error.to_string()))?;
        file.validate()?;
        Ok(file)
    }

    /// Pretty-printed JSON, ready to share or edit.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a catalog is always JSON")
    }

    /// Checks every service and server ID and launch shape before accepting a file.
    pub fn validate(&self) -> Result<(), CatalogError> {
        if self.version != VERSION {
            return Err(CatalogError::UnsupportedVersion(self.version));
        }
        if self.services.is_empty() {
            return Err(CatalogError::Empty);
        }
        for service in &self.services {
            if !is_server_name(&service.id) {
                return Err(CatalogError::BadId(service.id.clone()));
            }
            for server in &service.servers {
                if !is_server_name(&server.id) {
                    return Err(CatalogError::BadId(server.id.clone()));
                }
                if server.url.is_none() == server.command.is_none() {
                    return Err(CatalogError::NoLaunch(server.id.clone()));
                }
            }
        }
        Ok(())
    }
}

impl Catalog {
    /// The curated catalog compiled into Patchbay.
    pub fn builtin() -> Catalog {
        let file = CatalogFile::from_json(BUILTIN_JSON).expect("built-in catalog.json is valid");
        Catalog {
            services: file.services,
        }
    }

    /// The built-in catalog merged with `~/.config/patchbay/catalog.json` and any `*.json` under
    /// `~/.config/patchbay/catalogs/`. A malformed custom file is skipped and reported in the error list.
    pub fn load(home: &Home) -> (Catalog, Vec<String>) {
        let mut catalog = Catalog::builtin();
        let mut errors = Vec::new();
        for path in home.catalog_files() {
            let label = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("catalog.json")
                .to_string();
            let text = match std::fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) => {
                    errors.push(format!("{}: {error}", path.display()));
                    continue;
                }
            };
            match CatalogFile::from_json(&text) {
                Ok(file) => catalog.merge(file.services, &label),
                Err(error) => errors.push(format!("{}: {error}", path.display())),
            }
        }
        (catalog, errors)
    }

    /// Merges `extra` services from `source` into this catalog, replacing any service of the same ID.
    pub fn merge(&mut self, extra: Vec<Service>, source: &str) {
        for mut service in extra {
            service.source = Some(source.to_string());
            if let Some(existing) = self.services.iter_mut().find(|item| item.id == service.id) {
                *existing = service;
            } else {
                self.services.push(service);
            }
        }
    }

    /// Serializes the whole catalog (or only services matching `ids`, if non-empty) as shareable pretty JSON.
    pub fn export_json(&self, ids: &[String]) -> String {
        let services = if ids.is_empty() {
            self.services.clone()
        } else {
            self.services
                .iter()
                .filter(|service| {
                    ids.iter().any(|id| {
                        id == &service.id || service.servers.iter().any(|server| &server.id == id)
                    })
                })
                .cloned()
                .collect()
        };
        CatalogFile {
            version: VERSION,
            services,
        }
        .to_json()
    }

    /// Validates a shared catalog JSON file and copies it into `~/.config/patchbay/catalogs/<filename>`.
    /// Returns the stored filename and the number of services it defines.
    pub fn import_file(home: &Home, from: &Path) -> Result<(String, usize), CatalogError> {
        let text =
            std::fs::read_to_string(from).map_err(|error| CatalogError::Io(error.to_string()))?;
        let file = CatalogFile::from_json(&text)?;
        let stem = from
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("shared");
        let clean: String = stem
            .to_lowercase()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let clean = clean.trim_matches('-');
        let filename = format!("{}.json", if clean.is_empty() { "shared" } else { clean });
        let folder = home.catalogs();
        std::fs::create_dir_all(&folder).map_err(|error| CatalogError::Io(error.to_string()))?;
        let target = folder.join(&filename);
        crate::write_atomically(&target, text.as_bytes())
            .map_err(|error| CatalogError::Io(error.to_string()))?;
        Ok((filename, file.services.len()))
    }

    /// Services matching `query` (space-separated terms against name, ID, summary, tags, and server names) and
    /// optional `category`.
    pub fn filter(&self, query: &str, category: Option<Category>) -> Vec<&Service> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(|term| term.to_lowercase())
            .collect();
        self.services
            .iter()
            .filter(|service| category.is_none_or(|wanted| service.category == wanted))
            .filter(|service| terms.iter().all(|term| service.matches_term(term)))
            .collect()
    }

    pub fn service(&self, id: &str) -> Option<&Service> {
        self.services.iter().find(|service| service.id == id)
    }

    /// Finds a specific server by its ID, along with the service that owns it.
    pub fn server(&self, id: &str) -> Option<(&Service, &CatalogServer)> {
        self.services.iter().find_map(|service| {
            service
                .servers
                .iter()
                .find(|server| server.id == id)
                .map(|server| (service, server))
        })
    }
}

impl Service {
    fn matches_term(&self, term: &str) -> bool {
        self.id.to_lowercase().contains(term)
            || self.name.to_lowercase().contains(term)
            || self.summary.to_lowercase().contains(term)
            || self.category.label().to_lowercase().contains(term)
            || self
                .tags
                .iter()
                .any(|tag| tag.to_lowercase().contains(term))
            || self.servers.iter().any(|server| {
                server.id.to_lowercase().contains(term)
                    || server.name.to_lowercase().contains(term)
                    || server.summary.to_lowercase().contains(term)
            })
            || self
                .source
                .as_deref()
                .is_some_and(|src| src.to_lowercase().contains(term))
    }

    /// Whether picking this service can add its one server immediately with a single click: one server, no setup
    /// parameters, and no matching skills to browse.
    pub fn is_one_click(&self) -> bool {
        self.servers.len() == 1 && self.servers[0].params.is_empty() && self.skills.is_empty()
    }
}

impl CatalogServer {
    /// How this server authenticates or runs, for its badge.
    pub fn kind(&self) -> ServerKind {
        if !self.secrets.is_empty() {
            ServerKind::Key
        } else if self.url.is_some() {
            if self.auth == Some(AuthKind::Oauth) {
                ServerKind::OAuth
            } else {
                ServerKind::Open
            }
        } else {
            ServerKind::Local
        }
    }

    /// Default parameter values for this server, keyed by `param.key`.
    pub fn default_params(&self) -> BTreeMap<String, String> {
        self.params
            .iter()
            .map(|param| (param.key.clone(), param.default.clone().unwrap_or_default()))
            .collect()
    }

    /// Builds a [`Pasted`] server ready to write into `patchbay.toml`, filling in `${param:<key>}` from `values`.
    /// Optional parameters left empty omit any env/header entry that holds only that placeholder.
    pub fn to_pasted(&self, values: &BTreeMap<String, String>) -> Result<Pasted, CatalogError> {
        let mut resolved_params = BTreeMap::new();
        for param in &self.params {
            let value = values
                .get(&param.key)
                .map(|value| value.trim().to_string())
                .or_else(|| param.default.clone())
                .unwrap_or_default();
            if param.required && value.is_empty() {
                return Err(CatalogError::MissingParam(param.label.clone()));
            }
            resolved_params.insert(param.key.clone(), value);
        }

        let url = self
            .url
            .as_deref()
            .map(|url| substitute(url, &resolved_params));

        let mut args = Vec::new();
        for arg in &self.args {
            if is_empty_param_only(arg, &resolved_params) {
                continue;
            }
            args.push(substitute(arg, &resolved_params));
        }

        let mut env = BTreeMap::new();
        for (key, value) in &self.env {
            if is_empty_param_only(value, &resolved_params) {
                continue;
            }
            env.insert(key.clone(), substitute(value, &resolved_params));
        }

        let mut headers = BTreeMap::new();
        for (key, value) in &self.headers {
            if is_empty_param_only(value, &resolved_params) {
                continue;
            }
            headers.insert(key.clone(), substitute(value, &resolved_params));
        }

        let spec = ServerSpec {
            enabled: None,
            command: self.command.clone(),
            args: (!args.is_empty()).then_some(args),
            env: (!env.is_empty()).then_some(env),
            cwd: None,
            url,
            transport: self.transport,
            headers: (!headers.is_empty()).then_some(headers),
            auth: self.auth,
            oauth: None,
            namespace: self.namespace.clone(),
            tool_prefix: self.tool_prefix.clone(),
            tools: self.tools.clone(),
        };

        let secrets = self
            .secrets
            .iter()
            .map(|(name, spec)| PastedSecret {
                name: name.clone(),
                spec: spec.clone(),
                value: None,
            })
            .collect();

        Ok(Pasted {
            name: self.id.clone(),
            spec,
            secrets,
        })
    }

    /// Every `${param:...}` name referenced in this server's fields.
    pub fn referenced_params(&self) -> Vec<String> {
        let mut names = Vec::new();
        let all = self
            .url
            .iter()
            .chain(self.args.iter())
            .chain(self.env.values())
            .chain(self.headers.values());
        for value in all {
            let mut rest = value.as_str();
            while let Some((_, after)) = rest.split_once("${param:") {
                if let Some((key, tail)) = after.split_once('}') {
                    names.push(key.to_string());
                    rest = tail;
                } else {
                    break;
                }
            }
        }
        names
    }
}

fn is_empty_param_only(value: &str, params: &BTreeMap<String, String>) -> bool {
    let Some(key) = value
        .strip_prefix("${param:")
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return false;
    };
    params.get(key).is_some_and(|given| given.is_empty())
}

fn substitute(value: &str, params: &BTreeMap<String, String>) -> String {
    let mut out = value.to_string();
    for (key, given) in params {
        out = out.replace(&format!("${{param:{key}}}"), given);
    }
    out
}

/// Secret names referenced in a catalog server's args, env and headers.
pub fn referenced_secrets(server: &CatalogServer) -> Vec<String> {
    let values = server
        .args
        .iter()
        .chain(server.env.values())
        .chain(server.headers.values());
    values
        .filter_map(|value| Template::parse(value).ok())
        .flat_map(|template| template.secrets().map(str::to_string).collect::<Vec<_>>())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{Catalog, CatalogError, CatalogFile, Category, ServerKind, referenced_secrets};
    use crate::Home;
    use crate::manifest::{Layer, Manifest, Scope, edit, resolve};
    use crate::skills::Source;

    fn scratch(name: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("patchbay-catalog-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn every_builtin_catalog_entry_is_valid_and_resolves_cleanly() {
        let catalog = Catalog::builtin();
        assert!(catalog.services.len() >= 15);
        let mut service_ids = BTreeSet::new();
        let mut server_ids = BTreeSet::new();
        let dummy_home = std::path::Path::new("/tmp");

        for service in &catalog.services {
            assert!(
                service_ids.insert(service.id.clone()),
                "duplicate service id: {}",
                service.id
            );
            assert!(
                !service.servers.is_empty(),
                "service {} has no servers",
                service.id
            );

            for skill in &service.skills {
                assert!(
                    Source::parse(&skill.source, dummy_home).is_ok(),
                    "bad skill source {} on {}",
                    skill.source,
                    service.id
                );
            }

            for server in &service.servers {
                assert!(
                    server_ids.insert(server.id.clone()),
                    "duplicate server id: {}",
                    server.id
                );

                // Every `${param:...}` must be declared in `params`.
                for param in server.referenced_params() {
                    assert!(
                        server.params.iter().any(|spec| spec.key == param),
                        "{} references undeclared param {}",
                        server.id,
                        param
                    );
                }

                // Every secret reference must have a prompt in `secrets`.
                for secret in referenced_secrets(server) {
                    let described = server.secrets.get(&secret).unwrap_or_else(|| {
                        panic!("{} references undescribed secret {}", server.id, secret)
                    });
                    assert!(
                        described.prompt.as_deref().is_some_and(|p| !p.is_empty()),
                        "{}'s secret {} needs a prompt",
                        server.id,
                        secret
                    );
                }

                // Building with defaults (filling required params if any) must produce a clean manifest.
                let mut values = server.default_params();
                for param in &server.params {
                    if param.required && values.get(&param.key).is_none_or(String::is_empty) {
                        values.insert(param.key.clone(), "example".to_string());
                    }
                }
                let pasted = server.to_pasted(&values).unwrap();
                let toml = edit::add("", &[pasted]).unwrap();
                let manifest = Manifest::from_toml(&toml).unwrap();
                let resolved = resolve(&[Layer {
                    scope: Scope::Me,
                    manifest,
                }]);
                assert!(
                    resolved.problems.is_empty(),
                    "{} had resolve problems: {:?}",
                    server.id,
                    resolved.problems
                );
                assert!(resolved.servers.contains_key(&server.id));
            }
        }
    }

    #[test]
    fn searching_and_filtering_finds_services_by_name_tag_category_and_server() {
        let catalog = Catalog::builtin();
        let statsig = catalog.filter("feature-flags", None);
        assert!(statsig.iter().any(|s| s.id == "statsig"));
        let gcp = catalog.filter("bigquery", Some(Category::Cloud));
        assert_eq!(gcp.len(), 1);
        assert_eq!(gcp[0].id, "gcp");
        assert!(
            catalog
                .filter("bigquery", Some(Category::Databases))
                .is_empty()
        );
    }

    #[test]
    fn optional_params_left_blank_are_omitted_and_required_ones_must_be_given() {
        let catalog = Catalog::builtin();
        let (_, aws_api) = catalog.server("aws-api").unwrap();
        let mut values = BTreeMap::new();
        values.insert("aws_profile".to_string(), "".to_string());
        values.insert("aws_region".to_string(), "us-west-2".to_string());
        let pasted = aws_api.to_pasted(&values).unwrap();
        let env = pasted.spec.env.unwrap();
        assert!(!env.contains_key("AWS_PROFILE"));
        assert_eq!(env["AWS_REGION"], "us-west-2");
        assert_eq!(env["READ_OPERATIONS_ONLY"], "true");

        let (_, fs) = catalog.server("filesystem").unwrap();
        let mut empty = BTreeMap::new();
        empty.insert("folder".to_string(), "   ".to_string());
        assert!(matches!(
            fs.to_pasted(&empty),
            Err(CatalogError::MissingParam(_))
        ));
    }

    #[test]
    fn custom_catalog_json_merges_and_overrides_builtin_services() {
        let root = scratch("merge");
        let home = Home::new(&root);
        let shared = r#"{
          "version": 1,
          "services": [
            {
              "id": "internal-wiki",
              "name": "Internal Wiki",
              "summary": "Company docs over MCP",
              "category": "docs",
              "servers": [
                {
                  "id": "internal-wiki",
                  "name": "Internal Wiki",
                  "summary": "Search internal docs",
                  "url": "https://wiki.internal/mcp",
                  "auth": "oauth"
                }
              ]
            },
            {
              "id": "github",
              "name": "GitHub Enterprise",
              "summary": "Internal GHE MCP",
              "category": "code",
              "servers": [
                {
                  "id": "github",
                  "name": "GitHub Enterprise",
                  "summary": "Internal GHE",
                  "url": "https://ghe.internal/mcp",
                  "auth": "oauth"
                }
              ]
            }
          ]
        }"#;
        let source = root.join("Team Stack.json");
        std::fs::write(&source, shared).unwrap();
        let (stored, count) = Catalog::import_file(&home, &source).unwrap();
        assert_eq!(stored, "team-stack.json");
        assert_eq!(count, 2);

        let (catalog, errors) = Catalog::load(&home);
        assert!(errors.is_empty(), "{errors:?}");
        let wiki = catalog.service("internal-wiki").unwrap();
        assert_eq!(wiki.source.as_deref(), Some("team-stack.json"));
        let gh = catalog.service("github").unwrap();
        assert_eq!(gh.name, "GitHub Enterprise");
        assert_eq!(gh.source.as_deref(), Some("team-stack.json"));

        // Exporting selected services produces a valid shareable CatalogFile.
        let exported = catalog.export_json(&["internal-wiki".to_string()]);
        let reparsed = CatalogFile::from_json(&exported).unwrap();
        assert_eq!(reparsed.services.len(), 1);
        assert_eq!(reparsed.services[0].id, "internal-wiki");

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_broken_custom_catalog_is_reported_without_breaking_builtin_services() {
        let root = scratch("broken");
        let home = Home::new(&root);
        std::fs::write(home.catalog(), "{ not valid json").unwrap();
        let (catalog, errors) = Catalog::load(&home);
        assert_eq!(errors.len(), 1);
        assert!(catalog.service("github").is_some());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn server_kinds_match_how_each_server_connects() {
        let catalog = Catalog::builtin();
        assert_eq!(
            catalog.server("github").unwrap().1.kind(),
            ServerKind::OAuth
        );
        assert_eq!(
            catalog.server("brave-search").unwrap().1.kind(),
            ServerKind::Key
        );
        assert_eq!(
            catalog.server("cloudflare-docs").unwrap().1.kind(),
            ServerKind::Open
        );
        assert_eq!(
            catalog.server("aws-docs").unwrap().1.kind(),
            ServerKind::Local
        );
    }
}
