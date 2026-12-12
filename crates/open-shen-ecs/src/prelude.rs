//! Allowed `bevy_ecs` names plus our own.
//!
//! A hook imports `HookContext` and `DeferredWorld` itself.

pub use bevy_ecs::{
    change_detection::{DetectChanges, DetectChangesMut, Mut, Ref, Tick},
    component::Component,
    entity::Entity,
    entity_disabling::Disabled,
    hierarchy::{ChildOf, Children},
    query::{Added, Allow, AnyOf, Changed, Has, Or, With, Without},
    resource::Resource,
    schedule::{IntoScheduleConfigs, Schedule, ScheduleLabel, SystemSet},
    system::{Commands, In, Local, Query, Res, ResMut, Single, SystemId},
    world::{EntityRef, EntityWorldMut, World},
};

pub use crate::convert::{from_vector, to_vector};
pub use crate::ids::{
    GuidIndex, IdError, ObjectGuid, PlayerIndex, PlayerUid, owner_of, spawn_object, spawn_player,
};
pub use crate::listeners::{PluginListeners, emit_listened, listened};
pub use crate::motion::is_gliding;
pub use crate::outbox::{Outbound, Outbox, Recipient, send};
pub use crate::persist::{
    DirtyCx, LinkSlot, LoadCx, MigrateError, MigrationStep, PartError, PersistEntry, PersistError,
    PersistRegistry, PersistRegistryError, PersistScope, PreservedComponents, SaveCursor, SaveCx,
    SaveEnvelope, SaveNeed, SaveOutcome, SchemaVersion, StoredBlob, WorldRole, changed_on_entities,
    changed_on_objects, changed_on_root,
};
pub use crate::plugin::{
    DeclaredNode, Handler, HandlerCtx, LoginRank, PLUGIN_API, Phase, PlayerPhase, Plugin,
    ReactSchedule, Registrar, Registry, RegistryError, TickSchedule, WorldCommand, WorldExec,
    target_uid,
};
pub use crate::rng::WorldRng;
pub use crate::seam::{
    AbilitySource, ActiveTeam, Avatar, AvatarSceneInfo, Disconnected, EquipSummary, Equipment,
    EquippedBy, GrantedAbilities, GrantedTalent, GrantedTalents, LastPing, PlayerCard, PlayerLevel,
    PlayerRtt, PropMap, PropSource, PropSources, ProtocolVersion, SkillCooldown, SkillCooldowns,
    Stamina, StaminaValue, WorldLevel,
};
pub use crate::signal::{
    Event, GuardTrip, Intent, Routes, SettleLimits, SettleReport, SignalQueue, emit, request,
    settle,
};
pub use crate::time::clock::{
    ClockState, PausableClock, WallClock, WallClockRewound, WallClockShifted, advance_clocks,
    rewind_wall_clock,
};
pub use crate::time::timer::{
    Clock, Fired, Repeat, TimerError, TimerFn, TimerId, TimerSpec, Timers, cancel, fire_due,
    next_deadline, schedule,
};
pub use crate::world::{GameData, RegistryRef, WorldInit, WorldKind, WorldOwner, WorldParts};
