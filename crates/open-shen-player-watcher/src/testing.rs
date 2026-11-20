//! Test-only `Harness`: one restored player over a hand-built pack with a few global watchers.

use std::collections::BTreeSet;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic::cond::{CondKind, register_cond};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_core::event::{PlayerEventKind, emit_player};
use open_shen_player_core::item::grant;
use open_shen_player_core::scene_progress;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::Packet;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{
    AvatarTables, GlobalWatcherRow, ItemTables, MaterialRow, PushTipsRow, ReliquaryRow,
    ResourcePack, ScenePoint, ScenePointKind, ScenePoints, SceneTables, Table, TriggerConfig,
    TypeName, WatcherPredicate, WatcherPredicateType, WatcherTables, WatcherTriggerType,
    WeaponTables,
};
use open_shen_types::{
    ClientSeq, ItemCount, ItemId, ItemType, PointId, QuestId, SceneId, Uid, UnixMillis,
};

use crate::event::WatcherProgressed;
use crate::state::{WatcherConfig, WatcherId, WatcherProgress, Watchers};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
/// Made up, as is every id below.
pub(crate) const ITEM: ItemId = ItemId(900_001);
pub(crate) const OTHER_ITEM: ItemId = ItemId(900_002);
pub(crate) const RELIC_RANK_4: ItemId = ItemId(900_104);
pub(crate) const RELIC_RANK_5: ItemId = ItemId(900_105);
/// No predicate; two of `ITEM` finish it and start `TIP`.
pub(crate) const LOOSE_GLOBAL: u32 = 7001;
/// Live once `GATE_QUEST` is finished; five of `ITEM`.
pub(crate) const GATED_GLOBAL: u32 = 7002;
pub(crate) const GATE_QUEST: QuestId = QuestId(35101);
/// Waits on the current avatar, which nothing provides yet.
pub(crate) const AVATAR_GLOBAL: u32 = 7003;
/// Its trigger has no handler.
const GACHA_GLOBAL: u32 = 7004;
pub(crate) const TIP: u32 = 7101;
pub(crate) const TEYVAT: SceneId = SceneId(3);
/// Two waypoints of `TEYVAT`, locked until unlocked.
pub(crate) const WAYPOINT: PointId = PointId(547);
pub(crate) const OTHER_WAYPOINT: PointId = PointId(548);

pub(crate) fn config(kind: WatcherTriggerType, params: [&str; 5], progress: u32) -> WatcherConfig {
    WatcherConfig {
        trigger: TypeName::Known(kind),
        params: params.map(Box::from),
        progress,
    }
}

fn trigger(kind: WatcherTriggerType, param: &str) -> TriggerConfig {
    TriggerConfig {
        trigger: TypeName::Known(kind),
        params: [param, "", "", "", ""].map(Box::from),
    }
}

fn predicate(kind: WatcherPredicateType, params: Vec<u32>) -> WatcherPredicate {
    WatcherPredicate { kind, params }
}

fn global(
    id: u32,
    predicates: Vec<WatcherPredicate>,
    trigger: TriggerConfig,
    progress: u32,
) -> GlobalWatcherRow {
    GlobalWatcherRow {
        id,
        predicate_configs: predicates,
        trigger_config: trigger,
        progress,
        is_disuse: false,
    }
}

fn watcher_tables() -> WatcherTables {
    let padding = predicate(WatcherPredicateType::None, vec![0]);
    let globals = vec![
        global(
            LOOSE_GLOBAL,
            vec![padding.clone()],
            trigger(WatcherTriggerType::ObtainMaterialNum, "900001"),
            2,
        ),
        global(
            GATED_GLOBAL,
            vec![
                predicate(WatcherPredicateType::QuestFinish, vec![GATE_QUEST.0, 0]),
                padding.clone(),
            ],
            trigger(WatcherTriggerType::ObtainMaterialNum, "900001"),
            5,
        ),
        global(
            AVATAR_GLOBAL,
            vec![predicate(WatcherPredicateType::CurrentAvatar, vec![2, 12])],
            trigger(WatcherTriggerType::CombatConfigCommon, "Ability:Modifier"),
            1,
        ),
        global(
            GACHA_GLOBAL,
            vec![padding],
            trigger(WatcherTriggerType::GachaNum, ""),
            1,
        ),
    ];
    let tips = vec![PushTipsRow {
        push_tips_id: TIP,
        watcher_id: LOOSE_GLOBAL,
        reward_id: 0,
    }];
    WatcherTables {
        globals: Table::from_rows("GlobalWatcherConfigData.json", globals).unwrap(),
        push_tips: Table::from_rows("PushTipsConfigData.json", tips).unwrap(),
    }
}

fn item_tables() -> ItemTables {
    let material = |id| MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit: 9999,
        ..MaterialRow::default()
    };
    let relic = |id, rank_level| ReliquaryRow {
        id,
        rank_level,
        ..ReliquaryRow::default()
    };
    ItemTables {
        materials: Table::from_rows(
            "MaterialExcelConfigData.json",
            vec![material(ITEM), material(OTHER_ITEM)],
        )
        .unwrap(),
        reliquaries: Table::from_rows(
            "ReliquaryExcelConfigData.json",
            vec![relic(RELIC_RANK_4, 4), relic(RELIC_RANK_5, 5)],
        )
        .unwrap(),
        ..ItemTables::default()
    }
}

fn scene_tables() -> SceneTables {
    let waypoint = || ScenePoint {
        kind: ScenePointKind::SceneTransPoint,
        ..ScenePoint::default()
    };
    let points = [(WAYPOINT, waypoint()), (OTHER_WAYPOINT, waypoint())];
    let file = ScenePoints {
        points: points.into_iter().collect(),
    };
    SceneTables {
        points: [(TEYVAT, file)].into_iter().collect(),
        ..SceneTables::default()
    }
}

pub(crate) fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(AvatarTables::default());
    pack.set_weapon(WeaponTables::default());
    pack.set_item(item_tables());
    pack.set_scene(scene_tables());
    pack.set_watcher(watcher_tables());
    pack
}

#[derive(Resource, Default)]
struct FinishedQuests(BTreeSet<u32>);

#[derive(Resource, Default)]
struct ProgressLog(Vec<WatcherProgressed>);

fn quest_finished(world: &World, _: Entity, params: [u32; 2]) -> bool {
    world
        .get_resource::<FinishedQuests>()
        .is_some_and(|quests| quests.0.contains(&params[0]))
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-watcher-log",
    api: 1,
    build: |registrar| {
        registrar.add(crate::PLUGIN);
        registrar.init_world(|world, _| {
            register_cond(world, CondKind::QuestFinished, quest_finished);
        });
        registrar.on_event::<WatcherProgressed>(|world, event| {
            world.get_resource_or_init::<ProgressLog>().0.push(*event);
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
    /// A first login with an empty save, settled, packets dropped, the burst not yet run.
    pub fn new() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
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

    /// The `Login` hooks, then the burst, as the game runs them.
    pub fn login(&mut self) {
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, self.player);
        self.settle();
        self.registry.run_login_burst(&mut self.world, self.player);
        self.settle();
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

    pub fn run(&mut self, act: impl FnOnce(&mut World, Entity)) {
        act(&mut self.world, self.player);
        self.settle();
    }

    pub fn add(&mut self, id: WatcherId, config: &WatcherConfig) {
        self.run(|world, player| crate::api::add(world, player, id, config));
    }

    pub fn feed(&mut self, event: crate::input::WatcherEvent) {
        self.run(|world, player| crate::input::feed(world, player, &event));
    }

    pub fn progress(&self, id: WatcherId) -> Option<WatcherProgress> {
        crate::api::progress(&self.world, self.player, id)
    }

    pub fn set_dormant(&mut self, id: WatcherId, cur: u32) {
        let mut entity = self.world.entity_mut(self.player);
        let mut watchers = entity.entry::<Watchers>().or_default().into_mut();
        let saved = crate::state::Saved {
            cur,
            ..Default::default()
        };
        watchers.dormant.insert(id, saved);
    }

    pub fn obtain(&mut self, item: ItemId, count: u32) {
        let line = ItemCount { item, count };
        let reason = ActionReasonType::GATHER.into();
        self.run(|world, player| {
            grant(world, player, &[line], reason);
        });
    }

    pub fn pay(&mut self, item: ItemId, count: u32) {
        let kind = PlayerEventKind::ItemsLost {
            items: vec![ItemCount { item, count }],
            reason: ActionReasonType::COMBINE,
        };
        self.run(|world, player| emit_player(world, player, kind));
    }

    pub fn level_up(&mut self, old: u32, new: u32) {
        let kind = PlayerEventKind::LevelUp { old, new };
        self.run(|world, player| emit_player(world, player, kind));
    }

    pub fn set_level(&mut self, level: u32) {
        set_prop(
            &mut self.world,
            self.player,
            PlayerProp::PlayerLevel,
            i64::from(level),
        );
        self.settle();
    }

    pub fn unlock_point(&mut self, scene: SceneId, point: PointId) {
        self.run(|world, player| {
            assert!(scene_progress::unlock_point(world, player, scene, point));
        });
    }

    pub fn enter_dungeon(&mut self) {
        self.world.entity_mut(self.player).insert(WorldFacts {
            scene_id: SceneId(4001),
            players: 1,
            in_own_world: true,
            is_host: true,
            in_dungeon: true,
            world_mp: false,
        });
    }

    pub fn finish_quest(&mut self, quest: QuestId) {
        self.world
            .get_resource_or_init::<FinishedQuests>()
            .0
            .insert(quest.0);
    }

    pub fn unfinish_quest(&mut self, quest: QuestId) {
        self.world
            .get_resource_or_init::<FinishedQuests>()
            .0
            .remove(&quest.0);
    }

    pub fn take_progressed(&mut self) -> Vec<WatcherProgressed> {
        std::mem::take(&mut self.world.get_resource_or_init::<ProgressLog>().0)
    }

    pub fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    /// Everything sent since the last call.
    pub fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    pub fn only_sent<M: TryFrom<Packet>>(&mut self) -> M {
        let sent = self.sent();
        assert_eq!(
            sent.len(),
            1,
            "{:?}",
            sent.iter().map(Packet::kind).collect::<Vec<_>>()
        );
        decode(sent[0].clone())
    }
}

/// Every packet of `M`'s kind, in send order.
pub(crate) fn of<M: TryFrom<Packet>>(sent: &[Packet]) -> Vec<M> {
    sent.iter()
        .filter_map(|packet| M::try_from(packet.clone()).ok())
        .collect()
}

fn decode<M: TryFrom<Packet>>(packet: Packet) -> M {
    let kind = packet.kind();
    M::try_from(packet).unwrap_or_else(|_| panic!("a {kind:?} of another type"))
}
