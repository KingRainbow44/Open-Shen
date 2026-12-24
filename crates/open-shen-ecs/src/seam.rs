//! Components both sides of the seam share.
//!
//! Each has exactly one writer side.

use std::collections::{BTreeMap, VecDeque};

use open_shen_proto::game::{OnlinePlayerInfo, SceneAvatarInfo};
use open_shen_types::{AbilityHash, AvatarId, FightProp, ItemId, SkillId, UnixMillis};

use crate::prelude::*;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerLevel(pub u32);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldLevel(pub u32);

/// Runtime only: the gate's KCP round trip from the last stamped ping.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerRtt(pub u32);

/// Runtime only: stamped at login, on a rebind and on any client packet.
///
/// None never times out.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastPing(pub UnixMillis);

/// Runtime only: held for reconnect with no session.
#[derive(Component, Clone, Copy, Debug)]
pub struct Disconnected;

/// The session's manifest version name from the gate ("v72").
///
/// Empty when the gate named none.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ProtocolVersion(pub String);

#[derive(Component, Clone, Debug, PartialEq)]
pub struct PlayerCard(pub OnlinePlayerInfo);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Avatar {
    pub avatar_id: AvatarId,
}

/// The player-owned fields of an avatar's appear info, 7.2 trace effect and weapon skin included.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct AvatarSceneInfo(pub SceneAvatarInfo);

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct ActiveTeam {
    pub avatars: Vec<Entity>,
    pub current: Entity,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Equipment {
    pub weapon: Option<Entity>,
    pub relics: [Option<Entity>; 5],
}

/// Reverse of `Equipment`, on the item.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquippedBy(pub Entity);

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct EquipSummary {
    pub item_id: ItemId,
    pub level: u32,
    pub promote_level: u32,
    pub refinement: u32,
    pub affixes: Vec<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PropSource {
    Base,    // player-core: level and promote curves
    Equip,   // player-core
    Talent,  // player-core
    Extra,   // player-core
    Team,    // player-core: resonance
    Ability, // world-ability
    Creator, // world-combat: a creator-property gadget's copy of its creator's ability layer
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropMap(pub Vec<(FightProp, f32)>);

#[derive(Component, Clone, Debug, Default)]
pub struct PropSources(BTreeMap<PropSource, PropMap>);

impl PropSources {
    /// Leaves `Changed<PropSources>` untouched when `props` equals what is already there.
    pub fn set(this: &mut Mut<Self>, source: PropSource, props: PropMap) {
        if this.0.get(&source) != Some(&props) {
            this.0.insert(source, props);
        }
    }

    pub fn get(&self, source: PropSource) -> Option<&PropMap> {
        self.0.get(&source)
    }

    /// The same sources with `source` standing in for its own, for a preview.
    pub fn with(mut self, source: PropSource, props: PropMap) -> Self {
        self.0.insert(source, props);
        self
    }

    pub fn iter(&self) -> impl Iterator<Item = (PropSource, &PropMap)> {
        self.0.iter().map(|(source, props)| (*source, props))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AbilitySource {
    SkillDepot,
    Talent,
    /// Another field avatar's team proud skills.
    TeamTalent,
    EquipAffix,
    TeamResonance,
    Trial,
    Watcher,
    /// An activity's team buff whose ability group the pack lacks, added as its one ability.
    ActivityBuff,
}

/// The ability hashes granted to an entity, by source.
///
/// Talent `AddAbility` hashes are already expanded here by player-core.
#[derive(Component, Clone, Debug, Default)]
pub struct GrantedAbilities(BTreeMap<AbilitySource, Vec<AbilityHash>>);

impl GrantedAbilities {
    /// Leaves `Changed<GrantedAbilities>` untouched when nothing differs.
    pub fn set(this: &mut Mut<Self>, source: AbilitySource, abilities: Vec<AbilityHash>) {
        if this.0.get(&source) != Some(&abilities) {
            this.0.insert(source, abilities);
        }
    }

    pub fn all(&self) -> impl Iterator<Item = AbilityHash> + '_ {
        self.0.values().flatten().copied()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GrantedTalent {
    pub open_config: String,
    pub params: Vec<f32>,
}

#[derive(Component, Clone, Debug, Default)]
pub struct GrantedTalents(BTreeMap<AbilitySource, Vec<GrantedTalent>>);

impl GrantedTalents {
    /// Leaves `Changed<GrantedTalents>` untouched when nothing differs.
    pub fn set(this: &mut Mut<Self>, source: AbilitySource, talents: Vec<GrantedTalent>) {
        if this.0.get(&source) != Some(&talents) {
            this.0.insert(source, talents);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (AbilitySource, &GrantedTalent)> + '_ {
        self.0
            .iter()
            .flat_map(|(source, talents)| talents.iter().map(move |talent| (*source, talent)))
    }
}

/// Hundredths of a stamina point, the unit of every `PROP_*_STAMINA` value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct StaminaValue(pub u32);

/// World-combat drains and saves it.
///
/// Player-core fills a missing one on `Spawned`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamina {
    pub cur_persist: StaminaValue,
    pub cur_temporary: StaminaValue,
}

/// The cooldown reads the player clock this far ahead.
const CD_CLOCK_LEAD_MS: u64 = 200;

/// One skill's queued charges: each use's full cooldown, the oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillCooldown {
    /// Player clock time the oldest queued charge started.
    pub start_ms: u64,
    pub full_cd_ms: VecDeque<u32>,
}

impl SkillCooldown {
    /// Drops each charge already over and moves the start past it.
    pub fn settle(&mut self, now_ms: u64) {
        let mut passed = self.elapsed_ms(now_ms);
        while let Some(&full) = self.full_cd_ms.front() {
            let full = u64::from(full);
            if full > passed {
                break;
            }

            passed -= full;
            self.start_ms += full;
            self.full_cd_ms.pop_front();
        }
    }

    /// Only true after a `settle` at the same `now_ms`.
    pub fn passed_ms(&self, now_ms: u64) -> u32 {
        if self.full_cd_ms.is_empty() {
            return 0;
        }
        u32::try_from(self.elapsed_ms(now_ms)).unwrap_or(u32::MAX)
    }

    /// The cooldown left at `now_ms`.
    pub fn left_ms(&self, now_ms: u64) -> u32 {
        let total: u64 = self.full_cd_ms.iter().copied().map(u64::from).sum();
        let left = total.saturating_sub(self.elapsed_ms(now_ms));

        u32::try_from(left).unwrap_or(u32::MAX)
    }

    fn elapsed_ms(&self, now_ms: u64) -> u64 {
        (now_ms + CD_CLOCK_LEAD_MS).saturating_sub(self.start_ms)
    }
}

/// World-ability queues and changes them.
///
/// Player-core saves them and lists them in `AvatarInfo`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillCooldowns(pub BTreeMap<SkillId, SkillCooldown>);

/// One equip affix's running cooldown: its start time and cd.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AffixCooldown {
    /// Player clock time the cooldown started.
    pub start_ms: u64,
    pub cd_ms: u32,
}

impl AffixCooldown {
    pub fn end_ms(&self) -> u64 {
        self.start_ms + u64::from(self.cd_ms)
    }
}

/// Equip affix id to its cooldown.
///
/// World-ability starts them, player-core saves them.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AffixCooldowns(pub BTreeMap<u32, AffixCooldown>);

#[cfg(test)]
mod tests {
    use super::*;

    fn cooldown(start_ms: u64, full_cd_ms: &[u32]) -> SkillCooldown {
        SkillCooldown {
            start_ms,
            full_cd_ms: full_cd_ms.iter().copied().collect(),
        }
    }

    #[test]
    fn a_settle_drops_each_charge_already_over_and_moves_the_start_past_it() {
        let mut cooling = cooldown(1_000, &[5_000, 5_000]);

        cooling.settle(5_700);
        assert_eq!(cooling, cooldown(1_000, &[5_000, 5_000]));
        assert_eq!(cooling.passed_ms(5_700), 4_900);

        cooling.settle(5_800);
        assert_eq!(cooling, cooldown(6_000, &[5_000]));
        assert_eq!(cooling.passed_ms(5_800), 0);
    }

    #[test]
    fn the_left_time_counts_every_queued_charge_from_the_clock_and_its_lead() {
        let cooling = cooldown(1_000, &[5_000, 3_000]);

        assert_eq!(cooling.left_ms(1_800), 7_000);
        assert_eq!(cooling.left_ms(20_000), 0);
        assert_eq!(cooldown(0, &[]).left_ms(1_000), 0);
    }

    fn props(value: f32) -> PropMap {
        PropMap(vec![(FightProp::default(), value)])
    }

    fn changed<C: Component>(world: &World, entity: Entity) -> bool {
        world.entity(entity).get_ref::<C>().unwrap().is_changed()
    }

    #[test]
    fn setting_an_equal_prop_map_does_not_mark_the_component_changed() {
        let mut world = World::new();
        let mut sources = PropSources::default();
        sources.0.insert(PropSource::Base, props(1.0));
        let avatar = world.spawn(sources).id();
        world.clear_trackers();

        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        PropSources::set(&mut sources, PropSource::Base, props(1.0));
        assert!(!changed::<PropSources>(&world, avatar));

        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        PropSources::set(&mut sources, PropSource::Equip, props(2.0));
        assert!(changed::<PropSources>(&world, avatar));
        let sources = world.get::<PropSources>(avatar).unwrap();
        assert_eq!(sources.get(PropSource::Equip), Some(&props(2.0)));
        let order: Vec<_> = sources.iter().map(|(source, _)| source).collect();
        assert_eq!(order, [PropSource::Base, PropSource::Equip]);
    }

    #[test]
    fn granted_abilities_list_every_source_and_skip_equal_writes() {
        let mut world = World::new();
        let avatar = world.spawn(GrantedAbilities::default()).id();
        let mut granted = world.get_mut::<GrantedAbilities>(avatar).unwrap();
        GrantedAbilities::set(&mut granted, AbilitySource::Talent, vec![AbilityHash(2)]);
        GrantedAbilities::set(
            &mut granted,
            AbilitySource::SkillDepot,
            vec![AbilityHash(1)],
        );
        world.clear_trackers();

        let mut granted = world.get_mut::<GrantedAbilities>(avatar).unwrap();
        GrantedAbilities::set(&mut granted, AbilitySource::Talent, vec![AbilityHash(2)]);
        assert!(!changed::<GrantedAbilities>(&world, avatar));
        let all: Vec<_> = world
            .get::<GrantedAbilities>(avatar)
            .unwrap()
            .all()
            .collect();
        assert_eq!(all, [AbilityHash(1), AbilityHash(2)]);
    }

    #[test]
    fn granted_talents_skip_equal_writes() {
        let mut world = World::new();
        let avatar = world.spawn(GrantedTalents::default()).id();
        let talent = GrantedTalent {
            open_config: "Talent_Open".to_owned(),
            params: vec![0.5],
        };

        let mut granted = world.get_mut::<GrantedTalents>(avatar).unwrap();
        GrantedTalents::set(&mut granted, AbilitySource::Talent, vec![talent.clone()]);
        world.clear_trackers();

        let mut granted = world.get_mut::<GrantedTalents>(avatar).unwrap();
        GrantedTalents::set(&mut granted, AbilitySource::Talent, vec![talent.clone()]);
        assert!(!changed::<GrantedTalents>(&world, avatar));
        let all: Vec<_> = world
            .get::<GrantedTalents>(avatar)
            .unwrap()
            .iter()
            .collect();
        assert_eq!(all, [(AbilitySource::Talent, &talent)]);
    }
}
