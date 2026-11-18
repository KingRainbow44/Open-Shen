//! The avatar roster: obtaining avatars, the `Roster` index, the avatar save part and notifies.

mod info;
mod obtain;
mod persist;
pub mod props;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{AvatarId, Guid, SkillDepotId, UnixMillis};
use tracing::warn;

pub use info::{avatar_data_notify, avatar_info, notify_all};
pub use obtain::{AddNotify, ObtainOutcome, obtain};
pub use persist::AVATARS;

/// The game's `RANK_AVATAR`; a test pins it to the game's burst table.
const BURST_RANK: LoginRank = LoginRank(500);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarCore {
    pub level: u32,
    pub exp: u32,
    pub promote_level: u32,
    pub born: UnixMillis,
}

/// Only the current depot: per-depot skills wait for the depot rows' skill lists.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarDepots {
    pub current: SkillDepotId,
}

/// Player entity, runtime only: formal avatars the pack knows, by id, rebuilt on `Spawned`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster(BTreeMap<AvatarId, Entity>);

/// Player entity: the official `choose_avatar_guid`, set once at born and never moved.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChooseAvatar(pub Guid);

pub fn by_id(world: &World, player: Entity, avatar_id: AvatarId) -> Option<Entity> {
    world.get::<Roster>(player)?.0.get(&avatar_id).copied()
}

/// `None` for another player's avatar or one `Roster` hides.
pub fn by_guid(world: &World, player: Entity, guid: Guid) -> Option<Entity> {
    let avatar = world.get_resource::<GuidIndex>()?.get(guid)?;
    let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
    by_id(world, player, avatar_id).filter(|found| *found == avatar)
}

/// Formal avatars; 0 means the born screen has not been passed yet.
pub fn count(world: &World, player: Entity) -> usize {
    world
        .get::<Roster>(player)
        .map_or(0, |roster| roster.0.len())
}

pub fn choose_avatar(world: &World, player: Entity) -> Option<Guid> {
    world.get::<ChooseAvatar>(player).map(|choose| choose.0)
}

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.persist(AVATARS);
    registrar.on_player(PlayerPhase::Spawned, on_spawned);
    registrar.login_notify(BURST_RANK, notify_all);
}

/// A repeated avatar id keeps its lowest guid; ids the pack lacks stay saved but hidden.
fn on_spawned(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let mut loaded = loaded_avatars(world, player);
    loaded.sort_unstable_by_key(|(guid, ..)| *guid);
    let mut roster = Roster::default();
    for (guid, avatar_id, avatar) in loaded {
        if !data.avatar().avatars.contains(avatar_id) {
            warn!("avatar {guid} has id {}, which the pack lacks", avatar_id.0);
            continue;
        }
        if roster.0.contains_key(&avatar_id) {
            warn!("avatar {guid} repeats avatar id {}", avatar_id.0);
            continue;
        }
        roster.0.insert(avatar_id, avatar);
        info::write_scene_info(world, avatar);
        props::rebuild_base(world, avatar);
    }
    world.entity_mut(player).insert(roster);
}

fn loaded_avatars(world: &World, player: Entity) -> Vec<(Guid, AvatarId, Entity)> {
    let Some(children) = world.get::<Children>(player) else {
        return Vec::new();
    };
    let mut loaded = Vec::new();
    for child in children.iter().copied() {
        let object = world.entity(child);
        let (Some(avatar), Some(guid), true) = (
            object.get::<Avatar>(),
            object.get::<ObjectGuid>(),
            object.contains::<AvatarCore>(),
        ) else {
            continue;
        };
        loaded.push((guid.0, avatar.avatar_id, child));
    }
    loaded
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::basic::testing::{AETHER, Harness, NOW, OTHER_AVATAR, UID};

    #[test]
    fn the_burst_rank_matches_the_game_s_avatar_rank() {
        let burst = include_str!("../../../../src/open-shen-game/src/login/burst.rs");
        assert!(burst.contains("pub const RANK_AVATAR: LoginRank = LoginRank(500);"));
        assert_eq!(BURST_RANK, LoginRank(500));
    }

    #[test]
    fn a_repeated_avatar_id_keeps_the_lower_guid() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        for avatar_id in [OTHER_AVATAR, AETHER] {
            obtain(
                &mut harness.world,
                player,
                avatar_id,
                reason,
                AddNotify::Skip,
            );
        }
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let repeat = Avatar {
            avatar_id: OTHER_AVATAR,
        };
        harness.world.entity_mut(aether).insert(repeat);
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        assert_eq!(count(world, restored.player), 1);
        let kept = by_id(world, restored.player, OTHER_AVATAR).unwrap();
        let guid = world.get::<ObjectGuid>(kept).unwrap().0;
        assert_eq!(guid, Guid::new(UID, 1));
    }

    #[test]
    fn by_guid_finds_only_this_player_s_shown_avatars() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(&mut harness.world, player, AETHER, reason, AddNotify::Skip);
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };
        let aether = by_id(&harness.world, player, AETHER);
        assert_eq!(by_guid(&harness.world, player, guid), aether);
        assert_eq!(by_guid(&harness.world, player, Guid::new(UID, 9)), None);

        let other = harness
            .registry
            .restore_player(
                &mut harness.world,
                open_shen_types::Uid(10002),
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        assert_eq!(by_guid(&harness.world, other, guid), None);
    }
}
