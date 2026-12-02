//! HP debts on avatars, after Starlight (kitkat-multiverse) on 7.0; the 3.4 server has none.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ChangeHpDebts, ChangeHpReason, EntityFightPropChangeReasonNotify, PropChangeReason,
};
use open_shen_types::FightProp;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::InScene;

use crate::guard::HpGuards;
use crate::hp::write_hp;
use crate::life::is_alive;
use crate::props::FightProps;
use crate::props::notify::{PropDiff, send_diff};

/// The default cap, in max HP.
const DEFAULT_CAP_RATIO: f32 = 2.0;

/// Runtime only, on avatars: the cap `LimitHpDebtsByTagMixin` fixed when it was added.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct HpDebtLimit {
    pub cap: f32,
    pub tags: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HpDebtChange {
    pub before: f32,
    pub after: f32,
    pub reason: ChangeHpDebts,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DebtHeal {
    pub repaid: f32,
    pub healed: f32,
}

/// `(repaid, healed)`: the debt is paid first, then HP rises up to max.
pub fn split_heal(amount: f32, debt: f32, cur_hp: f32, max_hp: f32) -> (f32, f32) {
    let repaid = amount.min(debt).max(0.0);
    let healed = (max_hp - cur_hp).min(amount - repaid).max(0.0);
    (repaid, healed)
}

/// `AddHPDebts` with `+value`, `ReduceHPDebts` with `-value`; None for anything but an avatar.
pub fn change_hp_debts(
    world: &mut World,
    avatar: Entity,
    delta: f32,
    tag: &str,
) -> Option<HpDebtChange> {
    if world.get::<Avatar>(avatar).is_none() || !delta.is_finite() {
        return None;
    }
    let props = world.get::<FightProps>(avatar)?;
    let before = debt_of(props);
    let cap = cap(props.max_hp(), world.get::<HpDebtLimit>(avatar), tag);

    // A zero cap, from a zero max HP, caps nothing, as Starlight does.
    let mut after = (before + delta).max(0.0);
    if cap > 0.0 {
        after = after.min(cap);
    }
    write_debt(world, avatar, after);

    let change = after - before;
    let reason = if change == 0.0 {
        ChangeHpDebts::NONE
    } else if after == 0.0 {
        ChangeHpDebts::PAY_FINISH
    } else if change > 0.0 {
        ChangeHpDebts::ADD_ABILITY
    } else {
        ChangeHpDebts::REDUCE_ABILITY
    };
    if reason != ChangeHpDebts::NONE {
        send_debt_reason(world, avatar, change, reason);
    }

    Some(HpDebtChange {
        before,
        after,
        reason,
    })
}

/// `LimitHpDebtsByTagMixin` added: debts under `tags` stop at `max_hp * ratio` over today's debt.
pub fn set_hp_debt_limit(world: &mut World, avatar: Entity, ratio: f32, tags: Vec<String>) {
    if world.get::<Avatar>(avatar).is_none() {
        return;
    }
    let Some(props) = world.get::<FightProps>(avatar) else {
        return;
    };
    let limit = HpDebtLimit {
        cap: props.max_hp() * ratio + debt_of(props),
        tags: tags.into_iter().collect(),
    };
    world.entity_mut(avatar).insert(limit);
}

/// The limiting modifier went; the default cap is back.
pub fn clear_hp_debt_limit(world: &mut World, avatar: Entity) {
    if let Ok(mut entity) = world.get_entity_mut(avatar) {
        entity.remove::<HpDebtLimit>();
    }
}

/// `HealHP` on an avatar, debt first; no `BEING_HEALED_NTF` yet, base has no payload type for it.
pub fn heal_paying_debts(world: &mut World, avatar: Entity, amount: f32, mute: bool) -> DebtHeal {
    let none = DebtHeal::default();
    if world.get::<Avatar>(avatar).is_none() || !is_alive(world, avatar) || !amount.is_finite() {
        return none;
    }
    if world
        .get::<HpGuards>(avatar)
        .is_some_and(|guards| guards.lock_heal.is_set())
    {
        return none;
    }
    let Some(props) = world.get::<FightProps>(avatar) else {
        return none;
    };
    let (debt, cur_hp, max_hp) = (debt_of(props), props.cur_hp(), props.max_hp());
    let (repaid, healed) = split_heal(amount.max(0.0), debt, cur_hp, max_hp);

    if repaid > 0.0 {
        let left = debt - repaid;
        write_debt(world, avatar, left);
        write_paid(world, avatar, repaid);
        let reason = if left > 0.0 {
            ChangeHpDebts::REDUCE_ABILITY
        } else {
            ChangeHpDebts::PAY_FINISH
        };
        send_debt_reason(world, avatar, -repaid, reason);
        write_paid(world, avatar, 0.0);
    }
    if healed > 0.0 {
        write_hp(world, avatar, cur_hp + healed, None, None);
        let reason = if mute {
            PropChangeReason::NONE
        } else {
            PropChangeReason::ABILITY
        };
        let notify = EntityFightPropChangeReasonNotify {
            prop_type: FightProp::CurHp.code(),
            prop_delta: healed,
            reason,
            change_hp_reason: ChangeHpReason::ADD_ABILITY,
            ..EntityFightPropChangeReasonNotify::default()
        };
        send_to_viewers(world, avatar, notify);
    }

    DebtHeal { repaid, healed }
}

fn debt_of(props: &FightProps) -> f32 {
    props.get(FightProp::CurHpDebts, crate::props::Layer::Base)
}

/// Twice max HP, or less for a tag the limit names.
fn cap(max_hp: f32, limit: Option<&HpDebtLimit>, tag: &str) -> f32 {
    let default = max_hp * DEFAULT_CAP_RATIO;
    match limit {
        Some(limit) if limit.tags.contains(tag) => default.min(limit.cap),
        _ => default,
    }
}

fn write_debt(world: &mut World, avatar: Entity, debt: f32) {
    write_cur(world, avatar, FightProp::CurHpDebts, debt);
}

fn write_paid(world: &mut World, avatar: Entity, paid: f32) {
    write_cur(world, avatar, FightProp::CurHpPaidDebts, paid);
}

/// Sent even when unchanged, as Starlight sends every write.
fn write_cur(world: &mut World, avatar: Entity, prop: FightProp, value: f32) {
    if let Some(mut props) = world.get_mut::<FightProps>(avatar) {
        props.set_cur(prop, value);
    }
    send_diff(
        world,
        avatar,
        PropDiff(BTreeMap::from([(prop.code(), value)])),
    );
}

fn send_debt_reason(world: &mut World, avatar: Entity, delta: f32, reason: ChangeHpDebts) {
    let change_hp_reason = if delta < 0.0 {
        ChangeHpReason::ADD_ABILITY
    } else {
        ChangeHpReason::NONE
    };
    let notify = EntityFightPropChangeReasonNotify {
        prop_type: FightProp::CurHpDebts.code(),
        prop_delta: delta,
        paid_hp_debts: (-delta).max(0.0),
        reason: PropChangeReason::ABILITY,
        change_hp_reason,
        change_hp_debts: reason,
        ..EntityFightPropChangeReasonNotify::default()
    };
    send_to_viewers(world, avatar, notify);
}

fn send_to_viewers(
    world: &mut World,
    avatar: Entity,
    mut notify: EntityFightPropChangeReasonNotify,
) {
    let Some(in_scene) = world.get::<InScene>(avatar).copied() else {
        return;
    };
    let viewers = viewers_of(world, avatar);
    if viewers.is_empty() {
        return;
    }
    notify.entity_id = in_scene.id.raw();
    send(world, Recipient::Players(viewers), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{AvatarFightPropUpdateNotify, EntityFightPropUpdateNotify};

    use super::*;
    use crate::guard::PileSlot;
    use crate::hp::{HpChange, HpReason, change_hp};
    use crate::props::testing::with_base;
    use crate::testing::Scene;

    const MAX: f32 = 1000.0;

    fn avatar(scene: &mut Scene) -> Entity {
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, MAX)]));
        scene.show(avatar);
        avatar
    }

    fn debt(scene: &Scene, avatar: Entity) -> f32 {
        let props = scene.world.get::<FightProps>(avatar).unwrap();
        props.get(FightProp::CurHpDebts, crate::props::Layer::Base)
    }

    fn hp(scene: &Scene, avatar: Entity) -> f32 {
        scene.world.get::<FightProps>(avatar).unwrap().cur_hp()
    }

    fn hurt(scene: &mut Scene, avatar: Entity, amount: f32) {
        change_hp(
            &mut scene.world,
            avatar,
            HpChange::new(-amount, HpReason::SubMonster),
        );
        scene.clear();
    }

    #[test]
    fn split_heal_pays_the_debt_then_heals_up_to_max() {
        assert_eq!(split_heal(100.0, 30.0, 500.0, MAX), (30.0, 70.0));
        assert_eq!(split_heal(20.0, 30.0, 500.0, MAX), (20.0, 0.0));
        assert_eq!(split_heal(100.0, 0.0, 950.0, MAX), (0.0, 50.0));
    }

    #[test]
    fn debt_is_capped_at_twice_max_hp() {
        let mut scene = Scene::new();
        let avatar = avatar(&mut scene);

        let change = change_hp_debts(&mut scene.world, avatar, 5000.0, "").unwrap();

        assert_eq!(change.after, 2.0 * MAX);
        assert_eq!(change.reason, ChangeHpDebts::ADD_ABILITY);
        assert_eq!(debt(&scene, avatar), 2.0 * MAX);
    }

    #[test]
    fn debt_never_drops_below_zero_and_reaching_zero_is_pay_finish() {
        let mut scene = Scene::new();
        let avatar = avatar(&mut scene);
        change_hp_debts(&mut scene.world, avatar, 100.0, "");

        let reduced = change_hp_debts(&mut scene.world, avatar, -40.0, "").unwrap();
        let finished = change_hp_debts(&mut scene.world, avatar, -500.0, "").unwrap();

        assert_eq!(reduced.reason, ChangeHpDebts::REDUCE_ABILITY);
        assert_eq!(
            (finished.after, finished.reason),
            (0.0, ChangeHpDebts::PAY_FINISH)
        );
    }

    #[test]
    fn a_debt_change_sends_the_prop_then_its_reason() {
        let mut scene = Scene::new();
        let avatar = avatar(&mut scene);
        change_hp_debts(&mut scene.world, avatar, 100.0, "");
        scene.clear();

        change_hp_debts(&mut scene.world, avatar, -30.0, "");

        assert_eq!(
            scene.kinds(),
            [
                MessageKind::AvatarFightPropUpdateNotify,
                MessageKind::EntityFightPropUpdateNotify,
                MessageKind::EntityFightPropChangeReasonNotify,
            ]
        );
        let [(_, reason)] = scene
            .sent::<EntityFightPropChangeReasonNotify>()
            .try_into()
            .unwrap();
        assert_eq!(reason.prop_type, FightProp::CurHpDebts.code());
        assert_eq!((reason.prop_delta, reason.paid_hp_debts), (-30.0, 30.0));
        assert_eq!(reason.reason, PropChangeReason::ABILITY);
        assert_eq!(reason.change_hp_reason, ChangeHpReason::ADD_ABILITY);
        assert_eq!(reason.change_hp_debts, ChangeHpDebts::REDUCE_ABILITY);
    }

    #[test]
    fn an_unchanged_debt_sends_no_reason() {
        let mut scene = Scene::new();
        let avatar = avatar(&mut scene);

        let change = change_hp_debts(&mut scene.world, avatar, -10.0, "").unwrap();

        assert_eq!(change.reason, ChangeHpDebts::NONE);
        assert!(scene.sent::<EntityFightPropChangeReasonNotify>().is_empty());
    }

    #[test]
    fn a_tag_limit_caps_debt_below_the_default() {
        let mut scene = Scene::new();
        let avatar = avatar(&mut scene);
        change_hp_debts(&mut scene.world, avatar, 100.0, "");
        set_hp_debt_limit(&mut scene.world, avatar, 0.5, vec!["Bond".to_owned()]);

        let limited = change_hp_debts(&mut scene.world, avatar, 5000.0, "Bond").unwrap();
        let other = change_hp_debts(&mut scene.world, avatar, 5000.0, "Other").unwrap();

        assert_eq!(limited.after, 600.0);
        assert_eq!(other.after, 2.0 * MAX);
    }

    #[test]
    fn clearing_the_limit_restores_the_default_cap() {
        let mut scene = Scene::new();
        let avatar = avatar(&mut scene);
        set_hp_debt_limit(&mut scene.world, avatar, 0.1, vec!["Bond".to_owned()]);

        clear_hp_debt_limit(&mut scene.world, avatar);
        let change = change_hp_debts(&mut scene.world, avatar, 5000.0, "Bond").unwrap();

        assert_eq!(change.after, 2.0 * MAX);
    }

    #[test]
    fn a_monster_ignores_debt_changes() {
        let mut scene = Scene::new();
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, MAX)]));

        assert_eq!(change_hp_debts(&mut scene.world, monster, 10.0, ""), None);
        assert_eq!(
            heal_paying_debts(&mut scene.world, monster, 10.0, false),
            DebtHeal::default()
        );
    }

    #[test]
    fn a_heal_pays_the_debt_before_hp_rises() {
        let mut scene = Scene::new();
        let avatar = avatar(&mut scene);
        hurt(&mut scene, avatar, 500.0);
        change_hp_debts(&mut scene.world, avatar, 300.0, "");
        scene.clear();

        let paid = heal_paying_debts(&mut scene.world, avatar, 200.0, false);
        assert_eq!(
            paid,
            DebtHeal {
                repaid: 200.0,
                healed: 0.0
            }
        );
        assert_eq!((debt(&scene, avatar), hp(&scene, avatar)), (100.0, 500.0));

        let both = heal_paying_debts(&mut scene.world, avatar, 250.0, false);
        assert_eq!(
            both,
            DebtHeal {
                repaid: 100.0,
                healed: 150.0
            }
        );
        assert_eq!((debt(&scene, avatar), hp(&scene, avatar)), (0.0, 650.0));
    }

    #[test]
    fn a_repaying_heal_sends_debt_paid_reason_reset_then_hp_and_its_reason() {
        let mut scene = Scene::new();
        let avatar = avatar(&mut scene);
        hurt(&mut scene, avatar, 500.0);
        change_hp_debts(&mut scene.world, avatar, 100.0, "");
        scene.clear();

        heal_paying_debts(&mut scene.world, avatar, 150.0, true);

        let entity_props: Vec<BTreeMap<u32, f32>> = scene
            .sent::<EntityFightPropUpdateNotify>()
            .into_iter()
            .map(|(_, notify)| notify.fight_prop_map)
            .collect();
        let one = |prop: FightProp, value| BTreeMap::from([(prop.code(), value)]);
        assert_eq!(
            entity_props,
            [
                one(FightProp::CurHpDebts, 0.0),
                one(FightProp::CurHpPaidDebts, 100.0),
                one(FightProp::CurHpPaidDebts, 0.0),
                one(FightProp::CurHp, 550.0),
            ]
        );
        assert_eq!(scene.sent::<AvatarFightPropUpdateNotify>().len(), 4);
        let reasons: Vec<(u32, f32, ChangeHpDebts, PropChangeReason)> = scene
            .sent::<EntityFightPropChangeReasonNotify>()
            .into_iter()
            .map(|(_, notify)| {
                (
                    notify.prop_type,
                    notify.prop_delta,
                    notify.change_hp_debts,
                    notify.reason,
                )
            })
            .collect();
        assert_eq!(
            reasons,
            [
                (
                    FightProp::CurHpDebts.code(),
                    -100.0,
                    ChangeHpDebts::PAY_FINISH,
                    PropChangeReason::ABILITY
                ),
                (
                    FightProp::CurHp.code(),
                    50.0,
                    ChangeHpDebts::NONE,
                    PropChangeReason::NONE
                ),
            ]
        );
    }

    #[test]
    fn a_dead_locked_or_full_avatar_without_debt_is_not_healed() {
        let mut scene = Scene::new();
        let full = avatar(&mut scene);
        assert_eq!(
            heal_paying_debts(&mut scene.world, full, 10.0, false),
            DebtHeal::default()
        );

        let mut scene = Scene::new();
        let locked = avatar(&mut scene);
        change_hp_debts(&mut scene.world, locked, 50.0, "");
        scene
            .world
            .get_mut::<HpGuards>(locked)
            .unwrap()
            .lock_heal
            .set(PileSlot::Base, true);
        assert_eq!(
            heal_paying_debts(&mut scene.world, locked, 10.0, false),
            DebtHeal::default()
        );

        let mut scene = Scene::new();
        let dead = avatar(&mut scene);
        change_hp_debts(&mut scene.world, dead, 50.0, "");
        hurt(&mut scene, dead, 5000.0);
        assert_eq!(
            heal_paying_debts(&mut scene.world, dead, 10.0, false),
            DebtHeal::default()
        );
        assert!(scene.kinds().is_empty());
    }
}
