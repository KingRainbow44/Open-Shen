use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_quest::PLUGIN;
use open_shen_player_quest::state::{QuestBook, QuestState};
use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_types::{QuestId, Uid, UnixMillis};

const UID: Uid = Uid(10001);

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
    ];
    Some(Arc::new(ResourcePack::load(&config, &areas).unwrap()))
}

#[test]
fn a_new_player_s_first_login_accepts_the_opening_quest() {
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
    let report = settle(
        &mut world,
        registry.routes(),
        &mut react,
        SettleLimits::default(),
    );

    assert!(report.tripped.is_none());
    let book = world.get::<QuestBook>(player).unwrap();
    let opening = book.quest(OPENING).map(|quest| quest.state);
    assert_eq!(opening, Some(QuestState::Unfinished));
}
