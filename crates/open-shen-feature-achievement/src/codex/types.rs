use open_shen_types::{ConfigId, GroupId, ItemId, MainQuestId, MonsterId, SceneId};

/// `define.proto` `CodexType`; saved by code: never renumber.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum CodexType {
    Quest = 1,
    Weapon = 2,
    Animal = 3,
    Material = 4,
    Books = 5,
    Pushtips = 6,
    View = 7,
    Reliquary = 8,
}

impl CodexType {
    pub const ALL: [Self; 8] = [
        Self::Quest,
        Self::Weapon,
        Self::Animal,
        Self::Material,
        Self::Books,
        Self::Pushtips,
        Self::View,
        Self::Reliquary,
    ];

    pub const fn code(self) -> u32 {
        self as u32
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// What can unlock or move a codex entry; world events reach it through the seam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodexInput {
    /// Official `MonsterBeKilledByHateListEvent`, once per engaged player.
    MonsterKilled {
        monster_id: MonsterId,
    },
    /// Official `recordAnimalCodex` without a kill: an env animal, a caught fish or a capture.
    AnimalCaptured {
        monster_id: MonsterId,
    },
    /// Official `onFishingSucc`: a fish catch unlocks and counts as a kill of the fish.
    FishCaught {
        monster_id: MonsterId,
    },
    /// Official `PlayerSceneComp::onCaptureSuccEvent`: counted whether or not it enters the codex.
    AnimalNetted {
        monster_id: MonsterId,
    },
    /// Official `SeeAnimalEvent`.
    AnimalSeen {
        monster_id: MonsterId,
    },
    ItemObtained {
        item: ItemId,
    },
    WeaponPromoted {
        item: ItemId,
        promote_level: u32,
    },
    MainQuestFinished {
        main_quest_id: MainQuestId,
    },
    /// Official `ViewSceneryEvent`.
    ViewpointUnlocked {
        scene_id: SceneId,
        group_id: GroupId,
        config_id: ConfigId,
    },
    /// A push tip entering `Start`, official `PushTipAddEvent`.
    PushTipsAdded {
        push_tip_id: u32,
    },
    /// Official `ITEM_USE_UNLOCK_CODEX`, whose param names the books entry, not the item.
    BookRead {
        codex_id: u32,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_codex_type_code_round_trips() {
        for kind in CodexType::ALL {
            assert_eq!(CodexType::from_code(kind.code()), Some(kind));
        }
        assert_eq!(CodexType::from_code(0), None);
        assert_eq!(CodexType::Reliquary.code(), 8);
    }
}
