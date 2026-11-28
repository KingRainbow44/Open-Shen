//! Stygian Onslaught's team confirm into its dungeon, and its settled fights back to 062.

use std::collections::HashMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::ley_line::{LeyLineFight, fight_lost, fight_won, start_ley_line};
use open_shen_proto::game::{LeyLineChallengeConfirmTeamReq, LeyLineChallengeConfirmTeamRsp};
use open_shen_types::{PointId, Retcode};
use open_shen_world_dungeon::{
    DungeonOutcome, DungeonPhase, DungeonScene, DungeonSettled, dungeon_of,
};
use open_shen_world_group::challenge::ChallengeStarted;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use tracing::debug;

use super::dungeon::enter_activity_dungeon;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.init_resource::<DespawnedFights>();
        // Ahead of world-dungeon's hook, whose settle event arrives once the scene is gone.
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.despawning.insert(0, keep_despawned_fight);
    });
    r.on_request(confirm_team);
    r.on_event(on_challenge_started);
    r.on_event(on_dungeon_settled);
}

/// The scene clock at the first challenge start of the instance's current attempt.
#[derive(Component, Clone, Copy, Debug)]
struct FightStartedMs(u64);

/// Fights of scenes that despawned mid-run, a teleport or logout out, kept for their settle.
#[derive(Resource, Default)]
struct DespawnedFights(HashMap<Entity, LeyLineFight>);

/// Point 0, so leaving returns where the player stood.
fn confirm_team(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LeyLineChallengeConfirmTeamReq,
) -> LeyLineChallengeConfirmTeamRsp {
    let start =
        refuse_from_here(world, ctx.player).and_then(|()| start_ley_line(world, ctx.player, &req));
    let entered =
        start.and_then(|start| enter_activity_dungeon(world, ctx.player, start, PointId(0)));
    let retcode = match entered {
        Ok(_) => Retcode::SUCC,
        Err(retcode) => {
            debug!(
                "{} cannot start the ley line challenge: {retcode:?}",
                ctx.uid
            );
            retcode
        }
    };

    LeyLineChallengeConfirmTeamRsp {
        retcode: retcode.0,
        ..LeyLineChallengeConfirmTeamRsp::default()
    }
}

/// The mode's own refusals for a confirm from inside its fight or from a co-op world.
fn refuse_from_here(world: &World, player: Entity) -> Result<(), Retcode> {
    let scene = dungeon_of(world, player);
    let context = scene.and_then(|scene| world.get::<ActivityDungeon>(scene));
    if matches!(context, Some(ActivityDungeon::LeyLine(_))) {
        return Err(Retcode::IN_LEY_LINE_CHALLENGE);
    }
    if world.resource::<PlayerIndex>().len() > 1 {
        return Err(Retcode::LEY_LINE_CHALLENGE_MULTI_PLAYER_SINGLE_ENTER);
    }

    Ok(())
}

fn on_challenge_started(world: &mut World, event: &ChallengeStarted) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    let context = world.get::<ActivityDungeon>(scene);
    if !matches!(context, Some(ActivityDungeon::LeyLine(_))) {
        return;
    }

    let attempt_ms = world
        .get::<DungeonScene>(scene)
        .and_then(|instance| instance.started_ms);
    let fight_ms = world.get::<FightStartedMs>(scene).map(|started| started.0);
    // Kept for this attempt; a restart begins a later attempt, which makes the old start stale.
    if fight_ms.is_some_and(|fight_ms| Some(fight_ms) >= attempt_ms) {
        return;
    }

    let now_ms = world
        .get::<PausableClock>(scene)
        .map_or(0, PausableClock::now_ms);
    world.entity_mut(scene).insert(FightStartedMs(now_ms));
}

/// From the attempt's first challenge start when one was seen, else from the instance start.
fn clear_time(use_time: Duration, attempt_ms: Option<u64>, fight_ms: Option<u64>) -> Duration {
    match (attempt_ms, fight_ms) {
        (Some(attempt_ms), Some(fight_ms)) if fight_ms >= attempt_ms => {
            use_time.saturating_sub(Duration::from_millis(fight_ms - attempt_ms))
        }
        _ => use_time,
    }
}

fn keep_despawned_fight(world: &mut World, scene: Entity) {
    let running = world
        .get::<DungeonScene>(scene)
        .is_some_and(|instance| instance.phase == DungeonPhase::Running);
    let context = world.get::<ActivityDungeon>(scene).filter(|_| running);
    let Some(ActivityDungeon::LeyLine(fight)) = context.cloned() else {
        return;
    };

    world
        .resource_mut::<DespawnedFights>()
        .0
        .insert(scene, fight);
}

/// Only the confirming player settles until co-op is designed.
fn on_dungeon_settled(world: &mut World, event: &DungeonSettled) {
    let kept = world
        .resource_mut::<DespawnedFights>()
        .0
        .remove(&event.scene);
    let fight = match world.get::<ActivityDungeon>(event.scene) {
        Some(ActivityDungeon::LeyLine(fight)) => Some(fight.clone()),
        _ => kept,
    };
    let Some(fight) = fight else {
        return;
    };
    let creator = event.result.creator;
    let settled = event.players.iter().any(|settle| settle.uid == creator);
    let player = world.resource::<PlayerIndex>().get(creator);
    let Some(player) = player.filter(|_| settled) else {
        return;
    };

    if event.result.outcome != DungeonOutcome::Success {
        fight_lost(world, player, &fight);
        return;
    }

    let attempt_ms = world
        .get::<DungeonScene>(event.scene)
        .and_then(|instance| instance.started_ms);
    let fight_ms = world
        .get::<FightStartedMs>(event.scene)
        .map(|started| started.0);
    let use_time = clear_time(event.result.use_time, attempt_ms, fight_ms);
    let cost_time_s = u32::try_from(use_time.as_secs()).unwrap_or(u32::MAX);
    fight_won(world, player, &fight, cost_time_s);
    // Republished so a friend's profile shows the new best clear.
    #[cfg(feature = "feature-social")]
    crate::multi::social::mark_changed(world, player);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_feature_activity::{ActivityId, RawActivityEntry, apply_calendar};
    use open_shen_proto::game::LeyLineChallengeSettleNotify;
    use open_shen_resources::{
        ActivityTables, DungeonRow, DungeonTables, NewActivityRow, NewActivityType, ResourcePack,
        Table, TypeName,
    };
    use open_shen_types::{DungeonId, Uid, UnixMillis};
    use open_shen_world_dungeon::{
        DungeonDef, FailReason, PlayerSettle, PlayerStats, SettleResult,
    };
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::despawn_scene;

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack};

    const OWNER: Uid = Uid(1);
    const GUEST: Uid = Uid(2);
    const LEY_LINE: u32 = 5269;
    const SEASON: u32 = 5_269_013;
    const DUNGEON: DungeonId = DungeonId(20_000);
    /// 2026-11-18 03:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DAY_MS: u64 = 86_400_000;

    struct Fixture {
        world: World,
        registry: Arc<Registry>,
        owner: Entity,
        scene: Entity,
    }

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let activity = NewActivityRow {
            activity_id: LEY_LINE,
            activity_type: TypeName::Known(NewActivityType::LeyLineChallenge),
            ..NewActivityRow::default()
        };
        pack.set_activity(ActivityTables {
            activities: Table::from_rows("activities", vec![activity]).unwrap(),
            ..ActivityTables::default()
        });
        let dungeon = DungeonRow {
            id: DUNGEON,
            ..DungeonRow::default()
        };
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", vec![dungeon]).unwrap(),
            ..DungeonTables::default()
        });
        pack
    }

    fn fight() -> LeyLineFight {
        LeyLineFight {
            activity: ActivityId(LEY_LINE),
            schedule_id: SEASON,
            difficulty: 1,
            teams: Vec::new(),
        }
    }

    /// The owner with the activity open, and a scene of `DUNGEON` holding `fight`.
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
        let owner = registry
            .restore_player(&mut world, OWNER, &envelope, WorldRole::Owner)
            .unwrap();

        let entry = RawActivityEntry {
            id: SEASON,
            ref_id: LEY_LINE,
            begin: NOW,
            end: UnixMillis(NOW.0 + DAY_MS),
            conditions: Vec::new(),
            payload: Vec::new(),
        };
        apply_calendar(&mut world, 1, [entry]);

        let def = DungeonDef::resolve(world.resource::<GameData>(), DUNGEON).unwrap();
        let context = ActivityDungeon::LeyLine(fight());
        let scene = world
            .spawn((DungeonScene::new(def, OWNER, None), context))
            .id();
        world.resource_mut::<Outbox>().take();

        Fixture {
            world,
            registry,
            owner,
            scene,
        }
    }

    fn join_guest(fixture: &mut Fixture) {
        let envelope = SaveEnvelope::default();
        fixture
            .registry
            .restore_player(&mut fixture.world, GUEST, &envelope, WorldRole::Guest)
            .unwrap();
    }

    fn settled(fixture: &Fixture, outcome: DungeonOutcome, uids: &[Uid]) -> DungeonSettled {
        let player = |uid: &Uid| PlayerSettle {
            uid: *uid,
            stats: PlayerStats::default(),
        };
        DungeonSettled {
            scene: fixture.scene,
            dungeon_id: DUNGEON,
            result: SettleResult {
                outcome,
                use_time: Duration::from_secs(90),
                close_at: NOW,
                creator: OWNER,
                fail_conds: Vec::new(),
            },
            players: uids.iter().map(player).collect(),
        }
    }

    /// (recipient, `is_succ`, `is_new_record`, `cost_time`) of each settle notify sent.
    fn settles(fixture: &mut Fixture) -> Vec<(Recipient, bool, bool, u32)> {
        let sent = fixture.world.resource_mut::<Outbox>().take();
        let row = |out: Outbound| {
            let notify = LeyLineChallengeSettleNotify::try_from(out.packet).ok()?;
            let record = notify.team_record.unwrap_or_default();
            Some((
                out.to,
                notify.is_succ,
                notify.is_new_record,
                record.cost_time,
            ))
        };

        sent.into_iter().filter_map(row).collect()
    }

    fn to_owner() -> Recipient {
        Recipient::Player(OWNER)
    }

    #[test]
    fn the_clear_time_runs_from_the_attempt_first_challenge_start() {
        let use_time = Duration::from_secs(90);

        assert_eq!(
            clear_time(use_time, Some(1_000), Some(31_000)),
            Duration::from_secs(60)
        );
        assert_eq!(clear_time(use_time, Some(1_000), None), use_time);
        assert_eq!(clear_time(use_time, Some(1_000), Some(500)), use_time);
        assert_eq!(clear_time(use_time, None, Some(500)), use_time);
    }

    #[test]
    fn a_won_fight_settles_its_creator_with_a_kept_clear() {
        let mut fixture = fixture();
        let won = settled(&fixture, DungeonOutcome::Success, &[OWNER]);

        on_dungeon_settled(&mut fixture.world, &won);
        let first = settles(&mut fixture);
        on_dungeon_settled(&mut fixture.world, &won);
        let again = settles(&mut fixture);

        assert_eq!(first, [(to_owner(), true, true, 90)]);
        assert_eq!(again, [(to_owner(), true, false, 90)]);
    }

    #[test]
    fn a_lost_or_left_fight_settles_unsuccessful_and_keeps_nothing() {
        let mut fixture = fixture();
        let dead = DungeonOutcome::Fail(FailReason::AllDead);

        for outcome in [dead, DungeonOutcome::Cancel] {
            let lost = settled(&fixture, outcome, &[OWNER]);
            on_dungeon_settled(&mut fixture.world, &lost);
        }
        let lost = settles(&mut fixture);
        let won = settled(&fixture, DungeonOutcome::Success, &[OWNER]);
        on_dungeon_settled(&mut fixture.world, &won);

        assert_eq!(
            lost,
            [(to_owner(), false, false, 0), (to_owner(), false, false, 0)]
        );
        assert_eq!(settles(&mut fixture), [(to_owner(), true, true, 90)]);
    }

    #[test]
    fn a_fight_whose_scene_goes_with_its_last_player_settles_unsuccessful() {
        let mut fixture = fixture();
        let mut instance = fixture
            .world
            .get_mut::<DungeonScene>(fixture.scene)
            .unwrap();
        instance.phase = DungeonPhase::Running;
        instance.players = vec![OWNER];
        let mut react = fixture.registry.build_react();

        despawn_scene(&mut fixture.world, fixture.scene);
        let routes = fixture.registry.routes();
        settle(
            &mut fixture.world,
            routes,
            &mut react,
            SettleLimits::default(),
        );

        assert_eq!(settles(&mut fixture), [(to_owner(), false, false, 0)]);
    }

    #[test]
    fn a_guest_in_the_fight_is_not_settled() {
        let mut fixture = fixture();
        join_guest(&mut fixture);
        fixture.world.resource_mut::<Outbox>().take();
        let won = settled(&fixture, DungeonOutcome::Success, &[OWNER, GUEST]);

        on_dungeon_settled(&mut fixture.world, &won);

        assert_eq!(settles(&mut fixture), [(to_owner(), true, true, 90)]);
    }

    #[test]
    fn a_confirm_from_inside_the_fight_or_a_co_op_world_is_refused_with_the_mode_codes() {
        let mut fixture = fixture();
        let alone = refuse_from_here(&fixture.world, fixture.owner);
        let scene_id = fixture
            .world
            .get::<DungeonScene>(fixture.scene)
            .unwrap()
            .def
            .scene_id;
        let presence = ScenePresence {
            scene: fixture.scene,
            scene_id,
            kind: SceneKind::Dungeon,
        };
        fixture.world.entity_mut(fixture.owner).insert(presence);
        let inside = refuse_from_here(&fixture.world, fixture.owner);
        fixture
            .world
            .entity_mut(fixture.owner)
            .remove::<ScenePresence>();
        join_guest(&mut fixture);
        let co_op = refuse_from_here(&fixture.world, fixture.owner);

        assert_eq!(alone, Ok(()));
        assert_eq!(inside, Err(Retcode::IN_LEY_LINE_CHALLENGE));
        assert_eq!(
            co_op,
            Err(Retcode::LEY_LINE_CHALLENGE_MULTI_PLAYER_SINGLE_ENTER)
        );
    }
}
