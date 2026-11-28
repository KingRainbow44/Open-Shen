//! The Theater's acts: 29804 into the act's dungeon, 23111 out of it, and its settle info.

use open_shen_ecs::prelude::*;
use open_shen_feature_role_combat::{ActOutcome, act_dungeon, on_act_settled};
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_proto::game::{
    RoleCombatQuitStageReq, RoleCombatQuitStageRsp, RoleCombatStartFightReq,
    RoleCombatStartFightRsp,
};
use open_shen_types::{DungeonId, Retcode};
use open_shen_world_dungeon::{
    DungeonOutcome, DungeonScene, DungeonSettled, EnterPlan, QuitReason, dungeon_of, enter,
    enter_from, quit,
};
use tracing::debug;

const ROLE_COMBAT_DUNGEON: &str = "DUNGEON_ROLE_COMBAT";
const LOUNGE_DUNGEON: &str = "DUNGEON_ROLE_COMBAT_REST";

pub(super) fn register(r: &mut Registrar) {
    r.on_request(start_fight);
    r.on_request(quit_stage);
}

/// 29804: the act's dungeon from feature-role-combat, entered at its born point from here.
fn start_fight(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatStartFightReq,
) -> RoleCombatStartFightRsp {
    let entered = act_dungeon(world, ctx.player)
        .and_then(|dungeon_id| enter_act(world, ctx.player, dungeon_id));
    if let Err(retcode) = &entered {
        debug!("{} cannot start an act: {retcode:?}", ctx.uid);
    }

    RoleCombatStartFightRsp {
        retcode: entered.map_or_else(|retcode| retcode.0, |()| Retcode::SUCC.0),
        ..RoleCombatStartFightRsp::default()
    }
}

/// From the lounge every quit of the act re-enters it; elsewhere it returns where the player stood.
fn enter_act(world: &mut World, player: Entity, dungeon_id: DungeonId) -> Result<(), Retcode> {
    let entered = if stands_in(world, player, LOUNGE_DUNGEON) {
        enter_from(world, player, dungeon_id)
    } else {
        let plan = EnterPlan {
            dungeon_id,
            entry_point: None,
            arrival: None,
            players: vec![player],
        };
        enter(world, plan)
    };

    entered.map(|_| ()).map_err(|error| error.retcode())
}

/// 23111: the 7.2 client sends no dungeon quit after 21673, so the act is left from here.
fn quit_stage(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatQuitStageReq,
) -> RoleCombatQuitStageRsp {
    if stands_in(world, ctx.player, ROLE_COMBAT_DUNGEON)
        && let Err(error) = quit(world, ctx.player, QuitReason::Client)
    {
        debug!("{} stays in the act: {error}", ctx.uid);
    }

    RoleCombatQuitStageRsp {
        retcode: Retcode::SUCC.0,
        ..RoleCombatQuitStageRsp::default()
    }
}

fn stands_in(world: &World, player: Entity, dungeon_type: &str) -> bool {
    let Some(instance) =
        dungeon_of(world, player).and_then(|scene| world.get::<DungeonScene>(scene))
    else {
        return false;
    };
    let data = &world.resource::<GameData>().0;
    data.dungeon()
        .dungeons
        .get(instance.def.id)
        .is_some_and(|row| row.dungeon_type == dungeon_type)
}

/// The creator's act settle, when the dungeon is a Theater one and a run is going.
pub(super) fn settle_detail(world: &mut World, settled: &DungeonSettled) -> Option<Detail> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().dungeons.get(settled.dungeon_id)?;
    if row.dungeon_type != ROLE_COMBAT_DUNGEON {
        return None;
    }
    let player = world
        .resource::<PlayerIndex>()
        .get(settled.result.creator)?;

    let outcome = match settled.result.outcome {
        DungeonOutcome::Success => ActOutcome::Success,
        DungeonOutcome::Fail(_) => ActOutcome::Fail,
        DungeonOutcome::Cancel => ActOutcome::Cancel,
    };
    let use_time = u32::try_from(settled.result.use_time.as_secs()).unwrap_or(u32::MAX);
    let info = on_act_settled(world, player, outcome, use_time)?;

    Some(Detail::RoleCombatSettleInfo(info))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_proto::Command;
    use open_shen_proto::game::role_combat_avatar_pick::Detail as PickDetail;
    use open_shen_proto::game::{RoleCombatAvatarPick, RoleCombatSelectAvatarReq};
    use open_shen_resources::{
        DungeonRow, DungeonTables, LocalTime, MultiTable, ResourcePack, RoleCombatActRow,
        RoleCombatAvatarConfigRow, RoleCombatScheduleRow, RoleCombatTables, SceneRow, SceneTables,
        Table,
    };
    use open_shen_types::{AvatarId, ClientSeq, DungeonId, SceneId, SceneType, Uid, UnixMillis};
    use open_shen_world_dungeon::{FailReason, ReturnPoint, SettleResult};
    use open_shen_world_scene::enter::{Entering, ScenePresence};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::location::PlayerLocation;
    use open_shen_world_scene::scene::{SceneLayouts, get_or_spawn_scene_of_kind, scene_entity};

    use super::*;
    use crate::runtime::testing::{LEVEL, first_team, fixture_pack, scene_three_preset};

    const OWNER: Uid = Uid(1);
    /// 2026-11-18 03:00 UTC, inside the fixture season.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DIFFICULTY: u32 = 127;
    /// The minimal pack's hero, which `first_team` obtains.
    const HERO: AvatarId = AvatarId(10_000_901);
    const SCHEDULE: u32 = 31;
    const ACT: DungeonId = DungeonId(149);
    /// The minimal pack's dungeon scene, which the act dungeon borrows.
    const ACT_SCENE: SceneId = SceneId(1001);
    const LOUNGE_SCENE: SceneId = SceneId(48_000);
    const REST: DungeonId = DungeonId(156);
    const TOWER: DungeonId = DungeonId(3100);
    const TRIAL: DungeonId = DungeonId(2181);
    const PLAIN: DungeonId = DungeonId(2);

    struct Fixture {
        registry: Arc<Registry>,
        world: World,
        player: Entity,
    }

    fn pack(acts: Vec<RoleCombatActRow>) -> ResourcePack {
        let mut pack = fixture_pack();
        let schedule = RoleCombatScheduleRow {
            schedule_id: SCHEDULE,
            begin_time: LocalTime::parse("2026-11-01 04:00:00").unwrap(),
            end_time: LocalTime::parse("2026-12-01 03:59:59").unwrap(),
            difficulty_ids: vec![DIFFICULTY],
            avatar_config_id: 1,
        };
        let config = RoleCombatAvatarConfigRow {
            avatar_config_id: 1,
            trial_ids: Vec::new(),
        };
        pack.set_role_combat(RoleCombatTables {
            schedules: Table::from_rows("schedules", vec![schedule]).unwrap(),
            avatar_configs: Table::from_rows("avatar configs", vec![config]).unwrap(),
            acts: MultiTable::from_rows("acts", acts),
        });

        let dungeon = |id, scene_id, dungeon_type: &str| DungeonRow {
            id,
            scene_id,
            dungeon_type: dungeon_type.to_owned(),
            ..DungeonRow::default()
        };
        let dungeons = vec![
            dungeon(ACT, ACT_SCENE, "DUNGEON_ROLE_COMBAT"),
            dungeon(REST, LOUNGE_SCENE, "DUNGEON_ROLE_COMBAT_REST"),
            dungeon(TOWER, ACT_SCENE, "DUNGEON_TOWER"),
            dungeon(TRIAL, ACT_SCENE, "DUNGEON_ACTIVITY"),
            dungeon(PLAIN, LOUNGE_SCENE, "DUNGEON_FIGHT"),
        ];
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
            ..DungeonTables::default()
        });

        let scene = |id, scene_type| SceneRow {
            id,
            scene_type,
            ..SceneRow::default()
        };
        let scenes = vec![
            scene(SceneId(3), SceneType::World),
            scene(ACT_SCENE, SceneType::Dungeon),
            scene(LOUNGE_SCENE, SceneType::Dungeon),
        ];
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            ..SceneTables::default()
        });
        pack
    }

    /// The owner with the hero in scene 3, before any cast pick; `acts` is the act table.
    fn fixture_with(acts: Vec<RoleCombatActRow>) -> Fixture {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_dungeon::PLUGIN);
        registrar.add(open_shen_feature_role_combat::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack(acts)),
            now: NOW,
        };
        let preset = scene_three_preset("");
        let mut world = registry
            .new_world(&init, &|world| preset.insert(world))
            .world;
        let mut layouts = (*world.resource::<SceneLayouts>().0).clone();
        layouts.insert(ACT_SCENE, layouts[&SceneId(3)]);
        layouts.insert(LOUNGE_SCENE, layouts[&SceneId(3)]);
        world.insert_resource(SceneLayouts(Arc::new(layouts)));
        let player = registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        first_team(&mut world, player);
        stand_in_scene_three(&mut world, player);

        Fixture {
            registry,
            world,
            player,
        }
    }

    fn fixture() -> Fixture {
        fixture_with(Vec::new())
    }

    fn stand_in_scene_three(world: &mut World, player: Entity) {
        let scene = get_or_spawn_scene_of_kind(world, SceneId(3), SceneKind::BigWorld).unwrap();
        let presence = ScenePresence {
            scene,
            scene_id: SceneId(3),
            kind: SceneKind::BigWorld,
        };
        world
            .entity_mut(player)
            .insert((presence, PlayerLocation::default()));
    }

    fn started() -> Fixture {
        started_with(Vec::new())
    }

    /// Starts a run of the hero through the registered 5537 handler.
    fn started_with(acts: Vec<RoleCombatActRow>) -> Fixture {
        let mut fixture = fixture_with(acts);
        let pick = RoleCombatAvatarPick {
            detail: Some(PickDetail::AvatarId(HERO.0)),
            ..RoleCombatAvatarPick::default()
        };
        let req = RoleCombatSelectAvatarReq {
            pick_list: vec![pick],
            difficulty_id: DIFFICULTY,
            ..RoleCombatSelectAvatarReq::default()
        };
        let ctx = HandlerCtx {
            uid: OWNER,
            player: fixture.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };

        let registry = fixture.registry.clone();
        let Some(Handler::Notify(handler)) = registry.handler(RoleCombatSelectAvatarReq::KIND)
        else {
            panic!("no notify handler for the cast pick");
        };
        handler(&mut fixture.world, &ctx, req.into());

        fixture
    }

    fn settle(
        fixture: &mut Fixture,
        dungeon_id: DungeonId,
        outcome: DungeonOutcome,
    ) -> Option<Detail> {
        let settled = DungeonSettled {
            scene: fixture.world.spawn_empty().id(),
            dungeon_id,
            result: SettleResult {
                outcome,
                use_time: Duration::from_secs(95),
                close_at: NOW,
                creator: OWNER,
                fail_conds: Vec::new(),
            },
            players: Vec::new(),
        };

        settle_detail(&mut fixture.world, &settled)
    }

    #[test]
    fn a_won_act_in_a_theater_dungeon_attaches_the_settle_info() {
        let mut fixture = started();

        let detail = settle(&mut fixture, ACT, DungeonOutcome::Success);

        let Some(Detail::RoleCombatSettleInfo(info)) = detail else {
            panic!("no Theater settle info: {detail:?}");
        };
        assert_eq!((info.difficulty_id, info.use_time), (DIFFICULTY, 95));
    }

    #[test]
    fn a_lost_or_cancelled_act_attaches_nothing() {
        let mut fixture = started();

        let lost = settle(&mut fixture, ACT, DungeonOutcome::Fail(FailReason::AllDead));
        let quit = settle(&mut fixture, ACT, DungeonOutcome::Cancel);

        assert_eq!(lost, None);
        assert_eq!(quit, None);
    }

    #[test]
    fn the_rest_tower_trial_and_plain_dungeons_get_no_theater_info_during_a_run() {
        let mut fixture = started();

        for dungeon_id in [REST, TOWER, TRIAL, PLAIN] {
            let detail = settle(&mut fixture, dungeon_id, DungeonOutcome::Success);

            assert_eq!(detail, None, "{dungeon_id:?}");
        }
    }

    #[test]
    fn a_won_act_outside_a_run_attaches_nothing() {
        let mut fixture = fixture();

        assert_eq!(settle(&mut fixture, ACT, DungeonOutcome::Success), None);
    }

    fn act(schedule_id: u32, dungeon_id: Option<DungeonId>) -> RoleCombatActRow {
        RoleCombatActRow {
            schedule_id,
            difficulty_id: DIFFICULTY,
            act_index: 1,
            level_id: 901,
            scene_id: SceneId(48_001),
            dungeon_id,
            ..RoleCombatActRow::default()
        }
    }

    /// Runs the registered handler of `req`, as the client sent it, and decodes its answer.
    fn request<Q: Command, P: Command>(fixture: &mut Fixture, req: Q) -> P {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: fixture.player,
            client_seq: ClientSeq(2),
            sent_ms: None,
        };
        let registry = fixture.registry.clone();
        let Some(Handler::Request(handler)) = registry.handler(Q::KIND) else {
            panic!("no request handler for {:?}", Q::KIND);
        };

        let packet = handler(&mut fixture.world, &ctx, req.into());

        P::try_from(packet).unwrap_or_else(|_| panic!("the response is not the one asked for"))
    }

    fn heading(fixture: &Fixture) -> Option<DungeonId> {
        fixture
            .world
            .get::<Entering>(fixture.player)
            .and_then(|entering| entering.dest.dungeon)
    }

    /// 29804 through the registry: its retcode and the dungeon the player is heading to.
    fn start_fight_in(fixture: &mut Fixture) -> (i32, Option<DungeonId>) {
        let rsp: RoleCombatStartFightRsp = request(fixture, RoleCombatStartFightReq::default());

        (rsp.retcode, heading(fixture))
    }

    /// Enters `dungeon_id` from scene 3 and arrives in it.
    fn stand_in(fixture: &mut Fixture, dungeon_id: DungeonId) -> Entity {
        let plan = EnterPlan {
            dungeon_id,
            entry_point: None,
            arrival: None,
            players: vec![fixture.player],
        };
        let scene = enter(&mut fixture.world, plan).unwrap();

        arrive(fixture);
        scene
    }

    /// Ends the transfer under way by hand, leaving the player in its scene as an arrival does.
    fn arrive(fixture: &mut Fixture) {
        let entering = fixture
            .world
            .get::<Entering>(fixture.player)
            .copied()
            .unwrap();
        let scene_id = entering.dest.scene_id;
        let scene = scene_entity(&fixture.world, scene_id).unwrap();
        let presence = ScenePresence {
            scene,
            scene_id,
            kind: SceneKind::Dungeon,
        };

        let mut player = fixture.world.entity_mut(fixture.player);
        player.remove::<Entering>();
        player.insert(presence);
    }

    #[test]
    fn starting_a_fight_enters_the_dungeon_of_the_run_s_act() {
        let mut fixture = started_with(vec![act(SCHEDULE, None), act(SCHEDULE, Some(ACT))]);

        let started = start_fight_in(&mut fixture);

        assert_eq!(started, (Retcode::SUCC.0, Some(ACT)));
    }

    #[test]
    fn starting_a_fight_without_an_act_row_or_a_run_is_refused() {
        let mut no_row = started();
        let mut no_run = fixture_with(vec![act(SCHEDULE, Some(ACT))]);

        for fixture in [&mut no_row, &mut no_run] {
            let started = start_fight_in(fixture);

            assert_eq!(started, (Retcode::FAIL.0, None));
        }
    }

    #[test]
    fn starting_a_fight_with_only_another_season_s_act_is_refused() {
        let mut fixture = started_with(vec![act(SCHEDULE - 1, Some(ACT))]);

        assert_eq!(start_fight_in(&mut fixture), (Retcode::FAIL.0, None));
    }

    #[test]
    fn a_fight_started_in_the_lounge_leaves_it_and_every_quit_comes_back() {
        let mut fixture = started_with(vec![act(SCHEDULE, Some(ACT))]);
        let lounge = stand_in(&mut fixture, REST);
        let back = fixture.world.get::<ReturnPoint>(fixture.player).copied();

        let started = start_fight_in(&mut fixture);

        assert_eq!(started, (Retcode::SUCC.0, Some(ACT)));
        let instance = fixture.world.get::<DungeonScene>(lounge).unwrap();
        assert!(instance.players.is_empty());
        assert_eq!(
            fixture.world.get::<ReturnPoint>(fixture.player).copied(),
            back
        );

        arrive(&mut fixture);
        let rsp: RoleCombatQuitStageRsp = request(&mut fixture, RoleCombatQuitStageReq::default());

        assert_eq!(
            (rsp.retcode, heading(&fixture)),
            (Retcode::SUCC.0, Some(REST))
        );
        assert_eq!(
            fixture.world.get::<ReturnPoint>(fixture.player).copied(),
            back
        );
    }

    #[test]
    fn a_fight_started_in_another_dungeon_passes_on_its_refusal() {
        let mut fixture = started_with(vec![act(SCHEDULE, Some(ACT))]);
        stand_in(&mut fixture, PLAIN);

        let started = start_fight_in(&mut fixture);

        assert_eq!(started, (Retcode::DUNGEON_ENTER_FAIL.0, None));
    }

    #[test]
    fn a_stage_quit_outside_an_act_succeeds_and_moves_nothing() {
        let mut fixture = started();
        stand_in(&mut fixture, PLAIN);

        let rsp: RoleCombatQuitStageRsp = request(&mut fixture, RoleCombatQuitStageReq::default());

        assert_eq!((rsp.retcode, heading(&fixture)), (Retcode::SUCC.0, None));
    }
}
