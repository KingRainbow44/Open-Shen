//! The facts that move server watchers, built from `PlayerEvent` here and by the game's routes.

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game::ActionReasonType;
use open_shen_types::{
    ConfigId, GroupId, ItemCount, ItemId, MainQuestId, MonsterId, PointId, QuestId, SceneId,
};

use crate::api::{Step, apply};
use crate::global;
use crate::state::{WatcherIndex, Watchers};
use crate::table::{Cx, HANDLERS, TriggerMode};

#[derive(Clone, Debug, PartialEq)]
pub enum WatcherEvent {
    QuestFinished {
        quest_id: QuestId,
    },
    ParentQuestFinished {
        main_id: MainQuestId,
    },
    ItemsObtained {
        items: Vec<ItemCount>,
    },
    ItemsLost {
        items: Vec<ItemCount>,
    },
    ItemUsed {
        item_id: ItemId,
        count: u32,
    },
    LevelUp {
        old: u32,
        new: u32,
    },
    AvatarLevelUp {
        old: u32,
        new: u32,
    },
    AvatarPromoted {
        old: u32,
        new: u32,
    },
    /// Official `KillMonsterEvent`, raised for the killer only.
    MonsterKilled {
        group_id: GroupId,
        config_id: ConfigId,
    },
    /// Official `KilledByCertainMonsterEvent`: the killer's describe id, not its monster id.
    AvatarKilled {
        describe_id: u32,
    },
    /// Official `MonsterBeKilledByHateListEvent`, raised for each player on the hate list.
    BossKilledByHate {
        monster_id: MonsterId,
    },
    SceneEntered {
        scene: SceneClass,
    },
    /// Official `UnlockTransPointEvent`, raised once per fresh unlock.
    PointUnlocked {
        scene_id: SceneId,
        point_id: PointId,
    },
    /// Official `GalleryTimeUpEvent`, raised for the gallery's players in its scene.
    GalleryTimeUp {
        gallery_id: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneClass {
    Dungeon,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EventKind {
    QuestFinished,
    ParentQuestFinished,
    ItemsObtained,
    ItemsLost,
    ItemUsed,
    LevelUp,
    AvatarLevelUp,
    AvatarPromoted,
    MonsterKilled,
    AvatarKilled,
    BossKilledByHate,
    SceneEntered,
    PointUnlocked,
    GalleryTimeUp,
}

impl WatcherEvent {
    pub fn kind(&self) -> EventKind {
        match self {
            Self::QuestFinished { .. } => EventKind::QuestFinished,
            Self::ParentQuestFinished { .. } => EventKind::ParentQuestFinished,
            Self::ItemsObtained { .. } => EventKind::ItemsObtained,
            Self::ItemsLost { .. } => EventKind::ItemsLost,
            Self::ItemUsed { .. } => EventKind::ItemUsed,
            Self::LevelUp { .. } => EventKind::LevelUp,
            Self::AvatarLevelUp { .. } => EventKind::AvatarLevelUp,
            Self::AvatarPromoted { .. } => EventKind::AvatarPromoted,
            Self::MonsterKilled { .. } => EventKind::MonsterKilled,
            Self::AvatarKilled { .. } => EventKind::AvatarKilled,
            Self::BossKilledByHate { .. } => EventKind::BossKilledByHate,
            Self::SceneEntered { .. } => EventKind::SceneEntered,
            Self::PointUnlocked { .. } => EventKind::PointUnlocked,
            Self::GalleryTimeUp { .. } => EventKind::GalleryTimeUp,
        }
    }
}

/// Official `onBaseEvent`: every live watcher listening to the event steps, finished or not.
pub fn feed(world: &mut World, player: Entity, event: &WatcherEvent) {
    if let WatcherEvent::QuestFinished { quest_id } = event {
        global::on_quest_finished(world, player, *quest_id);
    }

    let steps = steps(world, player, event);
    for (id, step) in steps {
        apply(world, player, id, step);
    }
}

fn steps(world: &World, player: Entity, event: &WatcherEvent) -> Vec<(crate::WatcherId, Step)> {
    let (Some(watchers), Some(index)) = (
        world.get::<Watchers>(player),
        world.get::<WatcherIndex>(player),
    ) else {
        return Vec::new();
    };
    let kind = event.kind();
    let mut steps = Vec::new();
    for handler in HANDLERS {
        let TriggerMode::Server { on, step, .. } = handler.mode else {
            continue;
        };
        if on != kind {
            continue;
        }
        for id in index.ids(handler.kind) {
            let Some(state) = watchers.active.get(&id) else {
                continue;
            };
            let cx = Cx {
                world,
                player,
                cur: state.cur,
                vars: &state.vars,
            };
            if let Some(found) = step(&cx, &state.config, event) {
                steps.push((id, found));
            }
        }
    }
    steps
}

/// Official fire sites skip forge returns and costs and furniture make; so does this.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let Some(input) = translate(&event.kind) else {
        return;
    };
    feed(world, event.player, &input);
}

pub(crate) fn translate(kind: &PlayerEventKind) -> Option<WatcherEvent> {
    Some(match kind {
        PlayerEventKind::ItemsObtained { items, reason } => {
            if matches!(
                *reason,
                ActionReasonType::FORGE_RETURN | ActionReasonType::FURNITURE_MAKE_CANCEL
            ) {
                return None;
            }
            let items = items
                .iter()
                .map(|item| ItemCount {
                    item: item.item_id,
                    count: item.count,
                })
                .collect();
            WatcherEvent::ItemsObtained { items }
        }
        PlayerEventKind::ItemsLost { items, reason } => {
            if matches!(
                *reason,
                ActionReasonType::FORGE_COST | ActionReasonType::FURNITURE_MAKE_START
            ) {
                return None;
            }
            WatcherEvent::ItemsLost {
                items: items.clone(),
            }
        }
        PlayerEventKind::ItemUsed { item, count } => WatcherEvent::ItemUsed {
            item_id: *item,
            count: *count,
        },
        PlayerEventKind::LevelUp { old, new } => WatcherEvent::LevelUp {
            old: *old,
            new: *new,
        },
        PlayerEventKind::AvatarLevelUp {
            old_level,
            new_level,
            ..
        } => WatcherEvent::AvatarLevelUp {
            old: *old_level,
            new: *new_level,
        },
        // Promotion only ever moves one level, so the level before is one below.
        PlayerEventKind::AvatarPromoted { promote_level, .. } => WatcherEvent::AvatarPromoted {
            old: promote_level.saturating_sub(1),
            new: *promote_level,
        },
        PlayerEventKind::PointUnlocked { scene_id, point_id } => WatcherEvent::PointUnlocked {
            scene_id: *scene_id,
            point_id: *point_id,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::ObtainedItem;

    use super::*;

    fn obtained(reason: ActionReasonType) -> PlayerEventKind {
        PlayerEventKind::ItemsObtained {
            items: vec![ObtainedItem {
                item_id: ItemId(101),
                count: 3,
                guid: None,
                new: false,
                by_overflow_transform: false,
            }],
            reason,
        }
    }

    #[test]
    fn an_obtain_becomes_item_counts() {
        let input = translate(&obtained(ActionReasonType::GATHER));

        assert_eq!(
            input,
            Some(WatcherEvent::ItemsObtained {
                items: vec![ItemCount {
                    item: ItemId(101),
                    count: 3
                }]
            })
        );
    }

    #[test]
    fn a_forge_return_never_reaches_the_watchers() {
        assert_eq!(translate(&obtained(ActionReasonType::FORGE_RETURN)), None);
    }

    #[test]
    fn a_promotion_reads_as_one_level_up() {
        let promoted = PlayerEventKind::AvatarPromoted {
            guid: open_shen_types::Guid(1),
            promote_level: 2,
        };

        assert_eq!(
            translate(&promoted),
            Some(WatcherEvent::AvatarPromoted { old: 1, new: 2 })
        );
    }
}
