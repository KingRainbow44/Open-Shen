//! Initial fight props of avatars and monsters, and the saved avatar state applied after them.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_resources::{
    CombatProperty, EntityMultiPlayerRow, MonsterRow, ResourcePack, monster_base_props,
};
use open_shen_types::{FightProp, LifeState};
use tracing::warn;

use super::formula::hp_ratio;
use super::notify::{PropDiff, send_diff};
use super::recalc::refresh;
use super::{FightProps, Layer};
use crate::error::CombatError;
use crate::guard::{HpGuards, PileSlot};
use crate::life::Life;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureLevel(pub u32);

/// Players counted for co-op scaling, 1 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MpScale {
    pub players: u8,
}

/// On a monster whose row names an `EntityMultiPlayerExcelConfigData` row.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonsterMpProp(pub u32);

/// What `world-combat/avatar-combat-state` loaded, applied by the avatar's first recalc.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SavedCombat {
    pub cur_hp: f32,
    pub energy: f32,
    pub life: LifeState,
}

/// The loaded `CUR_HP_DEBTS`, beside `SavedCombat` and applied with it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SavedHpDebts(pub f32);

pub(crate) type NewAvatarFilter = (Added<Avatar>, Without<FightProps>);

/// React system: fight props, `Life` and guards on every new avatar.
pub fn init_avatar_combat(world: &mut World, added: &mut QueryState<Entity, NewAvatarFilter>) {
    let avatars: Vec<Entity> = added.iter(world).collect();
    for avatar in avatars {
        let mut entity = world.entity_mut(avatar);
        entity.insert(FightProps::default());
        entity.entry::<Life>().or_insert(Life::ALIVE);
        entity.entry::<HpGuards>().or_default();
    }
}

/// HP capped at the new max (full if saved alive at 0), energy at its max; nothing is notified.
pub(crate) fn restore_saved(world: &mut World, entity: Entity) {
    let Some(saved) = world.get::<SavedCombat>(entity).copied() else {
        return;
    };
    let debts = saved_debts(world, entity);
    world
        .entity_mut(entity)
        .remove::<(SavedCombat, SavedHpDebts)>();
    let Some(mut props) = world.get_mut::<FightProps>(entity) else {
        return;
    };

    apply_saved(&mut props, saved, debts);

    if saved.life == LifeState::Dead {
        world.entity_mut(entity).insert(Life {
            state: LifeState::Dead,
            ..Life::ALIVE
        });
    }
}

/// What the avatar's first recalc will restore, for an `AvatarInfo` sent before that recalc.
pub fn saved_view(world: &World, avatar: Entity) -> Option<(FightProps, LifeState)> {
    let saved = *world.get::<SavedCombat>(avatar)?;
    let sources = world.get::<PropSources>(avatar)?;
    let mut props = FightProps::default();
    refresh(&mut props, sources);
    apply_saved(&mut props, saved, saved_debts(world, avatar));

    Some((props, saved.life))
}

fn saved_debts(world: &World, avatar: Entity) -> f32 {
    world
        .get::<SavedHpDebts>(avatar)
        .map_or(0.0, |debts| debts.0.max(0.0))
}

fn apply_saved(props: &mut FightProps, saved: SavedCombat, debts: f32) {
    let hp = if saved.life == LifeState::Dead {
        saved.cur_hp.clamp(0.0, props.max_hp())
    } else if saved.cur_hp <= 0.0 {
        props.max_hp()
    } else {
        saved.cur_hp.min(props.max_hp())
    };
    props.set_cur(FightProp::CurHp, hp);
    props.set_cur(FightProp::CurHpDebts, debts);
    if let Some((max_prop, cur_prop)) = props.burst_pool() {
        let max = props.get(max_prop, Layer::WithAbility);
        props.set_cur(cur_prop, saved.energy.clamp(0.0, max));
    }
}

/// Base props from the curve at `level`, the row's flat props, and the co-op percents.
pub fn init_monster_props(
    world: &mut World,
    monster: Entity,
    row: &MonsterRow,
    level: u32,
    mp: MpScale,
) -> Result<(), CombatError> {
    let data = world.resource::<GameData>().0.clone();
    let base = monster_base_props(data.monster(), row.id, level)
        .ok_or(CombatError::UnknownMonster(row.id, level))?;
    let mut props = vec![
        (FightProp::BaseHp, base.hp),
        (FightProp::BaseAttack, base.attack),
        (FightProp::BaseDefense, base.defense),
    ];
    props.extend(row.flat_props());
    let mp_row = data.monster().multi_players.get(row.mp_prop_id);
    let extra = mp_row.map(|mp_row| mp_percents(mp_row, mp.players));

    let mut entity = world.entity_mut(monster);
    let mut sources = entity.entry::<PropSources>().or_default().into_mut();
    PropSources::set(&mut sources, PropSource::Base, PropMap(props));
    PropSources::set(
        &mut sources,
        PropSource::Extra,
        PropMap(extra.unwrap_or_default()),
    );
    let mut fight = FightProps::default();
    refresh(&mut fight, &sources);

    entity.insert((fight, CreatureLevel(level)));
    entity.entry::<Life>().or_insert(Life::ALIVE);
    let property = config_property(&data, row);
    let mut guards = entity.entry::<HpGuards>().or_default().into_mut();
    guards
        .invincible
        .set(PileSlot::Base, property.is_invincible);
    guards.lock_hp.set(PileSlot::Base, property.is_lock_hp);
    if mp_row.is_some() {
        entity.insert(MonsterMpProp(row.mp_prop_id));
    }
    Ok(())
}

/// Official `Monster::init`'s config flags; a monster without a config has neither.
fn config_property(data: &ResourcePack, row: &MonsterRow) -> CombatProperty {
    data.path_hashes()
        .path(row.combat_config_hash)
        .and_then(|path| data.ability().entities.get(path))
        .map(|config| config.combat.property)
        .unwrap_or_default()
}

/// Official `Monster::refreshMpProp`; does nothing for a monster without an mp prop row.
pub fn refresh_mp_props(world: &mut World, monster: Entity, mp: MpScale) {
    let Some(MonsterMpProp(id)) = world.get::<MonsterMpProp>(monster).copied() else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(mp_row) = data.monster().multi_players.get(id) else {
        return;
    };
    let Some(mut props) = world.get::<FightProps>(monster).cloned() else {
        return;
    };
    let ratio = hp_ratio(props.cur_hp(), props.max_hp());

    let mut entity = world.entity_mut(monster);
    let Some(mut sources) = entity.get_mut::<PropSources>() else {
        return;
    };
    PropSources::set(
        &mut sources,
        PropSource::Extra,
        PropMap(mp_percents(mp_row, mp.players)),
    );
    refresh(&mut props, &sources);
    // Official sets HP 1 below 1e-7, so a monster at 0 comes back with 1.
    let hp = (props.max_hp() * ratio).max(0.0);
    let hp = if hp < 1e-7 { 1.0 } else { hp };
    props.set_cur(FightProp::CurHp, hp);

    let changed: BTreeMap<u32, f32> = [FightProp::MaxHp, FightProp::CurAttack, FightProp::CurHp]
        .into_iter()
        .map(|prop| (prop.code(), props.client_map()[&prop.code()]))
        .collect();
    entity.insert(props);
    send_diff(world, monster, PropDiff(changed));
}

/// `propValueVec[players - 2]` per prop; none alone, and none past a row too short, as official.
fn mp_percents(row: &EntityMultiPlayerRow, players: u8) -> Vec<(FightProp, f32)> {
    let players = usize::from(players);
    if players <= 1 {
        return Vec::new();
    }
    let mut percents = Vec::new();
    for prop in &row.prop_per {
        let Some(value) = prop.prop_value.get(players - 2) else {
            static SHORT: AtomicU32 = AtomicU32::new(0);
            let count = SHORT.fetch_add(1, Ordering::Relaxed) + 1;
            if count == 1 || count.is_power_of_two() {
                warn!(
                    "mp prop row {} has no value for {players} players ({count} so far)",
                    row.id
                );
            }
            break;
        };
        percents.push((prop.prop_type, *value));
    }
    percents
}

/// `CONST_VALUE_WORLD_LEVEL_FORMULA`: min offset, max offset, then the level cap.
const WORLD_LEVEL_FORMULA: &str = "CONST_VALUE_WORLD_LEVEL_FORMULA";
/// Official refuses an adjusted level above this and keeps the base level.
const MAX_ADJUSTED_LEVEL: i32 = 10_000;

/// Official `PlayerWorld::getAdjustedLevel`, rounded half up; the base level when not positive.
pub fn adjust_monster_level(pack: &ResourcePack, world_level: u32, base_level: u32) -> u32 {
    if world_level == 0 {
        return base_level;
    }
    let Some(row) = pack.scene().world_levels.get(world_level) else {
        return base_level;
    };
    let consts = &pack.item().const_values;
    let slot = |index: usize| -> Option<i32> {
        consts
            .get(WORLD_LEVEL_FORMULA)?
            .get(index)?
            .trim()
            .parse()
            .ok()
    };
    let (Some(min), Some(max), Some(cap)) = (slot(0), slot(1), slot(2)) else {
        return base_level;
    };

    let monster_level = row.monster_level as i32;
    let divisor = (monster_level + max).min(cap) - 1;
    if divisor == 0 {
        return base_level;
    }
    let spread = (max - min) as f32 / divisor as f32;
    let adjusted =
        (spread * (base_level as f32 - 1.0) + monster_level as f32 + min as f32 + 0.5) as i32;
    if adjusted <= 0 || adjusted > MAX_ADJUSTED_LEVEL {
        return base_level;
    }
    adjusted as u32
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use open_shen_proto::MessageKind;
    use open_shen_proto::game::AvatarFightPropNotify;
    use open_shen_resources::{
        AbilityTables, AvatarCurveRow, CombatProperty, ConfigCombat, ConfigEntity, ConstValueRow,
        ConstValues, CurveInfo, ItemTables, MonsterTables, MultiPlayerProp, PathHash,
        PathHashIndex, PathHashRow, PropGrowCurve, SceneTables, Table, WorldLevelRow,
    };
    use open_shen_types::{ElementType, MonsterId};

    use super::*;
    use crate::props::recalc::recalc_fight_props;
    use crate::props::testing::{sources, with_base};
    use crate::testing::{GUID, OWNER, Scene};

    const HILI: MonsterId = MonsterId(21010101);
    const ROWLESS: MonsterId = MonsterId(21010102);
    const LOCKED: MonsterId = MonsterId(21010103);
    const LOCKED_CONFIG: &str = "BinOutput/Monster/ConfigMonster_Locked.json";
    const CENTAUR: MonsterId = MonsterId(26140105);
    const CENTAUR_MP: u32 = 106;

    fn locked() -> MonsterRow {
        MonsterRow {
            id: LOCKED,
            combat_config_hash: PathHash(9),
            ..hili()
        }
    }

    /// Hilichurl's stats under an mp row in 101-109, only in `EntityMultiPlayerExcelConfigData`.
    fn centaur() -> MonsterRow {
        MonsterRow {
            id: CENTAUR,
            mp_prop_id: CENTAUR_MP,
            ..hili()
        }
    }

    fn hili() -> MonsterRow {
        MonsterRow {
            id: HILI,
            hp_base: 13.584,
            attack_base: 22.608,
            defense_base: 500.0,
            prop_grow_curves: vec![
                grow(FightProp::BaseHp, "GROW_CURVE_HP"),
                grow(FightProp::BaseAttack, "GROW_CURVE_ATTACK"),
                grow(FightProp::BaseDefense, "GROW_CURVE_DEFENSE"),
            ],
            mp_prop_id: 1,
            physical_sub_hurt: 0.1,
            ..MonsterRow::default()
        }
    }

    fn grow(prop_type: FightProp, grow_curve: &str) -> PropGrowCurve {
        PropGrowCurve {
            prop_type,
            grow_curve: grow_curve.to_owned(),
        }
    }

    fn curve(level: u32, hp: f32, attack: f32) -> AvatarCurveRow {
        let info = |grow_curve: &str, value| CurveInfo {
            grow_curve: grow_curve.to_owned(),
            value,
        };
        AvatarCurveRow {
            level,
            curve_infos: vec![
                info("GROW_CURVE_HP", hp),
                info("GROW_CURVE_ATTACK", attack),
                info("GROW_CURVE_DEFENSE", 1.0),
            ],
        }
    }

    fn consts(formula: [&str; 3]) -> ConstValues {
        let row = ConstValueRow {
            name: WORLD_LEVEL_FORMULA.to_owned(),
            value: formula.map(str::to_owned).to_vec(),
        };
        ConstValues::from_rows("ConstValueExcelConfigData.json", vec![row]).unwrap()
    }

    fn mp_row(id: u32, hp: [f32; 3], attack: [f32; 3]) -> EntityMultiPlayerRow {
        let percent = |prop_type, values: [f32; 3]| MultiPlayerProp {
            prop_type,
            prop_value: values.to_vec(),
        };
        EntityMultiPlayerRow {
            id,
            prop_per: vec![
                percent(FightProp::HpMpPercent, hp),
                percent(FightProp::AttackMpPercent, attack),
            ],
        }
    }

    /// Hilichurl's 7.2 row and curves at 1 and 90, mp rows 1 (3.4) and 106, world levels 1 and 8.
    fn pack(formula: [&str; 3]) -> ResourcePack {
        let mut pack = ResourcePack::for_tests("7.2.0");
        let rowless = MonsterRow {
            id: ROWLESS,
            mp_prop_id: 0,
            ..hili()
        };
        let mp_rows = vec![
            mp_row(1, [0.5, 1.0, 1.5], [0.1, 0.25, 0.4]),
            mp_row(CENTAUR_MP, [0.7, 1.35, 1.95], [0.15, 0.3, 0.45]),
        ];
        pack.set_monster(MonsterTables {
            monsters: Table::from_rows("monsters", vec![hili(), rowless, locked(), centaur()])
                .unwrap(),
            curves: Table::from_rows(
                "curves",
                vec![curve(1, 5.367859, 2.02052), curve(90, 1792.851, 151.52367)],
            )
            .unwrap(),
            multi_players: Table::from_rows("multi", mp_rows).unwrap(),
            ..MonsterTables::default()
        });
        let level = |level, monster_level| WorldLevelRow {
            level,
            monster_level,
        };
        pack.set_scene(SceneTables {
            world_levels: Table::from_rows("levels", vec![level(1, 26), level(8, 90)]).unwrap(),
            ..SceneTables::default()
        });
        pack.set_item(ItemTables {
            const_values: consts(formula),
            ..ItemTables::default()
        });
        let path = PathHashRow {
            hash: PathHash(9),
            path: LOCKED_CONFIG.to_owned(),
        };
        pack.set_path_hashes(PathHashIndex::from_rows(vec![path]).unwrap());
        let property = CombatProperty {
            is_lock_hp: true,
            is_invincible: true,
        };
        let config = ConfigEntity {
            combat: ConfigCombat {
                property,
                ..ConfigCombat::default()
            },
            ..ConfigEntity::default()
        };
        pack.set_ability(AbilityTables {
            entities: HashMap::from([(LOCKED_CONFIG.to_owned(), config)]),
            ..AbilityTables::default()
        });
        pack
    }

    fn scene_with_pack() -> Scene {
        let mut scene = Scene::new();
        let pack = pack(["-15", "15", "60"]);
        scene.world.insert_resource(GameData(Arc::new(pack)));
        scene
    }

    fn close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.01, "{actual} != {expected}");
    }

    #[test]
    fn a_monster_at_level_90_gets_curve_scaled_base_props() {
        let mut scene = scene_with_pack();
        let monster = scene.world.spawn_empty().id();

        init_monster_props(
            &mut scene.world,
            monster,
            &hili(),
            90,
            MpScale { players: 1 },
        )
        .unwrap();

        let props = scene.world.get::<FightProps>(monster).unwrap();
        close(props.max_hp(), 13.584 * 1792.851);
        close(props.cur_hp(), props.max_hp());
        close(
            props.get(FightProp::CurAttack, Layer::Base),
            22.608 * 151.52367,
        );
        close(props.get(FightProp::CurDefense, Layer::Base), 500.0);
        close(props.get(FightProp::PhysicalSubHurt, Layer::Base), 0.1);
        assert!(
            props
                .client_map()
                .contains_key(&FightProp::FireSubHurt.code())
        );
        assert_eq!(
            scene.world.get::<CreatureLevel>(monster),
            Some(&CreatureLevel(90))
        );
        assert_eq!(scene.world.get::<Life>(monster), Some(&Life::ALIVE));
    }

    #[test]
    fn a_monster_config_lock_and_invincible_set_the_base_slots() {
        let mut scene = scene_with_pack();
        let (plain, guarded) = (
            scene.world.spawn_empty().id(),
            scene.world.spawn_empty().id(),
        );

        for (monster, row) in [(plain, hili()), (guarded, locked())] {
            init_monster_props(&mut scene.world, monster, &row, 90, MpScale { players: 1 })
                .unwrap();
        }

        assert_eq!(
            scene.world.get::<HpGuards>(plain),
            Some(&HpGuards::default())
        );
        let mut expected = HpGuards::default();
        expected.invincible.set(PileSlot::Base, true);
        expected.lock_hp.set(PileSlot::Base, true);
        assert_eq!(scene.world.get::<HpGuards>(guarded), Some(&expected));
    }

    #[test]
    fn an_unknown_monster_fails_init() {
        let mut scene = scene_with_pack();
        let monster = scene.world.spawn_empty().id();
        let row = MonsterRow {
            id: MonsterId(1),
            ..hili()
        };

        let result =
            init_monster_props(&mut scene.world, monster, &row, 90, MpScale { players: 1 });
        assert!(matches!(
            result,
            Err(CombatError::UnknownMonster(MonsterId(1), 90))
        ));
        let result = init_monster_props(
            &mut scene.world,
            monster,
            &hili(),
            2,
            MpScale { players: 1 },
        );
        assert!(matches!(result, Err(CombatError::UnknownMonster(HILI, 2))));
        assert!(scene.world.get::<FightProps>(monster).is_none());
    }

    #[test]
    fn a_two_player_monster_gets_the_first_mp_percent_column() {
        let mut scene = scene_with_pack();
        let monster = scene.world.spawn_empty().id();

        init_monster_props(
            &mut scene.world,
            monster,
            &hili(),
            90,
            MpScale { players: 2 },
        )
        .unwrap();

        let props = scene.world.get::<FightProps>(monster).unwrap();
        close(props.max_hp(), 13.584 * 1792.851 * 1.5);
        close(
            props.get(FightProp::CurAttack, Layer::Base),
            22.608 * 151.52367 * 1.1,
        );
    }

    #[test]
    fn a_monster_naming_a_10x_mp_row_scales_by_the_player_count() {
        let mut scene = scene_with_pack();
        let scaled = [(2, 1.7, 1.15), (3, 2.35, 1.3), (4, 2.95, 1.45)];

        for (players, hp_factor, attack_factor) in scaled {
            let monster = scene.world.spawn_empty().id();
            init_monster_props(
                &mut scene.world,
                monster,
                &centaur(),
                90,
                MpScale { players },
            )
            .unwrap();

            let props = scene.world.get::<FightProps>(monster).unwrap();
            let attack = props.get(FightProp::CurAttack, Layer::Base);
            close(props.max_hp() / (13.584 * 1792.851), hp_factor);
            close(attack / (22.608 * 151.52367), attack_factor);
            assert_eq!(
                scene.world.get::<MonsterMpProp>(monster),
                Some(&MonsterMpProp(CENTAUR_MP))
            );
        }
    }

    #[test]
    fn refresh_mp_props_rescales_and_keeps_the_hp_ratio() {
        let mut scene = scene_with_pack();
        let monster = scene.monster(FightProps::default());
        scene.show(monster);
        init_monster_props(
            &mut scene.world,
            monster,
            &hili(),
            1,
            MpScale { players: 1 },
        )
        .unwrap();
        let max = scene.world.get::<FightProps>(monster).unwrap().max_hp();
        let mut props = scene.world.get_mut::<FightProps>(monster).unwrap();
        props.set_cur(FightProp::CurHp, max / 2.0);

        refresh_mp_props(&mut scene.world, monster, MpScale { players: 3 });

        let props = scene.world.get::<FightProps>(monster).unwrap();
        close(props.max_hp(), max * 2.0);
        close(props.cur_hp(), max);
        let [(_, notify)] = scene
            .sent::<open_shen_proto::game::EntityFightPropUpdateNotify>()
            .try_into()
            .unwrap();
        let codes: Vec<u32> = notify.fight_prop_map.keys().copied().collect();
        let expected = [FightProp::CurHp, FightProp::MaxHp, FightProp::CurAttack];
        let mut expected: Vec<u32> = expected.iter().map(|prop| prop.code()).collect();
        expected.sort_unstable();
        assert_eq!(codes, expected);
    }

    #[test]
    fn refresh_mp_props_ignores_a_monster_without_an_mp_row() {
        let mut scene = scene_with_pack();
        let monster = scene.monster(FightProps::default());
        scene.show(monster);
        let row = MonsterRow {
            id: ROWLESS,
            mp_prop_id: 0,
            ..hili()
        };
        init_monster_props(&mut scene.world, monster, &row, 1, MpScale { players: 1 }).unwrap();
        let before = scene.world.get::<FightProps>(monster).cloned();

        refresh_mp_props(&mut scene.world, monster, MpScale { players: 4 });

        assert_eq!(scene.world.get::<FightProps>(monster).cloned(), before);
        assert!(scene.kinds().is_empty());
    }

    #[test]
    fn adjusted_level_follows_the_official_formula() {
        let pack = pack(["-15", "15", "60"]);

        assert_eq!(adjust_monster_level(&pack, 1, 1), 11);
        assert_eq!(adjust_monster_level(&pack, 1, 30), 33);
        assert_eq!(adjust_monster_level(&pack, 1, 41), 41);
        assert_eq!(adjust_monster_level(&pack, 8, 1), 75);
        assert_eq!(adjust_monster_level(&pack, 8, 60), 105);
        assert_eq!(adjust_monster_level(&pack, 0, 30), 30);
        assert_eq!(adjust_monster_level(&pack, 5, 30), 30);
    }

    #[test]
    fn a_non_positive_adjusted_level_falls_back_to_the_base_level() {
        let pack = pack(["-50", "15", "60"]);

        assert_eq!(adjust_monster_level(&pack, 1, 1), 1);
    }

    fn avatar_world() -> (Scene, Entity, Schedule) {
        let mut scene = Scene::new();
        let base = sources(&[(
            PropSource::Base,
            &[(FightProp::BaseHp, 1000.0), (FightProp::MaxIceEnergy, 40.0)],
        )]);
        let avatar = scene.avatar(FightProps::default());
        scene
            .world
            .entity_mut(avatar)
            .remove::<FightProps>()
            .insert(base);
        let mut schedule = Schedule::default();
        schedule.add_systems((init_avatar_combat, recalc_fight_props).chain());
        (scene, avatar, schedule)
    }

    #[test]
    fn a_new_avatar_starts_alive_at_full_hp() {
        let (mut scene, avatar, mut schedule) = avatar_world();

        schedule.run(&mut scene.world);

        let props = scene.world.get::<FightProps>(avatar).unwrap();
        assert_eq!((props.cur_hp(), props.max_hp()), (1000.0, 1000.0));
        assert_eq!(scene.world.get::<Life>(avatar), Some(&Life::ALIVE));
    }

    #[test]
    fn the_first_recalc_sends_the_restored_props_to_the_owner_alone() {
        let (mut scene, avatar, mut schedule) = avatar_world();
        scene.show(avatar);
        scene.world.entity_mut(avatar).insert(SavedCombat {
            cur_hp: 321.0,
            energy: 12.0,
            life: LifeState::Alive,
        });

        schedule.run(&mut scene.world);

        assert_eq!(scene.kinds(), [MessageKind::AvatarFightPropNotify]);
        let [(to, notify)] = scene.sent::<AvatarFightPropNotify>().try_into().unwrap();
        assert_eq!(to, Recipient::Player(OWNER));
        assert_eq!(notify.avatar_guid, GUID.0);
        assert_eq!(notify.fight_prop_map[&FightProp::CurHp.code()], 321.0);
        assert_eq!(notify.fight_prop_map[&FightProp::MaxHp.code()], 1000.0);
    }

    #[test]
    fn a_monster_first_recalc_sends_nothing() {
        let mut scene = Scene::new();
        let base = sources(&[(PropSource::Base, &[(FightProp::BaseHp, 1000.0)])]);
        let monster = scene.monster(FightProps::default());
        scene.world.entity_mut(monster).insert(base);
        scene.show(monster);
        let mut schedule = Schedule::default();
        schedule.add_systems(recalc_fight_props);

        schedule.run(&mut scene.world);

        assert!(scene.kinds().is_empty());
    }

    #[test]
    fn a_saved_living_avatar_at_zero_hp_restores_at_full_hp() {
        let (mut scene, avatar, mut schedule) = avatar_world();
        scene.world.entity_mut(avatar).insert(SavedCombat {
            cur_hp: 0.0,
            energy: 0.0,
            life: LifeState::Alive,
        });

        schedule.run(&mut scene.world);

        assert_eq!(
            scene.world.get::<FightProps>(avatar).unwrap().cur_hp(),
            1000.0
        );
        let life = scene.world.get::<Life>(avatar).unwrap();
        assert_eq!(life.state, LifeState::Alive);
    }

    #[test]
    fn a_saved_hp_above_the_new_max_is_clamped() {
        let (mut scene, avatar, mut schedule) = avatar_world();
        scene.world.entity_mut(avatar).insert(SavedCombat {
            cur_hp: 4000.0,
            energy: 90.0,
            life: LifeState::Alive,
        });

        schedule.run(&mut scene.world);

        let props = scene.world.get::<FightProps>(avatar).unwrap();
        assert_eq!(props.cur_hp(), 1000.0);
        assert_eq!(props.energy(), Some((ElementType::Ice, 40.0, 40.0)));
        assert!(scene.world.get::<SavedCombat>(avatar).is_none());
    }

    #[test]
    fn a_saved_energy_refills_a_special_gauge_up_to_its_size() {
        let base = [
            (FightProp::BaseHp, 1000.0),
            (FightProp::MaxSpecialEnergy, 100.0),
        ];
        let mut props = with_base(&base);
        let saved = SavedCombat {
            cur_hp: 500.0,
            energy: 140.0,
            life: LifeState::Alive,
        };

        apply_saved(&mut props, saved, 0.0);

        assert_eq!(props.special_energy(), Some((100.0, 100.0)));
        assert_eq!(props.energy(), None);
    }

    #[test]
    fn a_saved_hp_below_max_is_kept() {
        let (mut scene, avatar, mut schedule) = avatar_world();
        scene.world.entity_mut(avatar).insert(SavedCombat {
            cur_hp: 321.0,
            energy: 12.0,
            life: LifeState::Alive,
        });

        schedule.run(&mut scene.world);

        let props = scene.world.get::<FightProps>(avatar).unwrap();
        assert_eq!(props.cur_hp(), 321.0);
        assert_eq!(props.energy(), Some((ElementType::Ice, 12.0, 40.0)));
    }

    #[test]
    fn a_saved_hp_debt_is_restored_by_the_first_recalc() {
        let (mut scene, avatar, mut schedule) = avatar_world();
        let saved = SavedCombat {
            cur_hp: 321.0,
            energy: 0.0,
            life: LifeState::Alive,
        };
        let mut entity = scene.world.entity_mut(avatar);
        entity.insert((saved, SavedHpDebts(750.0)));

        schedule.run(&mut scene.world);

        let props = scene.world.get::<FightProps>(avatar).unwrap();
        assert_eq!(props.get(FightProp::CurHpDebts, Layer::Base), 750.0);
    }

    #[test]
    fn the_saved_view_shows_what_the_first_recalc_restores() {
        for life in [LifeState::Alive, LifeState::Dead] {
            let (mut scene, avatar, mut schedule) = avatar_world();
            let saved = SavedCombat {
                cur_hp: 321.0,
                energy: 12.0,
                life,
            };
            scene.world.entity_mut(avatar).insert(saved);

            let (view, state) = saved_view(&scene.world, avatar).unwrap();
            schedule.run(&mut scene.world);

            let props = scene.world.get::<FightProps>(avatar).unwrap();
            assert_eq!(view.client_map(), props.client_map());
            assert_eq!(state, scene.world.get::<Life>(avatar).unwrap().state);
        }
    }

    #[test]
    fn an_avatar_without_a_saved_state_has_no_saved_view() {
        let (mut scene, avatar, mut schedule) = avatar_world();
        assert!(saved_view(&scene.world, avatar).is_none());

        scene.world.entity_mut(avatar).insert(SavedCombat {
            cur_hp: 321.0,
            energy: 12.0,
            life: LifeState::Alive,
        });
        schedule.run(&mut scene.world);

        assert!(saved_view(&scene.world, avatar).is_none());
    }

    #[test]
    fn an_avatar_saved_dead_stays_dead_with_its_saved_hp() {
        let (mut scene, avatar, mut schedule) = avatar_world();
        scene.world.entity_mut(avatar).insert(SavedCombat {
            cur_hp: 500.0,
            energy: 0.0,
            life: LifeState::Dead,
        });

        schedule.run(&mut scene.world);

        assert_eq!(
            scene.world.get::<FightProps>(avatar).unwrap().cur_hp(),
            500.0
        );
        let life = scene.world.get::<Life>(avatar).unwrap();
        assert_eq!(life.state, LifeState::Dead);
    }
}
