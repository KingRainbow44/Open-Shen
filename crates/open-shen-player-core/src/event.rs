use open_shen_ecs::prelude::*;
use open_shen_proto::game::ActionReasonType;
use open_shen_types::{
    AvatarId, DungeonId, ElementType, Guid, ItemCount, ItemId, MonsterId, PointId, SceneId,
    SkillId, Uid, UnixMillis,
};
use tracing::error;

use crate::avatar::TalentId;
use crate::basic::open_state::OpenStateId;
use crate::basic::props::PlayerProp;
use crate::basic::time::GameTimeLock;
use crate::dungeon_records::{FirstPass, RunMode};
use crate::equip::{EquipChange, EquipSlot};
use crate::item::ObtainedItem;
use crate::scene_progress::ForceState;

/// Every player-core module publishes this one event; subscribers match on `kind`.
#[derive(Clone, Debug)]
pub struct PlayerEvent {
    pub uid: Uid,
    pub player: Entity,
    pub kind: PlayerEventKind,
}

impl Event for PlayerEvent {
    fn subject(&self) -> Option<Entity> {
        Some(self.player)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerEventKind {
    LevelUp {
        old: u32,
        new: u32,
    },
    WorldLevelChanged {
        old: u32,
        new: u32,
    },
    OpenStateChanged {
        id: OpenStateId,
        value: u32,
    },
    ProfileChanged {
        field: ProfileField,
    },
    PropChanged {
        prop: PlayerProp,
        old: i64,
        new: i64,
    },
    /// Official `PlayerLoginEvent`; `last` is 0 before the first login.
    LoggedIn {
        last: UnixMillis,
        now: UnixMillis,
    },
    /// Once per check however many boundaries passed, so a week offline is one event.
    DailyRefresh {
        boundaries: u32,
    },
    PauseChanged {
        state: ClockState,
    },
    /// Official `setIsGameTimeLockedByClient`, on each change of the client's own lock.
    ClientTimeLockChanged {
        lock: GameTimeLock,
    },
    StaminaLimitChanged {
        limit: StaminaValue,
    },
    /// Once per grant that obtained anything.
    ItemsObtained {
        items: Vec<ObtainedItem>,
        reason: ActionReasonType,
    },
    /// Once per `UseItemReq` or `useOnGain` grant line that used something, after its ops ran.
    ItemUsed {
        item: ItemId,
        count: u32,
    },
    /// Once per payment.
    ItemsLost {
        items: Vec<ItemCount>,
        reason: ActionReasonType,
    },
    AvatarObtained {
        guid: Guid,
        avatar_id: AvatarId,
        reason: ActionReasonType,
    },
    AvatarLevelUp {
        guid: Guid,
        old_level: u32,
        new_level: u32,
    },
    AvatarPromoted {
        guid: Guid,
        promote_level: u32,
    },
    WeaponUpgraded {
        guid: Guid,
        old_level: u32,
        new_level: u32,
    },
    WeaponPromoted {
        guid: Guid,
        promote_level: u32,
    },
    WeaponRefined {
        guid: Guid,
        refinement: u32,
    },
    RelicUpgraded {
        guid: Guid,
        old_level: u32,
        new_level: u32,
    },
    SkillUpgraded {
        guid: Guid,
        skill: SkillId,
        level: u32,
    },
    TalentUnlocked {
        guid: Guid,
        talent: TalentId,
    },
    /// Official `triggerElementTypeChange`: the energy skill's element before and after.
    ElementChanged {
        guid: Guid,
        old: ElementType,
        new: ElementType,
    },
    /// A successful `AvatarChangeCostumeReq`; official sends the skill info after its response.
    CostumeChanged {
        guid: Guid,
    },
    /// A successful `AvatarChangeWeaponSkinReq`, once per avatar it named.
    WeaponSkinChanged {
        guid: Guid,
    },
    /// Official `FetterLevelUpdateEvent`, once per exp add that moved the friendship level.
    FetterLevelUp {
        guid: Guid,
        level: u32,
    },
    /// Official `AvatarExpeditionStartEvent`, once per avatar a start request sent out.
    ExpeditionStarted {
        guid: Guid,
        expedition_id: u32,
    },
    /// Official `AvatarExpeditionFinishEvent`, when the timer ends it during a session.
    ExpeditionFinished {
        guid: Guid,
        expedition_id: u32,
    },
    /// Official `WearOrTakeOffEquipEvent`, in official `wearEquip` order: a swap's take-offs first.
    EquipChanged {
        avatar: Guid,
        slot: EquipSlot,
        item: ItemId,
        change: EquipChange,
    },
    /// Official `changeCurAvatar`: never for the first team, a death swap or a scene entry.
    CurrentAvatarChanged {
        old: Guid,
        new: Guid,
    },
    PointUnlocked {
        scene_id: SceneId,
        point_id: PointId,
    },
    AreaUnlocked {
        scene_id: SceneId,
        area_id: u32,
    },
    SceneUnlocked {
        scene_id: SceneId,
    },
    SceneLocked {
        scene_id: SceneId,
    },
    /// Once per map layer set that moved a layer.
    MapLayersChanged,
    /// Once per force whose state moved.
    ForceChanged {
        scene_id: SceneId,
        force_id: u32,
        state: ForceState,
    },
    /// Official `GadgetChainSetLevelEvent`, on every set, also when the level stays.
    GadgetChainLevelChanged {
        chain_id: u32,
        old_level: u32,
        level: u32,
    },
    /// Official `FinishDungeonEvent`, once per player per successful run.
    DungeonFinished {
        dungeon_id: DungeonId,
        first_pass: FirstPass,
        mode: RunMode,
    },
    /// Official `BossChestTakeEvent`, once per open-world boss chest take.
    BossChestTaken,
    /// Official `SeeAnimalEvent`, on a monster's first sighting only.
    MonsterSeen {
        monster_id: MonsterId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileField {
    Nickname,
    Signature,
    HeadImage,
    NameCard,
    Birthday,
}

pub fn emit_player(world: &mut World, player: Entity, kind: PlayerEventKind) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        error!("dropped {kind:?} for {player}, which is not a player entity");
        return;
    };
    emit(world, PlayerEvent { uid, player, kind });
}
