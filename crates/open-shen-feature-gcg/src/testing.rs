//! Test-only `Harness`: one restored player over a hand-built card game pack, intents captured.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::Packet;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{
    AvatarTables, ConstValueRow, ConstValues, GcgArenaScheduleRow, GcgArenaValueRow,
    GcgCardFaceRow, GcgCardRow, GcgChallengeRow, GcgCharRow, GcgDeckCosmeticRow, GcgDeckStorageRow,
    GcgGameGroupRow, GcgGameRewardRow, GcgGameRow, GcgLevelRow, GcgLimits, GcgPointMotionType,
    GcgPveAffixRow, GcgPveChallengeRow, GcgPveInfiniteScoreRow, GcgPveLevel, GcgPveStageRow,
    GcgSceneConstNpcRow, GcgSceneDistributionRow, GcgScenePointRow, GcgTables, GcgWorldLevelRow,
    ItemTables, ItemUse, ItemUseOp, LocalTime, MaterialRow, OpenStateRow, QuestTables,
    ResourcePack, SceneRow, SceneTables, Table, WatcherTables, WeaponTables,
};
use open_shen_types::{
    ClientSeq, ItemCount, ItemId, ItemType, RewardId, SceneId, SceneType, Uid, UnixMillis,
};

use crate::intent::{
    BackToDuel, BroadcastTavernInfo, BroadcastTavernNpcs, CreateDuel, CreateInviteDuel,
    ForwardDuelInit, ForwardPickCall, GiveUpDuel, LeaveDungeon, RefreshTavernCats,
};
use crate::progress::GcgLeveledUp;
use crate::tavern::V72_SIT_POINT;
use crate::{DECK_SYSTEM_OPEN_STATE, LEVEL_OPEN_STATE};

pub(crate) const UID: Uid = Uid(10001);
/// `CONST_VALUE_GCG_UNLOCK_CHARACTER_ITEM_ID` on 7.2, a material.
pub(crate) const CHARACTER_UNLOCK_ITEM: ItemId = ItemId(107020);
/// Made up, as 7.2's 330000: card 101 on gain, stack limit 2.
pub(crate) const CARD_ITEM: ItemId = ItemId(330_001);
/// Made up, as 7.2's 326000: card 101's gold face on gain.
pub(crate) const FACE_ITEM: ItemId = ItemId(334_001);
/// Made up, as 7.2's 339000 and 339500: card back 2 and field 3 on gain.
pub(crate) const BACK_ITEM: ItemId = ItemId(339_001);
pub(crate) const FIELD_ITEM: ItemId = ItemId(339_501);
/// The duel table dungeon's scene on 7.2.
pub(crate) const DUEL_SCENE: SceneId = SceneId(79_999);
/// 2026-11-18 12:00 UTC.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
/// `CONST_VALUE_GCG_TAVERN_CONST_NPC_COUNT` of the test pack, of three regulars.
pub(crate) const TAVERN_REGULARS: usize = 2;
/// Seating 1's invite point and its stand point in `CONST_VALUE_GCG_TAVERN_POINT_ID`.
pub(crate) const INVITE_SIT: u32 = 104;
pub(crate) const INVITE_STAND: u32 = 105;
/// The stand point 7.2's `CONST_VALUE_GCG_TAVERN_POINT_ID` pairs with its sit point 8.
pub(crate) const V72_STAND: u32 = 9;
/// The arena schedule `NOW` falls in; schedule 1 ended before it.
pub(crate) const ARENA_SCHEDULE: u32 = 2;
/// PvE challenge 1001 of this schedule plays game 1.
pub(crate) const PVE_SCHEDULE: u32 = 5_143_001;
pub(crate) const PVE_CHALLENGE: u32 = 1001;
/// Endless Swarm stage 1001 of this schedule and puzzle stage 1002 of the next play game 1.
pub(crate) const INFINITE_SCHEDULE: u32 = 5_148_001;
pub(crate) const PUZZLE_SCHEDULE: u32 = 5_152_001;
pub(crate) const INFINITE_STAGE: u32 = 1001;
pub(crate) const PUZZLE_STAGE: u32 = 1002;
/// A guide group of game 1 alone.
pub(crate) const GUIDE_GROUP: u32 = 1;
/// The challenge of PvE affix 101.
const PVE_ROUND_LIMIT: u32 = 16;

#[derive(Resource, Default)]
pub(crate) struct Captured {
    pub creates: Vec<CreateDuel>,
    pub invite_creates: Vec<CreateInviteDuel>,
    pub leaves: Vec<LeaveDungeon>,
    pub backs: Vec<BackToDuel>,
    pub give_ups: Vec<GiveUpDuel>,
    pub cats: Vec<RefreshTavernCats>,
    pub inits: Vec<ForwardDuelInit>,
    pub infos: Vec<BroadcastTavernInfo>,
    pub npcs: Vec<BroadcastTavernNpcs>,
    pub pick_calls: Vec<ForwardPickCall>,
    pub level_ups: Vec<GcgLeveledUp>,
}

fn captured(world: &mut World) -> Mut<'_, Captured> {
    world.get_resource_or_init::<Captured>()
}

const CAPTURE: Plugin = Plugin {
    name: "test-capture",
    api: 1,
    build: |r| {
        r.on_intent::<CreateDuel>(|world, intent| captured(world).creates.push(intent));
        r.on_intent::<CreateInviteDuel>(|world, intent| {
            captured(world).invite_creates.push(intent);
        });
        r.on_intent::<LeaveDungeon>(|world, intent| captured(world).leaves.push(intent));
        r.on_intent::<BackToDuel>(|world, intent| captured(world).backs.push(intent));
        r.on_intent::<GiveUpDuel>(|world, intent| captured(world).give_ups.push(intent));
        r.on_intent::<RefreshTavernCats>(|world, intent| captured(world).cats.push(intent));
        r.on_intent::<ForwardDuelInit>(|world, intent| captured(world).inits.push(intent));
        r.on_intent::<BroadcastTavernInfo>(|world, intent| captured(world).infos.push(intent));
        r.on_intent::<BroadcastTavernNpcs>(|world, intent| captured(world).npcs.push(intent));
        r.on_intent::<ForwardPickCall>(|world, intent| captured(world).pick_calls.push(intent));
        r.on_event::<GcgLeveledUp>(|world, event| captured(world).level_ups.push(*event));
    },
};

/// Game 1 as world challenge 1; levels 1 to 3; slots 1 and 2 open at once, 3 and 4 at 2 and 3.
pub(crate) fn gcg_tables() -> GcgTables {
    let characters = (1..=4).map(|id| GcgCharRow {
        id,
        ..GcgCharRow::default()
    });
    let cards = (101..=120).map(|id| GcgCardRow {
        id,
        ..GcgCardRow::default()
    });
    let level = |level, exp| GcgLevelRow {
        level,
        exp,
        reward_id: RewardId(0),
    };
    let slot = |id, unlock_cond: &str, unlock_param| GcgDeckStorageRow {
        id,
        unlock_cond: unlock_cond.to_owned(),
        unlock_param,
    };
    let slots = vec![
        slot(1, "", 0),
        slot(2, "", 0),
        slot(3, "DUEL_LEVEL", 2),
        slot(4, "DUEL_LEVEL", 3),
    ];

    let game = GcgGameRow {
        id: 1,
        ..GcgGameRow::default()
    };
    let reward = GcgGameRewardRow {
        level_id: 1,
        ..GcgGameRewardRow::default()
    };
    let world_level = GcgWorldLevelRow {
        id: 1,
        level_id: 1,
        ..GcgWorldLevelRow::default()
    };
    let face = GcgCardFaceRow {
        id: 10101,
        card_id: 101,
        card_face_type: "GCG_CARD_FACE_GOLD".into(),
        item_id: FACE_ITEM.0,
    };
    let cosmetic = |id, item: ItemId| GcgDeckCosmeticRow {
        id,
        item_id: item.0,
        ..GcgDeckCosmeticRow::default()
    };

    GcgTables {
        games: Table::from_rows("games", vec![game]).unwrap(),
        game_rewards: Table::from_rows("rewards", vec![reward]).unwrap(),
        world_levels: Table::from_rows("world levels", vec![world_level]).unwrap(),
        characters: Table::from_rows("chars", characters.collect()).unwrap(),
        cards: Table::from_rows("cards", cards.collect()).unwrap(),
        levels: Table::from_rows("levels", vec![level(1, 300), level(2, 750), level(3, 0)])
            .unwrap(),
        card_faces: Table::from_rows("faces", vec![face]).unwrap(),
        card_backs: Table::from_rows("backs", vec![cosmetic(2, BACK_ITEM)]).unwrap(),
        fields: Table::from_rows("fields", vec![cosmetic(3, FIELD_ITEM)]).unwrap(),
        deck_storages: Table::from_rows("storages", slots).unwrap(),
        scene_points: Table::from_rows("points", tavern_points()).unwrap(),
        scene_distributions: Table::from_rows("seatings", tavern_seatings()).unwrap(),
        scene_const_npcs: Table::from_rows("regulars", tavern_regulars()).unwrap(),
        arena_schedules: Table::from_rows("arena schedules", arena_schedules()).unwrap(),
        arena_values: Table::from_rows("arena values", vec![arena_value()]).unwrap(),
        pve_challenges: Table::from_rows("pve challenges", vec![pve_challenge()]).unwrap(),
        pve_affixes: Table::from_rows("pve affixes", pve_affixes()).unwrap(),
        challenges: Table::from_rows("challenges", vec![pve_round_limit()]).unwrap(),
        pve_infinite_stages: stages(INFINITE_STAGE, INFINITE_SCHEDULE),
        pve_infinite_scores: Table::from_rows("infinite scores", infinite_scores()).unwrap(),
        pve_puzzle_stages: stages(PUZZLE_STAGE, PUZZLE_SCHEDULE),
        game_groups: Table::from_rows("guide groups", vec![guide_group()]).unwrap(),
        limits: GcgLimits {
            deck_size: 4,
            character_count: 2,
            copy_limit: 2,
            round_limit: 15,
        },
        ..GcgTables::default()
    }
}

fn guide_group() -> GcgGameGroupRow {
    GcgGameGroupRow {
        id: GUIDE_GROUP,
        level_list: vec![1],
    }
}

fn arena_schedules() -> Vec<GcgArenaScheduleRow> {
    let schedule = |schedule_id, start: &str, end: &str| GcgArenaScheduleRow {
        schedule_id,
        start_time: LocalTime::parse(start).unwrap(),
        end_time: LocalTime::parse(end).unwrap(),
    };
    vec![
        schedule(1, "2026-11-01 04:00:00", "2026-11-16 03:59:59"),
        schedule(ARENA_SCHEDULE, "2026-11-16 04:00:00", "2026-12-01 03:59:59"),
    ]
}

fn pve_challenge() -> GcgPveChallengeRow {
    GcgPveChallengeRow {
        id: PVE_CHALLENGE,
        schedule_id: PVE_SCHEDULE,
        level_list: vec![GcgPveLevel {
            id: 1,
            base_score: 1000,
        }],
        affix_lists: vec![vec![101], vec![100_121]],
    }
}

fn pve_affixes() -> Vec<GcgPveAffixRow> {
    let challenge = GcgPveAffixRow {
        id: 101,
        affix_type: "GCG_AFFIX_CHALLENGE".into(),
        param: PVE_ROUND_LIMIT,
        score: 500,
    };
    let skill = GcgPveAffixRow {
        id: 100_121,
        affix_type: "GCG_AFFIX_SKILL".into(),
        param: 102_001,
        score: 1500,
    };
    vec![challenge, skill]
}

fn stages(id: u32, schedule_id: u32) -> Table<GcgPveStageRow> {
    let stage = GcgPveStageRow {
        id,
        schedule_id,
        game_id: 1,
        rounds: 0,
    };
    Table::from_rows("stages", vec![stage]).unwrap()
}

/// Game 1's enemy cards 3 and 4; card 2 scores in another game only.
fn infinite_scores() -> Vec<GcgPveInfiniteScoreRow> {
    let score = |id, game_id, card_id, score| GcgPveInfiniteScoreRow {
        id,
        game_id,
        card_id,
        score,
    };
    vec![
        score(1, 1, 3, 800),
        score(2, 1, 4, 300),
        score(3, 9, 2, 1000),
    ]
}

/// 7.2's row: a win in fewer than 7 rounds.
fn pve_round_limit() -> GcgChallengeRow {
    GcgChallengeRow {
        id: PVE_ROUND_LIMIT,
        challenge_type: "GCG_CHALLENGE_ROUND_NUM".into(),
        param_list: vec![String::new(); 4],
        progress: 7,
        is_achieve_fail: true,
    }
}

/// 7.2's row: three losses or five wins end a run.
pub(crate) fn arena_value() -> GcgArenaValueRow {
    GcgArenaValueRow {
        id: 1,
        match_id: 201,
        fail_limit: 3,
        win_limit: 5,
    }
}

/// Three sitting points, each seating using all of them.
fn tavern_points() -> Vec<GcgScenePointRow> {
    let sit = |id| GcgScenePointRow {
        id,
        motion_type: GcgPointMotionType::Sit,
    };
    vec![sit(101), sit(102), sit(103)]
}

fn tavern_seatings() -> Vec<GcgSceneDistributionRow> {
    let seating = |id, basic: &[u32], invite_scene_point| GcgSceneDistributionRow {
        id,
        basic_scene_point_list: basic.to_vec(),
        cat_suite_index: id,
        invite_scene_point,
        ..GcgSceneDistributionRow::default()
    };
    vec![
        seating(1, &[101, 102, 103], INVITE_SIT),
        seating(2, &[103, 102, 101], 106),
    ]
}

fn tavern_regulars() -> Vec<GcgSceneConstNpcRow> {
    let regular = |id| GcgSceneConstNpcRow {
        id,
        level_id: id,
        ..GcgSceneConstNpcRow::default()
    };
    (1..=3).map(regular).collect()
}

pub(crate) fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let closed = |id| OpenStateRow {
        id,
        ..OpenStateRow::default()
    };
    let open_states = vec![
        closed(LEVEL_OPEN_STATE.0),
        closed(DECK_SYSTEM_OPEN_STATE.0),
        closed(crate::tavern::INVITE_OPEN_STATE.0),
        closed(crate::matching::MATCH_OPEN_STATE.0),
        closed(crate::tavern::SCENE_BUILDER_OPEN_STATE.0),
    ];
    pack.set_avatar(AvatarTables {
        open_states: Table::from_rows("open states", open_states).unwrap(),
        ..AvatarTables::default()
    });
    let init_deck = ConstValueRow {
        name: "CONST_VALUE_GCG_DECK_SYSTEM_INIT_DECK".into(),
        value: vec!["1; 2".into(), "101; 101; 102; 103".into()],
    };
    let pvp_game = ConstValueRow {
        name: "CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID".into(),
        value: vec!["10".into()],
    };
    let regulars = ConstValueRow {
        name: "CONST_VALUE_GCG_TAVERN_CONST_NPC_COUNT".into(),
        value: vec![TAVERN_REGULARS.to_string()],
    };
    let invite_points = ConstValueRow {
        name: "CONST_VALUE_GCG_TAVERN_POINT_ID".into(),
        value: vec![
            format!("{INVITE_SIT}:{INVITE_STAND},106:107,{V72_SIT_POINT}:{V72_STAND}"),
            "104:108".into(),
        ],
    };
    let unlock_item = MaterialRow {
        id: CHARACTER_UNLOCK_ITEM,
        item_type: ItemType::Material,
        stack_limit: 999,
        ..MaterialRow::default()
    };
    let gain = |id, use_op, param: &str, stack_limit| MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit,
        use_on_gain: true,
        item_use: vec![ItemUse {
            use_op,
            use_param: vec![param.to_owned()],
        }],
        ..MaterialRow::default()
    };
    let materials = vec![
        unlock_item,
        gain(CARD_ITEM, ItemUseOp::GainGcgCard, "101", 2),
        gain(FACE_ITEM, ItemUseOp::GainGcgCardFace, "101", 1),
        gain(BACK_ITEM, ItemUseOp::GainGcgCardBack, "0", 1),
        gain(FIELD_ITEM, ItemUseOp::GainGcgCardField, "0", 1),
    ];
    pack.set_item(ItemTables {
        const_values: ConstValues::from_rows(
            "const",
            vec![init_deck, pvp_game, regulars, invite_points],
        )
        .unwrap(),
        materials: Table::from_rows("materials", materials).unwrap(),
        ..ItemTables::default()
    });
    let duel_scene = SceneRow {
        id: DUEL_SCENE,
        scene_type: SceneType::Dungeon,
        ..SceneRow::default()
    };
    pack.set_scene(SceneTables {
        scenes: Table::from_rows("scenes", vec![duel_scene]).unwrap(),
        ..SceneTables::default()
    });
    pack.set_gcg(gcg_tables());
    pack.set_quest(QuestTables::default());
    pack.set_watcher(WatcherTables::default());
    pack.set_weapon(WeaponTables::default());
    pack
}

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login with an empty save, both card game open states closed, packets dropped.
    pub fn new() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(crate::PLUGIN);
        registrar.add(CAPTURE);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(test_pack()),
            now: NOW,
        };
        let parts = registry.new_world(&init, &|_| {});
        let mut harness = Self {
            registry,
            world: parts.world,
            react: parts.react,
            player: Entity::PLACEHOLDER,
        };

        harness.player = harness
            .registry
            .restore_player(
                &mut harness.world,
                UID,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        harness.settle();
        harness.sent();
        harness
    }

    pub fn ctx(&self, seq: u32) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(seq),
            sent_ms: None,
        }
    }

    pub fn open(&mut self, id: OpenStateId) {
        open_state::set(&mut self.world, self.player, id, 1);
        self.settle();
    }

    pub fn give(&mut self, item_id: ItemId, count: u32) {
        let reason = ActionReason::new(ActionReasonType::GM);
        let line = ItemCount {
            item: item_id,
            count,
        };
        item::grant(&mut self.world, self.player, &[line], reason);
        self.settle();
    }

    /// Moves the wall clock to `now` and fires the timers due by then.
    pub fn advance_to(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
        fire_due(&mut self.world, &mut |_| {});
        self.settle();
    }

    pub fn captured(&mut self) -> Mut<'_, Captured> {
        captured(&mut self.world)
    }

    pub fn settle(&mut self) {
        let report = settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    pub fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    /// Every sent message of type `M`, decoded, in send order.
    pub fn sent_of<M: TryFrom<Packet>>(&mut self) -> Vec<M> {
        self.sent()
            .into_iter()
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }
}
