//! 055's `CUR_PHLOGISTON` prop on the owner's team entity, where the 7.2 phlogiston bar reads.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{prop, set_prop};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_world_ability::group::teams_of;
use open_shen_world_ability::values::{seed_server_global_values, set_server_global_value};
use open_shen_world_ability::{PhlogistonChange, PhlogistonChanged};
use open_shen_world_scene::info::{InfoHooks, ServerEntity};
use open_shen_world_scene::team::entities::TeamEntity;

/// Slot 0 names the team entity's `SGV_` key the bar reads, `SGV_PlayerTeam_Phlogiston` in 7.2.
const TEAM_SGV_KEY: &str = "CONST_VALUE_PLAYER_PHLOGISTON_TEAM_SGV_KEY";
const LIMIT: &str = "CONST_VALUE_PLAYER_PHLOGISTON_LIMIT";

/// On the player, runtime only: what `CurPhlogiston`, rounded up, holds past the exact value.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
struct PhlogistonOwed(f32);

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().spawned.push(seed_team);
    });
    r.on_event(prop_changed);
    r.on_event(phlogiston_changed);
}

fn phlogiston_changed(world: &mut World, event: &PhlogistonChanged) {
    let player = event.player;
    let data = world.resource::<GameData>().0.clone();
    let Some(limit) = data.item().const_values.u32(LIMIT) else {
        return;
    };
    let held = prop(world, player, PlayerProp::CurPhlogiston);
    let Some((next, owed)) = changed(held, owed(world, player), event.change, limit as f32) else {
        return;
    };
    let Ok(mut holder) = world.get_entity_mut(player) else {
        return;
    };

    holder.insert(PhlogistonOwed(owed));
    if next != held {
        set_prop(world, player, PlayerProp::CurPhlogiston, next);
        return;
    }

    let Some(key) = team_key(world) else {
        return;
    };
    for team in teams_of(world, player) {
        set_server_global_value(world, team, &key, shown(next, owed));
    }
}

/// The prop and what it owes after `change`, clamped to 0..`limit`; `None` if nothing moves.
fn changed(held: i64, owed: f32, change: PhlogistonChange, limit: f32) -> Option<(i64, f32)> {
    let exact = match change {
        PhlogistonChange::By(delta) if delta == 0.0 => return None,
        PhlogistonChange::By(delta) => held as f32 - owed + delta,
        PhlogistonChange::To(value) => value,
    };
    if !exact.is_finite() {
        return None;
    }

    let exact = exact.clamp(0.0, limit);
    let prop = exact.ceil();
    let next = (prop as i64, prop - exact);

    (next != (held, owed)).then_some(next)
}

/// Never below 0: a prop set to 0 elsewhere can still owe a fraction.
fn shown(held: i64, owed: f32) -> f32 {
    (held as f32 - owed).max(0.0)
}

fn owed(world: &World, player: Entity) -> f32 {
    world
        .get::<PhlogistonOwed>(player)
        .map_or(0.0, |owed| owed.0)
}

fn prop_changed(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::PropChanged {
        prop: PlayerProp::CurPhlogiston,
        new,
        ..
    } = event.kind
    else {
        return;
    };
    let Some(key) = team_key(world) else {
        return;
    };
    let shown = shown(new, owed(world, event.player));

    for team in teams_of(world, event.player) {
        set_server_global_value(world, team, &key, shown);
    }
}

/// Seeded, not notified: the team entity's appear carries its server global values.
fn seed_team(world: &mut World, team: Entity, kind: ServerEntity) {
    if kind != ServerEntity::Team {
        return;
    }
    let Some(owner) = world.get::<TeamEntity>(team).map(|team| team.owner) else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };
    let Some(key) = team_key(world) else {
        return;
    };

    let held = shown(
        prop(world, player, PlayerProp::CurPhlogiston),
        owed(world, player),
    );
    seed_server_global_values(world, team, &BTreeMap::from([(key, held)]));
}

/// Without the const row nothing is shown, as the bar has no key to read.
fn team_key(world: &World) -> Option<String> {
    let data = &world.resource::<GameData>().0;
    data.item().const_values.get(TEAM_SGV_KEY)?.first().cloned()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::game::{EnterSceneReadyReq, SceneInitFinishReq};
    use open_shen_resources::{ConstValueRow, ConstValues, ItemTables, ResourcePack, key_hash};
    use open_shen_types::{Uid, UnixMillis};
    use open_shen_world_ability::ServerGlobalValues;
    use open_shen_world_scene::enter::{LoginEnter, LoginEnterKind, begin_login_enter};

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack, scene_three_preset};
    use crate::seam::facts::tests::send_request;

    const OWNER: Uid = Uid(1);
    const KEY: &str = "SGV_PlayerTeam_Phlogiston";

    struct Owner {
        registry: Arc<Registry>,
        world: World,
        react: Schedule,
        player: Entity,
    }

    impl Owner {
        fn spawned() -> Self {
            let mut registrar = Registrar::new();
            registrar.add(crate::seam::PLUGIN);
            registrar.persist(LEVEL);
            let registry = Arc::new(registrar.finish().unwrap());
            let init = WorldInit {
                owner: OWNER,
                kind: WorldKind::Big,
                seed: 1,
                data: Arc::new(pack()),
                now: UnixMillis(1_000_000),
            };
            let preset = scene_three_preset("");
            let parts = registry.new_world(&init, &|world| preset.insert(world));
            let mut world = parts.world;
            let player = registry
                .restore_player(
                    &mut world,
                    OWNER,
                    &SaveEnvelope::default(),
                    WorldRole::Owner,
                )
                .unwrap();

            Self {
                registry,
                world,
                react: parts.react,
                player,
            }
        }

        fn set_phlogiston(&mut self, value: i64) {
            set_prop(
                &mut self.world,
                self.player,
                PlayerProp::CurPhlogiston,
                value,
            );
            self.settle();
        }

        fn change(&mut self, change: PhlogistonChange) {
            let player = self.player;
            emit(&mut self.world, PhlogistonChanged { player, change });
            self.settle();
        }

        fn held(&self) -> i64 {
            prop(&self.world, self.player, PlayerProp::CurPhlogiston)
        }

        fn settle(&mut self) {
            let routes = self.registry.routes();
            settle(
                &mut self.world,
                routes,
                &mut self.react,
                SettleLimits::default(),
            );
        }

        /// A fresh login entry up to `SceneInitFinishReq`, which joins the scene.
        fn enter_scene(&mut self) {
            let login = LoginEnter {
                kind: LoginEnterKind::Fresh,
            };
            let token = begin_login_enter(&mut self.world, self.player, login)
                .unwrap()
                .0;

            let ready = EnterSceneReadyReq {
                enter_scene_token: token,
                ..EnterSceneReadyReq::default()
            };
            let init = SceneInitFinishReq {
                enter_scene_token: token,
                ..SceneInitFinishReq::default()
            };
            send_request(&mut self.world, &self.registry, OWNER, ready.into());
            send_request(&mut self.world, &self.registry, OWNER, init.into());
        }

        fn shown(&self, team: Entity) -> Option<f32> {
            let values = self.world.get::<ServerGlobalValues>(team)?;
            values.get(key_hash(KEY))
        }
    }

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let key = ConstValueRow {
            name: TEAM_SGV_KEY.to_owned(),
            value: vec![KEY.to_owned()],
        };
        let limit = ConstValueRow {
            name: LIMIT.to_owned(),
            value: vec!["100".to_owned()],
        };
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", vec![key, limit]).unwrap(),
            ..ItemTables::default()
        });
        pack
    }

    #[test]
    fn a_phlogiston_change_shows_on_the_owners_team_entity() {
        let mut owner = Owner::spawned();
        let team = owner.world.spawn(TeamEntity { owner: OWNER }).id();
        let other = owner.world.spawn(TeamEntity { owner: Uid(2) }).id();

        owner.set_phlogiston(40);

        assert_eq!(owner.shown(team), Some(40.0));
        assert_eq!(owner.shown(other), None);
    }

    #[test]
    fn a_scene_entry_spawns_the_team_entity_with_the_held_phlogiston() {
        let mut owner = Owner::spawned();
        owner.set_phlogiston(60);

        owner.enter_scene();

        let teams = teams_of(&owner.world, owner.player);
        assert_eq!(teams.len(), 1);
        assert_eq!(owner.shown(teams[0]), Some(60.0));
    }

    #[test]
    fn a_spend_lowers_the_prop_by_whole_units_and_shows_the_exact_value() {
        let mut owner = Owner::spawned();
        let team = owner.world.spawn(TeamEntity { owner: OWNER }).id();
        owner.set_phlogiston(40);

        owner.change(PhlogistonChange::By(-0.75));
        let first = (owner.held(), owner.shown(team));
        owner.change(PhlogistonChange::By(-0.75));

        assert_eq!(first, (40, Some(39.25)));
        assert_eq!((owner.held(), owner.shown(team)), (39, Some(38.5)));
    }

    #[test]
    fn a_change_stays_between_zero_and_the_limit() {
        let by = PhlogistonChange::By;

        assert_eq!(changed(1, 0.0, by(-5.0), 100.0), Some((0, 0.0)));
        assert_eq!(changed(90, 0.5, by(30.0), 100.0), Some((100, 0.0)));
        assert_eq!(
            changed(10, 0.5, PhlogistonChange::To(4.0), 100.0),
            Some((4, 0.0))
        );
        assert_eq!(changed(10, 0.0, by(-0.25), 100.0), Some((10, 0.25)));
    }

    #[test]
    fn a_change_that_moves_nothing_or_is_not_finite_is_dropped() {
        let (by, to) = (PhlogistonChange::By, PhlogistonChange::To);

        assert_eq!(changed(40, 0.1, by(0.0), 100.0), None);
        assert_eq!(changed(100, 0.0, by(2.0), 100.0), None);
        assert_eq!(changed(0, 0.0, by(-2.0), 100.0), None);
        assert_eq!(changed(40, 0.0, to(40.0), 100.0), None);
        assert_eq!(changed(40, 0.0, by(f32::NAN), 100.0), None);
        assert_eq!(changed(40, 0.0, by(f32::NEG_INFINITY), 100.0), None);
        assert_eq!(changed(40, 0.0, to(f32::INFINITY), 100.0), None);
    }

    #[test]
    fn the_shown_value_never_drops_below_zero() {
        let mut owner = Owner::spawned();
        let team = owner.world.spawn(TeamEntity { owner: OWNER }).id();
        owner.set_phlogiston(40);
        owner.change(PhlogistonChange::By(-0.75));

        owner.set_phlogiston(0);

        assert_eq!(owner.shown(team), Some(0.0));
    }

    #[test]
    fn a_change_for_a_despawned_player_is_dropped() {
        let mut owner = Owner::spawned();
        let player = owner.player;
        emit(
            &mut owner.world,
            PhlogistonChanged {
                player,
                change: PhlogistonChange::By(-1.0),
            },
        );

        owner.world.despawn(player);
        owner.settle();

        assert!(owner.world.get_entity(player).is_err());
    }
}
