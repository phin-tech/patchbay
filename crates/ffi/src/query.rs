//! Filter query parser for the toolbar `.searchable` field: plain words, `-excluded` words, `"quoted phrases"`,
//! and `server:`, `team:`, `is:` qualifiers (`is:waiting`, `is:running`, `is:idle`, `is:failing`, `is:off`, `is:on`,
//! `is:read`, `is:write`). Free of GPUI/Typecase dependencies.

use patchbay_gateway::{ServerStatus, Status, ToolStatus};

/// Suggestions offered by the toolbar search field.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FilterSuggestion {
    pub token: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    On,
    Off,
    Write,
    Read,
    Running,
    Idle,
    Waiting,
    Failing,
}

impl Is {
    fn parse(value: &str) -> Option<Self> {
        Some(match value.to_ascii_lowercase().as_str() {
            "on" => Self::On,
            "off" => Self::Off,
            "write" | "writes" => Self::Write,
            "read" | "reads" | "read-only" => Self::Read,
            "running" => Self::Running,
            "idle" => Self::Idle,
            "waiting" => Self::Waiting,
            "failing" | "failed" => Self::Failing,
            _ => return None,
        })
    }

    fn of_tools(self) -> bool {
        matches!(self, Self::On | Self::Off | Self::Write | Self::Read)
    }

    fn holds_for_tool(self, tool: &ToolStatus) -> bool {
        match self {
            Self::On => tool.exposed,
            Self::Off => !tool.exposed,
            Self::Write => !tool.read_only,
            Self::Read => tool.read_only,
            Self::Running | Self::Idle | Self::Waiting | Self::Failing => true,
        }
    }

    fn holds_for_server(self, status: &Status) -> bool {
        match self {
            Self::Running => matches!(status, Status::Running),
            Self::Idle => matches!(status, Status::Idle | Status::Starting),
            Self::Waiting => matches!(status, Status::NeedsSecret { .. } | Status::NeedsSignIn),
            Self::Failing => matches!(status, Status::Failed { .. }),
            Self::Off => matches!(status, Status::Off),
            Self::On | Self::Write | Self::Read => true,
        }
    }
}

#[derive(Debug, Default)]
pub struct Query {
    wanted: Vec<String>,
    excluded: Vec<String>,
    servers: Vec<String>,
    no_servers: Vec<String>,
    teams: Vec<String>,
    no_teams: Vec<String>,
    is: Vec<Is>,
    is_not: Vec<Is>,
    unknown: bool,
}

fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in input.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch.is_whitespace() && !in_quotes {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

impl Query {
    /// Parses a plain query (used for Clients, Skills, Agents, Instructions).
    pub fn plain(input: &str) -> Self {
        Self::parse_inner(input, false)
    }

    /// Parses a Servers query with `server:`, `team:`, and `is:` qualifiers.
    pub fn servers(input: &str) -> Self {
        Self::parse_inner(input, true)
    }

    fn parse_inner(input: &str, with_qualifiers: bool) -> Self {
        let mut query = Self::default();
        for raw in tokenize(input) {
            let (negated, token) = match raw.strip_prefix('-') {
                Some(rest) if !rest.is_empty() => (true, rest),
                _ => (false, raw.as_str()),
            };
            if with_qualifiers && let Some((key, val)) = token.split_once(':') {
                let lower_val = val.to_ascii_lowercase();
                match key.to_ascii_lowercase().as_str() {
                    "server" if !lower_val.is_empty() => {
                        if negated {
                            query.no_servers.push(lower_val);
                        } else {
                            query.servers.push(lower_val);
                        }
                        continue;
                    }
                    "team" if !lower_val.is_empty() => {
                        if negated {
                            query.no_teams.push(lower_val);
                        } else {
                            query.teams.push(lower_val);
                        }
                        continue;
                    }
                    "is" if !lower_val.is_empty() => {
                        match Is::parse(&lower_val) {
                            Some(parsed) if negated => query.is_not.push(parsed),
                            Some(parsed) => query.is.push(parsed),
                            None => query.unknown = true,
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            let term = token.to_ascii_lowercase();
            if !term.is_empty() {
                if negated {
                    query.excluded.push(term);
                } else {
                    query.wanted.push(term);
                }
            }
        }
        query
    }

    /// True if all `wanted` terms match somewhere in `fields` and no `excluded` term matches.
    pub fn matches(&self, fields: &[&str]) -> bool {
        let haystack = fields.join("\n").to_ascii_lowercase();
        self.wanted.iter().all(|w| haystack.contains(w))
            && !self.excluded.iter().any(|e| haystack.contains(e))
    }

    pub fn narrows_tools(&self) -> bool {
        self.is.iter().chain(&self.is_not).any(|is| is.of_tools())
    }

    pub fn keeps_tool(&self, tool: &ToolStatus) -> bool {
        self.is.iter().all(|is| is.holds_for_tool(tool))
            && !self
                .is_not
                .iter()
                .any(|is| is.of_tools() && is.holds_for_tool(tool))
    }

    pub fn keeps_server(&self, server: &ServerStatus) -> bool {
        if self.unknown || !self.matches(&[&server.name, &server.target]) {
            return false;
        }
        let name = server.name.to_ascii_lowercase();
        if !self.servers.is_empty() && !self.servers.iter().any(|wanted| name.contains(wanted)) {
            return false;
        }
        if self
            .no_servers
            .iter()
            .any(|unwanted| name.contains(unwanted))
        {
            return false;
        }
        let team = server
            .team
            .as_deref()
            .map_or_else(|| "me".to_string(), str::to_ascii_lowercase);
        if !self.teams.is_empty() && !self.teams.contains(&team) {
            return false;
        }
        if self.no_teams.contains(&team) {
            return false;
        }
        let of_server = |is: &&Is| !is.of_tools() || **is == Is::Off;
        if !self
            .is
            .iter()
            .filter(|is| !is.of_tools())
            .all(|is| is.holds_for_server(&server.status))
        {
            return false;
        }
        if self
            .is_not
            .iter()
            .filter(of_server)
            .any(|is| is.holds_for_server(&server.status))
        {
            return false;
        }
        if self.narrows_tools() {
            let off_server = self.is == [Is::Off] && matches!(server.status, Status::Off);
            return off_server || server.tools.iter().any(|tool| self.keeps_tool(tool));
        }
        true
    }
}

/// Returns standard filter token suggestions for the Servers search field.
#[uniffi::export]
pub fn server_filter_suggestions() -> Vec<FilterSuggestion> {
    vec![
        FilterSuggestion {
            token: "is:waiting".into(),
            description: "Servers needing a secret or sign-in".into(),
        },
        FilterSuggestion {
            token: "is:running".into(),
            description: "Healthy connected servers".into(),
        },
        FilterSuggestion {
            token: "is:failing".into(),
            description: "Servers that failed to start".into(),
        },
        FilterSuggestion {
            token: "is:off".into(),
            description: "Disabled servers and tools".into(),
        },
        FilterSuggestion {
            token: "is:write".into(),
            description: "Tools that can modify state".into(),
        },
        FilterSuggestion {
            token: "is:read".into(),
            description: "Read-only tools".into(),
        },
        FilterSuggestion {
            token: "team:me".into(),
            description: "Servers in your own patchbay.toml".into(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use patchbay_gateway::SecretNeeded;

    use super::*;

    fn sample_server(name: &str, status: Status, tools: Vec<ToolStatus>) -> ServerStatus {
        ServerStatus {
            name: name.into(),
            namespace: name.into(),
            target: format!("https://mcp.{name}.example/mcp"),
            oauth: false,
            status,
            tools,
            secrets: Vec::new(),
            team: None,
        }
    }

    #[test]
    fn server_queries_filter_by_waiting_tools_and_exclusions() {
        let waiting = sample_server(
            "github",
            Status::NeedsSecret {
                secrets: vec![SecretNeeded {
                    account: "me/github-token".into(),
                    prompt: "GitHub token".into(),
                    help: None,
                }],
            },
            Vec::new(),
        );
        let running = sample_server(
            "linear",
            Status::Running,
            vec![
                ToolStatus {
                    name: "list_issues".into(),
                    exposed: true,
                    policy: patchbay_core::manifest::ToolPolicy::Allow,
                    read_only: true,
                    description: None,
                    input_schema: serde_json::json!({}),
                    destructive: None,
                    idempotent: None,
                    open_world: None,
                },
                ToolStatus {
                    name: "create_issue".into(),
                    exposed: false,
                    policy: patchbay_core::manifest::ToolPolicy::Deny,
                    read_only: false,
                    description: None,
                    input_schema: serde_json::json!({}),
                    destructive: None,
                    idempotent: None,
                    open_world: None,
                },
            ],
        );

        assert!(Query::servers("is:waiting").keeps_server(&waiting));
        assert!(!Query::servers("is:waiting").keeps_server(&running));
        assert!(Query::servers("is:write is:off").keeps_server(&running));
        assert!(!Query::servers("-linear").keeps_server(&running));
        assert!(!Query::servers("is:nonsense").keeps_server(&running));
    }
}
