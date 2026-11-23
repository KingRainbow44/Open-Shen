//! With world-play and feature-activity, the mist trial gallery's floor level at its start.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::mist_trial::{level, opening_schedule};
use open_shen_types::Uid;
use open_shen_world_ability::values::set_server_global_value;
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_play::{Gallery, GalleryKind, GalleryKindDef, register_gallery_kind};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::entities::TeamEntity;
use tracing::debug;

const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::MistTrial,
    init: |_, _| Ok(()),
    can_start: None,
    on_start: Some(on_start),
    on_stop: None,
    on_player_enter: None,
    fill_info: None,
    settle_detail: None,
    update_score: None,
    on_avatar_died: None,
};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| register_gallery_kind(world, DEF));
}

fn on_start(world: &mut World, gallery: Entity) {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return;
    };
    let (owner, scene) = (held.owner, held.scene);
    start_floor_level(world, owner, scene);
}

/// Official `MistTrialGallery::onStart`: the level row's key at 1 on the owner's team entity.
fn start_floor_level(world: &mut World, owner: Uid, scene: Entity) -> bool {
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return false;
    };
    let Some(dungeon) = world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.def.id)
    else {
        debug!("mist trial gallery started off a dungeon, no floor level");
        return false;
    };
    let Some(schedule) = opening_schedule(world, player) else {
        debug!("{owner} has no opening mist trial, no floor level in dungeon {dungeon}");
        return false;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = level(&data, schedule, dungeon) else {
        debug!("no mist trial level for schedule {schedule:?} and dungeon {dungeon}");
        return false;
    };
    let Some(team) = team_entity(world, owner, scene) else {
        debug!("{owner} has no team entity in the mist trial dungeon, no floor level");
        return false;
    };

    set_server_global_value(world, team, &row.server_global_value_key, 1.0)
}

pub(super) fn team_entity(world: &World, owner: Uid, scene: Entity) -> Option<Entity> {
    let mut teams = world.try_query::<(Entity, &TeamEntity, &InScene)>()?;
    teams
        .iter(world)
        .find(|(_, team, held)| team.owner == owner && held.scene == scene)
        .map(|(team, _, _)| team)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_feature_activity::{RawActivityEntry, apply_calendar};
    use open_shen_resources::{
        ActivityMistTrialLevelRow, ActivityTables, DungeonRow, DungeonTables, NewActivityRow,
        NewActivityType, ResourcePack, Table, TypeName, key_hash,
    };
    use open_shen_types::{DungeonId, EntityId, UnixMillis};
    use open_shen_world_ability::ServerGlobalValues;
    use open_shen_world_dungeon::DungeonDef;

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack};

    const OWNER: Uid = Uid(1);
    const MIST_TRIAL: u32 = 5114;
    const SCHEDULE: u32 = 5_114_001;
    const DUNGEON: DungeonId = DungeonId(8301);
    const OTHER_DUNGEON: DungeonId = DungeonId(8302);
    const KEY: &str = "SGV_ABILITY_Mist_Level";
    /// 2026-11-18 03:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DAY_MS: u64 = 86_400_000;

    struct Fixture {
        world: World,
        scene: Entity,
        team: Entity,
    }

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let mist_trial = NewActivityRow {
            activity_id: MIST_TRIAL,
            activity_type: TypeName::Known(NewActivityType::Misttrial),
            ..NewActivityRow::default()
        };
        let level = ActivityMistTrialLevelRow {
            id: 16,
            schedule_id: SCHEDULE,
            dungeon_id: DUNGEON,
            server_global_value_key: KEY.to_owned(),
        };
        pack.set_activity(ActivityTables {
            activities: Table::from_rows("activities", vec![mist_trial]).unwrap(),
            mist_trial_levels: Table::from_rows("levels", vec![level]).unwrap(),
            ..ActivityTables::default()
        });
        let dungeon = |id| DungeonRow {
            id,
            ..DungeonRow::default()
        };
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", vec![dungeon(DUNGEON), dungeon(OTHER_DUNGEON)])
                .unwrap(),
            ..DungeonTables::default()
        });
        pack
    }

    /// The owner restored, its team entity in a scene that is an instance of `dungeon`, if any.
    fn fixture(dungeon: Option<DungeonId>) -> Fixture {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(open_shen_feature_activity::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack()),
            now: NOW,
        };
        let mut world = registry.new_world(&init, &|_| {}).world;
        registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();

        let scene = world.spawn_empty().id();
        if let Some(dungeon) = dungeon {
            let def = DungeonDef::resolve(world.resource::<GameData>(), dungeon).unwrap();
            world
                .entity_mut(scene)
                .insert(DungeonScene::new(def, OWNER, None));
        }
        let in_scene = InScene {
            scene,
            id: EntityId::from_raw(0x0400_0001),
        };
        let team = world.spawn((TeamEntity { owner: OWNER }, in_scene)).id();

        Fixture { world, scene, team }
    }

    fn open_mist_trial(world: &mut World) {
        let entry = RawActivityEntry {
            id: SCHEDULE,
            ref_id: MIST_TRIAL,
            begin: NOW,
            end: UnixMillis(NOW.0 + DAY_MS),
            conditions: Vec::new(),
            payload: Vec::new(),
        };
        apply_calendar(world, 1, [entry]);
    }

    fn floor_level(fixture: &Fixture) -> Option<f32> {
        let values = fixture.world.get::<ServerGlobalValues>(fixture.team)?;
        values.get(key_hash(KEY))
    }

    #[test]
    fn the_start_sets_the_floor_level_on_the_owners_team() {
        let mut fixture = fixture(Some(DUNGEON));
        open_mist_trial(&mut fixture.world);

        assert!(start_floor_level(&mut fixture.world, OWNER, fixture.scene));
        assert_eq!(floor_level(&fixture), Some(1.0));
    }

    #[test]
    fn the_start_sets_nothing_without_the_activity_or_off_a_dungeon() {
        let mut fixture = fixture(Some(DUNGEON));
        assert!(!start_floor_level(&mut fixture.world, OWNER, fixture.scene));

        let mut off_dungeon = self::fixture(None);
        open_mist_trial(&mut off_dungeon.world);
        let scene = off_dungeon.scene;
        assert!(!start_floor_level(&mut off_dungeon.world, OWNER, scene));

        let mut no_row = self::fixture(Some(OTHER_DUNGEON));
        open_mist_trial(&mut no_row.world);
        let scene = no_row.scene;
        assert!(!start_floor_level(&mut no_row.world, OWNER, scene));

        assert_eq!(floor_level(&fixture), None);
        assert_eq!(floor_level(&off_dungeon), None);
        assert_eq!(floor_level(&no_row), None);
    }
}
