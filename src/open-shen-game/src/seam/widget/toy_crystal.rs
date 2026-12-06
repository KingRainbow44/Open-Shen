//! The crystal toy's quick use: the energy it spends from its regional play meter.

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::regional_play::{set_var, var_value};
use open_shen_feature_widget::config::WidgetConfig;
use open_shen_feature_widget::toy_crystal::check_energy;
use open_shen_feature_widget::use_plan::{WidgetUsePlan, apply_use};
use open_shen_types::Retcode;
use tracing::debug;

/// Official `WidgetToyCrystal::onQuickUse` past the cooldown: the energy, then the group.
pub(super) fn use_toy_crystal(
    world: &mut World,
    player: Entity,
    plan: WidgetUsePlan,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let config = WidgetConfig::find(&data, plan.material).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let meter = config
        .meter
        .ok_or(Retcode::WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH)?;

    let energy = var_value(world, player, meter);
    let left = check_energy(config.energy_cost, energy)?;
    set_var(world, player, meter, left).map_err(|refused| {
        debug!("crystal toy energy not spent: {refused:?}");
        Retcode::WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH
    })?;

    apply_use(world, player, plan);

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_feature_exploration::regional_play::enter_scene;
    use open_shen_feature_widget::cooldown::Cooldowns;
    use open_shen_feature_widget::slot::WidgetSlots;
    use open_shen_player_core::item::{self, ActionReason};
    use open_shen_proto::game::{ActionReasonType, QuickUseWidgetReq};
    use open_shen_resources::{
        AvatarTables, CdGroupRow, ExplorationTables, ItemTables, MaterialRow,
        MichiaeAntiErosionRow, RegionalPlayConfig, RegionalPlayConfigs, RegionalPlayType,
        RegionalPlayVar, RegionalPlayVarType, ResourcePack, Table, WeaponTables, WidgetOccupyTag,
        WidgetRow, WidgetTables,
    };
    use open_shen_types::{ClientSeq, ItemCount, ItemId, ItemType, SceneId, Uid, UnixMillis};
    use open_shen_world_scene::world::{WorldMode, WorldState};

    use super::*;

    const UID: Uid = Uid(10001);
    const SCENE: SceneId = SceneId(7);
    const CRYSTAL: ItemId = ItemId(220049);
    const GROUP: u32 = 24;
    const ENERGY: RegionalPlayVarType = RegionalPlayVarType::MichiaeMatsuriCrystalEnergy;

    /// The 7.2 crystal row: cost 6 from the crystal energy, capped at 300 by the anti erosion row.
    fn crystal_pack() -> ResourcePack {
        let row = WidgetRow {
            material: CRYSTAL,
            type_name: "ConfigWidgetToyCrystal".to_owned(),
            tags: vec![WidgetOccupyTag::ActionPanel],
            cd_group: GROUP,
            energy_cost: 6.0,
            meter_type: "MichiaeMatsuriCrystalEnergy".to_owned(),
            ..WidgetRow::default()
        };
        let mut widgets: WidgetTables = [row].into_iter().collect();
        let group = CdGroupRow {
            success_s: 10.0,
            fail_s: 0.0,
            is_under_time_scale: false,
        };
        widgets.cd_groups.insert(GROUP, group);
        let material = MaterialRow {
            id: CRYSTAL,
            item_type: ItemType::Material,
            stack_limit: 1,
            ..MaterialRow::default()
        };
        let play = RegionalPlayConfig {
            name: "MichiaeMatsuri".to_owned(),
            play_type: RegionalPlayType::MichiaeMatsuri,
            bind_scene: SCENE,
            ability_group_name_list: Vec::new(),
            is_team: true,
            var_list: vec![RegionalPlayVar {
                var_type: ENERGY,
                init_value: 0.0,
                is_can_be_reset_after_respawn: false,
            }],
            offering_id: 0,
            sgvs: Default::default(),
        };
        let plays = BTreeMap::from([("MichiaeMatsuri".to_owned(), play)]);
        let anti = MichiaeAntiErosionRow {
            foundation_level: 0,
            crystal_energy_max_limit: 300.0,
            ..MichiaeAntiErosionRow::default()
        };
        let exploration = ExplorationTables {
            regional_plays: RegionalPlayConfigs::new("plays", plays).unwrap(),
            michiae_anti_erosions: Table::from_rows("anti erosions", vec![anti]).unwrap(),
            ..ExplorationTables::default()
        };

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables::default());
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![material]).unwrap(),
            ..ItemTables::default()
        });
        pack.set_widget(widgets);
        pack.set_exploration(exploration);
        pack
    }

    /// The owner holding the slotted crystal with `energy`, in the play's scene.
    fn charged(energy: f32) -> (World, Entity) {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_feature_widget::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(crystal_pack()),
            now: UnixMillis(1_795_003_200_000),
        };
        let mut world = registry.new_world(&init, &|_| {}).world;
        let root = world.spawn_empty().id();
        world.insert_resource(WorldState {
            owner: UID,
            mode: WorldMode::Single,
            main_scene: Some(SceneId(3)),
            root,
            owner_pause: ClockState::Running,
        });

        let save = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, UID, &save, WorldRole::Owner)
            .unwrap();
        let crystal = ItemCount {
            item: CRYSTAL,
            count: 1,
        };
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut world, player, &[crystal], reason);
        let slots = WidgetSlots {
            quick_use: Some(CRYSTAL),
            ..WidgetSlots::default()
        };
        world.entity_mut(player).insert(slots);
        enter_scene(&mut world, player, SCENE, |_, _| {});
        set_var(&mut world, player, ENERGY, energy).unwrap();

        (world, player)
    }

    /// Through the seam's handler, so the crystal's own arm of its effect match is covered.
    fn quick_use(world: &mut World, player: Entity) -> i32 {
        let ctx = HandlerCtx {
            uid: UID,
            player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };
        let rsp = super::super::on_quick_use(world, &ctx, QuickUseWidgetReq::default());

        rsp.retcode
    }

    fn cooling(world: &World, player: Entity) -> Vec<u32> {
        let cooldowns = world.get::<Cooldowns>(player).cloned().unwrap_or_default();
        cooldowns.groups.keys().map(|group| group.0).collect()
    }

    #[test]
    fn a_crystal_quick_use_spends_its_energy_and_starts_its_group() {
        let (mut world, player) = charged(10.0);

        let used = quick_use(&mut world, player);

        assert_eq!(used, Retcode::SUCC.0);
        assert_eq!(var_value(&world, player, ENERGY), 4.0);
        assert_eq!(cooling(&world, player), [GROUP]);
    }

    #[test]
    fn a_crystal_quick_use_short_of_energy_is_refused_before_its_group_starts() {
        let (mut world, player) = charged(5.0);

        let used = quick_use(&mut world, player);

        assert_eq!(used, Retcode::WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH.0);
        assert_eq!(var_value(&world, player, ENERGY), 5.0);
        assert!(cooling(&world, player).is_empty());
    }
}
