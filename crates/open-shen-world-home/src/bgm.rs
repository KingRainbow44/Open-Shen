//! The realm music: official `onHomeChangeBgmReq` and `checkHomeBgmUsable`.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::HomeChangeBgmNotify;
use open_shen_resources::HomeTables;
use open_shen_types::{Retcode, Uid};
use open_shen_world_scene::enter::ScenePresence;

use crate::arrangement::SceneArrangement;
use crate::edit::{EditMode, EditState};
use crate::module::{HomeModules, ModuleState, current_module};
use crate::root::{HomeUnlocks, home_root};
use crate::visitors::{HomeAction, require};

const CHANGE_BGM_FURNITURE: &str = "ChangeBgmFurniture";

/// Official `checkHomeBgmUsable`; `module` says whether `scene` is the exterior or the room.
pub fn check_bgm(
    tables: &HomeTables,
    unlocked: &BTreeSet<u32>,
    module: &ModuleState,
    scene: &SceneArrangement,
    bgm_id: u32,
) -> Result<(), Retcode> {
    if bgm_id == 0 {
        return Ok(());
    }

    let is_music_box = |id| {
        let row = tables.furniture.get(id);
        row.is_some_and(|row| row.special_furniture_type == CHANGE_BGM_FURNITURE)
    };
    if !scene.arrange_counts().into_keys().any(is_music_box) {
        return Err(Retcode::HOME_BGM_FURNITURE_NOT_FOUND);
    }

    let row = tables
        .bgms
        .get(bgm_id)
        .ok_or(Retcode::HOME_BGM_ID_NOT_FOUND)?;
    if !row.is_default_unlock && !unlocked.contains(&bgm_id) {
        return Err(Retcode::HOME_BGM_NOT_UNLOCKED);
    }

    let exterior_refuses = scene.scene_id == module.exterior && !row.is_world_scene_usable;
    let room_refuses = scene.scene_id == module.room_scene && !row.is_room_scene_usable;
    if exterior_refuses || room_refuses {
        return Err(Retcode::HOME_BGM_NOT_SUPPORT_BY_CUR_SCENE);
    }

    Ok(())
}

/// Official `onHomeChangeBgmReq`: the owner's scene takes the music, told to its players.
pub fn change_bgm(world: &mut World, uid: Uid, bgm_id: u32) -> Result<(), Retcode> {
    let root = home_root(world).ok_or(Retcode::HOME_PLAYER_NOT_IN_HOME_WORLD)?;
    require(world, uid, HomeAction::ChangeBgm)
        .map_err(|_| Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)?;
    let editing = world.get::<EditState>(root).map(|state| state.mode);
    if editing.is_some_and(|mode| mode != EditMode::Normal) {
        return Err(Retcode::HOME_IN_EDIT_MODE);
    }

    let player = world.resource::<PlayerIndex>().get(uid);
    let presence = player.and_then(|player| world.get::<ScenePresence>(player));
    let presence = *presence.ok_or(Retcode::CUR_SCENE_IS_NULL)?;
    let module = current_module(world).ok_or(Retcode::HOME_UNKOWN)?;
    let scene = module
        .scenes
        .get(&presence.scene_id)
        .ok_or(Retcode::HOME_PLAYER_NOT_IN_HOME_WORLD)?;

    let data = world.resource::<GameData>().0.clone();
    let unlocks = world.get::<HomeUnlocks>(root);
    let unlocked = unlocks
        .map(|unlocks| &unlocks.bgms)
        .cloned()
        .unwrap_or_default();
    check_bgm(data.home(), &unlocked, module, scene, bgm_id)?;

    let mut modules = world
        .get_mut::<HomeModules>(root)
        .ok_or(Retcode::HOME_UNKOWN)?;
    let current = modules.current.ok_or(Retcode::HOME_UNKOWN)?;
    let module = modules.modules.get_mut(&current);
    let scene = module.and_then(|module| module.scenes.get_mut(&presence.scene_id));
    scene.ok_or(Retcode::HOME_PLAYER_NOT_IN_HOME_WORLD)?.bgm_id = bgm_id;

    let notify = HomeChangeBgmNotify {
        bgm_id,
        ..HomeChangeBgmNotify::default()
    };
    let to = Recipient::Scene {
        scene: presence.scene,
        except: None,
    };
    send(world, to, notify);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_resources::Table;
    use open_shen_types::SceneId;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::module::choose_first_module;
    use crate::testing::{
        DEFAULT_BGM, EXTERIOR, EXTERIOR_ONLY_BGM, GUEST, LOCKED_BGM, MUSIC_BOX, OWNER, ROOM,
        ROOM_ONLY_BGM, piece, tables, world,
    };

    fn with_music_box() -> SceneArrangement {
        let mut scene = crate::testing::sample();
        let block = scene.blocks.get_mut(&1).unwrap();
        block.deployed.push(piece(MUSIC_BOX, 90));
        scene
    }

    fn module() -> ModuleState {
        ModuleState::new(&tables(), 1, 1).unwrap()
    }

    #[test]
    fn no_music_is_always_usable_even_without_a_music_box() {
        let scene = crate::testing::sample();

        let result = check_bgm(&tables(), &BTreeSet::new(), &module(), &scene, 0);

        assert_eq!(result, Ok(()));
    }

    #[test]
    fn a_scene_without_a_music_box_is_refused_any_music() {
        let scene = crate::testing::sample();

        let result = check_bgm(&tables(), &BTreeSet::new(), &module(), &scene, DEFAULT_BGM);

        assert_eq!(result, Err(Retcode::HOME_BGM_FURNITURE_NOT_FOUND));
    }

    #[test]
    fn music_missing_from_the_table_is_refused() {
        let unlocked = BTreeSet::from([999]);

        let result = check_bgm(&tables(), &unlocked, &module(), &with_music_box(), 999);

        assert_eq!(result, Err(Retcode::HOME_BGM_ID_NOT_FOUND));
    }

    #[test]
    fn locked_music_needs_its_unlock_and_default_music_is_open_to_all() {
        let (tables, module, scene) = (tables(), module(), with_music_box());
        let none = BTreeSet::new();
        let unlocked = BTreeSet::from([LOCKED_BGM]);

        let locked = check_bgm(&tables, &none, &module, &scene, LOCKED_BGM);
        let opened = check_bgm(&tables, &unlocked, &module, &scene, LOCKED_BGM);
        let default = check_bgm(&tables, &none, &module, &scene, DEFAULT_BGM);

        assert_eq!(locked, Err(Retcode::HOME_BGM_NOT_UNLOCKED));
        assert_eq!((opened, default), (Ok(()), Ok(())));
    }

    #[test]
    fn the_exterior_takes_only_music_its_row_allows_outside() {
        let (tables, module, none) = (tables(), module(), BTreeSet::new());
        let exterior = with_music_box();

        let room_only = check_bgm(&tables, &none, &module, &exterior, ROOM_ONLY_BGM);
        let exterior_only = check_bgm(&tables, &none, &module, &exterior, EXTERIOR_ONLY_BGM);

        assert_eq!(exterior.scene_id, module.exterior);
        assert_eq!(room_only, Err(Retcode::HOME_BGM_NOT_SUPPORT_BY_CUR_SCENE));
        assert_eq!(exterior_only, Ok(()));
    }

    #[test]
    fn the_room_takes_only_music_its_row_allows_indoors() {
        let (tables, module, none) = (tables(), module(), BTreeSet::new());
        let room = SceneArrangement {
            scene_id: module.room_scene,
            ..with_music_box()
        };

        let exterior_only = check_bgm(&tables, &none, &module, &room, EXTERIOR_ONLY_BGM);
        let room_only = check_bgm(&tables, &none, &module, &room, ROOM_ONLY_BGM);

        assert_eq!(
            exterior_only,
            Err(Retcode::HOME_BGM_NOT_SUPPORT_BY_CUR_SCENE)
        );
        assert_eq!(room_only, Ok(()));
    }

    #[test]
    fn a_locked_tune_is_refused_as_locked_before_the_scene_is_checked() {
        let (mut tables, module, none) = (tables(), module(), BTreeSet::new());
        let mut locked = tables.bgms.get(EXTERIOR_ONLY_BGM).unwrap().clone();
        locked.is_default_unlock = false;
        tables.bgms = Table::from_rows("bgms", vec![locked]).unwrap();
        let room = SceneArrangement {
            scene_id: module.room_scene,
            ..with_music_box()
        };

        let result = check_bgm(&tables, &none, &module, &room, EXTERIOR_ONLY_BGM);

        assert_eq!(result, Err(Retcode::HOME_BGM_NOT_UNLOCKED));
    }

    /// A home with a music box in the exterior and `uid` standing in it.
    fn music_world(uid: Uid) -> (World, Entity) {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        let module = modules.modules.get_mut(&1).unwrap();
        let exterior = module.scenes.get_mut(&EXTERIOR).unwrap();
        exterior
            .blocks
            .get_mut(&1)
            .unwrap()
            .deployed
            .push(piece(MUSIC_BOX, 90));

        let scene = world.spawn_empty().id();
        let player = spawn_player(&mut world, uid).unwrap();
        let presence = ScenePresence {
            scene,
            scene_id: EXTERIOR,
            kind: SceneKind::HomeWorld,
        };
        world.entity_mut(player).insert(presence);
        (world, scene)
    }

    fn bgm_of(world: &World, scene_id: SceneId) -> u32 {
        current_module(world).unwrap().scenes[&scene_id].bgm_id
    }

    #[test]
    fn the_owner_sets_the_music_of_their_scene_and_its_players_are_told() {
        let (mut world, scene) = music_world(OWNER);

        let result = change_bgm(&mut world, OWNER, DEFAULT_BGM);

        assert_eq!(result, Ok(()));
        assert_eq!(bgm_of(&world, EXTERIOR), DEFAULT_BGM);
        assert_eq!(bgm_of(&world, ROOM), 0);
        let sent = world.resource_mut::<Outbox>().take();
        let [entry] = sent.as_slice() else {
            panic!("one notify expected: {sent:?}");
        };
        let to_scene = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(entry.to, to_scene);
        let notify = HomeChangeBgmNotify::try_from(entry.packet.clone()).unwrap();
        assert_eq!(notify.bgm_id, DEFAULT_BGM);
    }

    #[test]
    fn a_visitor_and_an_owner_in_edit_mode_are_refused() {
        let (mut guest_world, _) = music_world(GUEST);
        let (mut owner_world, _) = music_world(OWNER);
        let root = home_root(&owner_world).unwrap();
        owner_world.get_mut::<EditState>(root).unwrap().mode = EditMode::Editing;

        let guest = change_bgm(&mut guest_world, GUEST, DEFAULT_BGM);
        let editing = change_bgm(&mut owner_world, OWNER, DEFAULT_BGM);

        assert_eq!(guest, Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD));
        assert_eq!(editing, Err(Retcode::HOME_IN_EDIT_MODE));
        assert_eq!(bgm_of(&owner_world, EXTERIOR), 0);
        assert!(owner_world.resource::<Outbox>().is_empty());
    }

    #[test]
    fn a_request_outside_a_home_is_refused_as_not_in_a_home_world() {
        let mut world = World::new();
        world.insert_resource(WorldOwner {
            uid: OWNER,
            kind: WorldKind::Big,
        });

        let result = change_bgm(&mut world, OWNER, DEFAULT_BGM);

        assert_eq!(result, Err(Retcode::HOME_PLAYER_NOT_IN_HOME_WORLD));
    }
}
