//! Sumeru deduction pages: official `ParentQuest`'s inference word map and its three requests.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::{InferenceAction, InferenceActionType, InferenceTables};
use open_shen_types::{MainQuestId, Retcode};
use tracing::warn;

use crate::notify::audience;
use crate::state::{Done, ParentQuest, ParentQuestState, QuestBook, WordState};
use crate::tables;

/// Official `initInferenceData`, on a parent's first accept: each `defaultUnlock` word opens.
pub(crate) fn init(inference: &InferenceTables, parent: &mut ParentQuest) {
    for &page in inference.pages_of(parent.id) {
        for &word in inference.words_of(page) {
            if inference
                .words
                .get(word)
                .is_some_and(|row| row.default_unlock)
            {
                parent.inference_words.insert(word, WordState::default());
            }
        }
    }
}

/// Official `clearInferenceData`, when the parent finishes.
pub(crate) fn clear(parent: &mut ParentQuest) {
    parent.inference_words.clear();
    parent.inference_conclusions.clear();
}

/// Official `fillInferencePageInfo`: every page of the parent, each with its unlocked words.
pub(crate) fn pages_proto(
    inference: &InferenceTables,
    parent: &ParentQuest,
) -> Vec<wire::InferencePageInfo> {
    let page = |&page_id: &u32| {
        let unlock_word_list = inference
            .words_of(page_id)
            .iter()
            .filter_map(|word| Some((*word, parent.inference_words.get(word)?)))
            .map(|(word_id, state)| wire::InferenceWordInfo {
                word_id,
                unlock_by_word_id: state.unlocked_by.unwrap_or(0),
                is_interpret: state.interpreted.is_yes(),
                is_associate: state.associated.is_yes(),
                is_submit: state.submitted.is_yes(),
                associate_word_id: state.associated_with.unwrap_or(0),
                ..Default::default()
            })
            .collect();
        wire::InferencePageInfo {
            page_id,
            unlock_word_list,
            ..Default::default()
        }
    };

    inference.pages_of(parent.id).iter().map(page).collect()
}

/// Official `interpretInferenceWord`.
pub fn interpret(world: &mut World, player: Entity, word: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let inference = &data.quest().inference;
    let row = inference.words.get(word).ok_or(Retcode::FAIL)?;
    if !row.is_can_interpret {
        return Err(Retcode::FAIL);
    }

    let mut parent = open_parent(world, player, inference, word)?;
    let state = parent.inference_words.get_mut(&word).ok_or(Retcode::FAIL)?;
    if state.interpreted.is_yes() {
        return Err(Retcode::FAIL);
    }
    state.interpreted = Done::Yes;
    run_actions(parent, &row.interpret_action, word);

    send_pages(world, player, inference, parent_id(inference, word));
    Ok(())
}

/// Official `associateInferenceWord`; 7.2 lists the words `base` may link to.
pub fn associate(world: &mut World, player: Entity, base: u32, other: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let inference = &data.quest().inference;
    let row = inference.words.get(base).ok_or(Retcode::FAIL)?;
    if !row.is_can_associate {
        return Err(Retcode::FAIL);
    }

    let mut parent = open_parent(world, player, inference, base)?;
    let state = parent.inference_words.get_mut(&base).ok_or(Retcode::FAIL)?;
    if state.associated.is_yes() {
        return Err(Retcode::FAIL);
    }
    if !row.associate_words.contains(&other) {
        return Err(Retcode::INFERENCE_ASSOCIATE_WORD_ERROR);
    }
    state.associated = Done::Yes;
    state.associated_with = Some(other);
    run_actions(parent, &row.associate_action, base);

    send_pages(world, player, inference, parent_id(inference, base));
    Ok(())
}

/// Official `submitInferenceWord`: the word's conclusion; a word with none is still marked.
pub fn submit(world: &mut World, player: Entity, word: u32) -> Result<u32, Retcode> {
    let data = tables(world);
    let inference = &data.quest().inference;
    inference.words.get(word).ok_or(Retcode::FAIL)?;

    let mut parent = open_parent(world, player, inference, word)?;
    let state = parent.inference_words.get_mut(&word).ok_or(Retcode::FAIL)?;
    let already = state.submitted.is_yes();
    state.submitted = Done::Yes;
    let conclusion = inference.conclusion_of(word);
    if let (Some(conclusion), false) = (conclusion, already) {
        parent.inference_conclusions.insert(conclusion);
    }

    send_pages(world, player, inference, parent_id(inference, word));
    conclusion.ok_or(Retcode::INFERENCE_SUBMIT_WORD_NO_CONCLUSION)
}

/// Official `findUnfinishedInferenceWordParentQuest`: the word's parent, live and unfinished.
fn open_parent<'w>(
    world: &'w mut World,
    player: Entity,
    inference: &InferenceTables,
    word: u32,
) -> Result<Mut<'w, ParentQuest>, Retcode> {
    let main = inference.parent_of(word).ok_or(Retcode::FAIL)?;
    let book = world.get_mut::<QuestBook>(player).ok_or(Retcode::FAIL)?;

    Mut::filter_map_unchanged(book, |book| {
        book.parents
            .get_mut(&main)
            .filter(|parent| parent.state == ParentQuestState::None)
    })
    .ok_or(Retcode::FAIL)
}

fn parent_id(inference: &InferenceTables, word: u32) -> MainQuestId {
    inference.parent_of(word).unwrap_or_default()
}

/// Official `execInferenceAction`: unlocks are skipped when already open or unparsable.
fn run_actions(mut parent: Mut<ParentQuest>, actions: &[InferenceAction], word: u32) {
    for action in actions {
        if action.kind != InferenceActionType::UnlockWord {
            warn!(
                "inference word {word}: action {:?} is not handled",
                action.kind
            );
            continue;
        }
        let Ok(unlocked) = action.param.parse::<u32>() else {
            warn!(
                "inference word {word}: unlock param {:?} is no word id",
                action.param
            );
            continue;
        };
        parent.inference_words.entry(unlocked).or_insert(WordState {
            unlocked_by: Some(word),
            ..WordState::default()
        });
    }
}

/// Official `notifyInferenceData`.
fn send_pages(world: &mut World, player: Entity, inference: &InferenceTables, main: MainQuestId) {
    let Some(uid) = audience(world, player) else {
        return;
    };
    let Some(parent) = world
        .get::<QuestBook>(player)
        .and_then(|book| book.parent(main))
    else {
        return;
    };
    let notify = wire::ParentQuestInferenceDataNotify {
        parent_quest_id: main.0,
        inference_page_list: pages_proto(inference, parent),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

pub fn on_interpret(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::InterpretInferenceWordReq,
) -> wire::InterpretInferenceWordRsp {
    let retcode = interpret(world, ctx.player, req.word_id).err();

    wire::InterpretInferenceWordRsp {
        retcode: retcode.unwrap_or(Retcode::SUCC).0,
        word_id: req.word_id,
        page_id: req.page_id,
        ..Default::default()
    }
}

pub fn on_associate(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::AssociateInferenceWordReq,
) -> wire::AssociateInferenceWordRsp {
    let retcode = associate(world, ctx.player, req.base_word_id, req.associate_word_id).err();

    wire::AssociateInferenceWordRsp {
        retcode: retcode.unwrap_or(Retcode::SUCC).0,
        page_id: req.page_id,
        base_word_id: req.base_word_id,
        associate_word_id: req.associate_word_id,
        ..Default::default()
    }
}

pub fn on_submit(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::SubmitInferenceWordReq,
) -> wire::SubmitInferenceWordRsp {
    let (retcode, conclusion_id) = match submit(world, ctx.player, req.word_id) {
        Ok(conclusion) => (Retcode::SUCC, conclusion),
        Err(retcode) => (retcode, 0),
    };

    wire::SubmitInferenceWordRsp {
        retcode: retcode.0,
        page_id: req.page_id,
        word_id: req.word_id,
        conclusion_id,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::QuestOp;
    use crate::testing::{
        Harness, MAIN, NEXT, QUEST, WORD_BASE, WORD_CONCLUSION, WORD_HIDDEN, WORD_LINK,
    };

    fn words(harness: &Harness) -> Vec<(u32, WordState)> {
        let parent = harness.book().parent(MAIN).unwrap();
        parent
            .inference_words
            .iter()
            .map(|(&id, &state)| (id, state))
            .collect()
    }

    #[test]
    fn default_unlock_words_open_with_the_parent() {
        let harness = Harness::with_live_quest();

        let open = words(&harness);

        assert_eq!(
            open,
            [
                (WORD_BASE, WordState::default()),
                (WORD_LINK, WordState::default())
            ]
        );
    }

    #[test]
    fn associating_runs_unlock_word_on_its_param() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;

        associate(&mut harness.world, player, WORD_BASE, WORD_LINK).unwrap();

        let open = words(&harness);
        assert_eq!(open[0].1.associated, Done::Yes);
        assert_eq!(open[0].1.associated_with, Some(WORD_LINK));
        assert_eq!(
            open[2],
            (
                WORD_HIDDEN,
                WordState {
                    unlocked_by: Some(WORD_BASE),
                    ..WordState::default()
                }
            )
        );
        let notify: wire::ParentQuestInferenceDataNotify = harness.only_sent();
        assert_eq!(notify.parent_quest_id, MAIN.0);
        let sent = &notify.inference_page_list[0].unlock_word_list;
        assert_eq!(sent.len(), 3);
        assert_eq!(
            (sent[0].word_id, sent[0].associate_word_id),
            (WORD_BASE, WORD_LINK)
        );
    }

    #[test]
    fn associating_a_word_outside_the_base_s_list_is_the_associate_error() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;

        let refused = associate(&mut harness.world, player, WORD_BASE, WORD_BASE);

        assert_eq!(refused, Err(Retcode::INFERENCE_ASSOCIATE_WORD_ERROR));
        assert_eq!(words(&harness).len(), 2);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn interpret_refuses_a_locked_word() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;

        let locked = interpret(&mut harness.world, player, WORD_HIDDEN);
        let first = interpret(&mut harness.world, player, WORD_BASE);
        let again = interpret(&mut harness.world, player, WORD_BASE);

        assert_eq!(locked, Err(Retcode::FAIL));
        assert_eq!((first, again), (Ok(()), Err(Retcode::FAIL)));
        assert_eq!(words(&harness)[0].1.interpreted, Done::Yes);
    }

    #[test]
    fn submit_returns_the_conclusion_holding_the_word() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;
        associate(&mut harness.world, player, WORD_BASE, WORD_LINK).unwrap();

        let first = submit(&mut harness.world, player, WORD_HIDDEN);
        let again = submit(&mut harness.world, player, WORD_HIDDEN);
        let none = submit(&mut harness.world, player, WORD_LINK);

        assert_eq!((first, again), (Ok(WORD_CONCLUSION), Ok(WORD_CONCLUSION)));
        assert_eq!(none, Err(Retcode::INFERENCE_SUBMIT_WORD_NO_CONCLUSION));
        let parent = harness.book().parent(MAIN).unwrap();
        assert!(parent.inference_conclusions.contains(&WORD_CONCLUSION));
        assert_eq!(parent.inference_words[&WORD_LINK].submitted, Done::Yes);
    }

    #[test]
    fn finishing_the_parent_clears_its_pages() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;
        interpret(&mut harness.world, player, WORD_BASE).unwrap();

        harness.push(QuestOp::Finish { quest: QUEST });
        harness.push(QuestOp::Finish { quest: NEXT });

        let parent = harness.book().parent(MAIN).unwrap();
        assert!(parent.inference_words.is_empty());
        assert_eq!(
            interpret(&mut harness.world, player, WORD_LINK),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn the_parent_proto_lists_each_page_with_its_unlocked_words() {
        let harness = Harness::with_live_quest();
        let data = harness.data();
        let parent = harness.book().parent(MAIN).unwrap();

        let pages = pages_proto(&data.quest().inference, parent);

        assert_eq!(pages.len(), 1);
        let ids: Vec<u32> = pages[0]
            .unlock_word_list
            .iter()
            .map(|word| word.word_id)
            .collect();
        assert_eq!(ids, [WORD_BASE, WORD_LINK]);
    }
}
