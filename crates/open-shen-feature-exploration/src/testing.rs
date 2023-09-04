//! Test-only `Harness`: one restored player over a hand-built city, its handbook and its enemies.

use std::collections::BTreeSet;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic::cond::{self, CondKey, CondKind, register_cond};
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::event::{PlayerEventKind, emit_player};
use open_shen_player_core::item;
use open_shen_player_watcher::{WatcherId, WatcherKind};
use open_shen_proto::Packet;
use open_shen_proto::game::{
    TakeCityReputationExploreRewardReq, TakeCityReputationExploreRewardRsp,
    TakeCityReputationLevelRewardReq, TakeCityReputationLevelRewardRsp,
    TakeCityReputationParentQuestReq, TakeCityReputationParentQuestRsp, TakeInvestigationRewardReq,
    TakeInvestigationTargetRewardReq,
};
use open_shen_resources::{
    AvatarTables, DropTables, EntranceCond, EntranceCondType, ExplorationTables,
    ExploreAreaTotalRow, InvestigationMonsterRow, InvestigationRow, InvestigationTargetRow,
    ItemTables, MapMarkConditionType, MapMarkCreateCondition, MapMarkCreateType, MaterialRow,
    OpenStateRow, ReputationCityRow, ReputationEntrance, ReputationEntranceRow,
    ReputationExploreRow, ReputationLevelRow, ReputationQuestRow, ResourcePack, RewardRow, Table,
    TriggerConfig, TypeName, WatcherTriggerType, WeaponTables,
};
use open_shen_types::{ItemCount, ItemId, ItemType, MainQuestId, RewardId, Uid, UnixMillis};

use crate::{investigation, reputation};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
const NOW: UnixMillis = UnixMillis(1_795_003_200_000);

/// Made up, as is every id below; its areas total 100 and 25 explore points.
pub(crate) const CITY: u32 = 1;
pub(crate) const AREA_1: u32 = 1;
const AREA_2: u32 = 2;
/// Mondstadt's official id, which the city row names.
const CITY_OPEN_STATE: u32 = 800;
pub(crate) const HOME_OPEN_STATE: u32 = 1500;
/// `OPEN_ADVENTURE_MANUAL_CITY_MENGDE`; as its 7.2 row, open by default and never stored.
const MANUAL_OPEN_STATE: u32 = 1101;

pub(crate) const GEM: ItemId = ItemId(9001);
/// Sorts before `GEM`, so a reward lists it first.
pub(crate) const CITY_EXP_ITEM: ItemId = ItemId(315);
pub(crate) const LEVEL_1_GEMS: u32 = 10;
pub(crate) const EXPLORE_GEMS: u32 = 20;
pub(crate) const TARGET_GEMS: u32 = 5;
pub(crate) const CHAPTER_GEMS: u32 = 50;

const LEVEL_REWARD: RewardId = RewardId(8101);
/// 150 city exp and `EXPLORE_GEMS`.
const EXPLORE_REWARD: RewardId = RewardId(8102);
const QUEST_REWARD: RewardId = RewardId(8103);
const TARGET_REWARD: RewardId = RewardId(8104);
const CHAPTER_REWARD: RewardId = RewardId(8105);

/// Needs 20% of the city explored.
pub(crate) const EXPLORE_20: u32 = 101;
pub(crate) const PARENT_QUEST: u32 = 391;

/// Open from the start, `CHAPTER_2` after its reward.
pub(crate) const CHAPTER_1: u32 = 1;
pub(crate) const CHAPTER_2: u32 = 2;
/// Opens at player level 20.
pub(crate) const CHAPTER_LEVEL: u32 = 3;
/// Opens with `HOME_OPEN_STATE`.
pub(crate) const CHAPTER_HOME: u32 = 4;
pub(crate) const TARGET_1: u32 = 1001;
pub(crate) const TARGET_2: u32 = 1002;
pub(crate) const TARGET_DISUSED: u32 = 1003;
/// In `CHAPTER_2`, which login leaves closed.
pub(crate) const TARGET_LOCKED: u32 = 2001;

/// Locked behind `MONSTER_UNLOCK_QUEST`.
pub(crate) const MONSTER_LOCKED: u32 = 1;
pub(crate) const MONSTER_NEVER_MARKED: u32 = 2;
/// On the map from player level 20.
pub(crate) const MONSTER_LEVEL_20: u32 = 3;
pub(crate) const MONSTER_UNLOCK_QUEST: u32 = 392;

fn reward(reward_id: RewardId, lines: &[(ItemId, u32)]) -> RewardRow {
    let lines = lines.iter().map(|&(item, count)| ItemCount { item, count });
    RewardRow {
        reward_id,
        reward_item_list: lines.collect(),
    }
}

fn level(level: u32, next_level_exp: u32) -> ReputationLevelRow {
    ReputationLevelRow {
        city_id: CITY,
        level,
        next_level_exp,
        reward_id: LEVEL_REWARD,
    }
}

fn entrance(
    entrance_id: ReputationEntrance,
    kind: EntranceCondType,
    param1: u32,
) -> ReputationEntranceRow {
    ReputationEntranceRow {
        city_id: CITY,
        entrance_id,
        cond_vec: vec![EntranceCond { kind, param1 }],
    }
}

fn chapter(id: u32, next: &[u32]) -> InvestigationRow {
    InvestigationRow {
        id,
        city_id: CITY,
        reward_id: CHAPTER_REWARD,
        next_investigation_id_list: next.to_vec(),
        ..InvestigationRow::default()
    }
}

/// A trigger no handler drives, so only `finish` moves it.
fn target(id: u32, investigation_id: u32) -> InvestigationTargetRow {
    InvestigationTargetRow {
        id,
        investigation_id,
        progress: 3,
        reward_id: TARGET_REWARD,
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::FetterLevelAvatarNum),
            params: ["", "", "", "", ""].map(Box::from),
        },
        ..InvestigationTargetRow::default()
    }
}

fn monster(id: u32, create: MapMarkCreateType) -> InvestigationMonsterRow {
    InvestigationMonsterRow {
        id,
        city_id: CITY,
        map_mark_create_type: create,
        ..InvestigationMonsterRow::default()
    }
}

fn exploration_tables(entrances_closed: bool) -> ExplorationTables {
    let totals = [(AREA_1, 100), (AREA_2, 25)].map(|(area_id, total_exp)| ExploreAreaTotalRow {
        area_id,
        total_exp,
        reputation_ratio: 0.0,
    });
    let city = ReputationCityRow {
        city_id: CITY,
        open_state: "OPEN_STATE_CITY_REPUATION_MENGDE".into(),
        explore_area_vec: vec![AREA_1, AREA_2],
        virtual_item_id: CITY_EXP_ITEM,
    };
    let explore = ReputationExploreRow {
        explore_id: EXPLORE_20,
        city_id: CITY,
        explore_progress: 20,
        reward_id: EXPLORE_REWARD,
    };
    let quest = ReputationQuestRow {
        city_id: CITY,
        parent_quest_id: MainQuestId(PARENT_QUEST),
        reward_id: QUEST_REWARD,
    };
    let mut entrances = vec![
        entrance(
            ReputationEntrance::Hunter,
            EntranceCondType::ReputationLevel,
            2,
        ),
        entrance(
            ReputationEntrance::Request,
            EntranceCondType::ReputationLevel,
            2,
        ),
    ];
    if entrances_closed {
        let explore = ReputationEntrance::Explore;
        entrances.push(entrance(explore, EntranceCondType::PlayerLevel, 99));
    }
    let chapters = vec![
        chapter(CHAPTER_1, &[CHAPTER_2]),
        chapter(CHAPTER_2, &[]),
        InvestigationRow {
            unlock_level: 20,
            ..chapter(CHAPTER_LEVEL, &[])
        },
        InvestigationRow {
            unlock_open_state_type: "OPEN_STATE_HOME".into(),
            ..chapter(CHAPTER_HOME, &[])
        },
    ];
    let targets = vec![
        target(TARGET_1, CHAPTER_1),
        target(TARGET_2, CHAPTER_1),
        InvestigationTargetRow {
            is_disuse: true,
            ..target(TARGET_DISUSED, CHAPTER_1)
        },
        target(TARGET_LOCKED, CHAPTER_2),
    ];
    let level_20 = MapMarkCreateCondition {
        condition_type: MapMarkConditionType::PlayerLevelAtLeast,
        condition_param: 20,
    };
    let monsters = vec![
        InvestigationMonsterRow {
            unlock_parent_quest_id: MainQuestId(MONSTER_UNLOCK_QUEST),
            ..monster(MONSTER_LOCKED, MapMarkCreateType::default())
        },
        monster(MONSTER_NEVER_MARKED, MapMarkCreateType::NeverCreate),
        InvestigationMonsterRow {
            map_mark_create_condition: level_20,
            ..monster(MONSTER_LEVEL_20, MapMarkCreateType::ExtraConditions)
        },
    ];

    ExplorationTables {
        explore_totals: Table::from_rows("totals", totals.to_vec()).unwrap(),
        reputation_cities: Table::from_rows("cities", vec![city]).unwrap(),
        reputation_levels: Table::from_rows(
            "levels",
            vec![level(1, 100), level(2, 100), level(3, 100), level(4, 0)],
        )
        .unwrap(),
        reputation_explores: Table::from_rows("explores", vec![explore]).unwrap(),
        reputation_quests: Table::from_rows("quests", vec![quest]).unwrap(),
        reputation_entrances: Table::from_rows("entrances", entrances).unwrap(),
        investigations: Table::from_rows("investigations", chapters).unwrap(),
        investigation_targets: Table::from_rows("targets", targets).unwrap(),
        investigation_monsters: Table::from_rows("monsters", monsters).unwrap(),
    }
}

fn test_pack(entrances_closed: bool) -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let closed = |id| OpenStateRow {
        id,
        ..OpenStateRow::default()
    };
    let manual = OpenStateRow {
        id: MANUAL_OPEN_STATE,
        default_state: true,
        allow_client_open: true,
        ..OpenStateRow::default()
    };
    let open_states = vec![closed(CITY_OPEN_STATE), manual, closed(HOME_OPEN_STATE)];
    pack.set_avatar(AvatarTables {
        open_states: Table::from_rows("open states", open_states).unwrap(),
        ..AvatarTables::default()
    });
    pack.set_weapon(WeaponTables::default());
    let gem = MaterialRow {
        id: GEM,
        item_type: ItemType::Material,
        stack_limit: 99_999,
        ..MaterialRow::default()
    };
    pack.set_item(ItemTables {
        materials: Table::from_rows("materials", vec![gem]).unwrap(),
        ..ItemTables::default()
    });
    let rewards = vec![
        reward(LEVEL_REWARD, &[(GEM, LEVEL_1_GEMS)]),
        reward(EXPLORE_REWARD, &[(CITY_EXP_ITEM, 150), (GEM, EXPLORE_GEMS)]),
        reward(QUEST_REWARD, &[(GEM, 30)]),
        reward(TARGET_REWARD, &[(GEM, TARGET_GEMS)]),
        reward(CHAPTER_REWARD, &[(GEM, CHAPTER_GEMS)]),
    ];
    pack.set_drops(DropTables {
        rewards: Table::from_rows("rewards", rewards).unwrap(),
        ..DropTables::default()
    });
    pack.set_exploration(exploration_tables(entrances_closed));
    pack
}

/// Player-quest's two conds, answered from a set so tests need no quest tables.
#[derive(Resource, Default)]
struct FinishedQuests(BTreeSet<u32>);

fn quest_finished(world: &World, _: Entity, params: [u32; 2]) -> bool {
    world
        .get_resource::<FinishedQuests>()
        .is_some_and(|quests| quests.0.contains(&params[0]))
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-exploration-quests",
    api: 1,
    build: |registrar| {
        registrar.add(crate::PLUGIN);
        registrar.init_world(|world, _| {
            register_cond(world, CondKind::QuestFinished, quest_finished);
            register_cond(world, CondKind::MainQuestFinished, quest_finished);
        });
    },
};

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login with an empty save, its notifies dropped.
    pub fn new() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(test_pack(false)),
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
        let player = harness.player;
        harness
            .registry
            .run_player_hooks(&mut harness.world, PlayerPhase::Login, player);
        harness.settle();
        harness.sent();
        harness
    }

    pub fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: Default::default(),
            sent_ms: None,
        }
    }

    pub fn call<Q, R>(&mut self, handler: fn(&mut World, &HandlerCtx, Q) -> R, req: Q) -> R {
        let ctx = self.ctx();
        handler(&mut self.world, &ctx, req)
    }

    pub fn open_city(&mut self) {
        let id = OpenStateId(CITY_OPEN_STATE);
        open_state::set(&mut self.world, self.player, id, 1);
        self.settle();
    }

    /// Gives the explore entrance a player level 99 cond.
    pub fn close_entrances(&mut self) {
        self.world.resource_mut::<GameData>().0 = Arc::new(test_pack(true));
    }

    pub fn finish_parent_quest(&mut self, main: u32) {
        let mut quests = self.world.get_resource_or_init::<FinishedQuests>();
        quests.0.insert(main);
    }

    pub fn level_up(&mut self, new: u32) {
        let old = self
            .world
            .get::<PlayerLevel>(self.player)
            .map_or(1, |level| level.0);
        self.world.entity_mut(self.player).insert(PlayerLevel(new));
        emit_player(
            &mut self.world,
            self.player,
            PlayerEventKind::LevelUp { old, new },
        );
        self.settle();
    }

    pub fn cond_holds(&self, kind: CondKind, params: [u32; 2]) -> bool {
        cond::eval(&self.world, self.player, CondKey { kind, params })
    }

    pub fn count(&self, item_id: ItemId) -> u32 {
        item::count(&self.world, self.player, item_id)
    }

    pub fn take_level(&mut self, level: u32) -> TakeCityReputationLevelRewardRsp {
        let req = TakeCityReputationLevelRewardReq {
            city_id: CITY,
            level,
            ..TakeCityReputationLevelRewardReq::default()
        };
        let rsp = self.call(reputation::on_take_level_reward, req);
        self.settle();
        rsp
    }

    pub fn take_explore(&mut self, ids: &[u32]) -> TakeCityReputationExploreRewardRsp {
        let req = TakeCityReputationExploreRewardReq {
            city_id: CITY,
            explore_id_list: ids.to_vec(),
            ..TakeCityReputationExploreRewardReq::default()
        };
        let rsp = self.call(reputation::on_take_explore_reward, req);
        self.settle();
        rsp
    }

    pub fn take_quest(&mut self, ids: &[u32]) -> TakeCityReputationParentQuestRsp {
        let req = TakeCityReputationParentQuestReq {
            city_id: CITY,
            parent_quest_list: ids.to_vec(),
            ..TakeCityReputationParentQuestReq::default()
        };
        let rsp = self.call(reputation::on_take_parent_quest_reward, req);
        self.settle();
        rsp
    }

    pub fn finish_target(&mut self, target: u32) {
        let id = WatcherId::new(WatcherKind::Investigation, target);
        open_shen_player_watcher::finish(&mut self.world, self.player, id);
        self.settle();
    }

    pub fn take_target(&mut self, target: u32) -> i32 {
        let req = TakeInvestigationTargetRewardReq {
            quest_id: target,
            ..TakeInvestigationTargetRewardReq::default()
        };
        let rsp = self.call(investigation::on_take_target_reward, req);
        self.settle();
        rsp.retcode
    }

    pub fn take_chapter(&mut self, id: u32) -> i32 {
        let req = TakeInvestigationRewardReq {
            id,
            ..TakeInvestigationRewardReq::default()
        };
        let rsp = self.call(investigation::on_take_reward, req);
        self.settle();
        rsp.retcode
    }

    pub fn monster_row(&self, id: u32) -> InvestigationMonsterRow {
        let data = self.world.resource::<GameData>().0.clone();
        data.exploration()
            .investigation_monsters
            .get(id)
            .unwrap()
            .clone()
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
