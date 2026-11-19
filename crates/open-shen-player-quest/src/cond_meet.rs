//! Official `updateServerCondMeetStatus`: the quests a talk would accept, offered by the client.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::{AcceptData, QuestCondType, TypeName};
use open_shen_types::QuestId;

use crate::cond::CondCx;
use crate::gate::{Startability, startability_with};
use crate::handler::Handlers;
use crate::lifecycle::finished_once;
use crate::notify::{audience, uid};
use crate::ops::{QuestOp, push};
use crate::state::QuestBook;
use crate::{plugins, tables};

/// Runtime, as official: rebuilt at login before the burst.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CondMeet {
    offered: BTreeSet<QuestId>,
    /// Checked by the next `QuestOp::CondMeet`, after the accepts queued before it.
    pending: BTreeSet<QuestId>,
}

/// Queues a check of each quest with a `COMPLETE_TALK` accept cond.
pub(crate) fn check(world: &mut World, player: Entity, quests: &[QuestId]) {
    let data = tables(world);
    let subs = &data.quest().subs;
    let talk = |quest: &&QuestId| {
        let accept = subs.get(**quest).and_then(|row| row.accept.as_ref());
        accept.is_some_and(|accept| accept.conds.iter().any(|cond| cond.kind == COMPLETE_TALK))
    };
    let Some(mut meet) = world.get_mut::<CondMeet>(player) else {
        return;
    };
    let before = meet.pending.len();
    meet.pending.extend(quests.iter().filter(talk));

    if meet.pending.len() > before {
        push(world, player, QuestOp::CondMeet);
    }
}

/// Every quest with a `COMPLETE_TALK` accept cond, as official's login accept round does.
pub(crate) fn check_all(world: &mut World, player: Entity) {
    let quests = tables(world)
        .quest()
        .accept_candidates_of(QuestCondType::CompleteTalk);
    check(world, player, &quests);
}

/// `QuestOp::CondMeet`: each pending quest added or dropped, one notify listing them all.
pub(crate) fn flush(world: &mut World, player: Entity) {
    let Some(mut meet) = world.get_mut::<CondMeet>(player) else {
        return;
    };
    let pending = std::mem::take(&mut meet.pending);
    if pending.is_empty() {
        return;
    }

    let offers: Vec<(QuestId, bool)> = pending
        .into_iter()
        .map(|quest| (quest, offered(world, player, quest)))
        .collect();
    let Some(mut meet) = world.get_mut::<CondMeet>(player) else {
        return;
    };
    let mut notify = wire::ServerCondMeetQuestListUpdateNotify::default();
    for (quest, offer) in offers {
        if offer {
            meet.offered.insert(quest);
            notify.add_quest_id_list.push(quest.0);
        } else {
            meet.offered.remove(&quest);
            notify.del_quest_id_list.push(quest.0);
        }
    }

    if let Some(uid) = audience(world, player) {
        send(world, Recipient::Player(uid), notify);
    }
}

/// Official `notifyAllData`: the whole set, after `QuestListNotify`.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = uid(world, player) else {
        return;
    };
    let Some(meet) = world.get::<CondMeet>(player) else {
        return;
    };
    let notify = wire::ServerCondMeetQuestListUpdateNotify {
        add_quest_id_list: meet.offered.iter().map(|quest| quest.0).collect(),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

const COMPLETE_TALK: TypeName<QuestCondType> = TypeName::Known(QuestCondType::CompleteTalk);

/// Not live, its main open to it and gate passing, and only `COMPLETE_TALK` decides its conds.
fn offered(world: &World, player: Entity, quest: QuestId) -> bool {
    let data = tables(world);
    let quests = data.quest();
    let Some(book) = world.get::<QuestBook>(player) else {
        return false;
    };
    let Some(row) = quests.subs.get(quest) else {
        return false;
    };
    let (Some(accept), Some(main)) = (&row.accept, quests.mains.get(row.main)) else {
        return false;
    };
    if book.quest(quest).is_some() || !main.repeatable && finished_once(book, row.main) {
        return false;
    }
    let startable = startability_with(quests, row.main, &plugins(world), &Handlers::of(world));
    if startable != Startability::Startable {
        return false;
    }

    let cx = CondCx {
        world,
        player,
        main: row.main,
    };
    holds(&cx, accept, false) != holds(&cx, accept, true)
}

/// `eval_conds`, with `COMPLETE_TALK` held whatever the running talk when `talked`.
fn holds(cx: &CondCx, accept: &AcceptData, talked: bool) -> bool {
    let handlers = Handlers::of(cx.world);
    let holds: Vec<bool> = accept
        .conds
        .iter()
        .map(|cond| {
            if talked && cond.kind == COMPLETE_TALK {
                return true;
            }
            let handler = cond.kind.known().and_then(|kind| handlers.cond(kind));
            handler.is_some_and(|handler| (handler.eval)(cx, cond))
        })
        .collect();

    accept.cond_comb.eval(&holds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cond::CONDS;
    use crate::state::ParentQuest;
    use crate::talk::on_talk;
    use crate::testing::{Harness, TALK_UNOFFERED, TALK_WAITED, TALKED_INTO, of};
    use open_shen_types::MainQuestId;

    fn with_built_conds() -> Harness {
        let mut harness = Harness::new();
        let handlers = Handlers {
            conds: CONDS,
            ..*harness.world.resource::<Handlers>()
        };
        harness.world.insert_resource(handlers);
        harness
    }

    fn offered(harness: &Harness) -> Vec<QuestId> {
        let meet = harness.world.get::<CondMeet>(harness.player).unwrap();
        meet.offered.iter().copied().collect()
    }

    fn updates(harness: &mut Harness) -> Vec<wire::ServerCondMeetQuestListUpdateNotify> {
        of(&harness.sent())
    }

    #[test]
    fn a_quest_only_a_talk_holds_back_is_offered() {
        let mut harness = with_built_conds();

        check_all(&mut harness.world, harness.player);
        harness.settle();

        assert_eq!(offered(&harness), [TALKED_INTO]);
        let sent = updates(&mut harness);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].add_quest_id_list, [TALKED_INTO.0]);
        assert_eq!(sent[0].del_quest_id_list, [TALK_UNOFFERED.0]);
    }

    #[test]
    fn the_talk_that_accepts_the_quest_withdraws_the_offer() {
        let mut harness = with_built_conds();
        check_all(&mut harness.world, harness.player);
        harness.settle();
        harness.sent();

        on_talk(&mut harness.world, harness.player, TALK_WAITED).unwrap();
        harness.settle();

        assert!(offered(&harness).is_empty());
        let sent = updates(&mut harness);
        assert!(!sent.is_empty());
        for update in sent {
            assert_eq!(update.del_quest_id_list, [TALKED_INTO.0, TALK_UNOFFERED.0]);
        }
    }

    #[test]
    fn a_one_off_main_finished_before_is_not_offered_again() {
        let mut harness = with_built_conds();
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        let main = MainQuestId(932);
        book.parents.insert(
            main,
            ParentQuest {
                total_finish_count: 1,
                ..ParentQuest::new(main)
            },
        );

        check_all(&mut harness.world, harness.player);
        harness.settle();

        assert!(offered(&harness).is_empty());
    }

    #[test]
    fn a_login_rebuilds_the_set_silently_and_the_burst_sends_it_whole() {
        let mut harness = with_built_conds();

        harness.login();
        assert!(updates(&mut harness).is_empty());
        notify_all(&mut harness.world, harness.player);

        assert_eq!(offered(&harness), [TALKED_INTO]);
        let sent = updates(&mut harness);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].add_quest_id_list, [TALKED_INTO.0]);
        assert!(sent[0].del_quest_id_list.is_empty());
    }
}
