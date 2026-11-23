//! Contents on group members and group Lua: gadget states, triggers, monster deaths, Lua notifies.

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

pub(super) fn destroy_gadget(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::GadgetDestroyed { gadget_id }) = *event else {
        return None;
    };
    first_is(content, gadget_id.0).then_some(Step::Add(1))
}

pub(super) fn interact_gadget(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::InteractGadget { gadget_id }) = *event else {
        return None;
    };
    first_is(content, gadget_id.0).then_some(Step::Add(1))
}

/// Official `isParamMatch`: the whole `param_str` is the key, no trim.
pub(super) fn lua_notify(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::LuaNotify { key } = event else {
        return None;
    };
    (*content.param_str == **key).then_some(Step::Add(1))
}

/// Official `onWorktopSelect`: `param[0]` 0 and `param_str` `"scene,group,config"`.
pub(super) fn worktop_select(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::WorktopSelect {
        scene_id,
        group_id,
        config_id,
    }) = *event
    else {
        return None;
    };
    let key = format!("{},{},{}", scene_id.0, group_id.0, config_id.0);
    (first_is(content, 0) && *content.param_str == *key).then_some(Step::Add(1))
}

/// Official `onSealBattleEnd`: `param[0]` the win as 1 or 0, `param_str` `"scene,group,config"`.
pub(super) fn seal_battle_result(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::SealBattle {
        scene_id,
        group_id,
        config_id,
        win,
    }) = *event
    else {
        return None;
    };
    let key = format!("{},{},{}", scene_id.0, group_id.0, config_id.0);
    (first_is(content, u32::from(win)) && *content.param_str == *key).then_some(Step::Add(1))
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

    use open_shen_types::{GadgetId, MonsterId, SceneId};

    use super::*;
    use crate::testing::{Harness, MAIN, QUEST, content};

    fn cx(harness: &Harness) -> ContentCx<'_> {
        ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        }
    }

    fn world(trigger: QuestTrigger) -> ContentEvent {
        ContentEvent::World(trigger)
    }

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

    #[test]
    fn worktop_select_matches_param_0_and_the_scene_group_config_string() {
        let harness = Harness::new();
        let cx = cx(&harness);
        let selected = |param: i64, param_str: &str| QuestContent {
            kind: TypeName::Known(QuestContentType::WorktopSelect),
            params: vec![param],
            param_str: param_str.into(),
            ..QuestContent::default()
        };
        let event = world(QuestTrigger::WorktopSelect {
            scene_id: SceneId(3),
            group_id: GroupId(133001),
            config_id: ConfigId(5),
        });

        let matched = worktop_select(&cx, &selected(0, "3,133001,5"), &event);
        assert_eq!(matched, Some(Step::Add(1)));
        assert_eq!(
            worktop_select(&cx, &selected(1, "3,133001,5"), &event),
            None
        );
        assert_eq!(
            worktop_select(&cx, &selected(0, "3,133001,6"), &event),
            None
        );
        let gadget = world(QuestTrigger::GadgetDestroyed {
            gadget_id: GadgetId(1),
        });
        assert_eq!(
            worktop_select(&cx, &selected(0, "3,133001,5"), &gadget),
            None
        );
    }

    #[test]
    fn seal_battle_result_needs_both_the_outcome_and_the_seals_key() {
        let harness = Harness::new();
        let cx = cx(&harness);
        let won = QuestContent {
            param_str: "3,133001,5".into(),
            ..content(QuestContentType::SealBattleResult, &[1])
        };
        let ended = |config, win| {
            world(QuestTrigger::SealBattle {
                scene_id: SceneId(3),
                group_id: GroupId(133001),
                config_id: ConfigId(config),
                win,
            })
        };

        assert_eq!(
            seal_battle_result(&cx, &won, &ended(5, true)),
            Some(Step::Add(1))
        );
        assert_eq!(seal_battle_result(&cx, &won, &ended(5, false)), None);
        assert_eq!(seal_battle_result(&cx, &won, &ended(6, true)), None);

        let lost = QuestContent {
            params: vec![0],
            ..won.clone()
        };
        assert_eq!(
            seal_battle_result(&cx, &lost, &ended(5, false)),
            Some(Step::Add(1))
        );

        let worktop = world(QuestTrigger::WorktopSelect {
            scene_id: SceneId(3),
            group_id: GroupId(133001),
            config_id: ConfigId(5),
        });
        assert_eq!(seal_battle_result(&cx, &lost, &worktop), None);
    }

    #[test]
    fn lua_notify_matches_its_param_str_key() {
        let harness = Harness::new();
        let cx = cx(&harness);
        let notified = QuestContent {
            param_str: "Q1000303".into(),
            ..content(QuestContentType::LuaNotify, &[0, 0])
        };
        let key = |key: &str| ContentEvent::LuaNotify { key: key.into() };
        let plot = ContentEvent::Plot {
            kind: QuestContentType::LuaNotify,
            param: 0,
            add: 1,
        };

        assert_eq!(
            lua_notify(&cx, &notified, &key("Q1000303")),
            Some(Step::Add(1))
        );
        assert_eq!(lua_notify(&cx, &notified, &key("Q100030")), None);
        assert_eq!(lua_notify(&cx, &notified, &key(" Q1000303")), None);
        assert_eq!(lua_notify(&cx, &notified, &plot), None);
    }

    #[test]
    fn kill_monster_counts_one_per_kill() {
        let harness = Harness::new();
        let slime = content(QuestContentType::KillMonster, &[20010101, 0]);
        let killed = |id| {
            world(QuestTrigger::KillMonster {
                monster_id: MonsterId(id),
            })
        };

        assert_eq!(
            kill_monster(&cx(&harness), &slime, &killed(20010101)),
            Some(Step::Add(1))
        );
        assert_eq!(kill_monster(&cx(&harness), &slime, &killed(20010201)), None);
        let died = world(QuestTrigger::MonsterDie {
            monster_id: MonsterId(20010101),
        });
        assert_eq!(kill_monster(&cx(&harness), &slime, &died), None);
    }

    #[test]
    fn monster_die_counts_its_monster_whatever_killed_it() {
        let harness = Harness::new();
        let slime = content(QuestContentType::MonsterDie, &[20010101, 0]);
        let died = |id| {
            world(QuestTrigger::MonsterDie {
                monster_id: MonsterId(id),
            })
        };

        assert_eq!(
            monster_die(&cx(&harness), &slime, &died(20010101)),
            Some(Step::Add(1))
        );
        assert_eq!(monster_die(&cx(&harness), &slime, &died(20010201)), None);
    }

    #[test]
    fn destroy_gadget_matches_its_gadget_id() {
        let harness = Harness::new();
        let rock = content(QuestContentType::DestroyGadget, &[70300014, 0]);
        let destroyed = |id| {
            world(QuestTrigger::GadgetDestroyed {
                gadget_id: GadgetId(id),
            })
        };

        assert_eq!(
            destroy_gadget(&cx(&harness), &rock, &destroyed(70300014)),
            Some(Step::Add(1))
        );
        assert_eq!(
            destroy_gadget(&cx(&harness), &rock, &destroyed(70300015)),
            None
        );
    }

    #[test]
    fn interact_gadget_matches_the_gadget_id() {
        let harness = Harness::new();
        let harp = content(QuestContentType::InteractGadget, &[70700016, 0]);
        let used = |id| {
            world(QuestTrigger::InteractGadget {
                gadget_id: GadgetId(id),
            })
        };
        let destroyed = world(QuestTrigger::GadgetDestroyed {
            gadget_id: GadgetId(70700016),
        });

        assert_eq!(
            interact_gadget(&cx(&harness), &harp, &used(70700016)),
            Some(Step::Add(1))
        );
        assert_eq!(interact_gadget(&cx(&harness), &harp, &used(70700017)), None);
        assert_eq!(interact_gadget(&cx(&harness), &harp, &destroyed), None);
    }

    #[test]
    fn trigger_fire_matches_its_trigger_excel_id() {
        let harness = Harness::new();
        let region = content(QuestContentType::TriggerFire, &[1108, 0]);
        let fired = |trigger_id| world(QuestTrigger::GroupTrigger { trigger_id });

        assert_eq!(
            trigger_fire(&cx(&harness), &region, &fired(1108)),
            Some(Step::Add(1))
        );
        assert_eq!(trigger_fire(&cx(&harness), &region, &fired(1109)), None);
    }

    #[test]
    fn clear_group_monster_matches_its_group() {
        let harness = Harness::new();
        let camp = content(QuestContentType::ClearGroupMonster, &[133003051, 0]);
        let cleared = |group| {
            world(QuestTrigger::GroupCleared {
                group_id: GroupId(group),
            })
        };

        assert_eq!(
            clear_group_monster(&cx(&harness), &camp, &cleared(133003051)),
            Some(Step::Add(1))
        );
        assert_eq!(
            clear_group_monster(&cx(&harness), &camp, &cleared(133003052)),
            None
        );
    }
}
