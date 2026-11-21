//! The exploration glue: explore points from chests and gathering, where the handbook's enemies are.

use std::cmp::Reverse;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::explore;
use open_shen_feature_exploration::investigation::{self, MonsterListing};
use open_shen_lua::GroupScript;
use open_shen_player_core::scene_progress::is_area_unlocked;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game::{
    GetInvestigationMonsterReq, GetInvestigationMonsterRsp, InvestigationMonster,
    InvestigationMonsterBasicInfo, InvestigationMonsterInfo, Vector,
};
use open_shen_resources::InvestigationMonsterRow;
use open_shen_types::{ConfigId, GroupId, MonsterId, SceneId, Uid, Vec3};
use open_shen_world_gadget::chest::ChestOpened;
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_group::api::{find_group, is_group_dead, member};
use open_shen_world_group::group::{Group, MemberKind};
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_group::vm::ScriptInputs;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::location::PlayerLocation;
use open_shen_world_scene::scene::scene_entity;

pub(super) fn register(r: &mut Registrar) {
    r.on_event(chest_opened);
    r.on_event(gathered);
    r.on_request(on_get_investigation_monster);
}

fn chest_opened(world: &mut World, event: &ChestOpened) {
    add_explore_points(world, event.uid, event.group_id, event.config_id);
}

fn gathered(world: &mut World, event: &Gathered) {
    add_explore_points(world, event.uid, event.group_id, event.config_id);
}

/// Official `Gadget::addExplorePoint`: the gadget row's `explore.exp`, in the owner's big world.
fn add_explore_points(world: &mut World, uid: Uid, group_id: GroupId, config_id: ConfigId) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let scene_id = WorldFacts::of(world, player).scene_id;
    let Some(group) = scene_entity(world, scene_id)
        .and_then(|scene| find_group(world, scene, group_id))
        .and_then(|group| world.get::<Group>(group))
    else {
        return;
    };
    if group.scene_kind != SceneKind::BigWorld || group.origin.is_pattern() {
        return;
    }
    let Some(gadget) = group
        .script
        .gadgets
        .iter()
        .find(|gadget| gadget.config_id == config_id)
    else {
        return;
    };
    let (Some(explore), Some(area_id)) = (&gadget.explore, gadget.area_id) else {
        return;
    };
    let points = explore.exp;
    let owner = world.resource::<WorldOwner>().uid;
    if let Some(owner) = world.resource::<PlayerIndex>().get(owner) {
        explore::add_points(world, owner, area_id, points);
    }
}

/// One place an enemy of the handbook stands.
#[derive(Clone, Debug, PartialEq)]
struct Candidate {
    scene_id: SceneId,
    group_id: GroupId,
    monster_id: MonsterId,
    pos: Vec3,
    level: u32,
    is_alive: bool,
    is_area_locked: bool,
}

/// Official `getStatusByInvestigationMonsterConfig`: alive, then unlocked, then here, then nearest.
fn best_first(candidates: &mut [Candidate], scene_id: SceneId, pos: Vec3) {
    candidates.sort_by(|a, b| {
        let key = |candidate: &Candidate| {
            (
                Reverse(candidate.is_alive),
                candidate.is_area_locked,
                candidate.scene_id != scene_id,
            )
        };
        let distance = |candidate: &Candidate| candidate.pos.distance_squared(pos);
        key(a)
            .cmp(&key(b))
            .then(distance(a).total_cmp(&distance(b)))
    });
}

fn vector(at: Vec3) -> Vector {
    Vector {
        x: at.x,
        y: at.y,
        z: at.z,
        ..Vector::default()
    }
}

/// Keep the path in sync with world-group's `cached_script`.
fn group_script(world: &World, scene_id: SceneId, group_id: GroupId) -> Option<Arc<GroupScript>> {
    let loaded = scene_entity(world, scene_id)
        .and_then(|scene| find_group(world, scene, group_id))
        .and_then(|group| world.get::<Group>(group))
        .map(|group| group.script.clone());
    if loaded.is_some() {
        return loaded;
    }
    let path = format!("Scene/{scene_id}/scene{scene_id}_group{group_id}.lua");
    world.get_resource::<ScriptInputs>()?.cache.group(&path)
}

/// An unloaded group's monster is alive unless the whole group is dead.
fn is_alive(world: &World, scene_id: SceneId, group_id: GroupId, config: ConfigId) -> bool {
    let Some(scene) = scene_entity(world, scene_id) else {
        return true;
    };
    match find_group(world, scene, group_id) {
        Some(group) => member(world, group, MemberKind::Monster, config).is_some(),
        None => !is_group_dead(world, scene, group_id),
    }
}

fn candidates(world: &World, player: Entity, row: &InvestigationMonsterRow) -> Vec<Candidate> {
    let scripts = world.resource::<SceneScripts>().0.clone();
    let mut found = Vec::new();
    for &group_id in &row.group_id_list {
        let Some((&scene_id, groups)) = scripts
            .iter()
            .find(|(_, groups)| groups.entries.contains_key(&group_id))
        else {
            continue;
        };
        let Some(script) = group_script(world, scene_id, group_id) else {
            continue;
        };
        let entry_area = groups.entries[&group_id].1.area;
        let monsters = script
            .monsters
            .iter()
            .filter(|monster| row.monster_id_list.contains(&monster.monster_id));
        for monster in monsters {
            let area = monster.area_id.or(entry_area);
            let is_area_locked =
                area.is_some_and(|area| !is_area_unlocked(world, player, scene_id, area));
            found.push(Candidate {
                scene_id,
                group_id,
                monster_id: monster.monster_id,
                pos: monster.pos,
                level: monster.level,
                is_alive: is_alive(world, scene_id, group_id, monster.config_id),
                is_area_locked,
            });
        }
    }

    found
}

fn info(candidate: &Candidate) -> InvestigationMonsterInfo {
    InvestigationMonsterInfo {
        is_alive: candidate.is_alive,
        level: candidate.level,
        pos: Some(vector(candidate.pos)),
        is_area_locked: candidate.is_area_locked,
        monster_basic_info: Some(InvestigationMonsterBasicInfo {
            group_id: candidate.group_id.0,
            scene_id: candidate.scene_id.0,
            monster_id: candidate.monster_id.0,
            ..InvestigationMonsterBasicInfo::default()
        }),
        ..InvestigationMonsterInfo::default()
    }
}

/// The 7.2 client reads only `investigation_monster_list`, so every candidate goes in, best first.
fn monster(world: &World, player: Entity, row: &InvestigationMonsterRow) -> InvestigationMonster {
    let mut found = candidates(world, player, row);
    let scene_id = WorldFacts::of(world, player).scene_id;
    let pos = world
        .get::<PlayerLocation>(player)
        .map_or(Vec3::default(), |location| location.pos);
    best_first(&mut found, scene_id, pos);

    let mut monster = InvestigationMonster {
        id: row.id,
        city_id: row.city_id,
        investigation_monster_list: found.iter().map(info).collect(),
        ..InvestigationMonster::default()
    };
    if let Some(best) = found.first() {
        monster.level = best.level;
        monster.is_alive = best.is_alive;
        monster.pos = Some(vector(best.pos));
        monster.is_area_locked = best.is_area_locked;
        monster.scene_id = best.scene_id.0;
        monster.group_id = best.group_id.0;
        monster.monster_id = best.monster_id.0;
    }
    monster
}

/// Official `onGetInvestigationMonsterReq`.
fn on_get_investigation_monster(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetInvestigationMonsterReq,
) -> GetInvestigationMonsterRsp {
    let data = world.resource::<GameData>().0.clone();
    let rows = data
        .exploration()
        .investigation_monsters
        .iter()
        .filter(|row| req.city_id_list.contains(&row.city_id));

    let mut monster_list = Vec::new();
    for row in rows {
        match investigation::monster_listing(world, ctx.player, row, req.is_for_mark) {
            MonsterListing::Hidden => {}
            MonsterListing::Locked(lock_state) => monster_list.push(InvestigationMonster {
                id: row.id,
                city_id: row.city_id,
                lock_state,
                ..InvestigationMonster::default()
            }),
            MonsterListing::Open => monster_list.push(monster(world, ctx.player, row)),
        }
    }

    GetInvestigationMonsterRsp {
        monster_list,
        is_for_mark: req.is_for_mark,
        ..GetInvestigationMonsterRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, scene: u32, is_alive: bool, is_area_locked: bool) -> Candidate {
        Candidate {
            scene_id: SceneId(scene),
            group_id: GroupId(1),
            monster_id: MonsterId(21010101),
            pos: Vec3 { x, y: 0.0, z: 0.0 },
            level: 1,
            is_alive,
            is_area_locked,
        }
    }

    fn order(mut candidates: Vec<Candidate>) -> Vec<f32> {
        best_first(&mut candidates, SceneId(3), Vec3::default());
        candidates.iter().map(|candidate| candidate.pos.x).collect()
    }

    #[test]
    fn a_live_enemy_beats_a_dead_one_wherever_it_stands() {
        let dead_here = at(1.0, 3, false, false);
        let alive_locked_away = at(900.0, 5, true, true);

        assert_eq!(order(vec![dead_here, alive_locked_away]), [900.0, 1.0]);
    }

    #[test]
    fn an_unlocked_area_then_this_scene_then_distance_break_ties() {
        let locked = at(1.0, 3, true, true);
        let elsewhere = at(2.0, 5, true, false);
        let far = at(30.0, 3, true, false);
        let near = at(20.0, 3, true, false);

        assert_eq!(
            order(vec![locked, elsewhere, far, near]),
            [20.0, 30.0, 2.0, 1.0]
        );
    }
}
