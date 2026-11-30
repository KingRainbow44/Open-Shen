//! With world-play and feature-activity, the crystal link entry, its two teams, buffs and gallery.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::crystal_link::{
    self as activity, CrystalLinkRun, SetUpCrystalLinkTeam, alive_guids, dungeon_info,
    start_crystal_link, team_buffs,
};
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_player_core::avatar::by_guid_with_trials;
use open_shen_player_core::avatar::mirror::{self, SnapshotKind};
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialGrant};
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team, set_scene_team_led};
use open_shen_proto::Command;
use open_shen_proto::game::{
    CrystalLinkEnterDungeonReq, CrystalLinkEnterDungeonRsp, GalleryCrystalLinkBuffInfoNotify,
    GalleryCrystalLinkKillMonsterNotify, SceneGalleryCrystalLinkInfo, SceneGalleryInfo,
    scene_gallery_info,
};
use open_shen_resources::NewActivityType;
use open_shen_types::{AbilityHash, Guid, PointId, Retcode, SceneId, Uid};
use open_shen_world_ability::{
    GroupTarget as AbilityTarget, attach_ability_groups, detach_ability_groups,
};
use open_shen_world_dungeon::tower::field_team;
use open_shen_world_dungeon::{DungeonScene, dungeon_of};
use open_shen_world_play::{
    Gallery, GalleryKind, GalleryKindDef, ScoreUpdate, register_gallery_kind,
};
use open_shen_world_scene::events::{LeftScene, SceneInitFinished};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

use super::arena_challenge::in_own_single_world;
use super::dungeon::enter_activity_dungeon;

const GRANT: TrialGrant = TrialGrant::CrystalLink;
const KIND: SnapshotKind = SnapshotKind::CRYSTAL_LINK;

const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::CrystalLink,
    init: |_, _| Ok(()),
    can_start: None,
    on_start: Some(on_gallery_start),
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_info),
    settle_detail: None,
    update_score: Some(update_score),
    on_avatar_died: None,
};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        register_gallery_kind(world, DEF);
        world.resource_mut::<InfoHooks>().joining.push(on_joining);
    });
    r.on_request(crystal_link_enter_dungeon);
    r.on_intent(set_up_team);
    r.on_event(on_scene_init_finished);
    r.on_event(on_left_scene);
    r.on_player(PlayerPhase::Leaving, leave);
}

/// The team's buff groups on the player and the copies given their ability, for their removal.
#[derive(Component)]
struct TeamGroups {
    groups: Vec<String>,
    copies: Vec<Guid>,
}

/// Official `onCrystalLinkEnterDungeonReq`: the opening activity first, then world and dungeon.
fn crystal_link_enter_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CrystalLinkEnterDungeonReq,
) -> CrystalLinkEnterDungeonRsp {
    if opening_of_type(world, ctx.player, NewActivityType::CrystalLink).is_none() {
        return CrystalLinkEnterDungeonRsp {
            retcode: Retcode::ACTIVITY_CLOSE.0,
            ..CrystalLinkEnterDungeonRsp::default()
        };
    }

    let entered = enter(world, ctx, &req);
    if let Err(retcode) = entered {
        debug!(
            "{} cannot enter the crystal link dungeon: {retcode:?}",
            ctx.uid
        );
    }

    CrystalLinkEnterDungeonRsp {
        retcode: entered.err().unwrap_or(Retcode::SUCC).0,
        team_info_list: req.team_info_list,
        level_id: req.level_id,
        difficulty_id: req.difficulty_id,
        ..CrystalLinkEnterDungeonRsp::default()
    }
}

fn enter(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &CrystalLinkEnterDungeonReq,
) -> Result<(), Retcode> {
    let mode = world.resource::<WorldState>().mode;
    in_own_single_world(*world.resource::<WorldOwner>(), mode, ctx.uid)?;
    if dungeon_of(world, ctx.player).is_some() {
        return Err(Retcode::FAIL);
    }

    let start = start_crystal_link(world, ctx.player, req)?;
    enter_activity_dungeon(world, ctx.player, start, PointId(0)).map(|_| ())
}

fn run_of(world: &World, scene: Entity) -> Option<CrystalLinkRun> {
    match world.get::<ActivityDungeon>(scene)? {
        ActivityDungeon::CrystalLink(run) => Some(run.clone()),
        _ => None,
    }
}

fn put_run(world: &mut World, scene: Entity, run: CrystalLinkRun) {
    world
        .entity_mut(scene)
        .insert(ActivityDungeon::CrystalLink(run));
}

/// Official `initCrystalLinkEnterSceneAvatar`: both teams made once, the fighting one fielded.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    let Some(scene) = scene_entity(world, scene_id) else {
        return;
    };
    let Some(mut run) = run_of(world, scene) else {
        return;
    };
    if run.in_dungeon_guids().is_empty() && !make_copies(world, player, &mut run) {
        warn!("the crystal link keeps the player's team: its copies were not made");
        recall(world, player);
        return;
    }

    let fielded = run
        .team()
        .map(|team| alive_guids(world, player, team))
        .unwrap_or_default();
    put_run(world, scene, run);
    if fielded.is_empty() {
        warn!("the crystal link keeps the player's team: no copy of the team is alive");
        recall(world, player);
        return;
    }
    set_entry_team(world, player, &fielded);
}

/// Official `createLevelDungeonAvatar`: a trial of reason 7, or a snapshot of the formal avatar.
fn make_copies(world: &mut World, player: Entity, run: &mut CrystalLinkRun) -> bool {
    for member in run.teams.iter_mut().flat_map(|team| &mut team.avatars) {
        let made = match member.is_trial {
            true => u32::try_from(member.avatar_id).ok().and_then(|trial_id| {
                let trial_id = open_shen_player_core::avatar::TrialId(trial_id);
                trial::grant(world, player, trial_id, GRANT, GrantMode::Force).ok()?
            }),
            false => mirror::snapshot(world, player, Guid(member.avatar_id), KIND).ok(),
        };
        let Some(guid) = made else {
            return false;
        };
        member.in_dungeon_guid = guid;
    }

    true
}

/// Official `onPostEnterSceneEvent`: the fighting team's notify.
fn on_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    let Some(run) = run_of(world, scene) else {
        return;
    };

    send(world, Recipient::Player(event.uid), dungeon_info(&run));
}

/// Official `onLeaveSceneEvent` of the crystal link dungeon.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        leave(world, player);
    }
}

/// Also a `Leaving` hook: a logout despawns the player before `LeftScene` drains.
fn leave(world: &mut World, player: Entity) {
    drop_team_groups(world, player);
    recall(world, player);
}

/// Official `recallLevelDungeonAvatars`: the copies go and the player's own team comes back.
fn recall(world: &mut World, player: Entity) {
    let trials = trial::remove_by_grant(world, player, GRANT, DelNotify::Send);
    let mirrors = mirror::remove_kind(world, player, KIND);
    if trials > 0 || mirrors > 0 {
        set_scene_team(world, player, &[]);
    }
}

fn drop_team_groups(world: &mut World, player: Entity) {
    let Some(TeamGroups { groups, copies }) = world.entity_mut(player).take::<TeamGroups>() else {
        return;
    };

    let names = groups.iter().map(String::as_str);
    detach_ability_groups(world, player, AbilityTarget::Avatars, names);
    grant_buff_abilities(world, player, &copies, Vec::new());
}

/// The equal fallback for a buff group the pack lacks: its row's ability on each copy.
fn grant_buff_abilities(
    world: &mut World,
    player: Entity,
    copies: &[Guid],
    names: Vec<AbilityHash>,
) {
    for &guid in copies {
        let Some(copy) = by_guid_with_trials(world, player, guid) else {
            continue;
        };
        let mut entity = world.entity_mut(copy);
        let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
        GrantedAbilities::set(&mut granted, AbilitySource::ActivityBuff, names.clone());
    }
}

/// Official `forceSetUpDungeonTeam` once Lua's checks passed: the team's live copies fielded.
fn set_up_team(world: &mut World, intent: SetUpCrystalLinkTeam) {
    let Some(mut run) = run_of(world, intent.scene) else {
        return;
    };
    let Some(index) = run.switch_team(intent.team_id, intent.init_gallery_progress) else {
        return;
    };
    let guids = alive_guids(world, intent.player, &run.teams[index]);
    let Some(&lead) = guids.first() else {
        return debug!(
            "crystal link team {} is all dead, the team stays",
            intent.team_id
        );
    };

    drop_team_groups(world, intent.player);
    send_to(world, intent.player, dungeon_info(&run));
    set_scene_team_led(world, intent.player, &guids, lead);
    if let Err(error) = field_team(world, intent.player) {
        debug!(
            "crystal link team {} fights where it stands: {error}",
            intent.team_id
        );
    }
    put_run(world, intent.scene, run);
}

fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        send(world, Recipient::Player(uid), message);
    }
}

/// Official `onGalleryStartEvent`: the fighting team's buff groups, once per team.
fn on_gallery_start(world: &mut World, gallery: Entity) {
    let Some(scene) = world.get::<Gallery>(gallery).map(|held| held.scene) else {
        return;
    };
    let Some(mut run) = run_of(world, scene) else {
        return;
    };
    let Some(player) = creator(world, scene) else {
        return;
    };
    let index = run.team_index();
    if run.buffs_added.get(index).is_none_or(|added| *added) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let team = run.team().cloned().unwrap_or_default();
    let is_group = |name: &str| data.avatar().ability_groups.get(name).is_some();
    let buffs = team_buffs(&data.activity().crystal_link, &team, is_group);
    let names = buffs.groups.iter().map(String::as_str);
    attach_ability_groups(world, player, AbilityTarget::Avatars, names);

    let copies = match buffs.abilities.is_empty() {
        true => Vec::new(),
        false => run.in_dungeon_guids(),
    };
    let abilities = buffs.abilities.iter().map(|name| AbilityHash::of(name));
    grant_buff_abilities(world, player, &copies, abilities.collect());

    let held = TeamGroups {
        groups: buffs.groups,
        copies,
    };
    world.entity_mut(player).insert(held);

    run.buffs_added[index] = true;
    put_run(world, scene, run);
}

fn creator(world: &World, scene: Entity) -> Option<Entity> {
    let uid: Uid = world.get::<DungeonScene>(scene)?.creator;
    world.resource::<PlayerIndex>().get(uid)
}

/// Official `CrystalLinkGallery::updatePlayerScore`: a kill's score, or a buff's state.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let held = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    let (gallery_id, scene) = (held.id, held.scene);
    let (uid, scored) = read_update(update)?;
    world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(Retcode::FAIL)?;

    match scored {
        Scored::Kill(monster_id) => {
            let data = world.resource::<GameData>().0.clone();
            let param = data.dungeon().galleries.get(gallery_id.0);
            let param = param.map(|row| row.param.clone()).unwrap_or_default();
            if let Some(score) = activity::kill(world, scene, &param, monster_id)? {
                let notify = GalleryCrystalLinkKillMonsterNotify {
                    gallery_id: gallery_id.0,
                    score,
                    ..GalleryCrystalLinkKillMonsterNotify::default()
                };
                send(world, Recipient::Player(uid), notify);
            }
        }
        Scored::Buff {
            buff_id,
            is_buff_valid,
        } => {
            let notify = GalleryCrystalLinkBuffInfoNotify {
                gallery_id: gallery_id.0,
                buff_id,
                is_buff_valid,
                ..GalleryCrystalLinkBuffInfoNotify::default()
            };
            send(world, Recipient::Player(uid), notify);
        }
        Scored::Nothing => {}
    }

    Ok(())
}

/// What a crystal link score update names; a monster wins over a buff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scored {
    Kill(u32),
    Buff { buff_id: u32, is_buff_valid: bool },
    Nothing,
}

/// The event's player, else the table's `uid`; `FAIL` without one or a buff without its flag.
fn read_update(update: &ScoreUpdate) -> Result<(Uid, Scored), Retcode> {
    let number = |key: &str| {
        let value = update.numbers.get(key)?;
        u32::try_from(*value).ok()
    };
    let uid = update.uid.or_else(|| number("uid").map(Uid));
    let uid = uid.ok_or(Retcode::FAIL)?;
    if let Some(monster_id) = number("monster_id").filter(|&id| id != 0) {
        return Ok((uid, Scored::Kill(monster_id)));
    }
    let Some(buff_id) = number("buff_id").filter(|&id| id != 0) else {
        return Ok((uid, Scored::Nothing));
    };

    let flag = update.flags.get("is_buff_valid").copied();
    let flag = flag.or_else(|| number("is_buff_valid").map(|value| value != 0));
    let is_buff_valid = flag.ok_or(Retcode::FAIL)?;

    Ok((
        uid,
        Scored::Buff {
            buff_id,
            is_buff_valid,
        },
    ))
}

/// Official `toClient`: both teams' score.
fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(scene) = world.get::<Gallery>(gallery).map(|held| held.scene) else {
        return;
    };
    let Some(run) = run_of(world, scene) else {
        return;
    };

    let crystal_link = SceneGalleryCrystalLinkInfo {
        score: run.total_score(),
        ..SceneGalleryCrystalLinkInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::CrystalLinkInfo(crystal_link));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(numbers: &[(&str, i64)], flags: &[(&str, bool)]) -> ScoreUpdate {
        let owned = |key: &&str| key.to_string();
        ScoreUpdate {
            numbers: numbers
                .iter()
                .map(|(key, value)| (owned(key), *value))
                .collect(),
            flags: flags
                .iter()
                .map(|(key, value)| (owned(key), *value))
                .collect(),
            ..ScoreUpdate::default()
        }
    }

    #[test]
    fn an_update_reads_a_kill_before_a_buff_and_the_table_uid_after_the_events() {
        let kill = update(&[("uid", 7), ("monster_id", 21010101), ("buff_id", 3)], &[]);
        let from_event = ScoreUpdate {
            uid: Some(Uid(9)),
            ..kill.clone()
        };

        assert_eq!(read_update(&kill), Ok((Uid(7), Scored::Kill(21010101))));
        assert_eq!(
            read_update(&from_event),
            Ok((Uid(9), Scored::Kill(21010101)))
        );
        assert_eq!(read_update(&update(&[], &[])), Err(Retcode::FAIL));
        assert_eq!(
            read_update(&update(&[("uid", 7)], &[])),
            Ok((Uid(7), Scored::Nothing))
        );
    }

    #[test]
    fn a_buff_update_needs_its_flag_as_a_boolean_or_a_number() {
        let flagged = update(&[("uid", 7), ("buff_id", 3)], &[("is_buff_valid", true)]);
        let numbered = update(&[("uid", 7), ("buff_id", 3), ("is_buff_valid", 0)], &[]);
        let bare = update(&[("uid", 7), ("buff_id", 3)], &[]);
        let buff = |is_buff_valid| {
            let scored = Scored::Buff {
                buff_id: 3,
                is_buff_valid,
            };
            Ok((Uid(7), scored))
        };

        assert_eq!(read_update(&flagged), buff(true));
        assert_eq!(read_update(&numbered), buff(false));
        assert_eq!(read_update(&bare), Err(Retcode::FAIL));
    }
}
