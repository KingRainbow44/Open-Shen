//! The pack's scene groups, so a line's group, suite, config and variable check and complete.

use std::collections::HashMap;

use open_shen_commands::{Candidate, LookupCx, LookupKey, Resolved};
use open_shen_lua::GroupScript;

use super::{MAX_SUGGESTED, ids_by_prefix, is_decimal};

/// The argument a suite, config or variable reads its group from, so the group comes first.
pub const GROUP_ARG: &str = "group";

/// What a line may name of one group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupFacts {
    /// Sorted, counting from 1.
    pub suites: Vec<u32>,
    /// The monster and gadget configs, sorted.
    pub configs: Vec<u32>,
    pub variables: Vec<Box<str>>,
}

/// Every scene group of the pack by id, built once when the pack's scripts load.
#[derive(Debug, Default)]
pub struct GroupIndex(HashMap<u32, GroupFacts>);

impl FromIterator<(u32, GroupFacts)> for GroupIndex {
    fn from_iter<I: IntoIterator<Item = (u32, GroupFacts)>>(groups: I) -> Self {
        Self(groups.into_iter().collect())
    }
}

impl GroupIndex {
    pub(super) fn answers(key: LookupKey) -> bool {
        matches!(
            key,
            LookupKey::Group | LookupKey::GroupConfig | LookupKey::GroupVar | LookupKey::Suite
        )
    }

    /// With no group parsed (`kill config`), a suite, config or variable passes as typed.
    pub(super) fn resolve(&self, key: LookupKey, word: &str, cx: &LookupCx<'_>) -> Resolved {
        let none = Resolved::None { closest: Vec::new() };
        if key == LookupKey::GroupVar {
            return match self.parsed(cx) {
                Some(facts) => facts.variable(word).map_or(none, Resolved::Word),
                None => Resolved::Word(word.into()),
            };
        }

        let Some(id) = is_decimal(word).then(|| word.parse().ok()).flatten() else {
            return none;
        };

        // Rand task and world spawn groups aren't listed, so any group id goes to the target.
        let known = match key {
            LookupKey::Group => true,
            LookupKey::Suite => self
                .parsed(cx)
                .is_none_or(|facts| facts.suites.contains(&id)),
            _ => self
                .parsed(cx)
                .is_none_or(|facts| facts.configs.contains(&id)),
        };

        match known {
            true => Resolved::One(id),
            false => none,
        }
    }

    pub(super) fn suggest(
        &self,
        key: LookupKey,
        prefix: &str,
        cx: &LookupCx<'_>,
    ) -> Vec<Candidate> {
        if key == LookupKey::Group {
            return ids_by_prefix(self.0.keys().copied().collect(), prefix);
        }

        let Some(facts) = self.parsed(cx) else {
            return Vec::new();
        };

        match key {
            LookupKey::Suite => ids_by_prefix(facts.suites.clone(), prefix),
            LookupKey::GroupConfig => ids_by_prefix(facts.configs.clone(), prefix),
            _ => facts.variables_by_prefix(prefix),
        }
    }

    pub(crate) fn facts(&self, group: u32) -> Option<&GroupFacts> {
        self.0.get(&group)
    }

    fn parsed(&self, cx: &LookupCx<'_>) -> Option<&GroupFacts> {
        self.facts(cx.parsed.id(GROUP_ARG).ok()?)
    }
}

impl GroupFacts {
    /// A flow group's `suite_disk` numbers count as suites too.
    pub fn of(script: &GroupScript) -> Self {
        let listed = (1..=script.suites.len()).filter_map(|suite| u32::try_from(suite).ok());
        let mut suites: Vec<u32> = listed.chain(script.suite_disk.keys().copied()).collect();
        suites.sort_unstable();
        suites.dedup();

        let monsters = script.monsters.iter().map(|monster| monster.config_id.0);
        let gadgets = script.gadgets.iter().map(|gadget| gadget.config_id.0);
        let mut configs: Vec<u32> = monsters.chain(gadgets).collect();
        configs.sort_unstable();
        configs.dedup();

        let variables = script.variables.iter();
        let variables = variables.map(|variable| variable.name.as_str().into());

        Self { suites, configs, variables: variables.collect() }
    }

    /// Exact first, then in any case, as the script spells it.
    fn variable(&self, word: &str) -> Option<Box<str>> {
        let exact = self.variables.iter().find(|name| name.as_ref() == word);
        let any_case = || {
            let mut variables = self.variables.iter();
            variables.find(|name| name.eq_ignore_ascii_case(word))
        };

        exact.or_else(any_case).cloned()
    }

    fn variables_by_prefix(&self, prefix: &str) -> Vec<Candidate> {
        let prefix = prefix.to_lowercase();
        let mut names: Vec<&str> = self
            .variables
            .iter()
            .map(AsRef::as_ref)
            .filter(|name| name.to_lowercase().starts_with(&prefix))
            .collect();
        // Variables have no id to fall back on, so we keep one spelling per name in any case.
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup_by(|name, kept| name.eq_ignore_ascii_case(kept));

        names
            .into_iter()
            .take(MAX_SUGGESTED)
            .map(|name| Candidate { id: 0, name: name.into(), detail: "".into() })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{ArgValue, Args, Lookup};
    use open_shen_resources::{Lang, ResourcePack};

    use super::*;
    use crate::commands::lookup::PackLookup;
    use crate::runtime::testing::fixture_pack;

    const CAMP: u32 = 133_004_441;
    const SEAL: u32 = 220_128_004;

    fn index() -> GroupIndex {
        let camp = GroupFacts {
            suites: vec![1, 2],
            configs: vec![441_001, 441_004],
            variables: Vec::new(),
        };
        let seal = GroupFacts {
            suites: vec![1],
            configs: vec![4013],
            variables: vec!["big_west".into(), "stage".into()],
        };

        [(CAMP, camp), (SEAL, seal)].into_iter().collect()
    }

    fn with_group(group: u32) -> Args {
        [(GROUP_ARG, ArgValue::Id(group))].into_iter().collect()
    }

    fn resolve(pack: &ResourcePack, parsed: &Args, key: LookupKey, word: &str) -> Resolved {
        let index = index();
        let cx = LookupCx { target: None, parsed };

        PackLookup::new(pack, Lang::En)
            .with_groups(Some(&index))
            .resolve(key, word, &cx)
    }

    fn suggested(parsed: &Args, key: LookupKey, prefix: &str) -> Vec<String> {
        let (pack, index) = (fixture_pack(), index());
        let cx = LookupCx { target: None, parsed };
        let lookup = PackLookup::new(&pack, Lang::En).with_groups(Some(&index));

        let found = lookup.suggest(key, prefix, &cx);

        found.into_iter().map(|found| found.name.into()).collect()
    }

    fn none() -> Resolved {
        Resolved::None { closest: Vec::new() }
    }

    #[test]
    fn any_group_id_resolves_for_the_target_to_check() {
        let (pack, parsed) = (fixture_pack(), Args::default());

        assert_eq!(
            resolve(&pack, &parsed, LookupKey::Group, "133004441"),
            Resolved::One(CAMP)
        );
        assert_eq!(
            resolve(&pack, &parsed, LookupKey::Group, "1"),
            Resolved::One(1)
        );
        assert_eq!(resolve(&pack, &parsed, LookupKey::Group, "camp"), none());
    }

    #[test]
    fn variables_spelled_alike_in_any_case_complete_once() {
        let facts = GroupFacts {
            variables: vec!["stage".into(), "Flag".into(), "flag".into()],
            ..GroupFacts::default()
        };

        let found = facts.variables_by_prefix("f");

        let found: Vec<&str> = found.iter().map(|found| found.name.as_ref()).collect();
        assert_eq!(found, ["Flag"]);
    }

    #[test]
    fn a_suite_or_config_is_checked_against_the_parsed_group() {
        let (pack, camp) = (fixture_pack(), with_group(CAMP));

        assert_eq!(
            resolve(&pack, &camp, LookupKey::Suite, "2"),
            Resolved::One(2)
        );
        assert_eq!(resolve(&pack, &camp, LookupKey::Suite, "3"), none());
        assert_eq!(
            resolve(&pack, &camp, LookupKey::GroupConfig, "441004"),
            Resolved::One(441_004)
        );
        assert_eq!(
            resolve(&pack, &camp, LookupKey::GroupConfig, "4013"),
            none()
        );
    }

    #[test]
    fn a_variable_resolves_to_the_spelling_its_group_declares() {
        let (pack, seal) = (fixture_pack(), with_group(SEAL));

        assert_eq!(
            resolve(&pack, &seal, LookupKey::GroupVar, "big_west"),
            Resolved::Word("big_west".into())
        );
        assert_eq!(
            resolve(&pack, &seal, LookupKey::GroupVar, "Big_West"),
            Resolved::Word("big_west".into())
        );
        assert_eq!(
            resolve(&pack, &seal, LookupKey::GroupVar, "small_east"),
            none()
        );
    }

    #[test]
    fn without_a_parsed_group_a_suite_config_or_variable_passes() {
        let (pack, parsed) = (fixture_pack(), Args::default());

        assert_eq!(
            resolve(&pack, &parsed, LookupKey::GroupConfig, "5"),
            Resolved::One(5)
        );
        assert_eq!(
            resolve(&pack, &parsed, LookupKey::Suite, "9"),
            Resolved::One(9)
        );
        assert_eq!(
            resolve(&pack, &parsed, LookupKey::GroupVar, "stage"),
            Resolved::Word("stage".into())
        );
    }

    #[test]
    fn group_keys_complete_from_the_parsed_group() {
        let (camp, seal) = (with_group(CAMP), with_group(SEAL));

        assert_eq!(
            suggested(&Args::default(), LookupKey::Group, "13"),
            ["133004441"]
        );
        assert_eq!(suggested(&camp, LookupKey::Suite, ""), ["1", "2"]);
        assert_eq!(
            suggested(&camp, LookupKey::GroupConfig, "4410"),
            ["441001", "441004"]
        );
        assert_eq!(suggested(&seal, LookupKey::GroupVar, "B"), ["big_west"]);
        assert!(suggested(&Args::default(), LookupKey::Suite, "").is_empty());
    }

    #[test]
    fn without_the_index_group_keys_pass_unchecked() {
        let pack = fixture_pack();
        let cx = LookupCx { target: None, parsed: &Args::default() };
        let lookup = PackLookup::new(&pack, Lang::En);

        assert_eq!(lookup.resolve(LookupKey::Group, "1", &cx), Resolved::One(1));
        assert_eq!(
            lookup.resolve(LookupKey::GroupVar, "stage", &cx),
            Resolved::Word("stage".into())
        );
    }
}
