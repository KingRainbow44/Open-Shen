//! Quest packet builders and the quest part of the login burst.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::QuestTables;
use open_shen_types::{MainQuestId, QuestId, Uid};

use crate::state::{ParentQuest, ParentQuestState, QuestBook, SubQuest};
use crate::tables;
use crate::{focus, occupancy, pages::inference, random};

/// `quest_config_id` is the quest's own id outside random quests.
pub fn quest_proto(quest: &SubQuest) -> wire::Quest {
    wire::Quest {
        quest_id: quest.id.0,
        state: u32::from(quest.state as u8),
        start_time: quest.start_time_secs,
        parent_quest_id: quest.main.0,
        quest_config_id: quest.id.0,
        start_game_time: quest.start_game_minutes,
        accept_time: quest.accept_time_secs,
        finish_progress_list: quest.finish_progress.clone(),
        fail_progress_list: quest.fail_progress.clone(),
        ..Default::default()
    }
}

/// The 7.2 client parses the key from decimal text.
///
/// 0 stays off the wire, as the uint64 did.
pub(crate) fn video_key_text(video_key: u64) -> String {
    if video_key == 0 {
        return String::new();
    }
    video_key.to_string()
}

/// `is_finished` means some child state was recorded.
pub fn parent_proto(parent: &ParentQuest, quest: &QuestTables) -> wire::ParentQuest {
    let child_quest_list = parent
        .children
        .iter()
        .map(|(id, state)| wire::ChildQuest {
            quest_id: id.0,
            quest_config_id: id.0,
            state: state.code(),
            ..Default::default()
        })
        .collect();
    let (video_key, aes_key_text) = match quest.mains.get(parent.id) {
        Some(main) if parent.state == ParentQuestState::None => {
            (main.video_key, main.aes_key.to_string())
        }
        _ => (0, String::new()),
    };

    wire::ParentQuest {
        parent_quest_id: parent.id.0,
        parent_quest_state: parent.state.code(),
        is_finished: !parent.children.is_empty(),
        accept_time: parent.accept_time_secs,
        child_quest_list,
        quest_var: parent.quest_vars.to_vec(),
        quest_var_seq: parent.quest_var_seq,
        time_var_map: parent.time_vars.clone(),
        inference_page_list: inference::pages_proto(&quest.inference, parent),
        video_key,
        video_key_text: video_key_text(video_key),
        aes_key_text,
        check_record_list: crate::pages::check::records_proto(parent),
        ..Default::default()
    }
}

/// `quest_proto` with a random step's template row id and an unstarted step's lacking lists.
fn quest_wire(world: &World, player: Entity, quest: &SubQuest) -> wire::Quest {
    let mut wire = quest_proto(quest);
    wire.quest_config_id = random::config_id(world, player, quest.id).0;
    wire.lacking_resource_info = occupancy::sent_lacking(world, player, quest);

    wire
}

/// `parent_proto` with a random parent's info and its children's template row ids.
fn parent_wire(
    world: &World,
    player: Entity,
    parent: &ParentQuest,
    quest: &QuestTables,
) -> wire::ParentQuest {
    let mut wire = parent_proto(parent, quest);
    wire.is_focus_mode = focus::focused(world, player) == Some(parent.id);
    let Some(info) = random::info_of(world, player, parent.id) else {
        return wire;
    };

    for child in &mut wire.child_quest_list {
        child.quest_config_id = random::config_id(world, player, QuestId(child.quest_id)).0;
    }

    wire.is_random = true;
    wire.random_info = Some(wire::ParentQuestRandomInfo {
        entrance_id: info.entrance_id,
        template_id: info.template_id.0,
        factor_list: info.factors.clone(),
        ..Default::default()
    });

    wire
}

/// Set while the `Login` refresh runs, which sends no notify.
#[derive(Component, Debug)]
pub(crate) struct Refreshing;

pub(crate) fn uid(world: &World, player: Entity) -> Option<Uid> {
    world.get::<PlayerUid>(player).map(|uid| uid.0)
}

/// Whom a quest notify goes to.
///
/// Nobody during the `Login` refresh, the burst carries the state.
pub(crate) fn audience(world: &World, player: Entity) -> Option<Uid> {
    if world.get::<Refreshing>(player).is_some() {
        return None;
    }
    uid(world, player)
}

pub(crate) fn send_list_update(world: &mut World, player: Entity, quest: QuestId) {
    let Some(uid) = audience(world, player) else {
        return;
    };

    let Some(quest) = book(world, player).and_then(|book| book.quest(quest)) else {
        return;
    };

    let notify = wire::QuestListUpdateNotify {
        quest_list: vec![quest_wire(world, player, quest)],
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn send_del(world: &mut World, player: Entity, quest: QuestId) {
    let Some(uid) = audience(world, player) else {
        return;
    };
    let notify = wire::QuestDelNotify { quest_id: quest.0, ..Default::default() };
    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn send_parent_update(world: &mut World, player: Entity, main: MainQuestId) {
    let Some(uid) = audience(world, player) else {
        return;
    };

    let Some(parent) = book(world, player).and_then(|book| book.parent(main)) else {
        return;
    };

    let data = tables(world);
    let notify = wire::FinishedParentQuestUpdateNotify {
        parent_quest_list: vec![parent_wire(world, player, parent, data.quest())],
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Tells the client a finished parent quest was cancelled.
pub(crate) fn send_cancel_finished(world: &mut World, player: Entity, main: MainQuestId) {
    let Some(uid) = audience(world, player) else {
        return;
    };
    let notify =
        wire::CancelFinishParentQuestNotify { parent_quest_id: main.0, ..Default::default() };
    send(world, Recipient::Player(uid), notify);
}

/// Sends the player's whole quest state: parents, quests, conds, vars and chapters.
pub fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = uid(world, player) else {
        return;
    };

    let Some(book) = book(world, player) else {
        return;
    };

    let to = Recipient::Player(uid);
    let data = tables(world);
    let quest = data.quest();
    let parents = wire::FinishedParentQuestNotify {
        parent_quest_list: book
            .parents()
            .map(|parent| parent_wire(world, player, parent, quest))
            .collect(),
        ..Default::default()
    };

    let quests = wire::QuestListNotify {
        quest_list: book
            .quests()
            .map(|quest| quest_wire(world, player, quest))
            .collect(),
        ..Default::default()
    };

    send(world, to.clone(), parents);
    send(world, to, quests);
    crate::cond::meet::notify_all(world, player);
    crate::vars::send_all_global_vars(world, player);
    crate::chapter::notify_unsent(world, player);
    crate::chapter::tribal::notify_all(world, player);
    crate::pages::abyss_war::notify_all(world, player);
    crate::pages::rename::notify_misc_names(world, player);
}

fn book(world: &World, player: Entity) -> Option<&QuestBook> {
    world.get::<QuestBook>(player)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_resources::{MainQuestRow, Table};

    use super::*;
    use crate::state::QuestState;

    #[test]
    fn a_quest_reaches_the_client_with_its_progress_and_times() {
        let quest = SubQuest {
            id: QuestId(35100),
            main: MainQuestId(351),
            state: QuestState::Unfinished,
            finish_progress: vec![1, 0],
            fail_progress: vec![0],
            accept_time_secs: 1_795_003_200,
            start_time_secs: 1_795_003_201,
            start_game_minutes: 480,
            mp_block: false,
            client_mp_ban: false,
        };

        let wire = quest_proto(&quest);

        assert_eq!((wire.quest_id, wire.quest_config_id), (35100, 35100));
        assert_eq!((wire.state, wire.parent_quest_id), (2, 351));
        assert_eq!(
            (wire.accept_time, wire.start_time),
            (1_795_003_200, 1_795_003_201)
        );
        assert_eq!(wire.start_game_time, 480);
        assert_eq!(wire.finish_progress_list, [1, 0]);
        assert_eq!(wire.fail_progress_list, [0]);
    }

    #[test]
    fn a_parent_reports_finished_once_it_recorded_children() {
        let mut parent = ParentQuest::new(MainQuestId(351));
        parent.quest_vars[1] = 7;
        parent.quest_var_seq = 3;

        let open = parent_proto(&parent, &QuestTables::default());
        assert!(!open.is_finished);
        assert!(open.child_quest_list.is_empty());
        assert_eq!(open.quest_var, parent.quest_vars);
        assert_eq!(open.quest_var_seq, 3);

        parent.state = ParentQuestState::Finished;
        parent.children = BTreeMap::from([(QuestId(35100), QuestState::Finished)]);
        let done = parent_proto(&parent, &QuestTables::default());
        assert!(done.is_finished);
        assert_eq!(done.parent_quest_state, 1);
        assert_eq!(done.parent_quest_id, 351);
        let child = &done.child_quest_list[0];
        assert_eq!(
            (child.quest_id, child.quest_config_id, child.state),
            (35100, 35100, 3)
        );
    }

    #[test]
    fn a_parent_carries_its_time_vars_to_the_client() {
        let mut parent = ParentQuest::new(MainQuestId(351));
        parent.time_vars = BTreeMap::from([(0, 1_795_003_200), (9, 1_795_003_260)]);

        let wire = parent_proto(&parent, &QuestTables::default());

        assert_eq!(wire.time_var_map, parent.time_vars);
    }

    #[test]
    fn a_parent_carries_its_accept_time_to_the_client() {
        let mut parent = ParentQuest::new(MainQuestId(351));
        parent.accept_time_secs = 1_795_003_200;

        let wire = parent_proto(&parent, &QuestTables::default());

        assert_eq!(wire.accept_time, 1_795_003_200);
    }

    #[test]
    fn only_a_running_parent_carries_its_video_and_aes_keys() {
        let main = MainQuestRow {
            id: MainQuestId(351),
            video_key: 1_099_511_627_781,
            aes_key: "00112233445566778899aabbccddeeff".into(),
            ..MainQuestRow::default()
        };

        let mains = Table::from_rows("mains", vec![main]).unwrap();
        let quest = QuestTables::new(mains, Table::default(), Table::default(), Table::default());
        let mut parent = ParentQuest::new(MainQuestId(351));

        let running = parent_proto(&parent, &quest);
        parent.state = ParentQuestState::Finished;
        let finished = parent_proto(&parent, &quest);

        assert_eq!(
            (running.video_key, finished.video_key),
            (1_099_511_627_781, 0)
        );
        assert_eq!(running.video_key_text, "1099511627781");
        assert_eq!(finished.video_key_text, "");
        assert_eq!(running.aes_key_text, "00112233445566778899aabbccddeeff");
        assert_eq!(finished.aes_key_text, "");
    }

    #[test]
    fn a_running_parent_whose_main_has_only_a_video_key_sends_no_aes_key_text() {
        let main = MainQuestRow {
            id: MainQuestId(351),
            video_key: 1_099_511_627_781,
            ..MainQuestRow::default()
        };

        let mains = Table::from_rows("mains", vec![main]).unwrap();
        let quest = QuestTables::new(mains, Table::default(), Table::default(), Table::default());

        let running = parent_proto(&ParentQuest::new(MainQuestId(351)), &quest);

        assert_eq!(running.video_key_text, "1099511627781");
        assert_eq!(running.aes_key_text, "");
    }

    #[test]
    fn a_video_key_goes_out_as_decimal_text_and_no_key_as_empty_text() {
        assert_eq!(video_key_text(1_099_511_627_781), "1099511627781");
        assert_eq!(video_key_text(u64::MAX), "18446744073709551615");
        assert_eq!(video_key_text(0), "");
    }
}
