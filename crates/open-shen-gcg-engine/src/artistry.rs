//! Automatic Artistry (Heated Battle Mode `ABC`, game `PVE_ABC`): its stats and its turns.

use std::iter;

use crate::catalog::{AttackDamage, AttackReach, CardCatalog};
use crate::damage::Damage;
use crate::ids::{CardGuid, Controller, SkillId, TokenKey};
use crate::resolve::Action;
use crate::state::{Duel, Life};

impl Duel {
    /// A character's ATK: its card's and attachments' base and bonus less their decrease.
    pub(crate) fn attack_of(&self, catalog: &CardCatalog, character: CardGuid) -> u32 {
        let Some(state) = self.character(character) else {
            return 0;
        };

        let mut total = 0_i32;
        for card in iter::once(character).chain(state.attachments.iter().copied()) {
            let held = |key| self.abc_token(catalog, card, key);
            // Frostbite keeps its stacks in `LIFE` and lowers ATK by one a stack.
            let stacks = self.cards[&card].tokens.get(&TokenKey::LIFE).copied();
            let down = held(TokenKey::ABC_ATK_DOWN).saturating_mul(stacks.unwrap_or(1).max(1));
            let gain = held(TokenKey::ABC_ATK_BASE).saturating_add(held(TokenKey::ABC_ATK_ADD));
            total = total.saturating_add(gain).saturating_sub(down);
        }

        u32::try_from(total).unwrap_or(0)
    }

    /// A side's Elemental Mastery: its cards' raises less their cuts, floored at 0.
    pub(crate) fn mastery_of(&self, catalog: &CardCatalog, side: Controller) -> i32 {
        let mut total = 0_i32;
        for card in self.board(side) {
            if self.owner(card) != side {
                continue;
            }
            let held = |key| self.abc_token(catalog, card, key);
            let net = held(TokenKey::ABC_ELEMENT_MASTERY_ADD)
                .saturating_sub(held(TokenKey::ABC_ELEMENT_MASTERY_DOWN));
            total = total.saturating_add(net);
        }

        total.max(0)
    }

    /// An `Effect_ABC_Damage*` skill's hits: the user's ATK to the active foe or to every foe.
    pub(crate) fn attack_hits(
        &self,
        catalog: &CardCatalog,
        source: CardGuid,
        skill: SkillId,
        from_seq: u32,
        attack: AttackDamage,
    ) -> Vec<Action> {
        let foe = self.owner(source).other();
        let targets = match attack.reach {
            AttackReach::OpponentActive => self.active(foe).into_iter().collect(),
            AttackReach::Opponents => self.living_in_order(foe),
        };
        let amount = self.attack_of(catalog, source);

        targets
            .into_iter()
            .map(|target| {
                Action::Damage(Damage {
                    source,
                    target,
                    element: attack.element,
                    amount,
                    skill,
                    from_seq,
                })
            })
            .collect()
    }

    /// `side`'s living characters, left to right.
    fn living_in_order(&self, side: Controller) -> Vec<CardGuid> {
        let characters = self.fields[side.index()].characters.iter().copied();

        characters
            .filter(|guid| self.life(*guid) == Some(Life::Alive))
            .collect()
    }

    /// The card's own value of `key`, else its row's.
    fn abc_token(&self, catalog: &CardCatalog, card: CardGuid, key: TokenKey) -> i32 {
        let state = &self.cards[&card];
        if let Some(value) = state.tokens.get(&key) {
            return *value;
        }

        let row = match state.character {
            Some(_) => catalog.character(state.id).map(|def| &def.abc_tokens),
            None => catalog.card(state.id).map(|def| &def.abc_tokens),
        };
        row.and_then(|tokens| tokens.get(&key))
            .copied()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_resources::GcgCardType;

    use crate::catalog::{CardCatalog, SkillTag};
    use crate::dice::Element;
    use crate::ids::{CardGuid, Controller, SkillId, TokenKey};
    use crate::ops::Operation;
    use crate::script::{Place, Target};
    use crate::state::Duel;
    use crate::testing::{T0, TestCatalog, create, in_main};

    const WEAPON: u32 = 900_001;
    const FROSTBITE: u32 = 150;
    const ATK_BASE: &str = "GCG_TOKEN_ABC_ATK_BASE";
    const ON_ACTIVE: Place = Place::Status { on: Target::Active };

    /// Character 1101 at ATK 3, a weapon of 2 and a Frostbite of 1 a stack.
    fn armed() -> TestCatalog {
        CardCatalog::for_tests()
            .card(WEAPON, GcgCardType::Modify, &[], &[])
            .card(FROSTBITE, GcgCardType::State, &[], &[])
            .row_tokens(1101, &[(ATK_BASE, 3)])
            .row_tokens(WEAPON, &[(ATK_BASE, 2)])
            .row_tokens(FROSTBITE, &[("GCG_TOKEN_ABC_ATK_DOWN", 1)])
    }

    fn tokens_of(duel: &mut Duel, card: CardGuid) -> &mut BTreeMap<TokenKey, i32> {
        &mut duel.cards.get_mut(&card).unwrap().tokens
    }

    fn hp_of(duel: &Duel, characters: &[CardGuid]) -> Vec<u32> {
        let hp = |guid: &CardGuid| duel.character(*guid).unwrap().hp;

        characters.iter().map(hp).collect()
    }

    #[test]
    fn a_character_starts_with_its_rows_automatic_artistry_tokens() {
        let catalog = armed().build();
        let duel = in_main(&catalog, [0, 0]);

        let a = duel.active(Controller::A).unwrap();

        let tokens = &duel.card(a).unwrap().tokens;
        assert_eq!(tokens.get(&TokenKey::ABC_ATK_BASE), Some(&3));
    }

    #[test]
    fn attack_sums_the_character_and_its_equipment_less_frostbite_per_stack() {
        let catalog = armed().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        assert_eq!(duel.attack_of(&catalog, a), 3);

        create(&mut duel, &catalog, Controller::A, WEAPON, ON_ACTIVE);
        assert_eq!(duel.attack_of(&catalog, a), 5);

        let frostbite = create(&mut duel, &catalog, Controller::A, FROSTBITE, ON_ACTIVE);
        tokens_of(&mut duel, frostbite).insert(TokenKey::LIFE, 2);
        assert_eq!(duel.attack_of(&catalog, a), 3);

        tokens_of(&mut duel, frostbite).insert(TokenKey::LIFE, 9);
        assert_eq!(duel.attack_of(&catalog, a), 0);
    }

    #[test]
    fn a_live_token_overrides_the_rows_value() {
        let catalog = armed().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();

        tokens_of(&mut duel, a).insert(TokenKey::ABC_ATK_ADD, 4);
        tokens_of(&mut duel, a).insert(TokenKey::ABC_ATK_BASE, 1);

        assert_eq!(duel.attack_of(&catalog, a), 5);
    }

    #[test]
    fn an_abc_damage_skill_deals_its_users_attack_and_the_all_one_hits_every_opponent() {
        let catalog = armed()
            .skill(11011, "Effect_ABC_Damage_Ice", SkillTag::Normal, &[], 1)
            .skill(
                11012,
                "Effect_ABC_DamageAll_Physic",
                SkillTag::Elemental,
                &[],
                1,
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let foes = duel.field(Controller::B).characters.clone();
        let attack = |skill| Operation::Attack {
            skill: SkillId(skill),
            dice: Vec::new(),
        };

        duel.apply(&catalog, Controller::A, attack(11011), T0)
            .unwrap();
        let aura = duel.character(foes[0]).unwrap().aura.elements().to_vec();
        assert_eq!(hp_of(&duel, &foes), [7, 10, 10]);
        assert_eq!(aura, [Element::Cryo]);

        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        duel.apply(&catalog, Controller::A, attack(11012), T0)
            .unwrap();
        assert_eq!(hp_of(&duel, &foes), [4, 7, 7]);
    }
}
