//! Item-granted permanent avatar props, official `ExtraPropComp`, in the `Extra` source.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::AvatarTables;
use tracing::warn;

/// Official `extra_prop_map_`: `AvatarExtraPropExcelConfigData` id to its use count.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarExtraProps(pub BTreeMap<u32, u32>);

/// Official `addExtraProp`: the count rises by `count`, capped at the row's `maxCount`.
pub(crate) fn add_extra_prop(world: &mut World, avatar: Entity, id: u32, count: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.avatar().extra_props.get(id) else {
        warn!("extra prop {id} has no row; nothing added");
        return;
    };

    let mut entity = world.entity_mut(avatar);
    let mut extra = entity.entry::<AvatarExtraProps>().or_default().into_mut();
    let held = extra.0.entry(id).or_default();
    *held = held.saturating_add(count).min(row.max_count);
    rebuild_extra(world, avatar);
}

/// Official `getExtraPropCompProp`: each prop times the count, truncated, the count capped.
pub fn extra_props(tables: &AvatarTables, extra: &AvatarExtraProps) -> PropMap {
    let mut props = Vec::new();
    for (&id, &count) in &extra.0 {
        let Some(row) = tables.extra_props.get(id) else {
            continue;
        };
        let count = count.min(row.max_count);
        for prop in &row.extra_props {
            let value = (count as f32 * prop.prop_value).trunc();
            props.push((prop.prop_type, value));
        }
    }

    PropMap(props)
}

/// `PropSources` is not saved, so this also runs on `Spawned`.
pub(crate) fn rebuild_extra(world: &mut World, avatar: Entity) {
    let Some(extra) = world.get::<AvatarExtraProps>(avatar) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let props = extra_props(data.avatar(), extra);

    let mut entity = world.entity_mut(avatar);
    let mut sources = entity.entry::<PropSources>().or_default().into_mut();
    PropSources::set(&mut sources, PropSource::Extra, props);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{AvatarExtraPropRow, ExtraProp, Table};
    use open_shen_types::FightProp;

    use super::*;

    const ATTACK_ROW: u32 = 1001;
    const MIXED_ROW: u32 = 1002;

    fn tables() -> AvatarTables {
        let prop = |prop_type, prop_value| ExtraProp {
            prop_type,
            prop_value,
        };
        let rows = vec![
            AvatarExtraPropRow {
                id: ATTACK_ROW,
                extra_props: vec![prop(FightProp::BaseAttack, 3.0)],
                max_count: 1,
            },
            AvatarExtraPropRow {
                id: MIXED_ROW,
                extra_props: vec![prop(FightProp::Hp, 2.5), prop(FightProp::BaseAttack, 1.0)],
                max_count: 5,
            },
        ];
        AvatarTables {
            extra_props: Table::from_rows("extra props", rows).unwrap(),
            ..AvatarTables::default()
        }
    }

    #[test]
    fn each_prop_adds_its_value_times_the_count_truncated_and_capped_at_max_count() {
        let extra = AvatarExtraProps([(ATTACK_ROW, 4), (MIXED_ROW, 3), (1999, 7)].into());

        let props = extra_props(&tables(), &extra);

        let expected = [
            (FightProp::BaseAttack, 3.0),
            (FightProp::Hp, 7.0),
            (FightProp::BaseAttack, 3.0),
        ];
        assert_eq!(props.0, expected);
    }
}
