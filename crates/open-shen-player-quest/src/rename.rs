//! Official `onQuestRenameAvatarReq` and the `AVATAR_RENAME_COMPLETE` content it moves.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::rename::{notify_renames, rename_by_quest, renamed_by_quest};
use open_shen_player_core::basic::profile::{NameLimits, check_nickname};
use open_shen_proto::game::{QuestRenameAvatarReq, QuestRenameAvatarRsp, Retcode};
use open_shen_resources::QuestContent;
use open_shen_types::AvatarId;
use tracing::debug;

use crate::api::state;
use crate::content::{ContentCx, ContentEvent, Step, first_is};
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

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::AvatarRenameInfoNotify;
    use open_shen_resources::QuestContentType;

    use super::*;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::testing::{
        Harness, MAIN, QUEST, RENAME, RENAME_QUEST, WANDERER, content, kinds, of,
    };

    fn accept_rename_quest(harness: &mut Harness) {
        harness.push(QuestOp::Accept {
            quest: RENAME_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });
        harness.sent();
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
}
