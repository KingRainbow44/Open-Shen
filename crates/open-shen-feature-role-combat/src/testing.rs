//! Test-only Theater tables and `Harness`: one restored player owning two avatars.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::{self, AddNotify};
use open_shen_proto::game::role_combat_avatar_pick::Detail;
use open_shen_proto::game::{
    ActionReasonType, RoleCombatAvatarPick, RoleCombatCoinChangeNotify, RoleCombatDataNotify,
    RoleCombatScheduleDetailNotify, RoleCombatSelectAvatarReq, RoleCombatSelectAvatarRsp,
};
use open_shen_proto::{Command, MessageKind, Packet};
use open_shen_resources::{
    AvatarRow, AvatarSkillDepotRow, AvatarTables, ItemTables, LocalTime, MultiTable, OpenStateRow,
    ResourcePack, RoleCombatActEntry, RoleCombatActMonster, RoleCombatActRollRow, RoleCombatActRow,
    RoleCombatActWave, RoleCombatAvatarConfigRow, RoleCombatExtraLevelTargetRow,
    RoleCombatLevelRow, RoleCombatRollLevel, RoleCombatScheduleRow, RoleCombatTables, Table,
    TrialAvatarRow, TrialAvatarTemplateRow, WeaponRow, WeaponTables,
};
use open_shen_types::{
    AvatarId, ClientSeq, ConfigId, DungeonId, GroupId, ItemId, MonsterId, SceneId, SkillDepotId,
    TimeZone, Uid, UnixMillis,
};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC, inside `SCHEDULE`.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);

pub(crate) const SCHEDULE: u32 = 31;
pub(crate) const DIFFICULTY: u32 = 127;
pub(crate) const GUEST: u32 = 6062;
pub(crate) const GUEST_AVATAR: AvatarId = AvatarId(10_000_096);
pub(crate) const GUEST_LEVEL: u32 = 70;
/// The dungeon of `SCHEDULE`'s first act at `DIFFICULTY`; pays `ACT_COIN` with no target finished.
pub(crate) const ACT_DUNGEON: DungeonId = DungeonId(149);
pub(crate) const ACT_COIN: u32 = 150;
/// The second act's dungeon; the act pays nothing.
pub(crate) const SECOND_ACT_DUNGEON: DungeonId = DungeonId(150);
/// After `roll_first_act`, the dungeon of the level the first act always rolls.
pub(crate) const ROLLED_ACT_DUNGEON: DungeonId = DungeonId(151);
pub(crate) const ROLLED_LEVEL: u32 = 911;
/// Act 1's one wave: this monster of its scene's group; act 2 has no waves.
pub(crate) const ACT_WAVE_MONSTER: (GroupId, ConfigId) = (GroupId(248_001_001), ConfigId(1005));

/// Act 1's targets: `TIME`, Swirl, then Swirl or Overloaded; Swirl alone has no act entry.
pub(crate) const TIME_TARGET: u32 = 3;
pub(crate) const SWIRL_TARGET: u32 = 1;
pub(crate) const SWIRL_COUNT: u32 = 2;
pub(crate) const SWIRL_OR_OVERLOADED_TARGET: u32 = 2;
pub(crate) const SWIRL_OR_OVERLOADED_COUNT: u32 = 3;
pub(crate) const SWIRL_OR_OVERLOADED_COIN: u32 = 30;
/// Every target row's own coin.
pub(crate) const TARGET_ROW_COIN: u32 = 20;

pub(crate) const FURINA: AvatarId = AvatarId(10_000_089);
pub(crate) const BENNETT: AvatarId = AvatarId(10_000_032);

const BLADE: ItemId = ItemId(11901);
const DEPOT: SkillDepotId = SkillDepotId(8901);

/// The Theater's own messages among `sent`, in send order; props and the rest dropped.
pub(crate) fn theater_kinds(sent: &[Packet]) -> Vec<MessageKind> {
    let theater = [
        RoleCombatCoinChangeNotify::KIND,
        RoleCombatDataNotify::KIND,
        RoleCombatScheduleDetailNotify::KIND,
    ];
    let kinds = sent.iter().map(Packet::kind);
    kinds.filter(|kind| theater.contains(kind)).collect()
}

pub(crate) fn at(text: &str) -> UnixMillis {
    LocalTime::parse(text).unwrap().in_zone(TimeZone::default())
}

fn role_combat_tables() -> RoleCombatTables {
    let schedule = |schedule_id, begin, end| RoleCombatScheduleRow {
        schedule_id,
        begin_time: LocalTime::parse(begin).unwrap(),
        end_time: LocalTime::parse(end).unwrap(),
        difficulty_ids: vec![DIFFICULTY - 1, DIFFICULTY],
        avatar_config_id: 1,
    };
    let schedules = vec![
        schedule(30, "2026-10-01 04:00:00", "2026-11-01 03:59:59"),
        schedule(SCHEDULE, "2026-11-01 04:00:00", "2026-12-01 03:59:59"),
    ];
    let config = RoleCombatAvatarConfigRow {
        avatar_config_id: 1,
        trial_ids: vec![GUEST],
    };
    let entry = |key, coin| RoleCombatActEntry { key, coin };
    let act = RoleCombatActRow {
        schedule_id: SCHEDULE,
        difficulty_id: DIFFICULTY,
        act_index: 1,
        level_id: 901,
        scene_id: SceneId(48_001),
        dungeon_id: Some(ACT_DUNGEON),
        entries: vec![
            entry(TIME_TARGET, ACT_COIN),
            entry(SWIRL_OR_OVERLOADED_TARGET, SWIRL_OR_OVERLOADED_COIN),
        ],
        waves: vec![RoleCombatActWave {
            wave: 1,
            monsters: vec![RoleCombatActMonster {
                group_id: ACT_WAVE_MONSTER.0,
                config_id: ACT_WAVE_MONSTER.1,
                monster_id: MonsterId(26_110_101),
                level: 90,
                affix_ids: vec![1526, 9009],
            }],
        }],
    };
    let second = RoleCombatActRow {
        act_index: 2,
        level_id: 902,
        scene_id: SceneId(48_002),
        dungeon_id: Some(SECOND_ACT_DUNGEON),
        entries: Vec::new(),
        waves: Vec::new(),
        ..act.clone()
    };
    RoleCombatTables {
        schedules: Table::from_rows("schedules", schedules).unwrap(),
        avatar_configs: Table::from_rows("avatar configs", vec![config]).unwrap(),
        levels: Table::from_rows("levels", vec![first_level()]).unwrap(),
        targets: Table::from_rows("targets", reaction_targets()).unwrap(),
        acts: MultiTable::from_rows("acts", vec![act, second]),
        act_rolls: Table::default(),
    }
}

/// Level 901, act 1's, with `TIME_TARGET` beside the two reaction targets.
fn first_level() -> RoleCombatLevelRow {
    RoleCombatLevelRow {
        id: 901,
        first_target_ids: vec![TIME_TARGET],
        second_target_ids: vec![SWIRL_TARGET],
        third_target_ids: vec![SWIRL_OR_OVERLOADED_TARGET],
    }
}

fn reaction_targets() -> Vec<RoleCombatExtraLevelTargetRow> {
    let target = |id, kind: &str, params: [String; 2]| RoleCombatExtraLevelTargetRow {
        id,
        kind: kind.to_owned(),
        params: params.to_vec(),
        coin: TARGET_ROW_COIN,
    };
    let reaction = "TRIGGER_ELEMENT_REACTION";
    vec![
        target(TIME_TARGET, "TIME", ["45".to_owned(), String::new()]),
        target(
            SWIRL_TARGET,
            reaction,
            ["{1}".to_owned(), SWIRL_COUNT.to_string()],
        ),
        target(
            SWIRL_OR_OVERLOADED_TARGET,
            reaction,
            ["{1,3}".to_owned(), SWIRL_OR_OVERLOADED_COUNT.to_string()],
        ),
    ]
}

/// A run of Furina alone at `DIFFICULTY`, standing in act 1 as 29804 leaves it.
pub(crate) fn in_act() -> Harness {
    let pick = RoleCombatAvatarPick {
        detail: Some(Detail::AvatarId(FURINA.0)),
        ..RoleCombatAvatarPick::default()
    };
    let req = RoleCombatSelectAvatarReq {
        pick_list: vec![pick],
        difficulty_id: DIFFICULTY,
        ..RoleCombatSelectAvatarReq::default()
    };
    let mut harness = Harness::new();
    harness.select(req);
    harness.fight_in(ACT_DUNGEON);
    harness.sent();
    harness
}

fn avatar_tables() -> AvatarTables {
    let avatar = |id| AvatarRow {
        id,
        initial_weapon: BLADE,
        skill_depot_id: DEPOT,
        ..AvatarRow::default()
    };
    let avatars = vec![avatar(FURINA), avatar(BENNETT), avatar(GUEST_AVATAR)];
    let depot = AvatarSkillDepotRow {
        id: DEPOT,
        ..AvatarSkillDepotRow::default()
    };
    let guest = TrialAvatarRow {
        trial_avatar_id: GUEST,
        trial_avatar_param_list: vec![GUEST_AVATAR.0, GUEST_LEVEL],
        ..TrialAvatarRow::default()
    };
    let template = TrialAvatarTemplateRow {
        trial_avatar_level: 1,
        ..TrialAvatarTemplateRow::default()
    };
    AvatarTables {
        avatars: Table::from_rows("avatars", avatars).unwrap(),
        skill_depots: Table::from_rows("depots", vec![depot]).unwrap(),
        trials: Table::from_rows("trials", vec![guest]).unwrap(),
        trial_templates: Table::from_rows("trial templates", vec![template]).unwrap(),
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
    pack.set_item(ItemTables::default());
    pack.set_role_combat(role_combat_tables());
    pack
}

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login with an empty save and two avatars, the login packets dropped.
    pub fn new() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(crate::PLUGIN);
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
        for avatar_id in [FURINA, BENNETT] {
            let reason = ActionReasonType::GM;
            avatar::obtain(
                &mut harness.world,
                harness.player,
                avatar_id,
                reason,
                AddNotify::Skip,
            );
        }
        harness.login();
        harness.sent();
        harness
    }

    pub fn login(&mut self) {
        let player = self.player;
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, player);
        self.settle();
    }

    /// Runs the registered 5537 handler as the player sent it, settles, returns its 5533.
    pub fn select(&mut self, req: RoleCombatSelectAvatarReq) -> RoleCombatSelectAvatarRsp {
        self.request(req)
    }

    /// Runs the registered request handler as the player sent it, settles, decodes the answer.
    pub fn request<Q: Command, P: Command>(&mut self, req: Q) -> P {
        let ctx = HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(1),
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

    /// As the game's seam leaves a 29804 that the player followed into `dungeon`.
    pub fn fight_in(&mut self, dungeon: DungeonId) {
        crate::begin_act(&mut self.world, self.player, dungeon);
        crate::arrive_in_act(&mut self.world, self.player, dungeon);
    }

    /// Gives the pack a closed `OPEN_STATE` row the player has not opened.
    pub fn close_theater(&mut self) {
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

    /// Gives act 1 a second level, `ROLLED_LEVEL`, and a roll that always picks it.
    pub fn roll_first_act(&mut self) {
        let mut tables = role_combat_tables();
        let mut acts: Vec<_> = tables.acts.iter().cloned().collect();
        let rolled = RoleCombatActRow {
            level_id: ROLLED_LEVEL,
            dungeon_id: Some(ROLLED_ACT_DUNGEON),
            ..acts[0].clone()
        };
        acts.push(rolled);
        let level = |level_id, weight| RoleCombatRollLevel { level_id, weight };
        let roll = RoleCombatActRollRow {
            schedule_id: SCHEDULE,
            difficulty_id: DIFFICULTY,
            act_index: 1,
            levels: vec![level(901, 0), level(ROLLED_LEVEL, 1)],
        };
        tables.acts = MultiTable::from_rows("acts", acts);
        tables.act_rolls = Table::from_rows("rolls", vec![roll]).unwrap();

        let mut pack = test_pack();
        pack.set_role_combat(tables);
        self.world.resource_mut::<GameData>().0 = Arc::new(pack);
    }

    pub fn set_now(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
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
