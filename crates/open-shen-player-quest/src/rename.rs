//! Official `onQuestRenameAvatarReq`, the 7.2 misc rename, and the contents they move.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::rename::{notify_renames, rename_by_quest, renamed_by_quest};
use open_shen_player_core::basic::profile::{NameLimits, check_nickname};
use open_shen_proto::game::{
    MiscRenameData, MiscRenameDataNotify, MiscRenameInfo, QuestRenameAvatarReq,
    QuestRenameAvatarRsp, QuestRenameMiscReq, QuestRenameMiscRsp, Retcode,
};
use open_shen_resources::QuestContent;
use open_shen_types::AvatarId;
use tracing::debug;

use crate::api::state;
use crate::content::{ContentCx, ContentEvent, Step, first_is};
use crate::exec_state::{ExecState, exec_state};
use crate::notify::{audience, uid};
use crate::state::QuestState;
use crate::tables;
use crate::trigger::update;

/// Official `checkQuestAvatarRename`, refusals in its order; the avatar the row renames.
pub(crate) fn check(
    world: &World,
    player: Entity,
    rename_id: u32,
    name: &str,
) -> Result<AvatarId, Retcode> {
    let data = tables(world);
    let row = data.avatar().renames.get(rename_id).ok_or(Retcode::FAIL)?;
    let name = name.trim();
    check_nickname(name, *world.resource::<NameLimits>()).map_err(|error| error.retcode())?;
    if state(world, player, row.rename_quest_id) != QuestState::Unfinished {
        return Err(Retcode::FAIL);
    }

    let avatar = row.related_avatar_id;
    if renamed_by_quest(world, player, avatar) {
        return Err(Retcode::FAIL);
    }
    if data.avatar().is_inappropriate_name(rename_id, name) {
        return Err(Retcode::AVATAR_RENAME_IN_IP_BLACK_LIST);
    }

    Ok(avatar)
}

/// Echoes the untrimmed name; `is_check` only checks; the quest moves before the notify.
pub(crate) fn on_rename_avatar(
    world: &mut World,
    ctx: &HandlerCtx,
    req: QuestRenameAvatarReq,
) -> QuestRenameAvatarRsp {
    let checked = check(world, ctx.player, req.rename_id, &req.avatar_name);
    match checked {
        Ok(avatar) if !req.is_check => {
            rename_by_quest(world, ctx.player, avatar, &req.avatar_name);
            let renamed = ContentEvent::AvatarRenamed {
                rename_id: req.rename_id,
            };
            update(world, ctx.player, renamed);
            notify_renames(world, ctx.player);
        }
        Ok(_) => {}
        Err(retcode) => debug!("quest rename {} refused: {retcode:?}", req.rename_id),
    }

    QuestRenameAvatarRsp {
        avatar_name: req.avatar_name,
        retcode: checked.err().unwrap_or(Retcode::SUCC).0,
        rename_id: req.rename_id,
        is_check: req.is_check,
        ..Default::default()
    }
}

/// Official `isParamMatch` on `params[0]`, the rename id, with `UPDATE_ADD` 1.
pub(crate) fn avatar_rename_complete(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::AvatarRenamed { rename_id } = *event else {
        return None;
    };
    first_is(content, rename_id).then_some(Step::Add(1))
}

/// Official `refreshProgress`: 1 once the rename's avatar was renamed by quest.
pub(crate) fn avatar_rename_complete_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let rename_id = u32::try_from(*content.params.first()?).ok()?;
    let data = tables(cx.world);
    let row = data.avatar().renames.get(rename_id)?;
    renamed_by_quest(cx.world, cx.player, row.related_avatar_id).then_some(1)
}

/// `checkQuestAvatarRename` on a `MiscRenameExcelConfigData` row, which names no avatar.
pub(crate) fn check_misc(
    world: &World,
    player: Entity,
    rename_id: u32,
    name: &str,
) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data
        .avatar()
        .misc_renames
        .get(rename_id)
        .ok_or(Retcode::FAIL)?;
    let name = name.trim();
    check_nickname(name, *world.resource::<NameLimits>()).map_err(|error| error.retcode())?;
    if state(world, player, row.rename_quest_id) != QuestState::Unfinished {
        return Err(Retcode::FAIL);
    }

    let named = world
        .get::<ExecState>(player)
        .is_some_and(|state| state.misc_names.contains_key(&rename_id));
    if named {
        return Err(Retcode::FAIL);
    }
    if data.avatar().is_inappropriate_name(rename_id, name) {
        return Err(Retcode::AVATAR_RENAME_IN_IP_BLACK_LIST);
    }

    Ok(())
}

/// As `on_rename_avatar`: the untrimmed name echoed, the quest moved before the notify.
pub(crate) fn on_rename_misc(
    world: &mut World,
    ctx: &HandlerCtx,
    req: QuestRenameMiscReq,
) -> QuestRenameMiscRsp {
    let info = req.misc_rename_info.unwrap_or_default();
    let checked = check_misc(world, ctx.player, info.rename_id, &info.name);
    match checked {
        Ok(()) if !req.is_check => {
            let name = info.name.trim().to_owned();
            exec_state(world, ctx.player)
                .misc_names
                .insert(info.rename_id, name);
            let renamed = ContentEvent::MiscRenamed {
                rename_id: info.rename_id,
            };
            update(world, ctx.player, renamed);
            if let Some(uid) = audience(world, ctx.player) {
                let notify = misc_names(world, ctx.player);
                send(world, Recipient::Player(uid), notify);
            }
        }
        Ok(()) => {}
        Err(retcode) => debug!("misc rename {} refused: {retcode:?}", info.rename_id),
    }

    QuestRenameMiscRsp {
        rename_id: info.rename_id,
        retcode: checked.err().unwrap_or(Retcode::SUCC).0,
        name: info.name,
        is_check: req.is_check,
        ..Default::default()
    }
}

fn misc_names(world: &World, player: Entity) -> MiscRenameDataNotify {
    let names = world
        .get::<ExecState>(player)
        .map(|state| &state.misc_names);
    let misc_rename_info_list = names
        .into_iter()
        .flatten()
        .map(|(&rename_id, name)| MiscRenameInfo {
            name: name.clone(),
            rename_id,
            ..Default::default()
        })
        .collect();

    MiscRenameDataNotify {
        misc_rename_data: Some(MiscRenameData {
            misc_rename_info_list,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// The login burst's copy, sent even when nothing is named.
pub(crate) fn notify_misc_names(world: &mut World, player: Entity) {
    let Some(uid) = uid(world, player) else {
        return;
    };
    let notify = misc_names(world, player);
    send(world, Recipient::Player(uid), notify);
}

/// `[2, 0]`, the rename id, as `AVATAR_RENAME_COMPLETE` reads its own.
pub(crate) fn misc_rename_complete(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::MiscRenamed { rename_id } = *event else {
        return None;
    };
    first_is(content, rename_id).then_some(Step::Set(1))
}

/// 1 once the rename id has a name.
pub(crate) fn misc_rename_complete_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let rename_id = u32::try_from(*content.params.first()?).ok()?;
    let state = cx.world.get::<ExecState>(cx.player)?;
    state.misc_names.contains_key(&rename_id).then_some(1)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::AvatarRenameInfoNotify;
    use open_shen_resources::QuestContentType;
    use open_shen_types::QuestId;

    use super::*;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::testing::{
        Harness, MAIN, MISC_RENAME, MISC_RENAME_QUEST, QUEST, RENAME, RENAME_QUEST, WANDERER,
        content, kinds, of,
    };

    fn accept_rename_quest(harness: &mut Harness) {
        accept(harness, RENAME_QUEST);
    }

    fn rename(harness: &mut Harness, name: &str, is_check: bool) -> QuestRenameAvatarRsp {
        let ctx = harness.ctx();
        let req = QuestRenameAvatarReq {
            avatar_name: name.to_owned(),
            is_check,
            rename_id: RENAME,
            ..Default::default()
        };
        let rsp = on_rename_avatar(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn cx(harness: &Harness) -> ContentCx<'_> {
        ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        }
    }

    #[test]
    fn check_refuses_in_the_official_order() {
        let mut harness = Harness::new();
        let player = harness.player;
        let check_of =
            |harness: &Harness, rename_id, name| check(&harness.world, player, rename_id, name);

        assert_eq!(check_of(&harness, 99, "  "), Err(Retcode::FAIL));
        assert_eq!(
            check_of(&harness, RENAME, "  "),
            Err(Retcode::NICKNAME_IS_EMPTY)
        );
        assert_eq!(check_of(&harness, RENAME, "Kuni"), Err(Retcode::FAIL));

        accept_rename_quest(&mut harness);
        assert_eq!(
            check_of(&harness, RENAME, "Jester"),
            Err(Retcode::AVATAR_RENAME_IN_IP_BLACK_LIST)
        );
        assert_eq!(check_of(&harness, RENAME, " Kuni "), Ok(WANDERER));

        rename_by_quest(&mut harness.world, player, WANDERER, "Kuni");
        assert_eq!(check_of(&harness, RENAME, "Kuni"), Err(Retcode::FAIL));
    }

    #[test]
    fn a_rename_row_without_a_quest_is_refused() {
        let harness = Harness::new();

        let refused = check(&harness.world, harness.player, 3, "Kuni");

        assert_eq!(refused, Err(Retcode::FAIL));
    }

    #[test]
    fn a_check_request_answers_without_renaming() {
        let mut harness = Harness::new();
        accept_rename_quest(&mut harness);

        let rsp = rename(&mut harness, " Kuni ", true);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.rename_id, rsp.is_check), (RENAME, true));
        assert_eq!(rsp.avatar_name, " Kuni ");
        assert!(!renamed_by_quest(&harness.world, harness.player, WANDERER));
        assert!(harness.sent().is_empty());
        assert_eq!(
            state(&harness.world, harness.player, RENAME_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn a_rename_stores_the_name_finishes_the_waiting_step_then_notifies() {
        let mut harness = Harness::new();
        accept_rename_quest(&mut harness);

        let rsp = rename(&mut harness, " Kuni ", false);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.avatar_name, " Kuni ");
        assert!(renamed_by_quest(&harness.world, harness.player, WANDERER));
        let sent = harness.sent();
        let sent_kinds = kinds(&sent);
        let progress = sent_kinds
            .iter()
            .position(|&kind| kind == MessageKind::QuestProgressUpdateNotify);
        let renamed = sent_kinds
            .iter()
            .position(|&kind| kind == MessageKind::AvatarRenameInfoNotify);
        assert!(progress.unwrap() < renamed.unwrap(), "{sent_kinds:?}");
        let notify: Vec<AvatarRenameInfoNotify> = of(&sent);
        assert_eq!(notify[0].avatar_rename_list[0].avatar_name, "Kuni");
        assert_eq!(
            state(&harness.world, harness.player, RENAME_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_refused_rename_answers_its_retcode_and_renames_nothing() {
        let mut harness = Harness::new();
        accept_rename_quest(&mut harness);

        let rsp = rename(&mut harness, "Jester", false);

        assert_eq!(rsp.retcode, Retcode::AVATAR_RENAME_IN_IP_BLACK_LIST.0);
        assert!(!renamed_by_quest(&harness.world, harness.player, WANDERER));
        assert_eq!(
            state(&harness.world, harness.player, RENAME_QUEST),
            QuestState::Unfinished
        );
    }

    #[test]
    fn the_content_steps_only_on_its_own_rename() {
        let harness = Harness::new();
        let waiting = content(QuestContentType::AvatarRenameComplete, &[1, 0]);
        let renamed = |rename_id| ContentEvent::AvatarRenamed { rename_id };

        let own = avatar_rename_complete(&cx(&harness), &waiting, &renamed(1));
        let other = avatar_rename_complete(&cx(&harness), &waiting, &renamed(3));

        assert_eq!(own, Some(Step::Add(1)));
        assert_eq!(other, None);
    }

    #[test]
    fn the_content_refreshes_to_1_once_the_avatar_was_renamed_by_quest() {
        let mut harness = Harness::new();
        let waiting = content(QuestContentType::AvatarRenameComplete, &[1, 0]);
        let unknown = content(QuestContentType::AvatarRenameComplete, &[99, 0]);
        assert_eq!(avatar_rename_complete_now(&cx(&harness), &waiting), None);

        let player = harness.player;
        rename_by_quest(&mut harness.world, player, WANDERER, "Kuni");

        assert_eq!(avatar_rename_complete_now(&cx(&harness), &waiting), Some(1));
        assert_eq!(avatar_rename_complete_now(&cx(&harness), &unknown), None);
    }

    fn accept(harness: &mut Harness, quest: QuestId) {
        harness.push(QuestOp::Accept {
            quest,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });
        harness.sent();
    }

    fn rename_misc(harness: &mut Harness, name: &str, is_check: bool) -> QuestRenameMiscRsp {
        let ctx = harness.ctx();
        let req = QuestRenameMiscReq {
            misc_rename_info: Some(MiscRenameInfo {
                name: name.to_owned(),
                rename_id: MISC_RENAME,
                ..Default::default()
            }),
            is_check,
            ..Default::default()
        };
        let rsp = on_rename_misc(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn named(harness: &Harness) -> Option<&str> {
        let state = harness.world.get::<ExecState>(harness.player)?;
        state.misc_names.get(&MISC_RENAME).map(String::as_str)
    }

    #[test]
    fn a_misc_rename_is_refused_off_its_row_its_name_rules_or_its_running_quest() {
        let mut harness = Harness::new();
        let player = harness.player;
        let check_of = |harness: &Harness, rename_id, name| {
            check_misc(&harness.world, player, rename_id, name)
        };

        assert_eq!(check_of(&harness, 99, "Pebble"), Err(Retcode::FAIL));
        assert_eq!(
            check_of(&harness, MISC_RENAME, "  "),
            Err(Retcode::NICKNAME_IS_EMPTY)
        );
        assert_eq!(
            check_of(&harness, MISC_RENAME, "Pebble"),
            Err(Retcode::FAIL)
        );

        accept(&mut harness, MISC_RENAME_QUEST);
        assert_eq!(check_of(&harness, MISC_RENAME, " Pebble "), Ok(()));

        rename_misc(&mut harness, "Pebble", false);
        assert_eq!(check_of(&harness, MISC_RENAME, "Rocky"), Err(Retcode::FAIL));
    }

    #[test]
    fn a_misc_check_request_answers_without_naming() {
        let mut harness = Harness::new();
        accept(&mut harness, MISC_RENAME_QUEST);

        let rsp = rename_misc(&mut harness, " Pebble ", true);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.rename_id, rsp.is_check), (MISC_RENAME, true));
        assert_eq!(rsp.name, " Pebble ");
        assert_eq!(named(&harness), None);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_misc_rename_stores_the_trimmed_name_finishes_the_waiting_step_then_notifies() {
        let mut harness = Harness::new();
        accept(&mut harness, MISC_RENAME_QUEST);

        let rsp = rename_misc(&mut harness, " Pebble ", false);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.name, " Pebble ");
        assert_eq!(named(&harness), Some("Pebble"));
        let sent = harness.sent();
        let sent_kinds = kinds(&sent);
        let progress = sent_kinds
            .iter()
            .position(|&kind| kind == MessageKind::QuestProgressUpdateNotify);
        let renamed = sent_kinds
            .iter()
            .position(|&kind| kind == MessageKind::MiscRenameDataNotify);
        assert!(progress.unwrap() < renamed.unwrap(), "{sent_kinds:?}");
        let notify: Vec<MiscRenameDataNotify> = of(&sent);
        let names = notify[0]
            .misc_rename_data
            .clone()
            .unwrap()
            .misc_rename_info_list;
        assert_eq!(
            (names[0].rename_id, names[0].name.as_str()),
            (MISC_RENAME, "Pebble")
        );
        assert_eq!(
            state(&harness.world, harness.player, MISC_RENAME_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_refused_misc_rename_answers_its_retcode_and_names_nothing() {
        let mut harness = Harness::new();

        let rsp = rename_misc(&mut harness, "Pebble", false);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(named(&harness), None);
    }

    #[test]
    fn the_misc_content_moves_on_its_own_rename_and_refreshes_once_named() {
        let mut harness = Harness::new();
        let waiting = content(QuestContentType::MiscRenameComplete, &[2, 0]);
        let renamed = |rename_id| ContentEvent::MiscRenamed { rename_id };

        let own = misc_rename_complete(&cx(&harness), &waiting, &renamed(2));
        let other = misc_rename_complete(&cx(&harness), &waiting, &renamed(1));
        assert_eq!((own, other), (Some(Step::Set(1)), None));
        assert_eq!(misc_rename_complete_now(&cx(&harness), &waiting), None);

        let player = harness.player;
        exec_state(&mut harness.world, player)
            .misc_names
            .insert(MISC_RENAME, "Pebble".to_owned());

        assert_eq!(misc_rename_complete_now(&cx(&harness), &waiting), Some(1));
    }

    #[test]
    fn the_login_copy_of_the_misc_names_is_sent_even_when_none_is_set() {
        let mut harness = Harness::new();
        let player = harness.player;

        notify_misc_names(&mut harness.world, player);

        let notify: Vec<MiscRenameDataNotify> = of(&harness.sent());
        let names = notify[0].misc_rename_data.clone().unwrap_or_default();
        assert!(names.misc_rename_info_list.is_empty());
    }
}
