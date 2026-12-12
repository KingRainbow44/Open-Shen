//! `plugin-bridge`: the game's events, converted to the plugin ones and called on the listeners.

use std::any::TypeId;
use std::sync::Arc;

use open_shen_ecs::prelude::{
    Entity, Event, PLUGIN_API, PlayerPhase, PlayerUid, Plugin, Registrar, World, WorldInit,
};
#[cfg(feature = "feature-gacha")]
use open_shen_feature_gacha::wish::GachaPulled;
use open_shen_feature_mail::reply::MailClaimed;
#[cfg(feature = "feature-social")]
use open_shen_feature_social::chat::PrivateChatSent;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind, ProfileField};
use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
use open_shen_player_quest::state::ParentQuestState;
#[cfg(feature = "feature-gacha")]
use open_shen_plugin_host::wit::events::GachaResult;
use open_shen_plugin_host::wit::events::{
    AvatarDeath, AvatarGain, AvatarHp, AvatarLevelChange, AvatarSwitch, ChatChannel, ChatLine,
    Damage, DungeonLeave, DungeonSettle, DungeonStart, EntityBatch, EntityDeath, EntityKind,
    EntityRef, Event as WitEvent, EventKind, GadgetDeath, GadgetStateChange, ItemUse, ItemsChange,
    LevelChange, MailClaim, Mode, MonsterDeath, OpenStateChange, ParentQuestChange,
    ParentQuestState as WitParentState, PlayerLogin, PlayerRef, ProfileChange,
    ProfileField as WitProfileField, PropChange, QuestChange, SceneEntry, SceneRef, Transfer,
    TriggerFired, WorldMembership,
};
use open_shen_plugin_host::wit::types::{ItemCount as WitItemCount, Vec3 as WitVec3};
use open_shen_types::{EntityCategory, ItemCount, SceneId, Vec3};
use open_shen_world_combat::{AvatarDied, AvatarHpChanged, CreatureDamaged, CreatureDied};
use open_shen_world_dungeon::{DungeonLeft, DungeonOutcome, DungeonSettled, DungeonStarted};
use open_shen_world_gadget::gadget::state::GadgetStateChanged;
use open_shen_world_gadget::{GadgetDied, MonsterDied};
use open_shen_world_group::VmInstallers;
use open_shen_world_group::event::GroupTriggerFired;
use open_shen_world_scene::events::{
    EnteredScene, EntitiesDespawned, EntitiesSpawned, LeftScene, PlacedEntity, SceneEnterDone,
    SceneTeamChanged, TransferFinished,
};

use super::reads::{entity_id_of, scene_of, wit_quest_state};
use super::world::call;
use super::{GamePlugins, PluginWorld};
use crate::coop::{PlayerJoinedWorld, PlayerLeftWorld, WorldChatSent};

/// After game-seam, so plugins hear an event once every Rust subscriber ran.
pub(crate) const PLUGIN: Plugin = Plugin { name: "plugin-bridge", api: PLUGIN_API, build };

/// Every event kind the game raises.
pub(super) const KINDS: &[EventKind] = &[
    EventKind::PlayerLoggedIn,
    EventKind::PlayerFirstLogin,
    EventKind::PlayerLeaving,
    EventKind::PlayerJoinedWorld,
    EventKind::PlayerLeftWorld,
    EventKind::PlayerLevelUp,
    EventKind::PlayerPropChanged,
    EventKind::PlayerOpenStateChanged,
    EventKind::PlayerProfileChanged,
    EventKind::SceneEntered,
    EventKind::SceneLeft,
    EventKind::SceneEnterDone,
    EventKind::SceneTransferFinished,
    EventKind::EntityDied,
    EventKind::MonsterDied,
    EventKind::GadgetDied,
    EventKind::AvatarDied,
    EventKind::EntityDamaged,
    EventKind::AvatarHpChanged,
    EventKind::GadgetStateChanged,
    EventKind::GroupTriggerFired,
    EventKind::QuestStateChanged,
    EventKind::QuestParentStateChanged,
    EventKind::ItemObtained,
    EventKind::ItemLost,
    EventKind::ItemUsed,
    EventKind::AvatarObtained,
    EventKind::AvatarLevelUp,
    EventKind::AvatarCurrentChanged,
    EventKind::TeamChanged,
    EventKind::DungeonStarted,
    EventKind::DungeonLeft,
    EventKind::DungeonSettled,
    EventKind::EntitySpawned,
    EventKind::EntityDespawned,
    EventKind::ChatSent,
    #[cfg(feature = "feature-gacha")]
    EventKind::GachaPulled,
    EventKind::MailClaimed,
    EventKind::CommandExecuted,
    EventKind::PlayerSaved,
    EventKind::WorldStarted,
    EventKind::WorldStopped,
    EventKind::ServerStopping,
];

/// Kinds a sync listener still hears deferred: too frequent, or raised outside any world.
pub(super) const DEFERRED_ONLY: &[EventKind] = &[
    EventKind::EntityDamaged,
    EventKind::CommandExecuted,
    EventKind::PlayerSaved,
    EventKind::WorldStarted,
    EventKind::WorldStopped,
    EventKind::ServerStopping,
];

/// A game event with plugin kinds.
pub(super) trait Bridged: Event {
    /// None for a variant no plugin kind covers.
    fn kind(&self) -> Option<EventKind>;

    /// None when what it names is already gone from `world`.
    fn convert(&self, world: &World) -> Option<WitEvent>;
}

/// Each bridged Rust event and the kinds it raises, for `PluginListeners`.
pub(super) fn types() -> Vec<(TypeId, &'static [EventKind])> {
    vec![
        (
            TypeId::of::<PlayerEvent>(),
            &[
                EventKind::PlayerLoggedIn,
                EventKind::PlayerLevelUp,
                EventKind::PlayerPropChanged,
                EventKind::PlayerOpenStateChanged,
                EventKind::PlayerProfileChanged,
                EventKind::ItemObtained,
                EventKind::ItemLost,
                EventKind::ItemUsed,
                EventKind::AvatarObtained,
                EventKind::AvatarLevelUp,
                EventKind::AvatarCurrentChanged,
            ],
        ),
        (
            TypeId::of::<PlayerJoinedWorld>(),
            &[EventKind::PlayerJoinedWorld],
        ),
        (
            TypeId::of::<PlayerLeftWorld>(),
            &[EventKind::PlayerLeftWorld],
        ),
        (TypeId::of::<EnteredScene>(), &[EventKind::SceneEntered]),
        (TypeId::of::<LeftScene>(), &[EventKind::SceneLeft]),
        (TypeId::of::<SceneEnterDone>(), &[EventKind::SceneEnterDone]),
        (
            TypeId::of::<TransferFinished>(),
            &[EventKind::SceneTransferFinished],
        ),
        (TypeId::of::<CreatureDied>(), &[EventKind::EntityDied]),
        (TypeId::of::<MonsterDied>(), &[EventKind::MonsterDied]),
        (TypeId::of::<GadgetDied>(), &[EventKind::GadgetDied]),
        (TypeId::of::<AvatarDied>(), &[EventKind::AvatarDied]),
        (TypeId::of::<CreatureDamaged>(), &[EventKind::EntityDamaged]),
        (
            TypeId::of::<AvatarHpChanged>(),
            &[EventKind::AvatarHpChanged],
        ),
        (
            TypeId::of::<GadgetStateChanged>(),
            &[EventKind::GadgetStateChanged],
        ),
        (
            TypeId::of::<GroupTriggerFired>(),
            &[EventKind::GroupTriggerFired],
        ),
        (
            TypeId::of::<QuestStateChanged>(),
            &[EventKind::QuestStateChanged],
        ),
        (
            TypeId::of::<ParentQuestStateChanged>(),
            &[EventKind::QuestParentStateChanged],
        ),
        (TypeId::of::<SceneTeamChanged>(), &[EventKind::TeamChanged]),
        (TypeId::of::<DungeonStarted>(), &[EventKind::DungeonStarted]),
        (TypeId::of::<DungeonLeft>(), &[EventKind::DungeonLeft]),
        (TypeId::of::<DungeonSettled>(), &[EventKind::DungeonSettled]),
        (TypeId::of::<EntitiesSpawned>(), &[EventKind::EntitySpawned]),
        (
            TypeId::of::<EntitiesDespawned>(),
            &[EventKind::EntityDespawned],
        ),
        (TypeId::of::<WorldChatSent>(), &[EventKind::ChatSent]),
        #[cfg(feature = "feature-social")]
        (TypeId::of::<PrivateChatSent>(), &[EventKind::ChatSent]),
        #[cfg(feature = "feature-gacha")]
        (TypeId::of::<GachaPulled>(), &[EventKind::GachaPulled]),
        (TypeId::of::<MailClaimed>(), &[EventKind::MailClaimed]),
    ]
}

fn build(r: &mut Registrar) {
    r.persist(super::storage::PLUGIN_DATA);
    r.on_event(bridge::<PlayerEvent>);
    r.on_event(bridge::<PlayerJoinedWorld>);
    r.on_event(bridge::<PlayerLeftWorld>);
    r.on_event(bridge::<EnteredScene>);
    r.on_event(bridge::<LeftScene>);
    r.on_event(bridge::<SceneEnterDone>);
    r.on_event(bridge::<TransferFinished>);
    r.on_event(bridge::<CreatureDied>);
    r.on_event(bridge::<MonsterDied>);
    r.on_event(bridge::<GadgetDied>);
    r.on_event(bridge::<AvatarDied>);
    r.on_event(bridge::<CreatureDamaged>);
    r.on_event(bridge::<AvatarHpChanged>);
    r.on_event(bridge::<GadgetStateChanged>);
    r.on_event(bridge::<GroupTriggerFired>);
    r.on_event(bridge::<QuestStateChanged>);
    r.on_event(bridge::<ParentQuestStateChanged>);
    r.on_event(bridge::<SceneTeamChanged>);
    r.on_event(bridge::<DungeonStarted>);
    r.on_event(bridge::<DungeonLeft>);
    r.on_event(bridge::<DungeonSettled>);
    r.on_event(bridge::<EntitiesSpawned>);
    r.on_event(bridge::<EntitiesDespawned>);
    r.on_event(bridge::<WorldChatSent>);
    #[cfg(feature = "feature-social")]
    r.on_event(bridge::<PrivateChatSent>);
    #[cfg(feature = "feature-gacha")]
    r.on_event(bridge::<GachaPulled>);
    r.on_event(bridge::<MailClaimed>);
    r.on_player(PlayerPhase::FirstLogin, first_login);
    r.on_player(PlayerPhase::Leaving, leaving);
    r.init_world(install_scripts);
}

/// Runs after the script crates' own installers, so `ScriptLib` already holds the server's names.
fn install_scripts(world: &mut World, _: &WorldInit) {
    let defined = GamePlugins::of(world).is_some_and(|plugins| !plugins.scripts.is_empty());
    if let Some(mut installers) = world.get_resource_mut::<VmInstallers>()
        && defined
    {
        installers.0.push(super::script::install);
    }
}

fn bridge<E: Bridged>(world: &mut World, event: &E) {
    let Some(kind) = event.kind() else {
        return;
    };

    deliver(world, kind, |world| event.convert(world));
}

fn first_login(world: &mut World, player: Entity) {
    deliver(world, EventKind::PlayerFirstLogin, |world| {
        let uid = world.get::<PlayerUid>(player)?.0.0;
        Some(WitEvent::PlayerFirstLogin(PlayerRef { uid }))
    });
}

fn leaving(world: &mut World, player: Entity) {
    deliver(world, EventKind::PlayerLeaving, |world| {
        let uid = world.get::<PlayerUid>(player)?.0.0;
        Some(WitEvent::PlayerLeaving(PlayerRef { uid }))
    });
}

/// Calls the sync listeners in priority order and queues the event for the deferred ones.
fn deliver(world: &mut World, kind: EventKind, convert: impl FnOnce(&World) -> Option<WitEvent>) {
    let Some(plugins) = world.get_resource::<PluginWorld>() else {
        return;
    };
    if !plugins.plugins().listens(kind) {
        return;
    }
    let plugins = Arc::clone(plugins.plugins());
    let Some(event) = convert(world) else {
        return;
    };

    let routing = plugins.routing();
    for &(plugin, mode) in &routing.subscribers[kind as usize] {
        match mode {
            Mode::Sync => {
                // A fault is logged and counted by the instance.
                let _ = call(world, plugin, |instance| instance.on_event(&event));
            }
            Mode::Deferred => plugins.defer(plugin, event.clone()),
        }
    }
}

pub(super) fn wit_vec(pos: Vec3) -> WitVec3 {
    WitVec3 { x: pos.x, y: pos.y, z: pos.z }
}

fn wit_items(items: impl IntoIterator<Item = ItemCount>) -> Vec<WitItemCount> {
    let items = items.into_iter();

    items
        .map(|line| WitItemCount { item: line.item.0, count: line.count })
        .collect()
}

impl Bridged for PlayerEvent {
    fn kind(&self) -> Option<EventKind> {
        let kind = match self.kind {
            PlayerEventKind::LoggedIn { .. } => EventKind::PlayerLoggedIn,
            PlayerEventKind::LevelUp { .. } => EventKind::PlayerLevelUp,
            PlayerEventKind::PropChanged { .. } => EventKind::PlayerPropChanged,
            PlayerEventKind::OpenStateChanged { .. } => EventKind::PlayerOpenStateChanged,
            PlayerEventKind::ProfileChanged { .. } => EventKind::PlayerProfileChanged,
            PlayerEventKind::ItemsObtained { .. } => EventKind::ItemObtained,
            PlayerEventKind::ItemsLost { .. } => EventKind::ItemLost,
            PlayerEventKind::ItemUsed { .. } => EventKind::ItemUsed,
            PlayerEventKind::AvatarObtained { .. } => EventKind::AvatarObtained,
            PlayerEventKind::AvatarLevelUp { .. } => EventKind::AvatarLevelUp,
            PlayerEventKind::CurrentAvatarChanged { .. } => EventKind::AvatarCurrentChanged,
            _ => return None,
        };

        Some(kind)
    }

    fn convert(&self, _: &World) -> Option<WitEvent> {
        let uid = self.uid.0;
        let event = match &self.kind {
            &PlayerEventKind::LoggedIn { last, now } => {
                WitEvent::PlayerLoggedIn(PlayerLogin { uid, last_ms: last.0, now_ms: now.0 })
            }
            &PlayerEventKind::LevelUp { old, new } => {
                WitEvent::PlayerLevelUp(LevelChange { uid, old, new })
            }
            &PlayerEventKind::PropChanged { prop, old, new } => {
                WitEvent::PlayerPropChanged(PropChange { uid, prop: prop.id(), old, new })
            }
            &PlayerEventKind::OpenStateChanged { id, value } => {
                WitEvent::PlayerOpenStateChanged(OpenStateChange { uid, id: id.0, value })
            }
            &PlayerEventKind::ProfileChanged { field } => {
                WitEvent::PlayerProfileChanged(ProfileChange { uid, field: profile_field(field) })
            }
            PlayerEventKind::ItemsObtained { items, reason } => {
                let items = items
                    .iter()
                    .map(|line| ItemCount { item: line.item_id, count: line.count });
                let reason = reason.0 as u32;
                WitEvent::ItemObtained(ItemsChange { uid, items: wit_items(items), reason })
            }
            PlayerEventKind::ItemsLost { items, reason } => {
                let (items, reason) = (wit_items(items.iter().copied()), reason.0 as u32);
                WitEvent::ItemLost(ItemsChange { uid, items, reason })
            }
            &PlayerEventKind::ItemUsed { item, count } => {
                WitEvent::ItemUsed(ItemUse { uid, item: item.0, count })
            }
            &PlayerEventKind::AvatarObtained { guid, avatar_id, reason } => {
                WitEvent::AvatarObtained(AvatarGain {
                    uid,
                    guid: guid.0,
                    avatar_id: avatar_id.0,
                    reason: reason.0 as u32,
                })
            }
            &PlayerEventKind::AvatarLevelUp { guid, old_level, new_level } => {
                WitEvent::AvatarLevelUp(AvatarLevelChange {
                    uid,
                    guid: guid.0,
                    old: old_level,
                    new: new_level,
                })
            }
            &PlayerEventKind::CurrentAvatarChanged { old, new } => {
                WitEvent::AvatarCurrentChanged(AvatarSwitch { uid, old: old.0, new: new.0 })
            }
            _ => return None,
        };

        Some(event)
    }
}

fn profile_field(field: ProfileField) -> WitProfileField {
    match field {
        ProfileField::Nickname => WitProfileField::Nickname,
        ProfileField::Signature => WitProfileField::Signature,
        ProfileField::HeadImage => WitProfileField::HeadImage,
        ProfileField::NameCard => WitProfileField::NameCard,
        ProfileField::Birthday => WitProfileField::Birthday,
    }
}

/// One impl per event whose kind is fixed, converted by a plain function.
macro_rules! bridged {
    ($($event:ty => $kind:ident, $convert:path;)+) => {$(
        impl Bridged for $event {
            fn kind(&self) -> Option<EventKind> {
                Some(EventKind::$kind)
            }

            fn convert(&self, world: &World) -> Option<WitEvent> {
                $convert(self, world)
            }
        }
    )+};
}

bridged! {
    PlayerJoinedWorld => PlayerJoinedWorld, joined_world;
    PlayerLeftWorld => PlayerLeftWorld, left_world;
    EnteredScene => SceneEntered, entered_scene;
    LeftScene => SceneLeft, left_scene;
    SceneEnterDone => SceneEnterDone, enter_done;
    TransferFinished => SceneTransferFinished, transfer_finished;
    CreatureDied => EntityDied, creature_died;
    MonsterDied => MonsterDied, monster_died;
    GadgetDied => GadgetDied, gadget_died;
    AvatarDied => AvatarDied, avatar_died;
    CreatureDamaged => EntityDamaged, creature_damaged;
    AvatarHpChanged => AvatarHpChanged, avatar_hp;
    GadgetStateChanged => GadgetStateChanged, gadget_state;
    GroupTriggerFired => GroupTriggerFired, trigger_fired;
    QuestStateChanged => QuestStateChanged, quest_state;
    ParentQuestStateChanged => QuestParentStateChanged, parent_quest_state;
    SceneTeamChanged => TeamChanged, team_changed;
    DungeonStarted => DungeonStarted, dungeon_started;
    DungeonLeft => DungeonLeft, dungeon_left;
    DungeonSettled => DungeonSettled, dungeon_settled;
    EntitiesSpawned => EntitySpawned, entities_spawned;
    EntitiesDespawned => EntityDespawned, entities_despawned;
    WorldChatSent => ChatSent, world_chat_sent;
    MailClaimed => MailClaimed, mail_claimed;
}

#[cfg(feature = "feature-social")]
bridged! {
    PrivateChatSent => ChatSent, private_chat_sent;
}

#[cfg(feature = "feature-gacha")]
bridged! {
    GachaPulled => GachaPulled, gacha_pulled;
}

fn joined_world(event: &PlayerJoinedWorld, _: &World) -> Option<WitEvent> {
    Some(WitEvent::PlayerJoinedWorld(WorldMembership {
        host: event.host.0,
        uid: event.uid.0,
    }))
}

fn left_world(event: &PlayerLeftWorld, _: &World) -> Option<WitEvent> {
    Some(WitEvent::PlayerLeftWorld(WorldMembership {
        host: event.host.0,
        uid: event.uid.0,
    }))
}

fn entered_scene(event: &EnteredScene, _: &World) -> Option<WitEvent> {
    Some(WitEvent::SceneEntered(SceneEntry {
        uid: event.uid.0,
        scene_id: event.scene_id.0,
        owner_uid: event.owner_uid.0,
        enter_type: event.enter_type.0 as u32,
    }))
}

fn left_scene(event: &LeftScene, _: &World) -> Option<WitEvent> {
    let (uid, scene_id) = (event.uid.0, event.scene_id.0);

    Some(WitEvent::SceneLeft(SceneRef { uid, scene_id }))
}

fn enter_done(event: &SceneEnterDone, _: &World) -> Option<WitEvent> {
    let (uid, scene_id) = (event.uid.0, event.scene_id.0);

    Some(WitEvent::SceneEnterDone(SceneRef { uid, scene_id }))
}

fn transfer_finished(event: &TransferFinished, _: &World) -> Option<WitEvent> {
    Some(WitEvent::SceneTransferFinished(Transfer {
        uid: event.uid.0,
        scene_id: event.scene_id.0,
        reason: event.reason.code(),
    }))
}

fn creature_died(event: &CreatureDied, world: &World) -> Option<WitEvent> {
    Some(WitEvent::EntityDied(EntityDeath {
        entity_id: entity_id_of(world, event.entity).unwrap_or_default(),
        scene_id: scene_of(world, event.scene)?,
        killer: event.killer.map(|uid| uid.0),
        killer_entity: event
            .killer_entity
            .and_then(|entity| entity_id_of(world, entity)),
    }))
}

fn monster_died(event: &MonsterDied, world: &World) -> Option<WitEvent> {
    Some(WitEvent::MonsterDied(MonsterDeath {
        entity_id: event.entity_id.raw(),
        monster_id: event.monster_id.0,
        group_id: event.group_id.0,
        config_id: event.config_id.0,
        scene_id: scene_of(world, event.scene)?,
        pos: wit_vec(event.pos),
        killer: event.killer.map(|uid| uid.0),
        owners: event.owners.iter().map(|uid| uid.0).collect(),
    }))
}

fn gadget_died(event: &GadgetDied, world: &World) -> Option<WitEvent> {
    Some(WitEvent::GadgetDied(GadgetDeath {
        entity_id: event.entity_id.raw(),
        gadget_id: event.gadget_id.0,
        group_id: event.group_id.0,
        config_id: event.config_id.0,
        scene_id: scene_of(world, event.scene)?,
        pos: wit_vec(event.pos),
        killer: event.killer.map(|uid| uid.0),
    }))
}

fn avatar_died(event: &AvatarDied, world: &World) -> Option<WitEvent> {
    Some(WitEvent::AvatarDied(AvatarDeath {
        uid: event.uid.0,
        avatar_guid: event.avatar.0,
        scene_id: scene_of(world, event.scene)?,
        killer_entity: event.killer.and_then(|entity| entity_id_of(world, entity)),
        team_wiped: event.team_wiped,
    }))
}

fn creature_damaged(event: &CreatureDamaged, world: &World) -> Option<WitEvent> {
    Some(WitEvent::EntityDamaged(Damage {
        target: entity_id_of(world, event.target)?,
        attacker: event
            .attacker
            .and_then(|entity| entity_id_of(world, entity)),
        attacker_uid: event.attacker_uid.map(|uid| uid.0),
        amount: event.amount,
        element: event.element as u32,
        critical: event.critical,
    }))
}

fn avatar_hp(event: &AvatarHpChanged, _: &World) -> Option<WitEvent> {
    Some(WitEvent::AvatarHpChanged(AvatarHp {
        uid: event.uid.0,
        avatar_guid: event.avatar.0,
        cur_hp: event.cur_hp,
        max_hp: event.max_hp,
    }))
}

fn gadget_state(event: &GadgetStateChanged, world: &World) -> Option<WitEvent> {
    Some(WitEvent::GadgetStateChanged(GadgetStateChange {
        entity_id: entity_id_of(world, event.gadget)?,
        gadget_id: event.gadget_id.0,
        group_id: event.group_id.0,
        config_id: event.config_id.0,
        old: event.old,
        new: event.new,
    }))
}

fn trigger_fired(event: &GroupTriggerFired, _: &World) -> Option<WitEvent> {
    Some(WitEvent::GroupTriggerFired(TriggerFired {
        owner: event.owner.0,
        uid: event.uid.map(|uid| uid.0),
        scene_id: event.scene_id.0,
        group_id: event.group_id.0,
        trigger_config_id: event.trigger_config_id.0,
        trigger_name: event.trigger_name.to_string(),
    }))
}

fn quest_state(event: &QuestStateChanged, _: &World) -> Option<WitEvent> {
    Some(WitEvent::QuestStateChanged(QuestChange {
        uid: event.uid.0,
        quest_id: event.quest_id.0,
        state: wit_quest_state(event.state)?,
    }))
}

fn parent_quest_state(event: &ParentQuestStateChanged, _: &World) -> Option<WitEvent> {
    let state = match event.state {
        ParentQuestState::None => WitParentState::Running,
        ParentQuestState::Finished => WitParentState::Finished,
        ParentQuestState::Failed => WitParentState::Failed,
        ParentQuestState::Canceled => WitParentState::Canceled,
    };

    Some(WitEvent::QuestParentStateChanged(ParentQuestChange {
        uid: event.uid.0,
        main_id: event.main_id.0,
        state,
    }))
}

fn team_changed(event: &SceneTeamChanged, _: &World) -> Option<WitEvent> {
    Some(WitEvent::TeamChanged(PlayerRef { uid: event.uid.0 }))
}

fn dungeon_started(event: &DungeonStarted, _: &World) -> Option<WitEvent> {
    Some(WitEvent::DungeonStarted(DungeonStart {
        dungeon_id: event.dungeon_id.0,
        players: event.players.iter().map(|uid| uid.0).collect(),
    }))
}

fn dungeon_left(event: &DungeonLeft, _: &World) -> Option<WitEvent> {
    Some(WitEvent::DungeonLeft(DungeonLeave {
        uid: event.uid.0,
        dungeon_id: event.dungeon_id.0,
        // Declaration order: `QuitReason` has no client code.
        reason: event.reason as u32,
    }))
}

fn dungeon_settled(event: &DungeonSettled, _: &World) -> Option<WitEvent> {
    Some(WitEvent::DungeonSettled(DungeonSettle {
        dungeon_id: event.dungeon_id.0,
        success: event.result.outcome == DungeonOutcome::Success,
        players: event.players.iter().map(|player| player.uid.0).collect(),
    }))
}

fn entities_spawned(event: &EntitiesSpawned, _: &World) -> Option<WitEvent> {
    Some(WitEvent::EntitySpawned(entity_batch(
        event.scene_id,
        &event.entities,
    )))
}

fn entities_despawned(event: &EntitiesDespawned, _: &World) -> Option<WitEvent> {
    Some(WitEvent::EntityDespawned(entity_batch(
        event.scene_id,
        &event.entities,
    )))
}

fn entity_batch(scene_id: SceneId, entities: &[PlacedEntity]) -> EntityBatch {
    let entities = entities.iter().map(|placed| EntityRef {
        entity_id: placed.id.raw(),
        kind: match placed.category {
            EntityCategory::Avatar => EntityKind::Avatar,
            EntityCategory::Monster => EntityKind::Monster,
            EntityCategory::Gadget => EntityKind::Gadget,
            EntityCategory::Npc => EntityKind::Npc,
            _ => EntityKind::Other,
        },
        type_id: placed.type_id,
        group_id: placed.config.map_or(0, |config| config.group.0),
        config_id: placed.config.map_or(0, |config| config.config.0),
    });

    EntityBatch { scene_id: scene_id.0, entities: entities.collect() }
}

fn world_chat_sent(event: &WorldChatSent, _: &World) -> Option<WitEvent> {
    Some(WitEvent::ChatSent(ChatLine {
        uid: event.uid.0,
        channel: ChatChannel::World,
        text: event.text.clone(),
    }))
}

#[cfg(feature = "feature-social")]
fn private_chat_sent(event: &PrivateChatSent, _: &World) -> Option<WitEvent> {
    Some(WitEvent::ChatSent(ChatLine {
        uid: event.uid.0,
        channel: ChatChannel::Private(event.to.0),
        text: event.text.clone(),
    }))
}

#[cfg(feature = "feature-gacha")]
fn gacha_pulled(event: &GachaPulled, _: &World) -> Option<WitEvent> {
    let items = event.items.iter().map(|&item| ItemCount { item, count: 1 });

    Some(WitEvent::GachaPulled(GachaResult {
        uid: event.uid.0,
        schedule_id: event.schedule_id,
        gacha_type: event.gacha_type,
        items: wit_items(items),
        four_star_pity: event.four_star_pity,
        five_star_pity: event.five_star_pity,
    }))
}

fn mail_claimed(event: &MailClaimed, _: &World) -> Option<WitEvent> {
    Some(WitEvent::MailClaimed(MailClaim {
        uid: event.uid.0,
        mail_ids: event.mail_ids.clone(),
        items: wit_items(event.items.iter().copied()),
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{
        Outbox, PluginListeners, Recipient, Registry, SettleLimits, emit, emit_listened, settle,
        spawn_player,
    };
    #[cfg(feature = "feature-social")]
    use open_shen_feature_social::chat::contact;
    use open_shen_player_core::basic::open_state::OpenStateId;
    use open_shen_player_quest::state::QuestState;
    use open_shen_proto::Packet;
    use open_shen_proto::game::{
        AbilityInvocationsNotify, AbilityInvokeEntry, ActionReasonType, CombatInvocationsNotify,
        CombatInvokeEntry,
    };
    use open_shen_transport::tunnel::{ClientSeq, OutFrame};
    use open_shen_types::{
        ConfigId, DungeonId, EntityCategory, EntityId, GroupId, Guid, ItemId, ItemLimitType,
        MonsterId, QuestId, SceneId, Uid, UnixMillis,
    };
    use open_shen_world_dungeon::{PlayerSettle, SettleResult};
    use open_shen_world_gadget::MonsterKind;
    use open_shen_world_scene::entity::ConfigRef;
    use open_shen_world_scene::ids::{EntityIndex, InScene};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::SceneRoot;

    use open_shen_bootstrap::PluginsConfig;

    use std::time::{Duration, Instant};

    use open_shen_ecs::prelude::Registrar;

    use super::*;
    use crate::plugin::testing::{Fixtures, GREETER, NOTHING, identity, init, world};
    #[cfg(feature = "feature-social")]
    use crate::plugin::testing::{LOGIN, SYSTEM_MESSAGE, threaded_greeter};
    use crate::plugin::{GamePlugins, packet};

    const UID: Uid = Uid(10_001);

    /// Answers every login with its own line first, so the order shows.
    #[cfg(feature = "feature-social")]
    const RUST_FIRST: Plugin = Plugin {
        name: "test-rust-first",
        api: PLUGIN_API,
        build: |r| r.on_event(answer_login),
    };

    #[cfg(feature = "feature-social")]
    fn answer_login(world: &mut World, event: &PlayerEvent) {
        if matches!(event.kind, PlayerEventKind::LoggedIn { .. }) {
            contact::reply(world, event.player, "From Rust.");
        }
    }

    fn login(player: Entity) -> PlayerEvent {
        PlayerEvent {
            uid: UID,
            player,
            kind: PlayerEventKind::LoggedIn { last: UnixMillis(0), now: UnixMillis(5) },
        }
    }

    /// What one login costs through emit and settle, averaged over many.
    fn login_cost(world: &mut World, registry: &Registry) -> Duration {
        const LOGINS: u32 = 10_000;
        let player = spawn_player(world, UID).unwrap();
        let started = Instant::now();
        for _ in 0..LOGINS {
            emit(world, login(player));
            settled(world, registry);
            world.resource_mut::<Outbox>().take();
        }

        started.elapsed() / LOGINS
    }

    /// Run with `--release --ignored --nocapture`: a login's cost as plugins join the path.
    #[test]
    #[ignore = "a benchmark, run by hand in release"]
    fn plugin_cost() {
        let mut registrar = Registrar::new();
        registrar.add(NOTHING);
        let bare = Arc::new(registrar.finish().unwrap());
        let mut plain = bare.new_world(&init(), &|_| {}).world;
        let none = login_cost(&mut plain, &bare);

        let fixtures = Fixtures::new("cost-noop").add("noop", "noop", &[], 0);
        let (mut quiet, registry) = world(&fixtures.load(), NOTHING);
        let unlistened = login_cost(&mut quiet, &registry);

        let fixtures = Fixtures::new("cost-greeter").add("greeter", "greeter", GREETER, 0);
        let (mut greeted, registry) = world(&fixtures.load(), NOTHING);
        let listened = login_cost(&mut greeted, &registry);

        println!("plugin_cost per login: no plugins {none:?}, unlistened {unlistened:?}");
        println!("plugin_cost per login: greeter listening {listened:?}");

        let plugins = Fixtures::new("cost-unhooked")
            .add("noop", "noop", &[], 0)
            .load();
        let (mut world_unhooked, _) = world(&plugins, NOTHING);
        let unhooked = packet_cost(&mut world_unhooked, &plugins);

        let rules = "pass combat_invocations_notify\npass ability_invocations_notify";
        let fixtures = Fixtures::new("cost-hooked")
            .add("packet_rules", "packet_rules", INVOCATION_READS, 0)
            .configured("packet_rules", rules);
        let plugins = fixtures.load();
        let (mut world_hooked, _) = world(&plugins, NOTHING);
        let hooked = packet_cost(&mut world_hooked, &plugins);

        println!("plugin_cost per packet (to server, to client): unhooked {unhooked:?}");
        println!("plugin_cost per packet (to server, to client): hooked both ways {hooked:?}");
    }

    const INVOCATION_READS: &[&str] = &[
        "packet.read.combat_invocations_notify",
        "packet.read.ability_invocations_notify",
    ];

    /// The invocation notifies through each direction's hooks, averaged over many.
    fn packet_cost(world: &mut World, plugins: &GamePlugins) -> (Duration, Duration) {
        const ROUNDS: u32 = 10_000;
        const ENTRIES: usize = 48;
        let ability = AbilityInvokeEntry {
            entity_id: 16_777_217,
            event_id: 3,
            total_tick_time: 1.5,
            ..AbilityInvokeEntry::default()
        };
        let notifies = [
            Packet::from(CombatInvocationsNotify {
                invoke_list: vec![CombatInvokeEntry::default(); ENTRIES],
                ..CombatInvocationsNotify::default()
            }),
            Packet::from(AbilityInvocationsNotify {
                invokes: vec![ability; ENTRIES],
                ..AbilityInvocationsNotify::default()
            }),
        ];
        let frames: Vec<OutFrame> = notifies
            .iter()
            .map(|notify| OutFrame::encode(notify, ClientSeq::NONE))
            .collect();
        let sent = ROUNDS * frames.len() as u32;

        let started = Instant::now();
        for _ in 0..ROUNDS {
            for frame in &frames {
                packet::inbound(world, plugins, UID, frame.kind, &frame.body, None);
            }
        }
        let to_server = started.elapsed() / sent;

        let started = Instant::now();
        for _ in 0..ROUNDS {
            for frame in &frames {
                let (mut frame, mut receivers) = (frame.clone(), vec![UID]);
                packet::outbound(world, plugins, &mut frame, &mut receivers);
            }
        }
        let to_client = started.elapsed() / sent;

        (to_server, to_client)
    }

    fn settled(world: &mut World, registry: &Registry) {
        let mut react = registry.build_react();
        settle(
            world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );
    }

    /// The text of every chat line the contact sent, in send order.
    fn chat_lines(world: &mut World) -> Vec<String> {
        let outbox = world.resource_mut::<Outbox>().take();
        outbox
            .into_iter()
            .filter(|outbound| outbound.to == Recipient::Player(UID))
            .filter_map(|outbound| match outbound.packet {
                Packet::PrivateChatNotify(notify) => notify.chat_info,
                _ => None,
            })
            .filter_map(|line| match line.content {
                Some(open_shen_proto::game::chat_info::Content::Text(text)) => Some(text),
                _ => None,
            })
            .collect()
    }

    fn debug(event: Option<WitEvent>) -> String {
        format!("{:?}", event.expect("a converted event"))
    }

    /// A scene 3 entity with one monster in it, entity id `Monster 7`.
    fn scene_with_monster(world: &mut World) -> (Entity, Entity) {
        world.init_resource::<EntityIndex>();
        let scene = world
            .spawn(SceneRoot {
                id: SceneId(3),
                kind: SceneKind::BigWorld,
                owner: UID,
            })
            .id();
        let id = EntityId::new(EntityCategory::Monster, 7).unwrap();
        let monster = world.spawn(InScene { scene, id }).id();

        (scene, monster)
    }

    #[test]
    fn an_unlistened_event_never_reaches_a_plugin() {
        let fixtures = Fixtures::new("unlistened").add("greeter", "greeter", GREETER, 0);
        let plugins = fixtures.load();
        let (mut world, registry) = world(&plugins, NOTHING);
        spawn_player(&mut world, UID).unwrap();

        let mut converted = false;
        deliver(&mut world, EventKind::PlayerLevelUp, |_| {
            converted = true;
            None
        });
        let mut heard = false;
        deliver(&mut world, EventKind::PlayerLoggedIn, |_| {
            heard = true;
            None
        });
        let mut built = false;
        emit_listened(&mut world, || {
            built = true;
            QuestStateChanged {
                uid: UID,
                quest_id: QuestId(1),
                state: QuestState::Finished,
            }
        });
        settled(&mut world, &registry);

        assert!(!converted);
        assert!(heard);
        assert!(!built);
        assert!(
            !world
                .resource::<PluginListeners>()
                .hears::<QuestStateChanged>()
        );
        assert!(!world.resource_mut::<PluginWorld>().is_created(0));
        assert!(chat_lines(&mut world).is_empty());
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn a_listener_runs_after_the_rust_subscribers() {
        let fixtures = Fixtures::new("after-rust").add("greeter", "greeter", GREETER, 0);
        let plugins = fixtures.load();
        let (mut world, registry) = world(&plugins, RUST_FIRST);
        let player = spawn_player(&mut world, UID).unwrap();

        emit(&mut world, login(player));
        settled(&mut world, &registry);

        assert_eq!(chat_lines(&mut world), ["From Rust.", "Welcome back."]);
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn listeners_are_called_highest_priority_first() {
        let fixtures = Fixtures::new("priority")
            .add("greeter", "greeter", GREETER, 1)
            .add("printer", "printer", &[LOGIN, SYSTEM_MESSAGE], 5);
        let plugins = fixtures.load();
        let (mut world, registry) = world(&plugins, NOTHING);
        let player = spawn_player(&mut world, UID).unwrap();

        emit(&mut world, login(player));
        settled(&mut world, &registry);

        assert_eq!(chat_lines(&mut world), ["Printed.", "Welcome back."]);
    }

    /// The chat lines `fixture` sends a login from its thread instance.
    #[cfg(feature = "feature-social")]
    fn thread_greeting(fixture: &str) -> Vec<String> {
        greeting(&threaded_greeter("thread-greeting", fixture))
    }

    /// The chat lines the one plugin of `fixtures` sends a login.
    #[cfg(feature = "feature-social")]
    fn greeting(fixtures: &Fixtures) -> Vec<String> {
        let (mut world, registry) = world(&fixtures.load(), NOTHING);
        let player = spawn_player(&mut world, UID).unwrap();

        emit(&mut world, login(player));
        settled(&mut world, &registry);

        chat_lines(&mut world)
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn the_typescript_greeter_welcomes_a_login_from_its_thread_instance() {
        assert_eq!(thread_greeting("greeter_ts"), ["Welcome back."]);
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn the_python_greeter_welcomes_a_login_from_its_thread_instance() {
        assert_eq!(thread_greeting("greeter_py"), ["Welcome back."]);
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn the_csharp_greeter_welcomes_a_login_from_its_thread_instance() {
        assert_eq!(thread_greeting("greeter_cs"), ["Welcome back."]);
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn the_c_greeter_welcomes_a_login_from_its_thread_instance() {
        assert_eq!(thread_greeting("greeter_c"), ["Welcome back."]);
    }

    /// The chat lines `fixture` sends a login at the limits an operator gets by default.
    #[cfg(feature = "feature-social")]
    fn greeting_at_default_limits(fixture: &str) -> Vec<String> {
        greeting(&threaded_greeter("default-limits", fixture).at_default_limits(fixture))
    }

    #[cfg(feature = "feature-social")]
    #[test]
    #[ignore = "measures wall-clock limits; run alone on an idle machine with --ignored"]
    fn the_typescript_greeter_starts_and_welcomes_within_the_default_limits() {
        assert_eq!(greeting_at_default_limits("greeter_ts"), ["Welcome back."]);
    }

    #[cfg(feature = "feature-social")]
    #[test]
    #[ignore = "measures wall-clock limits; run alone on an idle machine with --ignored"]
    fn the_python_greeter_starts_and_welcomes_within_the_default_limits() {
        assert_eq!(greeting_at_default_limits("greeter_py"), ["Welcome back."]);
    }

    #[cfg(feature = "feature-social")]
    #[test]
    #[ignore = "measures wall-clock limits; run alone on an idle machine with --ignored"]
    fn the_csharp_greeter_starts_and_welcomes_within_the_default_limits() {
        assert_eq!(greeting_at_default_limits("greeter_cs"), ["Welcome back."]);
    }

    #[test]
    fn the_builder_adds_the_bridge_after_game_seam_once_a_plugin_loaded() {
        let fixtures = Fixtures::new("builder-order").add("greeter", "greeter", GREETER, 0);
        let plugins = |config| {
            let builder = crate::GameBuilder::stock().plugins(config, &identity());
            builder.assemble().unwrap().registry.plugins().to_vec()
        };
        let loaded = plugins(fixtures.config());
        let at = |name| loaded.iter().position(|plugin| *plugin == name);

        assert!(at(crate::seam::PLUGIN.name) < at(PLUGIN.name));
        assert!(at(PLUGIN.name).is_some());
        assert!(!plugins(&PluginsConfig::default()).contains(&PLUGIN.name));
    }

    #[test]
    fn a_world_instance_is_made_on_first_call_and_dropped_with_the_world() {
        let fixtures = Fixtures::new("lazy").add("greeter", "greeter", GREETER, 0);
        let plugins = fixtures.load();
        let loaded = Arc::clone(&plugins.host.plugins()[0]);
        let unused = Arc::strong_count(&loaded);
        let (mut world, registry) = world(&plugins, NOTHING);
        let player = spawn_player(&mut world, UID).unwrap();
        assert!(!world.resource_mut::<PluginWorld>().is_created(0));

        emit(&mut world, login(player));
        settled(&mut world, &registry);
        assert!(world.resource_mut::<PluginWorld>().is_created(0));
        assert!(Arc::strong_count(&loaded) > unused);

        drop(world);
        assert_eq!(Arc::strong_count(&loaded), unused);
    }

    #[test]
    fn player_events_convert_by_their_kind() {
        let mut world = World::new();
        let player = Entity::PLACEHOLDER;
        let items = PlayerEventKind::ItemsLost {
            items: vec![ItemCount { item: ItemId(202), count: 50 }],
            reason: ActionReasonType::QUEST_ITEM,
        };
        let open = PlayerEventKind::OpenStateChanged { id: OpenStateId(4), value: 1 };
        let switch = PlayerEventKind::CurrentAvatarChanged { old: Guid(1), new: Guid(2) };
        let event = |kind| PlayerEvent { uid: UID, player, kind };
        world.flush();

        assert_eq!(
            debug(event(login(player).kind).convert(&world)),
            "Event::PlayerLoggedIn(PlayerLogin { uid: 10001, last-ms: 0, now-ms: 5 })"
        );
        assert_eq!(event(items.clone()).kind(), Some(EventKind::ItemLost));
        assert_eq!(
            debug(event(items).convert(&world)),
            format!(
                "Event::ItemLost(ItemsChange {{ uid: 10001, items: [ItemCount {{ item: 202, count: 50 }}], \
                 reason: {} }})",
                ActionReasonType::QUEST_ITEM.0
            )
        );
        assert_eq!(
            debug(event(open).convert(&world)),
            "Event::PlayerOpenStateChanged(OpenStateChange { uid: 10001, id: 4, value: 1 })"
        );
        assert_eq!(
            debug(event(switch).convert(&world)),
            "Event::AvatarCurrentChanged(AvatarSwitch { uid: 10001, old: 1, new: 2 })"
        );
        assert_eq!(event(PlayerEventKind::BossChestTaken).kind(), None);
    }

    #[test]
    fn a_monster_death_names_its_scene_and_killer() {
        let mut world = World::new();
        let (scene, _) = scene_with_monster(&mut world);
        let died = MonsterDied {
            scene,
            entity_id: EntityId::new(EntityCategory::Monster, 7).unwrap(),
            pos: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            rot: Vec3::ZERO,
            room: 0,
            killer: Some(UID),
            monster_id: MonsterId(21_010_101),
            group_id: GroupId(133_003_001),
            config_id: ConfigId(1001),
            owners: vec![UID],
            script_drop_owners: Vec::new(),
            kill_drop_owners: Vec::new(),
            activity_drop_owners: Vec::new(),
            kind: MonsterKind::Ordinary,
            drop: None,
            drop_tag: None,
            drop_limit: ItemLimitType::NONE,
            level: 1,
            kill_drop: None,
            kill_score: 0,
            climate_area: 0,
        };

        assert_eq!(
            debug(died.convert(&world)),
            format!(
                "Event::MonsterDied(MonsterDeath {{ entity-id: {}, monster-id: 21010101, group-id: \
                 133003001, config-id: 1001, scene-id: 3, pos: Vec3 {{ x: 1.0, y: 2.0, z: 3.0 }}, \
                 killer: Some(10001), owners: [10001] }})",
                died.entity_id.raw()
            )
        );
    }

    #[test]
    fn a_creature_death_reads_its_entity_id_from_the_scene() {
        let mut world = World::new();
        let (scene, monster) = scene_with_monster(&mut world);
        let died = CreatureDied {
            entity: monster,
            scene,
            killer: Some(UID),
            killer_entity: None,
            reason: open_shen_world_combat::HpReason::SubAvatar,
            attack_tag: None,
            kill_self_type: Default::default(),
            ban_drop: false,
            hit_element: None,
            ability: None,
        };
        let id = EntityId::new(EntityCategory::Monster, 7).unwrap().raw();

        assert_eq!(
            debug(died.convert(&world)),
            format!(
                "Event::EntityDied(EntityDeath {{ entity-id: {id}, scene-id: 3, killer: Some(10001), \
                 killer-entity: None }})"
            )
        );
    }

    #[test]
    fn scene_and_world_events_carry_their_ids() {
        let world = World::new();
        let joined = PlayerJoinedWorld { host: UID, uid: Uid(10_002) };
        let left = LeftScene { uid: UID, scene_id: SceneId(3) };

        assert_eq!(
            debug(joined.convert(&world)),
            "Event::PlayerJoinedWorld(WorldMembership { host: 10001, uid: 10002 })"
        );
        assert_eq!(
            debug(left.convert(&world)),
            "Event::SceneLeft(SceneRef { uid: 10001, scene-id: 3 })"
        );
    }

    #[test]
    fn quest_states_map_to_the_plugin_ones() {
        let world = World::new();
        let quest = QuestStateChanged {
            uid: UID,
            quest_id: QuestId(35_101),
            state: QuestState::Finished,
        };
        let parent = ParentQuestStateChanged {
            uid: UID,
            main_id: open_shen_types::MainQuestId(351),
            state: ParentQuestState::None,
        };
        let removed = QuestStateChanged { state: QuestState::None, ..quest };

        assert_eq!(
            debug(quest.convert(&world)),
            "Event::QuestStateChanged(QuestChange { uid: 10001, quest-id: 35101, state: QuestState::Finished })"
        );
        assert_eq!(
            debug(parent.convert(&world)),
            "Event::QuestParentStateChanged(ParentQuestChange { uid: 10001, main-id: 351, state: \
             ParentQuestState::Running })"
        );
        assert!(removed.convert(&world).is_none());
    }

    #[test]
    fn a_dungeon_settle_lists_its_players() {
        let world = World::new();
        let settle = |uid| PlayerSettle { uid, stats: Default::default() };
        let settled = DungeonSettled {
            scene: Entity::PLACEHOLDER,
            dungeon_id: DungeonId(1001),
            result: SettleResult {
                outcome: DungeonOutcome::Success,
                use_time: Default::default(),
                close_at: UnixMillis(0),
                creator: UID,
                fail_conds: Vec::new(),
            },
            players: vec![settle(UID), settle(Uid(10_002))],
        };

        assert_eq!(
            debug(settled.convert(&world)),
            "Event::DungeonSettled(DungeonSettle { dungeon-id: 1001, success: true, players: [10001, 10002] })"
        );
    }

    #[test]
    fn a_trigger_keeps_its_name() {
        let world = World::new();
        let fired = GroupTriggerFired {
            owner: UID,
            uid: None,
            scene_id: SceneId(3),
            group_id: GroupId(133_003_001),
            trigger_config_id: ConfigId(1002),
            trigger_name: "ENTER_REGION_1".into(),
        };

        assert_eq!(
            debug(fired.convert(&world)),
            "Event::GroupTriggerFired(TriggerFired { owner: 10001, uid: None, scene-id: 3, group-id: \
             133003001, trigger-config-id: 1002, trigger-name: \"ENTER_REGION_1\" })"
        );
    }

    /// Whether `emit_listened` got as far as building `E`.
    fn built<E: Event>(world: &mut World, event: impl FnOnce() -> E) -> bool {
        let mut built = false;
        emit_listened(world, || {
            built = true;
            event()
        });

        built
    }

    #[test]
    fn the_new_events_are_never_built_while_no_plugin_listens() {
        let fixtures = Fixtures::new("unlistened-new").add("greeter", "greeter", GREETER, 0);
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        let batch = || EntitiesSpawned { scene_id: SceneId(3), entities: Vec::new() };
        let gone = || EntitiesDespawned { scene_id: SceneId(3), entities: Vec::new() };
        let line = || WorldChatSent { uid: UID, text: "hi".to_owned() };
        let claim = || MailClaimed { uid: UID, mail_ids: vec![1], items: Vec::new() };

        assert!(!built(&mut world, batch));
        assert!(!built(&mut world, gone));
        assert!(!built(&mut world, line));
        assert!(!built(&mut world, claim));
        #[cfg(feature = "feature-social")]
        assert!(!built(&mut world, || PrivateChatSent {
            uid: UID,
            to: Uid(2),
            text: "hi".into()
        }));
        #[cfg(feature = "feature-gacha")]
        assert!(!built(&mut world, || GachaPulled {
            uid: UID,
            schedule_id: 1,
            gacha_type: 301,
            items: Vec::new(),
            four_star_pity: 0,
            five_star_pity: 0,
        }));
    }

    #[test]
    fn an_entity_batch_names_each_entity_by_kind_and_config() {
        let world = World::new();
        let monster = PlacedEntity {
            id: EntityId::new(EntityCategory::Monster, 7).unwrap(),
            category: EntityCategory::Monster,
            type_id: 21_010_101,
            config: Some(ConfigRef {
                group: GroupId(133_003_001),
                config: ConfigId(1001),
            }),
        };
        let weather = PlacedEntity {
            id: EntityId::new(EntityCategory::Weather, 1).unwrap(),
            category: EntityCategory::Weather,
            type_id: 0,
            config: None,
        };
        let spawned = EntitiesSpawned {
            scene_id: SceneId(3),
            entities: vec![monster, weather],
        };
        let despawned = EntitiesDespawned { scene_id: SceneId(3), entities: vec![monster] };
        let monster_ref = format!(
            "EntityRef {{ entity-id: {}, kind: EntityKind::Monster, type-id: 21010101, group-id: \
             133003001, config-id: 1001 }}",
            monster.id.raw()
        );

        assert_eq!(
            debug(spawned.convert(&world)),
            format!(
                "Event::EntitySpawned(EntityBatch {{ scene-id: 3, entities: [{monster_ref}, EntityRef \
                 {{ entity-id: {}, kind: EntityKind::Other, type-id: 0, group-id: 0, config-id: 0 }}] }})",
                weather.id.raw()
            )
        );
        assert_eq!(
            debug(despawned.convert(&world)),
            format!(
                "Event::EntityDespawned(EntityBatch {{ scene-id: 3, entities: [{monster_ref}] }})"
            )
        );
    }

    #[test]
    fn a_sent_line_names_its_channel() {
        let world = World::new();
        let line = WorldChatSent { uid: UID, text: "hi".to_owned() };

        assert_eq!(
            debug(line.convert(&world)),
            "Event::ChatSent(ChatLine { uid: 10001, channel: ChatChannel::World, text: \"hi\" })"
        );
        #[cfg(feature = "feature-social")]
        assert_eq!(
            debug(PrivateChatSent { uid: UID, to: Uid(10_002), text: "hi".into() }.convert(&world)),
            "Event::ChatSent(ChatLine { uid: 10001, channel: ChatChannel::Private(10002), text: \"hi\" })"
        );
    }

    #[test]
    fn a_claim_lists_its_mails_and_items() {
        let world = World::new();
        let claimed = MailClaimed {
            uid: UID,
            mail_ids: vec![4, 5],
            items: vec![ItemCount { item: ItemId(202), count: 300 }],
        };

        assert_eq!(
            debug(claimed.convert(&world)),
            "Event::MailClaimed(MailClaim { uid: 10001, mail-ids: [4, 5], items: [ItemCount { item: 202, \
             count: 300 }] })"
        );
    }

    #[cfg(feature = "feature-gacha")]
    #[test]
    fn a_wish_counts_each_pull_once_with_its_pity() {
        let world = World::new();
        let pulled = GachaPulled {
            uid: UID,
            schedule_id: 9,
            gacha_type: 301,
            items: vec![ItemId(11_101), ItemId(11_101)],
            four_star_pity: 2,
            five_star_pity: 40,
        };

        assert_eq!(
            debug(pulled.convert(&world)),
            "Event::GachaPulled(GachaResult { uid: 10001, schedule-id: 9, gacha-type: 301, items: \
             [ItemCount { item: 11101, count: 1 }, ItemCount { item: 11101, count: 1 }], four-star-pity: 2, \
             five-star-pity: 40 })"
        );
    }
}
