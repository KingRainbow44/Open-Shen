//! `Fireworks`: reform params and launch schemes, official `PlayerFireworksComp`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item;
use open_shen_proto::game::{
    FireworksLaunchDataNotify, FireworksLaunchParam, FireworksLaunchParamType,
    FireworksLaunchSchemeData, FireworksReformData, FireworksReformDataNotify,
    FireworksReformParam, FireworksReformParamType, LaunchFireworksReq, LaunchFireworksRsp,
    ReformFireworksReq, ReformFireworksRsp,
};
use open_shen_resources::{
    FireworksLaunchParam as LaunchKind, FireworksReformParam as ReformKind, ResourcePack,
};
use open_shen_types::{ItemId, Retcode};

use crate::send_to;

const LAUNCH_SCHEMES: RangeInclusive<u32> = 1..=3;
/// Every `FireworksLaunchParamType` but `NONE`, official `size + 1 == MAX`.
const LAUNCH_PARAMS: usize = 4;
/// Slot 0 is the most fireworks one launch may name.
const LAUNCH_MAX_LENGTH: &str = "CONST_VALUE_FIREWORKS_LAUNCH_PARAM";

/// A reform or launch param: the client's param type number and its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireworksParam {
    pub kind: u32,
    pub value: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchScheme {
    pub fireworks: Vec<u32>,
    pub params: Vec<FireworksParam>,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Fireworks {
    /// Fireworks id to its reform params.
    pub reforms: BTreeMap<u32, Vec<FireworksParam>>,
    pub last_launch_scheme: u32,
    pub schemes: BTreeMap<u32, LaunchScheme>,
}

/// Official `onReformFireworks` past its checks: that id's params are replaced, no other.
pub fn reform(fireworks: &mut Fireworks, data: &FireworksReformData) {
    let params = data.reform_param_list.iter().map(|param| FireworksParam {
        kind: param.r#type.0 as u32,
        value: param.value,
    });
    fireworks.reforms.insert(data.id, params.collect());
}

/// Official `onLaunchFireworks` past its checks: the scheme is kept and becomes the last used.
pub fn launch(fireworks: &mut Fireworks, data: &FireworksLaunchSchemeData) {
    let params = data.launch_param_list.iter().map(|param| FireworksParam {
        kind: param.r#type.0 as u32,
        value: param.value,
    });
    let scheme = LaunchScheme {
        fireworks: data.fireworks_id_list.clone(),
        params: params.collect(),
    };
    fireworks.schemes.insert(data.scheme_id, scheme);
    fireworks.last_launch_scheme = data.scheme_id;
}

fn reform_to_client(id: u32, params: &[FireworksParam]) -> FireworksReformData {
    let reform_param_list = params.iter().map(|param| FireworksReformParam {
        r#type: FireworksReformParamType(param.kind as i32),
        value: param.value,
        ..FireworksReformParam::default()
    });
    FireworksReformData {
        id,
        reform_param_list: reform_param_list.collect(),
        ..FireworksReformData::default()
    }
}

fn scheme_to_client(id: u32, scheme: &LaunchScheme) -> FireworksLaunchSchemeData {
    let launch_param_list = scheme.params.iter().map(|param| FireworksLaunchParam {
        r#type: FireworksLaunchParamType(param.kind as i32),
        value: param.value,
        ..FireworksLaunchParam::default()
    });
    FireworksLaunchSchemeData {
        scheme_id: id,
        fireworks_id_list: scheme.fireworks.clone(),
        launch_param_list: launch_param_list.collect(),
        ..FireworksLaunchSchemeData::default()
    }
}

fn ensure(ok: bool) -> Result<(), Retcode> {
    ok.then_some(()).ok_or(Retcode::FAIL)
}

fn in_range(range: &[i32], value: i32) -> bool {
    matches!(range, [min, max] if (*min..=*max).contains(&value))
}

/// A material with a fireworks row stands for official `MATERIAL_FIREWORKS`; 7.2's sets match.
fn owns_fireworks(world: &World, player: Entity, data: &ResourcePack, id: u32) -> bool {
    let material = ItemId(id);
    data.widget().fireworks(material).is_some() && item::count(world, player, material) > 0
}

fn reform_kind(kind: FireworksReformParamType) -> Option<ReformKind> {
    let kind = match kind {
        FireworksReformParamType::COLOR => ReformKind::Color,
        FireworksReformParamType::HEIGHT => ReformKind::Height,
        FireworksReformParamType::SIZE => ReformKind::Size,
        FireworksReformParamType::DENSITY => ReformKind::Density,
        FireworksReformParamType::ROTATION => ReformKind::Rotation,
        _ => return None,
    };
    Some(kind)
}

fn launch_kind(kind: FireworksLaunchParamType) -> Option<LaunchKind> {
    let kind = match kind {
        FireworksLaunchParamType::REPEAT => LaunchKind::Repeat,
        FireworksLaunchParamType::INTERVAL => LaunchKind::Interval,
        FireworksLaunchParamType::DELAY => LaunchKind::Delay,
        FireworksLaunchParamType::ROUND_INTERVAL => LaunchKind::RoundInterval,
        _ => return None,
    };
    Some(kind)
}

/// Official `onReformFireworks`: each of the row's params once, free ones in range, else pinned.
fn check_reform(
    world: &World,
    player: Entity,
    reform: &FireworksReformData,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    ensure(owns_fireworks(world, player, &data, reform.id))?;
    let row = data
        .widget()
        .fireworks(ItemId(reform.id))
        .ok_or(Retcode::FAIL)?;
    let wanted: Vec<_> = row.params().collect();
    ensure(reform.reform_param_list.len() == wanted.len())?;

    let mut seen = BTreeSet::new();
    for param in &reform.reform_param_list {
        ensure(seen.insert(param.r#type.0))?;
        let kind = reform_kind(param.r#type).ok_or(Retcode::FAIL)?;
        let row = wanted
            .iter()
            .find(|row| row.kind == kind)
            .ok_or(Retcode::FAIL)?;
        let fits = match row.is_can_reform {
            true => in_range(&row.value_range, param.value),
            false => param.value == row.standard_value,
        };
        ensure(fits)?;
    }

    Ok(())
}

/// Official `onLaunchFireworks`: a scheme slot, owned fireworks, every launch param once in range.
fn check_launch(
    world: &World,
    player: Entity,
    scheme: &FireworksLaunchSchemeData,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    ensure(LAUNCH_SCHEMES.contains(&scheme.scheme_id))?;
    let max_length = data.item().const_values.u32(LAUNCH_MAX_LENGTH);
    let max_length = max_length.ok_or(Retcode::FAIL)? as usize;
    ensure(scheme.fireworks_id_list.len() <= max_length)?;
    for &id in &scheme.fireworks_id_list {
        ensure(owns_fireworks(world, player, &data, id))?;
    }
    ensure(scheme.launch_param_list.len() == LAUNCH_PARAMS)?;

    let mut seen = BTreeSet::new();
    for param in &scheme.launch_param_list {
        ensure(seen.insert(param.r#type.0))?;
        let kind = launch_kind(param.r#type).ok_or(Retcode::FAIL)?;
        let row = data.widget().fireworks_launch(kind).ok_or(Retcode::FAIL)?;
        ensure(in_range(&row.adjust_range, param.value))?;
    }

    Ok(())
}

pub(crate) fn on_reform(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReformFireworksReq,
) -> ReformFireworksRsp {
    let data = req.fireworks_reform_data.unwrap_or_default();
    let retcode = check_reform(world, ctx.player, &data).err();
    if retcode.is_none() {
        let mut entity = world.entity_mut(ctx.player);
        reform(
            &mut entity.entry::<Fireworks>().or_default().into_mut(),
            &data,
        );
        notify_reform(world, ctx.player, Some(data.id));
    }

    ReformFireworksRsp {
        retcode: retcode.unwrap_or(Retcode::SUCC).0,
        ..ReformFireworksRsp::default()
    }
}

pub(crate) fn on_launch(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LaunchFireworksReq,
) -> LaunchFireworksRsp {
    let scheme = req.scheme_data.unwrap_or_default();
    let retcode = check_launch(world, ctx.player, &scheme).err();
    if retcode.is_none() {
        let mut entity = world.entity_mut(ctx.player);
        launch(
            &mut entity.entry::<Fireworks>().or_default().into_mut(),
            &scheme,
        );
        notify_launch(world, ctx.player);
    }

    LaunchFireworksRsp {
        retcode: retcode.unwrap_or(Retcode::SUCC).0,
        ..LaunchFireworksRsp::default()
    }
}

/// Official `notifyFireworksReformData`: `None` sends every id.
pub fn notify_reform(world: &mut World, player: Entity, only: Option<u32>) {
    let fireworks = world.get::<Fireworks>(player).cloned().unwrap_or_default();
    let reforms = fireworks.reforms.iter();
    let list = reforms
        .filter(|(id, _)| only.is_none_or(|only| only == **id))
        .map(|(&id, params)| reform_to_client(id, params));
    let notify = FireworksReformDataNotify {
        fireworks_reform_data_list: list.collect(),
        ..FireworksReformDataNotify::default()
    };
    send_to(world, player, notify);
}

pub fn notify_launch(world: &mut World, player: Entity) {
    let fireworks = world.get::<Fireworks>(player).cloned().unwrap_or_default();
    let schemes = fireworks.schemes.iter();
    let notify = FireworksLaunchDataNotify {
        scheme_data_list: schemes
            .map(|(&id, scheme)| scheme_to_client(id, scheme))
            .collect(),
        last_use_scheme_id: fireworks.last_launch_scheme,
        ..FireworksLaunchDataNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `notifyAllData`, reform data then launch data.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    notify_reform(world, player, None);
    notify_launch(world, player);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn reform_data(id: u32, values: &[(i32, i32)]) -> FireworksReformData {
        let params = values.iter().map(|&(kind, value)| FireworksReformParam {
            r#type: FireworksReformParamType(kind),
            value,
            ..FireworksReformParam::default()
        });
        FireworksReformData {
            id,
            reform_param_list: params.collect(),
            ..FireworksReformData::default()
        }
    }

    #[test]
    fn reforming_replaces_only_that_fireworks_params() {
        let mut fireworks = Fireworks::default();
        reform(&mut fireworks, &reform_data(1, &[(1, 3), (2, 4)]));
        reform(&mut fireworks, &reform_data(2, &[(1, 9)]));

        reform(&mut fireworks, &reform_data(1, &[(3, 7)]));

        assert_eq!(
            fireworks.reforms[&1],
            [FireworksParam { kind: 3, value: 7 }]
        );
        assert_eq!(
            fireworks.reforms[&2],
            [FireworksParam { kind: 1, value: 9 }]
        );
        let client = reform_to_client(1, &fireworks.reforms[&1]);
        assert_eq!(client, reform_data(1, &[(3, 7)]));
    }

    #[test]
    fn launching_records_the_last_scheme() {
        let mut fireworks = Fireworks::default();
        let scheme = |scheme_id| FireworksLaunchSchemeData {
            scheme_id,
            fireworks_id_list: vec![11, 12],
            launch_param_list: vec![FireworksLaunchParam {
                r#type: FireworksLaunchParamType::REPEAT,
                value: 2,
                ..FireworksLaunchParam::default()
            }],
            ..FireworksLaunchSchemeData::default()
        };

        launch(&mut fireworks, &scheme(2));
        launch(&mut fireworks, &scheme(1));

        assert_eq!(fireworks.last_launch_scheme, 1);
        assert_eq!(fireworks.schemes.len(), 2);
        assert_eq!(scheme_to_client(2, &fireworks.schemes[&2]), scheme(2));
    }

    fn reform_req(
        material: ItemId,
        params: &[(FireworksReformParamType, i32)],
    ) -> ReformFireworksReq {
        let params = params.iter().map(|&(kind, value)| (kind.0, value));
        let data = reform_data(material.0, &params.collect::<Vec<_>>());
        ReformFireworksReq {
            fireworks_reform_data: Some(data),
            ..ReformFireworksReq::default()
        }
    }

    fn launch_req(
        scheme_id: u32,
        fireworks: &[ItemId],
        params: &[(FireworksLaunchParamType, i32)],
    ) -> LaunchFireworksReq {
        let params = params.iter().map(|&(r#type, value)| FireworksLaunchParam {
            r#type,
            value,
            ..FireworksLaunchParam::default()
        });
        let scheme = FireworksLaunchSchemeData {
            scheme_id,
            fireworks_id_list: fireworks.iter().map(|material| material.0).collect(),
            launch_param_list: params.collect(),
            ..FireworksLaunchSchemeData::default()
        };
        LaunchFireworksReq {
            scheme_data: Some(scheme),
            ..LaunchFireworksReq::default()
        }
    }

    const COLOR: FireworksReformParamType = FireworksReformParamType::COLOR;
    const ROTATION: FireworksReformParamType = FireworksReformParamType::ROTATION;
    const GOOD_LAUNCH: [(FireworksLaunchParamType, i32); 4] = [
        (FireworksLaunchParamType::REPEAT, 2),
        (FireworksLaunchParamType::INTERVAL, 20),
        (FireworksLaunchParamType::DELAY, 30),
        (FireworksLaunchParamType::ROUND_INTERVAL, 50),
    ];

    #[test]
    fn a_reform_inside_the_rows_ranges_is_kept_and_sent_back() {
        let mut harness = Harness::new();
        harness.give(FIREWORKS, 1);

        let rsp: ReformFireworksRsp =
            harness.request(reform_req(FIREWORKS, &[(ROTATION, 360), (COLOR, 410)]));

        assert_eq!(rsp.retcode, 0);
        let kept = harness.world.get::<Fireworks>(harness.player).unwrap();
        assert_eq!(
            kept.reforms[&FIREWORKS.0][1],
            FireworksParam {
                kind: 1,
                value: 410
            }
        );
        let sent = harness.sent_of::<FireworksReformDataNotify>();
        assert_eq!(sent[0].fireworks_reform_data_list.len(), 1);
        assert_eq!(sent[0].fireworks_reform_data_list[0].id, FIREWORKS.0);
    }

    #[test]
    fn a_reform_off_the_row_fails() {
        let mut harness = Harness::new();
        let unowned = reform_req(FIREWORKS, &[(COLOR, 100), (ROTATION, 360)]);
        let unowned: ReformFireworksRsp = harness.request(unowned);
        harness.give(FIREWORKS, 1);
        harness.give(PLAIN, 1);
        let refused = [
            reform_req(PLAIN, &[]),
            reform_req(FIREWORKS, &[(COLOR, 411), (ROTATION, 360)]),
            reform_req(FIREWORKS, &[(COLOR, 100), (ROTATION, 361)]),
            reform_req(FIREWORKS, &[(COLOR, 100), (COLOR, 100)]),
            reform_req(FIREWORKS, &[(COLOR, 100)]),
            reform_req(
                FIREWORKS,
                &[(COLOR, 100), (FireworksReformParamType::HEIGHT, 360)],
            ),
        ]
        .map(|req| harness.request::<_, ReformFireworksRsp>(req).retcode);

        assert_eq!(unowned.retcode, Retcode::FAIL.0);
        assert_eq!(refused, [Retcode::FAIL.0; 6]);
        assert!(harness.sent_of::<FireworksReformDataNotify>().is_empty());
    }

    #[test]
    fn a_launch_keeps_its_scheme_and_sends_every_scheme() {
        let mut harness = Harness::new();
        harness.give(FIREWORKS, 1);

        let rsp: LaunchFireworksRsp =
            harness.request(launch_req(3, &[FIREWORKS, FIREWORKS], &GOOD_LAUNCH));

        assert_eq!(rsp.retcode, 0);
        let sent = harness.sent_of::<FireworksLaunchDataNotify>();
        assert_eq!(sent[0].last_use_scheme_id, 3);
        assert_eq!(
            sent[0].scheme_data_list[0].fireworks_id_list,
            [FIREWORKS.0; 2]
        );
    }

    #[test]
    fn a_launch_off_its_slots_stock_or_ranges_fails() {
        let mut harness = Harness::new();
        harness.give(FIREWORKS, 1);
        harness.give(PLAIN, 1);
        let mut duplicate = GOOD_LAUNCH;
        duplicate[3] = duplicate[0];
        let mut out_of_range = GOOD_LAUNCH;
        out_of_range[1].1 = 51;
        let refused = [
            launch_req(0, &[FIREWORKS], &GOOD_LAUNCH),
            launch_req(4, &[FIREWORKS], &GOOD_LAUNCH),
            launch_req(1, &[FIREWORKS; 3], &GOOD_LAUNCH),
            launch_req(1, &[PLAIN], &GOOD_LAUNCH),
            launch_req(1, &[FIREWORKS], &GOOD_LAUNCH[..3]),
            launch_req(1, &[FIREWORKS], &duplicate),
            launch_req(1, &[FIREWORKS], &out_of_range),
        ]
        .map(|req| harness.request::<_, LaunchFireworksRsp>(req).retcode);

        assert_eq!(refused, [Retcode::FAIL.0; 7]);
        assert!(harness.sent_of::<FireworksLaunchDataNotify>().is_empty());
        let kept = harness.world.get::<Fireworks>(harness.player);
        assert!(kept.is_none_or(|kept| kept.schemes.is_empty()));
    }
}
