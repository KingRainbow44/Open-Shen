//! Official `getPlayCardTarget`: which character or summon the NPC plays a card on.

use std::cmp::Ordering;

use open_shen_resources::{
    GcgCardType, GcgChooseCamp, GcgChooseCond, GcgChooseCondType, GcgChooseSortType,
};

use super::{PhaseKind, Tick};
use crate::catalog::{CardCatalog, ChooseConfig, ChooseSort};
use crate::ids::{CardGuid, CardId, Controller, TokenKey};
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

/// Official `CharacterCardSortInfo` (HP) and `SummonCardSortInfo` (the shown token).
struct Candidate {
    card: CardGuid,
    value: u32,
    /// Counts down from the zone size in zone order, as official `stage_order`.
    order: usize,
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
            let target = match config.kind {
                GcgCardType::Character => self.character_target(config, side, id, &targets),
                GcgCardType::Summon => self.summon_target(config, side, &targets),
                _ => None,
            };
            targets.push(target?);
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
                card: *character,
                value: self.duel.character(*character).map_or(0, |state| state.hp),
                order: stage_order,
            });
            stage_order = stage_order.saturating_sub(1);
        }

        // Official `std::sort` on at most four characters runs an insertion sort, which is stable.
        candidates.sort_by(|left, right| self.compare(&config.sorts, false, left, right));
        candidates.first().map(|first| first.card)
    }

    /// Official `getPlayCardSummonTarget`: the first summon past filter and sort.
    fn summon_target(
        &self,
        config: &ChooseConfig,
        side: Controller,
        taken: &[CardGuid],
    ) -> Option<CardGuid> {
        let summons = &self.duel.fields[side.index()].summons;
        let mut order = summons.len();
        let mut candidates = Vec::new();
        for summon in summons {
            if taken.contains(summon) || !self.meets_filter(config, *summon) {
                continue;
            }

            let attend_order = order;
            order = order.saturating_sub(1);

            let Some(def) = self.catalog.card(self.duel.cards[summon].id) else {
                continue;
            };
            let value = def
                .token_to_show
                .map_or(0, |token| self.token(*summon, token));
            candidates.push(Candidate {
                card: *summon,
                value,
                order: attend_order,
            });
        }

        // Official `std::sort` on at most four summons runs an insertion sort, which is stable.
        candidates.sort_by(|left, right| self.compare(&config.sorts, true, left, right));
        candidates.first().map(|first| first.card)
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

    /// Official `checkMeetFilter`: every tag on the card and every condition held.
    fn meets_filter(&self, config: &ChooseConfig, card: CardGuid) -> bool {
        let tags = self.tags_of(card);

        config.tags.iter().all(|tag| tags.contains(tag))
            && config.conds.iter().all(|cond| self.cond_holds(cond, card))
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

    /// Official `CharacterCardInfoComparer`, else `SummonCardInfoComparer`: first telling sort wins.
    fn compare(
        &self,
        sorts: &[ChooseSort],
        summons: bool,
        left: &Candidate,
        right: &Candidate,
    ) -> Ordering {
        for sort in sorts {
            let ordering = match (sort.kind, summons, &sort.tag) {
                (GcgChooseSortType::CharacterOrder, false, _)
                | (GcgChooseSortType::CreateOrder, true, _) => left.order.cmp(&right.order),
                (GcgChooseSortType::Hp, false, _) | (GcgChooseSortType::TokenToShow, true, _) => {
                    left.value.cmp(&right.value)
                }
                (GcgChooseSortType::HasTag, _, Some(tag)) => {
                    let has = |candidate: &Candidate| self.tags_of(candidate.card).contains(tag);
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

    /// A character's tags, else the card's own, as official `GCGCard::isHasTag` reads either.
    fn tags_of(&self, card: CardGuid) -> &[CardTag] {
        match self.duel.character(card) {
            Some(_) => self.character_tags(card),
            None => self.card_tags(card),
        }
    }

    /// A negative count reads 0, as official's unsigned `getToken`.
    fn token(&self, card: CardGuid, token: TokenKey) -> u32 {
        let held = self.duel.cards[&card].tokens.get(&token).copied();

        held.and_then(|value| u32::try_from(value).ok())
            .unwrap_or(0)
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
