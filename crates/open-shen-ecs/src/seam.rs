//! Components both sides of the seam share; each has exactly one writer side.

use std::collections::BTreeMap;

use open_shen_proto::game::{OnlinePlayerInfo, SceneAvatarInfo};
use open_shen_types::{AbilityHash, AvatarId, FightProp, ItemId};

use crate::prelude::*;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerLevel(pub u32);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldLevel(pub u32);

/// The session's manifest version name from the gate ("v72"); empty when the gate named none.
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

    pub fn iter(&self) -> impl Iterator<Item = (PropSource, &PropMap)> {
        self.0.iter().map(|(source, props)| (*source, props))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AbilitySource {
    SkillDepot,
    Talent,
    EquipAffix,
    TeamResonance,
    Trial,
    Watcher,
}

/// Ability hashes only; talent `AddAbility` hashes are already expanded here by player-core.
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

/// World-combat drains and saves it; player-core fills a missing one on `Spawned`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamina {
    pub cur_persist: StaminaValue,
    pub cur_temporary: StaminaValue,
}

#[cfg(test)]
mod tests {
    use super::*;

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
