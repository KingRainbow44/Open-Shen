//! The light stone (official `WidgetLightStone`): level, energy cap, charge and sky crystal hint.

use open_shen_ecs::prelude::*;
use open_shen_player_core::scene_progress::chain_level;
use open_shen_proto::game::{SkyCrystalDetectorData, SkyCrystalDetectorQuickUseResult};
use open_shen_types::Retcode;

use crate::config::{CdGroupId, WidgetConfig};
use crate::kind::WidgetKind;
use crate::report::sky_crystal_to_client;
use crate::slot::WidgetSlots;
use crate::state::{DetectorHint, WidgetState};
use crate::use_plan::WidgetEffect;

/// What the seam's sky crystal search found, in official `doSkyCrystalDetector` order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SkyCrystalFound {
    /// The held hint's point is still there.
    HintStanding,
    AllCollected,
    NoAvatar,
    /// The nearest point, its centre already scattered.
    Found(DetectorHint),
    NotFound,
}

/// Official `checkAndRefreshLightStoneAbilityGroup`: on while slotted with its play enabled.
pub fn group_effect(
    config: &WidgetConfig,
    slotted: bool,
    play_enabled: bool,
) -> Option<WidgetEffect> {
    let (group, scope) = (config.ability_group.clone()?, config.ability_scope);
    match slotted && play_enabled {
        true => Some(WidgetEffect::AttachAbility { group, scope }),
        false => Some(WidgetEffect::DetachAbility { group, scope }),
    }
}

/// `group_effect` of the light stone on the action panel; `None` with none there.
pub fn slotted_group_effect(
    world: &World,
    player: Entity,
    play_enabled: bool,
) -> Option<WidgetEffect> {
    let config = slotted(world, player)?;
    group_effect(&config, true, play_enabled)
}

/// Official `getLightStoneLevel` of the light stone on the action panel, 0 with none there.
pub fn slotted_level(world: &World, player: Entity) -> u32 {
    slotted(world, player).map_or(0, |config| level(world, player, &config))
}

/// Official `getLightStoneLevel`: its gadget chain's level, 0 without a record.
pub fn level(world: &World, player: Entity, config: &WidgetConfig) -> u32 {
    let chain = config.gadget_chain.unwrap_or_default();
    chain_level(world, player, chain).unwrap_or(0)
}

/// Official `getQuickUseCdGroupId`: the level's group, the last past the array, 0 for none.
pub fn cd_group(config: &WidgetConfig, level: u32) -> CdGroupId {
    let groups = &config.level_groups;
    let at = usize::try_from(level).ok().and_then(|at| groups.get(at));
    at.or(groups.last()).copied().unwrap_or(CdGroupId(0))
}

/// Official `getLightStoneEnergyLimit`: 0 past the array.
pub fn energy_limit(config: &WidgetConfig, level: u32) -> u32 {
    let at = usize::try_from(level).ok();
    let limit = at.and_then(|at| config.level_energy_limits.get(at));
    limit.copied().unwrap_or(0)
}

/// Official `isVarCanBeModified` and `getMaxVarValue`: `None` off the action panel.
pub fn slotted_energy_limit(world: &World, player: Entity) -> Option<f32> {
    let config = slotted(world, player)?;
    let level = level(world, player, &config);
    Some(energy_limit(&config, level) as f32)
}

/// The config of the light stone on the action panel.
fn slotted(world: &World, player: Entity) -> Option<WidgetConfig> {
    let material = world.get::<WidgetSlots>(player)?.quick_use?;
    let data = &world.resource::<GameData>().0;
    let config = WidgetConfig::find(data, material)?;
    (config.kind == Some(WidgetKind::LightStone)).then_some(config)
}

/// Official `onQuickUse` up to the energy spend: the energy left after paying the cost.
pub fn check_charge(
    config: &WidgetConfig,
    level: u32,
    in_own_world: bool,
    energy: f32,
) -> Result<f32, Retcode> {
    if level < config.quick_use_open_level {
        return Err(Retcode::WIDGET_LIGHT_STONE_LEVEL_NOT_ENOUGH);
    }
    if !in_own_world {
        return Err(Retcode::MP_NOT_IN_MY_WORLD);
    }

    // Official adds a float epsilon before truncating, so 2.9999999 still counts as 3.
    let energy = (energy + f32::EPSILON) as i64;
    let cost = i64::from(config.quick_use_cost);
    if energy < cost {
        return Err(Retcode::WIDGET_LIGHT_STONE_ENERGY_NOT_ENOUGH);
    }

    let in_range = usize::try_from(level).is_ok_and(|at| at < config.level_groups.len());
    if !in_range {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    Ok((energy - cost) as f32)
}

/// Official `doSkyCrystalDetector` on the player's side: the hint kept, dropped or replaced.
pub fn settle_search(
    world: &mut World,
    player: Entity,
    found: SkyCrystalFound,
) -> SkyCrystalDetectorQuickUseResult {
    let retcode = match found {
        SkyCrystalFound::HintStanding => Retcode::WIDGET_SKY_CRYSTAL_HINT_ALREADY_EXIST,
        SkyCrystalFound::AllCollected => Retcode::WIDGET_SKY_CRYSTAL_ALL_COLLECTED,
        SkyCrystalFound::NoAvatar => Retcode::CAN_NOT_FIND_AVATAR,
        SkyCrystalFound::NotFound => Retcode::WIDGET_SKY_CRYSTAL_NOT_FOUND,
        SkyCrystalFound::Found(_) => Retcode::SUCC,
    };
    if found == SkyCrystalFound::HintStanding {
        return answer(retcode, None);
    }

    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    state.sky_crystal = match found {
        SkyCrystalFound::Found(hint) => Some(hint),
        _ => None,
    };
    let data = state
        .sky_crystal
        .is_some()
        .then(|| sky_crystal_to_client(&state));

    answer(retcode, data)
}

fn answer(
    retcode: Retcode,
    data: Option<SkyCrystalDetectorData>,
) -> SkyCrystalDetectorQuickUseResult {
    SkyCrystalDetectorQuickUseResult {
        retcode: retcode.0,
        sky_crystal_detector_data: data,
        ..SkyCrystalDetectorQuickUseResult::default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_core::scene_progress::GadgetChains;
    use open_shen_proto::game::QuickUseWidgetReq;
    use open_shen_types::{PermissionSet, SceneId, Vec3};

    use super::*;
    use crate::config::AbilityScope;
    use crate::testing::*;
    use crate::use_plan::{UseContext, check_quick_use};

    fn stone(harness: &Harness) -> WidgetConfig {
        let data = harness.world.resource::<GameData>().0.clone();
        WidgetConfig::find(&data, LIGHT_STONE).unwrap()
    }

    fn chain_at(harness: &mut Harness, level: u32) {
        let chains = GadgetChains(BTreeMap::from([(LIGHT_STONE_CHAIN, level)]));
        harness.world.entity_mut(harness.player).insert(chains);
    }

    fn hint(config: u32) -> DetectorHint {
        DetectorHint {
            scene: SceneId(3),
            centre: Vec3::new(10.0, 300.0, 20.0),
            group: 133004001,
            config,
        }
    }

    fn hold(harness: &mut Harness, held: DetectorHint) {
        let mut entity = harness.world.entity_mut(harness.player);
        entity
            .entry::<WidgetState>()
            .or_default()
            .into_mut()
            .sky_crystal = Some(held);
    }

    #[test]
    fn light_stone_level_groups_fall_back_to_the_last() {
        let mut harness = Harness::new();
        let config = stone(&harness);
        let bare = WidgetConfig {
            level_groups: Vec::new(),
            ..config.clone()
        };

        let unrecorded = level(&harness.world, harness.player, &config);
        chain_at(&mut harness, 2);

        assert_eq!(unrecorded, 0);
        assert_eq!(level(&harness.world, harness.player, &config), 2);
        let groups = [0, 1, 2, 7].map(|at| cd_group(&config, at).0);
        assert_eq!(groups, [25, 25, 27, 27]);
        assert_eq!(cd_group(&bare, 1), CdGroupId(0));
        assert_eq!((energy_limit(&config, 2), energy_limit(&config, 3)), (4, 0));
    }

    #[test]
    fn a_light_stone_quick_use_takes_its_level_group() {
        let mut harness = Harness::new();
        harness.give(LIGHT_STONE, 1);
        harness.slot(LIGHT_STONE);
        chain_at(&mut harness, 2);
        let permissions = PermissionSet::empty();
        let cx = UseContext {
            scene: SceneId(3),
            avatar_pos: Vec3::default(),
            avatar_rot: Vec3::default(),
            in_own_world: true,
            permissions: &permissions,
        };
        let req = QuickUseWidgetReq::default();

        let plan = check_quick_use(&harness.world, harness.player, &req, &cx).unwrap();

        assert_eq!(plan.group, CdGroupId(27));
    }

    #[test]
    fn the_energy_limit_and_level_read_only_while_the_light_stone_is_slotted() {
        let mut harness = Harness::new();
        harness.give(LIGHT_STONE, 1);
        chain_at(&mut harness, 1);

        let unslotted = slotted_energy_limit(&harness.world, harness.player);
        let unslotted_level = slotted_level(&harness.world, harness.player);
        harness.slot(LIGHT_STONE);

        assert_eq!((unslotted, unslotted_level), (None, 0));
        assert_eq!(
            slotted_energy_limit(&harness.world, harness.player),
            Some(3.0)
        );
        assert_eq!(slotted_level(&harness.world, harness.player), 1);
    }

    #[test]
    fn the_light_stone_group_is_on_only_while_slotted_with_its_play_enabled() {
        let mut harness = Harness::new();
        let config = stone(&harness);
        let bare = WidgetConfig {
            ability_group: None,
            ..config.clone()
        };
        let attach = WidgetEffect::AttachAbility {
            group: LIGHT_STONE_ABILITY.to_owned(),
            scope: AbilityScope::Team,
        };
        let detach = WidgetEffect::DetachAbility {
            group: LIGHT_STONE_ABILITY.to_owned(),
            scope: AbilityScope::Team,
        };

        let effects = [(true, true), (true, false), (false, true)]
            .map(|(slotted, enabled)| group_effect(&config, slotted, enabled));
        let unslotted = slotted_group_effect(&harness.world, harness.player, true);
        harness.slot(LIGHT_STONE);

        assert_eq!(
            effects,
            [Some(attach.clone()), Some(detach.clone()), Some(detach)]
        );
        assert_eq!(group_effect(&bare, true, true), None);
        assert_eq!(unslotted, None);
        assert_eq!(
            slotted_group_effect(&harness.world, harness.player, true),
            Some(attach)
        );
    }

    #[test]
    fn a_light_stone_charge_is_refused_in_official_order() {
        let harness = Harness::new();
        let config = stone(&harness);
        let short = WidgetConfig {
            level_groups: config.level_groups[..1].to_vec(),
            ..config.clone()
        };

        assert_eq!(
            check_charge(&config, 0, false, 0.0),
            Err(Retcode::WIDGET_LIGHT_STONE_LEVEL_NOT_ENOUGH)
        );
        assert_eq!(
            check_charge(&config, 1, false, 0.0),
            Err(Retcode::MP_NOT_IN_MY_WORLD)
        );
        assert_eq!(
            check_charge(&config, 1, true, 0.9),
            Err(Retcode::WIDGET_LIGHT_STONE_ENERGY_NOT_ENOUGH)
        );
        assert_eq!(
            check_charge(&short, 1, true, 0.9),
            Err(Retcode::WIDGET_LIGHT_STONE_ENERGY_NOT_ENOUGH)
        );
        assert_eq!(
            check_charge(&short, 1, true, 1.0),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
    }

    #[test]
    fn a_charge_leaves_the_truncated_energy_less_the_cost() {
        let harness = Harness::new();
        let config = stone(&harness);
        let dearer = WidgetConfig {
            quick_use_cost: 2,
            ..config.clone()
        };

        assert_eq!(check_charge(&config, 1, true, 2.7), Ok(1.0));
        assert_eq!(check_charge(&dearer, 2, true, 2.0), Ok(0.0));
    }

    #[test]
    fn a_find_stores_the_hint_and_answers_its_data() {
        let mut harness = Harness::new();

        let result = settle_search(
            &mut harness.world,
            harness.player,
            SkyCrystalFound::Found(hint(5)),
        );
        harness.settle();

        let state = harness.state();
        assert_eq!(state.sky_crystal, Some(hint(5)));
        assert_eq!(result.retcode, 0);
        assert_eq!(
            result.sky_crystal_detector_data,
            Some(sky_crystal_to_client(&state))
        );
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_standing_hint_answers_hint_already_exist_and_keeps_it() {
        let mut harness = Harness::new();
        hold(&mut harness, hint(5));

        let result = settle_search(
            &mut harness.world,
            harness.player,
            SkyCrystalFound::HintStanding,
        );

        assert_eq!(
            result.retcode,
            Retcode::WIDGET_SKY_CRYSTAL_HINT_ALREADY_EXIST.0
        );
        assert_eq!(result.sky_crystal_detector_data, None);
        assert_eq!(harness.state().sky_crystal, Some(hint(5)));
    }

    #[test]
    fn a_miss_drops_a_got_hint_and_answers_not_found() {
        let mut harness = Harness::new();
        hold(&mut harness, hint(5));

        let missed = settle_search(
            &mut harness.world,
            harness.player,
            SkyCrystalFound::NotFound,
        );
        let all = settle_search(
            &mut harness.world,
            harness.player,
            SkyCrystalFound::AllCollected,
        );
        let away = settle_search(
            &mut harness.world,
            harness.player,
            SkyCrystalFound::NoAvatar,
        );
        harness.settle();

        assert_eq!(missed.retcode, Retcode::WIDGET_SKY_CRYSTAL_NOT_FOUND.0);
        assert_eq!(all.retcode, Retcode::WIDGET_SKY_CRYSTAL_ALL_COLLECTED.0);
        assert_eq!(away.retcode, Retcode::CAN_NOT_FIND_AVATAR.0);
        assert_eq!(harness.state().sky_crystal, None);
        assert!(harness.sent().is_empty());
    }
}
