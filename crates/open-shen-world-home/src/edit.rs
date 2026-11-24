//! Edit mode, its cooldowns, and applying a checked arrangement update.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::HomePreChangeEditModeNotify;
use open_shen_resources::ConstValues;
use open_shen_types::{Retcode, Uid, UnixMillis};

use crate::arrangement::SceneArrangement;
use crate::module::current_module;
use crate::root::home_root;
use crate::scenes::respawn_live;
use crate::validate::{ArrangementFacts, validate};
use crate::visitors::{HomeAction, require, visitors};

const HOME_CD_LIMIT: &str = "CONST_VALUE_HOME_CD_LIMIT";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditMode {
    #[default]
    Normal,
    /// `HomePreChangeEditModeNotify` sent, waiting for `HomeEnterEditModeFinishReq`.
    Entering,
    Editing,
}

/// Runtime only, on the root: official `is_in_edit_mode` and the two cooldown stamps.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditState {
    pub mode: EditMode,
    pub last_change: Option<UnixMillis>,
    pub last_update: Option<UnixMillis>,
}

/// Official `getHomeEditModeCD` and `getHomeFurnitureUpdateCD`, slots 0 and 1 in seconds.
pub fn cooldowns(consts: &ConstValues) -> (Duration, Duration) {
    let secs = |slot| u64::from(consts.u32_at(HOME_CD_LIMIT, slot).unwrap_or(0));
    (Duration::from_secs(secs(0)), Duration::from_secs(secs(1)))
}

/// `HomeChangeEditModeReq`: owner only; leaving outside edit mode is an official no-op success.
pub fn change_edit_mode(world: &mut World, uid: Uid, enter: bool) -> Result<(), Retcode> {
    require(world, uid, HomeAction::Edit)
        .map_err(|_| Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)?;
    let root = home_root(world).ok_or(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)?;
    let now = now(world);
    let state = *world.get::<EditState>(root).ok_or(Retcode::FAIL)?;
    let editing = state.mode != EditMode::Normal;
    if enter == editing {
        return if editing {
            Err(Retcode::HOME_IN_EDIT_MODE)
        } else {
            Ok(())
        };
    }
    if enter {
        if !visitors(world).is_empty() {
            return Err(Retcode::HOME_HAS_GUEST);
        }
        let (mode_cd, _) = cooldowns(&world.resource::<GameData>().0.item().const_values);
        if within(state.last_change, now, mode_cd) {
            return Err(Retcode::HOME_EDIT_MODE_CD);
        }
        set_mode(world, root, EditMode::Entering, now);
    } else {
        set_mode(world, root, EditMode::Normal, now);
        // Leaving edit mode brings back what entering hid: companions, animals and spirits.
        respawn_live(world);
    }
    let notify = HomePreChangeEditModeNotify {
        is_enter_edit_mode: enter,
        ..HomePreChangeEditModeNotify::default()
    };
    send(world, Recipient::World { except: None }, notify);
    crate::root::notify_basic_info(world, Recipient::Player(uid));
    let comfort = crate::comfort::info_notify(world);
    send(world, Recipient::Player(uid), comfort);
    Ok(())
}

/// `HomeEnterEditModeFinishReq`.
pub fn enter_finish(world: &mut World, uid: Uid) -> Result<(), Retcode> {
    require(world, uid, HomeAction::Edit)
        .map_err(|_| Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)?;
    let root = home_root(world).ok_or(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)?;
    let mut state = world.get_mut::<EditState>(root).ok_or(Retcode::FAIL)?;
    if state.mode != EditMode::Entering {
        return Err(Retcode::HOME_NOT_IN_EDIT_MODE);
    }
    state.mode = EditMode::Editing;
    Ok(())
}

/// The world half of `HomeUpdateArrangementInfoReq`'s check; `facts` come from the player side.
pub fn check_update(
    world: &World,
    uid: Uid,
    proposed: &SceneArrangement,
    facts: &ArrangementFacts,
) -> Result<(), Retcode> {
    require(world, uid, HomeAction::Edit)
        .map_err(|_| Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)?;
    let root = home_root(world).ok_or(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)?;
    let state = world.get::<EditState>(root).ok_or(Retcode::FAIL)?;
    if state.mode != EditMode::Editing {
        return Err(Retcode::HOME_NOT_IN_EDIT_MODE);
    }
    let data = world.resource::<GameData>().0.clone();
    let (_, update_cd) = cooldowns(&data.item().const_values);
    if within(state.last_update, now(world), update_cd) {
        return Err(Retcode::HOME_UPDATE_FURNITURE_CD);
    }
    let module = current_module(world).ok_or(Retcode::FAIL)?;
    let current = module
        .scenes
        .get(&proposed.scene_id)
        .ok_or(Retcode::HOME_CLIENT_PARAM_INVALID)?;
    validate(data.home(), data.scene(), module, current, proposed, facts)
        .map_err(|error| error.code)
}

/// Leaves edit mode without a request, as the owner leaving does.
pub(crate) fn end_edit_mode(world: &mut World) {
    let Some(root) = home_root(world) else {
        return;
    };
    let editing = world
        .get::<EditState>(root)
        .is_some_and(|state| state.mode != EditMode::Normal);
    if editing {
        let now = now(world);
        set_mode(world, root, EditMode::Normal, now);
        respawn_live(world);
    }
}

fn set_mode(world: &mut World, root: Entity, mode: EditMode, now: UnixMillis) {
    if let Some(mut state) = world.get_mut::<EditState>(root) {
        state.mode = mode;
        state.last_change = Some(now);
    }
}

fn now(world: &World) -> UnixMillis {
    world.resource::<WallClock>().now()
}

fn within(since: Option<UnixMillis>, now: UnixMillis, cooldown: Duration) -> bool {
    since.is_some_and(|since| now.0.saturating_sub(since.0) < cooldown.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{HomeBasicInfoNotify, HomeComfortInfoNotify};

    use super::*;
    use crate::module::choose_first_module;
    use crate::testing::{
        EXTERIOR, GUEST, OWNER, const_values, every_block, pack, scene_tables, world,
    };

    /// Scene rows only after the module is chosen, so `world()` still spawns no scene.
    fn edit_world() -> World {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        spawn_player(&mut world, OWNER).unwrap();
        let mut pack = pack();
        pack.set_scene(scene_tables());
        world.insert_resource(GameData(std::sync::Arc::new(pack)));
        world
    }

    fn mode(world: &World) -> EditMode {
        world
            .get::<EditState>(home_root(world).unwrap())
            .unwrap()
            .mode
    }

    fn advance(world: &mut World, secs: u64) {
        let now = world.resource::<WallClock>().now();
        world
            .resource_mut::<WallClock>()
            .set(UnixMillis(now.0 + secs * 1000));
    }

    fn facts(world: &World) -> ArrangementFacts {
        let module = current_module(world).unwrap();
        ArrangementFacts {
            owned_furniture: module.arrange_counts(),
            home_level: 1,
            entered_scenes: every_block(module),
            ..ArrangementFacts::default()
        }
    }

    #[test]
    fn cooldowns_come_from_the_home_cd_constant() {
        assert_eq!(
            cooldowns(&const_values()),
            (Duration::from_secs(10), Duration::from_secs(10))
        );
    }

    #[test]
    fn edit_mode_is_refused_with_visitors() {
        let mut world = edit_world();
        spawn_player(&mut world, GUEST).unwrap();

        assert_eq!(
            change_edit_mode(&mut world, OWNER, true),
            Err(Retcode::HOME_HAS_GUEST)
        );
        assert_eq!(
            change_edit_mode(&mut world, GUEST, true),
            Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)
        );
        assert_eq!(mode(&world), EditMode::Normal);
    }

    #[test]
    fn entering_edit_mode_sends_the_pre_change_notify_and_waits_for_finish() {
        let mut world = edit_world();

        change_edit_mode(&mut world, OWNER, true).unwrap();

        assert_eq!(mode(&world), EditMode::Entering);
        let sent = world.resource_mut::<Outbox>().take();
        let notify = HomePreChangeEditModeNotify::try_from(sent[0].packet.clone()).unwrap();
        assert!(notify.is_enter_edit_mode);
        enter_finish(&mut world, OWNER).unwrap();
        assert_eq!(mode(&world), EditMode::Editing);
    }

    #[test]
    fn changing_edit_mode_tells_the_owner_the_basic_and_comfort_info() {
        let mut world = edit_world();

        change_edit_mode(&mut world, OWNER, true).unwrap();

        let sent = world.resource_mut::<Outbox>().take();
        let to_owner = sent[1..]
            .iter()
            .all(|out| out.to == Recipient::Player(OWNER));
        let packets = sent.into_iter().map(|out| out.packet);
        let [_, basic, comfort] = packets.collect::<Vec<_>>().try_into().unwrap();
        let basic = HomeBasicInfoNotify::try_from(basic).unwrap();
        assert!(to_owner);
        assert!(basic.basic_info.unwrap().is_in_edit_mode);
        assert!(HomeComfortInfoNotify::try_from(comfort).is_ok());
    }

    #[test]
    fn the_pre_change_notify_goes_to_every_player_in_the_home() {
        let mut world = edit_world();
        change_edit_mode(&mut world, OWNER, true).unwrap();
        enter_finish(&mut world, OWNER).unwrap();
        spawn_player(&mut world, GUEST).unwrap();
        world.resource_mut::<Outbox>().take();

        change_edit_mode(&mut world, OWNER, false).unwrap();

        let sent = world.resource_mut::<Outbox>().take();
        let notify = HomePreChangeEditModeNotify::try_from(sent[0].packet.clone()).unwrap();
        assert!(!notify.is_enter_edit_mode);
        assert_eq!(sent[0].to, Recipient::World { except: None });
    }

    #[test]
    fn re_entering_edit_mode_inside_the_cooldown_is_refused() {
        let mut world = edit_world();
        change_edit_mode(&mut world, OWNER, true).unwrap();
        enter_finish(&mut world, OWNER).unwrap();
        advance(&mut world, 11);
        change_edit_mode(&mut world, OWNER, false).unwrap();

        assert_eq!(
            change_edit_mode(&mut world, OWNER, true),
            Err(Retcode::HOME_EDIT_MODE_CD)
        );
        advance(&mut world, 10);
        assert_eq!(change_edit_mode(&mut world, OWNER, true), Ok(()));
    }

    #[test]
    fn an_update_outside_edit_mode_is_refused() {
        let world = edit_world();
        let proposed = current_module(&world).unwrap().scenes[&EXTERIOR].clone();

        assert_eq!(
            check_update(&world, OWNER, &proposed, &facts(&world)),
            Err(Retcode::HOME_NOT_IN_EDIT_MODE)
        );
    }

    #[test]
    fn a_second_update_inside_the_cooldown_is_refused() {
        let mut world = edit_world();
        change_edit_mode(&mut world, OWNER, true).unwrap();
        enter_finish(&mut world, OWNER).unwrap();
        let proposed = current_module(&world).unwrap().scenes[&EXTERIOR].clone();
        check_update(&world, OWNER, &proposed, &facts(&world)).unwrap();
        crate::arrangement::apply(&mut world, proposed.clone()).unwrap();

        assert_eq!(
            check_update(&world, OWNER, &proposed, &facts(&world)),
            Err(Retcode::HOME_UPDATE_FURNITURE_CD)
        );
        advance(&mut world, 10);
        assert_eq!(
            check_update(&world, OWNER, &proposed, &facts(&world)),
            Ok(())
        );
    }
}
