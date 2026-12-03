//! Official `notifyClientBeingHealed`: the heal numbers the target's viewers draw.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::game::{
    CombatInvocationsNotify, CombatInvokeEntry, EvtBeingHealedNotify, ForwardType,
};
use open_shen_types::EntityId;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::InScene;

/// One `BEING_HEALED_NTF` entry: `amount` asked for, `real` what the debt and HP took of it.
pub fn being_healed_entry(
    source: Option<EntityId>,
    target: EntityId,
    amount: f32,
    real: f32,
    heal_tag: &str,
) -> CombatInvokeEntry {
    let healed = EvtBeingHealedNotify {
        source_id: source.map_or(0, EntityId::raw),
        target_id: target.raw(),
        heal_amount: amount,
        real_heal_amount: real,
        heal_tag: heal_tag.to_owned(),
        ..EvtBeingHealedNotify::default()
    };
    CombatInvokeEntry {
        combat_data: CombatData::BeingHealedNtf(healed),
        forward_type: ForwardType::TO_ALL,
        ..CombatInvokeEntry::default()
    }
}

/// Sent `TO_ALL` about `target`; official logs a caster with no id and sends `source_id` 0.
pub fn notify_being_healed(
    world: &mut World,
    source: Option<Entity>,
    target: Entity,
    amount: f32,
    real: f32,
    heal_tag: &str,
) {
    let Some(target_id) = world.get::<InScene>(target).map(|in_scene| in_scene.id) else {
        return;
    };
    let viewers = viewers_of(world, target);
    if viewers.is_empty() {
        return;
    }

    let source_id = source
        .and_then(|source| world.get::<InScene>(source))
        .map(|in_scene| in_scene.id);
    let notify = CombatInvocationsNotify {
        invoke_list: vec![being_healed_entry(
            source_id, target_id, amount, real, heal_tag,
        )],
        ..CombatInvocationsNotify::default()
    };
    send(world, Recipient::Players(viewers), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_types::{EntityCategory, FightProp};

    use super::*;
    use crate::debt::split_heal;
    use crate::props::testing::with_base;
    use crate::testing::Scene;

    const MAX: f32 = 1000.0;

    fn id(category: EntityCategory, index: u32) -> EntityId {
        EntityId::new(category, index).unwrap()
    }

    fn healed(entry: &CombatInvokeEntry) -> &EvtBeingHealedNotify {
        let CombatData::BeingHealedNtf(healed) = &entry.combat_data else {
            panic!("not a being healed entry: {entry:?}");
        };
        healed
    }

    /// The entry a heal of `amount` builds on a target at `cur_hp` owing `debt`.
    fn entry_for(amount: f32, debt: f32, cur_hp: f32) -> EvtBeingHealedNotify {
        let (repaid, healed_hp) = split_heal(amount, debt, cur_hp, MAX);
        let source = id(EntityCategory::Avatar, 1);
        let target = id(EntityCategory::Avatar, 2);
        let entry = being_healed_entry(Some(source), target, amount, repaid + healed_hp, "");

        assert_eq!(entry.forward_type, ForwardType::TO_ALL);
        let healed = healed(&entry).clone();
        assert_eq!(
            (healed.source_id, healed.target_id),
            (source.raw(), target.raw())
        );
        healed
    }

    #[test]
    fn a_heal_without_debt_reports_what_it_asked_and_what_hp_took() {
        let healed = entry_for(100.0, 0.0, 500.0);

        assert_eq!(
            (healed.heal_amount, healed.real_heal_amount),
            (100.0, 100.0)
        );
    }

    #[test]
    fn a_heal_paying_a_debt_counts_the_repayment_as_real() {
        let healed = entry_for(100.0, 30.0, 950.0);

        assert_eq!((healed.heal_amount, healed.real_heal_amount), (100.0, 80.0));
    }

    #[test]
    fn an_overheal_reports_only_the_missing_hp_as_real() {
        let healed = entry_for(100.0, 0.0, 960.0);

        assert_eq!((healed.heal_amount, healed.real_heal_amount), (100.0, 40.0));
    }

    #[test]
    fn a_caster_with_no_id_is_source_zero() {
        let target = id(EntityCategory::Monster, 1);

        let entry = being_healed_entry(None, target, 10.0, 10.0, "");

        assert_eq!(healed(&entry).source_id, 0);
    }

    #[test]
    fn the_heal_tag_fills_the_entrys_tag() {
        let target = id(EntityCategory::Avatar, 1);

        let entry = being_healed_entry(None, target, 10.0, 10.0, "Clorinde_ElementalArt_Heal");

        assert_eq!(healed(&entry).heal_tag, "Clorinde_ElementalArt_Heal");
    }

    #[test]
    fn the_entry_goes_to_the_targets_viewers_only() {
        let mut scene = Scene::new();
        let props = || with_base(&[(FightProp::BaseHp, MAX)]);
        let (avatar, seen, unseen) = (
            scene.avatar(props()),
            scene.monster(props()),
            scene.monster(props()),
        );
        scene.show(avatar);
        scene.show(seen);
        scene.clear();

        notify_being_healed(&mut scene.world, Some(avatar), seen, 50.0, 20.0, "");
        notify_being_healed(&mut scene.world, Some(avatar), unseen, 50.0, 20.0, "");

        assert_eq!(scene.kinds(), [MessageKind::CombatInvocationsNotify]);
        let [(_, notify)] = scene
            .sent::<CombatInvocationsNotify>()
            .try_into()
            .expect("one notify");
        let healed = healed(&notify.invoke_list[0]);
        let seen_id = scene.world.get::<InScene>(seen).unwrap().id;
        assert_eq!(healed.target_id, seen_id.raw());
        assert_eq!((healed.heal_amount, healed.real_heal_amount), (50.0, 20.0));
    }
}
