//! With world-play and feature-activity, official `startHideAndSeekByGm` and the play's end.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityId;
use open_shen_feature_activity::hide_and_seek::{
    choose_hunter, count_identity, end_play, hider_count, next_play_index, opening_hide_and_seek,
    set_in_play, state,
};
use open_shen_feature_match::punish::HideAndSeekMatch;
use open_shen_player_core::avatar::by_id;
use open_shen_player_core::team::{MpTeam, restore_mp_team, set_mp_team};
use open_shen_proto::game::{
    HideAndSeekSelectAvatarReq, HideAndSeekSelectSkillReq, HideAndSeekSelectSkillRsp,
    HideAndSeekSetReadyReq,
};
use open_shen_types::{AvatarId, Retcode, Uid};
use open_shen_world_play::multistage::hide_and_seek::{self, HideAndSeekPlay, HideAndSeekStart};
use open_shen_world_play::{HideAndSeekEnded, HideAndSeekEntered};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::scene_entity;
use tracing::warn;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(HideAndSeekMatch(running_match));
    });
    r.on_event(on_ended);
    r.on_event(on_entered);
    r.on_notify(select_avatar);
    r.on_notify(set_ready);
    r.on_request(select_skill);
}

/// The co-op team a player's first avatar pick of a play replaced.
#[derive(Component)]
struct TeamBeforePick(Option<MpTeam>);

/// Official `startHideAndSeekByGm` and `initHideAndSeekPlay`; answers the new play index.
pub(crate) fn start_hide_and_seek(
    world: &mut World,
    player: Entity,
    map_id: u32,
) -> Result<u32, Retcode> {
    let (activity, start) = check_start(world, player, map_id)?;
    let play_index = next_play_index(world, player, activity)?;
    if let Err(error) = hide_and_seek::start(world, play_index, start) {
        warn!("hide and seek play {play_index} on map {map_id} refused: {error}");
        return Err(Retcode::FAIL);
    }
    set_in_play(world, player, activity, map_id);
    Ok(play_index)
}

/// Official `findCurrentHideAndSeekPlay`: the play `player`'s activity is running.
pub(crate) fn running_play(world: &World, player: Entity) -> Option<Entity> {
    let activity = opening_hide_and_seek(world, player)?;
    let held = state(world, player, activity);
    if !held.in_play {
        return None;
    }
    let data = world.resource::<GameData>().0.clone();
    let map = data.activity().hide_and_seek.maps.get(held.cur_map_id)?;
    let scene = scene_entity(world, map.scene_id)?;
    hide_and_seek::find(world, scene, map.group_id, held.play_index)
}

/// Official reads the play of the player's scene owner, here the world's owner.
fn running_match(world: &World, _: Entity) -> u32 {
    let owner = world.resource::<WorldOwner>().uid;
    let owner = world.resource::<PlayerIndex>().get(owner);
    let play = owner.and_then(|owner| running_play(world, owner));
    let play = play.and_then(|play| world.get::<HideAndSeekPlay>(play));
    play.map_or(0, |play| play.match_id)
}

/// Official handler routing: a guest's request goes through the world owner's activity.
fn activity_holder(world: &World, player: Entity) -> Option<Entity> {
    opening_hide_and_seek(world, player)?;
    let owner = world
        .resource::<PlayerIndex>()
        .get(world.resource::<WorldOwner>().uid)?;
    if owner == player {
        return Some(owner);
    }

    let scene = |player| world.get::<ScenePresence>(player).map(|held| held.scene);
    let shared = scene(player).is_some() && scene(player) == scene(owner);
    shared.then_some(owner)
}

/// The running play a request of `player` reaches.
fn current_play(world: &World, player: Entity) -> Option<Entity> {
    activity_holder(world, player).and_then(|holder| running_play(world, holder))
}

/// Official `onHideAndSeekSelectSkillReq`, on the play: the 7.2 ids live in its battle info.
fn select_skill(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HideAndSeekSelectSkillReq,
) -> HideAndSeekSelectSkillRsp {
    let picked = match current_play(world, ctx.player) {
        Some(play) => hide_and_seek::select_skills(world, play, ctx.uid, &req.skill_list)
            .map_err(|error| error.to_string()),
        None => Err("no running play".to_owned()),
    };
    match picked {
        Ok(skill_list) => HideAndSeekSelectSkillRsp {
            skill_list,
            ..HideAndSeekSelectSkillRsp::default()
        },
        Err(reason) => {
            warn!(
                "hide and seek skills {:?} of {} refused: {reason}",
                req.skill_list, ctx.uid
            );
            HideAndSeekSelectSkillRsp {
                retcode: Retcode::FAIL.0,
                ..HideAndSeekSelectSkillRsp::default()
            }
        }
    }
}

/// Official `selectHideAndSeekAvatar`; its reply has no 7.2 command id, so a refusal is logged.
fn select_avatar(world: &mut World, ctx: &HandlerCtx, req: HideAndSeekSelectAvatarReq) {
    if let Err(code) = pick_avatar(world, ctx, req.avatar_id) {
        warn!(
            "hide and seek avatar {} of {} refused: {code:?}",
            req.avatar_id, ctx.uid
        );
    }
}

/// Official `onSelectHideAndSeekAvatar`: the picked formal avatar becomes the one on the field.
fn pick_avatar(world: &mut World, ctx: &HandlerCtx, avatar_id: u32) -> Result<(), Retcode> {
    let play = current_play(world, ctx.player).ok_or(Retcode::FAIL)?;
    if !hide_and_seek::picking(world, play) {
        return Err(Retcode::FAIL);
    }
    let avatar = by_id(world, ctx.player, AvatarId(avatar_id)).ok_or(Retcode::FAIL)?;
    let guid = world.get::<ObjectGuid>(avatar).ok_or(Retcode::FAIL)?.0;
    let costume_id = world
        .get::<AvatarSceneInfo>(avatar)
        .map_or(0, |shown| shown.0.costume_id);

    let dead = super::team::dead_avatars(world);
    let before = world.get::<MpTeam>(ctx.player).cloned();
    let fielded = set_mp_team(world, ctx.player, &[guid], guid, 1, |avatar| {
        !dead.contains(&avatar)
    });
    fielded.map_err(|code| Retcode(code.0))?;
    if world.get::<TeamBeforePick>(ctx.player).is_none() {
        world.entity_mut(ctx.player).insert(TeamBeforePick(before));
    }
    hide_and_seek::set_avatar(world, play, ctx.uid, avatar_id, costume_id);

    Ok(())
}

/// Official `setHideAndSeekReady`; its reply has no 7.2 command id, so a refusal is logged.
fn set_ready(world: &mut World, ctx: &HandlerCtx, _req: HideAndSeekSetReadyReq) {
    let Some(play) = current_play(world, ctx.player) else {
        warn!("hide and seek ready of {} outside a play", ctx.uid);
        return;
    };
    if let Err(error) = hide_and_seek::set_ready(world, play, ctx.uid) {
        warn!("hide and seek ready of {} refused: {error}", ctx.uid);
    }
}

/// Official's checks, in its order; the hunter is `choose_hunter` of every world player.
fn check_start(
    world: &World,
    player: Entity,
    map_id: u32,
) -> Result<(ActivityId, HideAndSeekStart), Retcode> {
    let activity = opening_hide_and_seek(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let held = state(world, player, activity);
    if held.in_play || held.cur_map_id != 0 {
        return Err(Retcode::FAIL);
    }
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    if world.resource::<WorldOwner>().uid != uid {
        return Err(Retcode::DRAFT_NOT_IN_MY_WORLD);
    }
    let presence = world.get::<ScenePresence>(player).ok_or(Retcode::FAIL)?;
    if presence.kind != SceneKind::BigWorld {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    if data.activity().hide_and_seek.maps.get(map_id).is_none() {
        return Err(Retcode::FAIL);
    }
    let players: BTreeSet<Uid> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect();
    if !(2..=4).contains(&players.len()) {
        return Err(Retcode::FAIL);
    }
    let start = HideAndSeekStart {
        map_id,
        activity_id: activity.0,
        owner: uid,
        hunter: hunter_of(world, &players).expect("two players at least"),
        players,
    };
    Ok((activity, start))
}

/// Official `getPlayerHiderCount` of each player, then the pick.
fn hunter_of(world: &World, players: &BTreeSet<Uid>) -> Option<Uid> {
    let index = world.resource::<PlayerIndex>();
    let count = |uid: &Uid| {
        index
            .get(*uid)
            .map_or(0, |player| hider_count(world, player))
    };
    let counts: BTreeMap<Uid, u32> = players.iter().map(|uid| (*uid, count(uid))).collect();
    choose_hunter(&counts)
}

/// Official `addAndLogPlayerIndentity` on the entered player's activity of the play.
fn on_entered(world: &mut World, event: &HideAndSeekEntered) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    count_identity(world, player, ActivityId(event.activity_id), event.camp);
}

/// Official `onEnd`'s `onHideAndSeekEnd` on the owner's own play, and each kept team back.
fn on_ended(world: &mut World, event: &HideAndSeekEnded) {
    give_teams_back(world);
    let Some(owner) = world.resource::<PlayerIndex>().get(event.owner) else {
        return;
    };
    let Some(activity) = opening_hide_and_seek(world, owner) else {
        return;
    };

    // The index starts over at login, so a stale play's may name a newer running play.
    let ours = state(world, owner, activity).play_index == event.play_index;
    if ours && running_play(world, owner).is_none() {
        end_play(world, owner);
    }
}

/// Official `kickOrTransferPlayerOnEnd`'s re-entry rebuilds each team; here the kept one returns.
fn give_teams_back(world: &mut World) {
    let mut plays = world.query_filtered::<(), With<HideAndSeekPlay>>();
    if plays.iter(world).next().is_some() {
        return;
    }

    let mut kept = world.query::<(Entity, &TeamBeforePick)>();
    let kept: Vec<(Entity, Option<MpTeam>)> = kept
        .iter(world)
        .map(|(player, team)| (player, team.0.clone()))
        .collect();
    for (player, team) in kept {
        world.entity_mut(player).remove::<TeamBeforePick>();
        restore_mp_team(world, player, team);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_feature_activity::{RawActivityEntry, apply_calendar};
    use open_shen_resources::{
        ActivityTables, HideAndSeekCamp, HideAndSeekMapRow, HideAndSeekTables, NewActivityRow,
        NewActivityType, ResourcePack, Table, TypeName,
    };
    use open_shen_types::{SceneId, UnixMillis};

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack};

    const OWNER: Uid = Uid(1);
    const GUEST: Uid = Uid(2);
    const ACTIVITY: u32 = 5111;
    const MAP: u32 = 1_001_039;
    /// 2026-11-18 03:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DAY_MS: u64 = 86_400_000;

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let activity = NewActivityRow {
            activity_id: ACTIVITY,
            activity_type: TypeName::Known(NewActivityType::Hideandseek),
            ..NewActivityRow::default()
        };
        let map = HideAndSeekMapRow {
            id: MAP,
            scene_id: SceneId(3),
            duration_list: vec![10, 70, 40, 240, 20],
            ..HideAndSeekMapRow::default()
        };
        pack.set_activity(ActivityTables {
            activities: Table::from_rows("activities", vec![activity]).unwrap(),
            hide_and_seek: HideAndSeekTables {
                maps: Table::from_rows("maps", vec![map]).unwrap(),
                ..HideAndSeekTables::default()
            },
            ..ActivityTables::default()
        });
        pack
    }

    /// The owner, and `guest` when given, in the owner's big world, standing in scene 3.
    fn fixture(guest: Option<Uid>) -> (World, Entity, Option<Entity>) {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(open_shen_feature_activity::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack()),
            now: NOW,
        };
        let mut world = registry.new_world(&init, &|_| {}).world;
        let mut restore = |uid, role| {
            registry
                .restore_player(&mut world, uid, &SaveEnvelope::default(), role)
                .unwrap()
        };
        let owner = restore(OWNER, WorldRole::Owner);
        let guest = guest.map(|uid| restore(uid, WorldRole::Guest));
        let scene = world.spawn_empty().id();
        for player in [Some(owner), guest].into_iter().flatten() {
            let presence = ScenePresence {
                scene,
                scene_id: SceneId(3),
                kind: SceneKind::BigWorld,
            };
            world.entity_mut(player).insert(presence);
        }
        (world, owner, guest)
    }

    fn ended(play_index: u32) -> HideAndSeekEnded {
        HideAndSeekEnded {
            owner: OWNER,
            play_index,
        }
    }

    fn open(world: &mut World) {
        let entry = RawActivityEntry {
            id: ACTIVITY * 1000 + 1,
            ref_id: ACTIVITY,
            begin: NOW,
            end: UnixMillis(NOW.0 + DAY_MS),
            conditions: Vec::new(),
            payload: Vec::new(),
        };
        apply_calendar(world, 1, [entry]);
    }

    #[test]
    fn a_start_takes_every_world_player_with_the_lowest_uid_as_hunter() {
        let (mut world, owner, _) = fixture(Some(GUEST));
        open(&mut world);

        let (activity, start) = check_start(&world, owner, MAP).unwrap();

        assert_eq!(activity, ActivityId(ACTIVITY));
        let expected = HideAndSeekStart {
            map_id: MAP,
            activity_id: ACTIVITY,
            owner: OWNER,
            hunter: OWNER,
            players: BTreeSet::from([OWNER, GUEST]),
        };
        assert_eq!(start, expected);
    }

    #[test]
    fn a_start_takes_the_player_with_the_most_plays_as_a_hider_as_hunter() {
        let (mut world, owner, guest) = fixture(Some(GUEST));
        let guest = guest.unwrap();
        open(&mut world);
        let prey = |uid| HideAndSeekEntered {
            uid,
            activity_id: ACTIVITY,
            camp: HideAndSeekCamp::Prey,
        };

        on_entered(&mut world, &prey(GUEST));
        on_entered(&mut world, &prey(GUEST));
        on_entered(&mut world, &prey(OWNER));

        assert_eq!(hider_count(&world, guest), 2);
        assert_eq!(hider_count(&world, owner), 1);
        assert_eq!(check_start(&world, owner, MAP).unwrap().1.hunter, GUEST);
        let hunter = HideAndSeekEntered {
            camp: HideAndSeekCamp::Hunter,
            ..prey(GUEST)
        };
        on_entered(&mut world, &hunter);
        assert_eq!(hider_count(&world, guest), 0);
        assert_eq!(check_start(&world, owner, MAP).unwrap().1.hunter, OWNER);
    }

    #[test]
    fn a_start_is_refused_without_the_activity_a_guest_or_a_second_player() {
        let (mut world, owner, guest) = fixture(Some(GUEST));
        let guest = guest.unwrap();
        let refusal = |world: &World, player, map| check_start(world, player, map).err();
        assert_eq!(refusal(&world, owner, MAP), Some(Retcode::ACTIVITY_CLOSE));

        open(&mut world);
        assert_eq!(
            refusal(&world, guest, MAP),
            Some(Retcode::DRAFT_NOT_IN_MY_WORLD)
        );
        assert_eq!(refusal(&world, owner, 1), Some(Retcode::FAIL));
        world.get_mut::<ScenePresence>(owner).unwrap().kind = SceneKind::Dungeon;
        assert_eq!(refusal(&world, owner, MAP), Some(Retcode::FAIL));
        world.get_mut::<ScenePresence>(owner).unwrap().kind = SceneKind::BigWorld;
        set_in_play(&mut world, owner, ActivityId(ACTIVITY), MAP);
        assert_eq!(refusal(&world, owner, MAP), Some(Retcode::FAIL));

        let (mut alone, owner, _) = fixture(None);
        open(&mut alone);
        assert_eq!(refusal(&alone, owner, MAP), Some(Retcode::FAIL));
    }

    #[test]
    fn a_guest_s_request_goes_through_the_world_owner_s_activity() {
        let (mut world, owner, guest) = fixture(Some(GUEST));
        let guest = guest.unwrap();
        assert_eq!(activity_holder(&world, guest), None);

        open(&mut world);
        assert_eq!(activity_holder(&world, owner), Some(owner));
        assert_eq!(activity_holder(&world, guest), Some(owner));

        let elsewhere = world.spawn_empty().id();
        world.get_mut::<ScenePresence>(owner).unwrap().scene = elsewhere;
        assert_eq!(activity_holder(&world, guest), None);
        assert_eq!(activity_holder(&world, owner), Some(owner));
    }

    #[test]
    fn the_end_of_the_play_clears_the_activity() {
        let (mut world, owner, _) = fixture(Some(GUEST));
        open(&mut world);
        let activity = ActivityId(ACTIVITY);
        assert_eq!(next_play_index(&mut world, owner, activity), Ok(1));
        set_in_play(&mut world, owner, activity, MAP);

        on_ended(&mut world, &ended(1));

        let held = state(&world, owner, activity);
        assert_eq!(
            (held.play_index, held.cur_map_id, held.in_play),
            (1, 0, false)
        );
        assert!(check_start(&world, owner, MAP).is_ok());
        assert_eq!(running_play(&world, owner), None);
    }

    #[test]
    fn an_end_naming_another_play_leaves_the_activity_in_play() {
        let (mut world, owner, _) = fixture(Some(GUEST));
        open(&mut world);
        let activity = ActivityId(ACTIVITY);
        next_play_index(&mut world, owner, activity).unwrap();
        assert_eq!(next_play_index(&mut world, owner, activity), Ok(2));
        set_in_play(&mut world, owner, activity, MAP);

        on_ended(&mut world, &ended(1));

        let held = state(&world, owner, activity);
        assert_eq!((held.play_index, held.in_play), (2, true));
    }
}
