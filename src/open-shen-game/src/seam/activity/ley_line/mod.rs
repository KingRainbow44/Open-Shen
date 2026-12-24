//! The ley line challenge: team confirm into its dungeon, reliquary claims and settled fights.

mod context;

use std::collections::HashMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::activities::ley_line::{
    LeyLineFight, claim_paid, end_reliquary_claim, fight_lost, fight_won, reliquary_claim,
    roll_reliquary_items, start_ley_line,
};
use open_shen_player_core::item::{ActionReason, check_loose, flush_item_notifies, grant};
use open_shen_proto::game::{
    ActionReasonType, ItemParam, LeyLineChallengeConfirmTeamReq, LeyLineChallengeConfirmTeamRsp,
    LeyLineChallengeTakeReliquaryRewardReq, LeyLineChallengeTakeReliquaryRewardRsp, ResinCostType,
};
use open_shen_types::{DropId, DungeonId, ItemCount, ItemLimitType, PointId, Retcode};
use open_shen_world_dungeon::def::StatueDef;
use open_shen_world_dungeon::{
    DungeonDef, DungeonOutcome, DungeonPhase, DungeonScene, DungeonSettled, dungeon_of,
};
use open_shen_world_gadget::interact::{InteractReward, ItemLimit};
use open_shen_world_gadget::loot::reward::{CONDENSED_ROLLS, ClaimCost, stand_in_cost};
use open_shen_world_group::challenge::ChallengeStarted;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use tracing::debug;

use crate::seam::dungeon::enter_activity_dungeon;
use crate::seam::interact::{check_claim_cost, pay_claim, reward_items};

const CLAIM_REASON: ActionReasonType = ActionReasonType::LEY_LINE_CHALLENGE;
/// The domain statue's limit type.
///
/// The claim's own is not known.
const CLAIM_ITEM_LIMIT: ItemLimitType = ItemLimitType::NORMAL_DUNGEON;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.init_resource::<DespawnedFights>();
        // Ahead of world-dungeon's hook, whose settle event arrives once the scene is gone.
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.despawning.insert(0, keep_despawned_fight);
        hooks.player_leaving.push(end_reliquary_claim);
    });

    r.on_request(confirm_team);
    r.on_request(take_reliquary_reward);
    r.on_event(on_challenge_started);
    r.on_event(on_dungeon_settled);
    r.on_event(context::on_arrived);
}

/// The scene clock at the first challenge start of the instance's current attempt.
#[derive(Component, Clone, Copy, Debug)]
struct FightStartedMs(u64);

/// Fights of scenes that despawned mid-run, a teleport or logout out, kept for their settle.
#[derive(Resource, Default)]
struct DespawnedFights(HashMap<Entity, LeyLineFight>);

/// Confirms the team into the dungeon at point 0, so leaving returns where the player stood.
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
        Ok(_) => {
            end_reliquary_claim(world, ctx.player);
            Retcode::SUCC
        }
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

/// Claims the picked domain's artifacts.
///
/// Rolls the domain's drop row, else its statue's drop, priced as that statue.
fn take_reliquary_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LeyLineChallengeTakeReliquaryRewardReq,
) -> LeyLineChallengeTakeReliquaryRewardRsp {
    let items = match claim_reliquary(world, ctx.player, req.resin_cost_type) {
        Ok(items) => items,
        Err(retcode) => {
            debug!(
                "{} cannot claim the ley line artifacts: {retcode:?}",
                ctx.uid
            );
            return LeyLineChallengeTakeReliquaryRewardRsp {
                retcode: retcode.0,
                ..LeyLineChallengeTakeReliquaryRewardRsp::default()
            };
        }
    };
    let item_param = |line: &ItemCount| ItemParam {
        item_id: line.item.0,
        count: line.count,
        ..ItemParam::default()
    };

    LeyLineChallengeTakeReliquaryRewardRsp {
        item_list: items.iter().map(item_param).collect(),
        ..LeyLineChallengeTakeReliquaryRewardRsp::default()
    }
}

/// Checks the cost, rolls the items, checks the bag, then pays and grants.
fn claim_reliquary(
    world: &mut World,
    player: Entity,
    cost_type: ResinCostType,
) -> Result<Vec<ItemCount>, Retcode> {
    let claim = reliquary_claim(world, player, cost_type)?;
    let statue = domain_statue(world, claim.dungeon_id)?;
    let cost = claim_cost(world, statue, cost_type)?;
    let payment =
        check_claim_cost(world, player, cost, CLAIM_REASON).map_err(|code| Retcode(code.0))?;

    let items = match &claim.drops {
        Some(drops) => {
            let mut rng = world.resource_mut::<WorldRng>();
            roll_reliquary_items(drops, |bound| rng.below(bound))
        }
        None => roll_statue_drop(world, player, statue.drop, cost_type)?,
    };

    if items.is_empty() {
        return Err(Retcode::FAIL);
    }

    let reason = ActionReason::limited(CLAIM_REASON, CLAIM_ITEM_LIMIT);
    check_loose(world, player, &items, reason).map_err(|code| Retcode(code.0))?;

    pay_claim(world, player, payment);
    grant(world, player, &items, reason);
    flush_item_notifies(world, player);
    claim_paid(world, player, statue.cost_count * claim_rolls(cost_type));

    Ok(items)
}

/// The domain's statue cost in original resin, or the stand-in its cost type replaces it with.
fn claim_cost(
    world: &World,
    statue: StatueDef,
    cost_type: ResinCostType,
) -> Result<ClaimCost, Retcode> {
    let original = ItemCount { item: statue.cost_item, count: statue.cost_count };
    if cost_type == ResinCostType::NORMAL {
        return Ok(ClaimCost::Items(original));
    }

    match stand_in_cost(world, cost_type, Some(original)) {
        Some(cost) => cost.map_err(|code| Retcode(code.0)),
        None => Err(Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR),
    }
}

/// Without a pack row: the domain statue's own roll, once, or `CONDENSED_ROLLS` for a stand-in.
fn roll_statue_drop(
    world: &mut World,
    player: Entity,
    drop: DropId,
    cost_type: ResinCostType,
) -> Result<Vec<ItemCount>, Retcode> {
    let roll = InteractReward::Drop {
        drop,
        count: claim_rolls(cost_type),
        owner_items: ItemLimit::None,
    };
    reward_items(world, player, &roll).map_err(|code| Retcode(code.0))
}

/// A stand-in pays `CONDENSED_ROLLS` claims, so it counts that many claims' resin too.
fn claim_rolls(cost_type: ResinCostType) -> u32 {
    if cost_type == ResinCostType::NORMAL {
        1
    } else {
        CONDENSED_ROLLS
    }
}

fn domain_statue(world: &World, dungeon_id: DungeonId) -> Result<StatueDef, Retcode> {
    let def = DungeonDef::resolve(world.resource::<GameData>(), dungeon_id).ok();
    def.and_then(|def| def.statue)
        .ok_or(Retcode::NOT_FOUND_CONFIG)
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
    use open_shen_player_core::item;
    use open_shen_proto::Command;
    use open_shen_proto::game::{
        LeyLineChallengeContextNotify, LeyLineChallengeSetReliquaryReq,
        LeyLineChallengeSetReliquaryRsp, LeyLineChallengeSettleNotify, LeyLineChallengeStage,
    };
    use open_shen_resources::{
        ActivityTables, ConstValueRow, ConstValues, CountRange, DropEntry, DropRow, DropTables,
        DungeonRow, DungeonTables, ItemTables, LeyLineDifficultyRow, LeyLineDropItem,
        LeyLineReliquaryDropRow, LeyLineReliquaryRow, LeyLineScheduleRow, LeyLineTables, LocalTime,
        MaterialRow, NewActivityRow, NewActivityType, ResourcePack, Table, TypeName,
    };
    use open_shen_types::{ClientSeq, DropId, ItemId, ItemType, SceneId, Uid, UnixMillis};
    use open_shen_world_dungeon::{
        DungeonDef, FailReason, PlayerSettle, PlayerStats, SettleResult,
    };
    use open_shen_world_scene::enter::{ScenePresence, TransferReason, leave_world};
    use open_shen_world_scene::events::TransferFinished;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::despawn_scene;

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack};

    const OWNER: Uid = Uid(1);
    const GUEST: Uid = Uid(2);
    const LEY_LINE: u32 = 5269;
    const SEASON: u32 = 5_269_013;
    const DUNGEON: DungeonId = DungeonId(20_000);
    /// An artifact domain whose statue costs 20 original resin and drops `STATUE_DROP`.
    const DOMAIN: DungeonId = DungeonId(5_123);
    const RELIQUARY: u32 = 3;
    /// `DOMAIN` again, with no drop rows.
    const RELIQUARY_WITHOUT_ROWS: u32 = 4;
    /// A domain with no drop rows whose statue drop the drop table lacks.
    const RELIQUARY_WITHOUT_TREE: u32 = 12;
    const DOMAIN_WITHOUT_TREE: DungeonId = DungeonId(5_063);
    const RESIN: ItemId = ItemId(106);
    /// Replaces the statue's 20 original resin.
    const CONDENSED_RESIN: ItemId = ItemId(220_007);
    const ORE: ItemId = ItemId(900_001);
    /// Always five ore.
    const STATUE_DROP: DropId = DropId(9_000_000);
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
            ley_line: ley_line_tables(),
            ..ActivityTables::default()
        });

        let dungeon = DungeonRow {
            id: DUNGEON,
            dungeon_type: "DUNGEON_LEY_LINE_CHALLENGE".to_owned(),
            ..DungeonRow::default()
        };
        let domain = |id, statue_drop| DungeonRow {
            id,
            statue_cost_id: RESIN,
            statue_cost_count: 20,
            statue_drop,
            ..DungeonRow::default()
        };

        let dungeons = vec![
            dungeon,
            domain(DOMAIN, STATUE_DROP),
            domain(DOMAIN_WITHOUT_TREE, DropId(9_000_001)),
        ];
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
            ..DungeonTables::default()
        });
        pack.set_item(item_tables());
        let ore = DropEntry {
            id: ORE.0,
            count: CountRange::Fixed(5),
            weight: 10_000,
        };

        let statue_drop = DropRow {
            id: STATUE_DROP,
            random_type: 1,
            entries: vec![ore],
            ..DropRow::default()
        };

        pack.set_drops(DropTables {
            drops: Table::from_rows("drops", vec![statue_drop]).unwrap(),
            ..DropTables::default()
        });

        pack
    }

    fn item_tables() -> ItemTables {
        let material = |id, stack_limit| MaterialRow {
            id,
            item_type: ItemType::Material,
            stack_limit,
            ..MaterialRow::default()
        };
        let materials = vec![material(ORE, 9_999), material(CONDENSED_RESIN, 5)];
        let condense = ConstValueRow {
            name: "CONST_VALUE_CONDENSE_RESINRE_PLACE_RESIN_COUNT".into(),
            value: ["220007", "20", "", "", "", ""].map(String::from).to_vec(),
        };

        ItemTables {
            materials: Table::from_rows("materials", materials).unwrap(),
            const_values: ConstValues::from_rows("consts", vec![condense]).unwrap(),
            ..ItemTables::default()
        }
    }

    /// Domain `RELIQUARY`, whose original resin claims always gave 12 ore, `NOW` in the outbreak.
    fn ley_line_tables() -> LeyLineTables {
        let schedule = LeyLineScheduleRow {
            schedule_id: SEASON,
            begin_time: LocalTime::parse("2026-11-11 10:00:00").unwrap(),
            end_time: LocalTime::parse("2026-12-23 09:59:59").unwrap(),
            outbreak_days: 10,
            ..LeyLineScheduleRow::default()
        };

        let hard = LeyLineDifficultyRow {
            id: 3,
            pays_reliquary: true,
            ..LeyLineDifficultyRow::default()
        };

        let reliquary = |id, dungeon_id| LeyLineReliquaryRow { id, dungeon_id };
        let reliquaries = vec![
            reliquary(RELIQUARY, DOMAIN),
            reliquary(RELIQUARY_WITHOUT_ROWS, DOMAIN),
            reliquary(RELIQUARY_WITHOUT_TREE, DOMAIN_WITHOUT_TREE),
        ];
        let ore = LeyLineDropItem { item_id: ORE, count: 12, weight: 2 };
        let drops = LeyLineReliquaryDropRow {
            reliquary_id: RELIQUARY,
            dungeon_id: DOMAIN,
            cost_type: 1,
            claims: 2,
            items: vec![ore],
        };

        LeyLineTables {
            schedules: Table::from_rows("schedules", vec![schedule]).unwrap(),
            difficulties: Table::from_rows("difficulties", vec![hard]).unwrap(),
            reliquaries: Table::from_rows("reliquaries", reliquaries).unwrap(),
            reliquary_drops: Table::from_rows("reliquary drops", vec![drops]).unwrap(),
            ..LeyLineTables::default()
        }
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

        Fixture { world, registry, owner, scene }
    }

    fn join_guest(fixture: &mut Fixture) {
        let envelope = SaveEnvelope::default();
        fixture
            .registry
            .restore_player(&mut fixture.world, GUEST, &envelope, WorldRole::Guest)
            .unwrap();
    }

    fn settled(fixture: &Fixture, outcome: DungeonOutcome, uids: &[Uid]) -> DungeonSettled {
        let player = |uid: &Uid| PlayerSettle { uid: *uid, stats: PlayerStats::default() };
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

    fn ctx(fixture: &Fixture) -> HandlerCtx {
        HandlerCtx {
            uid: OWNER,
            player: fixture.owner,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    fn pick(fixture: &mut Fixture, reliquary_id: u32) {
        let req = LeyLineChallengeSetReliquaryReq {
            reliquary_id,
            ..LeyLineChallengeSetReliquaryReq::default()
        };

        let ctx = ctx(fixture);
        let registry = fixture.registry.clone();
        let Some(Handler::Request(handler)) =
            registry.handler(LeyLineChallengeSetReliquaryReq::KIND)
        else {
            panic!("no request handler for the domain pick");
        };

        let rsp = handler(&mut fixture.world, &ctx, req.into());

        let rsp = LeyLineChallengeSetReliquaryRsp::try_from(rsp).unwrap();
        assert_eq!(rsp.retcode, 0);
    }

    fn take(
        fixture: &mut Fixture,
        cost_type: ResinCostType,
    ) -> LeyLineChallengeTakeReliquaryRewardRsp {
        let req = LeyLineChallengeTakeReliquaryRewardReq {
            resin_cost_type: cost_type,
            ..LeyLineChallengeTakeReliquaryRewardReq::default()
        };
        let ctx = ctx(fixture);

        take_reliquary_reward(&mut fixture.world, &ctx, req)
    }

    fn held(fixture: &Fixture, item: ItemId) -> u32 {
        item::count(&fixture.world, fixture.owner, item)
    }

    /// `count` original resin and a won Hard fight, whose blossom pays artifacts.
    fn with_resin(count: u32) -> Fixture {
        let mut fixture = fixture();
        let reason = ActionReason::new(ActionReasonType::GM);
        let resin = ItemCount { item: RESIN, count };
        grant(&mut fixture.world, fixture.owner, &[resin], reason);

        let hard = LeyLineFight { difficulty: 3, ..fight() };
        fight_won(&mut fixture.world, fixture.owner, &hard, 90);

        fixture
    }

    fn ore(count: u32) -> ItemParam {
        ItemParam { item_id: ORE.0, count, ..ItemParam::default() }
    }

    #[test]
    fn a_reliquary_claim_pays_the_statue_resin_and_grants_its_drop_rows_over_the_statue_drop() {
        let mut fixture = with_resin(30);
        pick(&mut fixture, RELIQUARY);

        let rsp = take(&mut fixture, ResinCostType::NORMAL);

        assert_eq!((rsp.retcode, rsp.item_list), (0, vec![ore(12)]));
        assert_eq!(held(&fixture, RESIN), 10);
        assert_eq!(held(&fixture, ORE), 12);
    }

    #[test]
    fn a_reliquary_claim_without_drop_rows_grants_the_domain_statue_roll() {
        let mut fixture = with_resin(30);
        pick(&mut fixture, RELIQUARY_WITHOUT_ROWS);

        let rsp = take(&mut fixture, ResinCostType::NORMAL);

        assert_eq!((rsp.retcode, rsp.item_list), (0, vec![ore(5)]));
        assert_eq!(held(&fixture, RESIN), 10);
        assert_eq!(held(&fixture, ORE), 5);
    }

    #[test]
    fn a_stand_in_claim_without_drop_rows_grants_three_statue_rolls() {
        let mut fixture = with_resin(30);
        let condensed = ItemCount { item: CONDENSED_RESIN, count: 1 };
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut fixture.world, fixture.owner, &[condensed], reason);
        pick(&mut fixture, RELIQUARY_WITHOUT_ROWS);

        let rsp = take(&mut fixture, ResinCostType::CONDENSE);

        assert_eq!((rsp.retcode, rsp.item_list), (0, vec![ore(15)]));
        assert_eq!(held(&fixture, CONDENSED_RESIN), 0);
        assert_eq!(held(&fixture, RESIN), 30);
    }

    #[test]
    fn a_claim_whose_statue_drop_the_drop_table_lacks_fails_and_charges_nothing() {
        let mut fixture = with_resin(30);
        pick(&mut fixture, RELIQUARY_WITHOUT_TREE);

        let rsp = take(&mut fixture, ResinCostType::NORMAL);

        assert_eq!((rsp.retcode, rsp.item_list), (Retcode::FAIL.0, Vec::new()));
        assert_eq!(held(&fixture, RESIN), 30);
    }

    #[test]
    fn a_reliquary_claim_without_a_pick_or_enough_resin_pays_nothing() {
        let mut fixture = with_resin(30);
        let unpicked = take(&mut fixture, ResinCostType::NORMAL);
        pick(&mut fixture, RELIQUARY);
        let material = take(&mut fixture, ResinCostType::MATERIAL);
        let mut poor = with_resin(19);
        pick(&mut poor, RELIQUARY);

        let short = take(&mut poor, ResinCostType::NORMAL);

        let no_pick = Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR;
        assert_eq!(unpicked.retcode, no_pick.0);
        assert_eq!(material.retcode, Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR.0);
        assert_ne!(short.retcode, 0);
        assert!(short.item_list.is_empty());
        assert_eq!(held(&fixture, RESIN), 30);
        assert_eq!(held(&poor, RESIN), 19);
    }

    #[test]
    fn a_second_claim_of_one_clear_is_refused_and_charges_nothing() {
        let mut fixture = with_resin(50);
        pick(&mut fixture, RELIQUARY);

        let first = take(&mut fixture, ResinCostType::NORMAL);
        let second = take(&mut fixture, ResinCostType::NORMAL);

        assert_eq!(first.retcode, 0);
        let taken = Retcode::LEY_LINE_CHALLENGE_RELIQUARY_REWARD_ALREADY_TAKEN;
        assert_eq!(second.retcode, taken.0);
        assert_eq!(held(&fixture, RESIN), 30);
    }

    #[test]
    fn a_claim_cost_is_the_statue_resin_or_its_stand_in_and_refuses_the_rest() {
        let fixture = fixture();
        let statue = domain_statue(&fixture.world, DOMAIN).unwrap();
        let cost = |cost_type| claim_cost(&fixture.world, statue, cost_type);

        let resin = ItemCount { item: RESIN, count: 20 };
        assert_eq!(cost(ResinCostType::NORMAL), Ok(ClaimCost::Items(resin)));
        let refused = Err(Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR);
        assert_eq!(cost(ResinCostType::MATERIAL), refused);
        assert_eq!(cost(ResinCostType::OP_ACTIVITY), refused);
        assert_eq!(
            domain_statue(&fixture.world, DUNGEON),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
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

    fn stand_in_fight(fixture: &mut Fixture) {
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
    }

    /// The contexts sent to the owner once a transfer to the scene they stand in is done.
    fn contexts(fixture: &mut Fixture) -> Vec<LeyLineChallengeContextNotify> {
        let arrived = TransferFinished {
            uid: OWNER,
            scene_id: SceneId(30_002),
            reason: TransferReason::DungeonEnter,
        };
        context::on_arrived(&mut fixture.world, &arrived);

        let sent = fixture.world.resource_mut::<Outbox>().take();
        let to_owner = sent.into_iter().filter(|out| out.to == to_owner());

        to_owner
            .filter_map(|out| LeyLineChallengeContextNotify::try_from(out.packet).ok())
            .collect()
    }

    #[test]
    fn every_arrival_in_the_arena_sends_the_context_the_exit_button_reads() {
        let mut fixture = fixture();
        stand_in_fight(&mut fixture);
        let hard = LeyLineFight { difficulty: 3, ..fight() };
        let scene = fixture.scene;
        fixture
            .world
            .entity_mut(scene)
            .insert(ActivityDungeon::LeyLine(hard));

        let confirmed = contexts(&mut fixture);
        let again = contexts(&mut fixture);

        assert_eq!(confirmed.len(), 1);
        assert_eq!(confirmed[0].stage, LeyLineChallengeStage::PREPARE);
        assert_eq!(
            (confirmed[0].difficulty, confirmed[0].owner_uid),
            (3, OWNER.0)
        );
        assert_eq!(confirmed[0].player_list.len(), 1);
        assert_eq!(again, confirmed);
    }

    #[test]
    fn an_arena_without_a_fight_gets_a_context_and_a_place_outside_none() {
        let mut fixture = fixture();
        let outside = contexts(&mut fixture);
        stand_in_fight(&mut fixture);
        let scene = fixture.scene;
        fixture.world.entity_mut(scene).remove::<ActivityDungeon>();

        let bare = contexts(&mut fixture);

        assert!(outside.is_empty());
        let difficulties: Vec<u32> = bare.iter().map(|context| context.difficulty).collect();
        assert_eq!(difficulties, [1]);
    }

    #[test]
    fn a_claim_after_leaving_the_fight_is_refused_as_outside_the_challenge() {
        let mut fixture = with_resin(30);
        pick(&mut fixture, RELIQUARY);
        stand_in_fight(&mut fixture);

        leave_world(&mut fixture.world, fixture.owner);
        let rsp = take(&mut fixture, ResinCostType::NORMAL);

        assert_eq!(rsp.retcode, Retcode::NOT_IN_LEY_LINE_CHALLENGE.0);
        assert_eq!(held(&fixture, RESIN), 30);
    }

    #[test]
    fn a_confirm_from_inside_the_fight_or_a_co_op_world_is_refused_with_the_mode_codes() {
        let mut fixture = fixture();
        let alone = refuse_from_here(&fixture.world, fixture.owner);
        stand_in_fight(&mut fixture);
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
