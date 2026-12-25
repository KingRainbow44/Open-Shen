//! The arena: its two galleries, and the gadgets and the boss its group script places.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::MonsterBornType;
use open_shen_resources::LeyLineFightMonster;
use open_shen_types::{ConfigId, GroupId, SceneId, Uid};
use open_shen_world_gadget::SceneReviseLevel;
use open_shen_world_gadget::gadget::state::set_state;
use open_shen_world_group::error::GroupError;
use open_shen_world_group::find_or_load_group;
use open_shen_world_group::group::{Group, GroupMembers, MemberKind};
use open_shen_world_group::spawn::{
    RemoveMode, SpawnSource, remove_member, spawn_member_with_values,
};
use open_shen_world_play::PlayError;
use open_shen_world_play::gallery::{
    GalleryId, GalleryTimes, SceneGalleries, StopReason, find, start_timed, stop,
};
use open_shen_world_scene::scene::SceneRoot;
use tracing::warn;

const PREPARE_GALLERY: &str = "GALLERY_TYPE_LEY_LINE_CHALLENGE_PREPARE";
const BATTLE_GALLERY: &str = "GALLERY_TYPE_LEY_LINE_CHALLENGE_BATTLE";

/// The cage's countdown before the boss appears.
const COUNTDOWN_SECS: u32 = 5;

/// The gadget state of a claimed blossom.
const OPENED: u32 = 1;

/// The arena's own config ids, the same in all three groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prop {
    /// Opens the round page.
    Key,
    /// Holds the player at the born point until the battle starts.
    Cage,
    /// Out once every battlefield is won.
    Exit,
    /// Opens the artifact claim a win still owes.
    Blossom,
}

impl Prop {
    pub(super) const fn config_id(self) -> ConfigId {
        ConfigId(match self {
            Self::Key => 1001,
            Self::Cage => 1007,
            Self::Exit => 1011,
            Self::Blossom => 1002,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Arena {
    prepare: GalleryId,
    pub(super) battle: GalleryId,
    /// The group both galleries name.
    pub(super) group: GroupId,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum PlaceError {
    #[error("group {0} does not load")]
    NoGroup(GroupId),
    #[error("group {group} has no {kind:?} {config}")]
    NoEntry {
        group: GroupId,
        kind: MemberKind,
        config: ConfigId,
    },
    #[error(transparent)]
    Group(#[from] GroupError),
}

pub(super) fn arena_of(world: &World, scene: Entity) -> Option<Arena> {
    let scene_id: SceneId = world.get::<SceneRoot>(scene)?.id;
    let galleries = &world.resource::<GameData>().0.dungeon().galleries;
    let gallery = |kind: &str| {
        galleries
            .iter()
            .find(|row| row.scene_id == scene_id && row.gallery_type == kind)
    };
    let battle = gallery(BATTLE_GALLERY)?;

    Some(Arena {
        prepare: GalleryId(gallery(PREPARE_GALLERY)?.id),
        battle: GalleryId(battle.id),
        group: battle.control_group_id,
    })
}

impl Arena {
    pub(super) fn start_prepare(
        self,
        world: &mut World,
        scene: Entity,
        owner: Uid,
    ) -> Result<(), PlayError> {
        if find(world, scene, self.prepare).is_some() {
            return Ok(());
        }

        let times = GalleryTimes { prepare_secs: 0, duration_secs: 0 };

        start_timed(world, scene, self.prepare, vec![owner], times).map(|_| ())
    }

    /// The countdown, then the battle for `limit_secs`.
    pub(super) fn start_battle(
        self,
        world: &mut World,
        scene: Entity,
        owner: Uid,
        limit_secs: u32,
    ) -> Result<(), PlayError> {
        let times = GalleryTimes {
            prepare_secs: COUNTDOWN_SECS,
            duration_secs: limit_secs,
        };

        start_timed(world, scene, self.battle, vec![owner], times).map(|_| ())
    }

    pub(super) fn stop_all(self, world: &mut World, scene: Entity, battle: StopReason) {
        for (id, reason) in [(self.prepare, StopReason::Finished), (self.battle, battle)] {
            if let Some(gallery) = find(world, scene, id) {
                stop(world, gallery, reason, false);
            }
        }
    }

    pub(super) fn place(self, world: &mut World, scene: Entity, prop: Prop) {
        if let Err(error) = self.try_place(world, scene, prop) {
            warn!("the Stygian Onslaught arena has no {prop:?}: {error}");
        }
    }

    fn try_place(self, world: &mut World, scene: Entity, prop: Prop) -> Result<(), PlaceError> {
        let (kind, config) = (MemberKind::Gadget, prop.config_id());
        let group = self.load(world, scene)?;
        if member(world, group, kind, config).is_some() {
            return Ok(());
        }

        let script = world.get::<Group>(group).and_then(|held| {
            let mut gadgets = held.script.gadgets.iter();
            gadgets.find(|script| script.config_id == config).cloned()
        });
        let script = script.ok_or(PlaceError::NoEntry { group: self.group, kind, config })?;
        let source = SpawnSource::Gadget(&script);
        spawn_member_with_values(world, group, script.level, source, &BTreeMap::new())?;

        Ok(())
    }

    pub(super) fn take(self, world: &mut World, scene: Entity, prop: Prop) {
        if let Some(placed) = self.placed(world, scene, prop) {
            remove_member(world, placed, RemoveMode::Silent);
        }
    }

    fn placed(self, world: &mut World, scene: Entity, prop: Prop) -> Option<Entity> {
        let group = open_shen_world_group::find_group(world, scene, self.group)?;

        member(world, group, MemberKind::Gadget, prop.config_id())
    }

    pub(super) fn open_blossom(self, world: &mut World, scene: Entity) {
        let Some(blossom) = self.placed(world, scene, Prop::Blossom) else {
            return;
        };
        if let Err(error) = set_state(world, blossom, OPENED) {
            warn!("the claimed blossom doesn't open: {error}");
        }
    }

    /// The monster's own entry in the group, whose stance and AI are its, else the spot's.
    pub(super) fn place_boss(
        self,
        world: &mut World,
        scene: Entity,
        boss: &LeyLineFightMonster,
    ) -> Result<(), PlaceError> {
        let (kind, config) = (MemberKind::Monster, boss.config_id);
        let group = self.load(world, scene)?;
        let script = world.get::<Group>(group).and_then(|held| {
            let monsters = &held.script.monsters;
            let own = monsters
                .iter()
                .find(|script| script.monster_id == boss.monster_id);
            let spot = monsters.iter().find(|script| script.config_id == config);
            own.or(spot).cloned()
        });
        let mut script = script.ok_or(PlaceError::NoEntry { group: self.group, kind, config })?;

        script.config_id = config;
        script.monster_id = boss.monster_id;
        // The spawn adds the dungeon's revise level, which the row's level already holds.
        let revise = world.get::<SceneReviseLevel>(scene);
        script.level = boss
            .level
            .saturating_sub(revise.map_or(0, |revise| revise.0));
        script.affix.clone_from(&boss.affix_ids);

        let source = SpawnSource::ScriptMonster {
            script: &script,
            born: MonsterBornType::NONE,
            level_route_id: 0,
        };
        spawn_member_with_values(world, group, script.level, source, &BTreeMap::new())?;

        Ok(())
    }

    fn load(self, world: &mut World, scene: Entity) -> Result<Entity, PlaceError> {
        find_or_load_group(world, scene, self.group).ok_or(PlaceError::NoGroup(self.group))
    }
}

fn member(world: &World, group: Entity, kind: MemberKind, config: ConfigId) -> Option<Entity> {
    world.get::<GroupMembers>(group)?.get(kind, config)
}

/// Whichever of the two runs.
pub(super) fn running_gallery(world: &World, scene: Entity) -> Option<Entity> {
    world
        .get::<SceneGalleries>(scene)?
        .0
        .values()
        .copied()
        .next()
}
