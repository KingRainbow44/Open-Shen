//! The ability actions that write a level's `ElementCoeffExcelConfigData` value to the server.

use std::sync::Once;

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    ActionParams, ConfigAction, ElementCoeffRow, OvergrowTrigger, REACTION_DAMAGE_SUFFIX,
    ResourcePack, SystemValueType,
};
use open_shen_types::{Uid, Vec3};
use open_shen_world_ability::exec::try_eval;
use open_shen_world_ability::{
    ExecCtx, ExecError, HeldAreaLevel, held_area_level, key_hash, modifier_applier,
    set_server_dynamic_value, set_server_override,
};
use open_shen_world_combat::{
    DamageProps, MasteryCurve, OVERGROW_VARIATION, OVERGROW_VARIATION_EXTRA, ReactionType,
    adjust_monster_level, creature_level, mastery_bonus, reaction_add_hurt_prop,
};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::team::entities::MpLevelEntity;
use tracing::debug;

use crate::client::ClientGadget;
use crate::gadget::Gadget;
use crate::monster::Monster;
use crate::monster::level::{dungeon_revise_level, owner_world_level};
use crate::vehicle::top_owner;

/// Where an `ElementLevelCo` target stands, which official reads its level from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    OffScene,
    Dungeon {
        revise_level: u32,
    },
    /// Outside a dungeon, the world level adjusted override or layout area level.
    Area {
        level: u32,
    },
    /// A pack without level layouts, where a monster's own level stands in.
    OpenWorldMonster,
    /// No area (official's 0 has no row), or a non-monster without layouts: the client's stands.
    OpenWorld,
}

/// Whose level an overgrow core's caster reads, as official `getElementLevel` sorts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CasterSide {
    Avatar,
    MpLevel,
    Other,
}

/// Official `setSystemValueToOverrideMapHandler`, with 7.2's configured `level`.
pub(crate) fn set_system_value_to_override_map(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::SystemValue(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let configured = try_eval(world, ctx, &action.type_name, &params.level);
    let own = creature_level(world, ctx.target);
    let at = layout_position(world, ctx.sender, ctx.target);
    let place = place(world, ctx.target, at, ctx.target);
    let Some(level) = system_value_level(params.value_type, configured, place, own) else {
        debug!("{}: no level for {}", ctx.target, params.key);
        return Ok(());
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.ability().element_coeffs.get(level) else {
        debug!("{}: no element coeff row at level {level}", ctx.target);
        return Ok(());
    };

    let add_hurt = mastery_or_zero(world, ctx.target, MasteryCurve::AddHurt);
    let value = row.system_value(params.value_type, add_hurt);
    debug!("{}: {} at level {level}", ctx.target, params.key);
    set_server_override(world, ctx, &params.key, value);
    Ok(())
}

/// Official `setCrystalShieldHpToOverrideMapHandler`, at the target's own level.
pub(crate) fn set_crystal_shield_hp_to_override_map(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::CrystalShieldHp(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some(level) = creature_level(world, ctx.target) else {
        debug!("{}: a crystal shield on a target with no level", ctx.target);
        return Ok(());
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.ability().element_coeffs.get(level) else {
        debug!("{}: no element coeff row at level {level}", ctx.target);
        return Ok(());
    };

    let delta = mastery_or_zero(world, ctx.target, MasteryCurve::CrystalShieldHp);
    let value = (delta + 1.0) * row.player_shield_level_co;
    set_server_override(world, ctx, &params.override_map_key, value);
    Ok(())
}

/// Official `setOvergrowDamgeToGlobalValueHandler`; the reaction criticals are never set here.
pub(crate) fn set_overgrow_damage_to_global_value(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::OvergrowDamage(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some(sender_avatar) = sender_avatar(world, ctx.sender) else {
        return Ok(());
    };
    if world.get::<Gadget>(ctx.entity).is_none() {
        return Ok(());
    }
    let trigger = params.reaction_trigger_type;
    let Some(caster) = overgrow_caster(world, ctx, trigger) else {
        debug!("{}: an overgrow core with no caster", ctx.entity);
        return Ok(());
    };
    let (caster, is_avatar) = avatar_side(world, caster);
    let own = creature_level(world, caster);
    let place = place(world, ctx.entity, position(world, sender_avatar), caster);
    let side = match is_avatar {
        true => CasterSide::Avatar,
        false if world.get::<MpLevelEntity>(caster).is_some() => CasterSide::MpLevel,
        false => CasterSide::Other,
    };
    let Some(level) = overgrow_level(side, place, own) else {
        debug!("{}: no element level for the overgrow core", ctx.entity);
        return Ok(());
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.ability().element_coeffs.get(level) else {
        debug!("{}: no element coeff row at level {level}", ctx.entity);
        return Ok(());
    };

    let (name, reaction) = overgrow_reaction(trigger);
    let props = world
        .get::<DamageProps>(caster)
        .cloned()
        .unwrap_or_default();
    let mastery = mastery_or_zero(world, caster, MasteryCurve::ReactionAddHurt);
    let bonus = overgrow_bonus(&props, reaction, trigger, mastery);
    let key = format!("{name}{REACTION_DAMAGE_SUFFIX}");
    let value = overgrow_damage(row, is_avatar, bonus);
    set_server_dynamic_value(world, ctx.entity, key_hash(&key), value);
    Ok(())
}

/// The prop owner, as official `Gadget::getPropOwner`; for Burgeon the modifier's applier.
fn overgrow_caster(world: &World, ctx: &ExecCtx, trigger: OvergrowTrigger) -> Option<Entity> {
    if trigger == OvergrowTrigger::Fire && ctx.modifier.is_some() {
        return modifier_applier(world, ctx);
    }
    world
        .get::<ClientGadget>(ctx.entity)
        .and_then(|client| client.prop_owner)
}

/// An avatar, or `findTopOwnerOrSelf` when that is one, reads the player column.
fn avatar_side(world: &World, caster: Entity) -> (Entity, bool) {
    if world.get::<Avatar>(caster).is_some() {
        return (caster, true);
    }

    match top_owner(world, caster) {
        Some(top) if world.get::<Avatar>(top).is_some() => (top, true),
        _ => (caster, false),
    }
}

/// The ability name official prefixes the suffix with, and the reaction its bonus is for.
fn overgrow_reaction(trigger: OvergrowTrigger) -> (&'static str, ReactionType) {
    match trigger {
        OvergrowTrigger::Fire => (
            "ElementAbility_OverGrow_Mushroom_Fire",
            ReactionType::OVERGROW_MUSHROOM_FIRE,
        ),
        OvergrowTrigger::Electric => (
            "ElementAbility_OverGrow_Mushroom_Electric",
            ReactionType::OVERGROW_MUSHROOM_ELECTRIC,
        ),
        OvergrowTrigger::None | OvergrowTrigger::MushroomVariation => {
            ("ElementAbility_OverGrow", ReactionType::OVERGROW)
        }
    }
}

/// Official `getElementLevel`: an avatar side's own level, else the place's as for system values.
fn overgrow_level(side: CasterSide, place: Place, own: Option<u32>) -> Option<u32> {
    match side {
        CasterSide::Avatar => own,
        // Official clamps its world level by `bigWorldEnvironmentDamageClamp`, still unrecovered.
        CasterSide::MpLevel => match place {
            Place::Dungeon { revise_level } => Some(revise_level),
            _ => None,
        },
        CasterSide::Other => {
            system_value_level(SystemValueType::ElementLevelCo, Some(-1.0), place, own)
        }
    }
}

/// Official B1: the reaction's add hurt and the mastery curve, plus a variation core's deltas.
fn overgrow_bonus(
    props: &DamageProps,
    reaction: ReactionType,
    trigger: OvergrowTrigger,
    mastery: f32,
) -> f32 {
    let add_hurt = reaction_add_hurt_prop(reaction).map_or(0.0, |prop| props.get(prop));
    let variation = match trigger {
        OvergrowTrigger::MushroomVariation => {
            props.get(OVERGROW_VARIATION) + props.get(OVERGROW_VARIATION_EXTRA)
        }
        _ => 0.0,
    };

    add_hurt + mastery + variation
}

fn overgrow_damage(row: &ElementCoeffRow, is_avatar: bool, bonus: f32) -> f32 {
    let level_co = match is_avatar {
        true => row.player_element_level_co,
        false => row.element_level_co,
    };

    (bonus + 1.0) * level_co
}

fn mastery_or_zero(world: &World, target: Entity, curve: MasteryCurve) -> f32 {
    static MISSING: Once = Once::new();

    mastery_bonus(world, target, curve).unwrap_or_else(|| {
        MISSING.call_once(|| {
            debug!("no CONST_VALUE_ELEMENT_MASTERY_PARAM: system values skip mastery")
        });
        0.0
    })
}

fn position(world: &World, entity: Entity) -> Option<Vec3> {
    world
        .get::<Transform>(entity)
        .map(|transform| transform.pos)
}

fn sender_avatar(world: &World, sender: Option<Uid>) -> Option<Entity> {
    let player = world.resource::<PlayerIndex>().get(sender?)?;
    current_avatar(world, player)
}

/// The 7.2 client reads the layout area its own avatar stands in; unsent, official's target's.
fn layout_position(world: &World, sender: Option<Uid>, target: Entity) -> Option<Vec3> {
    match sender {
        Some(_) => sender_avatar(world, sender).and_then(|avatar| position(world, avatar)),
        None => position(world, target),
    }
}

/// Official reads the scene of `in_scene`'s entity at `pos`; `subject` is whose level stands in.
fn place(world: &World, in_scene: Entity, pos: Option<Vec3>, subject: Entity) -> Place {
    let Some(at) = world.get::<InScene>(in_scene) else {
        return Place::OffScene;
    };

    // The 7.2 client's level getter checks the dungeon first, then the override list.
    if let Some(revise_level) = dungeon_revise_level(world, at.scene) {
        return Place::Dungeon { revise_level };
    }

    let data = &world.resource::<GameData>().0;
    let layouts = &data.scene().level_layouts;
    let laid_out = world
        .get::<SceneRoot>(at.scene)
        .and_then(|root| layouts.get(&root.id))
        .zip(pos)
        .and_then(|(layout, pos)| layout.area_level(pos));
    let held = held_area_level(world, at.scene);
    if let Some(level) = area_level(data, owner_world_level(world), held, laid_out) {
        return Place::Area { level };
    }

    match world.get::<Monster>(subject) {
        Some(_) if layouts.is_empty() => Place::OpenWorldMonster,
        _ => Place::OpenWorld,
    }
}

/// The 7.2 client's getter over a held override, else 3.4's layout level (no 0.001 edge slack).
fn area_level(
    data: &ResourcePack,
    owner_world_level: u32,
    held: HeldAreaLevel,
    laid_out: Option<u32>,
) -> Option<u32> {
    let level = held.level.or(laid_out)?;
    let world_level = held.world_level.unwrap_or(owner_world_level);

    // The 7.2 client's `getAdjustedLevel` never goes below the base; official 3.4's can.
    Some(adjust_monster_level(data, world_level, level).max(level))
}

/// A 7.2 `level` at or above 0 is used as given, an unset one writes nothing; below 0, official's.
fn system_value_level(
    value_type: SystemValueType,
    configured: Option<f32>,
    place: Place,
    own: Option<u32>,
) -> Option<u32> {
    let configured = configured?;
    if configured >= 0.0 {
        return Some(configured as u32);
    }
    if value_type != SystemValueType::ElementLevelCo {
        return own;
    }

    match place {
        Place::OffScene => None,
        Place::Dungeon { revise_level } => Some(revise_level),
        Place::Area { level } => Some(level),
        Place::OpenWorldMonster => own,
        Place::OpenWorld => None,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::GadgetBornType;
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{LevelLayout, SceneTables};
    use open_shen_types::{AvatarId, GadgetId, Uid};
    use open_shen_world_ability::InstancedAbilityId;

    use super::*;
    use crate::client::{ClientGadgetEcho, ClientGadgetLife};
    use crate::consts::GadgetType;
    use crate::testing::{BIG_WORLD, Harness, OWNER, SLIME, pack, scene_tables};

    const DUNGEON: Place = Place::Dungeon { revise_level: 25 };

    /// One level 30 area, x and z -100 to 300, in a block holding the whole test scene.
    const LAYOUT: &str = r#"{"blocks": [{"min": {"x": -2000, "z": -2000},
        "max": {"x": 2000, "z": 2000},
        "levelAreas": [{"id": 1, "level": 30, "polygonData": {
            "minArea": {"x": -100, "z": -100}, "maxArea": {"x": 300, "z": 300},
            "roadPoints": [{"x": -100, "z": -100}, {"x": 300, "z": -100}, {"x": 300, "z": 300},
                {"x": -100, "z": 300}]}}]}]}"#;

    fn laid_out_pack() -> ResourcePack {
        let mut data = pack();
        let layout: LevelLayout = serde_json::from_str(LAYOUT).unwrap();
        data.set_scene(SceneTables {
            level_layouts: [(BIG_WORLD, layout)].into(),
            ..scene_tables()
        });
        data
    }

    /// A slime spawned at (150, 0, 150) of the big world, the owner at `world_level`.
    fn slime_in(data: ResourcePack, world_level: u32) -> (Harness, Entity) {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {SLIME}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 30 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let at = Vec3::new(150.0, 0.0, 150.0);
        let mut harness = Harness::with_data(&[(7, at, source.as_str())], data);
        let player = harness.player(OWNER);
        harness
            .world
            .entity_mut(player)
            .insert(WorldLevel(world_level));

        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let slime = harness.monster(group, 1).unwrap();
        (harness, slime)
    }

    fn held(level: Option<u32>, world_level: Option<u32>) -> HeldAreaLevel {
        HeldAreaLevel { level, world_level }
    }

    fn place_of(harness: &Harness, target: Entity) -> Place {
        let world = &harness.world;
        place(world, target, position(world, target), target)
    }

    fn gadget(owner: Option<Entity>) -> Gadget {
        Gadget {
            gadget_id: GadgetId(70_290_001),
            kind: GadgetType::Gadget,
            born: GadgetBornType::NONE,
            owner,
            mark_flag: 0,
            interact_id: None,
        }
    }

    fn client(prop_owner: Option<Entity>) -> ClientGadget {
        ClientGadget {
            creator: Uid(1),
            prop_owner,
            life: ClientGadgetLife::UntilDestroyed,
            echo: ClientGadgetEcho::default(),
        }
    }

    #[test]
    fn a_core_s_caster_is_its_prop_owner_and_none_without_one_whoever_owns_it() {
        let mut world = World::new();
        let monster = world.spawn_empty().id();
        let propped = world
            .spawn((gadget(Some(monster)), client(Some(monster))))
            .id();
        let unpropped = world.spawn((gadget(Some(monster)), client(None))).id();
        let payload = AbilityData::default();

        let caster = |core| {
            let ctx = ExecCtx {
                entity: core,
                caster: core,
                target: core,
                ability: InstancedAbilityId(1),
                modifier: None,
                payload: &payload,
                sender: Some(Uid(1)),
            };
            overgrow_caster(&world, &ctx, OvergrowTrigger::None)
        };

        assert_eq!(caster(propped), Some(monster));
        assert_eq!(caster(unpropped), None);
    }

    #[test]
    fn an_avatar_or_what_an_avatar_tops_is_the_avatar_side_and_any_other_caster_itself() {
        let mut world = World::new();
        let avatar_id = AvatarId(10_000_046);
        let avatar = world.spawn(Avatar { avatar_id }).id();
        let summon = world.spawn(gadget(Some(avatar))).id();
        let summons_summon = world.spawn(gadget(Some(summon))).id();
        let monster = world.spawn_empty().id();
        let monster_summon = world.spawn(gadget(Some(monster))).id();

        assert_eq!(avatar_side(&world, avatar), (avatar, true));
        assert_eq!(avatar_side(&world, summons_summon), (avatar, true));
        assert_eq!(avatar_side(&world, monster_summon), (monster_summon, false));
        assert_eq!(avatar_side(&world, monster), (monster, false));
    }

    #[test]
    fn a_level_at_or_above_zero_is_used_as_given() {
        let element = SystemValueType::ElementLevelCo;

        assert_eq!(
            system_value_level(element, Some(30.0), DUNGEON, Some(90)),
            Some(30)
        );
        assert_eq!(
            system_value_level(element, Some(0.0), Place::OffScene, None),
            Some(0)
        );
        let shield = SystemValueType::PlayerShieldLevelCo;
        assert_eq!(
            system_value_level(shield, Some(12.0), Place::OpenWorld, Some(90)),
            Some(12)
        );
    }

    #[test]
    fn an_unset_level_writes_nothing() {
        let element = SystemValueType::ElementLevelCo;
        let shield = SystemValueType::PlayerShieldLevelCo;

        assert_eq!(system_value_level(element, None, DUNGEON, Some(90)), None);
        assert_eq!(
            system_value_level(shield, None, Place::OpenWorldMonster, Some(90)),
            None
        );
    }

    #[test]
    fn an_element_level_co_takes_the_dungeon_revise_level_in_a_dungeon() {
        let element = SystemValueType::ElementLevelCo;

        assert_eq!(
            system_value_level(element, Some(-1.0), DUNGEON, Some(90)),
            Some(25)
        );
    }

    #[test]
    fn an_open_world_element_level_co_falls_back_to_a_monsters_own_level() {
        let element = SystemValueType::ElementLevelCo;
        let monster = Place::OpenWorldMonster;

        assert_eq!(
            system_value_level(element, Some(-1.0), monster, Some(72)),
            Some(72)
        );
        assert_eq!(system_value_level(element, Some(-1.0), monster, None), None);
    }

    #[test]
    fn an_open_world_element_level_co_on_another_target_writes_nothing() {
        let element = SystemValueType::ElementLevelCo;

        assert_eq!(
            system_value_level(element, Some(-1.0), Place::OpenWorld, Some(1)),
            None
        );
    }

    #[test]
    fn an_element_level_co_reads_the_scene_s_area_level_override() {
        let element = SystemValueType::ElementLevelCo;
        let overridden = Place::Area { level: 20 };

        assert_eq!(
            system_value_level(element, Some(-1.0), overridden, Some(72)),
            Some(20)
        );
        assert_eq!(
            system_value_level(element, Some(-1.0), overridden, None),
            Some(20)
        );
        assert_eq!(
            overgrow_level(CasterSide::Other, overridden, Some(72)),
            Some(20)
        );
    }

    #[test]
    fn the_area_level_is_the_override_else_the_layout_s() {
        let data = pack();

        assert_eq!(
            area_level(&data, 0, held(Some(20), None), Some(30)),
            Some(20)
        );
        assert_eq!(area_level(&data, 0, held(None, None), Some(30)), Some(30));
        assert_eq!(area_level(&data, 0, held(None, None), None), None);
    }

    #[test]
    fn the_area_level_is_adjusted_by_the_world_level() {
        let data = pack();

        assert_eq!(area_level(&data, 8, held(Some(20), None), None), Some(85));
        assert_eq!(area_level(&data, 1, held(Some(20), None), None), Some(25));
        assert_eq!(area_level(&data, 8, held(None, None), Some(30)), Some(90));
    }

    #[test]
    fn a_held_world_level_stands_in_for_the_owner_s() {
        let data = pack();

        assert_eq!(
            area_level(&data, 8, held(Some(20), Some(0)), None),
            Some(20)
        );
        assert_eq!(
            area_level(&data, 8, held(Some(20), Some(1)), None),
            Some(25)
        );
        assert_eq!(
            area_level(&data, 1, held(None, Some(8)), Some(30)),
            Some(90)
        );
    }

    #[test]
    fn a_world_level_without_a_row_keeps_the_area_level() {
        let data = pack();

        assert_eq!(area_level(&data, 5, held(Some(20), None), None), Some(20));
    }

    #[test]
    fn the_adjusted_area_level_never_drops_below_its_base() {
        let data = pack();

        assert_eq!(area_level(&data, 1, held(Some(50), None), None), Some(50));
        assert_eq!(area_level(&data, 1, held(None, None), Some(50)), Some(50));
    }

    #[test]
    fn an_open_world_target_reads_its_layout_area_at_the_world_level() {
        let (harness, slime) = slime_in(laid_out_pack(), 8);

        assert_eq!(place_of(&harness, slime), Place::Area { level: 90 });
    }

    #[test]
    fn with_layouts_a_monster_outside_every_area_gets_no_level() {
        let (mut harness, slime) = slime_in(laid_out_pack(), 8);

        let outside = Vec3::new(1500.0, 0.0, 1500.0);
        harness.world.get_mut::<Transform>(slime).unwrap().pos = outside;

        assert_eq!(place_of(&harness, slime), Place::OpenWorld);
    }

    #[test]
    fn a_target_without_a_position_reads_no_layout_area() {
        let (mut harness, slime) = slime_in(laid_out_pack(), 8);

        harness.world.entity_mut(slime).remove::<Transform>();

        assert_eq!(place_of(&harness, slime), Place::OpenWorld);
    }

    #[test]
    fn a_sent_system_value_reads_the_layout_area_its_sender_s_avatar_stands_in() {
        let (mut harness, slime) = slime_in(laid_out_pack(), 8);
        let outside = Vec3::new(1500.0, 0.0, 1500.0);
        harness.world.get_mut::<Transform>(slime).unwrap().pos = outside;
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::new(150.0, 0.0, 150.0));

        let world = &harness.world;
        let sent = layout_position(world, Some(OWNER), slime);
        assert_eq!(place(world, slime, sent, slime), Place::Area { level: 90 });
        let unsent = layout_position(world, None, slime);
        assert_eq!(place(world, slime, unsent, slime), Place::OpenWorld);
    }

    #[test]
    fn without_layouts_a_monster_still_stands_in_with_its_own_level() {
        let (harness, slime) = slime_in(pack(), 8);

        assert_eq!(place_of(&harness, slime), Place::OpenWorldMonster);
    }

    #[test]
    fn a_player_level_type_ignores_the_area_level_override() {
        let shield = SystemValueType::PlayerShieldLevelCo;
        let overridden = Place::Area { level: 20 };

        assert_eq!(
            system_value_level(shield, Some(-1.0), overridden, Some(72)),
            Some(72)
        );
        assert_eq!(
            overgrow_level(CasterSide::Avatar, overridden, Some(90)),
            Some(90)
        );
    }

    #[test]
    fn an_element_level_co_off_any_scene_has_no_level() {
        let element = SystemValueType::ElementLevelCo;

        assert_eq!(
            system_value_level(element, Some(-1.0), Place::OffScene, Some(90)),
            None
        );
    }

    #[test]
    fn each_trigger_names_its_reaction_and_a_variation_core_bloom() {
        let fire = (
            "ElementAbility_OverGrow_Mushroom_Fire",
            ReactionType::OVERGROW_MUSHROOM_FIRE,
        );
        let electric = (
            "ElementAbility_OverGrow_Mushroom_Electric",
            ReactionType::OVERGROW_MUSHROOM_ELECTRIC,
        );
        let bloom = ("ElementAbility_OverGrow", ReactionType::OVERGROW);

        assert_eq!(overgrow_reaction(OvergrowTrigger::Fire), fire);
        assert_eq!(overgrow_reaction(OvergrowTrigger::Electric), electric);
        assert_eq!(overgrow_reaction(OvergrowTrigger::None), bloom);
        assert_eq!(overgrow_reaction(OvergrowTrigger::MushroomVariation), bloom);
    }

    #[test]
    fn an_avatar_side_caster_reads_its_own_level_wherever_it_stands() {
        for place in [DUNGEON, Place::OpenWorld, Place::OffScene] {
            assert_eq!(
                overgrow_level(CasterSide::Avatar, place, Some(90)),
                Some(90)
            );
        }
        assert_eq!(overgrow_level(CasterSide::Avatar, DUNGEON, None), None);
    }

    #[test]
    fn an_mp_level_caster_gets_no_level_outside_a_dungeon() {
        let mp_level = CasterSide::MpLevel;

        assert_eq!(overgrow_level(mp_level, DUNGEON, None), Some(25));
        assert_eq!(
            overgrow_level(mp_level, Place::Area { level: 90 }, None),
            None
        );
        assert_eq!(overgrow_level(mp_level, Place::OpenWorld, None), None);
    }

    #[test]
    fn another_caster_reads_the_place_s_level_as_an_element_level_co() {
        assert_eq!(
            overgrow_level(CasterSide::Other, DUNGEON, Some(90)),
            Some(25)
        );
        assert_eq!(
            overgrow_level(CasterSide::Other, Place::OpenWorldMonster, Some(72)),
            Some(72)
        );
        assert_eq!(
            overgrow_level(CasterSide::Other, Place::OpenWorld, Some(1)),
            None
        );
        assert_eq!(
            overgrow_level(CasterSide::Other, Place::OffScene, Some(90)),
            None
        );
    }

    #[test]
    fn the_bonus_is_the_reaction_s_add_hurt_and_mastery_and_a_variation_core_adds_its_deltas() {
        let props = DamageProps(
            [
                ("Actor_ElemReactOvergrowDelta", 0.4),
                ("Actor_ElemReactOvergrowFireDelta", 0.1),
                (OVERGROW_VARIATION, 0.2),
                (OVERGROW_VARIATION_EXTRA, 0.3),
            ]
            .into(),
        );
        let bloom = ReactionType::OVERGROW;

        let plain = overgrow_bonus(&props, bloom, OvergrowTrigger::None, 0.5);
        let variation = overgrow_bonus(&props, bloom, OvergrowTrigger::MushroomVariation, 0.5);
        let burgeon = ReactionType::OVERGROW_MUSHROOM_FIRE;
        let fire = overgrow_bonus(&props, burgeon, OvergrowTrigger::Fire, 0.0);

        assert!((plain - 0.9).abs() < 1e-6, "{plain}");
        assert!((variation - 1.4).abs() < 1e-6, "{variation}");
        assert!((fire - 0.1).abs() < 1e-6, "{fire}");
    }

    #[test]
    fn the_damage_is_one_plus_the_bonus_times_the_side_s_level_co() {
        let row = ElementCoeffRow {
            level: 90,
            element_level_co: 2.0,
            player_element_level_co: 1446.85,
            player_shield_level_co: 0.0,
        };

        assert!((overgrow_damage(&row, true, 0.5) - 2170.275).abs() < 1e-2);
        assert!((overgrow_damage(&row, false, 0.5) - 3.0).abs() < 1e-6);
    }

    #[test]
    fn a_player_type_takes_the_targets_level() {
        for value_type in [
            SystemValueType::None,
            SystemValueType::PlayerElementLevelCo,
            SystemValueType::PlayerShieldLevelCo,
            SystemValueType::PlayerElementLevelCoWithMastery,
        ] {
            assert_eq!(
                system_value_level(value_type, Some(-1.0), DUNGEON, Some(80)),
                Some(80)
            );
            assert_eq!(
                system_value_level(value_type, Some(-1.0), Place::OpenWorld, Some(80)),
                Some(80)
            );
            assert_eq!(
                system_value_level(value_type, Some(-1.0), Place::OffScene, None),
                None
            );
        }
    }
}
