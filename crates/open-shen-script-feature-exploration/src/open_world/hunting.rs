use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::open_world::hunting::{self, ClueSpawn, ClueSpawnKind};
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_lua::{GadgetScript, MonsterScript};
use open_shen_proto::game::{MonsterBornType, VisionType};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, GadgetId, MonsterId, Uid, Vec3};
use open_shen_world_group::group::Group;
use open_shen_world_group::spawn::{SpawnSource, spawn_member_with_values};
use open_shen_world_scene::aoi::{Visibility, set_visibility};
use open_shen_world_scene::entity::VisionContext;
use tracing::warn;

use crate::owner::scene_owner;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "RefreshHuntingClueGroup", refresh_clue_group)?;
    bind(
        lua,
        lib,
        "GetHuntingMonsterExtraSuiteIndexVec",
        extra_suite_indexes,
    )
}

/// Spawns the chase's clues: 0 with no chase begun, -1 off the chase's loaded group.
///
/// A failed spawn is skipped.
fn refresh_clue_group(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let owner = scene_owner(cx)?;
    let Some(held) = cx.world.get::<Group>(group) else {
        return Err(ScriptError::NoGroup(cx.frame.group_id));
    };

    let points = held.script.points.clone();
    let ids: Vec<ConfigId> = points.iter().map(|point| point.config_id).collect();
    let spawns =
        hunting::clue_spawns(cx.world, owner, cx.frame.group_id, &ids).map_err(|refusal| {
            ScriptError::BadArgument {
                name: "context",
                message: format!("group {} spawns no clues: {refusal:?}", cx.frame.group_id),
            }
        })?;

    for spawn in spawns.unwrap_or_default() {
        let Some(point) = points.iter().find(|point| point.config_id == spawn.point) else {
            continue;
        };
        spawn_clue(
            cx.world,
            group,
            cx.frame.owner_uid,
            &spawn,
            point.pos,
            point.rot,
        )?;
    }

    Ok(0)
}

/// Spawns one clue.
///
/// A failed spawn only logs, and a missing gather row is the error.
fn spawn_clue(
    world: &mut World,
    group: Entity,
    owner: Uid,
    spawn: &ClueSpawn,
    pos: Vec3,
    rot: Vec3,
) -> Result<(), ScriptError> {
    let values = Default::default();
    match &spawn.kind {
        ClueSpawnKind::Monster { monster_id, level, affixes, pose, level_route_id } => {
            let script = clue_monster_script(
                spawn.config_id,
                *monster_id,
                *level,
                *pose,
                affixes,
                pos,
                rot,
            );
            let source = SpawnSource::ScriptMonster {
                script: &script,
                born: MonsterBornType::NONE,
                level_route_id: *level_route_id,
            };

            if let Err(error) = spawn_member_with_values(world, group, *level, source, &values) {
                warn!("clue monster {} not spawned: {error}", spawn.config_id);
            }
        }
        ClueSpawnKind::Gather { gather_id } => {
            let data = world.resource::<GameData>().0.clone();
            let row = data.gadget().gathers.get(*gather_id);
            let gadget_id = row
                .map(|row| row.gadget_id)
                .ok_or(ScriptError::BadArgument {
                    name: "context",
                    message: format!("clue gather {gather_id} has no gather row"),
                })?;

            let script = gather_script(spawn.config_id, gadget_id, *gather_id, pos, rot);
            let source = SpawnSource::Gadget(&script);
            match spawn_member_with_values(world, group, 1, source, &values) {
                Ok(gadget) => show_only_to(world, gadget, owner),
                Err(error) => warn!("clue gather {} not spawned: {error}", spawn.config_id),
            }
        }
    }

    Ok(())
}

/// A clue monster at the point.
///
/// Its level and pose come from the bounty row.
fn clue_monster_script(
    config_id: ConfigId,
    monster_id: MonsterId,
    level: u32,
    pose: u32,
    affixes: &[u32],
    pos: Vec3,
    rot: Vec3,
) -> MonsterScript {
    MonsterScript {
        config_id,
        monster_id,
        pos,
        rot,
        level,
        area_id: None,
        room: 0,
        drop_id: None,
        drop_tag: None,
        pose_id: (pose != 0).then_some(pose),
        affix: affixes.to_vec(),
        is_oneoff: false,
        persistent: false,
        disable_wander: false,
        is_elite: false,
        is_light_config: false,
        title_id: None,
        special_name_id: None,
        ai_config_id: None,
        vision_level: None,
        tag: 0,
        kill_score: 0,
        guest_ban_drop: 0,
        ban_excel_drop: false,
        climate_area_id: 0,
        server_global_values: BTreeMap::new(),
        mark_flag: 0,
    }
}

/// Shows the gather to its owner only.
///
/// Others in co-op see it appear, then miss.
fn show_only_to(world: &mut World, gadget: Entity, uid: Uid) {
    let Some(&Visibility::Range(level)) = world.get::<Visibility>(gadget) else {
        return;
    };
    let miss = VisionContext { kind: VisionType::MISS, param: 0 };
    set_visibility(world, gadget, Visibility::OwnerOnly { uid, level }, miss);
}

/// A level 1 gadget of the gather row's gadget id at the point.
fn gather_script(
    config_id: ConfigId,
    gadget_id: GadgetId,
    gather_id: u32,
    pos: Vec3,
    rot: Vec3,
) -> GadgetScript {
    GadgetScript {
        config_id,
        gadget_id,
        pos,
        rot,
        level: 1,
        state: None,
        area_id: None,
        room: 0,
        drop_tag: None,
        drop_id: None,
        chest_drop_id: None,
        drop_count: None,
        boss_chest: None,
        is_blossom_chest: false,
        route_id: None,
        start_route: true,
        flow_platform: None,
        point_type: Some(gather_id),
        interact_id: None,
        owner: None,
        explore: None,
        is_oneoff: false,
        persistent: false,
        showcutscene: false,
        autopick: false,
        is_use_point_array: false,
        mark_flag: None,
        draft_id: None,
        offering_id: 0,
        vision_level: None,
        is_enable_interact: true,
        talk_state: 0,
        worktop_config: None,
        arguments: Vec::new(),
        is_guest_can_operate: false,
        fishing_id: None,
        fishing_areas: Vec::new(),
        guest_ban_drop: 0,
        crucible_config: None,
        server_global_values: BTreeMap::new(),
    }
}

fn extra_suite_indexes(cx: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
    let owner = scene_owner(cx)?;
    Ok(hunting::extra_suites(cx.world, owner, cx.frame.group_id))
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ConfigId, MonsterId, Vec3};
    use open_shen_world_gadget::gather::Gather;
    use open_shen_world_gadget::monster::Monster;
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_scene::aoi::Visibility;
    use open_shen_world_scene::entity::Transform;

    use crate::testing::{
        BOUNTY, BOUNTY_MONSTER, BROKEN_GROUP, CAMP_GROUP, CLUE_AFFIX, CLUE_MONSTER, CLUE_POINTS,
        FINAL_GROUP, GATHER_GROUP, GATHER_ID, GATHER_POINT, Harness, OTHER_CLUE_MONSTERS, OWNER,
        UNBROKEN_CLUE_MONSTER,
    };

    #[test]
    fn refresh_hunting_clue_group_is_0_without_a_begun_chase_and_minus_one_on_another_group() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.RefreshHuntingClueGroup(context))");
        assert_eq!(harness.call(), ["0"]);

        harness.put_hunt(GATHER_GROUP);
        assert_eq!(harness.call(), ["-1"]);
        let group = harness.group(CAMP_GROUP);
        assert!(harness.members(group, MemberKind::Monster).is_empty());
    }

    #[test]
    fn refresh_hunting_clue_group_spawns_the_clue_monsters_on_the_group_points() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.RefreshHuntingClueGroup(context))");
        harness.put_hunt(CAMP_GROUP);

        assert_eq!(harness.call(), ["0"]);
        let group = harness.group(CAMP_GROUP);
        let spawned = harness.members(group, MemberKind::Monster);
        assert_eq!(spawned.len(), 2);
        let monster = harness.member(group, MemberKind::Monster, CLUE_MONSTER);
        assert_eq!(
            harness.world.get::<Transform>(monster).unwrap().pos,
            CLUE_POINTS[0]
        );
        let state = harness.world.get::<Monster>(monster).unwrap();
        assert_eq!(state.affixes, [CLUE_AFFIX]);

        let other = spawned
            .into_iter()
            .find(|(config, _)| OTHER_CLUE_MONSTERS.contains(&config.0))
            .unwrap()
            .1;
        assert_eq!(
            harness.world.get::<Transform>(other).unwrap().pos,
            CLUE_POINTS[1]
        );
        assert!(
            harness
                .world
                .get::<Monster>(other)
                .unwrap()
                .affixes
                .is_empty()
        );
    }

    #[test]
    fn refresh_hunting_clue_group_spawns_the_clue_gather() {
        let mut harness = Harness::new("");
        harness.put_hunt(GATHER_GROUP);

        assert_eq!(
            harness.call_on(GATHER_GROUP, "RefreshHuntingClueGroup"),
            ["0"]
        );
        let group = harness.group(GATHER_GROUP);
        let spawned = harness.members(group, MemberKind::Gadget);
        assert_eq!(spawned.len(), 1);
        let gadget = spawned[0].1;
        assert_eq!(
            harness.world.get::<Gather>(gadget).unwrap().point_type,
            GATHER_ID
        );
        let pos: Vec3 = GATHER_POINT;
        assert_eq!(harness.world.get::<Transform>(gadget).unwrap().pos, pos);
        let seen = harness.world.get::<Visibility>(gadget);
        assert!(matches!(
            seen,
            Some(Visibility::OwnerOnly { uid: OWNER, .. })
        ));
    }

    #[test]
    fn refresh_hunting_clue_group_spawns_past_a_failed_spawn_and_answers_0() {
        let mut harness = Harness::new("");
        harness.put_hunt(BROKEN_GROUP);

        assert_eq!(
            harness.call_on(BROKEN_GROUP, "RefreshHuntingClueGroup"),
            ["0"]
        );
        let group = harness.group(BROKEN_GROUP);
        let spawned = harness.members(group, MemberKind::Monster);
        let configs: Vec<ConfigId> = spawned.iter().map(|(config, _)| *config).collect();
        assert_eq!(configs, [ConfigId(UNBROKEN_CLUE_MONSTER)]);
        let monster = spawned[0].1;
        assert_eq!(
            harness.world.get::<Transform>(monster).unwrap().pos,
            CLUE_POINTS[1]
        );
    }

    #[test]
    fn get_hunting_monster_extra_suite_index_vec_lists_the_bounty_suites_on_the_final_group() {
        let mut harness = Harness::new("");
        assert_eq!(
            harness.call_on(FINAL_GROUP, "GetHuntingMonsterExtraSuiteIndexVec"),
            ["0"]
        );

        harness.put_hunt(FINAL_GROUP);
        assert_eq!(
            harness.call_on(FINAL_GROUP, "GetHuntingMonsterExtraSuiteIndexVec"),
            ["2", "2", "3"]
        );
        assert_eq!(
            harness.call_on(FINAL_GROUP, "RefreshHuntingClueGroup"),
            ["0"]
        );
        let group = harness.group(FINAL_GROUP);
        let bounty = harness.member(group, MemberKind::Monster, BOUNTY);
        let state = harness.world.get::<Monster>(bounty).unwrap();
        assert_eq!(state.monster_id, MonsterId(BOUNTY_MONSTER));
    }
}
