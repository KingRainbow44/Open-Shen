//! Save tags of removed components, never to be registered again.

/// Append a tag when its component is removed, as a reused tag would load the old bytes.
pub const RETIRED_TAGS: &[&str] = &[];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_registered_tag_appears_in_retired_tags() {
        let registry = crate::GameBuilder::stock().assemble().unwrap().registry;
        let reused: Vec<&str> = RETIRED_TAGS
            .iter()
            .copied()
            .filter(|tag| registry.persist().get(tag).is_some())
            .collect();
        assert!(
            reused.is_empty(),
            "retired tags registered again: {reused:?}"
        );
    }
}
