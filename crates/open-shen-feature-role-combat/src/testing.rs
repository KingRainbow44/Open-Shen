//! Test-only Theater tables and `Harness`: one restored player owning two avatars.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::{self, AddNotify};
use open_shen_player_core::item;
use open_shen_proto::game::role_combat_avatar_pick::Detail;
use open_shen_proto::game::{
    ActionReasonType, RoleCombatAvatarPick, RoleCombatCoinChangeNotify, RoleCombatDataNotify,
    RoleCombatScheduleDetailNotify, RoleCombatSelectAvatarReq, RoleCombatSelectAvatarRsp,
};
use open_shen_proto::{Command, MessageKind, Packet};
use open_shen_resources::{
    AvatarRow, AvatarSkillDepotRow, AvatarTables, CharMasterKeyRow, CharMasterLevelRow,
    CharMasterOverallRow, CharMasterTables, DropTables, ItemTables, LocalTime, MaterialRow,
    OpenStateRow, ResourcePack, RewardRow, RoleCombatAvatarConfigRow, RoleCombatBuildRow,
    RoleCombatBuildTagRow, RoleCombatChanceEffectRow, RoleCombatChanceRow, RoleCombatDifficultyRow,
    RoleCombatExtraLevelTargetRow, RoleCombatFightEntry, RoleCombatFightMonster,
    RoleCombatFightRuleRow, RoleCombatLevelFightRow, RoleCombatLevelRow, RoleCombatMedalRewardRow,
    RoleCombatOneOffRewardRow, RoleCombatOneOffTarotRewardRow, RoleCombatRewardRow,
    RoleCombatRoundRow, RoleCombatScheduleRow, RoleCombatTables, Table, TrialAvatarRow,
    TrialAvatarTemplateRow, WatcherTables, WeaponRow, WeaponTables,
};
use open_shen_types::{
    AvatarId, ClientSeq, DungeonId, GroupId, Guid, ItemCount, ItemId, ItemType, MonsterId,
    RewardId, SceneId, SkillDepotId, TimeZone, Uid, UnixMillis,
};

use crate::run::Run;
use crate::run::cast::{Cast, CastSource};
use crate::{ScheduleId, TrialAvatarId};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC, inside `SCHEDULE`.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);

pub(crate) const SCHEDULE: u32 = 31;
/// `SCHEDULE` on its own dates.
pub(crate) const FIRST_RUN: ScheduleId = ScheduleId { id: SCHEDULE, repeat: 0 };
/// The one second between `SCHEDULE` and the season after it.
pub(crate) const OFF_SEASON: &str = "2026-12-01 03:59:59";
pub(crate) const DIFFICULTY: u32 = 127;
pub(crate) const GUEST: u32 = 6062;
pub(crate) const GUEST_AVATAR: AvatarId = AvatarId(10_000_096);
pub(crate) const GUEST_LEVEL: u32 = 70;

/// `DIFFICULTY` has two rounds and one arcana act, which the second round opens.
pub(crate) const OPENING_COIN: u32 = 160;
pub(crate) const EXTRA_ALTERNATE_COIN: u32 = 30;
pub(crate) const EXTRA_ALTERNATE_LEVELS: u32 = 2;
pub(crate) const ALTERNATE_COUNT: u32 = 1;
pub(crate) const FIGHT_COUNT: u32 = 2;
pub(crate) const EVENT_COUNT: u32 = 2;
pub(crate) const EVENT_REFRESHES: u32 = 2;
pub(crate) const FIGHT_POOL: u32 = 2283;
const TAROT_POOL: u32 = 10_014;
pub(crate) const ROUND_MONSTER_LEVEL: u32 = 84;
pub(crate) const TAROT_MONSTER_LEVEL: u32 = 99;

/// The first round offers two levels and an elite one, only the first with targets.
pub(crate) const FIRST_LEVEL: u32 = 901;
pub(crate) const OTHER_FIRST_LEVEL: u32 = 902;
pub(crate) const ELITE_LEVEL: u32 = 904;
/// Tagged like the first round's, without a fight.
const FIGHTLESS_LEVEL: u32 = 903;
pub(crate) const SECOND_LEVEL: u32 = 911;
pub(crate) const TAROT_LEVEL: u32 = 961;
pub(crate) const LEVEL_COIN: u32 = 90;
const FIRST_TAG: u32 = 301;
const ELITE_TAG: u32 = 30_100;
const SECOND_TAG: u32 = 302;
const TAROT_TAG: u32 = 30_010;
const PREVIEW: u32 = 13;
const FIGHTLESS_PREVIEW: u32 = 14;

pub(crate) const ACT_DUNGEON: DungeonId = DungeonId(149);
pub(crate) const SECOND_ACT_DUNGEON: DungeonId = DungeonId(150);
pub(crate) const ACT_GROUP: GroupId = GroupId(248_001_001);

/// `FIRST_LEVEL`'s targets, only the reactions with a coin.
pub(crate) const TIME_TARGET: u32 = 123;
pub(crate) const TIME_LIMIT: u32 = 75;
pub(crate) const KILL_TARGET: u32 = 88;
pub(crate) const KILL_COUNT: u32 = 2;
pub(crate) const SWIRL_TARGET: u32 = 13;
pub(crate) const SWIRL_COUNT: u32 = 2;
pub(crate) const SWIRL_COIN: u32 = 20;

/// The difficulty's two blessings, each with all four steps.
pub(crate) const STREAM_BLESSING: u32 = 1;
pub(crate) const BLOOM_BLESSING: u32 = 2;
pub(crate) const STREAM_GROUP: &str = "ActivityAbility_RoleCombat_Blessing_Stream";
pub(crate) const BLOOM_GROUP: &str = "ActivityAbility_RoleCombat_Blessing_OverGrow";
/// `STREAM_BLESSING`'s builds: its origin, the two paths, the evolution, then the first path's ends.
pub(crate) const STREAM_ORIGIN: u32 = 1;
pub(crate) const STREAM_PATHS: [u32; 2] = [2, 3];
pub(crate) const STREAM_EVOLUTION: u32 = 4;
pub(crate) const STREAM_ENDS: [u32; 2] = [5, 6];
pub(crate) const BLOOM_EVOLUTION: u32 = 12;

/// A rare cache of 20, 60 or 90 coin, a plain one of two rerolls.
pub(crate) const COIN_CHANCE: u32 = 3101;
pub(crate) const REFRESH_CHANCE: u32 = 114;

const REWARD_GROUP: u32 = 4;
const MEDAL_GROUP: u32 = 2;
const REWARD: RewardId = RewardId(700_161);
pub(crate) const REWARD_ITEM: ItemId = ItemId(104_365);
pub(crate) const REWARD_COUNT: u32 = 6;

/// A stage of two phases that lends `GUEST` beside Furina.
pub(crate) const ECHO: u32 = 2;
/// The alternate's stage, one phase and no companion.
pub(crate) const SOLO_ECHO: u32 = 3;
pub(crate) const ECHO_DUNGEON: DungeonId = DungeonId(10002);
pub(crate) const ECHO_REWARD: u32 = 748_002;
const ECHO_ITEM: ItemId = ItemId(215_002);

/// An opening character, the one alternate, and `GUEST` opens too.
pub(crate) const FURINA: AvatarId = AvatarId(10_000_089);
pub(crate) const ALTERNATE: AvatarId = AvatarId(10_000_032);

const BLADE: ItemId = ItemId(11901);
const DEPOT: SkillDepotId = SkillDepotId(8901);

/// The Theater's own messages among `sent`, in send order, props and the rest dropped.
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

pub(crate) fn role_combat_tables() -> RoleCombatTables {
    RoleCombatTables {
        schedules: table(schedules()),
        avatar_configs: table(vec![RoleCombatAvatarConfigRow {
            avatar_config_id: 1,
            trial_ids: vec![GUEST],
            opening_avatar_ids: vec![FURINA.0, GUEST_AVATAR.0],
            special_guest_ids: vec![ALTERNATE.0],
        }]),
        difficulties: table(vec![RoleCombatDifficultyRow {
            difficulty_id: DIFFICULTY,
            difficulty_level: 3,
            round_count: 2,
            alternate_count: ALTERNATE_COUNT,
            extra_alternates: 2,
            opening_coin: OPENING_COIN,
            extra_alternate_coin: EXTRA_ALTERNATE_COIN,
            fight_count: FIGHT_COUNT,
            event_count: EVENT_COUNT,
            event_refreshes: EVENT_REFRESHES,
            fight_pool_id: FIGHT_POOL,
            tarot_pool_id: TAROT_POOL,
            build_groups: vec![STREAM_BLESSING, BLOOM_BLESSING],
            extra_alternate_levels: EXTRA_ALTERNATE_LEVELS,
        }]),
        fight_rules: table(vec![
            RoleCombatFightRuleRow {
                entries: vec![fight_entry(FIRST_TAG, 9999), fight_entry(ELITE_TAG, 1)],
                ..fight_rule(1, FIGHT_POOL, 1, FIRST_TAG)
            },
            fight_rule(2, FIGHT_POOL, 2, SECOND_TAG),
            RoleCombatFightRuleRow {
                monster_level: TAROT_MONSTER_LEVEL,
                ..fight_rule(3, TAROT_POOL, 2, TAROT_TAG)
            },
        ]),
        levels: table(levels()),
        targets: table(targets()),
        rewards: table(rewards()),
        medal_rewards: table(vec![medal_reward(3), medal_reward(6)]),
        one_off_rewards: table(vec![one_off_reward(1), one_off_reward(2)]),
        one_off_tarot_rewards: table(vec![RoleCombatOneOffTarotRewardRow {
            tarot_count: 1,
            reward_id: REWARD.0,
        }]),
        chances: table(chances()),
        chance_effects: table(chance_effects()),
        build_tags: table(build_tags()),
        builds: table(builds()),
        fights: table(vec![RoleCombatLevelFightRow {
            preview_id: PREVIEW,
            level_type: 1,
            waves: vec![vec![RoleCombatFightMonster {
                monster_id: MonsterId(26_110_101),
                ..RoleCombatFightMonster::default()
            }]],
            ..RoleCombatLevelFightRow::default()
        }]),
        rounds: table(vec![
            round(1, 0, ACT_DUNGEON),
            round(2, 0, SECOND_ACT_DUNGEON),
            round(2, 1, SECOND_ACT_DUNGEON),
        ]),
        echoes: echo_tables(),
    }
}

fn table<R: open_shen_resources::Row>(rows: Vec<R>) -> Table<R> {
    Table::from_rows("role combat", rows).unwrap()
}

fn schedules() -> Vec<RoleCombatScheduleRow> {
    let schedule = |schedule_id, begin, end| RoleCombatScheduleRow {
        schedule_id,
        begin_time: LocalTime::parse(begin).unwrap(),
        end_time: LocalTime::parse(end).unwrap(),
        difficulty_ids: vec![DIFFICULTY - 1, DIFFICULTY],
        avatar_config_id: 1,
        reward_group: REWARD_GROUP,
        medal_group: MEDAL_GROUP,
    };

    vec![
        schedule(30, "2026-10-01 04:00:00", "2026-11-01 03:59:59"),
        schedule(SCHEDULE, "2026-11-01 04:00:00", "2026-12-01 03:59:59"),
    ]
}

fn fight_rule(rule_id: u32, pool_id: u32, round: u32, tag: u32) -> RoleCombatFightRuleRow {
    RoleCombatFightRuleRow {
        rule_id,
        pool_id,
        round,
        monster_level: ROUND_MONSTER_LEVEL,
        entries: vec![fight_entry(tag, 9999), RoleCombatFightEntry::default()],
    }
}

fn fight_entry(tag: u32, weight: u32) -> RoleCombatFightEntry {
    RoleCombatFightEntry { tag_list: vec![tag], weight }
}

fn levels() -> Vec<RoleCombatLevelRow> {
    let level = |id, tag, target_ids| RoleCombatLevelRow {
        id,
        tag,
        level_type: 1,
        coin: LEVEL_COIN,
        preview_id: PREVIEW,
        target_ids,
    };

    vec![
        level(
            FIRST_LEVEL,
            FIRST_TAG,
            vec![TIME_TARGET, KILL_TARGET, SWIRL_TARGET],
        ),
        level(OTHER_FIRST_LEVEL, FIRST_TAG, Vec::new()),
        level(ELITE_LEVEL, ELITE_TAG, Vec::new()),
        RoleCombatLevelRow {
            preview_id: FIGHTLESS_PREVIEW,
            ..level(FIGHTLESS_LEVEL, FIRST_TAG, Vec::new())
        },
        level(SECOND_LEVEL, SECOND_TAG, Vec::new()),
        level(TAROT_LEVEL, TAROT_TAG, Vec::new()),
    ]
}

fn targets() -> Vec<RoleCombatExtraLevelTargetRow> {
    let target = |id, kind: &str, params: [String; 2], coin| RoleCombatExtraLevelTargetRow {
        id,
        kind: kind.to_owned(),
        params: params.to_vec(),
        coin,
    };
    let empty = String::new;

    vec![
        target(TIME_TARGET, "TIME", [TIME_LIMIT.to_string(), empty()], 0),
        target(
            KILL_TARGET,
            "KILL_MONSTER",
            ["{}".to_owned(), KILL_COUNT.to_string()],
            0,
        ),
        target(
            SWIRL_TARGET,
            "TRIGGER_ELEMENT_REACTION",
            ["{1}".to_owned(), SWIRL_COUNT.to_string()],
            SWIRL_COIN,
        ),
    ]
}

/// Furina's two-phase stage with a companion, the alternate's solo one, and a key at acts 1 and 2.
fn echo_tables() -> CharMasterTables {
    let level = |level_id, avatar_id, phase_count, companions: &[u32]| CharMasterLevelRow {
        level_id,
        avatar_id,
        dungeon_id: ECHO_DUNGEON,
        phase_count,
        echo_item: ECHO_ITEM,
        trial_avatar_id_list: companions.to_vec(),
    };
    let key = |id, act| CharMasterKeyRow {
        id,
        cond_type: "PASS_ROLE_COMBAT_ROUND".to_owned(),
        params: vec![act],
        key_count: 1,
    };

    let levels = vec![
        level(ECHO, FURINA, 2, &[GUEST]),
        level(SOLO_ECHO, ALTERNATE, 1, &[]),
    ];
    let rules = CharMasterOverallRow {
        id: 1,
        max_keys: 4,
        unlock_cost: 2,
        min_friendship: 1,
        min_avatar_level: 1,
    };

    CharMasterTables {
        levels: Table::from_rows("echo levels", levels).unwrap(),
        keys: Table::from_rows("echo keys", vec![key(1, 1), key(2, 2)]).unwrap(),
        overall: Table::from_rows("echo rules", vec![rules]).unwrap(),
        phases: Table::default(),
    }
}

/// The first row holds the echo with something else, so only the second is an echo's own.
fn echo_rewards() -> Vec<RewardRow> {
    let line = |item| ItemCount { item, count: 1 };
    let reward = |id, items| RewardRow { reward_id: RewardId(id), reward_item_list: items };

    vec![
        reward(1, vec![line(ECHO_ITEM), line(ItemId(202))]),
        reward(ECHO_REWARD, vec![line(ECHO_ITEM)]),
    ]
}

fn rewards() -> Vec<RoleCombatRewardRow> {
    let reward = |round, tarot_count| RoleCombatRewardRow {
        group: REWARD_GROUP,
        round,
        tarot_count,
        reward_id: REWARD.0,
    };

    vec![reward(1, 0), reward(2, 0), reward(2, 1)]
}

fn medal_reward(medal_count: u32) -> RoleCombatMedalRewardRow {
    RoleCombatMedalRewardRow {
        group: MEDAL_GROUP,
        medal_count,
        reward_id: REWARD.0,
    }
}

fn one_off_reward(round: u32) -> RoleCombatOneOffRewardRow {
    RoleCombatOneOffRewardRow { round, reward_id: REWARD.0 }
}

fn chances() -> Vec<RoleCombatChanceRow> {
    let chance = |id, tag, effect_ids, takes_one| RoleCombatChanceRow {
        id,
        tag,
        effect_ids,
        takes_one,
        ..RoleCombatChanceRow::default()
    };

    vec![
        chance(COIN_CHANCE, 200, vec![1, 2, 3], true),
        chance(REFRESH_CHANCE, 10, vec![4], false),
        // Reworked with an effect we don't apply, then one of the superseded caches.
        chance(3107, 203, vec![5], false),
        chance(3001, 200, vec![1], false),
    ]
}

fn build_tags() -> Vec<RoleCombatBuildTagRow> {
    let step = |id, group, step, build_ids: &[u32], needed: &[u32]| RoleCombatBuildTagRow {
        id,
        group,
        step,
        cost: 60,
        build_ids: build_ids.to_vec(),
        needed_build_ids: needed.to_vec(),
    };

    vec![
        step(1, STREAM_BLESSING, 1, &[STREAM_ORIGIN], &[]),
        step(2, STREAM_BLESSING, 2, &STREAM_PATHS, &[]),
        step(3, STREAM_BLESSING, 3, &[STREAM_EVOLUTION], &[]),
        step(4, STREAM_BLESSING, 4, &STREAM_ENDS, &[STREAM_PATHS[0]]),
        step(5, STREAM_BLESSING, 4, &[7, 8], &[STREAM_PATHS[1]]),
        step(6, BLOOM_BLESSING, 1, &[9], &[]),
        step(7, BLOOM_BLESSING, 2, &[10, 11], &[]),
        step(8, BLOOM_BLESSING, 3, &[BLOOM_EVOLUTION], &[]),
        step(9, BLOOM_BLESSING, 4, &[13, 14], &[10]),
        step(10, BLOOM_BLESSING, 4, &[15, 16], &[11]),
    ]
}

/// `STREAM_BLESSING`'s first path end switches its path's value off for its own.
fn builds() -> Vec<RoleCombatBuildRow> {
    let build = |id, group: &str, values: &[(&str, f32)]| RoleCombatBuildRow {
        id,
        ability_group: group.to_owned(),
        team_values: values
            .iter()
            .map(|(key, value)| ((*key).to_owned(), *value))
            .collect(),
        strengthens_all: values.is_empty(),
    };

    vec![
        build(STREAM_ORIGIN, STREAM_GROUP, &[("SGV_Stream_Base", 1.0)]),
        build(STREAM_PATHS[0], STREAM_GROUP, &[("SGV_Stream_Lv1_A", 1.0)]),
        build(STREAM_PATHS[1], STREAM_GROUP, &[("SGV_Stream_Lv1_B", 1.0)]),
        build(STREAM_EVOLUTION, STREAM_GROUP, &[]),
        build(
            STREAM_ENDS[0],
            STREAM_GROUP,
            &[("SGV_Stream_Lv1_A", 0.0), ("SGV_Stream_Lv2_A", 1.0)],
        ),
        build(9, BLOOM_GROUP, &[("SGV_Bloom_Base", 1.0)]),
        build(BLOOM_EVOLUTION, BLOOM_GROUP, &[]),
    ]
}

fn chance_effects() -> Vec<RoleCombatChanceEffectRow> {
    let effect = |effect_id, effect_type: &str, param: &str| RoleCombatChanceEffectRow {
        effect_id,
        effect_type: effect_type.to_owned(),
        params: vec![param.to_owned()],
        ..RoleCombatChanceEffectRow::default()
    };

    vec![
        effect(1, "AFTER_SELECT_CARD_ADD_COIN", "20"),
        effect(2, "AFTER_SELECT_CARD_ADD_COIN", "60"),
        effect(3, "AFTER_SELECT_CARD_ADD_COIN", "90"),
        effect(4, "AFTER_SELECT_CARD_ADD_REFRESH_COUNT", "2"),
        effect(5, "LEVEL_END_DOUBLE_EXTRA_COIN", ""),
    ]
}

fn round(round: u32, tarot: u32, dungeon_id: DungeonId) -> RoleCombatRoundRow {
    RoleCombatRoundRow {
        difficulty_id: DIFFICULTY,
        round,
        tarot,
        scene_id: SceneId(48_001),
        dungeon_id,
        group_id: ACT_GROUP,
        affix_ids: vec![1540, 9009],
        source: String::new(),
    }
}

/// Furina and the guest open, Bennett waits as the alternate.
pub(crate) fn cast_pick() -> RoleCombatSelectAvatarReq {
    let pick = |detail| RoleCombatAvatarPick {
        detail: Some(detail),
        ..RoleCombatAvatarPick::default()
    };

    RoleCombatSelectAvatarReq {
        pick_list: vec![
            pick(Detail::AvatarId(FURINA.0)),
            pick(Detail::TrialConfigId(GUEST)),
            pick(Detail::AvatarId(ALTERNATE.0)),
        ],
        difficulty_id: DIFFICULTY,
        ..RoleCombatSelectAvatarReq::default()
    }
}

/// `cast_pick`'s run on its own, about to draw the first round's events.
pub(crate) fn run_at_start() -> Run {
    let tables = role_combat_tables();
    let cast = Cast {
        principal: vec![
            CastSource::Own(FURINA),
            CastSource::Trial(TrialAvatarId(GUEST), GUEST_AVATAR),
        ],
        alternates: vec![CastSource::Own(ALTERNATE)],
    };
    let row = tables.difficulties.get(DIFFICULTY).unwrap();

    Run {
        next_levels: vec![FIRST_LEVEL],
        ..Run::start(FIRST_RUN, row, cast)
    }
}

/// A player who made `cast_pick`, its packets dropped, whose first round rolled `FIRST_LEVEL`.
pub(crate) fn picked() -> Harness {
    let mut harness = Harness::new();
    harness.select(cast_pick());
    let mut role_combat = harness
        .world
        .get_mut::<crate::run::RoleCombat>(harness.player)
        .unwrap();
    role_combat.run.as_mut().unwrap().next_levels = vec![FIRST_LEVEL];
    harness.sent();

    harness
}

/// `picked`, standing in the first act as the start fight request leaves it.
pub(crate) fn in_act() -> Harness {
    let mut harness = picked();
    harness.fight_next();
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

    let avatars = vec![avatar(FURINA), avatar(ALTERNATE), avatar(GUEST_AVATAR)];
    let depot = AvatarSkillDepotRow { id: DEPOT, ..AvatarSkillDepotRow::default() };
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
    pack.set_watcher(WatcherTables::default());
    let blade = WeaponRow { id: BLADE, ..WeaponRow::default() };
    pack.set_weapon(WeaponTables {
        weapons: Table::from_rows("weapons", vec![blade]).unwrap(),
        ..WeaponTables::default()
    });

    let material = MaterialRow {
        id: REWARD_ITEM,
        item_type: ItemType::Material,
        stack_limit: 9999,
        ..MaterialRow::default()
    };
    pack.set_item(ItemTables {
        materials: table(vec![material]),
        ..ItemTables::default()
    });
    let mut rewards = echo_rewards();
    rewards.push(RewardRow {
        reward_id: REWARD,
        reward_item_list: vec![ItemCount { item: REWARD_ITEM, count: REWARD_COUNT }],
    });
    pack.set_drops(DropTables { rewards: table(rewards), ..DropTables::default() });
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
        for avatar_id in [FURINA, ALTERNATE] {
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
    pub fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    pub fn request<Q: Command, P: Command>(&mut self, req: Q) -> P {
        let ctx = self.ctx();

        let registry = self.registry.clone();
        let Some(Handler::Request(handler)) = registry.handler(Q::KIND) else {
            panic!("no request handler for {:?}", Q::KIND);
        };

        let packet = handler(&mut self.world, &ctx, req.into());
        self.settle();

        P::try_from(packet).unwrap_or_else(|_| panic!("the response is not the one asked for"))
    }

    /// Enters the run's next act as the game's seam does, and arrives in it.
    pub fn fight_next(&mut self) {
        let dungeon = crate::act_dungeon(&self.world, self.player).unwrap();
        crate::begin_act(&mut self.world, self.player, dungeon);
        crate::arrive_in_act(&mut self.world, self.player, dungeon);
        self.settle();
    }

    pub fn guid(&self, avatar_id: AvatarId) -> Guid {
        let avatar = avatar::by_id(&self.world, self.player, avatar_id).unwrap();

        self.world.get::<ObjectGuid>(avatar).unwrap().0
    }

    pub fn item_count(&self, item_id: ItemId) -> u32 {
        item::count(&self.world, self.player, item_id)
    }

    /// Gives the pack a closed `OPEN_STATE` row the player has not opened.
    pub fn close_theater(&mut self) {
        let closed = OpenStateRow { id: crate::OPEN_STATE.0, ..OpenStateRow::default() };
        let mut pack = test_pack();
        let mut avatars = avatar_tables();
        avatars.open_states = Table::from_rows("open states", vec![closed]).unwrap();
        pack.set_avatar(avatars);
        self.world.resource_mut::<GameData>().0 = Arc::new(pack);
    }

    pub fn set_now(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
    }

    pub fn fire_timers(&mut self) {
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
