//! The `feature-widget/widget`, `feature-widget/fireworks` and `feature-widget/miracle-ring` parts.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::MiracleTag;
use open_shen_types::{ItemId, SceneId, UnixMillis, Vec3};

use crate::avatar_net::AvatarNets;
use crate::config::CdGroupId;
use crate::cooldown::{CooldownEntry, Cooldowns, UseOutcome};
use crate::fireworks::{Fireworks, FireworksParam, LaunchScheme};
use crate::miracle_ring::MiracleRing;
use crate::proto::{
    AnchorPointBin, CooldownBin, DetectorHintBin, FireworksCompBin, FireworksLaunchSchemeBin,
    FireworksParamBin, FireworksReformBin, MiracleRingCompBin, MiracleRingDropBin, VectorBin,
    WidgetCompBin,
};
use crate::slot::WidgetSlots;
use crate::state::{AnchorPoint, DetectorHint, WidgetState};

pub const WIDGET: PersistEntry = PersistEntry {
    tag: "feature-widget/widget",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| {
        changed_on_root::<WidgetSlots>(cx)
            || changed_on_root::<Cooldowns>(cx)
            || changed_on_root::<WidgetState>(cx)
    },
    save: save_widget,
    load: load_widget,
};

pub const FIREWORKS: PersistEntry = PersistEntry {
    tag: "feature-widget/fireworks",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Fireworks>(cx),
    save: save_fireworks,
    load: load_fireworks,
};

/// Official `PlayerMiracleRingCompBin`; the placed ring and its last use stay unsaved.
pub const MIRACLE_RING: PersistEntry = PersistEntry {
    tag: "feature-widget/miracle-ring",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<MiracleRing>(cx),
    save: save_miracle_ring,
    load: load_miracle_ring,
};

fn save_widget(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let slots = root.get::<WidgetSlots>().cloned().unwrap_or_default();
    let cd = root.get::<Cooldowns>().cloned().unwrap_or_default();
    let state = root.get::<WidgetState>().cloned().unwrap_or_default();
    widget_to_bin(&slots, &cd, &state).encode(out);
    Ok(())
}

fn load_widget(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let loaded = widget_from_bin(WidgetCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(loaded);
    Ok(())
}

fn save_fireworks(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let fireworks = cx.root().get::<Fireworks>().cloned().unwrap_or_default();
    fireworks_to_bin(&fireworks).encode(out);
    Ok(())
}

fn load_fireworks(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let loaded = fireworks_from_bin(FireworksCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(loaded);
    Ok(())
}

fn save_miracle_ring(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let ring = cx.root().get::<MiracleRing>().cloned().unwrap_or_default();
    miracle_ring_to_bin(&ring).encode(out);
    Ok(())
}

fn load_miracle_ring(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let loaded = miracle_ring_from_bin(MiracleRingCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(loaded);
    Ok(())
}

fn miracle_ring_to_bin(ring: &MiracleRing) -> MiracleRingCompBin {
    let drops = ring
        .delivered
        .iter()
        .map(|(tag, &count)| MiracleRingDropBin {
            tag: tag.code(),
            count,
            ..MiracleRingDropBin::default()
        });

    MiracleRingCompBin {
        last_take_reward_time: ring.last_take_reward_s,
        drops: drops.collect(),
        ..MiracleRingCompBin::default()
    }
}

/// A tag code this build doesn't know is dropped with its count.
fn miracle_ring_from_bin(bin: MiracleRingCompBin) -> MiracleRing {
    let delivered = bin
        .drops
        .into_iter()
        .filter_map(|drop| Some((MiracleTag::from_code(drop.tag)?, drop.count)));

    MiracleRing {
        last_take_reward_s: bin.last_take_reward_time,
        delivered: delivered.collect(),
        ..MiracleRing::default()
    }
}

fn vector_to_bin(v: Vec3) -> VectorBin {
    VectorBin {
        x: v.x,
        y: v.y,
        z: v.z,
        ..VectorBin::default()
    }
}

fn vector_from_bin(bin: Option<VectorBin>) -> Vec3 {
    let bin = bin.unwrap_or_default();
    Vec3::new(bin.x, bin.y, bin.z)
}

fn hint_to_bin(material: ItemId, hint: &DetectorHint) -> DetectorHintBin {
    DetectorHintBin {
        material_id: material.0,
        centre: Some(vector_to_bin(hint.centre)),
        group_id: hint.group,
        config_id: hint.config,
        scene_id: hint.scene.0,
        ..DetectorHintBin::default()
    }
}

fn hint_from_bin(bin: DetectorHintBin) -> (ItemId, DetectorHint) {
    let hint = DetectorHint {
        scene: SceneId(bin.scene_id),
        centre: vector_from_bin(bin.centre),
        group: bin.group_id,
        config: bin.config_id,
    };
    (ItemId(bin.material_id), hint)
}

fn millis(at: Option<UnixMillis>) -> u64 {
    at.map_or(0, |at| at.0)
}

fn widget_to_bin(slots: &WidgetSlots, cd: &Cooldowns, state: &WidgetState) -> WidgetCompBin {
    let group_cooldowns = cd.groups.iter().map(|(group, entry)| CooldownBin {
        id: group.0,
        last_use_ms: entry.last_use.0,
        success: entry.outcome == UseOutcome::Success,
        ..CooldownBin::default()
    });
    let anchors = state.anchors.iter().map(|anchor| AnchorPointBin {
        id: anchor.id,
        scene_id: anchor.scene.0,
        pos: Some(vector_to_bin(anchor.pos)),
        rot: Some(vector_to_bin(anchor.rot)),
        end_ms: anchor.end.0,
        ..AnchorPointBin::default()
    });
    let detectors = state.detectors.iter();

    WidgetCompBin {
        quick_use_material: slots.quick_use.map_or(0, |material| material.0),
        attach_avatar_material: slots.attach_avatar.map_or(0, |material| material.0),
        quick_list: slots.quick_list.iter().map(|material| material.0).collect(),
        quick_list_extra: slots.quick_list_extra,
        group_cooldowns: group_cooldowns.collect(),
        anchors: anchors.collect(),
        last_anchor_use_ms: millis(state.last_anchor_use),
        last_bonfire_use_ms: millis(state.last_bonfire_use),
        lunch_box: state
            .lunch_box
            .iter()
            .map(|(&slot, food)| (slot, food.0))
            .collect(),
        detectors: detectors
            .map(|(&material, hint)| hint_to_bin(material, hint))
            .collect(),
        sky_crystal: state.sky_crystal.map(|hint| hint_to_bin(ItemId(0), &hint)),
        collector_points: state
            .collectors
            .iter()
            .map(|(material, &points)| (material.0, points))
            .collect(),
        backgrounds: state
            .backgrounds
            .iter()
            .map(|material| material.0)
            .collect(),
        shield: state.shield,
        next_widget_id: state.next_widget_id,
        capture_skill: state
            .capture_skill
            .iter()
            .map(|material| material.0)
            .collect(),
        avatar_nets_used: state.avatar_nets.used,
        avatar_net_last_use_ms: millis(state.avatar_nets.last_use),
        ..WidgetCompBin::default()
    }
}

fn widget_from_bin(bin: WidgetCompBin) -> (WidgetSlots, Cooldowns, WidgetState) {
    let material = |id: u32| (id != 0).then_some(ItemId(id));
    let at = |ms: u64| (ms != 0).then_some(UnixMillis(ms));
    let slots = WidgetSlots {
        quick_use: material(bin.quick_use_material),
        attach_avatar: material(bin.attach_avatar_material),
        quick_list: bin.quick_list.into_iter().map(ItemId).collect(),
        quick_list_extra: bin.quick_list_extra,
    };

    let groups = bin.group_cooldowns.into_iter().map(|cooldown| {
        let outcome = match cooldown.success {
            true => UseOutcome::Success,
            false => UseOutcome::Fail,
        };
        let entry = CooldownEntry {
            last_use: UnixMillis(cooldown.last_use_ms),
            outcome,
        };
        (CdGroupId(cooldown.id), entry)
    });
    let cd = Cooldowns {
        groups: groups.collect(),
    };

    let anchors = bin.anchors.into_iter().map(|anchor| AnchorPoint {
        id: anchor.id,
        scene: SceneId(anchor.scene_id),
        pos: vector_from_bin(anchor.pos),
        rot: vector_from_bin(anchor.rot),
        end: UnixMillis(anchor.end_ms),
    });
    let state = WidgetState {
        anchors: anchors.collect(),
        last_anchor_use: at(bin.last_anchor_use_ms),
        last_bonfire_use: at(bin.last_bonfire_use_ms),
        lunch_box: bin
            .lunch_box
            .into_iter()
            .map(|(slot, food)| (slot, ItemId(food)))
            .collect(),
        detectors: bin.detectors.into_iter().map(hint_from_bin).collect(),
        sky_crystal: bin.sky_crystal.map(|hint| hint_from_bin(hint).1),
        collectors: bin
            .collector_points
            .into_iter()
            .map(|(material, points)| (ItemId(material), points))
            .collect(),
        backgrounds: bin.backgrounds.into_iter().map(ItemId).collect(),
        shield: bin.shield,
        next_widget_id: bin.next_widget_id,
        capture_skill: bin.capture_skill.into_iter().map(ItemId).collect(),
        avatar_nets: AvatarNets {
            used: bin.avatar_nets_used,
            last_use: at(bin.avatar_net_last_use_ms),
        },
        ..WidgetState::default()
    };

    (slots, cd, state)
}

fn params_to_bin(params: &[FireworksParam]) -> Vec<FireworksParamBin> {
    let params = params.iter().map(|param| FireworksParamBin {
        kind: param.kind,
        value: param.value,
        ..FireworksParamBin::default()
    });
    params.collect()
}

fn params_from_bin(params: Vec<FireworksParamBin>) -> Vec<FireworksParam> {
    let params = params.into_iter().map(|param| FireworksParam {
        kind: param.kind,
        value: param.value,
    });
    params.collect()
}

fn fireworks_to_bin(fireworks: &Fireworks) -> FireworksCompBin {
    let reforms = fireworks
        .reforms
        .iter()
        .map(|(&id, params)| FireworksReformBin {
            id,
            params: params_to_bin(params),
            ..FireworksReformBin::default()
        });
    let schemes = fireworks
        .schemes
        .iter()
        .map(|(&id, scheme)| FireworksLaunchSchemeBin {
            scheme_id: id,
            fireworks_ids: scheme.fireworks.clone(),
            params: params_to_bin(&scheme.params),
            ..FireworksLaunchSchemeBin::default()
        });

    FireworksCompBin {
        reforms: reforms.collect(),
        last_launch_scheme_id: fireworks.last_launch_scheme,
        schemes: schemes.collect(),
        ..FireworksCompBin::default()
    }
}

fn fireworks_from_bin(bin: FireworksCompBin) -> Fireworks {
    let reforms = bin
        .reforms
        .into_iter()
        .map(|reform| (reform.id, params_from_bin(reform.params)));
    let schemes = bin.schemes.into_iter().map(|scheme| {
        let loaded = LaunchScheme {
            fireworks: scheme.fireworks_ids,
            params: params_from_bin(scheme.params),
        };
        (scheme.scheme_id, loaded)
    });

    Fireworks {
        reforms: reforms.collect(),
        last_launch_scheme: bin.last_launch_scheme_id,
        schemes: schemes.collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    fn hint(group: u32) -> DetectorHint {
        DetectorHint {
            scene: SceneId(3),
            centre: Vec3::new(1.5, -2.0, 300.25),
            group,
            config: group + 1,
        }
    }

    #[test]
    fn widget_state_round_trips() {
        let slots = WidgetSlots {
            quick_use: Some(ItemId(220017)),
            attach_avatar: Some(ItemId(220014)),
            quick_list: vec![ItemId(220017), ItemId(220001)],
            quick_list_extra: 3,
        };
        let entry = |ms, outcome| CooldownEntry {
            last_use: UnixMillis(ms),
            outcome,
        };
        let cd = Cooldowns {
            groups: BTreeMap::from([
                (CdGroupId(1), entry(1_000, UseOutcome::Fail)),
                (CdGroupId(7), entry(2_000, UseOutcome::Success)),
            ]),
        };
        let anchor = AnchorPoint {
            id: 4,
            scene: SceneId(3),
            pos: Vec3::new(10.0, 20.0, 30.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
            end: UnixMillis(9_000),
        };
        let state = WidgetState {
            anchors: vec![anchor],
            last_anchor_use: Some(UnixMillis(5_000)),
            last_bonfire_use: Some(UnixMillis(6_000)),
            lunch_box: BTreeMap::from([(1, ItemId(108004)), (2, ItemId(108011))]),
            detectors: BTreeMap::from([(ItemId(220001), hint(9))]),
            sky_crystal: Some(hint(11)),
            collectors: BTreeMap::from([(ItemId(220004), 3)]),
            backgrounds: BTreeSet::from([ItemId(220050)]),
            shield: 400,
            next_widget_id: 4,
            attached_groups: BTreeSet::new(),
            capture_skill: BTreeSet::from([ItemId(220043)]),
            hit_tree_armed: false,
            avatar_nets: AvatarNets {
                used: 2,
                last_use: Some(UnixMillis(7_000)),
            },
        };

        let mut bytes = Vec::new();
        widget_to_bin(&slots, &cd, &state).encode(&mut bytes);
        let loaded = widget_from_bin(WidgetCompBin::decode(&bytes[..]).unwrap());

        assert_eq!(loaded, (slots, cd, state));
    }

    #[test]
    fn an_empty_widget_part_round_trips_to_defaults() {
        let mut bytes = Vec::new();
        let empty = (
            WidgetSlots::default(),
            Cooldowns::default(),
            WidgetState::default(),
        );
        widget_to_bin(&empty.0, &empty.1, &empty.2).encode(&mut bytes);

        let loaded = widget_from_bin(WidgetCompBin::decode(&bytes[..]).unwrap());

        assert_eq!(loaded, empty);
    }

    #[test]
    fn fireworks_round_trip_under_their_own_tag() {
        let param = |kind, value| FireworksParam { kind, value };
        let fireworks = Fireworks {
            reforms: BTreeMap::from([(1, vec![param(1, 3), param(2, -4)])]),
            last_launch_scheme: 2,
            schemes: BTreeMap::from([(
                2,
                LaunchScheme {
                    fireworks: vec![1, 1, 5],
                    params: vec![param(1, 2)],
                },
            )]),
        };

        let mut bytes = Vec::new();
        fireworks_to_bin(&fireworks).encode(&mut bytes);
        let loaded = fireworks_from_bin(FireworksCompBin::decode(&bytes[..]).unwrap());

        assert_eq!(loaded, fireworks);
        assert_ne!(FIREWORKS.tag, WIDGET.tag);
    }

    #[test]
    fn the_miracle_ring_keeps_its_reward_time_and_tags_but_not_the_placed_ring() {
        let ring = MiracleRing {
            last_take_reward_s: 1_795_003_200,
            delivered: BTreeMap::from([(MiracleTag::Scoin, 14), (MiracleTag::SkillBook, 3)]),
            placed: Some(crate::miracle_ring::PlacedRing {
                entity_id: open_shen_types::EntityId::from_raw(5),
                pos: Vec3::new(1.0, 2.0, 3.0),
            }),
            last_use_s: 1_795_003_100,
        };

        let loaded = miracle_ring_from_bin(miracle_ring_to_bin(&ring));

        let expected = MiracleRing {
            placed: None,
            last_use_s: 0,
            ..ring
        };
        assert_eq!(loaded, expected);
    }
}
