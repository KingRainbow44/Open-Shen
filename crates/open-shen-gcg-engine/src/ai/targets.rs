//! Official `getPlayCardTarget`: whom the NPC plays a card on.

use std::cmp::Ordering;

use open_shen_resources::{
    GcgCardType, GcgChooseCamp, GcgChooseCond, GcgChooseCondType, GcgChooseSortType,
};

use super::{PhaseKind, Tick};
use crate::catalog::{CardCatalog, ChooseConfig, ChooseSort};
use crate::ids::{CardGuid, CardId, Controller};
use crate::script::CardTag;
use crate::state::{Duel, Life};

/// Official `GCGUtils::getAllWeaponTagSet`.
const WEAPON_TAGS: [&str; 6] = [
    "GCG_TAG_WEAPON_NONE",
    "GCG_TAG_WEAPON_SWORD",
    "GCG_TAG_WEAPON_CATALYST",
    "GCG_TAG_WEAPON_CLAYMORE",
    "GCG_TAG_WEAPON_BOW",
    "GCG_TAG_WEAPON_POLE",
];

/// Official `CharacterCardSortInfo`.
struct Candidate {
    character: CardGuid,
    hp: u32,
    /// Counts down from the zone size in zone order, as official `stage_order`.
    stage_order: usize,
}

/// Official `isTargetValid` on character targets: one per choose config, each taken by it.
pub(crate) fn choose_accepts(
    duel: &Duel,
    catalog: &CardCatalog,
    who: Controller,
    card: CardId,
    targets: &[CardGuid],
) -> bool {
    let configs = catalog.choose_configs(card);
    let tick = Tick::new(duel, catalog, who, PhaseKind::Action);

    configs.len() == targets.len()
        && configs
            .iter()
            .zip(targets)
            .all(|(config, target)| tick.takes(config, *target))
}

/// The NPC's pick, else the first character `choose_accepts` takes, as a revive's defeated one.
pub(crate) fn free_play_targets(
    duel: &Duel,
    catalog: &CardCatalog,
    who: Controller,
    card: CardGuid,
) -> Option<Vec<CardGuid>> {
    let tick = Tick::new(duel, catalog, who, PhaseKind::Action);
    if let Some(targets) = tick.card_targets(card) {
        return Some(targets);
    }

    let id = duel.cards[&card].id;
    let mut characters = [who, who.other()]
        .into_iter()
        .flat_map(|side| duel.fields[side.index()].characters.iter().copied());

    characters
        .find(|character| choose_accepts(duel, catalog, who, id, &[*character]))
        .map(|character| vec![character])
}

impl Tick<'_> {
    /// Official `getPlayCardTarget`: one target per choose config, `None` when one finds none.
    pub(super) fn card_targets(&self, card: CardGuid) -> Option<Vec<CardGuid>> {
        let id = self.duel.cards[&card].id;
        let mut targets = Vec::new();
        for config in self.catalog.choose_configs(id) {
            let side = match config.camp {
                GcgChooseCamp::Friendly => self.who,
                GcgChooseCamp::Enemy => self.who.other(),
                GcgChooseCamp::Unknown => return None,
            };
            // Agent pick: summon targets (official `getPlayCardSummonTarget`) are not chosen yet.
            if config.kind != GcgCardType::Character {
                return None;
            }
            targets.push(self.character_target(config, side, id, &targets)?);
        }

        Some(targets)
    }

    /// Official `getPlayCardCharacterTarget`: the first living character past filter and sort.
    fn character_target(
        &self,
        config: &ChooseConfig,
        side: Controller,
        card: CardId,
        taken: &[CardGuid],
    ) -> Option<CardGuid> {
        let characters = &self.duel.fields[side.index()].characters;
        let mut stage_order = characters.len();
        let mut candidates = Vec::new();
        for character in characters {
            let open = self.alive(*character) && !taken.contains(character);
            if !open || !self.meets_filter(config, *character) || self.excluded(card, *character) {
                continue;
            }
            candidates.push(Candidate {
                character: *character,
                hp: self.duel.character(*character).map_or(0, |state| state.hp),
                stage_order,
            });
            stage_order = stage_order.saturating_sub(1);
        }

        // Official `std::sort` on at most four characters runs an insertion sort, which is stable.
        candidates.sort_by(|left, right| self.compare(&config.sorts, left, right));
        candidates.first().map(|first| first.character)
    }

    /// Official `isTargetValid` on one character: its kind, any one tag, its camp, every condition.
    fn takes(&self, config: &ChooseConfig, character: CardGuid) -> bool {
        if self.duel.character(character).is_none() {
            return false;
        }
        let tags = self.character_tags(character);
        let owner = self.duel.owner(character);

        let kind = matches!(config.kind, GcgCardType::Character | GcgCardType::Unknown);
        let tagged = config.tags.is_empty() || config.tags.iter().any(|tag| tags.contains(tag));
        let camp = match config.camp {
            GcgChooseCamp::Friendly => owner == self.who,
            GcgChooseCamp::Enemy => owner == self.who.other(),
            GcgChooseCamp::Unknown => true,
        };
        let conds = config
            .conds
            .iter()
            .all(|cond| self.cond_holds(cond, character));

        kind && tagged && camp && conds
    }

    /// Official `checkMeetFilter`: every tag on the character and every condition held.
    fn meets_filter(&self, config: &ChooseConfig, character: CardGuid) -> bool {
        let tags = self.character_tags(character);

        config.tags.iter().all(|tag| tags.contains(tag))
            && config
                .conds
                .iter()
                .all(|cond| self.cond_holds(cond, character))
    }

    /// Official `isTargetCardCondValid` with the empty target list the NPC passes.
    fn cond_holds(&self, cond: &GcgChooseCond, character: CardGuid) -> bool {
        let owner = self.duel.owner(character);
        let value = cond.value;
        match cond.kind {
            Some(GcgChooseCondType::Card) => self.duel.cards[&character].id == CardId(value),
            Some(GcgChooseCondType::Onstage) => {
                (self.duel.active(owner) == Some(character)) == (value == 1)
            }
            Some(GcgChooseCondType::HasModifyState) => self.holds_card(character, CardId(value)),
            Some(GcgChooseCondType::NotHasModifyState) => {
                !self.holds_card(character, CardId(value))
            }
            Some(GcgChooseCondType::HasModifyStateWithTag) => self.holds_tag(character, &[value]),
            Some(GcgChooseCondType::NotHasModifyStateWithTag) => {
                !self.holds_tag(character, &[value])
            }
            Some(GcgChooseCondType::SameWeaponTypeCharCount) => {
                self.same_weapon_count(character) > value
            }
            Some(GcgChooseCondType::AliveCharCount) => self.living_count(owner) >= value,
            Some(GcgChooseCondType::IsAliveCharacter) => {
                (self.duel.life(character) == Some(Life::Alive)) == (value == 1)
            }
            // `SameWeaponTypeWith` reads earlier targets, and the NPC's check passes none.
            Some(GcgChooseCondType::SameWeaponTypeWith | GcgChooseCondType::Unknown) | None => {
                false
            }
        }
    }

    /// Official `checkTargetCharacterModifyValid` on the card's `targetExcludeTags`.
    fn excluded(&self, card: CardId, character: CardGuid) -> bool {
        let exclude = self
            .catalog
            .card_ai(card)
            .map_or(&[][..], |ai| ai.target_exclude.as_slice());

        self.holds_tag(character, exclude)
    }

    /// Official `CharacterCardInfoComparer`: the first sort that tells two apart decides.
    fn compare(&self, sorts: &[ChooseSort], left: &Candidate, right: &Candidate) -> Ordering {
        for sort in sorts {
            let ordering = match (sort.kind, &sort.tag) {
                (GcgChooseSortType::CharacterOrder, _) => left.stage_order.cmp(&right.stage_order),
                (GcgChooseSortType::Hp, _) => left.hp.cmp(&right.hp),
                (GcgChooseSortType::HasTag, Some(tag)) => {
                    let has = |candidate: &Candidate| {
                        self.character_tags(candidate.character).contains(tag)
                    };
                    has(left).cmp(&has(right))
                }
                _ => Ordering::Equal,
            };
            let ordering = match sort.larger {
                true => ordering.reverse(),
                false => ordering,
            };
            if ordering != Ordering::Equal {
                return ordering;
            }
        }

        Ordering::Equal
    }

    fn character_tags(&self, character: CardGuid) -> &[CardTag] {
        let id = self.duel.cards[&character].id;

        self.catalog
            .character(id)
            .map_or(&[][..], |def| def.tags.as_slice())
    }

    fn attachments(&self, character: CardGuid) -> &[CardGuid] {
        self.duel
            .character(character)
            .map_or(&[][..], |state| state.attachments.as_slice())
    }

    fn holds_card(&self, character: CardGuid, id: CardId) -> bool {
        self.attachments(character)
            .iter()
            .any(|card| self.duel.cards[card].id == id)
    }

    /// A card attached to the character carries one of these `GCGTagType` values.
    fn holds_tag(&self, character: CardGuid, values: &[u32]) -> bool {
        self.attachments(character).iter().any(|card| {
            self.card_tags(*card)
                .iter()
                .any(|tag| tag.wire().is_some_and(|value| values.contains(&value)))
        })
    }

    /// Official `SAME_WEAPON_TYPE_CHAR_COUNT`: living characters on its side sharing its weapon.
    fn same_weapon_count(&self, character: CardGuid) -> u32 {
        let tags = self.character_tags(character);
        let Some(weapon) = tags
            .iter()
            .find(|tag| WEAPON_TAGS.contains(&tag.0.as_str()))
        else {
            return 0;
        };
        let owner = self.duel.owner(character);
        let field = &self.duel.fields[owner.index()];
        let sharing = field
            .characters
            .iter()
            .filter(|other| self.alive(**other) && self.character_tags(**other).contains(weapon));

        u32::try_from(sharing.count()).unwrap_or(u32::MAX)
    }

    fn living_count(&self, side: Controller) -> u32 {
        let field = &self.duel.fields[side.index()];
        let living = field.characters.iter().filter(|other| self.alive(**other));

        u32::try_from(living.count()).unwrap_or(u32::MAX)
    }
}
