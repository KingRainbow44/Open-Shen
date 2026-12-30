//! The party's moon phase and Hexenzirkel level, for the client and its team entity.

use open_shen_ecs::prelude::*;
use open_shen_player_core::team::counters::{Blessing, notify_counters};
use open_shen_player_quest::exec::moon_blessing::{is_moon_blessed, take_ended_blessing};
use open_shen_player_quest::intent::RefreshMoonPhase;
use open_shen_resources::key_hash;
use open_shen_world_ability::grant::group::teams_of;
use open_shen_world_ability::{
    BlessedGroundChanged, ServerGlobalValues, on_blessed_ground, set_server_global_value,
};
use open_shen_world_scene::enter::{ScenePresence, is_entering};
use open_shen_world_scene::events::{SceneInitFinished, SceneTeamChanged, TransferFinished};
use open_shen_world_scene::team::entities::TeamEntity;
use open_shen_world_scene::team::on_field;

/// `MOON_PHASE_CONST_VALUE_MOON_PHASE_TYPE_SGV_KEY` and `_LEVEL_SGV_KEY`, on the team entity.
const TYPE_KEY: &str = "SGV_MoonPhaseType";
const LEVEL_KEY: &str = "SGV_MoonPhaseLevel";

/// `HexenzirkelOverallExcelConfigData`'s key, on the team entity.
const HEXENZIRKEL_KEY: &str = "SGV_HexenzirkelLevel";

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_event(scene_init_finished);
    r.on_event(scene_team_changed);
    r.on_event(transfer_finished);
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

/// Tells of a blessing that ran out while the player was away or on a loading screen.
fn transfer_finished(world: &mut World, event: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    if take_ended_blessing(world, player) {
        tell(world, player, Blessing::RanOut);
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
    if let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) {
        refresh(world, player);
    }
}

/// Tells the counters again after a change the team itself did not see.
pub(super) fn refresh(world: &mut World, player: Entity) {
    let is_in_scene = world.get::<ScenePresence>(player).is_some() && !is_entering(world, player);
    let ran_out = is_in_scene && take_ended_blessing(world, player);
    let otherwise = if ran_out {
        Blessing::RanOut
    } else {
        Blessing::None
    };
    tell(world, player, otherwise);
}

/// `otherwise` is what the client is told unless the blessing works here and now.
fn tell(world: &mut World, player: Entity, otherwise: Blessing) {
    let teams = teams_of(world, player);
    let works =
        is_moon_blessed(world, player) && teams.iter().any(|team| on_blessed_ground(world, *team));
    let blessing = if works { Blessing::Working } else { otherwise };

    // `ActiveTeam` still lists the avatars co-op cut from the field.
    let field = on_field(world, player);
    let counters = notify_counters(world, player, &field, blessing);
    let phase = counters.moon_phase;
    for team in teams {
        set_changed(world, team, TYPE_KEY, phase.kind as f32);
        set_changed(world, team, LEVEL_KEY, phase.level as f32);
        set_changed(world, team, HEXENZIRKEL_KEY, counters.hexenzirkel as f32);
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

    use open_shen_player_core::avatar::{AvatarDepots, ProudSkillId};
    use open_shen_player_core::event::{PlayerEventKind, emit_player};
    use open_shen_player_core::team::active_avatars;
    use open_shen_player_core::team::counters::TeamCounterAvatars;
    use open_shen_player_quest::exec::state::ExecState;
    use open_shen_proto::Packet;
    use open_shen_types::{SceneId, Uid, UnixMillis};
    use open_shen_world_scene::enter::TransferReason;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::team::OnField;

    use super::*;
    use crate::coop::testing;
    use crate::runtime::testing::{LEVEL, fixture_pack, scene_three_preset};
    use crate::seam::facts::tests::{ANEMO, ELECTRO, HYDRO, PYRO, field_team, resonance_pack};

    const OWNER: Uid = Uid(1);
    const PASSIVE: ProudSkillId = ProudSkillId(225101);

    fn open_passive(world: &mut World, avatar: Entity) {
        let mut depots = world.get_mut::<AvatarDepots>(avatar).unwrap();
        let current = depots.current;
        let state = depots.depots.entry(current).or_default();
        state.inherent_proud.insert(PASSIVE);
    }

    #[test]
    fn a_scene_entry_puts_the_party_s_own_counters_on_its_team_entity() {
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
        let shown = [TYPE_KEY, LEVEL_KEY, HEXENZIRKEL_KEY].map(|key| values.get(key_hash(key)));
        assert_eq!(shown, [Some(10000.0), Some(0.0), Some(0.0)]);
    }

    #[test]
    fn a_team_cut_for_co_op_counts_only_the_avatars_left_on_the_field() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, OWNER);
        world.insert_resource(GameData(resonance_pack()));
        let player = testing::player(&mut world, &registry, OWNER, SceneKind::BigWorld);
        let ids = [PYRO, HYDRO, ELECTRO, ANEMO];
        let team = field_team(&mut world, &registry, player, &ids);
        for avatar in &team[1..] {
            open_passive(&mut world, *avatar);
        }

        world.insert_resource(TeamCounterAvatars {
            moon_phase: [ELECTRO, ANEMO].into(),
            hexenzirkel: [PASSIVE].into(),
        });
        let entity = world.spawn(TeamEntity { owner: OWNER }).id();
        let levels = |world: &World| {
            let values = world.get::<ServerGlobalValues>(entity).unwrap();
            [LEVEL_KEY, HEXENZIRKEL_KEY].map(|key| values.get(key_hash(key)))
        };

        scene_team_changed(&mut world, &SceneTeamChanged { uid: OWNER });
        let whole = levels(&world);
        for cut in &team[2..] {
            world.entity_mut(*cut).remove::<OnField>();
        }
        scene_team_changed(&mut world, &SceneTeamChanged { uid: OWNER });

        assert_eq!(active_avatars(&world, player), team);
        assert_eq!(whole, [Some(2.0), Some(2.0)]);
        assert_eq!(levels(&world), [Some(0.0), Some(1.0)]);
    }

    /// How often the client was told that the blessing has faded.
    fn told_faded(world: &mut World) -> usize {
        let sent = testing::sent(world).into_iter();
        let faded = sent.filter(|(_, packet)| match packet {
            Packet::TeamMoonPhaseChangeNotify(notify) => {
                notify.is_activate_damselette_free_moon_phase
            }
            _ => false,
        });

        faded.count()
    }

    #[test]
    fn a_blessing_that_ran_out_offline_is_told_once_the_player_stands_in_the_scene() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, OWNER);
        let envelope = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, OWNER, &envelope, WorldRole::Owner)
            .unwrap();
        world.entity_mut(player).insert(ExecState {
            moon_blessing_until: UnixMillis(1),
            ..ExecState::default()
        });
        let mut react = registry.build_react();
        let mut settled = |world: &mut World| {
            settle(
                world,
                registry.routes(),
                &mut react,
                SettleLimits::default(),
            );
            told_faded(world)
        };

        emit_player(
            &mut world,
            player,
            PlayerEventKind::DailyRefresh { boundaries: 1 },
        );
        let loading = settled(&mut world);
        let entered = [(); 2].map(|()| {
            let finished = TransferFinished {
                uid: OWNER,
                scene_id: SceneId(3),
                reason: TransferReason::Login,
            };
            emit(&mut world, finished);
            settled(&mut world)
        });

        assert_eq!((loading, entered), (0, [1, 0]));
    }
}
