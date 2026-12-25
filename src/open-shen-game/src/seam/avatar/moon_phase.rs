//! The party's moon phase: its own Moonsign characters, or the Damselette's blessing on its ground.

use open_shen_ecs::prelude::*;
use open_shen_player_core::team::counters::{Blessing, notify_counters};
use open_shen_player_quest::exec::moon_blessing::is_moon_blessed;
use open_shen_player_quest::intent::{MoonBlessing, RefreshMoonPhase};
use open_shen_resources::key_hash;
use open_shen_world_ability::grant::group::teams_of;
use open_shen_world_ability::{
    BlessedGroundChanged, ServerGlobalValues, on_blessed_ground, set_server_global_value,
};
use open_shen_world_scene::events::{SceneInitFinished, SceneTeamChanged};
use open_shen_world_scene::team::entities::TeamEntity;

/// `MOON_PHASE_CONST_VALUE_MOON_PHASE_TYPE_SGV_KEY` and `_LEVEL_SGV_KEY`, on the team entity.
const TYPE_KEY: &str = "SGV_MoonPhaseType";
const LEVEL_KEY: &str = "SGV_MoonPhaseLevel";

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_event(scene_init_finished);
    r.on_event(scene_team_changed);
    r.on_event(blessed_ground_changed);
    r.on_intent(refresh_moon_phase);
}

fn scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        tell(world, player, Blessing::None);
    }
}

fn scene_team_changed(world: &mut World, event: &SceneTeamChanged) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        tell(world, player, Blessing::None);
    }
}

/// Only a blessed player has a phase the ground changes.
fn blessed_ground_changed(world: &mut World, event: &BlessedGroundChanged) {
    let owner = world.get::<TeamEntity>(event.team).map(|team| team.owner);
    let Some(player) = owner.and_then(|owner| world.resource::<PlayerIndex>().get(owner)) else {
        return;
    };

    if is_moon_blessed(world, player) {
        tell(world, player, Blessing::None);
    }
}

fn refresh_moon_phase(world: &mut World, intent: RefreshMoonPhase) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let otherwise = match intent.blessing {
        MoonBlessing::Given => Blessing::None,
        MoonBlessing::RanOut => Blessing::RanOut,
    };
    tell(world, player, otherwise);
}

/// `otherwise` is what the client is told unless the blessing works here and now.
fn tell(world: &mut World, player: Entity, otherwise: Blessing) {
    let teams = teams_of(world, player);
    let works =
        is_moon_blessed(world, player) && teams.iter().any(|team| on_blessed_ground(world, *team));
    let blessing = if works { Blessing::Working } else { otherwise };

    let phase = notify_counters(world, player, blessing);
    for team in teams {
        set_changed(world, team, TYPE_KEY, phase.kind as f32);
        set_changed(world, team, LEVEL_KEY, phase.level as f32);
    }
}

fn set_changed(world: &mut World, team: Entity, key: &str, value: f32) {
    let held = world.get::<ServerGlobalValues>(team);
    if held.and_then(|values| values.get(key_hash(key))) != Some(value) {
        set_server_global_value(world, team, key, value);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_types::{SceneId, Uid, UnixMillis};

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack, scene_three_preset};

    const OWNER: Uid = Uid(1);

    #[test]
    fn a_scene_entry_puts_the_party_s_own_phase_on_its_team_entity() {
        let mut registrar = Registrar::new();
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(fixture_pack()),
            now: UnixMillis(1_000_000),
        };
        let preset = scene_three_preset("");
        let mut world = registry
            .new_world(&init, &|world| preset.insert(world))
            .world;
        registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        let team = world.spawn(TeamEntity { owner: OWNER }).id();

        scene_init_finished(
            &mut world,
            &SceneInitFinished { uid: OWNER, scene_id: SceneId(3) },
        );

        let values = world.get::<ServerGlobalValues>(team).unwrap();
        let shown = [TYPE_KEY, LEVEL_KEY].map(|key| values.get(key_hash(key)));
        assert_eq!(shown, [Some(10000.0), Some(0.0)]);
    }
}
