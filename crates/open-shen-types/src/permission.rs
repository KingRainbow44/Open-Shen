use std::collections::BTreeSet;

/// `player.kick`, `player.*` or `*`, optionally negated with a leading `-`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PermissionNode(Box<str>);

impl PermissionNode {
    /// In bytes, the leading `-` included.
    pub const MAX_LEN: usize = 64;

    pub fn parse(text: &str) -> Result<Self, PermissionError> {
        if text.len() > Self::MAX_LEN {
            return Err(PermissionError::NodeTooLong(text.to_owned()));
        }

        let pattern = text.strip_prefix('-').unwrap_or(text);
        if !is_valid_pattern(pattern) {
            return Err(PermissionError::BadNode(text.to_owned()));
        }

        Ok(Self(text.into()))
    }

    /// Canonical text, `-` included.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_wildcard(&self) -> bool {
        self.pattern().ends_with('*')
    }

    pub fn is_negated(&self) -> bool {
        self.0.starts_with('-')
    }

    /// Pattern containment, sign ignored: `player.*` holds `player.item.*`, never `player`.
    pub fn contains(&self, other: &PermissionNode) -> bool {
        let (mine, theirs) = (self.pattern(), other.pattern());
        match mine.strip_suffix('*') {
            Some("") => true,
            Some(prefix) => theirs.starts_with(prefix),
            None => mine == theirs,
        }
    }

    fn pattern(&self) -> &str {
        self.0.strip_prefix('-').unwrap_or(&self.0)
    }

    /// An exact denial takes its children too: `-a.b` denies `a.b.c`, never `a.bc`.
    fn denies(&self, other: &PermissionNode) -> bool {
        self.contains(other)
            || other
                .pattern()
                .strip_prefix(self.pattern())
                .is_some_and(|rest| rest.starts_with('.'))
    }
}

fn is_valid_pattern(pattern: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    let words = pattern.strip_suffix(".*").unwrap_or(pattern);

    words.split('.').all(is_valid_word)
}

fn is_valid_word(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// A negated node always wins, whatever the order or specificity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionSet(BTreeSet<PermissionNode>);

impl PermissionSet {
    pub const MAX_NODES: usize = 64;

    pub fn empty() -> Self {
        Self::default()
    }

    pub fn all() -> Self {
        Self(BTreeSet::from([PermissionNode("*".into())]))
    }

    /// Comma separated, whitespace around nodes ignored, `""` is the empty set.
    pub fn parse(text: &str) -> Result<Self, PermissionError> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(Self::empty());
        }

        let nodes = text
            .split(',')
            .map(|node| PermissionNode::parse(node.trim()))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if nodes.len() > Self::MAX_NODES {
            return Err(PermissionError::TooManyNodes(nodes.len()));
        }

        Ok(Self(nodes))
    }

    /// Accounts table form: sorted, deduplicated, `,`, no spaces.
    ///
    /// Changing it needs a migration.
    pub fn to_db_string(&self) -> String {
        self.iter()
            .map(PermissionNode::as_str)
            .collect::<Vec<_>>()
            .join(",")
    }

    /// A wildcard or negated `required` is a caller bug and is refused.
    #[must_use]
    pub fn allows(&self, required: &PermissionNode) -> bool {
        if required.is_wildcard() || required.is_negated() {
            return false;
        }
        self.granted().any(|grant| grant.contains(required)) && !self.denies(required)
    }

    /// `allows(root)`, or a grant of some node under it that a denial of `root` does not take.
    #[must_use]
    pub fn allows_under(&self, root: &PermissionNode) -> bool {
        if root.is_wildcard() || root.is_negated() || self.denies(root) {
            return false;
        }

        self.allows(root)
            || self.granted().any(|grant| {
                let rest = grant.pattern().strip_prefix(root.pattern());
                rest.is_some_and(|rest| rest.starts_with('.'))
            })
    }

    /// Whether a holder of `self` may hand out `other`.
    #[must_use]
    pub fn covers(&self, other: &PermissionSet) -> bool {
        self.uncovered(other).is_none()
    }

    /// The first grant of `other` a holder of `self` may not hand out.
    ///
    /// A wanted wildcard may hold one of the holder's denials when `other` denies it too.
    pub fn uncovered<'a>(&self, other: &'a PermissionSet) -> Option<&'a PermissionNode> {
        other.granted().find(|wanted| {
            !self.granted().any(|grant| grant.contains(wanted))
                || self.denied().any(|denial| {
                    denial.denies(wanted) || (wanted.contains(denial) && !other.denies(denial))
                })
        })
    }

    pub(crate) fn denies(&self, node: &PermissionNode) -> bool {
        self.denied().any(|denial| denial.denies(node))
    }

    pub fn insert(&mut self, node: PermissionNode) -> Result<bool, PermissionError> {
        if self.0.len() >= Self::MAX_NODES && !self.0.contains(&node) {
            return Err(PermissionError::TooManyNodes(self.0.len() + 1));
        }
        Ok(self.0.insert(node))
    }

    pub fn remove(&mut self, node: &PermissionNode) -> bool {
        self.0.remove(node)
    }

    pub fn iter(&self) -> impl Iterator<Item = &PermissionNode> {
        self.0.iter()
    }

    fn granted(&self) -> impl Iterator<Item = &PermissionNode> {
        self.iter().filter(|node| !node.is_negated())
    }

    fn denied(&self) -> impl Iterator<Item = &PermissionNode> {
        self.iter().filter(|node| node.is_negated())
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for PermissionNode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for PermissionNode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for PermissionSet {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_db_string())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for PermissionSet {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PermissionError {
    #[error(
        "permission node {0:?} is not dotted lowercase words with an optional - and trailing *"
    )]
    BadNode(String),
    #[error("permission node is {} bytes, over {}", .0.len(), PermissionNode::MAX_LEN)]
    NodeTooLong(String),
    #[error("permission set has {} nodes, over {}", .0, PermissionSet::MAX_NODES)]
    TooManyNodes(usize),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(text: &str) -> PermissionNode {
        PermissionNode::parse(text).unwrap()
    }

    fn set(text: &str) -> PermissionSet {
        PermissionSet::parse(text).unwrap()
    }

    fn is_bad(text: &str) -> bool {
        PermissionNode::parse(text) == Err(PermissionError::BadNode(text.to_owned()))
    }

    #[test]
    fn parse_accepts_dotted_words_and_a_trailing_wildcard() {
        for text in [
            "player",
            "player.kick",
            "player.item_2.give",
            "a1",
            "player.*",
            "*",
        ] {
            assert_eq!(node(text).as_str(), text);
        }

        assert!(node("player.*").is_wildcard());
        assert!(node("*").is_wildcard());
        assert!(!node("player.kick").is_wildcard());
    }

    #[test]
    fn parse_rejects_uppercase_empty_words_and_inner_wildcards() {
        for text in [
            "Player",
            "player.Kick",
            "",
            ".player",
            "player.",
            "player..kick",
            "player.*.kick",
            "*.kick",
            "player*",
            "player.**",
            "1player",
            "_player",
            "player kick",
            " player",
        ] {
            assert!(is_bad(text), "{text:?}");
        }
    }

    #[test]
    fn parse_rejects_a_node_over_64_bytes() {
        let longest = format!("-{}", "a".repeat(63));
        assert_eq!(node(&longest).as_str(), longest);
        let too_long = "a".repeat(65);
        assert_eq!(
            PermissionNode::parse(&too_long),
            Err(PermissionError::NodeTooLong(too_long))
        );
    }

    #[test]
    fn parse_accepts_a_leading_minus_and_rejects_one_elsewhere() {
        for text in ["-player.kick", "-player.*", "-*"] {
            assert!(node(text).is_negated());
        }

        assert!(!node("player.kick").is_negated());
        for text in [
            "-",
            "--player",
            "player.-kick",
            "player-kick",
            "player.kick-",
            "-.player",
        ] {
            assert!(is_bad(text), "{text:?}");
        }
    }

    #[test]
    fn star_alone_grants_everything() {
        let all = PermissionSet::all();
        assert_eq!(all, set("*"));
        for required in ["player", "player.kick", "admin.token.create"] {
            assert!(all.allows(&node(required)), "{required}");
        }
    }

    #[test]
    fn trailing_wildcard_grants_descendants_but_not_the_prefix() {
        let grants = set("player.*");
        assert!(grants.allows(&node("player.kick")));
        assert!(grants.allows(&node("player.item.give")));
        assert!(!grants.allows(&node("player")));
        assert!(!grants.allows(&node("playerx.kick")));
    }

    #[test]
    fn concrete_node_grants_only_itself() {
        let grants = set("player.kick");
        assert!(grants.allows(&node("player.kick")));
        assert!(!grants.allows(&node("player")));
        assert!(!grants.allows(&node("player.kick.all")));
        assert!(!grants.allows(&node("player.ban")));
    }

    #[test]
    fn allows_refuses_a_wildcard_or_negated_requirement() {
        let all = PermissionSet::all();
        assert!(!all.allows(&node("*")));
        assert!(!all.allows(&node("player.*")));
        assert!(!all.allows(&node("-player.kick")));
    }

    #[test]
    fn negated_node_denies_inside_a_wildcard_grant() {
        let grants = set("player.*,-player.kick");
        assert!(!grants.allows(&node("player.kick")));
        assert!(grants.allows(&node("player.ban")));

        let everything_but_admin = set("*,-admin.*");
        assert!(!everything_but_admin.allows(&node("admin.token.create")));
        assert!(everything_but_admin.allows(&node("admin")));
        assert!(everything_but_admin.allows(&node("player.kick")));
    }

    #[test]
    fn exact_denial_takes_the_nodes_below_it_at_a_dot() {
        let grants = set("command.*,-command.quest");
        assert!(!grants.allows(&node("command.quest")));
        assert!(!grants.allows(&node("command.quest.accept")));
        assert!(grants.allows(&node("command.questx")));
        assert!(grants.allows(&node("command.quest_log.clear")));
    }

    #[test]
    fn allows_under_takes_a_grant_below_the_root_unless_the_root_is_denied() {
        let root = node("command.snow");
        assert!(set("command.snow").allows_under(&root));
        assert!(set("command.snow.*").allows_under(&root));
        assert!(set("command.snow.fall").allows_under(&root));
        assert!(!set("command.snowy").allows_under(&root));
        assert!(!set("command.give").allows_under(&root));
        assert!(!set("command.snow.fall,-command.snow").allows_under(&root));
        assert!(!set("command.snow.*").allows_under(&node("-command.snow")));
    }

    #[test]
    fn negation_wins_over_an_equal_plain_node() {
        assert!(!set("player.kick,-player.kick").allows(&node("player.kick")));
        assert!(!set("-player.*,player.*").allows(&node("player.kick")));
    }

    #[test]
    fn negated_star_denies_everything() {
        assert!(!set("*,-*").allows(&node("player.kick")));
        assert!(!set("-*").allows(&node("player")));
    }

    #[test]
    fn contains_is_pattern_containment_ignoring_the_sign() {
        let player_all = node("player.*");
        for inner in ["player.kick", "player.item.*", "-player.kick", "player.*"] {
            assert!(player_all.contains(&node(inner)), "{inner}");
        }

        for outer in ["player", "*", "playerx.kick", "-player"] {
            assert!(!player_all.contains(&node(outer)), "{outer}");
        }

        assert!(node("-player.*").contains(&node("player.kick")));
        assert!(node("*").contains(&node("*")));
        assert!(node("-*").contains(&node("player")));
        assert!(node("player.kick").contains(&node("player.kick")));
        assert!(!node("player.kick").contains(&node("player.kick.*")));
    }

    #[test]
    fn covers_accepts_a_subset_of_the_holders_grants() {
        let holder = set("player.*,server.announce");
        assert!(holder.covers(&set("player.kick,server.announce")));
        assert!(holder.covers(&set("player.item.*")));
        assert!(holder.covers(&PermissionSet::empty()));
        assert!(PermissionSet::all().covers(&PermissionSet::all()));
    }

    #[test]
    fn covers_refuses_a_wildcard_the_holder_has_carved_out() {
        let holder = set("*,-admin.*");
        assert!(holder.covers(&set("player.*")));
        assert!(!holder.covers(&set("admin.kick")));
        assert!(!holder.covers(&set("admin.*")));
        assert!(!holder.covers(&set("*")));
    }

    #[test]
    fn covers_refuses_a_node_broader_than_any_the_holder_has() {
        assert!(!set("player.kick").covers(&set("player.*")));
        assert!(!set("player.*").covers(&set("*")));
        assert!(!set("player.*").covers(&set("player")));
    }

    #[test]
    fn covers_ignores_negated_nodes_of_the_grant() {
        let holder = set("player.*");
        assert!(holder.covers(&set("-admin.*")));
        assert!(holder.covers(&set("player.kick,-player.ban")));
    }

    #[test]
    fn covers_follows_an_exact_denial_down_but_never_up() {
        let holder = set("command.*,-command.quest");
        assert!(!holder.covers(&set("command.quest.accept")));
        assert!(!holder.covers(&set("command.quest.*")));
        assert!(holder.covers(&set("command.questx")));

        assert!(set("command.*,-command.give.others").covers(&set("command.give")));

        let subcommands = set("command.quest.*,-command.quest.clear");
        assert!(subcommands.covers(&set("command.quest.accept")));
        assert!(!subcommands.covers(&set("command.quest.clear")));
    }

    #[test]
    fn covers_accepts_a_wanted_wildcard_that_denies_what_the_holder_denies() {
        let holder = set("command.quest,command.quest.*,-command.quest.others");
        assert!(!holder.covers(&set("command.quest.*")));
        assert!(holder.covers(&set("command.quest.*,-command.quest.others")));
        assert!(holder.covers(&set("command.quest.*,-command.quest.*")));
        assert!(!holder.covers(&set("command.quest.*,-command.quest.others.all")));

        let own = set("command.*,-command.give.others,-command.quest");
        assert!(own.covers(&own));
        assert!(!own.covers(&set("command.*,-command.give.others")));
    }

    #[test]
    fn db_string_is_sorted_and_deduplicated() {
        let parsed = set(" server.announce , player.*,player.*,\t-admin.* ");
        assert_eq!(parsed.to_db_string(), "-admin.*,player.*,server.announce");
    }

    #[test]
    fn db_string_round_trips_through_parse() {
        let original = set("*,-admin.*,player.kick");
        assert_eq!(set(&original.to_db_string()), original);
    }

    #[test]
    fn empty_string_parses_to_the_empty_set() {
        assert_eq!(set(""), PermissionSet::empty());
        assert_eq!(PermissionSet::empty().to_db_string(), "");
        assert!(!PermissionSet::empty().allows(&node("player")));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn permissions_serialize_as_their_canonical_strings() {
        let grants = set("server.announce, *,-admin.*");
        assert_eq!(
            serde_json::to_string(&grants).unwrap(),
            r#""*,-admin.*,server.announce""#
        );
        assert_eq!(
            serde_json::from_str::<PermissionSet>(r#""player.*""#).unwrap(),
            set("player.*")
        );
        assert_eq!(
            serde_json::to_string(&node("-admin.*")).unwrap(),
            r#""-admin.*""#
        );
        assert_eq!(
            serde_json::from_str::<PermissionNode>(r#""*""#).unwrap(),
            node("*")
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn bad_permission_string_fails_to_deserialize() {
        assert!(serde_json::from_str::<PermissionSet>(r#""player.*,Admin""#).is_err());
        assert!(serde_json::from_str::<PermissionNode>(r#""player.**""#).is_err());
        assert!(serde_json::from_str::<PermissionSet>("[]").is_err());
    }

    #[test]
    fn set_over_64_nodes_is_rejected() {
        let nodes: Vec<String> = (0..65).map(|i| format!("node{i}")).collect();
        assert_eq!(
            PermissionSet::parse(&nodes.join(",")),
            Err(PermissionError::TooManyNodes(65))
        );

        let mut full = set(&nodes[..64].join(","));
        assert_eq!(full.insert(node("node0")), Ok(false));
        assert_eq!(
            full.insert(node("node64")),
            Err(PermissionError::TooManyNodes(65))
        );
        assert!(full.remove(&node("node0")));
        assert_eq!(full.insert(node("node64")), Ok(true));
    }
}
