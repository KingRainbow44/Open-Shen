use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_proto::Packet;
use open_shen_resources::{
    AvatarCurveRow, AvatarHeroEntityRow, AvatarPromoteRow, AvatarRow, AvatarTables, ConstValueRow,
    ConstValues, CurveInfo, ItemTables, MultiTable, PropGrowCurve, ResourcePack, Table,
    WeaponPromoteRow, WeaponProp, WeaponRow, WeaponTables,
};
use open_shen_types::{AvatarId, ClientSeq, FightProp, ItemId, SkillDepotId, Uid, UnixMillis};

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
/// The 7.2 traveler's `hpBase`, which every test avatar shares.
pub(crate) const TRAVELER_HP: f32 = 911.791;
/// The 7.2 Dull Blade, every test avatar's `initialWeapon`.
pub(crate) const DULL_BLADE: ItemId = ItemId(11101);
/// The 7.2 Aquila Favonia: one skill affix, starts locked.
pub(crate) const AQUILA_FAVONIA: ItemId = ItemId(11501);

#[derive(Resource, Default)]
struct EventLog(Vec<PlayerEventKind>);

#[derive(Resource, Default)]
struct Submitted(Vec<SubmitAudit>);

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

/// The two travelers the born screen offers, plus one avatar that is not a traveler.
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
    vec![
        avatar(AETHER, 9001),
        avatar(LUMINE, 9002),
        avatar(OTHER_AVATAR, 9003),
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

/// 7.2's Dull Blade and Aquila Favonia at level 1.
fn weapon_tables() -> WeaponTables {
    let attack = |init_value, grow_curve: &str| WeaponProp {
        prop_type: FightProp::BaseAttack,
        init_value,
        grow_curve: grow_curve.to_owned(),
    };
    let dull_blade = WeaponRow {
        id: DULL_BLADE,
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
    let promote = |weapon_promote_id| WeaponPromoteRow {
        weapon_promote_id,
        ..Default::default()
    };
    WeaponTables {
        weapons: Table::from_rows("weapons", vec![dull_blade, aquila]).unwrap(),
        curves: Table::from_rows(
            "weapon curves",
            vec![curve_row(&[
                "GROW_CURVE_ATTACK_101",
                "GROW_CURVE_ATTACK_302",
            ])],
        )
        .unwrap(),
        promotes: MultiTable::from_rows("weapon promotes", vec![promote(11101), promote(11501)]),
    }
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
        Self {
            registry,
            world: parts.world,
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
