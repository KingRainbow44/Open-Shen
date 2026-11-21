//! `Fireworks`: reform params and launch schemes, official `PlayerFireworksComp`.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    FireworksLaunchDataNotify, FireworksLaunchParam, FireworksLaunchParamType,
    FireworksLaunchSchemeData, FireworksReformData, FireworksReformDataNotify,
    FireworksReformParam, FireworksReformParamType,
};

use crate::send_to;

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
}
