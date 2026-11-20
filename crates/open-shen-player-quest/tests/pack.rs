use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_quest::state::{QuestBook, QuestState};
use open_shen_player_quest::{BlockReason, HandlerKind, PLUGIN, Startability, startability};
use open_shen_resources::{Area, QuestExecType, ResourcePack, ResourcesConfig};
use open_shen_types::{MainQuestId, QuestId, Uid, UnixMillis};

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

/// Prologue Act I in story order, the hidden chapter opener 363 first.
const ACT_ONE: [u32; 15] = [
    363, 351, 352, 353, 355, 354, 360, 356, 357, 358, 306, 307, 308, 309, 311,
];

/// The three temples grant and take back a trial avatar, which no handler builds yet.
const TRIAL_TEMPLES: [u32; 3] = [306, 307, 308];

#[test]
fn prologue_act_one_is_startable_but_for_the_trial_avatar_temples() {
    let Some(data) = real_pack() else {
        return;
    };
    let trial = vec![
        BlockReason::Unsupported(HandlerKind::Exec(QuestExecType::GrantTrialAvatar)),
        BlockReason::Unsupported(HandlerKind::Exec(QuestExecType::RemoveTrialAvatar)),
    ];

    for main in ACT_ONE {
        let found = startability(data.quest(), MainQuestId(main), &[]);
        let expected = if TRIAL_TEMPLES.contains(&main) {
            Startability::Blocked(trial.clone())
        } else {
            Startability::Startable
        };
        assert_eq!(found, expected, "main {main}");
    }
}
