//! `patchbay:` URL links opened from a browser or the command line. Every target is harmless because any web page may
//! open a custom URL scheme.

use patchbay_core::link_target;

pub const SCHEME: &str = "patchbay";

/// What a `patchbay:` link asks the app to open.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PatchbayLink {
    Window,
    Settings,
    Place { name: String },
    Nothing { why: String },
}

/// The registered URL scheme (`patchbay`).
#[uniffi::export]
pub fn link_scheme() -> String {
    SCHEME.to_string()
}

/// Parses an external `patchbay:` URL into a safe navigation target.
#[uniffi::export]
pub fn read_patchbay_link(url: String) -> PatchbayLink {
    let Some(target) = link_target(&url, SCHEME) else {
        return PatchbayLink::Nothing {
            why: format!("{url} isn't a {SCHEME}: link"),
        };
    };
    match target.as_str() {
        "new" | "open" => PatchbayLink::Window,
        "settings" => PatchbayLink::Settings,
        "patch-bay" | "servers" | "clients" | "skills" | "agents" | "instructions" => {
            PatchbayLink::Place { name: target }
        }
        other => PatchbayLink::Nothing {
            why: format!("there's no {other} to open"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patchbay_links_open_harmless_places_and_refuse_unknown_targets() {
        assert_eq!(
            read_patchbay_link("patchbay://new".into()),
            PatchbayLink::Window
        );
        assert_eq!(
            read_patchbay_link("patchbay:settings/".into()),
            PatchbayLink::Settings
        );
        assert_eq!(
            read_patchbay_link("patchbay://servers".into()),
            PatchbayLink::Place {
                name: "servers".into()
            }
        );
        assert!(matches!(
            read_patchbay_link("patchbay://exec/rm".into()),
            PatchbayLink::Nothing { .. }
        ));
        assert!(matches!(
            read_patchbay_link("https://example.com".into()),
            PatchbayLink::Nothing { .. }
        ));
    }
}
