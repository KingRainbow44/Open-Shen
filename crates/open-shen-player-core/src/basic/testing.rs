use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_proto::Packet;
use open_shen_resources::{
    AvatarCurveRow, AvatarHeroEntityRow, AvatarPromoteRow, AvatarRow, AvatarTables, CurveInfo,
    MultiTable, PropGrowCurve, ResourcePack, Table,
};
use open_shen_types::{AvatarId, ClientSeq, FightProp, SkillDepotId, Uid, UnixMillis};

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
    let curve = |grow_curve: &str| CurveInfo {
        grow_curve: grow_curve.to_owned(),
        value: 1.0,
    };
    let level_one = AvatarCurveRow {
        level: 1,
        curve_infos: vec![curve("GROW_CURVE_HP_S4"), curve("GROW_CURVE_ATTACK_S4")],
    };
    let promote_zero = AvatarPromoteRow {
        avatar_promote_id: 12,
        ..Default::default()
    };
    let hero = |avatar_id: AvatarId| AvatarHeroEntityRow {
        avatar_id,
        ..Default::default()
    };
    let avatars = vec![
        avatar(AETHER, 9001),
        avatar(LUMINE, 9002),
        avatar(OTHER_AVATAR, 9003),
    ];
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(AvatarTables {
        avatars: Table::from_rows("avatars", avatars).unwrap(),
        hero_entities: Table::from_rows("heroes", vec![hero(AETHER), hero(LUMINE)]).unwrap(),
        curves: Table::from_rows("curves", vec![level_one]).unwrap(),
        promotes: MultiTable::from_rows("promotes", vec![promote_zero]),
        ..Default::default()
    });
    pack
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
