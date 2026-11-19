//! Contents on group members: gadget states, fired triggers, cleared groups and monster deaths.

use open_shen_resources::QuestContent;
use open_shen_types::{ConfigId, GroupId};

use super::{ContentCx, ContentEvent, Step, first_is};
use crate::reads::WorldReads;
use crate::trigger::QuestTrigger;

/// Group, config, then the state, which 7.2 rows carry in `param_str` (official `params[2]`).
fn gadget(content: &QuestContent) -> Option<(GroupId, ConfigId, u32)> {
    let [group, config, ..] = content.params[..] else {
        return None;
    };
    let state = content.param_str.trim().parse().ok()?;
    let group = GroupId(u32::try_from(group).ok()?);
    Some((group, ConfigId(u32::try_from(config).ok()?), state))
}

pub(super) fn gadget_state_change(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::GadgetState {
        group_id,
        config_id,
        state,
    }) = *event
    else {
        return None;
    };
    (gadget(content)? == (group_id, config_id, state)).then_some(Step::Add(1))
}

pub(super) fn gadget_state_change_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let (group, config, state) = gadget(content)?;
    let now = (WorldReads::of(cx.world).gadget_state)(cx.world, group, config)?;
    (now == state).then_some(1)
}

pub(super) fn trigger_fire(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::GroupTrigger { trigger_id }) = *event else {
        return None;
    };
    first_is(content, trigger_id).then_some(Step::Add(1))
}

pub(super) fn clear_group_monster(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::GroupCleared { group_id }) = *event else {
        return None;
    };
    first_is(content, group_id.0).then_some(Step::Add(1))
}

pub(super) fn monster_die(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::MonsterDie { monster_id }) = *event else {
        return None;
    };
    first_is(content, monster_id.0).then_some(Step::Add(1))
}

pub(super) fn kill_monster(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::KillMonster { monster_id }) = *event else {
        return None;
    };
    first_is(content, monster_id.0).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{QuestContentType, TypeName};

    use super::*;
    use crate::testing::{Harness, MAIN, QUEST};

    fn gadget_at(state: u32) -> ContentEvent {
        ContentEvent::World(QuestTrigger::GadgetState {
            group_id: GroupId(133722064),
            config_id: ConfigId(64124),
            state,
        })
    }

    #[test]
    fn gadget_state_change_reads_its_state_from_param_str() {
        let harness = Harness::new();
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        };
        let opened = QuestContent {
            kind: TypeName::Known(QuestContentType::GadgetStateChange),
            params: vec![133722064, 64124],
            param_str: "201".into(),
            ..QuestContent::default()
        };

        assert_eq!(
            gadget_state_change(&cx, &opened, &gadget_at(201)),
            Some(Step::Add(1))
        );
        assert_eq!(gadget_state_change(&cx, &opened, &gadget_at(0)), None);
        assert_eq!(gadget_state_change_now(&cx, &opened), None);
    }
}
