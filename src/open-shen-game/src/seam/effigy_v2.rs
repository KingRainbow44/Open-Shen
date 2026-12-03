//! With world-play and feature-activity, official `EffigyChallengeV2Gallery` on 062's context.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::effigy_v2::room_finished;
use open_shen_proto::game::{
    SceneGalleryEffigyChallengeV2Info, SceneGalleryInfo, scene_gallery_info,
};
use open_shen_resources::EffigyTables;
use open_shen_types::{DungeonId, Retcode, Uid};
use open_shen_world_ability::values::set_server_global_value;
use open_shen_world_ability::{
    GroupTarget, attach_ability_groups, detach_ability_groups, with_group_source,
};
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_play::gallery::{mark_info, recipients};
use open_shen_world_play::{
    Gallery, GalleryKind, GalleryKindDef, GalleryStage, SceneGalleries, ScoreUpdate, StopReason,
    register_gallery_kind,
};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::team::entities::team_entity;
use tracing::debug;

const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::EffigyChallengeV2,
    init,
    can_start: None,
    on_start: Some(on_start),
    on_stop: Some(on_stop),
    on_player_enter: Some(on_player_enter),
    fill_info: Some(fill_info),
    settle_detail: None,
    update_score: Some(update_score),
    on_avatar_died: None,
};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        register_gallery_kind(world, DEF);
        // Ahead of world-play's hook, which despawns the galleries.
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.despawning.insert(0, on_scene_despawning);
    });
    r.on_event(on_left_scene);
}

/// Official `EffigyChallengeV2Gallery`'s fields, on the gallery from `init`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct EffigyV2Gallery {
    difficulty: u32,
    host: Uid,
    skill_no: u32,
    t_use_time_limit: u32,
    t_remain_use_time: u32,
    killed_monster_cnt: u32,
    total_target_kill_cnt: u32,
    boss_violent_level: u32,
}

impl EffigyV2Gallery {
    /// Official `updatePlayerScore` past its stage check.
    fn update(&mut self, update: &ScoreUpdate, host_in_scene: bool) {
        let number = |key| {
            update
                .numbers
                .get(key)
                .and_then(|&value| u32::try_from(value).ok())
        };
        if let Some(target) = number("total_kill_cnt").filter(|&target| target != 0) {
            self.total_target_kill_cnt = target;
        }
        // Official counts one kill per call, whatever the count says.
        if number("kill_monster_cnt").is_some_and(|kills| kills != 0) {
            self.killed_monster_cnt = self.killed_monster_cnt.saturating_add(1);
        }
        if let Some(level) = number("violent_level") {
            self.boss_violent_level = level;
        }
        if host_in_scene && let Some(remain) = number("t_remain_use_time") {
            self.t_remain_use_time = remain;
        }
    }

    /// Official `toClient`'s oneof.
    fn info(&self, start_s: u32, highest_difficulty: u32) -> SceneGalleryEffigyChallengeV2Info {
        let highest = self.difficulty == highest_difficulty;
        SceneGalleryEffigyChallengeV2Info {
            scene_start_time: if highest { start_s } else { 0 },
            total_target_kill_cnt: self.total_target_kill_cnt,
            boss_violent_level: self.boss_violent_level,
            t_remain_use_time: self.t_remain_use_time,
            killed_monster_cnt: self.killed_monster_cnt,
            ..SceneGalleryEffigyChallengeV2Info::default()
        }
    }
}

/// Official `onStart`'s reads; `None` where official logs and returns.
fn start_values(
    tables: &EffigyTables,
    dungeon: DungeonId,
    context: &ActivityDungeon,
    gallery_id: u32,
    creator: Uid,
) -> Option<EffigyV2Gallery> {
    let &ActivityDungeon::EffigyV2 {
        difficulty,
        skill_no,
        ..
    } = context
    else {
        return None;
    };
    let level = tables.v2_level_of_dungeon(dungeon)?;
    let limit = tables.v2_difficulties.get(difficulty)?.skill_use_time_limit;
    let skill_no = if dungeon == level.normal_dungeon_id {
        tables.v2_normal_skill(gallery_id).unwrap_or(0)
    } else {
        skill_no
    };

    Some(EffigyV2Gallery {
        difficulty,
        host: creator,
        skill_no,
        t_use_time_limit: limit,
        t_remain_use_time: limit,
        ..EffigyV2Gallery::default()
    })
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world.entity_mut(gallery).insert(EffigyV2Gallery::default());

    Ok(())
}

fn on_start(world: &mut World, gallery: Entity) {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return;
    };
    let (gallery_id, scene) = (held.id.0, held.scene);
    let Some(state) = start_values_in(world, scene, gallery_id) else {
        return debug!("effigy V2 gallery {gallery_id} started off a V2 room, nothing to track");
    };
    let skill_no = state.skill_no;
    world.entity_mut(gallery).insert(state);

    let data = world.resource::<GameData>().0.clone();
    if data.activity().effigy.v2_skills.get(skill_no).is_none() {
        return debug!("effigy V2 gallery {gallery_id} has no row for skill {skill_no}");
    }
    add_t_skill_value(world, gallery);
    add_host_group(world, gallery);
}

fn start_values_in(world: &World, scene: Entity, gallery_id: u32) -> Option<EffigyV2Gallery> {
    let instance = world.get::<DungeonScene>(scene)?;
    let context = world.get::<ActivityDungeon>(scene)?;
    let tables = &world.resource::<GameData>().0.activity().effigy;
    start_values(
        tables,
        instance.def.id,
        context,
        gallery_id,
        instance.creator,
    )
}

/// Official `addTSkillTeamGlobalValue`: the overall row's key at the limit on the host's team.
fn add_t_skill_value(world: &mut World, gallery: Entity) {
    let Some((state, scene)) = state_and_scene(world, gallery) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(key) = data.activity().effigy.v2_t_skill_key() else {
        return debug!("the effigy V2 overall row names no T skill value");
    };
    let Some(team) = team_entity(world, state.host, scene) else {
        return debug!(
            "effigy V2 host {} has no team entity in the room",
            state.host
        );
    };
    set_server_global_value(world, team, key, state.t_use_time_limit as f32);
}

/// Official `addHostAbilityGroup`: the skill's ability as a team group, for a host in the room.
fn add_host_group(world: &mut World, gallery: Entity) {
    let Some((state, scene)) = state_and_scene(world, gallery) else {
        return;
    };
    if !recipients(world, gallery).contains(&state.host) {
        return debug!("effigy V2 host {} is not playing its room", state.host);
    }
    let Some(player) = host_in_scene(world, state.host, scene) else {
        return;
    };
    let Some(source) = world.get::<Gallery>(gallery).map(|held| held.control_group) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    if let Some(skill) = data.activity().effigy.v2_skills.get(state.skill_no) {
        let name = skill.ability_name.as_str();
        with_group_source(world, player, source, |world| {
            attach_ability_groups(world, player, GroupTarget::Team, [name])
        });
    }
}

/// Official `delHostAbilityGroup`.
fn remove_host_group(world: &mut World, player: Entity, skill_no: u32) {
    let data = world.resource::<GameData>().0.clone();
    if let Some(skill) = data.activity().effigy.v2_skills.get(skill_no) {
        let name = skill.ability_name.as_str();
        detach_ability_groups(world, player, GroupTarget::Team, [name]);
    }
}

fn on_stop(world: &mut World, gallery: Entity, reason: StopReason) {
    let Some((state, scene)) = state_and_scene(world, gallery) else {
        return;
    };
    if let Some(host) = host_in_scene(world, state.host, scene) {
        remove_host_group(world, host, state.skill_no);
    }
    if reason == StopReason::LuaSuccess {
        settle_rooms(world, gallery, scene, state.difficulty);
    }
}

/// Official `GalleryEffigyChallengeV2SettleEvent`, to each gallery player in the room.
fn settle_rooms(world: &mut World, gallery: Entity, scene: Entity, difficulty: u32) {
    let Some(dungeon) = world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.def.id)
    else {
        return debug!("effigy V2 gallery settled off a dungeon, no room to finish");
    };
    let Some(gallery_id) = world.get::<Gallery>(gallery).map(|held| held.id.0) else {
        return;
    };
    for uid in recipients(world, gallery) {
        if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
            room_finished(world, player, dungeon, difficulty, gallery_id);
        }
    }
}

/// Official `onPlayerEnter`: a newcomer joins; the host joining gets its T uses and group back.
fn on_player_enter(world: &mut World, gallery: Entity, uid: Uid) {
    let Some(mut held) = world.get_mut::<Gallery>(gallery) else {
        return;
    };
    if held.players.contains(&uid) {
        return;
    }
    held.players.push(uid);
    mark_info(world, gallery);

    let host = world
        .get::<EffigyV2Gallery>(gallery)
        .map(|state| state.host);
    if host == Some(uid) {
        add_t_skill_value(world, gallery);
        add_host_group(world, gallery);
    }
}

/// Official `onPlayerLeaveScene` for the host of a started room: no group, no T uses left.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(galleries) = world.get::<SceneGalleries>(scene).cloned() else {
        return;
    };
    for gallery in galleries.0.into_values() {
        let started = started_with(world, gallery, event.uid);
        let Some(mut state) = world.get_mut::<EffigyV2Gallery>(gallery) else {
            continue;
        };
        if !started || state.host != event.uid {
            continue;
        }
        state.t_remain_use_time = 0;
        let skill_no = state.skill_no;

        remove_host_group(world, player, skill_no);
        mark_info(world, gallery);
    }
}

/// Scene `despawning` hook: the host's group off when its leave despawned the room first.
fn on_scene_despawning(world: &mut World, scene: Entity) {
    let Some(galleries) = world.get::<SceneGalleries>(scene).cloned() else {
        return;
    };
    for gallery in galleries.0.into_values() {
        let Some((state, _)) = state_and_scene(world, gallery) else {
            continue;
        };
        let Some(host) = world.resource::<PlayerIndex>().get(state.host) else {
            continue;
        };
        let left_earlier = world
            .get::<ScenePresence>(host)
            .is_some_and(|presence| presence.scene != scene);
        if started_with(world, gallery, state.host) && !left_earlier {
            remove_host_group(world, host, state.skill_no);
        }
    }
}

fn started_with(world: &World, gallery: Entity, uid: Uid) -> bool {
    world.get::<Gallery>(gallery).is_some_and(|held| {
        matches!(held.stage, GalleryStage::Started { .. }) && held.players.contains(&uid)
    })
}

fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let (current, scene) = state_and_scene(world, gallery).ok_or(Retcode::FAIL)?;
    let host_here = host_in_scene(world, current.host, scene).is_some();

    let mut state = world
        .get_mut::<EffigyV2Gallery>(gallery)
        .ok_or(Retcode::FAIL)?;
    state.update(update, host_here);
    mark_info(world, gallery);

    Ok(())
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some((state, _)) = state_and_scene(world, gallery) else {
        return;
    };
    let highest = world
        .resource::<GameData>()
        .0
        .activity()
        .effigy
        .v2_highest_difficulty();
    let start_s = match world.get::<Gallery>(gallery).map(|held| held.stage) {
        Some(GalleryStage::Started { start_s, .. }) => start_s,
        _ => 0,
    };

    let effigy = state.info(start_s, highest);
    info.info = Some(scene_gallery_info::Info::EffigyChallengeInfo(effigy));
}

fn state_and_scene(world: &World, gallery: Entity) -> Option<(EffigyV2Gallery, Entity)> {
    let state = world.get::<EffigyV2Gallery>(gallery)?.clone();
    let scene = world.get::<Gallery>(gallery)?.scene;

    Some((state, scene))
}

/// Official `Scene::findPlayer`: the host's player while it stands in the room.
fn host_in_scene(world: &World, host: Uid, scene: Entity) -> Option<Entity> {
    let player = world.resource::<PlayerIndex>().get(host)?;
    let presence = world.get::<ScenePresence>(player)?;
    (presence.scene == scene).then_some(player)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_resources::{EffigyV2DifficultyRow, EffigyV2LevelRow, Table};

    use super::*;

    const CREATOR: Uid = Uid(7);
    const NORMAL_DUNGEON: DungeonId = DungeonId(4049);
    const CHALLENGE_DUNGEON: DungeonId = DungeonId(4050);
    const NORMAL_GALLERY: u32 = 29_016;
    const NORMAL_SKILL: u32 = 12;
    const PICKED_SKILL: u32 = 7;

    fn tables() -> EffigyTables {
        let level = EffigyV2LevelRow {
            id: 3,
            normal_dungeon_id: NORMAL_DUNGEON,
            challenge_dungeon_id: CHALLENGE_DUNGEON,
            normal_gallery_id_list: vec![29_015, NORMAL_GALLERY],
            normal_skill_id_list: vec![11, NORMAL_SKILL],
            ..EffigyV2LevelRow::default()
        };
        let difficulty = |id, skill_use_time_limit| EffigyV2DifficultyRow {
            id,
            skill_use_time_limit,
            ..EffigyV2DifficultyRow::default()
        };
        let difficulties = vec![difficulty(0, 2), difficulty(2, 3), difficulty(4, 5)];
        EffigyTables {
            v2_levels: Table::from_rows("levels", vec![level]).unwrap(),
            v2_difficulties: Table::from_rows("difficulties", difficulties).unwrap(),
            ..EffigyTables::default()
        }
    }

    fn context(difficulty: u32, skill_no: u32) -> ActivityDungeon {
        ActivityDungeon::EffigyV2 {
            level_id: 3,
            difficulty,
            skill_no,
        }
    }

    fn start(dungeon: DungeonId, context: &ActivityDungeon) -> Option<EffigyV2Gallery> {
        start_values(&tables(), dungeon, context, NORMAL_GALLERY, CREATOR)
    }

    fn score(pairs: &[(&str, i64)]) -> ScoreUpdate {
        let numbers: BTreeMap<String, i64> = pairs
            .iter()
            .map(|&(key, value)| (key.to_owned(), value))
            .collect();
        ScoreUpdate {
            numbers,
            ..ScoreUpdate::default()
        }
    }

    #[test]
    fn the_start_reads_the_difficulty_rows_t_limit_and_hosts_the_dungeon_creator() {
        let state = start(CHALLENGE_DUNGEON, &context(2, PICKED_SKILL)).unwrap();

        let expected = EffigyV2Gallery {
            difficulty: 2,
            host: CREATOR,
            skill_no: PICKED_SKILL,
            t_use_time_limit: 3,
            t_remain_use_time: 3,
            ..EffigyV2Gallery::default()
        };
        assert_eq!(state, expected);
        let normal = start(NORMAL_DUNGEON, &context(0, 0)).unwrap();
        assert_eq!((normal.t_use_time_limit, normal.t_remain_use_time), (2, 2));
    }

    #[test]
    fn a_normal_room_takes_its_gallerys_skill_and_a_challenge_room_the_picked_one() {
        let normal = start(NORMAL_DUNGEON, &context(0, PICKED_SKILL)).unwrap();
        let unpaired = start_values(&tables(), NORMAL_DUNGEON, &context(0, 0), 404, CREATOR);
        let challenge = start(CHALLENGE_DUNGEON, &context(4, PICKED_SKILL)).unwrap();

        assert_eq!(normal.skill_no, NORMAL_SKILL);
        assert_eq!(unpaired.unwrap().skill_no, 0);
        assert_eq!(challenge.skill_no, PICKED_SKILL);
    }

    #[test]
    fn the_start_reads_nothing_off_a_v2_dungeon_or_without_its_context() {
        let effigy = ActivityDungeon::Effigy {
            challenge_id: 1,
            difficulty: 2,
            conditions: Vec::new(),
        };

        assert_eq!(start(DungeonId(4051), &context(2, PICKED_SKILL)), None);
        assert_eq!(start(CHALLENGE_DUNGEON, &effigy), None);
        assert_eq!(start(CHALLENGE_DUNGEON, &context(3, PICKED_SKILL)), None);
    }

    #[test]
    fn scores_set_targets_count_kills_one_by_one_and_take_t_uses_from_the_host_only() {
        let mut state = EffigyV2Gallery {
            t_remain_use_time: 3,
            ..EffigyV2Gallery::default()
        };

        state.update(
            &score(&[("total_kill_cnt", 12), ("violent_level", 2)]),
            true,
        );
        state.update(
            &score(&[("total_kill_cnt", 0), ("kill_monster_cnt", 5)]),
            true,
        );
        state.update(
            &score(&[("kill_monster_cnt", 0), ("t_remain_use_time", 1)]),
            false,
        );
        assert_eq!(
            (
                state.total_target_kill_cnt,
                state.killed_monster_cnt,
                state.t_remain_use_time
            ),
            (12, 1, 3)
        );
        state.update(
            &score(&[("violent_level", 0), ("t_remain_use_time", 1)]),
            true,
        );
        state.update(
            &score(&[("kill_monster_cnt", 1), ("total_kill_cnt", -1)]),
            true,
        );

        let expected = EffigyV2Gallery {
            t_remain_use_time: 1,
            killed_monster_cnt: 2,
            total_target_kill_cnt: 12,
            ..EffigyV2Gallery::default()
        };
        assert_eq!(state, expected);
    }

    #[test]
    fn only_the_highest_difficulty_shows_its_start_time() {
        let state = |difficulty| EffigyV2Gallery {
            difficulty,
            killed_monster_cnt: 4,
            ..EffigyV2Gallery::default()
        };

        let highest = state(4).info(30, 4);
        let lower = state(2).info(30, 4);

        assert_eq!(
            (highest.scene_start_time, highest.killed_monster_cnt),
            (30, 4)
        );
        assert_eq!((lower.scene_start_time, lower.killed_monster_cnt), (0, 4));
    }
}
