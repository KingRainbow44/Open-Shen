//! Mixins that only keep their invokes for the recover info: field counts, scene props, dug rocks.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::{AbilityMixinRecoverInfo, MassivePropParam, MassivePropSyncInfo};
use open_shen_resources::{ConfigMixin, MixinKind};
use tracing::{debug, warn};

use crate::exec::mixins::{MixinSlot, MixinState, MixinStates, set_state};
use crate::exec::{ExecCtx, ExecError, MixinHooks};

/// The whole map is cleared past this many ids, after logging it.
const MAX_MASSIVE_IDS: usize = 6000;
/// Far past any rock of 7.3, so a made-up index can't grow the mask.
const MAX_PIECES: u32 = 1 << 16;

pub(super) const FIELD_ENTITY_COUNT: MixinHooks = MixinHooks {
    on_invoke: Some(field_entity_count),
    on_added: Some(field_added),
    on_removed: None,
    on_owner_killed: None,
};

pub(super) const SCENE_PROP_SYNC: MixinHooks = MixinHooks {
    on_invoke: Some(scene_prop_sync),
    on_added: None,
    on_removed: None,
    on_owner_killed: None,
};

type MassiveProps = BTreeMap<i64, BTreeMap<i32, MassivePropParam>>;

/// A fresh mixin always recovers its constructor's 0.
fn field_added(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let state = MixinState::FieldEntityCount(0);
    set_state(
        world,
        ctx.entity,
        slot,
        MixinKind::FieldEntityCountChange,
        state,
    );

    Ok(())
}

/// Handles the field entity count change invoke.
fn field_entity_count(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinFieldEntityCountChange(msg) = ctx.payload else {
        debug!(
            "{}: field entity count invoke without its payload",
            ctx.entity
        );
        return Ok(());
    };

    let state = MixinState::FieldEntityCount(msg.field_entity_count);

    set_state(
        world,
        ctx.entity,
        slot,
        MixinKind::FieldEntityCountChange,
        state,
    );

    Ok(())
}

/// Handles the scene prop sync invoke: clear, delete, then merge.
fn scene_prop_sync(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinScenePropSync(msg) = ctx.payload else {
        debug!("{}: scene prop sync invoke without its payload", ctx.entity);
        return Ok(());
    };

    let mut props = match world
        .get::<MixinStates>(ctx.entity)
        .and_then(|held| held.get(slot))
    {
        Some(MixinState::MassiveProps(props)) => props,
        _ => MassiveProps::new(),
    };

    if msg.is_clear_all {
        props.clear();
    }

    for id in &msg.delete_id_list {
        props.remove(id);
    }

    for sync in &msg.massive_prop_list {
        merge(props.entry(sync.id).or_default(), &sync.prop_list);
    }

    if props.len() > MAX_MASSIVE_IDS {
        warn!("{}: {} massive prop ids, cleared", ctx.entity, props.len());
        props.clear();
    }

    let state = MixinState::MassiveProps(props);
    set_state(world, ctx.entity, slot, MixinKind::ScenePropSync, state);

    Ok(())
}

/// The pieces dug off an ice rock, which the client asks back for whoever sees it next.
pub(super) fn voxel_rock(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinVoxelRockExcavation(msg) = ctx.payload else {
        debug!("{}: ice digging invoke without its payload", ctx.entity);
        return Ok(());
    };

    // The rock first only declares how many pieces it has.
    if msg.index_list.is_empty() {
        return Ok(());
    }

    let mut broken = match world
        .get::<MixinStates>(ctx.entity)
        .and_then(|held| held.get(slot))
    {
        Some(MixinState::BrokenPieces(broken)) => broken,
        _ => Vec::new(),
    };
    for piece in msg.index_list.iter().filter(|piece| **piece < MAX_PIECES) {
        let word = (piece / u32::BITS) as usize;
        if broken.len() <= word {
            broken.resize(word + 1, 0);
        }
        broken[word] |= 1 << (piece % u32::BITS);
    }

    let state = MixinState::BrokenPieces(broken);
    set_state(
        world,
        ctx.entity,
        slot,
        MixinKind::VoxelRockIceExcavation,
        state,
    );

    Ok(())
}

/// A prop replaces the held one of its type only with a higher `sync_flag`.
fn merge(held: &mut BTreeMap<i32, MassivePropParam>, props: &[MassivePropParam]) {
    for prop in props {
        let old = held.entry(prop.r#type).or_default();
        if prop.sync_flag > old.sync_flag {
            *old = prop.clone();
        }
    }
}

/// The recover info, nothing while the map is empty.
pub(super) fn massive_props(props: &MassiveProps) -> Option<AbilityMixinRecoverInfo> {
    if props.is_empty() {
        return None;
    }
    let massive_prop_list = props
        .iter()
        .map(|(id, held)| MassivePropSyncInfo {
            id: *id,
            prop_list: held.values().cloned().collect(),
            ..MassivePropSyncInfo::default()
        })
        .collect();

    Some(AbilityMixinRecoverInfo {
        massive_prop_list,
        ..AbilityMixinRecoverInfo::default()
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        AbilityMixinFieldEntityCountChange, AbilityMixinScenePropSync,
        AbilityMixinVoxelRockExcavation,
    };
    use open_shen_resources::{LocalId, MixinParams};
    use open_shen_types::FightProp;

    use super::*;
    use crate::exec::mixins::recover_infos;
    use crate::exec::testing::{Stage, mixin};

    const SITE: LocalId = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };

    fn count(field_entity_count: u32) -> AbilityData {
        AbilityData::AbilityMixinFieldEntityCountChange(AbilityMixinFieldEntityCountChange {
            field_entity_count,
            ..AbilityMixinFieldEntityCountChange::default()
        })
    }

    fn prop(kind: i32, sync_flag: u32, value: f32) -> MassivePropParam {
        MassivePropParam {
            r#type: kind,
            sync_flag,
            param_list: vec![value],
            ..MassivePropParam::default()
        }
    }

    fn sync(id: i64, props: Vec<MassivePropParam>) -> MassivePropSyncInfo {
        MassivePropSyncInfo {
            id,
            prop_list: props,
            ..MassivePropSyncInfo::default()
        }
    }

    fn props(update: Vec<MassivePropSyncInfo>, delete: Vec<i64>, clear: bool) -> AbilityData {
        AbilityData::AbilityMixinScenePropSync(AbilityMixinScenePropSync {
            delete_id_list: delete,
            massive_prop_list: update,
            is_clear_all: clear,
            ..AbilityMixinScenePropSync::default()
        })
    }

    #[test]
    fn a_field_entity_count_recovers_zero_until_the_client_counts() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let site = mixin(MixinKind::FieldEntityCountChange, MixinParams::None);
        let id = stage.ability(avatar, vec![(SITE, site)], &[]);
        let data = |stage: &Stage| {
            recover_infos(&stage.harness.world, avatar)[0]
                .data_list
                .clone()
        };

        assert_eq!(data(&stage), [0]);

        stage.invoke(avatar, id, SITE, None, count(3));

        assert_eq!(data(&stage), [3]);
    }

    #[test]
    fn scene_props_keep_the_highest_sync_flag_per_prop_and_recover_by_id() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let site = mixin(MixinKind::ScenePropSync, MixinParams::None);
        let id = stage.ability(avatar, vec![(SITE, site)], &[]);
        assert!(recover_infos(&stage.harness.world, avatar).is_empty());

        let first = vec![
            sync(9, vec![prop(1, 2, 0.5)]),
            sync(4, vec![prop(3, 1, 1.0)]),
        ];
        stage.invoke(avatar, id, SITE, None, props(first, vec![], false));
        let stale = vec![sync(9, vec![prop(1, 1, 0.1), prop(2, 1, 0.2)])];
        stage.invoke(avatar, id, SITE, None, props(stale, vec![], false));

        let infos = recover_infos(&stage.harness.world, avatar);
        let expected = vec![
            sync(4, vec![prop(3, 1, 1.0)]),
            sync(9, vec![prop(1, 2, 0.5), prop(2, 1, 0.2)]),
        ];
        assert_eq!(infos.len(), 1);
        assert!(infos[0].data_list.is_empty());
        assert_eq!(infos[0].massive_prop_list, expected);
    }

    #[test]
    fn a_dug_rock_recovers_its_broken_pieces_as_a_bit_mask() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let rock = stage.avatar;
        let site = mixin(MixinKind::VoxelRockIceExcavation, MixinParams::None);
        let id = stage.ability(rock, vec![(SITE, site)], &[]);
        let dug = |index_list: &[u32]| {
            AbilityData::AbilityMixinVoxelRockExcavation(AbilityMixinVoxelRockExcavation {
                index_list: index_list.to_vec(),
                total_num: 70,
                ..AbilityMixinVoxelRockExcavation::default()
            })
        };

        stage.invoke(rock, id, SITE, None, dug(&[]));
        assert!(recover_infos(&stage.harness.world, rock).is_empty());
        stage.invoke(rock, id, SITE, None, dug(&[1, 33]));
        stage.invoke(rock, id, SITE, None, dug(&[3, u32::MAX]));

        let infos = recover_infos(&stage.harness.world, rock);
        assert_eq!(infos[0].data_list, [0b1010, 0b10]);
    }

    #[test]
    fn scene_props_clear_all_before_deletes_and_updates() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let site = mixin(MixinKind::ScenePropSync, MixinParams::None);
        let id = stage.ability(avatar, vec![(SITE, site)], &[]);
        let held = vec![
            sync(1, vec![prop(1, 1, 1.0)]),
            sync(2, vec![prop(1, 1, 1.0)]),
        ];
        stage.invoke(avatar, id, SITE, None, props(held, vec![], false));

        stage.invoke(avatar, id, SITE, None, props(vec![], vec![1], false));
        let left = recover_infos(&stage.harness.world, avatar);
        assert_eq!(left[0].massive_prop_list, [sync(2, vec![prop(1, 1, 1.0)])]);

        let fresh = vec![sync(5, vec![prop(2, 1, 2.0)])];
        stage.invoke(avatar, id, SITE, None, props(fresh, vec![5], true));
        let after = recover_infos(&stage.harness.world, avatar);
        assert_eq!(after[0].massive_prop_list, [sync(5, vec![prop(2, 1, 2.0)])]);

        stage.invoke(avatar, id, SITE, None, props(vec![], vec![], true));
        assert!(recover_infos(&stage.harness.world, avatar).is_empty());
    }
}
