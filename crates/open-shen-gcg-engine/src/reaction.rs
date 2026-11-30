use crate::catalog::{Reaction, ReactionTable};
use crate::dice::Element;
use crate::ids::TokenKey;

/// Elements applied to a character, in `Element` order; only Cryo and Dendro ever share it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Aura(Vec<Element>);

impl Aura {
    pub fn elements(&self) -> &[Element] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    /// Takes `element` off, as no reaction; whether it was applied.
    pub(crate) fn remove(&mut self, element: Element) -> bool {
        let before = self.0.len();
        self.0.retain(|present| *present != element);
        self.0.len() < before
    }

    /// An `ElementShell`'s element stays applied whatever reacted with it.
    pub(crate) fn keep(&mut self, element: Element) {
        if !self.0.contains(&element) {
            self.0 = vec![element];
        }
    }

    /// Lets the aura react with `incoming`, or applies it; the reaction found, if any.
    pub(crate) fn apply(
        &mut self,
        incoming: Element,
        table: &ReactionTable,
        enabled: &[u32],
    ) -> Option<Reaction> {
        let mut found = None;
        for (index, present) in self.0.iter().enumerate() {
            if *present != incoming
                && let Some(reaction) = table.find(*present, incoming, enabled)
            {
                found = Some((index, reaction));
                break;
            }
        }
        if let Some((index, reaction)) = found {
            self.0.remove(index);
            return Some(reaction);
        }

        let coexists = matches!(
            (self.0.as_slice(), incoming),
            ([Element::Cryo], Element::Dendro) | ([Element::Dendro], Element::Cryo)
        );
        match incoming {
            Element::Anemo | Element::Geo => {}
            _ if self.0.contains(&incoming) => {}
            _ if coexists => {
                self.0.push(incoming);
                self.0.sort_unstable();
            }
            _ => self.0 = vec![incoming],
        }

        None
    }
}

/// The client's `GCG_TOKEN_ATTACH_*` key for an applied element.
pub const fn attach_token(element: Element) -> TokenKey {
    match element {
        Element::Cryo => TokenKey::ATTACH_CRYO,
        Element::Hydro => TokenKey::ATTACH_HYDRO,
        Element::Pyro => TokenKey::ATTACH_PYRO,
        Element::Electro => TokenKey::ATTACH_ELECTRO,
        Element::Geo => TokenKey::ATTACH_GEO,
        Element::Dendro => TokenKey::ATTACH_DENDRO,
        Element::Anemo => TokenKey::ATTACH_ANEMO,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::CardCatalog;
    use crate::ids::SkillId;

    use Element::{Anemo, Cryo, Dendro, Geo, Hydro, Pyro};

    const ALL_RULES: &[u32] = &[101, 102, 106, 115, 116];

    fn table() -> ReactionTable {
        CardCatalog::for_tests().build().reactions().clone()
    }

    #[test]
    fn cryo_and_dendro_coexist_and_anemo_never_stays() {
        let table = table();
        let mut aura = Aura::default();

        assert_eq!(aura.apply(Cryo, &table, ALL_RULES), None);
        assert_eq!(aura.apply(Dendro, &table, ALL_RULES), None);
        assert_eq!(aura.elements(), [Cryo, Dendro]);
        assert_eq!(aura.apply(Anemo, &table, ALL_RULES), None);
        assert_eq!(aura.apply(Geo, &table, ALL_RULES), None);
        assert_eq!(aura.elements(), [Cryo, Dendro]);

        let mut empty = Aura::default();
        assert_eq!(empty.apply(Anemo, &table, ALL_RULES), None);
        assert!(empty.is_empty());
    }

    #[test]
    fn a_reaction_consumes_the_first_reacting_element_of_the_aura() {
        let table = table();
        let mut aura = Aura::default();
        aura.apply(Dendro, &table, ALL_RULES);
        aura.apply(Cryo, &table, ALL_RULES);

        let melt = aura.apply(Pyro, &table, ALL_RULES);

        assert_eq!(
            melt,
            Some(Reaction {
                id: 101,
                skill: SkillId(101)
            })
        );
        assert_eq!(aura.elements(), [Dendro]);
    }

    #[test]
    fn the_same_element_again_keeps_one_and_a_disabled_reaction_replaces_it() {
        let table = table();
        let mut aura = Aura::default();
        aura.apply(Hydro, &table, ALL_RULES);

        assert_eq!(aura.apply(Hydro, &table, ALL_RULES), None);
        assert_eq!(aura.elements(), [Hydro]);
        assert_eq!(aura.apply(Pyro, &table, &[101]), None);
        assert_eq!(aura.elements(), [Pyro]);
    }

    #[test]
    fn attach_tokens_match_gcg_token_type() {
        assert_eq!(attach_token(Cryo), TokenKey(9));
        assert_eq!(attach_token(Geo), TokenKey(13));
        assert_eq!(attach_token(Anemo), TokenKey(15));
    }
}
