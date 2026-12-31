use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic::level::add_exp;
use open_shen_player_core::basic::open_state::{self, OpenStateId, OpenStates};
use open_shen_player_core::basic::props::{PlayerProp, level, prop};
use open_shen_player_core::basic::{set_born_data, set_prop};
use open_shen_player_core::item::{ActionReason, count, grant};
use open_shen_player_quest::analysis::chain::{ChainCheck, Era, Outcome, Stall, Touch, Touchpoint};
use open_shen_player_quest::analysis::group_scripts::GroupScripts;
use open_shen_player_quest::analysis::shape::{ShapeFinding, ShapeKind, Strength, shape};
use open_shen_player_quest::cond::{CondCx, cond_handler};
use open_shen_player_quest::daily::{ChestTier, chest_tier, set_by_gm};
use open_shen_player_quest::gate::report::report;
use open_shen_player_quest::proto::{ParentQuestBin, QuestCompBin};
use open_shen_player_quest::state::{ParentQuestState, QuestBook, QuestState};
use open_shen_player_quest::story::personal_line::unlock;
use open_shen_player_quest::talk::on_talk;
use open_shen_player_quest::vars::{VarOp, VarWrite, write_quest_vars};
use open_shen_player_quest::{
    BlockReason, Gate, HandlerKind, PLUGIN, QUEST_BOOK, QuestTrigger, Startability, WorldReads,
    force_accept, force_fail, force_finish, lua_notify, set_global_var, startability, state,
    trigger,
};
use open_shen_proto::game::ActionReasonType;
use open_shen_protobuf::Message;
use open_shen_resources::{
    Area, LogicType, OverlaySource, QuestCond, QuestCondType, QuestContentType, QuestExecType,
    QuestShowType, ResourcePack, ResourcesConfig, SubQuestRow, TypeName,
};
use open_shen_types::{
    AvatarId, DungeonId, EntityId, GadgetId, ItemCount, ItemId, MainQuestId, QuestId, SceneId,
    TalkId, Uid, UnixMillis, Vec3,
};

const UID: Uid = Uid(10001);
const AETHER: AvatarId = AvatarId(10000005);
const STATUE: EntityId = EntityId::from_raw(0x1000_0001);
const NPC: EntityId = EntityId::from_raw(0x1000_0002);

/// The opening cutscene step of main 351, the one quest with no accept conds in the chain.
const OPENING: QuestId = QuestId(35104);

fn real_pack() -> Option<Arc<ResourcePack>> {
    real_pack_with(&[])
}

fn real_pack_with(extra: &[Area]) -> Option<Arc<ResourcePack>> {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return None;
    };

    let config = ResourcesConfig { path: pack.into() };
    let mut areas = vec![
        Area::Avatar,
        Area::Weapon,
        Area::Item,
        Area::Drop,
        Area::Quest,
        Area::Scene,
        Area::Npc,
    ];
    areas.extend_from_slice(extra);

    Some(Arc::new(ResourcePack::load(&config, &areas).unwrap()))
}

fn settled(world: &mut World, registry: &Registry, react: &mut Schedule) {
    let report = settle(world, registry.routes(), react, SettleLimits::default());
    assert!(report.tripped.is_none(), "{:?}", report.tripped);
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
fn the_chain_check_walks_every_main_and_some_3_4_main_reaches_its_end() {
    let Some(data) = real_pack() else {
        return;
    };

    let check = ChainCheck::new(data.clone());
    let quests = data.quest();
    let mains: Vec<MainQuestId> = quests
        .mains
        .iter()
        .map(|row| row.id)
        .filter(|&main| !quests.subs_of(main).is_empty())
        .collect();

    let reports: Vec<_> = mains.iter().map(|&main| check.walk(main)).collect();

    let ended = reports
        .iter()
        .filter(|report| report.era == Era::Official && report.outcome == Outcome::ReachesEnd)
        .count();
    eprintln!(
        "{} mains walked, {ended} 3.4 mains reach their end",
        reports.len()
    );
    assert_eq!(reports.len(), mains.len());
    assert!(ended > 0);
}

/// Group 610301006 sends the key as its Keepers die, nothing writes 7006731's global var.
#[test]
fn main_70067_ends_on_its_group_s_key_not_on_a_never_set_var() {
    let Some(data) = real_pack() else {
        return;
    };

    let check = ChainCheck::new(data);

    let report = check.walk(MainQuestId(70067));

    let sent = Touchpoint {
        quest: QuestId(7006731),
        touch: Touch::LuaNotify("Q7006700901".into()),
    };

    assert!(
        report.touchpoints.contains(&sent),
        "{:?}",
        report.touchpoints
    );
    assert_eq!(report.outcome, Outcome::ReachesEnd);
}

/// Each walks past a talk gadget, plot or Lua key the pack's scripts provide.
const ENDS_ON_SCRIPTS: [u32; 8] = [3020, 11019, 19043, 23019, 70003, 71006, 73298, 79029];

/// A talk on a gadget no group script lists, a key nothing sends, and plot 0.
fn script_gaps() -> [(u32, u32, Stall); 6] {
    let talk = |talk| Stall::Spent(Touch::Talk(TalkId(talk)));
    let key = |key: &str| Stall::Spent(Touch::LuaNotify(key.into()));
    let plot_0 = || Stall::ContentNeverHolds("QUEST_CONTENT_FINISH_PLOT".into());

    [
        (996, 99601, plot_0()),
        (13024, 1302407, talk(1302407)),
        (25033, 2503303, key("1335041031")),
        (70064, 7006405, plot_0()),
        (74217, 7421703, talk(7421703)),
        (75121, 7512102, talk(7512102)),
    ]
}

#[test]
fn with_its_group_scripts_the_chain_check_stalls_on_their_gaps_only() {
    let (Some(data), Some(pack)) = (real_pack(), std::env::var_os("OPEN_SHEN_TEST_PACK")) else {
        return;
    };

    let scripts = GroupScripts::scan(&Path::new(&pack).join("Scripts")).unwrap();
    let check = ChainCheck::new(data).with_scripts(scripts);

    for main in ENDS_ON_SCRIPTS {
        let report = check.walk(MainQuestId(main));
        assert_eq!(report.outcome, Outcome::ReachesEnd, "main {main}");
    }

    for (main, step, stall) in script_gaps() {
        let report = check.walk(MainQuestId(main));
        let stalled = Outcome::Stalls { step: QuestId(step), stall };
        assert_eq!(report.outcome, stalled, "main {main}");
    }
}

/// 3.4 steps whose `Official` accept cond leaves a param blank, which reads as 0.
const BLANK_PARAM_STEPS: [(u32, u32); 8] = [
    (3001, 300107),
    (23025, 2302502),
    (72199, 7219904),
    (73004, 7300402),
    (73010, 7301002),
    (73011, 7301102),
    (73012, 7301202),
    (73242, 7324202),
];

#[test]
fn no_3_4_main_stalls_on_an_accept_cond_with_a_blank_param() {
    let Some(data) = real_pack() else {
        return;
    };

    let check = ChainCheck::new(data);

    for (main, step) in BLANK_PARAM_STEPS {
        let report = check.walk(MainQuestId(main));
        let stalled_there = matches!(
            &report.outcome,
            Outcome::Stalls { step: at, stall: Stall::AcceptNeverHolds(_) } if *at == QuestId(step)
        );
        assert!(!stalled_there, "main {main}: {:?}", report.outcome);
    }
}

#[test]
fn prologue_act_one_is_startable_trial_avatar_temples_included() {
    let Some(data) = real_pack() else {
        return;
    };

    for main in ACT_ONE {
        let found = startability(&data, MainQuestId(main), &[]);
        assert_eq!(found, Startability::Startable, "main {main}");
    }
}

#[test]
fn the_later_trial_avatar_mains_are_startable() {
    let Some(data) = real_pack() else {
        return;
    };

    for main in LATER_TRIALS {
        let found = startability(&data, MainQuestId(main), &[]);
        assert_eq!(found, Startability::Startable, "main {main}");
    }
}

#[test]
fn main_388_is_startable() {
    let Some(data) = real_pack() else {
        return;
    };

    let found = startability(&data, MainQuestId(388), &[]);

    assert_eq!(found, Startability::Startable);
}

/// Finishes on getting off the drillhead saurian, fails on getting off the hookwalker.
const LEAVE_DRILLHEAD: QuestId = QuestId(7508307);
const DRILLHEAD: GadgetId = GadgetId(45003011);
/// Finishes on boarding a drillhead (tag 30011), fails on boarding a hookwalker (tag 30012).
const BOARD_DRILLHEAD_TAG: QuestId = QuestId(7508304);
/// Finishes on boarding a shamansaurus (tag 30015), as 45003051 is.
const BOARD_SHAMANSAURUS_TAG: QuestId = QuestId(7515702);
const SHAMANSAURUS: GadgetId = GadgetId(45003051);
/// Finishes once schedule 5328001 has ended.
const AFTER_SCHEDULE: QuestId = QuestId(7551201);
/// Test main 800's step finishing once quest vars 0 to 2 all differ from 1.
const VARS_NOT_ONE: QuestId = QuestId(80062);
/// The same main's step finishing once global vars 10001 to 10003 all differ from 1.
const GLOBALS_NOT_ONE: QuestId = QuestId(80060);
const SECOND_GLOBAL: u32 = 10002;

#[test]
fn a_shipped_step_of_each_recovered_post_3_4_content_moves() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    world.insert_resource(WorldReads::default());

    for quest in [LEAVE_DRILLHEAD, AFTER_SCHEDULE, VARS_NOT_ONE] {
        force_accept(&mut world, player, quest, Gate::Skip).unwrap();
    }

    settled(&mut world, &registry, &mut react);
    let left = QuestTrigger::LeaveVehicle { gadget_id: DRILLHEAD };
    trigger(&mut world, player, left);
    world.insert_resource(WorldReads {
        activity_schedule_ended: |_, schedule| schedule == 5328001,
        ..WorldReads::default()
    });

    trigger(&mut world, player, QuestTrigger::ActivityEnded);
    let two = VarWrite { index: 0, value: 2, op: VarOp::Set };
    write_quest_vars(&mut world, player, MainQuestId(800), &[two]).unwrap();
    settled(&mut world, &registry, &mut react);

    let now = |quest| state(&world, player, quest);
    assert_eq!(now(LEAVE_DRILLHEAD), QuestState::Finished);
    assert_eq!(now(AFTER_SCHEDULE), QuestState::Finished);
    assert_eq!(now(VARS_NOT_ONE), QuestState::Finished);
}

/// Rewind steps on a quest var or a begin exec, and one the pack has switched off.
const HELD_AT_AN_UPDATE: [u32; 5] = [801020, 801114, 7402629, 7500415, 7414401];
/// A step, then the rewind step its fail goes back to: 8010 sets that one's var first, 76147 doesn't.
const FAILS_BACK: [(u32, u32); 2] = [(801006, 801020), (7614723, 7614740)];
const RELOGS: usize = 3;

/// A player of any chapter's level, put on `step` past its accept conds.
fn held_on(data: &Arc<ResourcePack>, step: QuestId) -> (Arc<Registry>, World, Schedule, Entity) {
    let (registry, mut world, mut react) = server(data.clone());
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(
        &mut world,
        player,
        PlayerProp::PlayerLevel,
        ANY_CHAPTER_LEVEL,
    );
    force_accept(&mut world, player, step, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    assert_eq!(
        state(&world, player, step),
        QuestState::Unfinished,
        "{step}"
    );

    (registry, world, react, player)
}

#[test]
fn logins_keep_each_running_step_whose_new_accept_conds_its_player_never_met() {
    let Some(data) = real_pack() else {
        return;
    };

    for step in HELD_AT_AN_UPDATE.map(QuestId) {
        let (registry, mut world, mut react, player) = held_on(&data, step);

        for login in 1..=RELOGS {
            registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
            settled(&mut world, &registry, &mut react);

            let now = state(&world, player, step);
            assert_eq!(now, QuestState::Unfinished, "{step} lost at login {login}");
        }
    }
}

#[test]
fn a_failed_step_and_the_login_after_it_go_back_to_a_rewind_step_refused_now() {
    let Some(data) = real_pack() else {
        return;
    };

    for (step, back) in FAILS_BACK.map(|(step, back)| (QuestId(step), QuestId(back))) {
        let (registry, mut world, mut react, player) = held_on(&data, step);

        force_fail(&mut world, player, step).unwrap();
        settled(&mut world, &registry, &mut react);
        assert_eq!(
            state(&world, player, back),
            QuestState::Unfinished,
            "{back} after the fail"
        );

        for login in 1..=RELOGS {
            registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
            settled(&mut world, &registry, &mut react);

            let now = state(&world, player, back);
            assert_eq!(now, QuestState::Unfinished, "{back} lost at login {login}");
        }
    }
}

/// 7013: the ride, the last platform and its talk, and the step that leads back to them.
const TRAIN_RIDE: QuestId = QuestId(701317);
const LAST_PLATFORM: QuestId = QuestId(701321);
const PLATFORM_TALK: QuestId = QuestId(701302);
const LEFT_PLATFORM: QuestId = QuestId(701327);

#[test]
fn main_7013_leads_whoever_leaves_the_last_platform_back_to_it() {
    let Some(data) = real_pack() else {
        return;
    };

    let ways_in: [&[QuestId]; 2] = [&[TRAIN_RIDE], &[TRAIN_RIDE, LAST_PLATFORM]];
    for (step, way_in) in [LAST_PLATFORM, PLATFORM_TALK].into_iter().zip(ways_in) {
        let (registry, mut world, mut react, player) = held_on(&data, TRAIN_RIDE);
        for &ended in way_in {
            force_finish(&mut world, player, ended).unwrap();
            settled(&mut world, &registry, &mut react);
        }

        force_fail(&mut world, player, step).unwrap();
        settled(&mut world, &registry, &mut react);
        let led_back = state(&world, player, LEFT_PLATFORM);
        assert_eq!(led_back, QuestState::Unfinished, "after {step}");

        registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
        settled(&mut world, &registry, &mut react);
        for (ended, begins) in [
            (LEFT_PLATFORM, LAST_PLATFORM),
            (LAST_PLATFORM, PLATFORM_TALK),
        ] {
            force_finish(&mut world, player, ended).unwrap();
            settled(&mut world, &registry, &mut react);
            let now = state(&world, player, begins);
            assert_eq!(now, QuestState::Unfinished, "{begins} after {ended}");
        }
    }
}

/// 74000: `RAN_AHEAD` finished while `STILL_OPEN` runs fails its next steps back to it.
const OPENS_IT: QuestId = QuestId(7402807);
const RAN_AHEAD: QuestId = QuestId(7400001);
const STILL_OPEN: QuestId = QuestId(7400005);
const STORY_FROM_THERE: [u32; 7] = [
    7400005, 7400020, 7400006, 7400008, 7400009, 7400011, 7400015,
];

#[test]
fn main_74000_stops_going_round_as_7400001_finishes_too_early() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react, player) = held_on(&data, OPENS_IT);
    force_finish(&mut world, player, OPENS_IT).unwrap();
    settled(&mut world, &registry, &mut react);
    for step in [STILL_OPEN, RAN_AHEAD] {
        if state(&world, player, step) == QuestState::None {
            force_accept(&mut world, player, step, Gate::Skip).unwrap();
            settled(&mut world, &registry, &mut react);
        }
    }

    let started = Instant::now();
    force_finish(&mut world, player, RAN_AHEAD).unwrap();
    settled(&mut world, &registry, &mut react);

    let took = started.elapsed();
    assert!(took < Duration::from_secs(1), "one finish took {took:?}");
    assert_eq!(state(&world, player, STILL_OPEN), QuestState::Unfinished);

    for step in STORY_FROM_THERE.map(QuestId) {
        let now = state(&world, player, step);
        assert_eq!(now, QuestState::Unfinished, "{step} waits for good");
        force_finish(&mut world, player, step).unwrap();
        settled(&mut world, &registry, &mut react);
    }

    let book = world.get::<QuestBook>(player).unwrap();
    let main = book.parent(MainQuestId(74000)).unwrap();
    assert_eq!(main.state, ParentQuestState::Finished);
}

/// The undersea gear: its step gives one, then rolls back the plot step that opens it.
const BEFORE_GEARS: QuestId = QuestId(401202);
const GEAR_PLOT: QuestId = QuestId(7407101);
const GEAR_TAKEN: QuestId = QuestId(7407102);
const GEAR: ItemId = ItemId(120323);

#[test]
fn every_gear_a_script_reports_taken_gives_one_and_opens_the_step_for_the_next() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react, player) = held_on(&data, BEFORE_GEARS);
    force_finish(&mut world, player, BEFORE_GEARS).unwrap();
    settled(&mut world, &registry, &mut react);
    for held in 1..=3 {
        force_finish(&mut world, player, GEAR_PLOT).unwrap();
        settled(&mut world, &registry, &mut react);
        assert_eq!(state(&world, player, GEAR_TAKEN), QuestState::Unfinished);

        lua_notify(&mut world, player, "7407102");
        settled(&mut world, &registry, &mut react);

        assert_eq!(count(&world, player, GEAR), held);
        assert_eq!(state(&world, player, GEAR_PLOT), QuestState::Unfinished);
    }
}

/// 75275: talkers' steps without finish content, each restarting the main as it finishes.
const TALKERS_OPEN: QuestId = QuestId(7527501);
const TALKERS_HEARD: QuestId = QuestId(7527510);

#[test]
fn a_main_whose_empty_steps_restart_it_waits_for_its_talk() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    force_accept(&mut world, player, TALKERS_OPEN, Gate::Honour).unwrap();
    settled(&mut world, &registry, &mut react);

    force_finish(&mut world, player, TALKERS_OPEN).unwrap();
    settled(&mut world, &registry, &mut react);

    let now = |quest| state(&world, player, quest);
    assert_eq!(now(TALKERS_OPEN), QuestState::Finished);
    assert_eq!(now(TALKERS_HEARD), QuestState::Unfinished);
    for step in TALKERS_OPEN.0 + 1..TALKERS_HEARD.0 {
        assert_eq!(now(QuestId(step)), QuestState::None, "{step}");
    }
}

#[test]
fn boarding_a_saurian_moves_the_feature_tag_steps_of_its_tag_and_no_other() {
    let Some(data) = real_pack_with(&[Area::Gadget, Area::Ability]) else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    world.insert_resource(WorldReads::default());

    for quest in [BOARD_DRILLHEAD_TAG, BOARD_SHAMANSAURUS_TAG] {
        force_accept(&mut world, player, quest, Gate::Skip).unwrap();
    }

    settled(&mut world, &registry, &mut react);
    for gadget_id in [SHAMANSAURUS, HOOKWALKER] {
        trigger(&mut world, player, QuestTrigger::EnterVehicle { gadget_id });
    }

    settled(&mut world, &registry, &mut react);

    let now = |quest| state(&world, player, quest);
    assert_eq!(now(BOARD_SHAMANSAURUS_TAG), QuestState::Finished);
    assert_eq!(now(BOARD_DRILLHEAD_TAG), QuestState::Failed);
}

#[test]
fn main_800_s_global_var_step_waits_until_every_var_differs_from_1() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_global_var(&mut world, player, SECOND_GLOBAL, 1);

    force_accept(&mut world, player, GLOBALS_NOT_ONE, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    let held_back = state(&world, player, GLOBALS_NOT_ONE);
    set_global_var(&mut world, player, SECOND_GLOBAL, 2);
    settled(&mut world, &registry, &mut react);

    assert_eq!(held_back, QuestState::Unfinished);
    let finished = state(&world, player, GLOBALS_NOT_ONE);
    assert_eq!(finished, QuestState::Finished);
}

#[test]
fn main_800_s_global_var_step_finishes_on_accept_when_every_var_already_differs() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();

    force_accept(&mut world, player, GLOBALS_NOT_ONE, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);

    let finished = state(&world, player, GLOBALS_NOT_ONE);
    assert_eq!(finished, QuestState::Finished);
}

const HOOKWALKER: GadgetId = GadgetId(45003021);

#[test]
fn getting_off_the_hookwalker_fails_7508307() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();

    force_accept(&mut world, player, LEAVE_DRILLHEAD, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    let left = QuestTrigger::LeaveVehicle { gadget_id: HOOKWALKER };
    trigger(&mut world, player, left);
    settled(&mut world, &registry, &mut react);

    assert_eq!(state(&world, player, LEAVE_DRILLHEAD), QuestState::Failed);
}

/// The `Inferred` `LOGIC_OR` fail combs of the resource pack's `fix/quest-post34-content-combs`.
const POST_3_4_OR_FAIL_STEPS: [u32; 18] = [
    1403406, 1403407, 1403410, 1403411, 1504005, 1504009, 1504706, 1504707, 4020606, 7501806,
    7507114, 7521004, 7521005, 7521006, 7521410, 7521411, 7521419, 7526703,
];
/// 14034's branch where global var 1403201 is 2 and 1403203 is 0, with 1403407 the one at 1.
const BRANCH_AT_0: QuestId = QuestId(1403406);
const BRANCH_AT_1: QuestId = QuestId(1403407);
const BRANCH_VAR: u32 = 1403201;
const SIDE_VAR: u32 = 1403203;
/// Chapter 2050's `needPlayerLevel`, which holds main 14034.
const BRANCH_CHAPTER_LEVEL: i64 = 40;
/// Fails on a team wipe, a teleport or getting off the staff saurian 45003053.
const STAFF_RIDE: QuestId = QuestId(7526703);
const STAFF_SAURIAN: GadgetId = GadgetId(45003053);

#[test]
fn the_post_3_4_multi_content_fail_lists_read_logic_or() {
    let Some(data) = real_pack() else {
        return;
    };

    let subs = &data.quest().subs;

    for step in POST_3_4_OR_FAIL_STEPS.map(QuestId) {
        let comb = subs.get(step).map(|sub| sub.fail_cond_comb);
        assert_eq!(comb, Some(LogicType::Or), "{step}");
    }
}

#[test]
fn a_forced_1403406_fails_off_its_branch_and_starts_1403407_on_it() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(
        &mut world,
        player,
        PlayerProp::PlayerLevel,
        BRANCH_CHAPTER_LEVEL,
    );
    set_global_var(&mut world, player, BRANCH_VAR, 2);
    set_global_var(&mut world, player, SIDE_VAR, 1);

    // The one off the branch fails, and that starts the other.
    force_accept(&mut world, player, BRANCH_AT_0, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);

    assert_eq!(state(&world, player, BRANCH_AT_0), QuestState::Failed);
    assert_eq!(state(&world, player, BRANCH_AT_1), QuestState::Unfinished);
}

#[test]
fn getting_off_the_staff_saurian_alone_fails_7526703() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();

    force_accept(&mut world, player, STAFF_RIDE, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    let left = QuestTrigger::LeaveVehicle { gadget_id: STAFF_SAURIAN };
    trigger(&mut world, player, left);
    settled(&mut world, &registry, &mut react);

    assert_eq!(state(&world, player, STAFF_RIDE), QuestState::Failed);
}

/// Main 1013, three bargains whose steps fail on `QUEST_CONTENT_ITEM_LESS_THAN_BARGAIN`.
const BARGAIN_MAIN: MainQuestId = MainQuestId(1013);
/// 1013's entrance, accepted once main 1014's step 101407 finishes.
const BARGAIN_ENTRANCE: QuestId = QuestId(101301);
const BARGAIN_ENTRANCE_AFTER: QuestId = QuestId(101407);

#[test]
fn the_bargain_main_is_startable() {
    let Some(data) = real_pack() else {
        return;
    };

    let found = startability(&data, BARGAIN_MAIN, &[]);

    assert_eq!(found, Startability::Startable);
}

const PLUGINS: [&str; 8] = [
    "feature-achievement",
    "feature-activity",
    "feature-craft",
    "feature-exploration",
    "feature-gcg",
    "feature-shop",
    "feature-tower",
    "feature-widget",
];

#[test]
fn every_main_a_page_starts_is_startable() {
    let Some(data) = real_pack() else {
        return;
    };

    let quests = data.quest();
    let stories = quests.event_archives.iter().flat_map(|row| &row.mains);
    let parties = quests.tea_parties.iter().map(|row| row.parent_quest_id);
    let schedule = &quests.schedule;
    let days = schedule.operations.iter().map(|row| row.parent_quest_id);
    let tales = schedule.stories.iter().map(|row| row.parent_quest_id);
    let mains: BTreeSet<MainQuestId> = stories
        .copied()
        .chain(parties)
        .chain(days)
        .chain(tales)
        .collect();

    let blocked: Vec<_> = mains
        .iter()
        .map(|&main| (main, startability(&data, main, &PLUGINS)))
        .filter(|(_, found)| *found != Startability::Startable)
        .collect();

    assert!(mains.len() > 50, "{}", mains.len());
    assert!(blocked.is_empty(), "{blocked:?}");
}

#[test]
fn a_character_topic_is_startable_exactly_when_the_pack_has_its_accept_row() {
    let Some(data) = real_pack() else {
        return;
    };

    let quests = data.quest();
    assert!(!quests.avatar_topics.is_empty());

    for topic in quests.avatar_topics.iter() {
        let step = quests.subs.get(topic.quest_id).unwrap();
        let found = startability(&data, step.main, &PLUGINS);
        let startable = found == Startability::Startable;
        assert_eq!(startable, step.accept.is_some(), "{}: {found:?}", step.id);
    }
}

/// Mains whose step waits on a producer no plugin builds yet, by the name that refuses them.
const UNBUILT_PRODUCER_MAINS: [(u32, &str); 1] = [(71139, "unbuilt-scenery-end")];

#[test]
fn a_main_waiting_on_an_unbuilt_producer_stays_refused_with_every_plugin_loaded() {
    let Some(data) = real_pack() else {
        return;
    };

    let mut open = Vec::new();
    for (main, producer) in UNBUILT_PRODUCER_MAINS {
        let found = startability(&data, MainQuestId(main), &PLUGINS);
        let Startability::Blocked(reasons) = found else {
            open.push(main);
            continue;
        };

        let named = |reason: &BlockReason| matches!(reason, BlockReason::NeedsPlugin { plugin, .. } if *plugin == producer);

        if !reasons.iter().any(named) {
            open.push(main);
        }
    }

    assert!(open.is_empty(), "not refused for their producer: {open:?}");
}

/// The Abyss war mains, whose steps wait on levels and limit regions the 7.2 map starts.
const ABYSS_WAR_MAINS: [MainQuestId; 3] = [MainQuestId(5011), MainQuestId(5012), MainQuestId(5013)];

#[test]
fn the_abyss_war_mains_need_no_plugin() {
    let Some(data) = real_pack() else {
        return;
    };

    for main in ABYSS_WAR_MAINS {
        let found = startability(&data, main, &[]);

        let Startability::Blocked(reasons) = found else {
            continue;
        };

        let needs_plugin = |reason: &BlockReason| matches!(reason, BlockReason::NeedsPlugin { .. });
        assert!(!reasons.iter().any(needs_plugin), "{main:?}: {reasons:?}");
    }
}

/// 19182 waits on quest check 1005, 75000 on naming the little one.
const CHECK_AND_MISC_RENAME_MAINS: [MainQuestId; 2] = [MainQuestId(19182), MainQuestId(75000)];

#[test]
fn the_quest_check_and_misc_rename_mains_need_no_plugin() {
    let Some(data) = real_pack() else {
        return;
    };

    for main in CHECK_AND_MISC_RENAME_MAINS {
        let found = startability(&data, main, &[]);

        let Startability::Blocked(reasons) = found else {
            continue;
        };

        let needs_plugin = |reason: &BlockReason| matches!(reason, BlockReason::NeedsPlugin { .. });
        assert!(!reasons.iter().any(needs_plugin), "{main:?}: {reasons:?}");
    }
}

/// 76033 (The Chef's Tale) and 76059 wait on dishes cooked at pot 30001 of group 133601030.
const QUEST_POT_MAINS: [MainQuestId; 2] = [MainQuestId(76033), MainQuestId(76059)];

#[test]
fn the_quest_pot_mains_open_once_feature_craft_raises_their_cooks() {
    let Some(data) = real_pack() else {
        return;
    };

    let needs_craft = |reason: &BlockReason| matches!(reason, BlockReason::NeedsPlugin { plugin, .. } if *plugin == "feature-craft");

    for main in QUEST_POT_MAINS {
        let bare = startability(&data, main, &[]);
        let with_craft = startability(&data, main, &["feature-craft"]);

        let Startability::Blocked(reasons) = bare else {
            panic!("{main:?} opens with no cook producer");
        };

        assert!(reasons.iter().any(needs_craft), "{main:?}: {reasons:?}");
        assert_eq!(with_craft, Startability::Startable, "{main:?}");
    }
}

/// Linnea's animal research, waiting on her own catch of the animal.
const AVATAR_CATCH_MAINS: [MainQuestId; 3] =
    [MainQuestId(76189), MainQuestId(76190), MainQuestId(76191)];

#[test]
fn the_avatar_catch_mains_need_feature_widget_and_no_other_plugin() {
    let Some(data) = real_pack() else {
        return;
    };

    let needs_widget = |reason: &BlockReason| match reason {
        BlockReason::NeedsPlugin { plugin, .. } => *plugin == "feature-widget",
        _ => false,
    };

    let needs_any = |reason: &BlockReason| matches!(reason, BlockReason::NeedsPlugin { .. });

    for main in AVATAR_CATCH_MAINS {
        let bare = startability(&data, main, &[]);
        let with_widget = startability(&data, main, &["feature-widget"]);

        let Startability::Blocked(reasons) = bare else {
            panic!("{main:?} opens with no catch producer");
        };

        assert!(reasons.iter().any(needs_widget), "{main:?}: {reasons:?}");

        if let Startability::Blocked(reasons) = with_widget {
            assert!(!reasons.iter().any(needs_any), "{main:?}: {reasons:?}");
        }
    }
}

/// Waits at 701129 on widget 220133 sitting in a widget slot.
const WIDGET_ATTACH_MAIN: MainQuestId = MainQuestId(7011);

#[test]
fn main_7011_needs_feature_widget_and_no_other_plugin() {
    let Some(data) = real_pack() else {
        return;
    };

    let needs_any = |reason: &BlockReason| matches!(reason, BlockReason::NeedsPlugin { .. });
    let widget_need = BlockReason::NeedsPlugin {
        kind: HandlerKind::Content(QuestContentType::SpecificWidgetAttached),
        plugin: "feature-widget",
    };

    let bare = startability(&data, WIDGET_ATTACH_MAIN, &[]);
    let with_widget = startability(&data, WIDGET_ATTACH_MAIN, &["feature-widget"]);

    let Startability::Blocked(reasons) = bare else {
        panic!("7011 opens with no slot producer");
    };

    assert!(reasons.contains(&widget_need), "{reasons:?}");

    if let Startability::Blocked(reasons) = with_widget {
        assert!(!reasons.iter().any(needs_any), "{reasons:?}");
    }
}

/// Its 7402526 waits on exhibition `COUPON_EXHIBITION`.
const EXHIBITION_MAIN: MainQuestId = MainQuestId(74025);
/// Counts the Credit Coupons got, in a pack that has its row.
const COUPON_EXHIBITION: u32 = 13502001;
const COUPON_STEP: QuestId = QuestId(7402526);

#[test]
fn main_74025_opens_once_its_exhibitions_have_rows() {
    let Some(data) = real_pack_with(&[Area::Activity]) else {
        return;
    };

    let found = startability(&data, EXHIBITION_MAIN, &["feature-activity"]);

    let exhibitions = &data.activity().exhibition;
    if exhibitions.gained_item(COUPON_EXHIBITION).is_some() {
        assert_eq!(found, Startability::Startable);
        return;
    }

    let Startability::Blocked(reasons) = found else {
        panic!("74025 opens with no exhibition row to move it");
    };
    assert!(reasons.contains(&BlockReason::NoExhibitionData(COUPON_EXHIBITION)));
}

fn coupon_step(world: &World, player: Entity) -> Option<(QuestState, u32)> {
    let step = world.get::<QuestBook>(player)?.quest(COUPON_STEP)?;

    Some((step.state, step.finish_progress[0]))
}

#[test]
fn the_coupon_steps_of_main_74025_count_what_comes_in_while_they_run() {
    let Some(data) = real_pack_with(&[Area::Activity]) else {
        return;
    };
    let Some(coupon) = data.activity().exhibition.gained_item(COUPON_EXHIBITION) else {
        eprintln!("skipped: the pack has no row for exhibition {COUPON_EXHIBITION}");
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    let mut gain = |world: &mut World, count| {
        let line = ItemCount { item: coupon, count };
        grant(
            world,
            player,
            &[line],
            ActionReason::new(ActionReasonType::GM),
        );
        settled(world, &registry, &mut react);
        coupon_step(world, player)
    };

    assert_eq!(gain(&mut world, 500), None);
    force_accept(&mut world, player, COUPON_STEP, Gate::Skip).unwrap();

    assert_eq!(gain(&mut world, 280), Some((QuestState::Unfinished, 280)));
    registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
    let relogged = coupon_step(&world, player);
    assert_eq!(relogged, Some((QuestState::Unfinished, 280)));

    let state = gain(&mut world, 30).map(|(state, _)| state);
    assert_eq!(state, Some(QuestState::Finished));
}

#[test]
fn finishing_main_1014_s_last_step_accepts_the_bargain_main_s_entrance() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(&mut world, player, PlayerProp::PlayerLevel, 60);

    force_accept(&mut world, player, BARGAIN_ENTRANCE_AFTER, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    force_finish(&mut world, player, BARGAIN_ENTRANCE_AFTER).unwrap();
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    let state = book.quest(BARGAIN_ENTRANCE).map(|quest| quest.state);
    assert_eq!(state, Some(QuestState::Unfinished));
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

const STATUES: MainQuestId = MainQuestId(303);

/// Act I's first statue: main 352's step that unlocks point 7 and area 1 itself.
const FIRST_STATUE: QuestId = QuestId(35205);

#[test]
fn the_statues_of_the_seven_are_startable() {
    let Some(data) = real_pack() else {
        return;
    };

    let found = startability(&data, STATUES, &[]);

    assert_eq!(found, Startability::Startable);
}

#[test]
fn a_save_past_the_first_statue_accepts_every_statue_at_login() {
    let Some(data) = real_pack() else {
        return;
    };

    let steps = data.quest().subs_of(STATUES).to_vec();
    let (registry, mut world, mut react) = server(data);

    let player = registry
        .restore_player(&mut world, UID, &past_first_statue(), WorldRole::Owner)
        .unwrap();
    registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    assert_eq!(steps.len(), 63);

    for step in steps {
        let state = book.quest(step).map(|quest| quest.state);
        assert_eq!(state, Some(QuestState::Unfinished), "step {step}");
    }
}

#[test]
fn finishing_the_first_statue_accepts_every_statue_and_the_next_act_one_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let steps = data.quest().subs_of(STATUES).to_vec();
    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();

    force_accept(&mut world, player, FIRST_STATUE, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    force_finish(&mut world, player, FIRST_STATUE).unwrap();
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    let state = |quest| book.quest(quest).map(|quest| quest.state);
    assert_eq!(steps.len(), 63);
    for step in steps {
        assert_eq!(state(step), Some(QuestState::Unfinished), "step {step}");
    }

    for next in [QuestId(35301), QuestId(35312)] {
        assert_eq!(state(next), Some(QuestState::Unfinished), "step {next}");
    }
}

#[test]
fn a_save_before_the_first_statue_holds_no_statue_step() {
    let Some(data) = real_pack() else {
        return;
    };

    let steps = data.quest().subs_of(STATUES).to_vec();
    let (registry, mut world, mut react) = server(data);

    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    assert!(steps.iter().all(|&step| book.quest(step).is_none()));
}

#[test]
fn a_statue_talk_finishes_its_own_step_while_the_others_wait() {
    let Some(data) = real_pack() else {
        return;
    };

    let (windwail, galesong) = (QuestId(30302), QuestId(30303));
    let (registry, mut world, mut react) = server(data);

    let player = registry
        .restore_player(&mut world, UID, &past_first_statue(), WorldRole::Owner)
        .unwrap();
    registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
    settled(&mut world, &registry, &mut react);

    on_talk(&mut world, player, STATUE, TalkId(galesong.0)).unwrap();
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    let state = |quest| book.quest(quest).map(|quest| quest.state);
    assert_eq!(state(galesong), Some(QuestState::Finished));
    assert_eq!(state(windwail), Some(QuestState::Unfinished));
}

/// The mains the level lock rows name, at the adventure rank each appears in game.
const ASCENSIONS: [(u32, i64); 5] = [
    (25001, 25),
    (25005, 35),
    (25009, 45),
    (25011, 50),
    (25015, 58),
];

/// The one ascension 3.4 lacks, so its hand-authored row stays.
const CURATED_ASCENSION: MainQuestId = MainQuestId(25015);

#[test]
fn every_ascension_waits_on_its_adventure_rank() {
    let Some(data) = real_pack() else {
        return;
    };

    let locks = &data.avatar().level_locks;
    let named: Vec<u32> = locks
        .iter()
        .map(|row| row.unlock_main_quest_id.0)
        .filter(|&main| main != 0)
        .collect();
    assert_eq!(named, ASCENSIONS.map(|(main, _)| main));

    for (main, level) in ASCENSIONS {
        let main = MainQuestId(main);
        assert_eq!(startability(&data, main, &[]), Startability::Startable);
        let entrance = data.quest().subs_of(main)[0];
        let sub = data.quest().subs.get(entrance).unwrap();
        let accept = sub.accept.as_ref().unwrap();
        let source = if main == CURATED_ASCENSION {
            OverlaySource::Curated
        } else {
            OverlaySource::Official
        };

        assert_eq!(accept.source, source, "step {entrance}");

        let rank = TypeName::Known(QuestCondType::PlayerLevelEqualGreater);
        let ranks: Vec<_> = accept
            .conds
            .iter()
            .filter(|cond| cond.kind == rank)
            .collect();
        let [cond] = &ranks[..] else {
            panic!("step {entrance}: {:?}", accept.conds);
        };

        assert_eq!(cond.params, [level, 0, 0, 0, 0], "step {entrance}");
    }
}

#[test]
fn reaching_adventure_rank_25_accepts_the_first_ascension() {
    let Some(data) = real_pack() else {
        return;
    };

    let to_next = data.avatar().player_levels.get(24).unwrap().exp;
    let (first, second) = (QuestId(2500101), QuestId(2500501));
    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(&mut world, player, PlayerProp::PlayerLevel, 24);
    registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
    settled(&mut world, &registry, &mut react);
    let held = |world: &World, quest: QuestId| {
        let book = world.get::<QuestBook>(player).unwrap();
        book.quest(quest).map(|quest| quest.state)
    };

    assert_eq!(held(&world, first), None);

    add_exp(&mut world, player, to_next, ActionReasonType::NONE);
    settled(&mut world, &registry, &mut react);

    assert_eq!(level(&world, player), 25);
    assert_eq!(held(&world, first), Some(QuestState::Unfinished));
    assert_eq!(held(&world, QuestId(2500102)), None);
    assert_eq!(held(&world, second), None);
}

#[test]
fn a_save_at_adventure_rank_25_accepts_the_first_ascension_at_login() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(&mut world, player, PlayerProp::PlayerLevel, 25);

    registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    let state = |quest| book.quest(quest).map(|quest| quest.state);
    assert_eq!(state(QuestId(2500101)), Some(QuestState::Unfinished));
    assert_eq!(state(QuestId(2500102)), None);
    assert_eq!(state(QuestId(2500501)), None);
}

/// Main 398's talk steps, each adding 1 to the hidden counter 39805's progress as it finishes.
const WIND_TALKS: [QuestId; 3] = [QuestId(39802), QuestId(39803), QuestId(39804)];

/// Chapter 1003's `needPlayerLevel`, below which 398's steps stay `Unstarted`.
const WIND_CHAPTER_LEVEL: i64 = 18;

/// Main 999's step whose finish 3.4 accepts 398's counters on, long before 398 starts.
const COUNTERS_ANCHOR: QuestId = QuestId(99902);

#[test]
fn quest_398_s_counters_accept_on_99902_and_finish_once_its_three_talk_steps_have() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(
        &mut world,
        player,
        PlayerProp::PlayerLevel,
        WIND_CHAPTER_LEVEL,
    );

    force_accept(&mut world, player, COUNTERS_ANCHOR, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    force_finish(&mut world, player, COUNTERS_ANCHOR).unwrap();
    settled(&mut world, &registry, &mut react);

    let state_of = |world: &World, quest| {
        let book = world.get::<QuestBook>(player).unwrap();
        book.quest(QuestId(quest)).map(|quest| quest.state)
    };

    assert_eq!(state_of(&world, 39805), Some(QuestState::Unfinished));
    assert_eq!(state_of(&world, 39806), Some(QuestState::Unfinished));

    force_accept(&mut world, player, QuestId(39801), Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    for step in [QuestId(39801)].into_iter().chain(WIND_TALKS) {
        force_finish(&mut world, player, step).unwrap();
        settled(&mut world, &registry, &mut react);
    }

    assert_eq!(state_of(&world, 39805), Some(QuestState::Finished));
    assert_eq!(state_of(&world, 39806), Some(QuestState::Finished));
    assert_eq!(state_of(&world, 39807), Some(QuestState::Unfinished));
}

/// Main 356, Act I's glider main, where 3.4 sets the glider flag only in its step 35604.
const GLIDER_MAIN: MainQuestId = MainQuestId(356);
const GLIDER_STEP: QuestId = QuestId(35604);

#[test]
fn a_gm_finish_of_the_glider_step_makes_the_player_flyable() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();

    force_accept(&mut world, player, GLIDER_STEP, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    force_finish(&mut world, player, GLIDER_STEP).unwrap();
    settled(&mut world, &registry, &mut react);

    assert_eq!(prop(&world, player, PlayerProp::IsFlyable), 1);
}

#[test]
fn a_gm_finish_that_ends_the_glider_main_past_its_glider_step_makes_the_player_flyable() {
    let Some(data) = real_pack() else {
        return;
    };

    let last = *data.quest().subs_of(GLIDER_MAIN).last().unwrap();
    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();

    force_accept(&mut world, player, last, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    force_finish(&mut world, player, last).unwrap();
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    let parent = book.parent(GLIDER_MAIN).map(|parent| parent.state);
    assert_eq!(parent, Some(ParentQuestState::Finished));
    assert_eq!(prop(&world, player, PlayerProp::IsFlyable), 1);
}

/// Main 7011's step whose finish batch-sets 7001 (the frigid bar's unlock) and 7008.
const SNEZHNAYA_ENERGY_STEP: QuestId = QuestId(701113);
const SNEZHNAYA_OPEN_STATES: [OpenStateId; 2] = [OpenStateId(7001), OpenStateId(7008)];

#[test]
fn finishing_701113_opens_the_snezhnaya_energy_states_7001_and_7008() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    let held = |world: &World| {
        let states = world.get::<OpenStates>(player).unwrap();
        SNEZHNAYA_OPEN_STATES.map(|id| states.get(id))
    };

    force_accept(&mut world, player, SNEZHNAYA_ENERGY_STEP, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    let before = held(&world);
    force_finish(&mut world, player, SNEZHNAYA_ENERGY_STEP).unwrap();
    settled(&mut world, &registry, &mut react);

    assert_eq!(before, [0, 0]);
    assert_eq!(held(&world), [1, 1]);
}

/// A visible step finished by its plot, and the talk that finishes its hidden partner.
struct SharedTalk {
    plot_step: QuestId,
    talk: TalkId,
}

/// Chapter 1102's `needPlayerLevel`, which holds mains 1013 to 1016.
const LIYUE_CHAPTER_LEVEL: i64 = 25;
/// Chapter 1203's `needPlayerLevel`, which holds main 2009.
const INAZUMA_CHAPTER_LEVEL: i64 = 30;

#[test]
fn main_1014_ends_on_its_seeded_rows_and_101301_waits_on_its_end() {
    let Some(data) = real_pack() else {
        return;
    };

    let main = MainQuestId(1014);
    let shared = [SharedTalk { plot_step: QuestId(101404), talk: TalkId(101404) }];
    let (end, next) = (QuestId(101407), QuestId(101301));
    assert!(data.quest().post_quests(end).contains(&next));
    let steps = data.quest().subs_of(main).to_vec();
    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(
        &mut world,
        player,
        PlayerProp::PlayerLevel,
        LIYUE_CHAPTER_LEVEL,
    );

    force_accept(&mut world, player, QuestId(101401), Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    play(&mut world, &registry, &mut react, player, &steps, &shared);

    let book = world.get::<QuestBook>(player).unwrap();
    let parent = book.parent(main).map(|parent| parent.state);
    assert_eq!(parent, Some(ParentQuestState::Finished));
}

#[test]
fn main_1015_ends_on_its_seeded_rows_and_accepts_101604() {
    let Some(data) = real_pack() else {
        return;
    };

    let main = MainQuestId(1015);
    let shared = [
        SharedTalk { plot_step: QuestId(101506), talk: TalkId(101506) },
        SharedTalk { plot_step: QuestId(101511), talk: TalkId(101511) },
    ];
    let steps = data.quest().subs_of(main).to_vec();
    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(
        &mut world,
        player,
        PlayerProp::PlayerLevel,
        LIYUE_CHAPTER_LEVEL,
    );

    force_accept(&mut world, player, QuestId(101501), Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    play(&mut world, &registry, &mut react, player, &steps, &shared);

    let book = world.get::<QuestBook>(player).unwrap();
    let parent = book.parent(main).map(|parent| parent.state);
    assert_eq!(parent, Some(ParentQuestState::Finished));
    let next = book.quest(QuestId(101604)).map(|quest| quest.state);
    assert_eq!(next, Some(QuestState::Unfinished));
}

#[test]
fn main_2009_s_parent_finishes_on_its_seeded_rows() {
    let Some(data) = real_pack() else {
        return;
    };

    let main = MainQuestId(2009);
    let shared = [SharedTalk { plot_step: QuestId(200904), talk: TalkId(200935) }];
    let steps = data.quest().subs_of(main).to_vec();
    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(
        &mut world,
        player,
        PlayerProp::PlayerLevel,
        INAZUMA_CHAPTER_LEVEL,
    );

    // Forced past 200915's item giving, which needs a scene this world lacks.
    force_accept(&mut world, player, QuestId(200912), Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    play(&mut world, &registry, &mut react, player, &steps, &shared);

    let book = world.get::<QuestBook>(player).unwrap();
    let parent = book.parent(main).map(|parent| parent.state);
    assert_eq!(parent, Some(ParentQuestState::Finished));
}

/// The three most used recovered conds.
///
/// The 7.2 data uses them only in talk begin conds.
#[test]
fn the_recovered_state_conds_read_every_pack_talk_cond_as_a_fresh_player_s_client_would() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, _react) = server(data.clone());
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();

    let mut checked: BTreeMap<QuestCondType, usize> = BTreeMap::new();
    for talk in data.quest().talk.talks.iter() {
        for talk_cond in &talk.begin_cond {
            let Some(kind) = talk_cond.kind.known() else {
                continue;
            };

            let expected = match kind {
                QuestCondType::QuestStateNotEqual => talk_cond.number(1) != Some(0),
                // Every global var these talks name defaults to 0.
                QuestCondType::QuestGlobalVarNotEqual => talk_cond.number(1) != Some(0),
                QuestCondType::StateInterval => false,
                _ => continue,
            };

            let cond = QuestCond {
                kind: TypeName::Known(kind),
                params: (0..2)
                    .map(|index| talk_cond.number(index).unwrap())
                    .collect(),
                ..QuestCond::default()
            };

            let cx = CondCx {
                world: &world,
                player,
                quest: QuestId(0),
                main: talk.quest_id,
            };

            let holds = (cond_handler(kind).unwrap().eval)(&cx, &cond);
            assert_eq!(holds, expected, "talk {:?}: {talk_cond:?}", talk.id);
            *checked.entry(kind).or_default() += 1;
        }
    }

    assert_eq!(checked.len(), 3, "{checked:?}");
}

/// Talk 60114's begin cond: `STATE_INTERVAL` over 60101 and 60115.
#[test]
fn state_interval_holds_from_its_first_quest_s_start_until_its_second_finishes() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(
        &mut world,
        player,
        PlayerProp::PlayerLevel,
        ANY_CHAPTER_LEVEL,
    );
    let interval = QuestCond {
        kind: TypeName::Known(QuestCondType::StateInterval),
        params: vec![60101, 60115],
        ..QuestCond::default()
    };

    let holds = |world: &World| {
        let cx = CondCx {
            world,
            player,
            quest: QuestId(0),
            main: MainQuestId(601),
        };
        (cond_handler(QuestCondType::StateInterval).unwrap().eval)(&cx, &interval)
    };

    assert!(!holds(&world));

    force_accept(&mut world, player, QuestId(60101), Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    assert!(holds(&world));

    force_accept(&mut world, player, QuestId(60115), Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    assert!(holds(&world));

    force_finish(&mut world, player, QuestId(60115)).unwrap();
    settled(&mut world, &registry, &mut react);
    assert!(!holds(&world));
}

/// Finishes each live step in data order, a shared talk right after its plot step:
/// the rows accept the hidden partner only once the plot step has finished.
fn play(
    world: &mut World,
    registry: &Registry,
    react: &mut Schedule,
    player: Entity,
    steps: &[QuestId],
    shared: &[SharedTalk],
) {
    for &step in steps {
        let live = world
            .get::<QuestBook>(player)
            .and_then(|book| book.quest(step))
            .is_some_and(|quest| quest.state == QuestState::Unfinished);
        if !live {
            continue;
        }

        force_finish(world, player, step).unwrap();
        settled(world, registry, react);

        for pair in shared.iter().filter(|pair| pair.plot_step == step) {
            on_talk(world, player, NPC, pair.talk).unwrap();
            settled(world, registry, react);
        }
    }
}

fn server(data: Arc<ResourcePack>) -> (Arc<Registry>, World, Schedule) {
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

    (registry, parts.world, parts.react)
}

/// A save from before main 303 was startable: Act I's 352 finished, no statue step held.
fn past_first_statue() -> SaveEnvelope {
    let finished = QuestState::Finished.code();
    let act_one = ParentQuestBin {
        main_id: 352,
        state: ParentQuestState::Finished.code(),
        children: (35200..=FIRST_STATUE.0)
            .map(|quest| (quest, finished))
            .collect(),
        total_finish_count: 1,
        ..ParentQuestBin::default()
    };

    let bin = QuestCompBin { parents: vec![act_one], ..QuestCompBin::default() };
    let mut bytes = Vec::new();
    bin.encode(&mut bytes);

    let blob = StoredBlob { schema: QUEST_BOOK.schema, data: bytes.into() };

    SaveEnvelope {
        components: [(QUEST_BOOK.tag.to_owned(), blob)].into(),
    }
}

/// The 3.4 lines. 30 and later came after 3.4 and have no step waiting on their unlock yet.
const LINES_OF_3_4: std::ops::RangeInclusive<u32> = 1..=29;
/// 3.4 accepts its first step, 1302001, on 99902's finish, never on the unlock.
const LINE_WITHOUT_UNLOCK: u32 = 26;

#[test]
fn every_3_4_line_in_the_pack_has_a_step_waiting_on_its_unlock() {
    let Some(data) = real_pack() else {
        return;
    };

    let lines = data.quest().personal_lines.iter();
    let gated = lines.filter(|row| row.id != LINE_WITHOUT_UNLOCK);

    for line in gated.filter(|row| LINES_OF_3_4.contains(&row.id)) {
        let kind = QuestCondType::PersonalLineUnlock;
        let waiting = data.quest().accept_candidates(kind, i64::from(line.id));
        assert!(!waiting.is_empty(), "line {}", line.id);
    }
}

/// 3.4's global var conds on a line's first step, each of which a 7.2 finish exec sets to 1.
const LINE_GLOBAL_VARS: [(u32, i64); 16] = [
    (1, 20001),
    (3, 20009),
    (6, 10006),
    (8, 10006),
    (9, 10002),
    (10, 10004),
    (11, 10005),
    (13, 10003),
    (14, 10014),
    (15, 1201801),
    (16, 1202401),
    (20, 20015),
    (20, 103106),
    (21, 1201801),
    (22, 301409),
    (25, 302617),
];

#[test]
fn a_3_4_line_s_first_step_also_waits_on_its_global_var() {
    let Some(data) = real_pack() else {
        return;
    };

    let quests = data.quest();
    let var_cond = TypeName::Known(QuestCondType::QuestGlobalVarEqual);

    for (line, var) in LINE_GLOBAL_VARS {
        let kind = QuestCondType::PersonalLineUnlock;
        let waiting = quests.accept_candidates(kind, i64::from(line));
        let gated = waiting.iter().any(|&step| {
            let accept = quests.subs.get(step).and_then(|sub| sub.accept.as_ref());
            let conds = accept.map_or(&[][..], |accept| &accept.conds);

            conds
                .iter()
                .any(|cond| cond.kind == var_cond && cond.params == [var, 1, 0, 0, 0])
        });

        assert!(gated, "line {line}, var {var}");
    }
}

/// Albedo's story: chapter 2017 needs adventure rank 40, and 38406 is its only pre quest.
const ALBEDO_LINE: u32 = 9;
const ALBEDO_PRE_QUEST: QuestId = QuestId(38406);
const ALBEDO_FIRST_STEP: QuestId = QuestId(1104001);
const PERSONAL_LINES: OpenStateId = OpenStateId(57);
const STORY_KEY: ItemId = ItemId(107);

#[test]
fn unlocking_albedo_s_story_spends_a_key_and_accepts_its_first_step() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(&mut world, player, PlayerProp::PlayerLevel, 45);
    open_state::set(&mut world, player, PERSONAL_LINES, 1);

    let key = [ItemCount { item: STORY_KEY, count: 1 }];
    let reason = ActionReason::new(ActionReasonType::NONE);
    grant(&mut world, player, &key, reason);

    force_accept(&mut world, player, ALBEDO_PRE_QUEST, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    force_finish(&mut world, player, ALBEDO_PRE_QUEST).unwrap();
    settled(&mut world, &registry, &mut react);

    unlock(&mut world, player, ALBEDO_LINE).unwrap();
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    let state = book.quest(ALBEDO_FIRST_STEP).map(|quest| quest.state);
    assert_eq!(state, Some(QuestState::Unfinished));
    assert_eq!(prop(&world, player, PlayerProp::LegendaryKey), 0);
}

/// The post-3.4 AQ mains whose `Inferred` rows apply rules R1 to R4.
const B3_MAINS: [u32; 40] = [
    600, 3035, 3036, 4001, 4004, 4006, 4007, 4008, 4009, 4010, 4011, 4012, 4019, 5000, 5002, 5006,
    5015, 5016, 5017, 5031, 6003, 6007, 6008, 6009, 6014, 6017, 6018, 6020, 6027, 6034, 6035, 7006,
    7008, 7011, 7014, 7016, 7017, 8018, 8020, 8021,
];

/// Its 701139 and 701138 roll 701103 and 701105 back as they finish, so forced play loops.
const ROLLBACK_LOOP_MAIN: MainQuestId = MainQuestId(7011);

/// Main 371, which the 3.4 rows clear, while 398, 1029 and 11014 keep only hints.
const B2_OFFICIAL_MAIN: u32 = 371;

/// Above every chapter's `needPlayerLevel`, so the chapter never holds a step back.
const ANY_CHAPTER_LEVEL: i64 = 60;

#[test]
fn the_b2_and_b3_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let found = shape(data.quest());

    let reshaped = |main: MainQuestId| main.0 == B2_OFFICIAL_MAIN || B3_MAINS.contains(&main.0);
    let left: Vec<&ShapeFinding> = found
        .iter()
        .filter(|finding| reshaped(finding.main))
        .filter(|finding| finding.kind.strength() == Strength::Derived)
        .collect();
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b3_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let mains = B3_MAINS.map(MainQuestId).into_iter();
    let played = mains.filter(|&main| main != ROLLBACK_LOOP_MAIN);

    let open = left_open_after_forced_play(&data, played);
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// The post-3.4 LQ mains whose `Inferred` rows apply rules R1 to R4.
const B4_MAINS: [u32; 37] = [
    5032, 13019, 13026, 13027, 14005, 14006, 14007, 14009, 14015, 14017, 14032, 14033, 14036,
    14037, 14038, 14039, 14044, 14046, 15003, 15004, 15006, 15010, 15011, 15028, 15038, 15039,
    15044, 15048, 16002, 16003, 16010, 16019, 19076, 19172, 19173, 19182, 19185,
];

/// 14036 rolls back as 1403603 and 1403606 finish, 16003 as 1600318 does, so forced play loops.
const B4_ROLLBACK_LOOP_MAINS: [u32; 2] = [14036, 16003];

#[test]
fn the_b4_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let left = derived_findings_in(&data, &B4_MAINS);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b4_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let mains = B4_MAINS.map(MainQuestId).into_iter();
    let played = mains.filter(|main| !B4_ROLLBACK_LOOP_MAINS.contains(&main.0));

    let open = left_open_after_forced_play(&data, played);
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// The post-3.4 IQ and EQ mains whose `Inferred` rows apply rules R1 to R4.
const B5_MAINS: [u32; 44] = [
    24008, 24011, 24015, 24016, 24017, 24018, 24020, 24021, 24022, 24023, 25018, 25019, 25022,
    25025, 25026, 25027, 25028, 25029, 25030, 25033, 40100, 40109, 40111, 40114, 40129, 40130,
    40135, 40139, 40140, 40163, 40164, 40167, 40186, 40191, 40195, 40196, 40218, 40219, 40223,
    40224, 40230, 40241, 40247, 40251,
];

#[test]
fn the_b5_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let found = shape(data.quest());

    let left: Vec<&ShapeFinding> = found
        .iter()
        .filter(|finding| B5_MAINS.contains(&finding.main.0))
        .filter(|finding| finding.kind.strength() == Strength::Derived)
        .collect();
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b5_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let mains = B5_MAINS.map(MainQuestId).into_iter();

    let open = left_open_after_forced_play(&data, mains);
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// Both failed on a step of their own once: 74014 has a row for its entrance now, 74246 parks its.
const B6_FAIL_CONTENT_MAINS: [u32; 2] = [74014, 74246];

#[test]
fn the_b6_fail_content_mains_report_no_fail_kind() {
    let Some(data) = real_pack() else {
        return;
    };

    let found = shape(data.quest());

    let fail_kinds = [ShapeKind::FailPastRowless, ShapeKind::FailOnCoAccepted];
    let fails: Vec<&ShapeFinding> = found
        .iter()
        .filter(|finding| B6_FAIL_CONTENT_MAINS.contains(&finding.main.0))
        .filter(|finding| fail_kinds.contains(&finding.kind))
        .collect();
    assert!(fails.is_empty(), "{fails:#?}");
}

/// Forced play loops on their rollback execs, as 7011's does.
const B6_ROLLBACK_LOOP_MAINS: [u32; 6] = [75136, 75180, 75285, 76096, 76098, 79062];

/// Forcing steps never ends these: another main's var, rowless entrances or no `finishParent`.
const B6_UNFORCEABLE_MAINS: [u32; 6] = [73524, 75016, 75179, 76082, 77104, 77242];

/// WQ mains 804 to 74014 whose `Inferred` rows apply rules R1 to R4.
const B6_1_MAINS: [u32; 24] = [
    804, 70069, 70100, 70120, 70536, 70538, 70672, 70809, 70828, 71100, 71103, 71163, 71525, 71526,
    71527, 71528, 71529, 73322, 73330, 73335, 73342, 73343, 73524, 74005,
];

#[test]
fn the_b6_1_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let left = derived_findings_in(&data, &B6_1_MAINS);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b6_1_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let mains = B6_1_MAINS.map(MainQuestId).into_iter();
    let played = mains.filter(b6_forceable);

    let open = left_open_after_forced_play(&data, played);
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// WQ mains 74025 to 74716 whose `Inferred` rows apply rules R1 to R4.
const B6_2_MAINS: [u32; 28] = [
    74025, 74034, 74040, 74042, 74045, 74051, 74053, 74056, 74060, 74072, 74077, 74078, 74083,
    74099, 74105, 74112, 74113, 74141, 74148, 74156, 74157, 74184, 74187, 74189, 74222, 74223,
    74227, 74672,
];

#[test]
fn the_b6_2_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let left = derived_findings_in(&data, &B6_2_MAINS);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b6_2_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let mains = B6_2_MAINS.map(MainQuestId).into_iter();
    let played = mains.filter(b6_forceable);

    let open = left_open_after_forced_play(&data, played);
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// WQ mains 74800 to 75246 whose `Inferred` rows apply rules R1 to R4.
const B6_3_MAINS: [u32; 28] = [
    74800, 75014, 75016, 75018, 75021, 75025, 75029, 75032, 75033, 75048, 75064, 75069, 75095,
    75097, 75098, 75106, 75107, 75130, 75132, 75136, 75177, 75178, 75179, 75180, 75209, 75230,
    75240, 75246,
];

#[test]
fn the_b6_3_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let left = derived_findings_in(&data, &B6_3_MAINS);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b6_3_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let mains = B6_3_MAINS.map(MainQuestId).into_iter();
    let played = mains.filter(b6_forceable);

    let open = left_open_after_forced_play(&data, played);
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// WQ mains 75247 to 76653 whose `Inferred` rows apply rules R1 to R4.
const B6_4_MAINS: [u32; 21] = [
    75251, 75260, 75267, 75271, 75285, 75953, 76026, 76027, 76052, 76082, 76085, 76090, 76094,
    76095, 76096, 76098, 76099, 76100, 76125, 76142, 76147,
];

#[test]
fn the_b6_4_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let left = derived_findings_in(&data, &B6_4_MAINS);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b6_4_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let mains = B6_4_MAINS.map(MainQuestId).into_iter();
    let played = mains.filter(b6_forceable);

    let open = left_open_after_forced_play(&data, played);
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// WQ mains 76656 to 79065 whose `Inferred` rows apply rules R1 to R4.
const B6_5_MAINS: [u32; 29] = [
    76673, 76675, 76678, 76679, 77102, 77104, 77112, 77116, 77126, 77129, 77142, 77170, 77195,
    77202, 77210, 77212, 77233, 77240, 77242, 77656, 79041, 79044, 79045, 79050, 79056, 79060,
    79061, 79062, 79064,
];

#[test]
fn the_b6_5_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let left = derived_findings_in(&data, &B6_5_MAINS);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b6_5_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let mains = B6_5_MAINS.map(MainQuestId).into_iter();
    let played = mains.filter(b6_forceable);

    let open = left_open_after_forced_play(&data, played);
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// Main 24021's first step: talk 2402102 or 2402103 finishes it, by its quest var 0.
const BACK_PAIN_STEP: QuestId = QuestId(2402101);
const BACK_PAIN_FIRST_BRANCH: TalkId = TalkId(2402102);

/// Finish lists: quest var, global var past a first meeting, gender, an old `Official` row.
const B7_FINISH_STEPS: [QuestId; 4] = [
    BACK_PAIN_STEP,
    QuestId(2103604),
    QuestId(602012),
    QuestId(2002901),
];
/// A B7 fail list: each of three answer talks fails the steps it does not finish.
const B7_FAIL_STEP: QuestId = QuestId(7605205);

#[test]
fn the_b7_branch_talk_lists_read_logic_or() {
    let Some(data) = real_pack() else {
        return;
    };

    let subs = &data.quest().subs;
    for step in B7_FINISH_STEPS {
        let comb = subs.get(step).map(|sub| sub.finish_cond_comb);
        assert_eq!(comb, Some(LogicType::Or), "{step}");
    }

    let comb = subs.get(B7_FAIL_STEP).map(|sub| sub.fail_cond_comb);
    assert_eq!(comb, Some(LogicType::Or));
}

#[test]
fn talk_2402102_alone_finishes_a_forced_2402101() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();

    force_accept(&mut world, player, BACK_PAIN_STEP, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    on_talk(&mut world, player, NPC, BACK_PAIN_FIRST_BRANCH).unwrap();
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    let state = book.quest(BACK_PAIN_STEP).map(|quest| quest.state);
    assert_eq!(state, Some(QuestState::Finished));
}

/// The first step of the third piece of intel, behind one of two talks.
const INTEL_STEP: QuestId = QuestId(7604401);
/// Begins only before 7603704 is finished, `INTEL_LATE_TALK` only after.
const INTEL_EARLY_TALK: TalkId = TalkId(7604401);
const INTEL_LATE_TALK: TalkId = TalkId(7604403);

#[test]
fn either_talk_alone_finishes_a_forced_7604401() {
    let Some(data) = real_pack() else {
        return;
    };
    let row = data.quest().subs.get(INTEL_STEP);
    if row.is_none_or(|row| row.accept.is_none()) {
        eprintln!("skipped: the pack has no accept row for {INTEL_STEP}");
        return;
    }

    for talk in [INTEL_EARLY_TALK, INTEL_LATE_TALK] {
        let (registry, mut world, mut react) = server(data.clone());
        let player = registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();

        force_accept(&mut world, player, INTEL_STEP, Gate::Skip).unwrap();
        settled(&mut world, &registry, &mut react);
        on_talk(&mut world, player, NPC, talk).unwrap();
        settled(&mut world, &registry, &mut react);

        let book = world.get::<QuestBook>(player).unwrap();
        let state = book.quest(INTEL_STEP).map(|quest| quest.state);
        assert_eq!(state, Some(QuestState::Finished), "talk {talk}");
    }
}

/// Steps finishing on the talks one dialog branches into, `LOGIC_OR` by assumption.
const B8_STEPS: [u32; 49] = [
    401203, 500018, 502105, 600301, 1102706, 1402001, 1501204, 1503210, 1918215, 1918216, 1918217,
    1918218, 1918219, 2401104, 2401401, 2401801, 2401809, 2401810, 2501903, 2502501, 4021812,
    7010010, 7010011, 7110004, 7110208, 7110217, 7323521, 7400112, 7400119, 7404003, 7404011,
    7405379, 7407232, 7413404, 7418306, 7422302, 7501813, 7510711, 7516502, 7516504, 7526502,
    7526503, 7600104, 7601415, 7602306, 7602309, 7603802, 7710404, 7904114,
];

#[test]
fn no_step_with_an_accept_row_reads_and_over_one_dialog_s_branches() {
    let Some(data) = real_pack() else {
        return;
    };

    let found = shape(data.quest());

    let left: Vec<&ShapeFinding> = found
        .iter()
        .filter(|finding| finding.kind == ShapeKind::DialogBranchAnd)
        .collect();
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b8_step_finishes_on_the_last_talk_of_its_dialog_branch_list_alone() {
    let Some(data) = real_pack() else {
        return;
    };

    let mut open = Vec::new();
    for step in B8_STEPS.map(QuestId) {
        let sub = data.quest().subs.get(step).unwrap();
        let last = sub.finish_cond.last().unwrap();
        let talk = TalkId(u32::try_from(last.params[0]).unwrap());

        if !finished_by_talk(&data, step, talk) {
            open.push(step);
        }
    }

    assert!(open.is_empty(), "steps left open: {open:?}");
}

/// Talks that clash only under an `ETCOR` begin comb or over several vars.
const B7_WIDENED_STEPS: [u32; 13] = [
    1600406, 2400802, 2400806, 2400807, 2400811, 2400812, 2400816, 2400901, 7402506, 7402507,
    7608502, 7609308, 7609309,
];

#[test]
fn no_step_with_an_accept_row_reads_and_over_talks_no_var_state_begins_together() {
    let Some(data) = real_pack() else {
        return;
    };

    let found = shape(data.quest());

    let left: Vec<&ShapeFinding> = found
        .iter()
        .filter(|finding| finding.kind == ShapeKind::VarBranchAnd)
        .collect();
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_widened_b7_step_finishes_on_the_last_talk_of_its_list_alone() {
    let Some(data) = real_pack() else {
        return;
    };

    let mut open = Vec::new();
    for step in B7_WIDENED_STEPS.map(QuestId) {
        let sub = data.quest().subs.get(step).unwrap();
        let last = sub.finish_cond.last().unwrap();
        let talk = TalkId(u32::try_from(last.params[0]).unwrap());

        if !finished_by_talk(&data, step, talk) {
            open.push(step);
        }
    }

    assert!(open.is_empty(), "steps left open: {open:?}");
}

/// Mains whose finding step has several anchors the rows chain, co-accepted (R7).
const B9_MAINS: [u32; 25] = [
    6000, 6015, 13031, 14045, 15000, 15024, 24009, 24010, 24012, 40132, 40190, 74008, 74010, 74044,
    74195, 75010, 75017, 75111, 75212, 75213, 75233, 75247, 76003, 76059, 77209,
];

#[test]
fn the_b9_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let left = derived_findings_in(&data, &B9_MAINS);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b9_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let open = left_open_after_forced_play(&data, B9_MAINS.map(MainQuestId).into_iter());
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// Mains whose anchor has no row, their steps waiting on it live (R8, and 77128 R7 too).
const B10_MAINS: [u32; 18] = [
    4005, 11035, 13032, 15032, 16801, 71107, 71111, 71115, 71134, 73337, 74091, 74098, 75009,
    75103, 76031, 76131, 77128, 79065,
];

/// Main 74091's entrance, which has no accept row.
const ROWLESS_ANCHOR: QuestId = QuestId(7409101);

/// Fails once 7409101 finishes, so it has to be live alongside it.
const LIVE_WITH_ROWLESS_ANCHOR: QuestId = QuestId(7409112);

#[test]
fn the_b10_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let left = derived_findings_in(&data, &B10_MAINS);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b10_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let open = left_open_after_forced_play(&data, B10_MAINS.map(MainQuestId).into_iter());
    assert!(open.is_empty(), "mains left open: {open:?}");
}

#[test]
fn a_forced_rowless_anchor_accepts_the_step_waiting_on_it_live() {
    let Some(data) = real_pack() else {
        return;
    };

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(
        &mut world,
        player,
        PlayerProp::PlayerLevel,
        ANY_CHAPTER_LEVEL,
    );

    force_accept(&mut world, player, ROWLESS_ANCHOR, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    let state = book
        .quest(LIVE_WITH_ROWLESS_ANCHOR)
        .map(|quest| quest.state);
    assert_eq!(state, Some(QuestState::Unfinished));
}

/// Mains whose rows co-accept a `subIdSet` (R10) or a late counter producer (R11).
const B13_MAINS: [u32; 9] = [6011, 24007, 70067, 74026, 74081, 74121, 74149, 74153, 74164];

#[test]
fn the_b13_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let left = derived_findings_in(&data, &B13_MAINS);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_b13_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let open = left_open_after_forced_play(&data, B13_MAINS.map(MainQuestId).into_iter());
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// Non-blocking mains R7 or R8 settles now that B11 gave their anchors rows.
const B14_ANCHOR_MAINS: [u32; 13] = [
    40113, 75001, 75086, 75262, 75268, 75270, 76029, 76038, 76093, 76197, 77014, 77159, 77208,
];

/// Mains whose split `subIdSet` sets R10 co-accepts, bar 6035 and 7011, which go one by one.
const B14_SUB_ID_SET_MAINS: [u32; 118] = [
    4004, 4006, 4007, 4008, 4018, 4019, 4024, 5001, 5010, 5014, 5033, 6016, 6018, 6020, 7005, 7007,
    7019, 11028, 13037, 14005, 14006, 14007, 14009, 14021, 14022, 14027, 14028, 14037, 14038,
    14046, 15009, 15010, 15020, 15022, 15043, 16009, 19078, 19096, 19182, 19185, 24003, 24004,
    24006, 24014, 24021, 25035, 40100, 40108, 40113, 40123, 40129, 40133, 40135, 40139, 40140,
    40158, 40162, 40163, 40191, 40203, 40211, 40219, 40230, 40236, 40238, 40240, 40245, 40247,
    70120, 70828, 71100, 71103, 71106, 71110, 71114, 71115, 73312, 73315, 73329, 73334, 74002,
    74003, 74005, 74006, 74011, 74040, 74053, 74077, 74085, 74091, 74113, 74116, 74217, 75132,
    75136, 75158, 75230, 75252, 76000, 76005, 76016, 76076, 76089, 76090, 76096, 76098, 76099,
    76100, 77107, 77129, 77148, 77210, 77233, 77650, 79041, 79044, 79062, 79081,
];

/// Forced play never ends these: 5001's set waits on main 5000, 76038 starts over every day.
const B14_UNFORCEABLE_MAINS: [u32; 6] = [5001, 7011, 75158, 76038, 76089, 77208];

#[test]
fn the_b14_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let mains: Vec<u32> = B14_ANCHOR_MAINS
        .into_iter()
        .chain(B14_SUB_ID_SET_MAINS)
        .collect();
    let left = derived_findings_in(&data, &mains);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn no_b14_sub_id_set_main_keeps_a_serialized_sub_id_set() {
    let Some(data) = real_pack() else {
        return;
    };

    let split: Vec<ShapeFinding> = shape(data.quest())
        .into_iter()
        .filter(|finding| B14_SUB_ID_SET_MAINS.contains(&finding.main.0))
        .filter(|finding| finding.kind == ShapeKind::SerializedSubIdSet)
        .collect();
    assert!(split.is_empty(), "{split:#?}");
}

#[test]
fn each_b14_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps() {
    let Some(data) = real_pack() else {
        return;
    };

    let mains = B14_ANCHOR_MAINS.into_iter().chain(B14_SUB_ID_SET_MAINS);
    let forceable = mains.filter(|main| !B14_UNFORCEABLE_MAINS.contains(main));
    let played = forceable.map(MainQuestId).filter(b6_forceable);
    let open = left_open_after_forced_play(&data, played);
    assert!(open.is_empty(), "mains left open: {open:?}");
}

/// Mains whose derived findings the quest accept rows clear.
const C2_MAINS: [u32; 5] = [601, 5024, 6026, 75511, 75935];

/// Mains that had a step with no row and now have a row on every step.
const C2_FILLED_MAINS: [u32; 213] = [
    605, 607, 608, 3033, 3038, 5018, 5019, 5020, 5027, 5030, 5035, 5036, 6026, 6029, 6032, 7023,
    7038, 7041, 7043, 10014, 12047, 14014, 14018, 15000, 15005, 15012, 15018, 15024, 15041, 16000,
    70045, 70062, 70073, 70081, 70100, 70119, 70672, 70673, 70676, 70681, 70684, 70689, 71100,
    71127, 71135, 71137, 71139, 73252, 73310, 73311, 73312, 73315, 73316, 73329, 73333, 73334,
    73335, 73338, 73339, 73341, 73342, 73343, 73344, 73346, 74002, 74026, 74048, 74055, 74056,
    74061, 74064, 74069, 74076, 74077, 74079, 74087, 74088, 74101, 74108, 74132, 74133, 74136,
    74139, 74140, 74146, 74162, 74172, 74181, 74183, 74186, 74187, 74188, 74194, 74202, 74203,
    74206, 74209, 74210, 74222, 74226, 74229, 74230, 74243, 74668, 75002, 75004, 75008, 75011,
    75023, 75042, 75078, 75080, 75081, 75096, 75123, 75146, 75181, 75190, 75191, 75192, 75198,
    75217, 75220, 75246, 75280, 75650, 75935, 76013, 76015, 76033, 76039, 76052, 76062, 76063,
    76065, 76082, 76096, 76100, 76101, 76112, 76124, 76131, 76143, 76149, 76150, 76152, 76155,
    76156, 76160, 76161, 76162, 76165, 76166, 76169, 76174, 76181, 76206, 76208, 76210, 76212,
    76213, 76214, 76228, 76651, 76652, 76662, 76663, 76664, 76666, 76672, 76677, 76682, 77015,
    77107, 77114, 77121, 77127, 77130, 77132, 77141, 77143, 77148, 77151, 77160, 77161, 77162,
    77163, 77195, 77211, 77216, 77221, 77226, 77227, 77250, 77258, 77273, 77274, 77275, 77276,
    77277, 77283, 77296, 77297, 77298, 77299, 77322, 77323, 77324, 77677, 77680, 77687, 77697,
    77906,
];

/// Forced play left these open before C2 too, but 74048 and 77161: another main starts their steps.
const C2_UNFORCEABLE_MAINS: [u32; 20] = [
    7038, 7043, 70081, 71139, 74048, 74101, 74108, 75198, 75220, 76082, 76096, 76101, 76155, 76228,
    77121, 77160, 77161, 77226, 77227, 77680,
];

#[test]
fn the_c2_mains_keep_no_derived_finding() {
    let Some(data) = real_pack() else {
        return;
    };

    let left = derived_findings_in(&data, &C2_MAINS);
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn each_c2_filled_main_ends_on_its_own_rows_when_its_steps_finish_in_data_order() {
    let Some(data) = real_pack() else {
        return;
    };

    let open: Vec<u32> = C2_FILLED_MAINS
        .into_iter()
        .filter(|main| !C2_UNFORCEABLE_MAINS.contains(main))
        .filter(|&main| !forced_play_ends(&data, MainQuestId(main), &[]))
        .collect();
    assert!(open.is_empty(), "mains left open: {open:?}");
}

#[test]
fn every_step_of_a_c2_filled_main_has_an_accept_row() {
    let Some(data) = real_pack() else {
        return;
    };

    let quests = data.quest();

    let rowless: Vec<QuestId> = C2_FILLED_MAINS
        .into_iter()
        .flat_map(|main| quests.subs_of(MainQuestId(main)).iter().copied())
        .filter(|&step| quests.subs.get(step).unwrap().accept.is_none())
        .collect();
    assert!(rowless.is_empty(), "steps with no row: {rowless:?}");
}

/// `step`, forced past every chapter's level, finishes on `talk` alone, or ends its main with it.
fn finished_by_talk(data: &Arc<ResourcePack>, step: QuestId, talk: TalkId) -> bool {
    let (registry, mut world, mut react) = server(data.clone());
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    set_prop(
        &mut world,
        player,
        PlayerProp::PlayerLevel,
        ANY_CHAPTER_LEVEL,
    );

    force_accept(&mut world, player, step, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    on_talk(&mut world, player, NPC, talk).unwrap();
    settled(&mut world, &registry, &mut react);

    let main = data.quest().subs.get(step).unwrap().main;
    let Some(book) = world.get::<QuestBook>(player) else {
        return false;
    };

    let finished = book
        .quest(step)
        .is_some_and(|quest| quest.state == QuestState::Finished);

    finished || parent_state(&world, player, main) == Some(ParentQuestState::Finished)
}

fn b6_forceable(main: &MainQuestId) -> bool {
    !B6_ROLLBACK_LOOP_MAINS.contains(&main.0) && !B6_UNFORCEABLE_MAINS.contains(&main.0)
}

/// Play starts these at another moment than the derived rules would, and their mains end.
const RECORDED_STARTS: [u32; 4] = [1400610, 1501104, 1504401, 7609930];

/// Derived shape findings left in `mains`.
fn derived_findings_in(data: &ResourcePack, mains: &[u32]) -> Vec<ShapeFinding> {
    let found = shape(data.quest());

    found
        .into_iter()
        .filter(|finding| mains.contains(&finding.main.0))
        .filter(|finding| !RECORDED_STARTS.contains(&finding.quest.0))
        .filter(|finding| finding.kind.strength() == Strength::Derived)
        .collect()
}

/// Mains left open when each live step is forced in data order, after setting a commission's task.
fn left_open_after_forced_play(
    data: &Arc<ResourcePack>,
    mains: impl Iterator<Item = MainQuestId>,
) -> Vec<MainQuestId> {
    mains
        .filter(|&main| {
            let rowless: Vec<QuestId> = data
                .quest()
                .subs_of(main)
                .iter()
                .copied()
                .filter(|&step| data.quest().subs.get(step).unwrap().accept.is_none())
                .collect();

            !forced_play_ends(data, main, &rowless)
        })
        .collect()
}

/// Should `step` be started for the test, as each quest it waits on belongs to another main?
fn waits_on_other_mains(data: &ResourcePack, step: QuestId, steps: &[QuestId]) -> bool {
    let state_equal = TypeName::Known(QuestCondType::StateEqual);
    let accept = data.quest().subs.get(step).unwrap().accept.as_ref();
    let waits: Vec<_> = accept
        .iter()
        .flat_map(|accept| &accept.conds)
        .filter(|cond| cond.kind == state_equal)
        .collect();

    let own = |id: i64| steps.iter().any(|step| i64::from(step.0) == id);
    !waits.is_empty() && !waits.iter().any(|cond| own(cond.params[0]))
}

/// Forces each live step of `main` in data order, and each no step of it starts once nothing is live.
fn forced_play_ends(data: &Arc<ResourcePack>, main: MainQuestId, rowless: &[QuestId]) -> bool {
    let steps = data.quest().subs_of(main).to_vec();
    let foreign = steps.iter().copied();
    let foreign = foreign.filter(|&step| waits_on_other_mains(data, step, &steps));
    let unled: Vec<QuestId> = rowless.iter().copied().chain(foreign).collect();
    let (registry, mut world, mut react) = server(data.clone());
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    // Some steps are made for one Traveler only.
    set_born_data(&mut world, player, AETHER, "Aether").unwrap();
    set_prop(
        &mut world,
        player,
        PlayerProp::PlayerLevel,
        ANY_CHAPTER_LEVEL,
    );

    if let Some(task) = commission_task(data, main) {
        set_by_gm(&mut world, player, &[task]).unwrap();
        settled(&mut world, &registry, &mut react);
    }

    let book = world.get::<QuestBook>(player);
    if book.is_none_or(|book| book.quest(steps[0]).is_none()) {
        force_accept(&mut world, player, steps[0], Gate::Skip).unwrap();
    }

    settled(&mut world, &registry, &mut react);
    for _ in 0..steps.len() * 2 {
        if parent_state(&world, player, main) == Some(ParentQuestState::Finished) {
            break;
        }

        if let Some(step) = first_live(&world, player, &steps) {
            force_finish(&mut world, player, step).unwrap();
        } else if let Some(step) = first_unstarted(&world, player, &unled) {
            force_accept(&mut world, player, step, Gate::Skip).unwrap();
        } else {
            break;
        }

        settled(&mut world, &registry, &mut react);
    }

    parent_state(&world, player, main) == Some(ParentQuestState::Finished)
}

/// The daily task whose quest is a step of `main`.
///
/// Its rows wait on that task's start.
fn commission_task(data: &ResourcePack, main: MainQuestId) -> Option<u32> {
    let quest = data.quest();
    let task = quest.daily.tasks.iter().find(|task| {
        quest
            .subs
            .get(task.quest_id)
            .is_some_and(|step| step.main == main)
    });

    task.map(|task| task.id)
}

fn parent_state(world: &World, player: Entity, main: MainQuestId) -> Option<ParentQuestState> {
    let book = world.get::<QuestBook>(player)?;

    book.parent(main).map(|parent| parent.state)
}

/// A step with no accept row (the placeholders) the player never took.
///
/// Forced like an entrance.
fn first_unstarted(world: &World, player: Entity, steps: &[QuestId]) -> Option<QuestId> {
    let book = world.get::<QuestBook>(player)?;

    steps
        .iter()
        .find(|&&step| book.quest(step).is_none())
        .copied()
}

fn first_live(world: &World, player: Entity, steps: &[QuestId]) -> Option<QuestId> {
    let book = world.get::<QuestBook>(player)?;
    let live = |step: &&QuestId| {
        book.quest(**step)
            .is_some_and(|quest| quest.state == QuestState::Unfinished)
    };

    steps.iter().find(live).copied()
}

#[test]
fn the_lv4_chest_70211121_reads_precious() {
    let Some(data) = real_pack_with(&[Area::Gadget]) else {
        return;
    };

    let tier = |id| chest_tier(&data, GadgetId(id));

    assert_eq!(tier(70211121), ChestTier::Precious);
    assert_eq!(tier(70210031), ChestTier::Exquisite);
    assert_eq!(tier(70211131), ChestTier::Luxurious);
}

/// Official or seeded rows, the only ones a fresh account's steps may rest on.
const FRESH_SOURCES: [OverlaySource; 3] = [
    OverlaySource::Official,
    OverlaySource::Extracted,
    OverlaySource::FanSeed,
];

#[test]
fn a_fresh_account_holds_only_official_or_seeded_steps_through_three_game_days() {
    let Some(data) = real_pack() else {
        return;
    };

    let quests = data.clone();
    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    registry.run_player_hooks(&mut world, PlayerPhase::FirstLogin, player);
    registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
    settled(&mut world, &registry, &mut react);
    set_born_data(&mut world, player, AETHER, "Aether").unwrap();
    settled(&mut world, &registry, &mut react);

    for hour in 0..72 {
        let minutes = hour * 60;
        trigger(&mut world, player, QuestTrigger::GameTime { minutes });
        settled(&mut world, &registry, &mut react);
    }

    let book = world.get::<QuestBook>(player).unwrap();
    let source = |quest: QuestId| {
        let sub = quests.quest().subs.get(quest)?;
        sub.accept.as_ref().map(|accept| accept.source)
    };
    let early: Vec<(QuestId, Option<OverlaySource>)> = book
        .quests()
        .map(|quest| (quest.id, source(quest.id)))
        .filter(|(_, source)| !source.is_some_and(|source| FRESH_SOURCES.contains(&source)))
        .collect();

    assert!(early.is_empty(), "{early:?}");
}

/// Every quest a login leaves in the book of an account that finished `mains`.
fn quests_after_login(data: &Arc<ResourcePack>, mains: &[MainQuestId]) -> Vec<QuestId> {
    let finished = QuestState::Finished.code();
    let parents = mains.iter().map(|&main| {
        let steps = data.quest().subs_of(main).iter();
        ParentQuestBin {
            main_id: main.0,
            state: ParentQuestState::Finished.code(),
            children: steps.map(|step| (step.0, finished)).collect(),
            total_finish_count: 1,
            ..ParentQuestBin::default()
        }
    });
    let bin = QuestCompBin {
        parents: parents.collect(),
        ..QuestCompBin::default()
    };
    let mut bytes = Vec::new();
    bin.encode(&mut bytes);

    let blob = StoredBlob { schema: QUEST_BOOK.schema, data: bytes.into() };
    let envelope = SaveEnvelope {
        components: [(QUEST_BOOK.tag.to_owned(), blob)].into(),
    };

    let (registry, mut world, mut react) = server(data.clone());
    let player = registry
        .restore_player(&mut world, UID, &envelope, WorldRole::Owner)
        .unwrap();
    if !mains.is_empty() {
        set_prop(
            &mut world,
            player,
            PlayerProp::PlayerLevel,
            ANY_CHAPTER_LEVEL,
        );
    }

    registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
    settled(&mut world, &registry, &mut react);

    let book = world.get::<QuestBook>(player).unwrap();
    book.quests().map(|quest| quest.id).collect()
}

/// Nobody can finish its step 99902, so whatever waits on that never runs.
const NEVER_MAIN: MainQuestId = MainQuestId(999);

#[test]
fn a_main_with_gaps_starts_at_login_only_where_the_account_meets_a_cond_of_its_own() {
    let Some(data) = real_pack() else {
        return;
    };

    let report = report(&data, &["player-quest"]);
    let ids = |mains: &[(MainQuestId, Vec<BlockReason>)]| -> BTreeSet<MainQuestId> {
        mains.iter().map(|(main, _)| *main).collect()
    };
    let (incomplete, blocked) = (ids(&report.incomplete), ids(&report.blocked));
    let mains = data.quest().mains.iter().map(|row| row.id);
    let finishable: Vec<MainQuestId> = mains
        .filter(|main| !incomplete.contains(main) && !blocked.contains(main))
        .filter(|main| *main != NEVER_MAIN)
        .collect();

    for finished in [Vec::new(), finishable] {
        let steps = quests_after_login(&data, &finished);
        let rows = steps
            .iter()
            .filter_map(|step| data.quest().subs.get(*step))
            .filter(|row| incomplete.contains(&row.main));
        for row in rows.filter(|row| row.show_type != QuestShowType::Hidden) {
            let accept = row
                .accept
                .as_ref()
                .expect("a login accepts only steps with a row");
            assert!(!accept.conds.is_empty(), "{} starts for everyone", row.id);
        }
    }
}

/// The steps of 7012 fought with the gun, in the order they follow each other.
const SHOOTER_STEPS: [u32; 27] = [
    701229, 701230, 701243, 701222, 701231, 701232, 701233, 701234, 701226, 701247, 701223, 701255,
    701235, 701236, 701245, 701237, 701248, 701249, 701242, 701238, 701244, 701239, 701246, 701227,
    701228, 701216, 701217,
];
/// Its finish exec gives the shooter.
const BEFORE_THE_GUN: QuestId = QuestId(701215);
const AFTER_THE_GUN: QuestId = QuestId(701218);
const SHOOTER: AvatarId = AvatarId(10000134);

fn fielded(world: &World, player: Entity) -> Vec<AvatarId> {
    let team = world.get::<ActiveTeam>(player).unwrap();
    let avatars = team.avatars.iter();
    avatars
        .map(|avatar| world.get::<Avatar>(*avatar).unwrap().avatar_id)
        .collect()
}

#[test]
fn main_7012_is_fought_as_the_shooter_until_701217_ends() {
    let Some(data) = real_pack() else {
        return;
    };
    if data.weapon().tps_weapons.is_empty() {
        eprintln!("skipped: the pack has no shooter");
        return;
    }

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    world.insert_resource(WorldReads {
        cur_dungeon: |_, _| Some(DungeonId(2222)),
        ..WorldReads::default()
    });
    set_born_data(&mut world, player, AETHER, "Aether").unwrap();
    set_prop(&mut world, player, PlayerProp::PlayerLevel, 60);

    force_accept(&mut world, player, BEFORE_THE_GUN, Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    assert!(!fielded(&world, player).contains(&SHOOTER));
    force_finish(&mut world, player, BEFORE_THE_GUN).unwrap();
    settled(&mut world, &registry, &mut react);

    for step in SHOOTER_STEPS.map(QuestId) {
        assert_eq!(
            state(&world, player, step),
            QuestState::Unfinished,
            "{step}"
        );
        assert_eq!(fielded(&world, player), [SHOOTER], "{step}");

        force_finish(&mut world, player, step).unwrap();
        settled(&mut world, &registry, &mut react);
    }

    let after = state(&world, player, AFTER_THE_GUN);
    assert_eq!(after, QuestState::Unfinished);
    assert_eq!(fielded(&world, player), [AETHER]);
}

/// Where the player of the test below stands, in scene 3.
#[derive(Resource, Clone, Copy)]
struct StandsAt(Vec3);

/// The center of the place a step's row fields the shooter in.
fn shooter_place(row: &SubQuestRow) -> Option<Vec3> {
    let mut execs = row.accept.as_ref()?.begin_exec.iter();
    let lock = execs.find(|exec| {
        exec.kind.known() == Some(QuestExecType::LockMirrorAvatarTeam)
            && exec.params.first().is_some_and(|list| &**list == "shooter")
    })?;

    Some(point(&lock.params[4]))
}

/// The first three of the numbers in `"x,y,z"`.
fn point(raw: &str) -> Vec3 {
    let numbers = raw.split(',').map(|number| number.parse().unwrap());
    let numbers: Vec<f32> = numbers.collect();
    Vec3::new(numbers[0], numbers[1], numbers[2])
}

/// The center of the range that fails the step outside it, from `"[3_16066:x,y,z]"`.
fn leave_range(row: &SubQuestRow) -> Option<Vec3> {
    let mut fails = row.fail_cond.iter();
    let leave = fails.find(|cond| cond.kind.known() == Some(QuestContentType::LeaveSceneRange))?;
    let (_, place) = leave.param_str.trim_end_matches(']').split_once(':')?;

    Some(point(place))
}

#[test]
fn every_step_with_a_shooter_place_fields_the_shooter_there_and_nowhere_else() {
    let Some(data) = real_pack() else {
        return;
    };
    let steps: Vec<(QuestId, Vec3)> = data
        .quest()
        .subs
        .iter()
        .filter_map(|row| {
            let place = shooter_place(row)?;
            Some((row.id, leave_range(row).unwrap_or(place)))
        })
        .collect();
    if steps.is_empty() {
        eprintln!("skipped: the pack has no shooter place");
        return;
    }

    let (registry, mut world, mut react) = server(data);
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    let far = StandsAt(Vec3::ZERO);
    world.insert_resource(far);
    world.insert_resource(WorldReads {
        location: |world, _| Some((SceneId(3), world.resource::<StandsAt>().0)),
        ..WorldReads::default()
    });
    set_born_data(&mut world, player, AETHER, "Aether").unwrap();
    set_prop(&mut world, player, PlayerProp::PlayerLevel, 60);
    settled(&mut world, &registry, &mut react);

    for (step, place) in steps {
        world.insert_resource(StandsAt(place));
        force_accept(&mut world, player, step, Gate::Skip).unwrap();
        settled(&mut world, &registry, &mut react);
        let now = state(&world, player, step);
        assert_eq!(now, QuestState::Unfinished, "{step}");
        assert_eq!(fielded(&world, player), [SHOOTER], "{step}");

        world.insert_resource(far);
        let crossed = QuestTrigger::CrossShooterPlace { quest: step };
        trigger(&mut world, player, crossed);
        settled(&mut world, &registry, &mut react);
        assert!(!fielded(&world, player).contains(&SHOOTER), "{step}");
    }
}
