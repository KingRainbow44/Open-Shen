use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic::level::add_exp;
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::basic::props::{PlayerProp, level, prop};
use open_shen_player_core::basic::{set_born_data, set_prop};
use open_shen_player_core::item::{ActionReason, grant};
use open_shen_player_quest::personal_line::unlock;
use open_shen_player_quest::proto::{ParentQuestBin, QuestCompBin};
use open_shen_player_quest::state::{ParentQuestState, QuestBook, QuestState};
use open_shen_player_quest::talk::on_talk;
use open_shen_player_quest::{
    Gate, PLUGIN, QUEST_BOOK, Startability, force_accept, force_finish, startability,
};
use open_shen_proto::game::ActionReasonType;
use open_shen_protobuf::Message;
use open_shen_resources::{
    Area, OverlaySource, QuestCondType, ResourcePack, ResourcesConfig, TypeName,
};
use open_shen_types::{
    AvatarId, EntityId, ItemCount, ItemId, MainQuestId, QuestId, TalkId, Uid, UnixMillis,
};

const UID: Uid = Uid(10001);
const AETHER: AvatarId = AvatarId(10000005);
const STATUE: EntityId = EntityId::from_raw(0x1000_0001);
const NPC: EntityId = EntityId::from_raw(0x1000_0002);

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

    let found = startability(data.quest(), BARGAIN_MAIN, &[]);

    assert_eq!(found, Startability::Startable);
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

    let found = startability(data.quest(), STATUES, &[]);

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

#[test]
fn every_ascension_waits_only_on_its_adventure_rank() {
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
        assert_eq!(
            startability(data.quest(), main, &[]),
            Startability::Startable
        );
        let entrance = data.quest().subs_of(main)[0];
        let sub = data.quest().subs.get(entrance).unwrap();
        let accept = sub.accept.as_ref().unwrap();
        assert_eq!(accept.source, OverlaySource::Curated, "step {entrance}");
        let [cond] = &accept.conds[..] else {
            panic!("step {entrance}: {:?}", accept.conds);
        };
        assert_eq!(
            cond.kind,
            TypeName::Known(QuestCondType::PlayerLevelEqualGreater)
        );
        assert_eq!(cond.params, [level], "step {entrance}");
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

/// Chapter 1003's `needPlayerLevel`; below it 398's steps stay `Unstarted`.
const WIND_CHAPTER_LEVEL: i64 = 18;

#[test]
fn quest_398_s_counters_finish_once_its_three_talk_steps_have() {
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

    force_accept(&mut world, player, QuestId(39801), Gate::Skip).unwrap();
    settled(&mut world, &registry, &mut react);
    for step in [QuestId(39801)].into_iter().chain(WIND_TALKS) {
        force_finish(&mut world, player, step).unwrap();
        settled(&mut world, &registry, &mut react);
    }

    let book = world.get::<QuestBook>(player).unwrap();
    let state = |quest| book.quest(QuestId(quest)).map(|quest| quest.state);
    assert_eq!(state(39805), Some(QuestState::Finished));
    assert_eq!(state(39806), Some(QuestState::Finished));
    assert_eq!(state(39807), Some(QuestState::Unfinished));
}

/// Main 356, Act I's glider main; official 3.4 sets the glider flag only in its step 35604.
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
    let shared = [SharedTalk {
        plot_step: QuestId(101404),
        talk: TalkId(101404),
    }];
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
        SharedTalk {
            plot_step: QuestId(101506),
            talk: TalkId(101506),
        },
        SharedTalk {
            plot_step: QuestId(101511),
            talk: TalkId(101511),
        },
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
    let shared = [SharedTalk {
        plot_step: QuestId(200904),
        talk: TalkId(200935),
    }];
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
    let bin = QuestCompBin {
        parents: vec![act_one],
        ..QuestCompBin::default()
    };
    let mut bytes = Vec::new();
    bin.encode(&mut bytes);

    let blob = StoredBlob {
        schema: QUEST_BOOK.schema,
        data: bytes.into(),
    };

    SaveEnvelope {
        components: [(QUEST_BOOK.tag.to_owned(), blob)].into(),
    }
}

/// The 3.4 lines; 30 and later came after 3.4 and have no step waiting on their unlock yet.
const LINES_OF_3_4: std::ops::RangeInclusive<u32> = 1..=29;

#[test]
fn every_3_4_line_in_the_pack_has_a_step_waiting_on_its_unlock() {
    let Some(data) = real_pack() else {
        return;
    };

    let lines = data.quest().personal_lines.iter();
    for line in lines.filter(|row| LINES_OF_3_4.contains(&row.id)) {
        let kind = QuestCondType::PersonalLineUnlock;
        let waiting = data.quest().accept_candidates(kind, i64::from(line.id));
        assert!(!waiting.is_empty(), "line {}", line.id);
    }
}

/// Official 3.4's global var conds on a line's first step; a 7.2 finish exec sets each to 1.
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
                .any(|cond| cond.kind == var_cond && cond.params == [var, 1])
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

    let key = [ItemCount {
        item: STORY_KEY,
        count: 1,
    }];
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
