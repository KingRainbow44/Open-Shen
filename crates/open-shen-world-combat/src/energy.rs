//! Elemental energy: particles, orbs, items and skill costs.

use std::collections::BTreeMap;
use std::str::FromStr;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ChangeEnergyReason, EntityFightPropChangeReasonNotify, PropChangeReason,
};
use open_shen_resources::{ConstValues, ItemUse, ItemUseOp, MaterialRow};
use open_shen_types::{ElementType, FightProp};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::{CurrentAvatar, OnField, current_avatar};

use crate::events::ElementEnergyItemUsed;
use crate::life::is_alive;
use crate::props::notify::{PropDiff, send_diff};
use crate::props::{FightProps, Layer};

/// `Ball` and `All` carry the use param already multiplied by the item count, as official.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EnergyGain {
    /// The ability `ReviveElemEnergy`, on one avatar.
    Flat(f32),
    /// `ITEM_USE_ADD_ELEM_ENERGY`, on the player's scene team.
    Ball {
        element: ElementType,
        same: f32,
        other: f32,
    },
    /// `ITEM_USE_ADD_ALL_ENERGY`, on the player's scene team.
    All(f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldPosition {
    OnField,
    OffField,
}

/// `CONST_VALUE_ENERGY_RECHANGE_RATIO`: (on field, off field) per team size 1 to 4.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct EnergyRatios(pub [(f32, f32); 4]);

const ENERGY_RATIO: &str = "CONST_VALUE_ENERGY_RECHANGE_RATIO";

impl Default for EnergyRatios {
    /// The 7.2 constant, for a pack without it.
    fn default() -> Self {
        Self([(1.0, 1.0), (1.0, 0.8), (1.0, 0.7), (1.0, 0.6)])
    }
}

impl EnergyRatios {
    /// Four `"on,off"` slots; `None` unless all four parse.
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let slots = consts.get(ENERGY_RATIO)?;
        let mut ratios = [(0.0, 0.0); 4];
        for (ratio, slot) in ratios.iter_mut().zip(slots.get(..4)?) {
            let (on, off) = slot.split_once(',')?;
            *ratio = (on.trim().parse().ok()?, off.trim().parse().ok()?);
        }
        Some(Self(ratios))
    }

    fn get(&self, team_size: usize, field: FieldPosition) -> f32 {
        let (on, off) = self.0[team_size.clamp(1, 4) - 1];
        match field {
            FieldPosition::OnField => on,
            FieldPosition::OffField => off,
        }
    }
}

pub fn energy_element(props: &FightProps) -> Option<ElementType> {
    props.energy().map(|(element, _, _)| element)
}

#[allow(clippy::too_many_arguments)] // Mirrors the official item formula's inputs one for one.
pub fn ball_energy(
    gain_element: ElementType,
    avatar_element: ElementType,
    same: f32,
    other: f32,
    team_size: usize,
    field: FieldPosition,
    charge_efficiency: f32,
    ratios: &EnergyRatios,
) -> f32 {
    let base = if gain_element == avatar_element {
        same
    } else {
        other
    };
    base * charge_efficiency.max(0.0) * ratios.get(team_size, field)
}

/// Energy actually added after the clamps; `params` go into each reason notify.
pub fn add_energy(
    world: &mut World,
    avatar: Entity,
    gain: EnergyGain,
    reason: PropChangeReason,
    params: &[u32],
) -> f32 {
    let EnergyGain::Flat(amount) = gain else {
        return add_team_energy(world, avatar, gain, reason, params);
    };
    change_energy(
        world,
        avatar,
        Pool::Element,
        Change::Add(amount),
        reason,
        ChangeEnergyReason::NONE,
        params,
    )
}

/// A special gauge's change clamped into `0..=max`; an avatar without a gauge gets nothing.
pub fn add_special_energy(
    world: &mut World,
    avatar: Entity,
    delta: f32,
    reason: PropChangeReason,
) -> f32 {
    change_energy(
        world,
        avatar,
        Pool::Special,
        Change::Add(delta),
        reason,
        ChangeEnergyReason::NONE,
        &[],
    )
}

/// `CHANGE_ENERGY_REASON_SKILL_START` on a special gauge, for a burst that spends it.
pub fn clear_special_energy(world: &mut World, avatar: Entity) {
    change_energy(
        world,
        avatar,
        Pool::Special,
        Change::Clear,
        PropChangeReason::NONE,
        ChangeEnergyReason::SKILL_START,
        &[],
    );
}

/// Official `PlayerItemComp::internalUseItem`: the player's own avatars in the scene team.
fn add_team_energy(
    world: &mut World,
    avatar: Entity,
    gain: EnergyGain,
    reason: PropChangeReason,
    params: &[u32],
) -> f32 {
    let Some((player, _)) = owner_of(world, avatar) else {
        return 0.0;
    };
    emit(world, ElementEnergyItemUsed { player });
    let team = scene_team(world, player);
    let ratios = world
        .get_resource::<EnergyRatios>()
        .copied()
        .unwrap_or_default();
    let mut added = 0.0;
    for (member, field) in &team {
        if !is_alive(world, *member) {
            continue;
        }
        let Some(props) = world.get::<FightProps>(*member) else {
            continue;
        };
        let Some(element) = energy_element(props) else {
            continue;
        };
        let charge = props.get(
            open_shen_types::FightProp::ChargeEfficiency,
            Layer::WithAbility,
        );
        let amount = match gain {
            EnergyGain::Ball {
                element: ball,
                same,
                other,
            } => ball_energy(
                ball,
                element,
                same,
                other,
                team.len(),
                *field,
                charge,
                &ratios,
            ),
            EnergyGain::All(value) => ball_energy(
                element,
                element,
                value,
                value,
                team.len(),
                *field,
                charge,
                &ratios,
            ),
            EnergyGain::Flat(_) => unreachable!("flat gains go to one avatar"),
        };
        added += change_energy(
            world,
            *member,
            Pool::Element,
            Change::Add(amount),
            reason,
            ChangeEnergyReason::NONE,
            params,
        );
    }
    added
}

/// Official `internalUseItem`'s energy ops times `count`; None for another op or a bad param.
pub fn item_energy(item_use: &ItemUse, count: u32) -> Option<EnergyGain> {
    let params = &item_use.use_param;
    let count = count as f32;

    match item_use.use_op {
        ItemUseOp::AddElemEnergy => Some(EnergyGain::Ball {
            element: ElementType::from_code(use_param(params, 0)?)?,
            same: use_param::<f32>(params, 1)? * count,
            other: use_param::<f32>(params, 2)? * count,
        }),
        ItemUseOp::AddAllEnergy => Some(EnergyGain::All(use_param::<f32>(params, 0)? * count)),
        _ => None,
    }
}

/// Official `strVecToNum`: an empty param reads as 0, only a missing or non-numeric one fails.
fn use_param<T: FromStr + Default>(params: &[String], index: usize) -> Option<T> {
    let param = params.get(index)?.trim();
    if param.is_empty() {
        return Some(T::default());
    }

    param.parse().ok()
}

/// A used or picked energy item on the player's scene team; false when `row` adds no energy.
pub fn use_energy_item(world: &mut World, player: Entity, row: &MaterialRow, count: u32) -> bool {
    let gains: Vec<EnergyGain> = row
        .item_use
        .iter()
        .filter_map(|item_use| item_energy(item_use, count))
        .collect();
    let Some(avatar) = current_avatar(world, player) else {
        return !gains.is_empty();
    };

    for gain in &gains {
        add_energy(
            world,
            avatar,
            *gain,
            PropChangeReason::ENERGY_BALL,
            &[row.id.0],
        );
    }

    !gains.is_empty()
}

/// `CHANGE_ENERGY_REASON_SKILL_START`, for a skill that costs energy.
pub fn clear_energy(world: &mut World, avatar: Entity) {
    change_energy(
        world,
        avatar,
        Pool::Element,
        Change::Clear,
        PropChangeReason::NONE,
        ChangeEnergyReason::SKILL_START,
        &[],
    );
}

/// Official `setCurEnergy(0, notify)`, no reason named: `Avatar::onDie`, `changeSkillDepotId`.
pub fn zero_energy(world: &mut World, avatar: Entity) {
    change_energy(
        world,
        avatar,
        Pool::Element,
        Change::Clear,
        PropChangeReason::NONE,
        ChangeEnergyReason::NONE,
        &[],
    );
}

#[derive(Clone, Copy)]
enum Change {
    Add(f32),
    Clear,
}

/// Particles, items and `ReviveElemEnergy` never reach a special gauge.
#[derive(Clone, Copy)]
enum Pool {
    Element,
    Special,
}

/// The reason notify goes out even for a zero change, as the official item path sends it.
fn change_energy(
    world: &mut World,
    avatar: Entity,
    pool: Pool,
    change: Change,
    reason: PropChangeReason,
    energy_reason: ChangeEnergyReason,
    params: &[u32],
) -> f32 {
    let Some(mut props) = world.get_mut::<FightProps>(avatar) else {
        return 0.0;
    };
    let pool_props = match pool {
        Pool::Element => props.energy_props().map(|(_, max, cur)| (max, cur)),
        Pool::Special => props
            .special_energy()
            .map(|_| (FightProp::MaxSpecialEnergy, FightProp::CurSpecialEnergy)),
    };
    let Some((max_prop, cur_prop)) = pool_props else {
        return 0.0;
    };
    let max = props.get(max_prop, Layer::WithAbility);
    let old = props.get(cur_prop, Layer::Base);
    let new = match change {
        Change::Add(amount) => (old + amount).clamp(0.0, max),
        Change::Clear => 0.0,
    };
    props.set_cur(cur_prop, new);
    let delta = new - old;

    if delta.abs() > f32::EPSILON {
        let changed = BTreeMap::from([(cur_prop.code(), new)]);
        send_diff(world, avatar, PropDiff(changed));
    }
    if let Some(in_scene) = world.get::<InScene>(avatar).copied() {
        let viewers = viewers_of(world, avatar);
        if !viewers.is_empty() {
            let notify = EntityFightPropChangeReasonNotify {
                param_list: params.to_vec(),
                prop_type: cur_prop.code(),
                change_energy_reason: energy_reason,
                reason,
                prop_delta: delta,
                entity_id: in_scene.id.raw(),
                ..EntityFightPropChangeReasonNotify::default()
            };
            send(world, Recipient::Players(viewers), notify);
        }
    }
    delta
}

/// The player's avatars on the scene team in slot order, with whether each is the current one.
fn scene_team(world: &mut World, player: Entity) -> Vec<(Entity, FieldPosition)> {
    let mut avatars = world.query::<(Entity, &OnField, Has<CurrentAvatar>)>();
    let mut team: Vec<(u8, Entity, FieldPosition)> = avatars
        .iter(world)
        .filter(|(avatar, _, _)| owner_of(world, *avatar).is_some_and(|(owner, _)| owner == player))
        .map(|(avatar, field, current)| {
            let position = if current {
                FieldPosition::OnField
            } else {
                FieldPosition::OffField
            };
            (field.slot, avatar, position)
        })
        .collect();
    team.sort_by_key(|(slot, _, _)| *slot);
    team.into_iter()
        .map(|(_, avatar, position)| (avatar, position))
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_resources::ConstValueRow;
    use open_shen_types::{FightProp, Guid, LifeState};
    use open_shen_world_scene::team::{CurrentAvatar, OnField};

    use super::*;
    use crate::life::Life;
    use crate::props::testing::with_base;
    use crate::testing::{GUID, OWNER, Scene};

    const RATIOS: EnergyRatios = EnergyRatios([(1.0, 1.0), (1.0, 0.8), (1.0, 0.7), (1.0, 0.6)]);

    #[test]
    fn a_same_element_particle_gives_three_on_field_at_full_efficiency() {
        let energy = ball_energy(
            ElementType::Fire,
            ElementType::Fire,
            3.0,
            1.0,
            4,
            FieldPosition::OnField,
            1.0,
            &RATIOS,
        );

        assert_eq!(energy, 3.0);
    }

    #[test]
    fn an_off_field_avatar_in_a_full_team_gets_point_six() {
        let energy = ball_energy(
            ElementType::Fire,
            ElementType::Ice,
            3.0,
            1.0,
            4,
            FieldPosition::OffField,
            1.0,
            &RATIOS,
        );

        assert!((energy - 0.6).abs() < 1e-6, "{energy}");
    }

    #[test]
    fn an_other_element_orb_gives_three() {
        let energy = ball_energy(
            ElementType::Water,
            ElementType::Wind,
            9.0,
            3.0,
            1,
            FieldPosition::OnField,
            1.0,
            &RATIOS,
        );

        assert_eq!(energy, 3.0);
    }

    #[test]
    fn charge_efficiency_multiplies_ball_energy() {
        let energy = ball_energy(
            ElementType::Fire,
            ElementType::Fire,
            3.0,
            1.0,
            1,
            FieldPosition::OnField,
            1.5,
            &RATIOS,
        );

        assert_eq!(energy, 4.5);
    }

    fn charged(max: f32, recharge: f32) -> FightProps {
        with_base(&[
            (FightProp::BaseHp, 100.0),
            (FightProp::MaxFireEnergy, max),
            (FightProp::ChargeEfficiency, recharge),
        ])
    }

    fn energy(scene: &Scene, avatar: Entity) -> f32 {
        scene
            .world
            .get::<FightProps>(avatar)
            .unwrap()
            .energy()
            .unwrap()
            .1
    }

    /// Two avatars of the owner on the field team, the first the current one.
    fn team(scene: &mut Scene, recharge: [f32; 2]) -> [Entity; 2] {
        let first = scene.avatar(charged(60.0, recharge[0]));
        let second = scene.avatar_with(Guid::new(OWNER, 8), charged(60.0, recharge[1]));
        let field = |slot| OnField {
            slot,
            weapon_id: open_shen_types::EntityId::from_raw(0),
        };
        scene
            .world
            .entity_mut(first)
            .insert((field(0), CurrentAvatar));
        scene.world.entity_mut(second).insert(field(1));
        scene.show(first);
        [first, second]
    }

    fn item_use(op: ItemUseOp, params: &[&str]) -> ItemUse {
        ItemUse {
            use_op: op,
            use_param: params.iter().map(|param| (*param).to_owned()).collect(),
        }
    }

    #[test]
    fn an_elem_energy_item_reads_element_same_and_other_times_count() {
        let particle = item_use(ItemUseOp::AddElemEnergy, &["1", "3", "1", "", ""]);
        let gain = EnergyGain::Ball {
            element: ElementType::Fire,
            same: 6.0,
            other: 2.0,
        };
        assert_eq!(item_energy(&particle, 2), Some(gain));

        let food = item_use(ItemUseOp::AddElemEnergy, &["1", "50", "", "", ""]);
        let gain = EnergyGain::Ball {
            element: ElementType::Fire,
            same: 50.0,
            other: 0.0,
        };
        assert_eq!(item_energy(&food, 1), Some(gain));

        let clear = item_use(ItemUseOp::AddElemEnergy, &["", "2", "2"]);
        let gain = EnergyGain::Ball {
            element: ElementType::None,
            same: 2.0,
            other: 2.0,
        };
        assert_eq!(item_energy(&clear, 1), Some(gain));

        let short = item_use(ItemUseOp::AddElemEnergy, &["1", "50"]);
        assert_eq!(item_energy(&short, 1), None);
    }

    #[test]
    fn an_all_energy_item_reads_param_zero() {
        let clear = item_use(ItemUseOp::AddAllEnergy, &["2", "", "", "", ""]);
        assert_eq!(item_energy(&clear, 3), Some(EnergyGain::All(6.0)));

        let exp = item_use(ItemUseOp::AddExp, &["1000"]);
        assert_eq!(item_energy(&exp, 1), None);
        let bad = item_use(ItemUseOp::AddAllEnergy, &["two"]);
        assert_eq!(item_energy(&bad, 1), None);
    }

    #[test]
    fn a_picked_particle_fills_the_pickers_team() {
        let mut scene = Scene::new();
        let [current, other] = team(&mut scene, [1.0, 1.0]);
        let particle = open_shen_resources::MaterialRow {
            id: open_shen_types::ItemId(2017),
            use_on_gain: true,
            item_use: vec![item_use(ItemUseOp::AddElemEnergy, &["1", "3", "1"])],
            ..open_shen_resources::MaterialRow::default()
        };
        let player = scene.player;

        assert!(use_energy_item(&mut scene.world, player, &particle, 1));

        assert_eq!(energy(&scene, current), 3.0);
        assert!((energy(&scene, other) - 2.4).abs() < 1e-5);
        let reasons = scene.sent::<EntityFightPropChangeReasonNotify>();
        assert!(reasons.iter().all(|(_, notify)| {
            notify.reason == PropChangeReason::ENERGY_BALL && notify.param_list == [2017]
        }));

        let ore = open_shen_resources::MaterialRow::default();
        assert!(!use_energy_item(&mut scene.world, player, &ore, 1));
    }

    #[test]
    fn each_energy_gain_of_a_used_item_tells_the_watchers_once() {
        let mut scene = Scene::new();
        team(&mut scene, [1.0, 1.0]);
        let dish = open_shen_resources::MaterialRow {
            id: open_shen_types::ItemId(108_000),
            item_use: vec![
                item_use(ItemUseOp::AddElemEnergy, &["1", "3", "1"]),
                item_use(ItemUseOp::AddAllEnergy, &["5"]),
            ],
            ..open_shen_resources::MaterialRow::default()
        };
        let player = scene.player;

        use_energy_item(&mut scene.world, player, &dish, 1);

        let used = ElementEnergyItemUsed { player };
        assert_eq!(scene.events::<ElementEnergyItemUsed>(), [used, used]);
    }

    #[test]
    fn energy_never_exceeds_max() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(charged(60.0, 1.0));

        let added = add_energy(
            &mut scene.world,
            avatar,
            EnergyGain::Flat(100.0),
            PropChangeReason::ABILITY,
            &[],
        );

        assert_eq!((added, energy(&scene, avatar)), (60.0, 60.0));
    }

    #[test]
    fn an_all_energy_item_uses_charge_efficiency_and_the_field_ratio() {
        let mut scene = Scene::new();
        let [current, other] = team(&mut scene, [2.0, 1.0]);

        add_energy(
            &mut scene.world,
            current,
            EnergyGain::All(10.0),
            PropChangeReason::ENERGY_BALL,
            &[108_001],
        );

        assert_eq!(energy(&scene, current), 20.0);
        assert!((energy(&scene, other) - 8.0).abs() < 1e-5);
    }

    #[test]
    fn an_item_amount_is_multiplied_by_the_used_count() {
        let mut scene = Scene::new();
        let [current, _] = team(&mut scene, [1.0, 1.0]);
        let per_item = 4.0;

        add_energy(
            &mut scene.world,
            current,
            EnergyGain::Ball {
                element: ElementType::Fire,
                same: per_item * 3.0,
                other: per_item,
            },
            PropChangeReason::ENERGY_BALL,
            &[],
        );

        assert_eq!(energy(&scene, current), 12.0);
    }

    #[test]
    fn a_full_energy_avatar_gets_a_zero_change() {
        let mut scene = Scene::new();
        let [current, _] = team(&mut scene, [1.0, 1.0]);
        add_energy(
            &mut scene.world,
            current,
            EnergyGain::Flat(60.0),
            PropChangeReason::ABILITY,
            &[],
        );
        scene.clear();

        add_energy(
            &mut scene.world,
            current,
            EnergyGain::All(10.0),
            PropChangeReason::ENERGY_BALL,
            &[108_001],
        );

        let notifies = scene.sent::<EntityFightPropChangeReasonNotify>();
        assert_eq!(notifies.len(), 1);
        let (to, reason) = &notifies[0];
        assert_eq!(*to, Recipient::Players(vec![OWNER]));
        assert_eq!(
            (reason.prop_delta, reason.param_list.clone()),
            (0.0, vec![108_001])
        );
        assert_eq!(reason.reason, PropChangeReason::ENERGY_BALL);
    }

    #[test]
    fn a_dead_avatar_gets_no_item_energy() {
        let mut scene = Scene::new();
        let [current, other] = team(&mut scene, [1.0, 1.0]);
        scene.world.entity_mut(other).insert(Life {
            state: LifeState::Dead,
            ..Life::ALIVE
        });

        let added = add_energy(
            &mut scene.world,
            current,
            EnergyGain::All(10.0),
            PropChangeReason::ENERGY_BALL,
            &[],
        );

        assert_eq!(added, 10.0);
        assert_eq!(energy(&scene, other), 0.0);
    }

    #[test]
    fn clearing_energy_sends_the_skill_start_reason() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(charged(60.0, 1.0));
        scene.show(avatar);
        add_energy(
            &mut scene.world,
            avatar,
            EnergyGain::Flat(60.0),
            PropChangeReason::ABILITY,
            &[],
        );
        scene.clear();

        clear_energy(&mut scene.world, avatar);

        assert_eq!(energy(&scene, avatar), 0.0);
        let kinds = scene.kinds();
        assert_eq!(
            kinds.last(),
            Some(&MessageKind::EntityFightPropChangeReasonNotify)
        );
        let [(_, reason)] = scene
            .sent::<EntityFightPropChangeReasonNotify>()
            .try_into()
            .unwrap();
        assert_eq!(reason.change_energy_reason, ChangeEnergyReason::SKILL_START);
        assert_eq!(reason.prop_delta, -60.0);
        let [(_, own)] = scene
            .sent::<open_shen_proto::game::AvatarFightPropUpdateNotify>()
            .try_into()
            .unwrap();
        assert_eq!(own.avatar_guid, GUID.0);
    }

    fn gauge(size: f32) -> FightProps {
        with_base(&[
            (FightProp::BaseHp, 100.0),
            (FightProp::MaxIceEnergy, 0.0),
            (FightProp::MaxSpecialEnergy, size),
        ])
    }

    fn special(scene: &Scene, avatar: Entity) -> f32 {
        let props = scene.world.get::<FightProps>(avatar).unwrap();
        props.special_energy().unwrap().0
    }

    #[test]
    fn a_special_gauge_takes_deltas_clamped_into_its_size() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(gauge(100.0));
        let reason = PropChangeReason::ABILITY;

        assert_eq!(
            add_special_energy(&mut scene.world, avatar, 45.0, reason),
            45.0
        );
        assert_eq!(
            add_special_energy(&mut scene.world, avatar, -1.5, reason),
            -1.5
        );
        assert_eq!(special(&scene, avatar), 43.5);
        assert_eq!(
            add_special_energy(&mut scene.world, avatar, 500.0, reason),
            56.5
        );
        assert_eq!(
            add_special_energy(&mut scene.world, avatar, -300.0, reason),
            -100.0
        );
        assert_eq!(special(&scene, avatar), 0.0);
    }

    #[test]
    fn element_energy_never_reaches_a_special_gauge() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(gauge(100.0));
        let fill = EnergyGain::Flat(30.0);

        let added = add_energy(
            &mut scene.world,
            avatar,
            fill,
            PropChangeReason::ABILITY,
            &[],
        );

        assert_eq!(added, 0.0);
        assert_eq!(special(&scene, avatar), 0.0);
    }

    #[test]
    fn an_avatar_without_a_gauge_takes_no_special_energy() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(charged(60.0, 1.0));

        let added = add_special_energy(&mut scene.world, avatar, 45.0, PropChangeReason::GM);

        assert_eq!(added, 0.0);
        assert_eq!(energy(&scene, avatar), 0.0);
    }

    #[test]
    fn clearing_a_special_gauge_sends_the_skill_start_reason() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(gauge(200.0));
        scene.show(avatar);
        add_special_energy(&mut scene.world, avatar, 150.0, PropChangeReason::ABILITY);
        scene.clear();

        clear_special_energy(&mut scene.world, avatar);

        assert_eq!(special(&scene, avatar), 0.0);
        let [(_, reason)] = scene
            .sent::<EntityFightPropChangeReasonNotify>()
            .try_into()
            .unwrap();
        assert_eq!(reason.prop_type, FightProp::CurSpecialEnergy.code());
        assert_eq!(reason.change_energy_reason, ChangeEnergyReason::SKILL_START);
        assert_eq!(reason.prop_delta, -150.0);
    }

    #[test]
    fn energy_element_follows_the_max_energy_prop() {
        assert_eq!(energy_element(&charged(60.0, 1.0)), Some(ElementType::Fire));
        assert_eq!(
            energy_element(&with_base(&[(FightProp::BaseHp, 1.0)])),
            None
        );
    }

    #[test]
    fn energy_ratios_parse_from_the_7_2_constant() {
        let row = ConstValueRow {
            name: ENERGY_RATIO.to_owned(),
            value: ["1,1", "1,0.8", "1,0.7", "1,0.6", "", ""]
                .map(str::to_owned)
                .to_vec(),
        };
        let consts = ConstValues::from_rows("ConstValueExcelConfigData.json", vec![row]).unwrap();

        assert_eq!(EnergyRatios::from_consts(&consts), Some(RATIOS));
        assert_eq!(EnergyRatios::default(), RATIOS);
        let empty = ConstValues::default();
        assert_eq!(EnergyRatios::from_consts(&empty), None);
    }
}
