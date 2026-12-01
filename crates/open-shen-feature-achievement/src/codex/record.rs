//! Official `recordCodex` and its callers: unlocks, kill counts, weapon promote levels, backfill.

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{ItemHistory, Weapon, claim_use_op};
use open_shen_player_quest::event::ParentQuestStateChanged;
use open_shen_player_quest::state::{ParentQuestState, QuestBook};
use open_shen_player_watcher::push_tips::{PushTips, PushTipsState};
use open_shen_player_watcher::{PushTipsChanged, Step, WatcherConfig, report_with};
use open_shen_proto::game::{CodexDataUpdateNotify, CodexType as ProtoCodexType};
use open_shen_resources::{ItemUseOp, WatcherTriggerType};
use open_shen_types::{Guid, ItemId, Uid};
use tracing::{debug, warn};

use super::index::CodexIndex;
use super::state::Codex;
use super::types::{CodexInput, CodexType};
use crate::send_to;

/// Official data fix `checkAndModifyPushTipsCodex`, as `Codex::data_version`.
const FIX_PUSH_TIPS_CODEX: u32 = 208_001;

/// Whether a new unlock sends `CodexDataUpdateNotify`; the material backfill stays silent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notify {
    Send,
    Silent,
}

/// The single entry point; the seam calls it for world events, subscribers for player events.
pub fn record(world: &mut World, player: Entity, input: CodexInput) {
    let data = world.resource::<GameData>().0.clone();
    world.resource_scope(|world, index: Mut<CodexIndex>| {
        let monsters = data.monster();
        match input {
            CodexInput::MonsterKilled { monster_id } | CodexInput::FishCaught { monster_id } => {
                if let Some(codex_id) = index.animal(monsters, monster_id) {
                    count_kill(world, player, codex_id);
                }
            }
            CodexInput::AnimalNetted { monster_id } => {
                if let Some(codex_id) = index.animal(monsters, monster_id) {
                    count_capture(world, player, codex_id);
                }
                return;
            }
            CodexInput::WeaponPromoted {
                item,
                promote_level,
            } => {
                if let Some(codex_id) = index.weapon(item) {
                    raise_promote(world, player, codex_id, promote_level);
                }
                return;
            }
            _ => {}
        }

        let Some((kind, codex_id)) = index.unlock(monsters, &input) else {
            return;
        };
        let history = world.get::<ItemHistory>(player);
        let obtained = |item| history.is_some_and(|history| history.contains(item));
        if kind == CodexType::Reliquary && !index.suit_complete(codex_id, obtained) {
            return;
        }
        if unlock(world, player, kind, codex_id, Notify::Send) && kind == CodexType::Animal {
            let code = index.count_type(codex_id).code();
            let trigger = WatcherTriggerType::UnlockSpecificAnimalCodex;
            report_with(world, player, trigger, &code, same_count_type);
        }
    });
}

/// Official `recordCodex` past its validity check; true when the entry is new.
fn unlock(
    world: &mut World,
    player: Entity,
    kind: CodexType,
    codex_id: u32,
    notify: Notify,
) -> bool {
    let mut entity = world.entity_mut(player);
    let mut codex = entity.entry::<Codex>().or_default().into_mut();
    let fresh = codex
        .types
        .entry(kind)
        .or_default()
        .unlocked
        .insert(codex_id);
    if fresh && notify == Notify::Send {
        let message = CodexDataUpdateNotify {
            r#type: ProtoCodexType(kind.code() as i32),
            id: codex_id,
            ..Default::default()
        };
        send_to(world, player, message);
    }

    fresh
}

fn count_kill(world: &mut World, player: Entity, codex_id: u32) {
    let mut entity = world.entity_mut(player);
    let mut codex = entity.entry::<Codex>().or_default().into_mut();
    let killed = codex.killed.entry(codex_id).or_default();
    *killed = killed.saturating_add(1);
}

fn count_capture(world: &mut World, player: Entity, codex_id: u32) {
    let mut entity = world.entity_mut(player);
    let mut codex = entity.entry::<Codex>().or_default().into_mut();
    let captured = codex.captured.entry(codex_id).or_default();
    *captured = captured.saturating_add(1);
}

/// Official `tryUpdateWeaponMaxPromoteLevelAndNotify`: level 0 and a lower level change nothing.
fn raise_promote(world: &mut World, player: Entity, codex_id: u32, promote_level: u32) {
    let max = world
        .get::<Codex>(player)
        .map_or(0, |codex| codex.max_promote(codex_id));
    if promote_level <= max {
        return;
    }

    let mut entity = world.entity_mut(player);
    let mut codex = entity.entry::<Codex>().or_default().into_mut();
    let weapon = codex.types.entry(CodexType::Weapon).or_default();
    weapon.weapon_max_promote.insert(codex_id, promote_level);
    let message = CodexDataUpdateNotify {
        r#type: ProtoCodexType::WEAPON,
        id: codex_id,
        weapon_max_promote_level: promote_level,
        ..Default::default()
    };
    send_to(world, player, message);
}

/// Official `recordQuestCodexOnLogin` (finished at least once) and `recordMaterialCodexOnLogin`.
pub(crate) fn backfill(world: &mut World, player: Entity) {
    let index = world.resource::<CodexIndex>();
    let book = world.get::<QuestBook>(player);
    let finished = |main| {
        book.and_then(|book| book.parent(main))
            .is_some_and(|parent| parent.total_finish_count > 0)
    };
    let mut quests: Vec<u32> = index
        .main_quests()
        .filter(|&(main, _)| finished(main))
        .map(|(_, codex_id)| codex_id)
        .collect();
    let history = world.get::<ItemHistory>(player);
    let mut materials: Vec<u32> = index
        .materials()
        .filter(|&(item, _)| history.is_some_and(|history| history.contains(item)))
        .map(|(_, codex_id)| codex_id)
        .collect();
    quests.sort_unstable();
    materials.sort_unstable();

    for codex_id in quests {
        unlock(world, player, CodexType::Quest, codex_id, Notify::Send);
    }
    for codex_id in materials {
        unlock(world, player, CodexType::Material, codex_id, Notify::Silent);
    }
}

/// Official `checkVersionAndModifyPlayerData` with its one codex fix; each fix runs once.
pub(crate) fn fix_data(world: &mut World, player: Entity) {
    let version = world
        .get::<Codex>(player)
        .map_or(0, |codex| codex.data_version);
    if version >= FIX_PUSH_TIPS_CODEX {
        return;
    }

    reopen_unpaid_tutorials(world, player);
    let mut entity = world.entity_mut(player);
    entity.entry::<Codex>().or_default().into_mut().data_version = FIX_PUSH_TIPS_CODEX;
}

/// Official `checkAndModifyPushTipsCodex`: a viewed tutorial still owed its reward shows as new.
fn reopen_unpaid_tutorials(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let index = world.resource::<CodexIndex>();
    let tips = world.get::<PushTips>(player);
    let unpaid = |codex_id: &u32| {
        let Some(tip) = index.push_tip(*codex_id) else {
            return false;
        };
        let state = tips.map_or(PushTipsState::None, |tips| tips.state(tip));
        data.watcher()
            .push_tips
            .get(tip)
            .is_some_and(|row| row.reward_id != 0 && row.watcher_id != 0 && is_unfinished(state))
    };
    let reopened: Vec<u32> = world
        .get::<Codex>(player)
        .and_then(|codex| codex.types.get(&CodexType::Pushtips))
        .map(|tutorials| tutorials.viewed.iter().copied().filter(unpaid).collect())
        .unwrap_or_default();
    if reopened.is_empty() {
        return;
    }

    debug!("data fix {FIX_PUSH_TIPS_CODEX} reopened tutorials {reopened:?}");
    let mut entity = world.entity_mut(player);
    let mut codex = entity.entry::<Codex>().or_default().into_mut();
    let tutorials = codex.types.entry(CodexType::Pushtips).or_default();
    for codex_id in reopened {
        tutorials.viewed.remove(&codex_id);
    }
}

fn is_unfinished(state: PushTipsState) -> bool {
    matches!(state, PushTipsState::Start | PushTipsState::Read)
}

/// Books unlock from `ItemUsed`, so a use must not refuse the op as unbuilt.
pub(crate) fn claim_book_op(world: &mut World, _: &WorldInit) {
    claim_use_op(world, ItemUseOp::UnlockCodex);
}

/// Official `onObtainItem` (a weapon then records its promote level), the promote, book reads.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match &event.kind {
        PlayerEventKind::ItemsObtained { items, .. } => {
            for obtained in items {
                let item = obtained.item_id;
                record(world, event.player, CodexInput::ItemObtained { item });
                let Some((_, promote_level)) = obtained.guid.and_then(|guid| weapon(world, guid))
                else {
                    continue;
                };
                let promoted = CodexInput::WeaponPromoted {
                    item,
                    promote_level,
                };
                record(world, event.player, promoted);
            }
        }
        &PlayerEventKind::WeaponPromoted {
            guid,
            promote_level,
        } => {
            if let Some((item, _)) = weapon(world, guid) {
                let promoted = CodexInput::WeaponPromoted {
                    item,
                    promote_level,
                };
                record(world, event.player, promoted);
            }
        }
        &PlayerEventKind::ItemUsed { item, .. } => read_books(world, event.player, item),
        &PlayerEventKind::MonsterSeen { monster_id } => {
            record(world, event.player, CodexInput::AnimalSeen { monster_id });
        }
        _ => {}
    }
}

/// Official `ITEM_USE_UNLOCK_CODEX`: the item is already used, so a bad id only logs.
fn read_books(world: &mut World, player: Entity, item: ItemId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };

    let books = row
        .item_use
        .iter()
        .filter(|item_use| item_use.use_op == ItemUseOp::UnlockCodex);
    for item_use in books {
        let param = item_use.use_param.first();
        let Some(codex_id) = param.and_then(|param| param.trim().parse().ok()) else {
            warn!("item {item} names no books entry: {param:?}");
            continue;
        };
        record(world, player, CodexInput::BookRead { codex_id });
    }
}

pub(crate) fn on_parent_quest(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }
    if let Some(player) = player_of(world, event.uid) {
        let main_quest_id = event.main_id;
        record(
            world,
            player,
            CodexInput::MainQuestFinished { main_quest_id },
        );
    }
}

pub(crate) fn on_push_tips(world: &mut World, event: &PushTipsChanged) {
    if event.state != PushTipsState::Start {
        return;
    }
    if let Some(player) = player_of(world, event.uid) {
        let push_tip_id = event.push_tips_id;
        record(world, player, CodexInput::PushTipsAdded { push_tip_id });
    }
}

fn player_of(world: &World, uid: Uid) -> Option<Entity> {
    world.resource::<PlayerIndex>().get(uid)
}

/// The weapon's item id and promote level, read off its entity.
fn weapon(world: &World, guid: Guid) -> Option<(ItemId, u32)> {
    let entity = world.resource::<GuidIndex>().get(guid)?;
    let weapon = world.get::<Weapon>(entity)?;
    Some((weapon.item_id, weapon.promote_level))
}

/// Official `UnlockSpecificAnimalCodexWatcher`: param 0 names the entry's count type code.
fn same_count_type(config: &WatcherConfig, code: &u32) -> Option<Step> {
    (config.param(0) == Some(*code)).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::emit_player;
    use open_shen_player_core::item::Weapon;
    use open_shen_player_quest::QUEST_BOOK;
    use open_shen_player_quest::proto::{ParentQuestBin, QuestCompBin};
    use open_shen_player_quest::state::ParentQuestState;
    use open_shen_player_watcher::push_tips::{self, PushTipsState};
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_proto::Command;
    use open_shen_proto::game::{
        CodexDataUpdateNotify, CodexType as ProtoCodexType, CodexTypeData, SeeMonsterReq,
        SeeMonsterRsp, ViewCodexReq,
    };
    use open_shen_protobuf::Message;
    use open_shen_resources::{AnimalCodexCountType, TriggerConfig, TypeName, WatcherTriggerType};
    use open_shen_types::MonsterId;

    use super::*;
    use crate::codex::handlers::on_view;
    use crate::codex::index::tests::{
        BARE_TIP, BARE_TIP_CODEX, BIRD, BIRD_CODEX, BOOK_CODEX, FISH, FISH_CODEX, MAIN_QUEST, ORE,
        ORE_CODEX, PAID_TIP, PAID_TIP_CODEX, QUEST_CODEX, RANK_2_RING, SET_BRACER, SET_CODEX,
        SET_DRESS, SET_NECKLACE, SET_OTHER_BRACER, SET_RING, SET_SHOES, SLIME, SLIME_CODEX, SWORD,
        SWORD_CODEX, TIP, TIP_CODEX, UNREWARDED_TIP, UNREWARDED_TIP_CODEX, UNWATCHED_TIP,
        UNWATCHED_TIP_CODEX,
    };
    use crate::codex::state::Codex;
    use crate::testing::{BOOK, GEM, Harness, UID};

    fn codex(harness: &Harness) -> Codex {
        harness
            .world
            .get::<Codex>(harness.player)
            .cloned()
            .unwrap_or_default()
    }

    fn record_in(harness: &mut Harness, input: CodexInput) {
        harness.run(|world, player| record(world, player, input));
    }

    fn updates(harness: &mut Harness) -> Vec<(ProtoCodexType, u32, u32)> {
        harness
            .sent_of::<CodexDataUpdateNotify>()
            .into_iter()
            .map(|notify| (notify.r#type, notify.id, notify.weapon_max_promote_level))
            .collect()
    }

    #[test]
    fn a_used_book_unlocks_its_entry_with_a_notify() {
        let mut harness = Harness::new();
        let used = || PlayerEventKind::ItemUsed {
            item: BOOK,
            count: 1,
        };

        harness.run(|world, player| emit_player(world, player, used()));
        harness.run(|world, player| emit_player(world, player, used()));

        assert!(codex(&harness).is_unlocked(CodexType::Books, BOOK_CODEX));
        let sent = updates(&mut harness);
        assert_eq!(sent, [(ProtoCodexType::BOOKS, BOOK_CODEX, 0)]);
    }

    #[test]
    fn an_artifact_entry_unlocks_on_the_piece_that_completes_its_set() {
        let mut harness = Harness::new();
        for item in [SET_RING, SET_NECKLACE, SET_DRESS, SET_BRACER, RANK_2_RING] {
            harness.grant(item, 1);
        }
        let early = codex(&harness).is_unlocked(CodexType::Reliquary, SET_CODEX);
        let early_updates = updates(&mut harness);

        harness.grant(SET_SHOES, 1);
        harness.grant(SET_OTHER_BRACER, 1);

        assert!(!early);
        assert!(early_updates.is_empty());
        assert!(codex(&harness).is_unlocked(CodexType::Reliquary, SET_CODEX));
        let sent = updates(&mut harness);
        assert_eq!(sent, [(ProtoCodexType::RELIQUARY, SET_CODEX, 0)]);
    }

    #[test]
    fn a_new_unlock_notifies_once_and_a_repeat_is_silent() {
        let mut harness = Harness::new();

        record_in(
            &mut harness,
            CodexInput::AnimalCaptured { monster_id: BIRD },
        );
        record_in(
            &mut harness,
            CodexInput::AnimalCaptured { monster_id: BIRD },
        );
        record_in(&mut harness, CodexInput::PushTipsAdded { push_tip_id: 1 });

        let sent = updates(&mut harness);
        assert_eq!(sent, [(ProtoCodexType::ANIMAL, 28_010_101, 0)]);
        assert!(codex(&harness).is_unlocked(CodexType::Animal, 28_010_101));
    }

    #[test]
    fn a_see_monster_request_unlocks_a_seen_active_animal_once() {
        let mut harness = Harness::new();
        let see = |monster_id: MonsterId| SeeMonsterReq {
            monster_id: monster_id.0,
            ..SeeMonsterReq::default()
        };
        let registry = harness.registry.clone();
        let Some(Handler::Request(handler)) = registry.handler(SeeMonsterReq::KIND) else {
            panic!("no SeeMonsterReq handler");
        };
        let ctx = harness.ctx();

        for monster_id in [BIRD, BIRD, FISH] {
            let rsp = harness.run(|world, _| handler(world, &ctx, see(monster_id).into()));
            assert_eq!(SeeMonsterRsp::try_from(rsp).unwrap().retcode, 0);
        }

        assert!(codex(&harness).is_unlocked(CodexType::Animal, BIRD_CODEX));
        assert!(!codex(&harness).is_unlocked(CodexType::Animal, FISH_CODEX));
        let sent = updates(&mut harness);
        assert_eq!(sent, [(ProtoCodexType::ANIMAL, BIRD_CODEX, 0)]);
    }

    #[test]
    fn a_net_capture_counts_without_unlocking_and_a_fish_catch_counts_as_a_kill() {
        let mut harness = Harness::new();

        record_in(&mut harness, CodexInput::AnimalNetted { monster_id: BIRD });
        record_in(&mut harness, CodexInput::FishCaught { monster_id: FISH });

        let state = codex(&harness);
        assert_eq!(state.captured[&BIRD_CODEX], 1);
        assert!(!state.is_unlocked(CodexType::Animal, BIRD_CODEX));
        assert_eq!(state.killed[&FISH_CODEX], 1);
        assert!(state.is_unlocked(CodexType::Animal, FISH_CODEX));
    }

    #[test]
    fn kills_count_even_after_the_entry_is_unlocked() {
        let mut harness = Harness::new();

        for _ in 0..3 {
            record_in(
                &mut harness,
                CodexInput::MonsterKilled { monster_id: SLIME },
            );
        }

        let state = codex(&harness);
        assert_eq!(state.killed[&SLIME_CODEX], 3);
        assert!(state.is_unlocked(CodexType::Animal, SLIME_CODEX));
        assert_eq!(updates(&mut harness).len(), 1);
    }

    #[test]
    fn weapon_promote_only_raises_the_max_level() {
        let mut harness = Harness::new();
        let promoted = |promote_level| CodexInput::WeaponPromoted {
            item: SWORD,
            promote_level,
        };

        record_in(&mut harness, promoted(2));
        record_in(&mut harness, promoted(1));
        record_in(&mut harness, promoted(3));

        let state = codex(&harness);
        let weapon = &state.types[&CodexType::Weapon];
        assert_eq!(weapon.weapon_max_promote[&SWORD_CODEX], 3);
        assert!(weapon.unlocked.is_empty());
        let sent = updates(&mut harness);
        assert_eq!(
            sent,
            [
                (ProtoCodexType::WEAPON, SWORD_CODEX, 2),
                (ProtoCodexType::WEAPON, SWORD_CODEX, 3)
            ]
        );
    }

    #[test]
    fn an_obtained_weapon_records_its_promote_level() {
        let mut harness = Harness::new();
        let reason = open_shen_player_core::item::ActionReason::new(
            open_shen_proto::game::ActionReasonType::GM,
        );
        let line = [open_shen_types::ItemCount {
            item: SWORD,
            count: 1,
        }];

        let report =
            open_shen_player_core::item::grant(&mut harness.world, harness.player, &line, reason);
        let guid: Guid = report.obtained[0].guid.unwrap();
        let weapon = harness.world.resource::<GuidIndex>().get(guid).unwrap();
        harness
            .world
            .get_mut::<Weapon>(weapon)
            .unwrap()
            .promote_level = 2;
        harness.settle();
        harness.grant(ORE, 1);

        let state = codex(&harness);
        assert!(state.is_unlocked(CodexType::Weapon, SWORD_CODEX));
        assert_eq!(
            state.types[&CodexType::Weapon].weapon_max_promote[&SWORD_CODEX],
            2
        );
        assert!(state.is_unlocked(CodexType::Material, ORE_CODEX));
        let sent = updates(&mut harness);
        assert!(sent.contains(&(ProtoCodexType::WEAPON, SWORD_CODEX, 2)));
        assert!(sent.contains(&(ProtoCodexType::MATERIAL, ORE_CODEX, 0)));
    }

    #[test]
    fn a_promoted_weapon_is_found_by_its_guid() {
        let mut harness = Harness::new();
        let report = harness.grant(SWORD, 1);
        let guid = report.obtained[0].guid.unwrap();
        harness.sent();

        harness.run(|world, player| {
            open_shen_player_core::event::emit_player(
                world,
                player,
                PlayerEventKind::WeaponPromoted {
                    guid,
                    promote_level: 4,
                },
            );
        });

        let state = codex(&harness);
        assert_eq!(
            state.types[&CodexType::Weapon].weapon_max_promote[&SWORD_CODEX],
            4
        );
    }

    #[test]
    fn quest_and_push_tip_events_unlock_their_entries() {
        let mut harness = Harness::new();

        harness.run(|world, _| {
            emit(
                world,
                ParentQuestStateChanged {
                    uid: UID,
                    main_id: MAIN_QUEST,
                    state: ParentQuestState::Finished,
                },
            );
            emit(
                world,
                PushTipsChanged {
                    uid: UID,
                    push_tips_id: TIP,
                    state: PushTipsState::Finish,
                },
            );
        });
        assert!(!codex(&harness).is_unlocked(CodexType::Pushtips, TIP_CODEX));
        harness.run(|world, _| {
            emit(
                world,
                PushTipsChanged {
                    uid: UID,
                    push_tips_id: TIP,
                    state: PushTipsState::Start,
                },
            );
        });

        let state = codex(&harness);
        assert!(state.is_unlocked(CodexType::Quest, QUEST_CODEX));
        assert!(state.is_unlocked(CodexType::Pushtips, TIP_CODEX));
    }

    /// A save whose `MAIN_QUEST` was finished once and has since been restarted.
    fn restarted_main_quest() -> SaveEnvelope {
        let parent = ParentQuestBin {
            main_id: MAIN_QUEST.0,
            state: ParentQuestState::None.code(),
            total_finish_count: 1,
            ..Default::default()
        };
        let book = QuestCompBin {
            parents: vec![parent],
            ..Default::default()
        };
        let blob = StoredBlob {
            schema: QUEST_BOOK.schema,
            data: book.encode_to_vec().into(),
        };
        SaveEnvelope {
            components: [(QUEST_BOOK.tag.to_owned(), blob)].into(),
        }
    }

    #[test]
    fn backfill_unlocks_finished_quests_and_held_materials() {
        let mut harness = Harness::with_save(&restarted_main_quest());
        harness.grant(ORE, 1);
        harness.world.entity_mut(harness.player).remove::<Codex>();
        harness.sent();

        harness.respawn();

        let state = codex(&harness);
        assert!(state.is_unlocked(CodexType::Quest, QUEST_CODEX));
        assert!(state.is_unlocked(CodexType::Material, ORE_CODEX));
        let sent = updates(&mut harness);
        assert_eq!(sent, [(ProtoCodexType::QUEST, QUEST_CODEX, 0)]);
    }

    /// Marks the tutorials viewed and sets the codex's data version, as an older save holds them.
    fn view_tutorials(harness: &mut Harness, tutorials: &[u32], data_version: u32) {
        let mut codex = harness.world.get_mut::<Codex>(harness.player).unwrap();
        let viewed = &mut codex.types.get_mut(&CodexType::Pushtips).unwrap().viewed;
        viewed.extend(tutorials);
        codex.data_version = data_version;
    }

    fn viewed_tutorials(harness: &Harness) -> Vec<u32> {
        let viewed = &codex(harness).types[&CodexType::Pushtips].viewed;
        viewed.iter().copied().collect()
    }

    #[test]
    fn fix_208001_reopens_viewed_tutorials_whose_tip_is_unpaid() {
        let tips = [TIP, BARE_TIP, PAID_TIP, UNWATCHED_TIP, UNREWARDED_TIP];
        let kept = [
            BARE_TIP_CODEX,
            PAID_TIP_CODEX,
            UNWATCHED_TIP_CODEX,
            UNREWARDED_TIP_CODEX,
        ];
        let mut older = Harness::new();
        older.run(|world, player| push_tips::start(world, player, &tips));
        older
            .run(|world, player| push_tips::take_reward(world, player, &[PAID_TIP]))
            .unwrap();
        view_tutorials(&mut older, &[TIP_CODEX], 0);
        view_tutorials(&mut older, &kept, 0);

        let mut harness = Harness::with_save(&older.save());
        let still_viewed = viewed_tutorials(&harness);
        let gems = harness.count(GEM);
        let req = ViewCodexReq {
            type_data_list: vec![CodexTypeData {
                r#type: ProtoCodexType::PUSHTIPS,
                codex_id_list: vec![TIP_CODEX],
                ..Default::default()
            }],
            ..Default::default()
        };
        let ctx = harness.ctx();
        let rsp = harness.run(|world, _| on_view(world, &ctx, req));

        assert_eq!(still_viewed, kept);
        assert_eq!(codex(&harness).data_version, 208_001);
        assert_eq!(rsp.push_tips_reward_list, [TIP]);
        assert_eq!(harness.count(GEM), gems + 1);
    }

    #[test]
    fn fix_208001_runs_once_per_codex() {
        let mut harness = Harness::new();
        harness.run(|world, player| push_tips::start(world, player, &[TIP, BARE_TIP]));
        view_tutorials(&mut harness, &[TIP_CODEX, BARE_TIP_CODEX], 208_001);

        harness.respawn();
        let respawned = viewed_tutorials(&harness);
        let harness = Harness::with_save(&harness.save());

        assert_eq!(respawned, [TIP_CODEX, BARE_TIP_CODEX]);
        assert_eq!(viewed_tutorials(&harness), [TIP_CODEX, BARE_TIP_CODEX]);
    }

    #[test]
    fn a_new_animal_entry_moves_only_its_count_type_watcher() {
        let mut harness = Harness::new();
        let watcher = |count_type: AnimalCodexCountType| {
            let param = count_type.code().to_string();
            WatcherConfig::new(
                &TriggerConfig {
                    trigger: TypeName::Known(WatcherTriggerType::UnlockSpecificAnimalCodex),
                    params: [param.as_str(), "", "", "", ""].map(Box::from),
                },
                20,
            )
        };
        let captured = WatcherId::new(WatcherKind::Activity, 1);
        let killed = WatcherId::new(WatcherKind::Activity, 2);
        harness.run(|world, player| {
            let capture = watcher(AnimalCodexCountType::Capture);
            let kill = watcher(AnimalCodexCountType::Kill);
            open_shen_player_watcher::add(world, player, captured, &capture);
            open_shen_player_watcher::add(world, player, killed, &kill);
        });

        record_in(
            &mut harness,
            CodexInput::AnimalCaptured { monster_id: BIRD },
        );

        let cur = |id| {
            let progress = open_shen_player_watcher::progress(&harness.world, harness.player, id);
            progress.unwrap().cur
        };
        assert_eq!((cur(captured), cur(killed)), (1, 0));
    }

    #[test]
    fn the_animal_watcher_matches_the_count_type_code() {
        let config = |param: &str| {
            WatcherConfig::new(
                &TriggerConfig {
                    trigger: TypeName::Known(WatcherTriggerType::UnlockSpecificAnimalCodex),
                    params: [param, "", "", "", ""].map(Box::from),
                },
                1,
            )
        };

        assert_eq!(same_count_type(&config("2"), &2), Some(Step::Add(1)));
        assert_eq!(same_count_type(&config("2"), &1), None);
        assert_eq!(same_count_type(&config(""), &0), None);
    }
}
