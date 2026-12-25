//! The ley line challenge: the team confirm into its arena, the battles and the reliquary claims.

#[cfg(feature = "world-play")]
mod arena;
#[cfg(feature = "world-play")]
mod battle;
#[cfg(feature = "world-play")]
mod context;
#[cfg(feature = "world-play")]
mod kept;
#[cfg(all(test, feature = "world-play"))]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::activities::ley_line::{
    claim_paid, claimed_resin, end_reliquary_claim, reliquary_claim, roll_reliquary_items,
    start_ley_line,
};
use open_shen_player_core::item::{ActionReason, check_loose, flush_item_notifies, grant};
use open_shen_proto::game::{
    ActionReasonType, ItemParam, LeyLineChallengeConfirmTeamReq, LeyLineChallengeConfirmTeamRsp,
    LeyLineChallengeTakeReliquaryRewardReq, LeyLineChallengeTakeReliquaryRewardRsp, ResinCostType,
};
use open_shen_types::{DropId, DungeonId, ItemCount, ItemLimitType, PointId, Retcode, Uid};
use open_shen_world_dungeon::def::StatueDef;
use open_shen_world_dungeon::{DungeonDef, dungeon_of};
use open_shen_world_gadget::interact::{InteractReward, ItemLimit};
use open_shen_world_gadget::loot::reward::{
    CONDENSED_ROLLS, ClaimCost, claim_times, stand_in_cost,
};
use open_shen_world_scene::enter::{Entering, ScenePresence};
use open_shen_world_scene::info::InfoHooks;
use tracing::debug;

use crate::seam::dungeon::enter_activity_dungeon;
use crate::seam::interact::{check_claim_cost, pay_claim, reward_items};

const CLAIM_REASON: ActionReasonType = ActionReasonType::LEY_LINE_CHALLENGE;
/// The extra artifact for every 120 resin claimed.
const EXTRA_REASON: ActionReasonType = ActionReasonType(1203);
const EXTRA_RANK: u32 = 5;
/// How often we roll the statue for an artifact of that rank before giving up.
const EXTRA_ROLLS: u32 = 20;
/// The domain statue's limit type.
///
/// The claim's own is not known.
const CLAIM_ITEM_LIMIT: ItemLimitType = ItemLimitType::NORMAL_DUNGEON;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.player_leaving.push(end_claim_outside);
    });

    r.on_request(confirm_team);
    r.on_request(take_reliquary_reward);
}

/// The next battle's arena is a new scene under the same id, so the claim outlasts that move.
fn end_claim_outside(world: &mut World, player: Entity) {
    let here = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);
    let heading = world
        .get::<Entering>(player)
        .map(|entering| entering.dest.scene_id);
    if heading.is_none() || heading != here {
        end_reliquary_claim(world, player);
    }
}

/// The battles, which run on world-play's galleries.
#[cfg(feature = "world-play")]
pub(in crate::seam) fn register_battles(r: &mut Registrar) {
    kept::register(r);
    battle::register(r);
}

/// Confirms the team into the dungeon at point 0, so leaving returns where the player stood.
fn confirm_team(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LeyLineChallengeConfirmTeamReq,
) -> LeyLineChallengeConfirmTeamRsp {
    let start = refuse_from_here(world, ctx.player).and_then(|()| {
        world.resource_scope(|world, mut rng: Mut<WorldRng>| {
            start_ley_line(world, ctx.player, &req, &mut rng)
        })
    });
    let entered =
        start.and_then(|start| enter_activity_dungeon(world, ctx.player, start, PointId(0)));
    let retcode = match entered {
        Ok(scene) => {
            end_reliquary_claim(world, ctx.player);
            open_run(world, scene, ctx.uid);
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

#[cfg(feature = "world-play")]
fn open_run(world: &mut World, scene: Entity, owner: Uid) {
    let run = context::Run::new(world, owner);
    world.entity_mut(scene).insert(run);
}

/// The arena stays empty: its battles need world-play's galleries.
#[cfg(not(feature = "world-play"))]
fn open_run(_: &mut World, _: Entity, _: Uid) {}

/// Claims the picked domain's artifacts.
///
/// Rolls the domain's drop row, else its statue's drop, priced as that statue.
fn take_reliquary_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LeyLineChallengeTakeReliquaryRewardReq,
) -> LeyLineChallengeTakeReliquaryRewardRsp {
    let claimed = claimed_resin(world, ctx.player);
    let items = match claim_reliquary(world, ctx.player, req.resin_cost_type, req.claim_times) {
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
        cost_resin_count: claimed.total,
        rewarded_resin_count: claimed.rewarded(),
        ..LeyLineChallengeTakeReliquaryRewardRsp::default()
    }
}

/// Checks the cost, rolls the items, checks the bag, then pays and grants.
fn claim_reliquary(
    world: &mut World,
    player: Entity,
    cost_type: ResinCostType,
    times: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    let claim = reliquary_claim(world, player, cost_type)?;
    let times =
        claim_times(cost_type, times).map_err(|_| Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR)?;
    let mut statue = domain_statue(world, claim.dungeon_id)?;
    statue.cost_count *= times;
    let cost = claim_cost(world, statue, cost_type)?;
    let payment =
        check_claim_cost(world, player, cost, CLAIM_REASON).map_err(|code| Retcode(code.0))?;

    let items = match &claim.drops {
        Some(drops) => {
            let mut rng = world.resource_mut::<WorldRng>();
            let roll = |_| roll_reliquary_items(drops, |bound| rng.below(bound));

            merged((0..times).flat_map(roll))
        }
        None => roll_statue_drop(world, player, statue.drop, times * claim_rolls(cost_type))?,
    };

    if items.is_empty() {
        return Err(Retcode::FAIL);
    }

    let resin = statue.cost_count * claim_rolls(cost_type);
    let extra: Vec<ItemCount> = (0..claimed_resin(world, player).extras(resin))
        .filter_map(|_| roll_extra_artifact(world, player, statue.drop))
        .collect();

    let reason = ActionReason::limited(CLAIM_REASON, CLAIM_ITEM_LIMIT);
    let all = [items.clone(), extra.clone()].concat();
    check_loose(world, player, &all, reason).map_err(|code| Retcode(code.0))?;

    pay_claim(world, player, payment);
    grant(world, player, &items, reason);
    grant(world, player, &extra, ActionReason::new(EXTRA_REASON));
    flush_item_notifies(world, player);
    claim_paid(world, player, resin);
    #[cfg(feature = "world-play")]
    battle::claimed(world, player);

    Ok(items)
}

/// One line per item, in the order they first came.
fn merged(rolled: impl Iterator<Item = ItemCount>) -> Vec<ItemCount> {
    let mut lines: Vec<ItemCount> = Vec::new();
    for line in rolled {
        match lines.iter_mut().find(|known| known.item == line.item) {
            Some(known) => known.count += line.count,
            None => lines.push(line),
        }
    }

    lines
}

/// A five star artifact of the claim's own domain.
fn roll_extra_artifact(world: &mut World, player: Entity, drop: DropId) -> Option<ItemCount> {
    let data = world.resource::<GameData>().0.clone();
    let is_extra = |line: &ItemCount| {
        let row = data.item().reliquaries.get(line.item);

        row.is_some_and(|row| row.rank_level == EXTRA_RANK)
    };

    (0..EXTRA_ROLLS).find_map(|_| {
        let rolled = roll_statue_drop(world, player, drop, 1).ok()?;
        let line = rolled.into_iter().find(|line| is_extra(line))?;

        Some(ItemCount { count: 1, ..line })
    })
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

/// Without a pack row: the domain statue's own rolls.
fn roll_statue_drop(
    world: &mut World,
    player: Entity,
    drop: DropId,
    count: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    let roll = InteractReward::Drop { drop, count, owner_items: ItemLimit::None };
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

#[cfg(feature = "world-play")]
pub(in crate::seam) use battle::team_fell;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_feature_activity::activities::ley_line::LeyLineFight;
    use open_shen_feature_activity::activities::ley_line::rounds::RoundRecord;
    use open_shen_feature_activity::activities::ley_line::run::round_won;
    use open_shen_feature_activity::{ActivityId, RawActivityEntry, apply_calendar};
    use open_shen_player_core::item;
    use open_shen_proto::Command;
    use open_shen_proto::game::{LeyLineChallengeSetReliquaryReq, LeyLineChallengeSetReliquaryRsp};
    use open_shen_resources::{
        ActivityTables, ConstValueRow, ConstValues, CountRange, DropEntry, DropRow, DropTables,
        DungeonRow, DungeonTables, ItemTables, LeyLineDifficultyRow, LeyLineDropItem,
        LeyLineReliquaryDropRow, LeyLineReliquaryRow, LeyLineScheduleRow, LeyLineTables, LocalTime,
        MaterialRow, NewActivityRow, NewActivityType, ReliquaryMainPropRow, ReliquaryRow,
        ResourcePack, Table, TypeName,
    };
    use open_shen_types::{ClientSeq, DropId, ItemId, ItemType, Uid, UnixMillis};
    use open_shen_world_dungeon::{DungeonDef, DungeonScene};
    use open_shen_world_scene::enter::{ScenePresence, leave_world};
    use open_shen_world_scene::kind::SceneKind;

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
    /// Five ore, a four star and a five star artifact.
    const ARTIFACT_DROP: DropId = DropId(9_000_002);
    const ARTIFACT: ItemId = ItemId(49_513);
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

        let dungeon = DungeonRow { id: DUNGEON, ..DungeonRow::default() };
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
        let line = |id: ItemId, count| DropEntry {
            id: id.0,
            count: CountRange::Fixed(count),
            weight: 10_000,
        };

        let statue_drop = DropRow {
            id: STATUE_DROP,
            random_type: 1,
            entries: vec![line(ORE, 5)],
            ..DropRow::default()
        };

        let artifact_drop = DropRow {
            id: ARTIFACT_DROP,
            entries: vec![
                line(ORE, 5),
                line(ItemId(ARTIFACT.0 - 100), 1),
                line(ARTIFACT, 1),
            ],
            random_type: 1,
            ..DropRow::default()
        };

        pack.set_drops(DropTables {
            drops: Table::from_rows("drops", vec![statue_drop, artifact_drop]).unwrap(),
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

        // An artifact without a main stat to roll would refuse the whole drop.
        let main_prop = ReliquaryMainPropRow {
            id: 1,
            prop_depot_id: 1,
            weight: 1,
            ..ReliquaryMainPropRow::default()
        };
        let artifact = |id, rank_level| ReliquaryRow {
            id,
            rank_level,
            main_prop_depot_id: 1,
            ..ReliquaryRow::default()
        };
        let artifacts = vec![artifact(ItemId(ARTIFACT.0 - 100), 4), artifact(ARTIFACT, 5)];

        ItemTables {
            materials: Table::from_rows("materials", materials).unwrap(),
            reliquaries: Table::from_rows("artifacts", artifacts).unwrap(),
            reliquary_main_props: Table::from_rows("main props", vec![main_prop]).unwrap(),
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
            bosses: vec![1],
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
        take_times(fixture, cost_type, 1)
    }

    fn take_times(
        fixture: &mut Fixture,
        cost_type: ResinCostType,
        claim_times: u32,
    ) -> LeyLineChallengeTakeReliquaryRewardRsp {
        let req = LeyLineChallengeTakeReliquaryRewardReq {
            resin_cost_type: cost_type,
            claim_times,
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
        let record = RoundRecord { cost_time_s: 90, ..RoundRecord::default() };
        round_won(&mut fixture.world, fixture.owner, &hard, 1, &record);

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
    fn a_double_claim_charges_rolls_and_counts_twice() {
        for (reliquary, each) in [(RELIQUARY, 12), (RELIQUARY_WITHOUT_ROWS, 5)] {
            let mut fixture = with_resin(50);
            pick(&mut fixture, reliquary);

            let rsp = take_times(&mut fixture, ResinCostType::NORMAL, 2);

            assert_eq!((rsp.retcode, rsp.item_list), (0, vec![ore(2 * each)]));
            assert_eq!(held(&fixture, RESIN), 10);
            assert_eq!(claimed_resin(&fixture.world, fixture.owner).total, 40);
        }
    }

    #[test]
    fn a_double_claim_short_of_resin_or_a_count_we_do_not_offer_pays_nothing() {
        let mut fixture = with_resin(39);
        pick(&mut fixture, RELIQUARY);

        let short = take_times(&mut fixture, ResinCostType::NORMAL, 2);
        let many = take_times(&mut fixture, ResinCostType::NORMAL, u32::MAX);

        assert_ne!(short.retcode, 0);
        assert_eq!(many.retcode, Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR.0);
        assert_eq!(held(&fixture, RESIN), 39);
        assert_eq!(held(&fixture, ORE), 0);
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
    fn an_extra_artifact_is_one_of_five_stars_from_the_statue_s_own_drop() {
        let mut fixture = with_resin(0);
        let owner = fixture.owner;

        let extra = roll_extra_artifact(&mut fixture.world, owner, ARTIFACT_DROP);
        let none = roll_extra_artifact(&mut fixture.world, owner, STATUE_DROP);

        assert_eq!(extra, Some(ItemCount { item: ARTIFACT, count: 1 }));
        assert_eq!(none, None);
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
