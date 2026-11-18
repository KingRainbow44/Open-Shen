use std::collections::BTreeSet;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_proto::Packet;
use open_shen_resources::{
    AvatarCurveRow, AvatarHeroEntityRow, AvatarPromoteRow, AvatarRow, AvatarSkillDepotRow,
    AvatarSkillRow, AvatarTables, ConstValueRow, ConstValues, CurveInfo, InherentProudSkillOpen,
    ItemTables, MultiTable, OpenStateCond, OpenStateCondType, OpenStateRow, PropGrowCurve,
    ProudSkillRow, ResourcePack, Table, WeaponPromoteRow, WeaponProp, WeaponRow, WeaponTables,
};
use open_shen_types::{
    AvatarId, ClientSeq, ElementType, FightProp, GadgetId, ItemId, SkillDepotId, SkillId, Uid,
    UnixMillis,
};

use super::cond::{self, CondKind};
use super::profile::{DefaultNameCard, NameLimits};
use super::props::StaminaRules;
use super::resin::ResinRules;
use crate::event::{PlayerEvent, PlayerEventKind};
use crate::intent::SubmitAudit;

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
pub(crate) const AETHER: AvatarId = AvatarId(10_000_005);
pub(crate) const LUMINE: AvatarId = AvatarId(10_000_007);
/// Made up, as are the depot ids below.
pub(crate) const OTHER_AVATAR: AvatarId = AvatarId(10_000_901);
/// Made up, with an `initialWeapon` no weapon row has.
pub(crate) const UNARMED_AVATAR: AvatarId = AvatarId(10_000_902);
/// The 7.2 traveler's `hpBase`, which every test avatar shares.
pub(crate) const TRAVELER_HP: f32 = 911.791;
/// The 7.2 Dull Blade, every test avatar's `initialWeapon`.
pub(crate) const DULL_BLADE: ItemId = ItemId(11101);
/// The 7.2 Aquila Favonia: one skill affix, starts locked.
pub(crate) const AQUILA_FAVONIA: ItemId = ItemId(11501);
/// The 7.2 Favonius Sword: `initialLockState` 2.
pub(crate) const FAVONIUS_SWORD: ItemId = ItemId(11401);

#[derive(Resource, Default)]
struct EventLog(Vec<PlayerEventKind>);

#[derive(Resource, Default)]
struct Submitted(Vec<SubmitAudit>);

/// Quest and main quest ids the test evaluators read as finished.
#[derive(Resource, Default)]
struct FinishedQuests(BTreeSet<u32>);

fn quest_finished(world: &World, _: Entity, params: [u32; 2]) -> bool {
    world
        .get_resource::<FinishedQuests>()
        .is_some_and(|quests| quests.0.contains(&params[0]))
}

const EVENT_LOG: Plugin = Plugin {
    name: "test-event-log",
    api: 1,
    build: |registrar| {
        registrar.add(crate::PLUGIN);
        registrar.on_event::<PlayerEvent>(|world, event| {
            world
                .get_resource_or_init::<EventLog>()
                .0
                .push(event.kind.clone());
        });
        registrar.on_intent::<SubmitAudit>(|world, intent| {
            world.get_resource_or_init::<Submitted>().0.push(intent);
        });
    },
};

/// The two travelers the born screen offers, plus two avatars that are not travelers.
// Not needless: the hero row has one field today and gains more on other branches.
#[allow(clippy::needless_update)]
fn test_pack() -> ResourcePack {
    let hero = |avatar_id: AvatarId| AvatarHeroEntityRow {
        avatar_id,
        ..Default::default()
    };
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(AvatarTables {
        avatars: Table::from_rows("avatars", avatar_rows()).unwrap(),
        skill_depots: Table::from_rows("depots", depot_rows()).unwrap(),
        skills: Table::from_rows("skills", skill_rows()).unwrap(),
        proud_skills: Table::from_rows("proud", proud_rows()).unwrap(),
        hero_entities: Table::from_rows("heroes", vec![hero(AETHER), hero(LUMINE)]).unwrap(),
        curves: Table::from_rows(
            "curves",
            vec![curve_row(&["GROW_CURVE_HP_S4", "GROW_CURVE_ATTACK_S4"])],
        )
        .unwrap(),
        promotes: MultiTable::from_rows(
            "promotes",
            vec![AvatarPromoteRow {
                avatar_promote_id: 12,
                ..Default::default()
            }],
        ),
        open_states: Table::from_rows("open states", open_state_rows()).unwrap(),
        ..Default::default()
    });
    pack.set_weapon(weapon_tables());
    pack.set_item(ItemTables {
        const_values: const_values(),
        ..Default::default()
    });
    pack
}

fn avatar_rows() -> Vec<AvatarRow> {
    let grow = |prop_type, grow_curve: &str| PropGrowCurve {
        prop_type,
        grow_curve: grow_curve.to_owned(),
    };
    let avatar = |id: AvatarId, depot: u32| AvatarRow {
        id,
        skill_depot_id: SkillDepotId(depot),
        initial_weapon: DULL_BLADE,
        hp_base: TRAVELER_HP,
        attack_base: 17.808,
        defense_base: 57.225,
        critical: 0.05,
        critical_hurt: 0.5,
        prop_grow_curves: vec![
            grow(FightProp::BaseHp, "GROW_CURVE_HP_S4"),
            grow(FightProp::BaseAttack, "GROW_CURVE_ATTACK_S4"),
            grow(FightProp::BaseDefense, "GROW_CURVE_HP_S4"),
        ],
        avatar_promote_id: 12,
        ..Default::default()
    };
    let unarmed = AvatarRow {
        initial_weapon: ItemId(42),
        ..avatar(UNARMED_AVATAR, 9003)
    };
    vec![
        avatar(AETHER, 9001),
        avatar(LUMINE, 9002),
        avatar(OTHER_AVATAR, 9003),
        unarmed,
    ]
}

/// The travelers' depots are shaped like 7.2's 501: one skill, no energy skill.
fn depot_rows() -> Vec<AvatarSkillDepotRow> {
    let traveler = |id: u32, skill: u32| AvatarSkillDepotRow {
        id: SkillDepotId(id),
        skills: vec![SkillId(skill), SkillId(0), SkillId(0), SkillId(0)],
        ..Default::default()
    };
    let open = |proud_skill_group_id, need_avatar_promote_level| InherentProudSkillOpen {
        proud_skill_group_id,
        need_avatar_promote_level,
    };
    let other = AvatarSkillDepotRow {
        id: SkillDepotId(9003),
        skills: vec![SkillId(90031), SkillId(90032), SkillId(0), SkillId(0)],
        sub_skills: vec![SkillId(90034)],
        energy_skill: SkillId(90033),
        inherent_proud_skill_opens: vec![open(9031, 0), open(9032, 1)],
        ..Default::default()
    };
    vec![traveler(9001, 90011), traveler(9002, 90021), other]
}

fn skill_rows() -> Vec<AvatarSkillRow> {
    let skill = |id: u32, proud_skill_group_id| AvatarSkillRow {
        id: SkillId(id),
        proud_skill_group_id,
        ..Default::default()
    };
    let energy = AvatarSkillRow {
        cost_elem_type: ElementType::Wind,
        cost_elem_val: 60.0,
        ..skill(90033, 9039)
    };
    vec![
        skill(90011, 9011),
        skill(90021, 9021),
        skill(90031, 9301),
        skill(90032, 9302),
        energy,
        skill(90034, 0),
    ]
}

fn proud_rows() -> Vec<ProudSkillRow> {
    let proud = |proud_skill_id, proud_skill_group_id, level| ProudSkillRow {
        proud_skill_id,
        proud_skill_group_id,
        level,
        ..Default::default()
    };
    vec![
        proud(903_101, 9031, 1),
        proud(903_102, 9031, 2),
        proud(903_201, 9032, 1),
    ]
}

fn curve_row(curves: &[&str]) -> AvatarCurveRow {
    AvatarCurveRow {
        level: 1,
        curve_infos: curves
            .iter()
            .map(|grow_curve| CurveInfo {
                grow_curve: (*grow_curve).to_owned(),
                value: 1.0,
            })
            .collect(),
    }
}

/// 7.2's Dull Blade, Aquila Favonia and Favonius Sword at level 1.
fn weapon_tables() -> WeaponTables {
    let attack = |init_value, grow_curve: &str| WeaponProp {
        prop_type: FightProp::BaseAttack,
        init_value,
        grow_curve: grow_curve.to_owned(),
    };
    let dull_blade = WeaponRow {
        id: DULL_BLADE,
        gadget_id: GadgetId(50_011_101),
        rank_level: 1,
        weapon_promote_id: 11101,
        weapon_prop: vec![attack(23.245, "GROW_CURVE_ATTACK_101")],
        skill_affix: vec![0, 0],
        ..Default::default()
    };
    let aquila = WeaponRow {
        id: AQUILA_FAVONIA,
        rank_level: 5,
        weapon_promote_id: 11501,
        weapon_prop: vec![attack(47.537, "GROW_CURVE_ATTACK_302")],
        skill_affix: vec![111_501, 0],
        initial_lock_state: 1,
        ..Default::default()
    };
    let favonius = WeaponRow {
        id: FAVONIUS_SWORD,
        rank_level: 4,
        weapon_promote_id: 11401,
        skill_affix: vec![111_401, 0],
        initial_lock_state: 2,
        ..Default::default()
    };
    let promote = |weapon_promote_id| WeaponPromoteRow {
        weapon_promote_id,
        ..Default::default()
    };
    WeaponTables {
        weapons: Table::from_rows("weapons", vec![dull_blade, aquila, favonius]).unwrap(),
        curves: Table::from_rows(
            "weapon curves",
            vec![curve_row(&[
                "GROW_CURVE_ATTACK_101",
                "GROW_CURVE_ATTACK_302",
            ])],
        )
        .unwrap(),
        promotes: MultiTable::from_rows(
            "weapon promotes",
            vec![promote(11101), promote(11401), promote(11501)],
        ),
    }
}

/// 7.2 rows 1, 3, 7, 30, 31, 1002 and 1404, and a made-up 9001 the client may open past level 2.
fn open_state_rows() -> Vec<OpenStateRow> {
    let cond = |cond_type, param| OpenStateCond {
        cond_type,
        param,
        param2: 0,
    };
    let reputation = OpenStateCond {
        cond_type: OpenStateCondType::CityReputationLevel,
        param: 1,
        param2: 2,
    };
    let row = |id, default_state, allow_client_open, cond| OpenStateRow {
        id,
        default_state,
        allow_client_open,
        cond,
    };
    vec![
        row(1, false, true, vec![]),
        row(3, true, false, vec![]),
        row(7, true, true, vec![]),
        row(
            30,
            false,
            false,
            vec![cond(OpenStateCondType::PlayerLevel, 2)],
        ),
        row(
            31,
            false,
            false,
            vec![cond(OpenStateCondType::Quest, 2010001)],
        ),
        row(
            1002,
            false,
            false,
            vec![
                cond(OpenStateCondType::PlayerLevel, 1),
                cond(OpenStateCondType::Quest, 31101),
            ],
        ),
        row(1404, false, false, vec![reputation]),
        row(
            9001,
            false,
            true,
            vec![cond(OpenStateCondType::PlayerLevel, 2)],
        ),
    ]
}

/// The 7.2 store limits.
fn const_values() -> ConstValues {
    let row = |name: &str, values: &[&str]| ConstValueRow {
        name: name.to_owned(),
        value: values.iter().map(|value| (*value).to_owned()).collect(),
    };
    let rows = vec![
        row("CONST_VALUE_MATERIAL_ITEM_LIMIT", &["2600", "3000", "2400"]),
        row("CONST_VALUE_WEAPON_ITEM_LIMIT", &["2000", "2400"]),
        row("CONST_VALUE_RELIQUARY_ITEM_LIMIT", &["2700", "2900"]),
        row("CONST_VALUE_FURNITURE_ITEM_LIMIT", &["2600", "3000"]),
        row("CONST_VALUE_PACK_MAX_WEIGHT", &["30000"]),
    ];
    ConstValues::from_rows("consts", rows).unwrap()
}

/// A world with player-core's plugin, its rules at their 7.2 defaults, and one player.
pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login: an empty save restored, `Spawned` and `FirstLogin` run.
    pub fn spawned() -> Self {
        Self::restored(&SaveEnvelope::default(), NOW, true)
    }

    /// Settled, its packets dropped as 031's silent stage drops them; its events stay logged.
    pub fn restored(envelope: &SaveEnvelope, now: UnixMillis, first_login: bool) -> Self {
        let mut harness = Self::empty(now);
        harness.player = harness
            .registry
            .restore_player(&mut harness.world, UID, envelope, WorldRole::Owner)
            .unwrap();
        if first_login {
            harness.registry.run_player_hooks(
                &mut harness.world,
                PlayerPhase::FirstLogin,
                harness.player,
            );
        }
        harness.settle();
        harness.sent();
        harness
    }

    pub fn empty(now: UnixMillis) -> Self {
        let mut registrar = Registrar::new();
        registrar.add(EVENT_LOG);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(test_pack()),
            now,
        };
        let parts = registry.new_world(&init, &|world| {
            world.insert_resource(ResinRules::default());
            world.insert_resource(NameLimits::default());
            world.insert_resource(StaminaRules::default());
            world.insert_resource(DefaultNameCard::default());
        });
        let mut world = parts.world;
        cond::register_cond(&mut world, CondKind::QuestFinished, quest_finished);
        cond::register_cond(&mut world, CondKind::MainQuestFinished, quest_finished);
        Self {
            registry,
            world,
            react: parts.react,
            player: Entity::PLACEHOLDER,
        }
    }

    /// Runs the `Login` hooks and settles, then drops what they sent.
    pub fn login(&mut self) {
        let player = self.player;
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, player);
        self.settle();
    }

    pub fn settle(&mut self) {
        let routes = self.registry.routes();
        let report = settle(
            &mut self.world,
            routes,
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    /// Everything sent since the last call, packets only.
    pub fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    /// Every player event delivered by a settle so far.
    pub fn events(&self) -> Vec<PlayerEventKind> {
        self.world
            .get_resource::<EventLog>()
            .map(|log| log.0.clone())
            .unwrap_or_default()
    }

    /// Settles, then takes every `SubmitAudit` executed so far.
    pub fn submitted(&mut self) -> Vec<SubmitAudit> {
        self.settle();
        self.world
            .get_resource_mut::<Submitted>()
            .map(|mut log| std::mem::take(&mut log.0))
            .unwrap_or_default()
    }

    pub fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(1),
        }
    }

    /// Read as finished by the quest and main quest evaluators; rechecks nothing.
    pub fn finish_quest(&mut self, id: u32) {
        let mut quests = self.world.get_resource_or_init::<FinishedQuests>();
        quests.0.insert(id);
    }

    pub fn set_now(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
    }

    pub fn snapshot(&mut self) -> SaveEnvelope {
        self.registry
            .snapshot_player(&mut self.world, self.player)
            .unwrap()
            .envelope
    }
}
