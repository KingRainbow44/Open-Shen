//! 055's `CUR_PHLOGISTON` prop shown on the owner's team entity, where the 7.2 phlogiston bar reads.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::prop;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_types::Uid;
use open_shen_world_ability::values::{seed_server_global_values, set_server_global_value};
use open_shen_world_scene::info::{InfoHooks, ServerEntity};
use open_shen_world_scene::team::entities::TeamEntity;

/// Slot 0 names the team entity's `SGV_` key the bar reads, `SGV_PlayerTeam_Phlogiston` in 7.2.
const TEAM_SGV_KEY: &str = "CONST_VALUE_PLAYER_PHLOGISTON_TEAM_SGV_KEY";

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().spawned.push(seed_team);
    });
    r.on_event(prop_changed);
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
    let Some(uid) = world.get::<PlayerUid>(event.player).map(|uid| uid.0) else {
        return;
    };

    for team in teams_of(world, uid) {
        set_server_global_value(world, team, &key, new as f32);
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

    let held = prop(world, player, PlayerProp::CurPhlogiston) as f32;
    seed_server_global_values(world, team, &BTreeMap::from([(key, held)]));
}

/// Without the const row nothing is shown, as the bar has no key to read.
fn team_key(world: &World) -> Option<String> {
    let data = &world.resource::<GameData>().0;
    data.item().const_values.get(TEAM_SGV_KEY)?.first().cloned()
}

fn teams_of(world: &World, uid: Uid) -> Vec<Entity> {
    let Some(mut teams) = world.try_query::<(Entity, &TeamEntity)>() else {
        return Vec::new();
    };
    teams
        .iter(world)
        .filter(|(_, team)| team.owner == uid)
        .map(|(team, _)| team)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::basic::set_prop;
    use open_shen_resources::{ConstValueRow, ConstValues, ItemTables, ResourcePack, key_hash};
    use open_shen_types::UnixMillis;
    use open_shen_world_ability::ServerGlobalValues;

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack};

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
            let parts = registry.new_world(&init, &|_| {});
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
            let routes = self.registry.routes();
            settle(
                &mut self.world,
                routes,
                &mut self.react,
                SettleLimits::default(),
            );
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
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", vec![key]).unwrap(),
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
    fn a_new_team_entity_starts_with_the_held_phlogiston() {
        let mut owner = Owner::spawned();
        owner.set_phlogiston(60);
        let team = owner.world.spawn(TeamEntity { owner: OWNER }).id();

        seed_team(&mut owner.world, team, ServerEntity::Team);

        assert_eq!(owner.shown(team), Some(60.0));
    }
}
