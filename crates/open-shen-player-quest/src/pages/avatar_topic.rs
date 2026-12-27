//! The Witch's Homework and Witch's Revelation menus: each character's quest starts from its page.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, AvatarCore};
use open_shen_proto::game as wire;
use open_shen_types::{AvatarId, MainQuestId, Retcode};
use tracing::debug;

use crate::error::QuestError;
use crate::ops::AcceptSource;
use crate::{api, tables};

/// Starts a character's quest from its menu.
///
/// The client sends unlock type 1 from Witch's Homework, 2 from Witch's Revelation.
/// The type is not checked.
pub(crate) fn on_start(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::UnlockExternalSystemQuestReq,
) -> wire::UnlockExternalSystemQuestRsp {
    let main = MainQuestId(req.parent_quest_id);
    let unlock_type = req.external_system_unlock_type;
    let started = start(world, ctx.player, main);
    if let Err(error) = &started {
        debug!(
            "{}: topic main {main} of unlock type {unlock_type} refused: {error}",
            ctx.uid
        );
    }

    wire::UnlockExternalSystemQuestRsp {
        retcode: started
            .map_or_else(|error| error.retcode(), |()| Retcode::SUCC)
            .0,
        external_system_unlock_type: unlock_type,
        parent_quest_id: req.parent_quest_id,
        ..Default::default()
    }
}

#[derive(Debug, thiserror::Error)]
enum TopicError {
    #[error("no menu lists it")]
    NotListed,
    #[error("character {0} is not owned")]
    NotOwned(AvatarId),
    #[error("character {avatar} is at level {level} of {need}")]
    LevelTooLow {
        avatar: AvatarId,
        level: u32,
        need: u32,
    },
    #[error(transparent)]
    Quest(#[from] QuestError),
}

impl TopicError {
    fn retcode(&self) -> Retcode {
        match self {
            Self::NotListed => Retcode::QUEST_NOT_EXIST,
            Self::NotOwned(_) | Self::LevelTooLow { .. } => Retcode::FAIL,
            Self::Quest(error) => error.retcode(),
        }
    }
}

fn start(world: &mut World, player: Entity, main: MainQuestId) -> Result<(), TopicError> {
    let data = tables(world);
    let quests = data.quest();
    let topic = quests
        .subs_of(main)
        .iter()
        .find_map(|&quest| quests.avatar_topics.get(quest))
        .ok_or(TopicError::NotListed)?;

    let (avatar, need) = (topic.avatar_id, topic.need_avatar_level);
    let level = avatar::by_id(world, player, avatar)
        .and_then(|owned| world.get::<AvatarCore>(owned))
        .map(|core| core.level)
        .ok_or(TopicError::NotOwned(avatar))?;
    if level < need {
        return Err(TopicError::LevelTooLow { avatar, level, need });
    }

    // Not `Cond`: that source is refused for a step only a page starts.
    api::accept(world, player, topic.quest_id, AcceptSource::Exec)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::AddNotify;
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::gate::Gate;
    use crate::ops::QuestOp;
    use crate::testing::{
        Harness, MAIN, SCHEDULE_OPENER, TOPIC_AVATAR, TOPIC_LEVEL, TOPIC_MAIN, TOPIC_QUEST,
    };

    fn own_avatar_at(harness: &mut Harness, level: u32) {
        let (world, player) = (&mut harness.world, harness.player);
        let reason = ActionReasonType::NONE;
        avatar::obtain(world, player, TOPIC_AVATAR, reason, AddNotify::Skip);

        let owned = avatar::by_id(world, player, TOPIC_AVATAR).unwrap();
        world.get_mut::<AvatarCore>(owned).unwrap().level = level;
        harness.settle();
    }

    /// Finishes the quest the topic waits on, as the menu's guide quest does in play.
    fn finish_opener(harness: &mut Harness) {
        let (world, player) = (&mut harness.world, harness.player);
        api::force_accept(world, player, SCHEDULE_OPENER, Gate::Honour).unwrap();
        harness.settle();
        harness.push(QuestOp::Finish { quest: SCHEDULE_OPENER });
    }

    fn start(harness: &mut Harness, main: MainQuestId) -> Retcode {
        let req =
            wire::UnlockExternalSystemQuestReq { parent_quest_id: main.0, ..Default::default() };
        let ctx = harness.ctx();
        let rsp = on_start(&mut harness.world, &ctx, req);
        harness.settle();

        Retcode(rsp.retcode)
    }

    fn is_live(harness: &Harness) -> bool {
        harness.book().quest(TOPIC_QUEST).is_some()
    }

    #[test]
    fn a_topic_quest_does_not_start_by_itself_once_its_conds_hold() {
        let mut harness = Harness::new();
        own_avatar_at(&mut harness, TOPIC_LEVEL);

        finish_opener(&mut harness);

        assert!(!is_live(&harness));
    }

    #[test]
    fn the_menu_starts_a_topic_quest_once() {
        let mut harness = Harness::new();
        own_avatar_at(&mut harness, TOPIC_LEVEL);
        finish_opener(&mut harness);

        assert_eq!(start(&mut harness, TOPIC_MAIN), Retcode::SUCC);
        assert!(is_live(&harness));
        assert_eq!(start(&mut harness, TOPIC_MAIN), Retcode::FAIL);
    }

    #[test]
    fn a_relog_keeps_a_started_topic() {
        let mut harness = Harness::new();
        own_avatar_at(&mut harness, TOPIC_LEVEL);
        finish_opener(&mut harness);
        start(&mut harness, TOPIC_MAIN);

        harness.login();

        assert!(is_live(&harness));
    }

    #[test]
    fn a_topic_below_its_level_is_refused() {
        let mut harness = Harness::new();
        own_avatar_at(&mut harness, TOPIC_LEVEL - 1);
        finish_opener(&mut harness);

        assert_eq!(start(&mut harness, TOPIC_MAIN), Retcode::FAIL);
        assert!(!is_live(&harness));
    }

    #[test]
    fn a_topic_of_a_character_not_owned_is_refused() {
        let mut harness = Harness::new();
        finish_opener(&mut harness);

        assert_eq!(start(&mut harness, TOPIC_MAIN), Retcode::FAIL);
        assert!(!is_live(&harness));
    }

    #[test]
    fn a_topic_whose_accept_conds_fail_is_refused() {
        let mut harness = Harness::new();
        own_avatar_at(&mut harness, TOPIC_LEVEL);

        assert_eq!(start(&mut harness, TOPIC_MAIN), Retcode::FAIL);
        assert!(!is_live(&harness));
    }

    #[test]
    fn a_main_outside_the_menus_is_refused() {
        let mut harness = Harness::new();

        assert_eq!(start(&mut harness, MAIN), Retcode::QUEST_NOT_EXIST);
    }
}
