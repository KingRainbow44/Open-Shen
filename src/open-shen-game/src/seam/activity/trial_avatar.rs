//! Trial dungeons' lent teams, and the trial avatar activity's reward and settle.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::activities::trial_avatar::{
    first_pass, is_trial_dungeon, lent_trials, receive_reward,
};
use open_shen_player_core::avatar::TrialId;
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialAvatar, TrialGrant};
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_proto::game::{
    ReceivedTrialAvatarActivityRewardReq, ReceivedTrialAvatarActivityRewardRsp,
    TrialAvatarInDungeonIndexNotify,
};
use open_shen_types::{Guid, Retcode, SceneId};
use open_shen_world_dungeon::{DungeonOutcome, DungeonScene, DungeonSettled};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

use crate::login::burst::RANK_TRIAL_AVATAR;

const GRANT: TrialGrant = TrialGrant::TrialAvatarActivity;
const ELEMENT_GRANT: TrialGrant = TrialGrant::ElementTrial;

/// The reward needs no dungeon, and its stub is gone.
pub(in crate::seam) fn register_reward(r: &mut Registrar) {
    r.on_request(received_trial_avatar_activity_reward);
}

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().joining.push(on_joining);
    });
    r.on_event(on_left_scene);
    r.login_notify(RANK_TRIAL_AVATAR, notify_index);
}

/// Claims the reward.
///
/// The reply echoes the index and the activity only on success.
fn received_trial_avatar_activity_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReceivedTrialAvatarActivityRewardReq,
) -> ReceivedTrialAvatarActivityRewardRsp {
    let owner = world.resource::<WorldState>().owner;
    let index = req.trial_avatar_index_id;

    match receive_reward(world, ctx.player, owner, index) {
        Ok(activity) => ReceivedTrialAvatarActivityRewardRsp {
            trial_avatar_index_id: index,
            activity_id: activity.0,
            ..ReceivedTrialAvatarActivityRewardRsp::default()
        },
        Err(retcode) => {
            debug!("{} cannot take trial reward {index}: {retcode:?}", ctx.uid);
            ReceivedTrialAvatarActivityRewardRsp {
                retcode: retcode.0,
                ..ReceivedTrialAvatarActivityRewardRsp::default()
            }
        }
    }
}

/// Sends the dungeon index from the login burst.
///
/// Only a relogin has a scene yet.
fn notify_index(world: &mut World, player: Entity) {
    let Some(notify) = index_notify(world, player) else {
        return;
    };

    let Some(PlayerUid(uid)) = world.get::<PlayerUid>(player).copied() else {
        return;
    };

    send(world, Recipient::Player(uid), notify);
}

fn index_notify(world: &World, player: Entity) -> Option<TrialAvatarInDungeonIndexNotify> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    let Some(ActivityDungeon::TrialAvatar { index }) = world.get::<ActivityDungeon>(scene) else {
        return None;
    };

    Some(TrialAvatarInDungeonIndexNotify {
        trial_avatar_index_id: *index,
        ..TrialAvatarInDungeonIndexNotify::default()
    })
}

/// Registered after player-core's `specified::enter_scene`, which drops the scene team.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    if let Some(scene) = scene_entity(world, scene_id) {
        lend_on_entry(world, player, scene);
    }
}

/// Lends the team on entry, the activity's or the element trial's.
///
/// A failed lending marks no first pass.
fn lend_on_entry(world: &mut World, player: Entity, scene: Entity) {
    let context = world.get::<ActivityDungeon>(scene).cloned();
    let Some(ActivityDungeon::TrialAvatar { index }) = context else {
        lend_element_trial(world, player, scene);
        return;
    };

    if !lend(world, player, index) {
        world.entity_mut(scene).remove::<ActivityDungeon>();
    }
}

fn lend_element_trial(world: &mut World, player: Entity, scene: Entity) {
    let Some(dungeon) = world.get::<DungeonScene>(scene).map(|held| held.def.id) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.dungeon().element_trials.get(dungeon) else {
        return;
    };

    let trials = row.trial_avatar_id.iter().copied().map(TrialId).collect();
    lend_team(world, player, trials, ELEMENT_GRANT);
}

/// A dungeon that is no trial dungeon keeps no trial context after the entry.
pub(super) fn keep_trial_context(world: &mut World, scene: Entity) -> Result<(), Retcode> {
    let dungeon = world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.def.id);
    let data = world.resource::<GameData>().0.clone();
    if dungeon.is_some_and(|dungeon| is_trial_dungeon(&data, dungeon)) {
        return Ok(());
    }

    warn!("a trial avatar start entered {dungeon:?}, no trial dungeon; it lends no team");
    world.entity_mut(scene).remove::<ActivityDungeon>();

    Err(Retcode::FAIL)
}

/// Lends each trial of the index.
fn lend(world: &mut World, player: Entity, index: u32) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let Some(trials) = lent_trials(&data, index) else {
        warn!("trial avatar index {index} has no readable team; the player keeps its own");
        return false;
    };

    lend_team(world, player, trials, GRANT)
}

/// Fields the trials as the team.
///
/// One that cannot be lent takes the others back.
fn lend_team(world: &mut World, player: Entity, trials: Vec<TrialId>, grant: TrialGrant) -> bool {
    let mut guids = Vec::with_capacity(trials.len());
    for trial_id in trials {
        let Some(guid) = lend_one(world, player, trial_id, grant) else {
            warn!(
                "the trial dungeon keeps the player's team: trial {} was not lent",
                trial_id.0
            );
            recall(world, player);
            return false;
        };

        guids.push(guid);
    }

    set_entry_team(world, player, &guids);

    true
}

/// Reuses the grant's own lent trial of the id, else grants one.
fn lend_one(
    world: &mut World,
    player: Entity,
    trial_id: TrialId,
    grant: TrialGrant,
) -> Option<Guid> {
    let lent = TrialAvatar { trial_id, grant };
    let held = trial::trial_avatars(world, player)
        .into_iter()
        .find(|(_, avatar)| world.get::<TrialAvatar>(*avatar) == Some(&lent));
    if let Some((guid, _)) = held {
        return Some(guid);
    }

    trial::grant(world, player, trial_id, grant, GrantMode::Force).ok()?
}

/// Brings the player's own team back once the player leaves the scene.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        recall(world, player);
    }
}

fn recall(world: &mut World, player: Entity) {
    let removed: u32 = [GRANT, ELEMENT_GRANT]
        .map(|grant| trial::remove_by_grant(world, player, grant, DelNotify::Send))
        .into_iter()
        .sum();
    if removed > 0 {
        set_scene_team(world, player, &[]);
    }
}

/// The first pass of a won trial dungeon, for its creator.
pub(in crate::seam) fn settle_detail(
    world: &mut World,
    settled: &DungeonSettled,
) -> Option<Detail> {
    let context = world.get::<ActivityDungeon>(settled.scene);
    if !matches!(context, Some(ActivityDungeon::TrialAvatar { .. })) {
        return None;
    }

    if settled.result.outcome != DungeonOutcome::Success {
        return None;
    }

    let player = world
        .resource::<PlayerIndex>()
        .get(settled.result.creator)?;

    let notify = first_pass(world, player, settled.dungeon_id)?;

    Some(Detail::TrialAvatarFirstPassDungeonNotify(notify))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_feature_activity::ActivityId;
    use open_shen_feature_activity::activities::trial_avatar::start_trial_avatar;
    use open_shen_feature_activity::{RawActivityEntry, apply_calendar};
    use open_shen_player_core::team::specified::is_specified;
    use open_shen_proto::game::TrialAvatarFirstPassDungeonNotify;
    use open_shen_resources::{
        ActivityTables, DungeonElementChallengeRow, DungeonRow, DungeonTables, NewActivityRow,
        NewActivityType, ResourcePack, Table, TrialAvatarActivityDataRow, TrialAvatarActivityRow,
        TrialAvatarActivityTables, TypeName,
    };
    use open_shen_types::{DungeonId, MainQuestId, QuestId, Retcode, RewardId, Uid, UnixMillis};
    use open_shen_world_dungeon::{DungeonDef, DungeonScene, FailReason, SettleResult};
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::runtime::testing::{LEVEL, first_team, fixture_pack};

    const OWNER: Uid = Uid(1);
    const ACTIVITY: u32 = 5002;
    const SCHEDULE: u32 = 5_002_001;
    const INDEX: u32 = 7;
    const DUNGEON: DungeonId = DungeonId(6131);
    const ELEMENT_DUNGEON: DungeonId = DungeonId(4028);
    const OTHER_DUNGEON: DungeonId = DungeonId(6132);
    /// The minimal pack's only trial row, lending the fixture avatar `first_team` fields.
    const TRIAL: TrialId = TrialId(1);
    /// 2026-11-18 03:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DAY_MS: u64 = 86_400_000;

    struct Fixture {
        world: World,
        player: Entity,
        scene: Entity,
    }

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let activity = NewActivityRow {
            activity_id: ACTIVITY,
            activity_type: TypeName::Known(NewActivityType::TrialAvatar),
            ..NewActivityRow::default()
        };

        let schedule = TrialAvatarActivityRow {
            schedule_id: SCHEDULE,
            avatar_index_id_list: vec![INDEX],
            reward_id_list: vec![RewardId(0)],
        };

        let trial = TrialAvatarActivityDataRow {
            trial_avatar_index_id: INDEX,
            dungeon_id: DUNGEON,
            trial_avatar_id: TRIAL.0,
            battle_avatars_list: TRIAL.0.to_string(),
        };

        pack.set_activity(ActivityTables {
            activities: Table::from_rows("activities", vec![activity]).unwrap(),
            trial_avatar: TrialAvatarActivityTables {
                schedules: Table::from_rows("schedules", vec![schedule]).unwrap(),
                trials: Table::from_rows("trials", vec![trial]).unwrap(),
            },
            ..ActivityTables::default()
        });

        let dungeon = DungeonRow {
            id: DUNGEON,
            dungeon_type: "DUNGEON_ACTIVITY".to_owned(),
            play_type: "DUNGEON_PLAY_TYPE_TRIAL_AVATAR".to_owned(),
            ..DungeonRow::default()
        };

        let other = DungeonRow { id: OTHER_DUNGEON, ..DungeonRow::default() };
        let element = DungeonRow { id: ELEMENT_DUNGEON, ..DungeonRow::default() };
        let element_trial = DungeonElementChallengeRow {
            dungeon_id: ELEMENT_DUNGEON,
            trial_avatar_id: vec![TRIAL.0],
        };

        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", vec![dungeon, other, element]).unwrap(),
            element_trials: Table::from_rows("element trials", vec![element_trial]).unwrap(),
            ..DungeonTables::default()
        });

        pack
    }

    /// The owner with its first team and the activity open, a scene of `DUNGEON` for `INDEX`.
    fn fixture() -> Fixture {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_dungeon::PLUGIN);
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
        let envelope = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, OWNER, &envelope, WorldRole::Owner)
            .unwrap();
        first_team(&mut world, player);

        let entry = RawActivityEntry {
            id: SCHEDULE,
            ref_id: ACTIVITY,
            begin: NOW,
            end: UnixMillis(NOW.0 + DAY_MS),
            conditions: Vec::new(),
            payload: Vec::new(),
        };

        apply_calendar(&mut world, 1, [entry]);

        let scene = trial_scene(&mut world, DUNGEON);

        Fixture { world, player, scene }
    }

    /// An instance of `dungeon` holding the trial context of `INDEX`.
    fn trial_scene(world: &mut World, dungeon: DungeonId) -> Entity {
        let def = DungeonDef::resolve(world.resource::<GameData>(), dungeon).unwrap();
        let context = ActivityDungeon::TrialAvatar { index: INDEX };

        world
            .spawn((DungeonScene::new(def, OWNER, None), context))
            .id()
    }

    fn quest_trial(fixture: &mut Fixture) {
        let quest = TrialGrant::Quest { main: MainQuestId(306), quest: QuestId(30602) };
        let granted = trial::grant(
            &mut fixture.world,
            fixture.player,
            TRIAL,
            quest,
            GrantMode::Force,
        );
        granted.unwrap().unwrap();
    }

    /// A plain instance of `dungeon`, no activity's.
    fn plain_scene(world: &mut World, dungeon: DungeonId) -> Entity {
        let scene = trial_scene(world, dungeon);
        world.entity_mut(scene).remove::<ActivityDungeon>();

        scene
    }

    fn lent(fixture: &Fixture) -> Vec<Guid> {
        lent_by(fixture, GRANT)
    }

    fn lent_by(fixture: &Fixture, grant: TrialGrant) -> Vec<Guid> {
        let world = &fixture.world;
        let lent = |(guid, avatar): (Guid, Entity)| {
            let held = world.get::<TrialAvatar>(avatar)?;
            (held.grant == grant).then_some(guid)
        };

        trial::trial_avatars(world, fixture.player)
            .into_iter()
            .filter_map(lent)
            .collect()
    }

    fn settled(fixture: &Fixture, outcome: DungeonOutcome) -> DungeonSettled {
        DungeonSettled {
            scene: fixture.scene,
            dungeon_id: DUNGEON,
            result: SettleResult {
                outcome,
                use_time: Duration::from_secs(60),
                close_at: NOW,
                creator: OWNER,
                fail_conds: Vec::new(),
            },
            players: Vec::new(),
        }
    }

    #[test]
    fn the_entry_lends_the_index_team_and_the_recall_gives_the_players_team_back() {
        let mut fixture = fixture();
        let player = fixture.player;
        let own = fixture.world.get::<ActiveTeam>(player).unwrap().clone();

        lend(&mut fixture.world, player, INDEX);
        let lent_team = lent(&fixture);
        let specified = is_specified(&fixture.world, player);
        recall(&mut fixture.world, player);

        assert_eq!(lent_team.len(), 1);
        assert!(specified);
        assert!(lent(&fixture).is_empty());
        assert!(!is_specified(&fixture.world, player));
        assert_eq!(fixture.world.get::<ActiveTeam>(player), Some(&own));
    }

    #[test]
    fn an_element_trial_lends_its_row_s_team_until_the_player_leaves() {
        let mut fixture = fixture();
        let player = fixture.player;
        let own = fixture.world.get::<ActiveTeam>(player).unwrap().clone();
        let element = plain_scene(&mut fixture.world, ELEMENT_DUNGEON);

        lend_on_entry(&mut fixture.world, player, element);
        let lent_team = lent_by(&fixture, TrialGrant::ElementTrial);
        let team = fixture.world.get::<ActiveTeam>(player).unwrap().clone();
        recall(&mut fixture.world, player);

        assert_eq!(lent_team.len(), 1);
        assert_eq!(team.avatars.len(), 1);
        assert_ne!(team, own);
        assert!(lent_by(&fixture, TrialGrant::ElementTrial).is_empty());
        assert!(!is_specified(&fixture.world, player));
        assert_eq!(fixture.world.get::<ActiveTeam>(player), Some(&own));
    }

    #[test]
    fn a_dungeon_that_lends_nobody_keeps_the_player_s_team() {
        let mut fixture = fixture();
        let plain = plain_scene(&mut fixture.world, OTHER_DUNGEON);

        lend_on_entry(&mut fixture.world, fixture.player, plain);

        assert!(!is_specified(&fixture.world, fixture.player));
    }

    #[test]
    fn a_won_trial_dungeon_marks_its_index_for_its_creator_and_a_lost_one_nothing() {
        let mut fixture = fixture();
        lend(&mut fixture.world, fixture.player, INDEX);

        let lost = settled(&fixture, DungeonOutcome::Fail(FailReason::AllDead));
        let won = settled(&fixture, DungeonOutcome::Success);
        let lost = settle_detail(&mut fixture.world, &lost);
        let won = settle_detail(&mut fixture.world, &won);

        let notify = TrialAvatarFirstPassDungeonNotify {
            trial_avatar_index_id: INDEX,
            ..TrialAvatarFirstPassDungeonNotify::default()
        };

        assert_eq!(lost, None);
        assert_eq!(won, Some(Detail::TrialAvatarFirstPassDungeonNotify(notify)));
    }

    #[test]
    fn a_quest_trial_of_a_lent_avatar_refuses_the_start() {
        let mut fixture = fixture();
        let start = |fixture: &Fixture| {
            let activity = ActivityId(ACTIVITY);
            start_trial_avatar(&fixture.world, fixture.player, OWNER, activity, INDEX)
        };

        let free = start(&fixture);
        quest_trial(&mut fixture);
        let held = start(&fixture);

        assert!(free.is_ok());
        assert_eq!(held, Err(Retcode::FAIL));
    }

    #[test]
    fn a_failed_lend_drops_the_trial_context_so_a_win_marks_nothing() {
        let mut fixture = fixture();
        quest_trial(&mut fixture);

        lend_on_entry(&mut fixture.world, fixture.player, fixture.scene);
        let won = settled(&fixture, DungeonOutcome::Success);
        let won = settle_detail(&mut fixture.world, &won);

        assert!(lent(&fixture).is_empty());
        assert!(
            fixture
                .world
                .get::<ActivityDungeon>(fixture.scene)
                .is_none()
        );
        assert_eq!(won, None);
    }

    #[test]
    fn a_login_inside_the_trial_dungeon_names_its_index_and_elsewhere_nothing() {
        let mut fixture = fixture();
        let plain = plain_scene(&mut fixture.world, OTHER_DUNGEON);
        let stand_in = |world: &mut World, player: Entity, scene: Entity| {
            let scene_id = world.get::<DungeonScene>(scene).unwrap().def.scene_id;
            let kind = SceneKind::Dungeon;
            world
                .entity_mut(player)
                .insert(ScenePresence { scene, scene_id, kind });
        };

        let nowhere = index_notify(&fixture.world, fixture.player);
        stand_in(&mut fixture.world, fixture.player, plain);
        let in_plain = index_notify(&fixture.world, fixture.player);
        stand_in(&mut fixture.world, fixture.player, fixture.scene);
        let in_trial = index_notify(&fixture.world, fixture.player);

        assert_eq!(nowhere, None);
        assert_eq!(in_plain, None);
        let notify = TrialAvatarInDungeonIndexNotify {
            trial_avatar_index_id: INDEX,
            ..TrialAvatarInDungeonIndexNotify::default()
        };

        assert_eq!(in_trial, Some(notify));
    }

    #[test]
    fn an_entered_dungeon_that_is_no_trial_dungeon_loses_the_trial_context() {
        let mut fixture = fixture();
        let other = trial_scene(&mut fixture.world, OTHER_DUNGEON);

        let kept = keep_trial_context(&mut fixture.world, fixture.scene);
        let dropped = keep_trial_context(&mut fixture.world, other);

        assert_eq!(kept, Ok(()));
        assert_eq!(dropped, Err(Retcode::FAIL));
        assert!(
            fixture
                .world
                .get::<ActivityDungeon>(fixture.scene)
                .is_some()
        );
        assert!(fixture.world.get::<ActivityDungeon>(other).is_none());
    }
}
