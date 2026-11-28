//! Test-only `Harness`: one restored player over a hand-built pack of achievements and codex rows.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::item::{self, ActionReason, GrantReport};
use open_shen_player_watcher::WatcherProgress;
use open_shen_proto::Packet;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{
    AchievementGoalRow, AchievementRow, AchievementTables, AvatarTables, ConstValueRow,
    ConstValues, DropTables, ItemTables, ItemUse, ItemUseOp, MaterialRow, PushTipsRow, QuestTables,
    ReliquaryMainPropRow, ResourcePack, RewardRow, Table, TriggerConfig, TypeName, WatcherTables,
    WatcherTriggerType, WeaponRow, WeaponTables,
};
use open_shen_types::{
    ClientSeq, FightProp, ItemCount, ItemId, ItemType, RewardId, Uid, UnixMillis,
};

use crate::achievement::state::{AchievementId, Achievements, Entry, GoalId, Status};
use crate::achievement::watch::watcher_id;
use crate::codex::index::tests::{
    BARE_TIP, BOOK_CODEX, ORE, PAID_TIP, RELIC_DEPOT, SWORD, TIP, UNREWARDED_TIP, UNWATCHED_TIP,
    codex_tables, monster_tables, reliquary_rows,
};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);

/// Made up, as is every id below. Two ores finish it.
pub(crate) const COLLECT: AchievementId = AchievementId(81_001);
/// One ore finishes it, and its watcher goes with it.
pub(crate) const ONE_ORE: AchievementId = AchievementId(81_002);
pub(crate) const DISUSED: AchievementId = AchievementId(81_003);
/// Its trigger has no handler, so it never moves.
pub(crate) const STUCK: AchievementId = AchievementId(81_004);
/// Both pay `CAPPED` up to its stack limit.
pub(crate) const CAPPED_A: AchievementId = AchievementId(81_005);
pub(crate) const CAPPED_B: AchievementId = AchievementId(81_006);
/// A two-stage chain on `STAGE_ORE`: one finishes the first stage, three the second.
pub(crate) const STAGE_ONE: AchievementId = AchievementId(81_007);
pub(crate) const STAGE_TWO: AchievementId = AchievementId(81_008);
/// No `progress`, so finished the moment its watcher is added.
pub(crate) const ZERO: AchievementId = AchievementId(81_011);

/// `COLLECT`, `ONE_ORE` and the disused one.
pub(crate) const GOAL: GoalId = GoalId(1);
/// `STUCK` alone.
pub(crate) const STUCK_GOAL: GoalId = GoalId(2);
/// The capped pair, with no reward.
pub(crate) const BARE_GOAL: GoalId = GoalId(3);
/// The stage chain; it has no goal row.
const STAGE_GOAL: GoalId = GoalId(4);

pub(crate) const GEM: ItemId = ItemId(201);
pub(crate) const CAPPED: ItemId = ItemId(9_001);
pub(crate) const STAGE_ORE: ItemId = ItemId(104_012);
/// Its use unlocks `BOOK_CODEX`.
pub(crate) const BOOK: ItemId = ItemId(100_178);
/// Five gems.
const ACHIEVEMENT_REWARD: RewardId = RewardId(800_001);
/// Fifty gems.
const GOAL_REWARD: RewardId = RewardId(890_001);
/// Ten of `CAPPED`, its whole stack.
const CAPPED_REWARD: RewardId = RewardId(800_005);
/// One gem, the rewarded test tips'.
const TIP_REWARD: RewardId = RewardId(300_001);

fn achievement(
    id: AchievementId,
    goal: GoalId,
    trigger: WatcherTriggerType,
    progress: u32,
    reward: RewardId,
) -> AchievementRow {
    AchievementRow {
        id: id.0,
        goal_id: goal.0,
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(trigger),
            params: [&*ORE.0.to_string(), "", "", "", ""].map(Box::from),
        },
        progress,
        finish_reward_id: reward,
        ..AchievementRow::default()
    }
}

fn stage(id: AchievementId, pre: Option<AchievementId>, progress: u32) -> AchievementRow {
    let obtain = WatcherTriggerType::ObtainMaterialNum;
    AchievementRow {
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(obtain),
            params: [&*STAGE_ORE.0.to_string(), "", "", "", ""].map(Box::from),
        },
        pre_stage_achievement_id: pre.map_or(0, |pre| pre.0),
        ..achievement(id, STAGE_GOAL, obtain, progress, ACHIEVEMENT_REWARD)
    }
}

pub(crate) fn achievement_tables() -> AchievementTables {
    let obtain = WatcherTriggerType::ObtainMaterialNum;
    let rows = vec![
        achievement(COLLECT, GOAL, obtain, 2, ACHIEVEMENT_REWARD),
        AchievementRow {
            is_delete_watcher_after_finish: true,
            ..achievement(ONE_ORE, GOAL, obtain, 1, ACHIEVEMENT_REWARD)
        },
        AchievementRow {
            is_disuse: true,
            ..achievement(DISUSED, GOAL, obtain, 1, ACHIEVEMENT_REWARD)
        },
        achievement(
            STUCK,
            STUCK_GOAL,
            WatcherTriggerType::GachaNum,
            1,
            ACHIEVEMENT_REWARD,
        ),
        achievement(CAPPED_A, BARE_GOAL, obtain, 1, CAPPED_REWARD),
        achievement(CAPPED_B, BARE_GOAL, obtain, 1, CAPPED_REWARD),
        stage(STAGE_ONE, None, 1),
        stage(STAGE_TWO, Some(STAGE_ONE), 3),
        achievement(ZERO, GoalId(0), obtain, 0, ACHIEVEMENT_REWARD),
    ];
    let goal = |id: GoalId, finish_reward_id| AchievementGoalRow {
        id: id.0,
        finish_reward_id,
    };
    let goals = vec![
        goal(GoalId(0), RewardId(0)),
        goal(GOAL, GOAL_REWARD),
        goal(STUCK_GOAL, GOAL_REWARD),
        goal(BARE_GOAL, RewardId(0)),
    ];
    AchievementTables {
        achievements: Table::from_rows("achievements", rows).unwrap(),
        goals: Table::from_rows("goals", goals).unwrap(),
        ..codex_tables()
    }
}

fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(AvatarTables::default());
    let material = |id, stack_limit| MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit,
        ..MaterialRow::default()
    };
    let unlock_codex = ItemUse {
        use_op: ItemUseOp::UnlockCodex,
        use_param: vec![BOOK_CODEX.to_string()],
    };
    let book = MaterialRow {
        item_use: vec![unlock_codex],
        use_on_gain: true,
        ..material(BOOK, 5)
    };
    let main_prop = ReliquaryMainPropRow {
        id: 1,
        prop_depot_id: RELIC_DEPOT,
        prop_type: FightProp::HpPercent,
        weight: 1,
    };
    let codex_guide = ConstValueRow {
        name: "CONST_VALUE_CODEX_GUIDE_PAPAM".to_owned(),
        value: vec!["29".to_owned(), "5".to_owned()],
    };
    pack.set_item(ItemTables {
        materials: Table::from_rows(
            "materials",
            vec![
                material(GEM, 99_999),
                material(ORE, 9_999),
                material(CAPPED, 10),
                material(STAGE_ORE, 9_999),
                book,
            ],
        )
        .unwrap(),
        reliquaries: Table::from_rows("reliquaries", reliquary_rows()).unwrap(),
        reliquary_main_props: Table::from_rows("main props", vec![main_prop]).unwrap(),
        const_values: ConstValues::from_rows("consts", vec![codex_guide]).unwrap(),
        ..ItemTables::default()
    });
    let sword = WeaponRow {
        id: SWORD,
        rank_level: 1,
        ..WeaponRow::default()
    };
    pack.set_weapon(WeaponTables {
        weapons: Table::from_rows("weapons", vec![sword]).unwrap(),
        ..WeaponTables::default()
    });
    let reward = |reward_id, item, count| RewardRow {
        reward_id,
        reward_item_list: vec![ItemCount { item, count }],
    };
    let rewards = vec![
        reward(ACHIEVEMENT_REWARD, GEM, 5),
        reward(GOAL_REWARD, GEM, 50),
        reward(CAPPED_REWARD, CAPPED, 10),
        reward(TIP_REWARD, GEM, 1),
    ];
    pack.set_drops(DropTables {
        rewards: Table::from_rows("rewards", rewards).unwrap(),
        ..DropTables::default()
    });
    pack.set_monster(monster_tables());
    pack.set_quest(QuestTables::default());
    let tip = |push_tips_id, watcher_id, reward_id| PushTipsRow {
        push_tips_id,
        watcher_id,
        reward_id,
        ..PushTipsRow::default()
    };
    let tips = vec![
        tip(TIP, TIP, TIP_REWARD.0),
        tip(BARE_TIP, 0, 0),
        tip(PAID_TIP, PAID_TIP, TIP_REWARD.0),
        tip(UNWATCHED_TIP, 0, TIP_REWARD.0),
        tip(UNREWARDED_TIP, UNREWARDED_TIP, 0),
    ];
    pack.set_watcher(WatcherTables {
        push_tips: Table::from_rows("push tips", tips).unwrap(),
        ..WatcherTables::default()
    });
    pack.set_achievement(achievement_tables());
    pack
}

/// Loads player-quest's save part alone, so a test can seed a `QuestBook`.
const QUEST_BOOK_PART: Plugin = Plugin {
    name: "quest-book-part",
    api: 1,
    build: |r| r.persist(open_shen_player_quest::QUEST_BOOK),
};

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first spawn with an empty save, its notifies dropped.
    pub fn new() -> Self {
        Self::with_save(&SaveEnvelope::default())
    }

    pub fn with_save(save: &SaveEnvelope) -> Self {
        let mut harness = Self::restored(save);
        harness.sent();
        harness
    }

    /// `with_save` keeping what the restore and its spawn hooks sent.
    pub fn restored(save: &SaveEnvelope) -> Self {
        let mut registrar = Registrar::new();
        registrar.add(crate::PLUGIN);
        registrar.add(QUEST_BOOK_PART);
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
            .restore_player(&mut harness.world, UID, save, WorldRole::Owner)
            .unwrap();
        harness.settle();
        harness
    }

    /// The player's save as a world move or logout would write it.
    pub fn save(&mut self) -> SaveEnvelope {
        let registry = self.registry.clone();
        registry
            .snapshot_player(&mut self.world, self.player)
            .unwrap()
            .envelope
    }

    pub fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    /// Runs `f` on the world and player, then settles.
    pub fn run<T>(&mut self, f: impl FnOnce(&mut World, Entity) -> T) -> T {
        let out = f(&mut self.world, self.player);
        self.settle();
        out
    }

    /// The player's `PlayerPhase::Spawned` hooks again, as a move into another world runs them.
    pub fn respawn(&mut self) {
        let player = self.player;
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Spawned, player);
        self.settle();
    }

    pub fn grant(&mut self, item: ItemId, count: u32) -> GrantReport {
        let reason = ActionReason::new(ActionReasonType::GM);
        self.run(|world, player| item::grant(world, player, &[ItemCount { item, count }], reason))
    }

    pub fn count(&self, item: ItemId) -> u32 {
        item::count(&self.world, self.player, item)
    }

    pub fn progress(&self, id: AchievementId) -> Option<WatcherProgress> {
        open_shen_player_watcher::progress(&self.world, self.player, watcher_id(id))
    }

    pub fn achievements(&self) -> Achievements {
        self.world
            .get::<Achievements>(self.player)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_entry(&mut self, id: AchievementId, status: Status) {
        let entry = Entry {
            status,
            finished_at_secs: 1,
        };
        let mut player = self.world.entity_mut(self.player);
        let mut state = player.entry::<Achievements>().or_default().into_mut();
        state.entries.insert(id, entry);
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
