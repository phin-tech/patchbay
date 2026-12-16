//! Which of a server's tools a client sees.

use super::*;

/// How the gateway treats a single tool on a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolPolicy {
    /// Exposed and runs without prompting.
    Allow,
    /// Exposed, and the gateway asks the person for approval before running it.
    Ask,
    /// Hidden from clients and refused if called.
    Deny,
}

/// The `allow`, `ask`, and `deny` patterns of a server's `tools`, where `*` matches any run of characters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolFilter {
    allow: Option<Vec<String>>,
    ask: Vec<String>,
    deny: Vec<String>,
}

impl ToolFilter {
    pub fn new(spec: &ToolsSpec) -> ToolFilter {
        ToolFilter {
            allow: spec.allow.clone(),
            ask: spec.ask.clone(),
            deny: spec.deny.clone(),
        }
    }

    /// The effective policy for `tool` (its own name, without the namespace).
    pub fn policy(&self, tool: &str) -> ToolPolicy {
        if self.deny.iter().any(|pattern| matches(pattern, tool)) {
            return ToolPolicy::Deny;
        }
        let allowed = self
            .allow
            .as_ref()
            .is_none_or(|allow| allow.iter().any(|pattern| matches(pattern, tool)));
        if !allowed {
            return ToolPolicy::Deny;
        }
        if self.ask.iter().any(|pattern| matches(pattern, tool)) {
            return ToolPolicy::Ask;
        }
        ToolPolicy::Allow
    }

    /// Whether the tool named `tool` (its own name, without the namespace) is exposed (`Allow` or `Ask`).
    pub fn allows(&self, tool: &str) -> bool {
        self.policy(tool) != ToolPolicy::Deny
    }
}

/// Whether `text` matches `pattern`, `*` standing for any run of characters, none included.
fn matches(pattern: &str, text: &str) -> bool {
    let mut pieces = pattern.split('*');
    let first = pieces.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let pieces: Vec<&str> = pieces.collect();
    let Some((last, middle)) = pieces.split_last() else {
        return rest.is_empty();
    };
    for piece in middle {
        match rest.find(piece) {
            Some(at) => rest = &rest[at + piece.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::{ToolFilter, ToolPolicy, ToolsSpec, matches};

    #[test]
    fn a_star_matches_any_run_of_characters() {
        assert!(matches("delete_*", "delete_issue"));
        assert!(matches("*_issue", "create_issue"));
        assert!(matches("*", "anything"));
        assert!(matches("a*b*c", "aXbYc"));
        assert!(matches("list", "list"));
        assert!(!matches("list", "lists"));
        assert!(!matches("a*a", "a"));
        assert!(!matches("delete_*", "create_issue"));
    }

    #[test]
    fn deny_wins_over_allow_and_ask() {
        let filter = ToolFilter::new(&ToolsSpec {
            allow: Some(vec!["*_issue".to_string()]),
            ask: vec!["create_*".to_string(), "delete_*".to_string()],
            deny: vec!["delete_*".to_string()],
        });
        assert_eq!(filter.policy("create_issue"), ToolPolicy::Ask);
        assert!(filter.allows("create_issue"));
        assert_eq!(filter.policy("delete_issue"), ToolPolicy::Deny);
        assert!(!filter.allows("delete_issue"));
        assert_eq!(filter.policy("list_repos"), ToolPolicy::Deny);
        assert!(!filter.allows("list_repos"));
    }

    #[test]
    fn ask_patterns_require_approval_while_staying_exposed() {
        let filter = ToolFilter::new(&ToolsSpec {
            allow: None,
            ask: vec!["delete_*".to_string()],
            deny: Vec::new(),
        });
        assert_eq!(filter.policy("list_issues"), ToolPolicy::Allow);
        assert_eq!(filter.policy("delete_issue"), ToolPolicy::Ask);
        assert!(filter.allows("delete_issue"));
    }

    #[test]
    fn with_no_patterns_every_tool_is_exposed() {
        assert!(ToolFilter::default().allows("anything"));
    }
}
