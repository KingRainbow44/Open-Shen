//! Official `Monster::dropChangeHp`: the excel `hpDrops` fall as a monster's HP crosses them.

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{ActionReasonType, GadgetBornType};
use open_shen_resources::HpDrop;
use open_shen_types::{DropId, ItemLimitType, MonsterId, Uid};
use open_shen_world_combat::HpRatioChanged;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::ids::InScene;

use crate::death::ScriptDeath;
use crate::guest_ban::{GuestBanDrop, drop_players};
use crate::monster::death::drop_owners;
use crate::monster::summon::BanAllDrop;
use crate::monster::{BanExcelDrop, Monster};
use crate::trifle::{DropOrigin, drop_origin};

/// Percent of max HP at full health, official's starting `dropped_hp_percent_`.
const FULL: f32 = 100.0;

/// `SPECIFIC_MONSTER_HP_CHANGE` fires when `percent / BAND` changes.
const BAND: u32 = 10;

/// Official `dropped_hp_percent_`: the lowest percent dropped so far; absent means 100.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct DroppedHpPercent(pub f32);

/// One HP drop, rolled once for each owner by the seam.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterHpDropped {
    /// `owner` is the first of `owners`; the route lands a copy for each.
    pub origin: DropOrigin,
    pub monster_id: MonsterId,
    pub drop: DropId,
    /// The engaged players, else the world owner; with the script's ban, the world owner only.
    pub owners: Vec<Uid>,
}

impl Event for MonsterHpDropped {}

/// World-combat's `HpRatioChanged`; a script kill raised its killing change's event at the kill.
pub(crate) fn on_hp_percent_changed(world: &mut World, changed: &HpRatioChanged) {
    let killed = changed.cur_hp <= 0.0;
    if killed && world.get::<ScriptDeath>(changed.entity).is_some() {
        return;
    }
    let hp = (changed.old_hp, changed.cur_hp, changed.max_hp);
    raise_hp_change(world, changed.entity, hp);
}

/// Official `Monster::onChangeHp` on `(old, cur, max)` HP: `SPECIFIC_MONSTER_HP_CHANGE` per ten.
pub(crate) fn raise_hp_change(
    world: &mut World,
    monster: Entity,
    (old_hp, cur_hp, max_hp): (f32, f32, f32),
) {
    let (Some(state), Some(from)) = (
        world.get::<Monster>(monster),
        world.get::<FromGroup>(monster).copied(),
    ) else {
        return;
    };
    if max_hp < f32::EPSILON {
        return;
    }
    let kind = state.kind.code();
    let old = percent(old_hp, max_hp) as u32;
    let new = percent(cur_hp, max_hp) as u32;
    if old / BAND == new / BAND {
        return;
    }

    let evt = ScriptEvent {
        param1: from.config_id.0.into(),
        param2: old.into(),
        param3: new.into(),
        param4: kind.into(),
        source_eid: world.get::<InScene>(monster).map(|in_scene| in_scene.id),
        source_name: from.config_id.0.to_string(),
        ..ScriptEvent::default()
    };
    let target = GroupTarget::Group(from.group);
    raise(
        world,
        GroupEvent::new(EventType::SpecificMonsterHpChange, target, evt),
    );
}

/// Official `hp * 100 / max` in f32, which `onChangeHp` truncates and `dropChangeHp` keeps.
fn percent(hp: f32, max_hp: f32) -> f32 {
    hp * FULL / max_hp
}

/// World-combat's `HpRatioChanged` subscriber.
pub(crate) fn on_hp_ratio_changed(world: &mut World, changed: &HpRatioChanged) {
    if changed.ban_hp_percentage_drop {
        return;
    }
    let monster = changed.entity;
    let Some(monster_id) = world.get::<Monster>(monster).map(|state| state.monster_id) else {
        return;
    };
    if world.get::<BanAllDrop>(monster).is_some() || world.get::<BanExcelDrop>(monster).is_some() {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.monster().monsters.get(monster_id) else {
        return;
    };
    if changed.max_hp < f32::EPSILON {
        return;
    }
    let dropped = world
        .get::<DroppedHpPercent>(monster)
        .map_or(FULL, |dropped| dropped.0);
    let hp = percent(changed.cur_hp, changed.max_hp);
    let (drops, lowest) = crossed(&row.hp_drops, dropped, hp);
    if drops.is_empty() {
        return;
    }
    world.entity_mut(monster).insert(DroppedHpPercent(lowest));

    let owners = drop_owners(world, monster, None);
    let owners = drop_players(world, monster, GuestBanDrop::MONSTER_DROP_HP, owners);
    if owners.is_empty() {
        return;
    }
    let reason = ActionReasonType::MONSTER_CHANGE_HP;
    let Some(mut origin) = drop_origin(world, monster, owners[0], reason) else {
        return;
    };
    // Official drops on HP before the death, but our killing hit is Dead by the time we run.
    origin.born = GadgetBornType::MONSTER_HIT;
    origin.item_limit = ItemLimitType::MONSTER_EXCEL_DROP;

    for drop in drops {
        let dropped = MonsterHpDropped {
            origin,
            monster_id,
            drop,
            owners: owners.clone(),
        };
        emit(world, dropped);
    }
}

/// The drops at or above `hp` and below `dropped`, highest first, and the new `dropped`.
fn crossed(drops: &[HpDrop], dropped: f32, hp: f32) -> (Vec<DropId>, f32) {
    if hp >= dropped {
        return (Vec::new(), dropped);
    }
    let mut by_percent: Vec<&HpDrop> = drops.iter().collect();
    by_percent.sort_by(|a, b| b.hp_percent.total_cmp(&a.hp_percent));

    let mut fired = Vec::new();
    let mut lowest = dropped;
    for drop in by_percent {
        if hp > drop.hp_percent {
            break;
        }
        if drop.hp_percent < lowest {
            lowest = drop.hp_percent;
            fired.push(drop.drop_id);
        }
    }

    (fired, lowest)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{
        AttackResult, CombatInvocationsNotify, CombatInvokeEntry, EvtBeingHitInfo, ForwardType,
        GadgetBornType,
    };
    use std::collections::BTreeSet;

    use open_shen_types::Vec3;
    use open_shen_world_scene::team::current_avatar;

    use super::*;
    use crate::monster::alert::MonsterAlert;
    use crate::testing::{GUEST, Harness, OWNER, SLIME, SLIME_HP_DROPS};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn drop(id: u32, hp_percent: f32) -> HpDrop {
        HpDrop {
            drop_id: DropId(id),
            hp_percent,
        }
    }

    #[test]
    fn each_hp_threshold_drops_once() {
        let drops = [drop(75, 75.0), drop(50, 50.0), drop(25, 25.0)];

        assert_eq!(crossed(&drops, 100.0, 80.0), (vec![], 100.0));
        assert_eq!(crossed(&drops, 100.0, 75.0), (vec![DropId(75)], 75.0));
        assert_eq!(crossed(&drops, 75.0, 70.0), (vec![], 75.0));
        assert_eq!(
            crossed(&drops, 75.0, 10.0),
            (vec![DropId(50), DropId(25)], 25.0)
        );
        assert_eq!(crossed(&drops, 25.0, 0.0), (vec![], 25.0));

        let unsorted = [drop(25, 25.0), drop(75, 75.0)];
        assert_eq!(
            crossed(&unsorted, 100.0, 0.0),
            (vec![DropId(75), DropId(25)], 25.0)
        );
    }

    fn hit(harness: &mut Harness, monster: Entity, damage: f32) {
        hits(harness, monster, &[damage]);
    }

    /// One `CombatInvocationsNotify` with a hit for each of `damages`.
    fn hits(harness: &mut Harness, monster: Entity, damages: &[f32]) {
        let player = harness.player(OWNER);
        let avatar = current_avatar(&harness.world, player).unwrap();
        let (attacker_id, defense_id) = (
            harness.entity_id(avatar).raw(),
            harness.entity_id(monster).raw(),
        );
        let entry = |damage| CombatInvokeEntry {
            combat_data: CombatData::EvtBeingHit(EvtBeingHitInfo {
                attack_result: Some(AttackResult {
                    attacker_id,
                    defense_id,
                    damage,
                    ..AttackResult::default()
                }),
                ..EvtBeingHitInfo::default()
            }),
            forward_type: ForwardType::TO_ALL,
            ..CombatInvokeEntry::default()
        };

        let hits = CombatInvocationsNotify {
            invoke_list: damages.iter().copied().map(entry).collect(),
            ..CombatInvocationsNotify::default()
        };
        harness.notify(OWNER, hits);
    }

    #[test]
    fn a_monster_banned_from_drops_drops_nothing_as_its_hp_falls() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {SLIME}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        harness.give_hp(monster, 100.0);
        harness.world.entity_mut(monster).insert(BanAllDrop);

        hits(&mut harness, monster, &[30.0, 30.0]);

        assert!(harness.events::<MonsterHpDropped>().is_empty());
    }

    #[test]
    fn a_ban_excel_drop_monster_drops_nothing_as_its_hp_falls() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {SLIME}, ban_excel_drop = true, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        harness.give_hp(monster, 100.0);

        hits(&mut harness, monster, &[30.0, 30.0]);

        assert!(harness.events::<MonsterHpDropped>().is_empty());
    }

    #[test]
    fn hits_past_each_threshold_drop_it_for_the_attacker_from_the_living_monster() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {SLIME}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        harness.give_hp(monster, 100.0);
        let id = harness.entity_id(monster);

        hit(&mut harness, monster, 20.0);
        assert!(harness.events::<MonsterHpDropped>().is_empty());
        hit(&mut harness, monster, 10.0);
        hit(&mut harness, monster, 10.0);

        let dropped = harness.events::<MonsterHpDropped>();
        let drops: Vec<DropId> = dropped.iter().map(|hp| hp.drop).collect();
        assert_eq!(drops, [SLIME_HP_DROPS[0]]);
        let origin = dropped[0].origin;
        assert_eq!((origin.source, origin.pos), (id, AT));
        assert_eq!(origin.born, GadgetBornType::MONSTER_HIT);
        assert_eq!(origin.item_limit, ItemLimitType::MONSTER_EXCEL_DROP);
        assert_eq!(
            (dropped[0].monster_id, dropped[0].owners.as_slice()),
            (SLIME, &[OWNER][..])
        );
        assert_eq!(
            harness.world.get::<DroppedHpPercent>(monster),
            Some(&DroppedHpPercent(75.0))
        );

        hit(&mut harness, monster, 60.0);
        let dropped = harness.events::<MonsterHpDropped>();
        let drops: Vec<DropId> = dropped.iter().map(|hp| hp.drop).collect();
        assert_eq!(drops, SLIME_HP_DROPS);
        assert!(
            dropped
                .iter()
                .all(|hp| hp.origin.born == GadgetBornType::MONSTER_HIT)
        );
    }

    #[test]
    fn specific_monster_hp_change_fires_on_each_ten_percent_band() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {SLIME}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"hp\", \
               event = EventType.EVENT_SPECIFIC_MONSTER_HP_CHANGE, source = \"1\", \
               action = \"action_hp\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"hp\" }}, rand_weight = 100 }} }}\n\
             function action_hp(context, evt) \
               Record(context, \"hp \" .. evt.param1 .. \" \" .. evt.param2 .. \" \" .. evt.param3 \
                 .. \" \" .. evt.param4) end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        harness.give_hp(monster, 100.0);
        harness.log();

        hit(&mut harness, monster, 5.0);
        hit(&mut harness, monster, 3.0);
        hit(&mut harness, monster, 2.0);
        hit(&mut harness, monster, 1.0);
        hit(&mut harness, monster, 89.0);

        assert_eq!(
            harness.log(),
            ["7 hp 1 100 95 1", "7 hp 1 90 89 1", "7 hp 1 89 0 1"]
        );
    }

    #[test]
    fn hits_batched_in_one_notify_each_raise_their_own_hp_change() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {SLIME}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"hp\", \
               event = EventType.EVENT_SPECIFIC_MONSTER_HP_CHANGE, source = \"1\", \
               action = \"action_hp\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"hp\" }}, rand_weight = 100 }} }}\n\
             function action_hp(context, evt) \
               Record(context, \"hp \" .. evt.param2 .. \" \" .. evt.param3) end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        harness.give_hp(monster, 100.0);
        harness.log();

        hits(&mut harness, monster, &[15.0, 10.0, 6.0]);

        assert_eq!(harness.log(), ["7 hp 100 85", "7 hp 85 75", "7 hp 75 69"]);
    }

    #[test]
    fn a_band_edge_percent_truncates_as_official() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {SLIME}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"hp\", \
               event = EventType.EVENT_SPECIFIC_MONSTER_HP_CHANGE, source = \"1\", \
               action = \"action_hp\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"hp\" }}, rand_weight = 100 }} }}\n\
             function action_hp(context, evt) \
               Record(context, \"hp \" .. evt.param2 .. \" \" .. evt.param3) end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        harness.log();
        let below_900 = f32::from_bits(900.0_f32.to_bits() - 1);

        for (old_hp, cur_hp) in [(1000.0, 905.0), (905.0, below_900)] {
            let changed = HpRatioChanged {
                entity: monster,
                ratio: cur_hp / 1000.0,
                old_hp,
                cur_hp,
                max_hp: 1000.0,
                ban_hp_percentage_drop: false,
            };
            emit(&mut harness.world, changed);
            harness.settle();
        }

        assert_eq!(harness.log(), ["7 hp 100 90", "7 hp 90 89"]);
    }

    #[test]
    fn a_guest_banned_hp_drop_goes_to_the_world_owner_even_when_only_the_guest_is_engaged() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {SLIME}, guest_ban_drop = 16, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let owner_avatar = harness.enter(OWNER, scene, AT);
        harness.add_guest();
        let guest_avatar = harness.enter(GUEST, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        harness.give_hp(monster, 100.0);
        let both = MonsterAlert(BTreeSet::from([owner_avatar, guest_avatar]));
        harness.world.entity_mut(monster).insert(both);

        hit(&mut harness, monster, 30.0);
        let guest_only = MonsterAlert(BTreeSet::from([guest_avatar]));
        harness.world.entity_mut(monster).insert(guest_only);
        hit(&mut harness, monster, 30.0);

        let owners: Vec<Vec<Uid>> = harness
            .events::<MonsterHpDropped>()
            .into_iter()
            .map(|dropped| dropped.owners)
            .collect();
        assert_eq!(owners, [[OWNER], [OWNER]]);
        assert_eq!(
            harness.world.get::<DroppedHpPercent>(monster),
            Some(&DroppedHpPercent(50.0))
        );
    }
}
