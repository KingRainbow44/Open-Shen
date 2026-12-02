//! Test-only tower tables and `Harness`: one restored player, three avatars, a tower pack.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::{self, AddNotify};
use open_shen_player_core::item;
use open_shen_proto::game::{ActionReasonType, TowerTeam, TowerTeamSelectReq};
use open_shen_proto::{Command, Packet};
use open_shen_resources::{
    AvatarRow, AvatarTables, ConstValueRow, ConstValues, DropCountLimits, DropTables, ItemTables,
    LocalTime, MaterialRow, OpenStateRow, ResourcePack, RewardControlRow, RewardRow, Table,
    TowerBuffRow, TowerFloorRow, TowerLevelRow, TowerRewardRow, TowerScheduleDetail,
    TowerScheduleRow, TowerTables, WatcherTables, WeaponRow, WeaponTables,
};
use open_shen_types::{
    AvatarId, DungeonId, Guid, ItemCount, ItemId, ItemType, RewardId, TimeZone, Uid, UnixMillis,
};

use crate::TowerBuffId;
use crate::progress::{SelectTowerBuff, SurrenderTowerLevel};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC, inside `SCHEDULE`.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);

/// 2026-10-16 to 11-16, `FLOOR_4` opening a week after `FLOOR_3`.
pub(crate) const PREVIOUS_SCHEDULE: u32 = 1;
/// 2026-11-16 to 12-16, both floors at once.
pub(crate) const SCHEDULE: u32 = 2;
pub(crate) const REWARD_GROUP: u32 = 2;

pub(crate) const FLOOR_1: u32 = 901;
pub(crate) const FLOOR_2: u32 = 902;
pub(crate) const FLOOR_3: u32 = 911;
pub(crate) const FLOOR_4: u32 = 912;
pub(crate) const GROUP_1: u32 = 91;
/// `FLOOR_1`'s first level id.
pub(crate) const LEVEL_1: u32 = GROUP_1 * 100 + 1;

/// The reward group's star chests for floor index 3; `FLOOR_3`'s own row names others.
pub(crate) const GROUP_STARS_3: RewardId = RewardId(8301);
pub(crate) const GROUP_STARS_6: RewardId = RewardId(8302);
pub(crate) const GROUP_STARS_9: RewardId = RewardId(8303);
pub(crate) const FLOOR_STARS_3: RewardId = RewardId(8401);
pub(crate) const FLOOR_STARS_6: RewardId = RewardId(8402);
pub(crate) const GROUP_ROOM_1: RewardId = RewardId(8501);
pub(crate) const FIRST_PASS: RewardId = RewardId(8601);

/// Offered on every level: `FLOOR_BUFF` from the first list, `LEVEL_BUFF` from the second.
pub(crate) const FLOOR_BUFF: TowerBuffId = TowerBuffId(1);
pub(crate) const LEVEL_BUFF: TowerBuffId = TowerBuffId(2);
/// Never offered.
pub(crate) const IMMEDIATE_BUFF: TowerBuffId = TowerBuffId(3);

pub(crate) const GEM: ItemId = ItemId(9001);

pub(crate) const KEQING: AvatarId = AvatarId(10000901);
pub(crate) const BENNETT: AvatarId = AvatarId(10000902);
pub(crate) const XIANGLING: AvatarId = AvatarId(10000903);
const BLADE: ItemId = ItemId(11901);

pub(crate) fn at(text: &str) -> UnixMillis {
    LocalTime::parse(text).unwrap().in_zone(TimeZone::default())
}

fn local(text: &str) -> LocalTime {
    LocalTime::parse(text).unwrap()
}

fn detail(floors: &[u32], open: &str) -> TowerScheduleDetail {
    TowerScheduleDetail {
        floor_list: floors.to_vec(),
        open_time: local(open),
    }
}

/// `SCHEDULE`'s row; tests copy it under another id.
pub(crate) fn schedule_row(schedule_id: u32) -> TowerScheduleRow {
    TowerScheduleRow {
        schedule_id,
        entrance_floor_id: vec![FLOOR_1, FLOOR_2],
        schedules: vec![detail(&[FLOOR_3, FLOOR_4], "2026-11-16 04:00:00")],
        close_time: local("2026-12-16 03:59:59"),
        reward_group: REWARD_GROUP,
        ..TowerScheduleRow::default()
    }
}

fn floor(floor_id: u32, floor_index: u32, team_num: u32) -> TowerFloorRow {
    TowerFloorRow {
        floor_id,
        floor_index,
        level_group_id: floor_id - 810,
        team_num,
        unlock_star_count: 6,
        ..TowerFloorRow::default()
    }
}

/// Level ids and dungeon ids are `group * 100 + index`, the monster level 20 plus the index.
fn levels(level_group_id: u32) -> [TowerLevelRow; 3] {
    [1, 2, 3].map(|level_index| TowerLevelRow {
        level_id: level_group_id * 100 + level_index,
        level_group_id,
        level_index,
        dungeon_id: DungeonId(level_group_id * 100 + level_index),
        monster_level: 20 + level_index,
        first_pass_reward_id: FIRST_PASS,
        tower_buff_config_str_list: vec!["1:100".to_owned(), "2:100".to_owned()],
        ..TowerLevelRow::default()
    })
}

fn buff(tower_buff_id: TowerBuffId, lasting: &str) -> TowerBuffRow {
    TowerBuffRow {
        tower_buff_id: tower_buff_id.0,
        buff_id: 701_000 + tower_buff_id.0,
        lasting_type: format!("TOWER_BUFF_LASTING_{lasting}"),
    }
}

pub(crate) fn tower_tables() -> TowerTables {
    let previous = TowerScheduleRow {
        schedule_id: PREVIOUS_SCHEDULE,
        schedules: vec![
            detail(&[FLOOR_3], "2026-10-16 04:00:00"),
            detail(&[FLOOR_4], "2026-10-23 04:00:00"),
        ],
        close_time: local("2026-11-16 03:59:59"),
        reward_group: 1,
        ..schedule_row(PREVIOUS_SCHEDULE)
    };
    let floors = vec![
        floor(FLOOR_1, 1, 1),
        floor(FLOOR_2, 2, 2),
        TowerFloorRow {
            reward_id_three_stars: FLOOR_STARS_3,
            reward_id_six_stars: FLOOR_STARS_6,
            ..floor(FLOOR_3, 3, 2)
        },
        floor(FLOOR_4, 4, 2),
    ];
    let levels = [FLOOR_1, FLOOR_2, FLOOR_3, FLOOR_4]
        .into_iter()
        .flat_map(|floor_id| levels(floor_id - 810))
        .collect();
    let group = TowerRewardRow {
        reward_group: REWARD_GROUP,
        floor: 3,
        reward_id_3_stars: GROUP_STARS_3,
        reward_id_6_stars: GROUP_STARS_6,
        reward_id_9_stars: GROUP_STARS_9,
        reward_id_room: vec![GROUP_ROOM_1],
    };
    TowerTables {
        schedules: Table::from_rows("schedules", vec![previous, schedule_row(SCHEDULE)]).unwrap(),
        floors: Table::from_rows("floors", floors).unwrap(),
        levels: Table::from_rows("levels", levels).unwrap(),
        rewards: Table::from_rows("rewards", vec![group]).unwrap(),
        buffs: Table::from_rows(
            "buffs",
            vec![
                buff(FLOOR_BUFF, "FLOOR"),
                buff(LEVEL_BUFF, "LEVEL"),
                buff(IMMEDIATE_BUFF, "IMMEDIATE"),
            ],
        )
        .unwrap(),
        ..TowerTables::default()
    }
}

fn reward(reward_id: RewardId, count: u32) -> RewardRow {
    RewardRow {
        reward_id,
        reward_item_list: vec![ItemCount { item: GEM, count }],
    }
}

fn item_tables(consts: Vec<ConstValueRow>) -> ItemTables {
    let gem = MaterialRow {
        id: GEM,
        item_type: ItemType::Material,
        stack_limit: 99_999,
        ..MaterialRow::default()
    };
    ItemTables {
        const_values: ConstValues::from_rows("consts", consts).unwrap(),
        materials: Table::from_rows("materials", vec![gem]).unwrap(),
        ..ItemTables::default()
    }
}

fn drop_tables(reward_controls: Vec<RewardControlRow>) -> DropTables {
    let rewards = vec![
        reward(GROUP_STARS_3, 1),
        reward(GROUP_STARS_6, 10),
        reward(GROUP_STARS_9, 100),
        reward(FLOOR_STARS_3, 1000),
        reward(FLOOR_STARS_6, 1000),
        reward(GROUP_ROOM_1, 50),
        reward(FIRST_PASS, 5),
    ];
    DropTables {
        rewards: Table::from_rows("rewards", rewards).unwrap(),
        reward_controls: Table::from_rows("reward controls", reward_controls).unwrap(),
        ..DropTables::default()
    }
}

fn avatar_tables() -> AvatarTables {
    let avatar = |id| AvatarRow {
        id,
        initial_weapon: BLADE,
        ..AvatarRow::default()
    };
    let avatars = vec![avatar(KEQING), avatar(BENNETT), avatar(XIANGLING)];
    AvatarTables {
        avatars: Table::from_rows("avatars", avatars).unwrap(),
        ..AvatarTables::default()
    }
}

fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(avatar_tables());
    let blade = WeaponRow {
        id: BLADE,
        ..WeaponRow::default()
    };
    pack.set_weapon(WeaponTables {
        weapons: Table::from_rows("weapons", vec![blade]).unwrap(),
        ..WeaponTables::default()
    });
    pack.set_item(item_tables(Vec::new()));
    pack.set_drops(drop_tables(Vec::new()));
    pack.set_tower(tower_tables());
    pack.set_watcher(WatcherTables::default());
    pack
}

#[derive(Resource, Clone, Default)]
pub(crate) struct Pushed {
    pub selects: Vec<SelectTowerBuff>,
    pub surrenders: Vec<SurrenderTowerLevel>,
}

fn pushed(world: &mut World) -> Mut<'_, Pushed> {
    world.get_resource_or_init::<Pushed>()
}

const CAPTURE: Plugin = Plugin {
    name: "test-tower-capture",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.on_intent::<SelectTowerBuff>(|world, intent| pushed(world).selects.push(intent));
        r.on_intent::<SurrenderTowerLevel>(|world, intent| pushed(world).surrenders.push(intent));
    },
};

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login with an empty save, three avatars, the login notifies dropped.
    pub fn new() -> Self {
        let mut registrar = Registrar::new();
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
        for avatar_id in [KEQING, BENNETT, XIANGLING] {
            let reason = ActionReasonType::GM;
            avatar::obtain(
                &mut harness.world,
                harness.player,
                avatar_id,
                reason,
                AddNotify::Skip,
            );
        }
        let player = harness.player;
        harness
            .registry
            .run_player_hooks(&mut harness.world, PlayerPhase::Login, player);
        harness.settle();
        harness.sent();
        harness
    }

    /// Gives the pack a closed `OPEN_STATE` row; 7.2 has none, which reads as open.
    pub fn close_tower(&mut self) {
        let closed = OpenStateRow {
            id: crate::OPEN_STATE.0,
            ..OpenStateRow::default()
        };
        let mut pack = test_pack();
        let mut avatars = avatar_tables();
        avatars.open_states = Table::from_rows("open states", vec![closed]).unwrap();
        pack.set_avatar(avatars);
        self.world.resource_mut::<GameData>().0 = Arc::new(pack);
    }

    /// Swaps in other tower tables, the rest of the test pack kept.
    pub fn set_tower(&mut self, tables: TowerTables) {
        let mut pack = test_pack();
        pack.set_tower(tables);
        self.world.resource_mut::<GameData>().0 = Arc::new(pack);
    }

    /// `set_tower`, with `capped` granted once ever and refused after.
    pub fn set_tower_capping(&mut self, tables: TowerTables, capped: RewardId) {
        let once = RewardControlRow {
            reward_id: capped,
            count_limits: DropCountLimits {
                history: Some(1),
                ..DropCountLimits::default()
            },
            ..RewardControlRow::default()
        };
        let switch = ConstValueRow {
            name: "CONST_VALUE_OUTPUT_CONTROL_SWITCH".to_owned(),
            value: vec!["1".to_owned()],
        };
        let mut pack = test_pack();
        pack.set_tower(tables);
        pack.set_item(item_tables(vec![switch]));
        pack.set_drops(drop_tables(vec![once]));
        self.world.resource_mut::<GameData>().0 = Arc::new(pack);
    }

    /// Teams for `floor` through the select request: Keqing, then Bennett on a two-team floor.
    pub fn choose_teams(&mut self, floor: u32) {
        let past_cooldown = self.world.resource::<WallClock>().now().0 + 4000;
        self.set_now(UnixMillis(past_cooldown));
        let team_num = self
            .world
            .resource::<GameData>()
            .0
            .tower()
            .floors
            .get(floor)
            .unwrap()
            .team_num;
        let tower_team_list = [KEQING, BENNETT]
            .into_iter()
            .zip(1..=team_num)
            .map(|(avatar_id, tower_team_id)| TowerTeam {
                tower_team_id,
                avatar_guid_list: vec![self.guid(avatar_id).0],
                ..TowerTeam::default()
            })
            .collect();
        let req = TowerTeamSelectReq {
            floor_id: floor,
            tower_team_list,
            ..TowerTeamSelectReq::default()
        };
        crate::team::select_teams(&mut self.world, self.player, &req).unwrap();
        self.settle();
        self.sent();
    }

    /// The intents pushed so far, taken.
    pub fn pushed(&mut self) -> Pushed {
        std::mem::take(&mut *pushed(&mut self.world))
    }

    /// Runs the registered request handler as the player sent it, settles, decodes the answer.
    pub fn request<Q: Command, P: Command>(&mut self, req: Q) -> P {
        let ctx = HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        let registry = self.registry.clone();
        let Some(Handler::Request(handler)) = registry.handler(Q::KIND) else {
            panic!("no request handler for {:?}", Q::KIND);
        };
        let packet = handler(&mut self.world, &ctx, req.into());
        self.settle();
        P::try_from(packet).unwrap_or_else(|_| panic!("the response is not the one asked for"))
    }

    pub fn guid(&self, avatar_id: AvatarId) -> Guid {
        let avatar = avatar::by_id(&self.world, self.player, avatar_id).unwrap();
        self.world.get::<ObjectGuid>(avatar).unwrap().0
    }

    pub fn count(&self, item_id: ItemId) -> u32 {
        item::count(&self.world, self.player, item_id)
    }

    pub fn set_now(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
    }

    /// Moves the wall clock to `now` and fires the timers due by then.
    pub fn advance_to(&mut self, now: UnixMillis) {
        self.set_now(now);
        fire_due(&mut self.world, &mut |_| {});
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
