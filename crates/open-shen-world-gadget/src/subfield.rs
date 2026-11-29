//! Subfield drops, official `dropSubfield`: an ore vein's chunks, a gadget's or monster's drop.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{ActionParams, ConfigAction, SubfieldEntityType};
use open_shen_types::{DropId, Uid};
use open_shen_world_ability::{ExecCtx, ExecError};
use open_shen_world_combat::CreatureLevel;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::players_in_scene;
use tracing::debug;

use crate::error::SubfieldError;
use crate::gadget::Gadget;
use crate::guest_ban::{GuestBanDrop, drop_players};
use crate::monster::Monster;
use crate::trifle::{DropOrigin, drop_origin};

/// One subfield drop, rolled once for each owner by the seam.
#[derive(Clone, Debug, PartialEq)]
pub struct SubfieldDropped {
    /// `owner` is the first of `owners`; the seam lands a copy for each.
    pub origin: DropOrigin,
    pub drop: DropId,
    /// The entity's scene players, less guests the script bans: the surround range is unrecovered.
    pub owners: Vec<Uid>,
}

impl Event for SubfieldDropped {}

/// Official `subfield_drop_num_`: the subfield drops this entity has made.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SubfieldDropCount(pub u32);

/// Official `Creature::internalDropSubfield`, without the per-player daily count.
pub fn drop_subfield(world: &mut World, entity: Entity, name: &str) -> Result<(), SubfieldError> {
    let (kind, id) = subfield_entity(world, entity).ok_or(SubfieldError::NotACreature(entity))?;
    let data = world.resource::<GameData>().0.clone();
    let subfields = &data.drops().subfields;
    let row = subfields
        .entity(kind, id)
        .ok_or(SubfieldError::NoRow(kind, id))?;

    let dropped = world
        .get::<SubfieldDropCount>(entity)
        .map_or(0, |count| count.0);
    if dropped >= row.max_count {
        return Err(SubfieldError::MaxCount(kind, id, row.max_count));
    }

    let scene = world
        .get::<InScene>(entity)
        .ok_or(SubfieldError::NotInScene(entity))?
        .scene;
    // Official `getDropSurroundPlayers` has a range we never recovered; the scene is its superset.
    let players = players_in_scene(world, scene);
    let ban = match kind {
        SubfieldEntityType::Monster => GuestBanDrop::MONSTER_SUBFIELD,
        SubfieldEntityType::Gadget => GuestBanDrop::GADGET_SUBFIELD,
    };
    let owners = drop_players(world, entity, ban, players);
    if owners.is_empty() {
        return Ok(());
    }

    let reason = ActionReasonType::SUBFIELD_DROP;
    let mut origin =
        drop_origin(world, entity, owners[0], reason).ok_or(SubfieldError::NotInScene(entity))?;
    let subfield = row
        .subfield(name)
        .ok_or_else(|| SubfieldError::NoSubfield(kind, id, name.to_owned()))?;

    // An HP-less gadget carries no level here; official keeps its spawn level.
    let level = world
        .get::<CreatureLevel>(entity)
        .map_or(1, |level| level.0);
    match subfields.drop_id(subfield, level) {
        Some((drop, item_limit)) => {
            origin.item_limit = item_limit;
            emit(
                world,
                SubfieldDropped {
                    origin,
                    drop,
                    owners,
                },
            );
        }
        None => debug!("subfield {name} of {kind:?} {id} has no drop at level {level}"),
    }
    world
        .entity_mut(entity)
        .insert(SubfieldDropCount(dropped + 1));

    Ok(())
}

fn subfield_entity(world: &World, entity: Entity) -> Option<(SubfieldEntityType, u32)> {
    if let Some(monster) = world.get::<Monster>(entity) {
        return Some((SubfieldEntityType::Monster, monster.monster_id.0));
    }
    let gadget = world.get::<Gadget>(entity)?;
    Some((SubfieldEntityType::Gadget, gadget.gadget_id.0))
}

/// Official `dropSubfieldHandler`: a target that is no gadget or monster drops nothing.
pub(crate) fn drop_subfield_action(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::Subfield(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    if let Err(error) = drop_subfield(world, ctx.target, &params.subfield_name) {
        debug!("DropSubfield on {}: {error}", ctx.target);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{ActionReasonType, GadgetBornType};
    use open_shen_resources::{
        ActionKind, ActionTarget, ConfigTypeName, DropSubfieldRow, DropTables, EntitySubfieldRow,
        ResourcePack, SubfieldDrops, SubfieldEntityType, SubfieldParams,
    };
    use open_shen_types::{ItemLimitType, Vec3};
    use open_shen_world_ability::InstancedAbilityId;
    use open_shen_world_combat::CreatureLevel;
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::team::current_avatar;

    use super::*;
    use crate::testing::{GUEST, HILI, Harness, ORE_VEIN, OWNER, PLAIN, pack};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const GADGET: SubfieldEntityType = SubfieldEntityType::Gadget;
    const IRON_CHUNKS: DropId = DropId(21000400);
    const IRON_CHUNKS_HIGH: DropId = DropId(21000401);
    const MORA: DropId = DropId(21000000);

    fn subfields() -> SubfieldDrops {
        let drops: Vec<DropSubfieldRow> = serde_json::from_str(
            r#"[{"id": 101, "maxLevel": 40, "dropId": 21000400, "sourceType": 25},
                {"id": 101, "maxLevel": 1000, "dropId": 21000401},
                {"id": 140, "maxLevel": 1000, "dropId": 21000000}]"#,
        )
        .unwrap();
        let entities: Vec<EntitySubfieldRow> = serde_json::from_str(&format!(
            r#"[{{"entityType": "Gadget", "entityId": {ORE_VEIN}, "maxCount": 2,
                  "subfields": [{{"name": "Ore_Dig", "dropSubfieldId": 101}}]}},
                {{"entityType": "Monster", "entityId": {HILI}, "maxCount": 1,
                  "subfields": [{{"name": "MoraDrop", "dropSubfieldId": 140}}]}}]"#
        ))
        .unwrap();
        SubfieldDrops::from_rows("Server/EntityDropSubfield.json", drops, entities).unwrap()
    }

    fn with_subfields() -> ResourcePack {
        let mut pack = pack();
        pack.set_drops(DropTables {
            subfields: subfields(),
            ..DropTables::default()
        });
        pack
    }

    struct Camp {
        harness: Harness,
        ore: Entity,
        plain: Entity,
        hilichurl: Entity,
    }

    fn camp() -> Camp {
        banned_camp(0, 0)
    }

    /// `camp` with the ore vein's and the hilichurl's `guest_ban_drop`.
    fn banned_camp(ore_ban: u32, hilichurl_ban: u32) -> Camp {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {ORE_VEIN}, guest_ban_drop = {ore_ban}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}, \
               {{ config_id = 2, gadget_id = {PLAIN}, pos = {{ x = 152, y = 0, z = 150 }}, \
               level = 1 }} }}\n\
             monsters = {{ {{ config_id = 3, monster_id = {HILI}, \
               guest_ban_drop = {hilichurl_ban}, pos = {{ x = 150, y = 0, z = 155 }}, \
               level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, monsters = {{ 3 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], with_subfields());
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let ore = harness.gadget(group, 1).expect("spawned by the builder");
        let plain = harness.gadget(group, 2).expect("spawned by the builder");
        let hilichurl = harness.monster(group, 3).expect("spawned by the builder");
        Camp {
            harness,
            ore,
            plain,
            hilichurl,
        }
    }

    fn dropped(harness: &mut Harness) -> Vec<SubfieldDropped> {
        harness.settle();
        harness.events::<SubfieldDropped>()
    }

    #[test]
    fn an_ore_vein_drops_its_subfield_up_to_its_max_count() {
        let Camp {
            mut harness, ore, ..
        } = camp();
        let id = harness.entity_id(ore);

        assert_eq!(drop_subfield(&mut harness.world, ore, "Ore_Dig"), Ok(()));
        assert_eq!(drop_subfield(&mut harness.world, ore, "Ore_Dig"), Ok(()));
        assert_eq!(
            drop_subfield(&mut harness.world, ore, "Ore_Dig"),
            Err(SubfieldError::MaxCount(GADGET, ORE_VEIN.0, 2))
        );

        let dropped = dropped(&mut harness);
        assert_eq!(dropped.len(), 2);
        assert_eq!(dropped[0].drop, IRON_CHUNKS);
        assert_eq!(dropped[0].owners, [OWNER]);
        let origin = dropped[0].origin;
        assert_eq!(
            (origin.source, origin.owner, origin.reason, origin.born),
            (
                id,
                OWNER,
                ActionReasonType::SUBFIELD_DROP,
                GadgetBornType::GADGET
            )
        );
        assert_eq!(origin.pos, AT);
        assert_eq!(origin.item_limit, ItemLimitType(25));
        assert_eq!(
            harness.world.get::<SubfieldDropCount>(ore),
            Some(&SubfieldDropCount(2))
        );
    }

    #[test]
    fn an_entity_without_a_row_or_a_listed_name_drops_nothing() {
        let Camp {
            mut harness,
            ore,
            plain,
            ..
        } = camp();
        let avatar = current_avatar(&harness.world, harness.player(OWNER)).unwrap();

        assert_eq!(
            drop_subfield(&mut harness.world, plain, "Ore_Dig"),
            Err(SubfieldError::NoRow(GADGET, PLAIN.0))
        );
        assert_eq!(
            drop_subfield(&mut harness.world, ore, "MoraDrop"),
            Err(SubfieldError::NoSubfield(
                GADGET,
                ORE_VEIN.0,
                "MoraDrop".into()
            ))
        );
        assert_eq!(
            drop_subfield(&mut harness.world, avatar, "Ore_Dig"),
            Err(SubfieldError::NotACreature(avatar))
        );

        assert!(dropped(&mut harness).is_empty());
        assert_eq!(harness.world.get::<SubfieldDropCount>(ore), None);
    }

    #[test]
    fn the_drop_follows_the_entity_level_band() {
        let Camp {
            mut harness, ore, ..
        } = camp();

        harness.world.entity_mut(ore).insert(CreatureLevel(41));
        assert_eq!(drop_subfield(&mut harness.world, ore, "Ore_Dig"), Ok(()));
        harness.world.entity_mut(ore).insert(CreatureLevel(1001));
        assert_eq!(drop_subfield(&mut harness.world, ore, "Ore_Dig"), Ok(()));

        let drops: Vec<DropId> = dropped(&mut harness).iter().map(|drop| drop.drop).collect();
        assert_eq!(drops, [IRON_CHUNKS_HIGH]);
        assert_eq!(
            harness.world.get::<SubfieldDropCount>(ore),
            Some(&SubfieldDropCount(2))
        );
    }

    #[test]
    fn every_player_in_the_scene_gets_a_gadget_or_monster_drop() {
        let Camp {
            mut harness,
            ore,
            hilichurl,
            ..
        } = camp();
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(GUEST, scene, AT);

        assert_eq!(drop_subfield(&mut harness.world, ore, "Ore_Dig"), Ok(()));
        assert_eq!(
            drop_subfield(&mut harness.world, hilichurl, "MoraDrop"),
            Ok(())
        );

        let owners: Vec<Vec<Uid>> = dropped(&mut harness)
            .into_iter()
            .map(|drop| drop.owners)
            .collect();
        assert_eq!(owners, [[OWNER, GUEST], [OWNER, GUEST]]);
    }

    #[test]
    fn a_scene_without_players_drops_and_counts_nothing() {
        let Camp {
            mut harness, ore, ..
        } = camp();
        let player = harness.player(OWNER);
        harness.world.entity_mut(player).remove::<ScenePresence>();

        assert_eq!(drop_subfield(&mut harness.world, ore, "Ore_Dig"), Ok(()));

        assert_eq!(harness.world.get::<SubfieldDropCount>(ore), None);
        assert!(harness.events::<SubfieldDropped>().is_empty());
    }

    /// Each source dropped once, with the guest in the scene too.
    fn coop_owners(camp: Camp) -> Vec<Vec<Uid>> {
        let Camp {
            mut harness,
            ore,
            hilichurl,
            ..
        } = camp;
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(GUEST, scene, AT);

        assert_eq!(drop_subfield(&mut harness.world, ore, "Ore_Dig"), Ok(()));
        assert_eq!(
            drop_subfield(&mut harness.world, hilichurl, "MoraDrop"),
            Ok(())
        );

        dropped(&mut harness)
            .into_iter()
            .map(|drop| drop.owners)
            .collect()
    }

    #[test]
    fn a_guest_banned_subfield_drops_for_the_world_owner_only() {
        let banned = coop_owners(banned_camp(2, 32));
        let other_bits = coop_owners(banned_camp(1, 31));

        assert_eq!(banned, [[OWNER], [OWNER]]);
        assert_eq!(other_bits, [[OWNER, GUEST], [OWNER, GUEST]]);
    }

    #[test]
    fn a_guest_banned_subfield_without_the_world_owner_drops_and_counts_nothing() {
        let Camp {
            mut harness,
            ore,
            hilichurl,
            ..
        } = banned_camp(3, 63);
        harness.add_guest();
        let scene = harness.big_world();
        harness.enter(GUEST, scene, AT);
        let player = harness.player(OWNER);
        harness.world.entity_mut(player).remove::<ScenePresence>();

        assert_eq!(drop_subfield(&mut harness.world, ore, "Ore_Dig"), Ok(()));
        assert_eq!(
            drop_subfield(&mut harness.world, hilichurl, "MoraDrop"),
            Ok(())
        );

        assert!(dropped(&mut harness).is_empty());
        assert_eq!(harness.world.get::<SubfieldDropCount>(ore), None);
        assert_eq!(harness.world.get::<SubfieldDropCount>(hilichurl), None);
    }

    fn run_action(harness: &mut Harness, target: Entity, name: &str) {
        let action = ConfigAction {
            kind: ActionKind::DropSubfield,
            type_name: ConfigTypeName("DropSubfield".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::Subfield(SubfieldParams {
                subfield_name: name.into(),
            }),
        };
        let payload = AbilityData::default();
        let ctx = ExecCtx {
            entity: target,
            caster: target,
            target,
            ability: InstancedAbilityId(1),
            modifier: None,
            payload: &payload,
            sender: None,
        };
        drop_subfield_action(&mut harness.world, &ctx, &action).unwrap();
    }

    #[test]
    fn the_drop_subfield_action_drops_from_a_gadget_or_monster_target_only() {
        let Camp {
            mut harness,
            hilichurl,
            ..
        } = camp();
        let avatar = current_avatar(&harness.world, harness.player(OWNER)).unwrap();

        run_action(&mut harness, avatar, "MoraDrop");
        run_action(&mut harness, hilichurl, "MoraDrop");
        run_action(&mut harness, hilichurl, "MoraDrop");

        let dropped = dropped(&mut harness);
        assert_eq!(dropped.len(), 1);
        assert_eq!(
            (dropped[0].drop, dropped[0].owners.as_slice()),
            (MORA, &[OWNER][..])
        );
    }
}
