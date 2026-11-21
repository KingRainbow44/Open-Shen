use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic::set_born_data;
use open_shen_player_quest::state::{QuestBook, QuestState};
use open_shen_player_quest::{
    Gate, PLUGIN, Startability, force_accept, force_finish, startability,
};
use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_types::{AvatarId, MainQuestId, QuestId, Uid, UnixMillis};

const UID: Uid = Uid(10001);
const AETHER: AvatarId = AvatarId(10000005);

/// The opening cutscene step of main 351, the one quest with no accept conds in the chain.
const OPENING: QuestId = QuestId(35104);

fn real_pack() -> Option<Arc<ResourcePack>> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };
    let config = ResourcesConfig { path: pack.into() };
    let areas = [
        Area::Avatar,
        Area::Weapon,
        Area::Item,
        Area::Drop,
        Area::Quest,
        Area::Scene,
    ];
    Some(Arc::new(ResourcePack::load(&config, &areas).unwrap()))
}

fn settled(world: &mut World, registry: &Registry, react: &mut Schedule) {
    let report = settle(world, registry.routes(), react, SettleLimits::default());
    assert!(report.tripped.is_none());
}

#[test]
fn a_new_player_keeps_the_opening_quest_from_the_first_login_through_the_born_step() {
    let Some(data) = real_pack() else {
        return;
    };
    let mut registrar = Registrar::new();
    registrar.add(PLUGIN);
    let registry = Arc::new(registrar.finish().unwrap());
    let init = WorldInit {
        owner: UID,
        kind: WorldKind::Big,
        seed: 1,
        data,
        now: UnixMillis(1_795_003_200_000),
    };
    let parts = registry.new_world(&init, &|_| {});
    let (mut world, mut react) = (parts.world, parts.react);

    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    registry.run_player_hooks(&mut world, PlayerPhase::FirstLogin, player);
    registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
    settled(&mut world, &registry, &mut react);
    let accepted = opening_state(&world, player);
    set_born_data(&mut world, player, AETHER, "Aether").unwrap();
    settled(&mut world, &registry, &mut react);

    assert_eq!(accepted, Some(QuestState::Unfinished));
    assert_eq!(opening_state(&world, player), Some(QuestState::Unfinished));
}

fn opening_state(world: &World, player: Entity) -> Option<QuestState> {
    let book = world.get::<QuestBook>(player)?;
    book.quest(OPENING).map(|quest| quest.state)
}

/// Prologue Act I in story order, the hidden chapter opener 363 first.
const ACT_ONE: [u32; 15] = [
    363, 351, 352, 353, 355, 354, 360, 356, 357, 358, 306, 307, 308, 309, 311,
];

/// The Act II and III mains that grant or take back a trial avatar.
const LATER_TRIALS: [u32; 2] = [394, 20101];

#[test]
fn prologue_act_one_is_startable_trial_avatar_temples_included() {
    let Some(data) = real_pack() else {
        return;
    };

    for main in ACT_ONE {
        let found = startability(data.quest(), MainQuestId(main), &[]);
        assert_eq!(found, Startability::Startable, "main {main}");
    }
}

#[test]
fn the_later_trial_avatar_mains_are_startable() {
    let Some(data) = real_pack() else {
        return;
    };

    for main in LATER_TRIALS {
        let found = startability(data.quest(), MainQuestId(main), &[]);
        assert_eq!(found, Startability::Startable, "main {main}");
    }
}

#[test]
fn main_388_is_startable() {
    let Some(data) = real_pack() else {
        return;
    };

    let found = startability(data.quest(), MainQuestId(388), &[]);

    assert_eq!(found, Startability::Startable);
}

#[test]
fn a_forced_main_s_next_step_accepts_on_its_own() {
    let Some(data) = real_pack() else {
        return;
    };
    let mut registrar = Registrar::new();
    registrar.add(PLUGIN);
    let registry = Arc::new(registrar.finish().unwrap());
    let init = WorldInit {
        owner: UID,
        kind: WorldKind::Big,
        seed: 1,
        data,
        now: UnixMillis(1_795_003_200_000),
    };
    let parts = registry.new_world(&init, &|_| {});
    let (mut world, mut react) = (parts.world, parts.react);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    // 1000501 has no accept row, so only a forced accept starts main 10005.
    let (entrance, next) = (QuestId(1000501), QuestId(1000502));

    force_accept(&mut world, player, entrance, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    force_finish(&mut world, player, entrance).unwrap();
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    assert_eq!(
        book.quest(next).map(|quest| quest.state),
        Some(QuestState::Unfinished)
    );
}
