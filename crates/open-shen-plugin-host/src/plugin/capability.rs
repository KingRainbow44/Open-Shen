use open_shen_types::{PermissionError, PermissionNode, PermissionSet};

use crate::plugin::manifest::Manifest;

/// What a plugin may use on this process: its manifest's asks intersected with the grants.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    effective: PermissionSet,
}

impl Capabilities {
    /// Fails on the first `requires` node the grants don't cover in full.
    pub fn resolve(manifest: &Manifest, grants: &PermissionSet) -> Result<Self, CapabilityError> {
        for required in manifest.requires.iter() {
            let mut alone = PermissionSet::empty();
            alone.insert(required.clone())?;
            if !grants.covers(&alone) {
                return Err(CapabilityError::MissingRequired(required.clone()));
            }
        }

        let mut effective = PermissionSet::empty();
        for asked in manifest.requires.iter().chain(manifest.optional.iter()) {
            for grant in grants.iter().filter(|grant| !grant.is_negated()) {
                if grant.contains(asked) {
                    effective.insert(asked.clone())?;
                } else if asked.contains(grant) {
                    effective.insert(grant.clone())?;
                }
            }
        }

        // Every denial carries over: it only ever narrows the set.
        for denial in grants.iter().filter(|grant| grant.is_negated()) {
            effective.insert(denial.clone())?;
        }

        Ok(Self { effective })
    }

    pub fn allows(&self, node: &PermissionNode) -> bool {
        self.effective.allows(node)
    }

    pub fn effective(&self) -> &PermissionSet {
        &self.effective
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CapabilityError {
    #[error("required capability `{}` is not granted", .0.as_str())]
    MissingRequired(PermissionNode),
    #[error("{0}")]
    TooMany(#[from] PermissionError),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(requires: &str, optional: &str) -> Manifest {
        let text = format!(
            "id = \"p\"\nversion = \"1.0.0\"\napi = \"0.1\"\nservices = [\"game\"]\n\
             requires = [{requires}]\noptional = [{optional}]\n"
        );
        Manifest::parse(&text).unwrap()
    }

    fn node(text: &str) -> PermissionNode {
        PermissionNode::parse(text).unwrap()
    }

    fn resolve(
        requires: &str,
        optional: &str,
        grants: &str,
    ) -> Result<Capabilities, CapabilityError> {
        let grants = PermissionSet::parse(grants).unwrap();
        Capabilities::resolve(&manifest(requires, optional), &grants)
    }

    #[test]
    fn a_granted_node_the_manifest_never_asked_for_stays_off() {
        let capabilities = resolve("\"storage.local\"", "", "storage.local,storage.kv").unwrap();
        assert!(capabilities.allows(&node("storage.local")));
        assert!(!capabilities.allows(&node("storage.kv")));
    }

    #[test]
    fn a_missing_required_node_refuses_to_load_naming_it() {
        let error = resolve("\"storage.local\",\"storage.kv\"", "", "storage.local").unwrap_err();
        assert!(
            matches!(&error, CapabilityError::MissingRequired(missing) if missing.as_str() == "storage.kv"),
            "{error}"
        );
    }

    #[test]
    fn a_missing_optional_node_only_turns_its_feature_off() {
        let capabilities = resolve("", "\"command.register\"", "").unwrap();
        assert!(!capabilities.allows(&node("command.register")));
    }

    #[test]
    fn a_wildcard_ask_meets_a_narrower_grant_as_the_grant() {
        let capabilities = resolve("", "\"event.game.*\"", "event.game.player.logged_in").unwrap();
        assert!(capabilities.allows(&node("event.game.player.logged_in")));
        assert!(!capabilities.allows(&node("event.game.quest.state_changed")));
        assert_eq!(
            capabilities.effective().to_db_string(),
            "event.game.player.logged_in"
        );
    }

    #[test]
    fn a_required_wildcard_needs_a_grant_covering_all_of_it() {
        let error = resolve("\"event.game.*\"", "", "event.game.player.*").unwrap_err();
        assert!(matches!(error, CapabilityError::MissingRequired(_)));
        assert!(resolve("\"event.game.*\"", "", "event.*").is_ok());
    }

    #[test]
    fn a_negated_grant_wins_inside_the_ask() {
        let capabilities = resolve("", "\"event.game.*\"", "*,-event.game.chat_sent").unwrap();
        assert!(capabilities.allows(&node("event.game.player.logged_in")));
        assert!(!capabilities.allows(&node("event.game.chat_sent")));
    }

    #[test]
    fn granting_everything_gives_exactly_what_the_manifest_asked() {
        let capabilities = resolve("\"storage.local\"", "\"command.register\"", "*").unwrap();
        assert_eq!(
            capabilities.effective().to_db_string(),
            "command.register,storage.local"
        );
    }
}
