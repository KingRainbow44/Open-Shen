//! Avatar satiation from food, official `Avatar::addSatiation` and its decay.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarPropNotify, AvatarSatiationData, AvatarSatiationDataNotify, PropValue, prop_value,
};
use open_shen_resources::ConstValues;
use tracing::{debug, warn};

use crate::events::AvatarSatiationFull;
use crate::props::FightProps;
use crate::props::notify::avatar_owner;

const SATIATION_PARAM: &str = "CONST_VALUE_SATIATION_PARAM";
const PROP_SATIATION_VAL: u32 = 1003;
const PROP_SATIATION_PENALTY_TIME: u32 = 1004;

/// Times are seconds of the player's game time, as official `Avatar::getPlayerTime`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Satiation {
    pub value: f32,
    pub penalty_s: f32,
    /// `None` until the first refresh, or from a load until the spawn hooks start the decay.
    pub last_refresh_s: Option<f64>,
}

/// `CONST_VALUE_SATIATION_PARAM`: the bound, the decay per second, the overeating penalty.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct SatiationParams {
    pub bound: f32,
    pub recover_per_s: f32,
    pub penalty_s: f32,
}

impl Default for SatiationParams {
    fn default() -> Self {
        Self {
            bound: 100.0,
            recover_per_s: 0.3,
            penalty_s: 30.0,
        }
    }
}

impl SatiationParams {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let slots = consts.get(SATIATION_PARAM)?;
        let slot = |index: usize| slots.get(index)?.parse::<f32>().ok();
        Some(Self {
            bound: slot(0)?,
            recover_per_s: slot(1)?,
            penalty_s: slot(2)?,
        })
    }
}

/// Official `refreshSatiation`: the penalty runs out first, then the value decays.
pub fn refresh(satiation: &mut Satiation, now_s: f64, params: &SatiationParams) {
    let Some(last) = satiation.last_refresh_s.replace(now_s) else {
        return;
    };
    let elapsed = (now_s - last).max(0.0) as f32;
    if satiation.penalty_s < elapsed {
        let decayed = params.recover_per_s * (elapsed - satiation.penalty_s);
        satiation.penalty_s = 0.0;
        satiation.value = (satiation.value - decayed).max(0.0);
    } else {
        satiation.penalty_s -= elapsed;
    }
}

/// Official `isSatiationFull`, on a refreshed value.
pub fn is_full(satiation: &Satiation, params: &SatiationParams) -> bool {
    satiation.penalty_s > 0.0 || satiation.value >= params.bound
}

/// Official `addSatiation` after its refresh; every add that ends above the bound adds a penalty.
pub fn add(
    satiation: &mut Satiation,
    param_a: f32,
    param_b: f32,
    count: u32,
    max_hp: f32,
    params: &SatiationParams,
) {
    satiation.value += count as f32 * (param_b / max_hp.max(1.0) + param_a);
    if satiation.value > params.bound {
        satiation.penalty_s += params.penalty_s;
    }
}

/// Official `addSatiation`'s own check, stricter than `is_full`: a value at the bound is not full.
fn ends_full(satiation: &Satiation, params: &SatiationParams) -> bool {
    satiation.penalty_s > 0.0 || satiation.value > params.bound
}

pub fn satiation_full(world: &World, avatar: Entity) -> bool {
    let Some(mut satiation) = world.get::<Satiation>(avatar).copied() else {
        return false;
    };
    let params = world.resource::<SatiationParams>();
    if let Some(now_s) = player_now_s(world, avatar) {
        refresh(&mut satiation, now_s, params);
    }
    is_full(&satiation, params)
}

/// Official `afterUseItem`: each avatar's props notify, then one notify with every finish time.
pub fn add_satiation(
    world: &mut World,
    player: Entity,
    avatars: &[Entity],
    param_a: f32,
    param_b: f32,
    count: u32,
) {
    let params = *world.resource::<SatiationParams>();
    let mut satiation_data_list = Vec::new();
    for &avatar in avatars {
        let Some(now_s) = player_now_s(world, avatar) else {
            continue;
        };
        let max_hp = world
            .get::<FightProps>(avatar)
            .map_or(0.0, FightProps::max_hp);
        let mut satiation = world.get::<Satiation>(avatar).copied().unwrap_or_default();
        refresh(&mut satiation, now_s, &params);
        add(&mut satiation, param_a, param_b, count, max_hp, &params);
        world.entity_mut(avatar).insert(satiation);
        schedule_settle(world, player, avatar, &satiation, &params);
        if ends_full(&satiation, &params)
            && let Some((owner, _)) = owner_of(world, avatar)
        {
            emit(world, AvatarSatiationFull { player: owner });
        }

        notify_props(world, avatar, &satiation);
        satiation_data_list.extend(satiation_data(world, avatar, &satiation, now_s, &params));
    }

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if !satiation_data_list.is_empty() {
        let notify = AvatarSatiationDataNotify {
            satiation_data_list,
            ..AvatarSatiationDataNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

/// Official `notifyAllData`'s entry for one avatar, refreshed to now so a reconnect is not stale.
pub fn avatar_satiation_data(world: &World, avatar: Entity) -> Option<AvatarSatiationData> {
    let now_s = player_now_s(world, avatar)?;
    let params = world.resource::<SatiationParams>();
    let mut satiation = world.get::<Satiation>(avatar).copied().unwrap_or_default();
    refresh(&mut satiation, now_s, params);

    satiation_data(world, avatar, &satiation, now_s, params)
}

/// Official `resetSatiation`, which `Avatar::onDie` runs.
pub fn reset_satiation(world: &mut World, avatar: Entity) {
    let Some(satiation) = world.get::<Satiation>(avatar).copied() else {
        return;
    };
    if satiation.value == 0.0 && satiation.penalty_s == 0.0 {
        return;
    }
    let now_s = player_now_s(world, avatar);
    let reset = Satiation {
        last_refresh_s: now_s,
        ..Satiation::default()
    };
    world.entity_mut(avatar).insert(reset);

    notify_props(world, avatar, &reset);
    let params = *world.resource::<SatiationParams>();
    let Some((data, (_, uid))) = now_s
        .and_then(|now_s| satiation_data(world, avatar, &reset, now_s, &params))
        .zip(avatar_owner(world, avatar))
    else {
        return;
    };
    let notify = AvatarSatiationDataNotify {
        satiation_data_list: vec![data],
        ..AvatarSatiationDataNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `Avatar::init` after a load, so the login burst's finish times hold through loading.
pub(crate) fn start_decay_on_load(world: &mut World, player: Entity) {
    let Some(clock) = world.get::<PausableClock>(player) else {
        return;
    };
    let now_s = clock.now_ms() as f64 / 1000.0;

    let mut satiations = world.query::<(Entity, &Satiation)>();
    let unstarted: Vec<Entity> = satiations
        .iter(world)
        .filter(|(_, satiation)| satiation.last_refresh_s.is_none())
        .filter(|(avatar, _)| owner_of(world, *avatar).is_some_and(|(owner, _)| owner == player))
        .map(|(avatar, _)| avatar)
        .collect();
    let params = *world.resource::<SatiationParams>();
    for avatar in unstarted {
        let Some(mut satiation) = world.get_mut::<Satiation>(avatar) else {
            continue;
        };
        satiation.last_refresh_s = Some(now_s);
        let started = *satiation;
        schedule_settle(world, player, avatar, &started, &params);
    }
}

/// Past the decay's end, so the refresh lands on zero despite the f32 rounding.
const SETTLE_MARGIN: Duration = Duration::from_secs(1);

/// A game clock timer that writes the decayed satiation back, as official `toBin` refreshes it.
fn schedule_settle(
    world: &mut World,
    player: Entity,
    avatar: Entity,
    satiation: &Satiation,
    params: &SatiationParams,
) {
    if params.recover_per_s <= 0.0 {
        return;
    }
    let left_s = satiation.penalty_s + satiation.value / params.recover_per_s;
    let Ok(left) = Duration::try_from_secs_f32(left_s) else {
        return;
    };

    let spec = TimerSpec {
        clock: Clock::Game(player),
        delay: left.saturating_add(SETTLE_MARGIN),
        repeat: Repeat::Once,
        owner: avatar,
        callback: settle,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        debug!("{avatar}'s satiation settle was not scheduled: {error}");
    }
}

/// An earlier meal's timer fires before the decay ends; the extra refresh changes nothing.
fn settle(world: &mut World, fired: Fired) {
    let Some(now_s) = player_now_s(world, fired.owner) else {
        return;
    };
    let params = *world.resource::<SatiationParams>();
    if let Some(mut satiation) = world.get_mut::<Satiation>(fired.owner) {
        refresh(&mut satiation, now_s, &params);
    }
}

/// Official `notifySatiation`.
fn notify_props(world: &mut World, avatar: Entity, satiation: &Satiation) {
    let Some((guid, uid)) = avatar_owner(world, avatar) else {
        return;
    };
    let notify = AvatarPropNotify {
        prop_map: BTreeMap::from(props_of(satiation)),
        avatar_guid: guid,
        ..AvatarPropNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `getAvatarPropMap`'s pair for `AvatarInfo`: the stored values, not refreshed.
pub fn fill_info_props(satiation: &Satiation, prop_map: &mut BTreeMap<u32, PropValue>) {
    for (prop, value) in props_of(satiation) {
        let prop_value = PropValue {
            r#type: prop,
            val: value,
            value: Some(prop_value::Value::Ival(value)),
            ..PropValue::default()
        };
        prop_map.insert(prop, prop_value);
    }
}

/// Both props in hundredths, as `appendHundredIntPropValue`.
fn props_of(satiation: &Satiation) -> [(u32, i64); 2] {
    [
        (PROP_SATIATION_VAL, hundredths(satiation.value)),
        (PROP_SATIATION_PENALTY_TIME, hundredths(satiation.penalty_s)),
    ]
}

fn hundredths(value: f32) -> i64 {
    (value * 100.0) as i64
}

/// Official `getProtoSatiationData`; a zero decay rate leaves the entry blank, not out.
fn satiation_data(
    world: &World,
    avatar: Entity,
    satiation: &Satiation,
    now_s: f64,
    params: &SatiationParams,
) -> Option<AvatarSatiationData> {
    if params.recover_per_s == 0.0 {
        warn!("satiation recover speed is 0, {avatar}'s satiation entry is blank");
        return Some(AvatarSatiationData::default());
    }
    let (avatar_guid, _) = avatar_owner(world, avatar)?;
    let penalty_finish = now_s + f64::from(satiation.penalty_s);
    let decayed = f64::from(satiation.value / params.recover_per_s);
    Some(AvatarSatiationData {
        avatar_guid,
        finish_time: (penalty_finish + decayed) as f32,
        penalty_finish_time: penalty_finish as f32,
        ..AvatarSatiationData::default()
    })
}

fn player_now_s(world: &World, avatar: Entity) -> Option<f64> {
    let (player, _) = owner_of(world, avatar)?;
    let clock = world.get::<PausableClock>(player)?;
    Some(clock.now_ms() as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use open_shen_types::FightProp;

    use super::*;
    use crate::props::testing::with_base;
    use crate::testing::{GUID, START, Scene};

    const PARAMS: SatiationParams = SatiationParams {
        bound: 100.0,
        recover_per_s: 0.3,
        penalty_s: 30.0,
    };

    fn at(value: f32, penalty_s: f32, last_refresh_s: f64) -> Satiation {
        Satiation {
            value,
            penalty_s,
            last_refresh_s: Some(last_refresh_s),
        }
    }

    /// The owner's avatar with 1000 max HP and its player's clock at 500 s.
    fn fed_scene() -> (Scene, Entity) {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 1000.0)]));
        let player = scene.player;
        scene
            .world
            .entity_mut(player)
            .insert(PausableClock::new(500_000, START));
        scene.world.init_resource::<SatiationParams>();
        (scene, avatar)
    }

    #[test]
    fn the_default_is_the_7_2_const() {
        let rows = vec![open_shen_resources::ConstValueRow {
            name: SATIATION_PARAM.to_owned(),
            value: ["100", "0.3", "30", "", "", ""].map(str::to_owned).to_vec(),
        }];
        let consts = ConstValues::from_rows("consts", rows).unwrap();

        assert_eq!(SatiationParams::from_consts(&consts), Some(PARAMS));
        assert_eq!(SatiationParams::default(), PARAMS);
    }

    #[test]
    fn satiation_decays_at_point_three_per_second_after_the_penalty() {
        let mut satiation = at(50.0, 10.0, 100.0);

        refresh(&mut satiation, 120.0, &PARAMS);
        assert_eq!(satiation, at(47.0, 0.0, 120.0));

        let mut penalised = at(50.0, 10.0, 100.0);
        refresh(&mut penalised, 104.0, &PARAMS);
        assert_eq!(penalised, at(50.0, 6.0, 104.0));

        let mut fresh = Satiation {
            value: 50.0,
            ..Satiation::default()
        };
        refresh(&mut fresh, 900.0, &PARAMS);
        assert_eq!(fresh, at(50.0, 0.0, 900.0));
    }

    #[test]
    fn the_avatar_info_carries_the_stored_satiation_in_hundredths() {
        let mut prop_map = BTreeMap::from([(4001, PropValue::default())]);

        fill_info_props(&at(42.5, 12.25, 0.0), &mut prop_map);

        let props: Vec<_> = prop_map
            .iter()
            .map(|(id, value)| (*id, value.r#type, value.val, value.value.clone()))
            .collect();
        let ival = |value| Some(prop_value::Value::Ival(value));
        assert_eq!(
            props,
            [
                (1003, 1003, 4250, ival(4250)),
                (1004, 1004, 1225, ival(1225)),
                (4001, 0, 0, None),
            ]
        );
    }

    #[test]
    fn going_over_the_bound_adds_the_thirty_second_penalty() {
        let mut satiation = at(90.0, 0.0, 0.0);

        add(&mut satiation, 10.0, 0.0, 1, 1000.0, &PARAMS);
        assert_eq!(satiation.penalty_s, 0.0);
        add(&mut satiation, 1.0, 0.0, 1, 1000.0, &PARAMS);
        assert_eq!((satiation.value, satiation.penalty_s), (101.0, 30.0));
    }

    #[test]
    fn added_satiation_uses_max_hp_floored_at_one() {
        let mut floored = Satiation::default();
        let mut scaled = Satiation::default();

        add(&mut floored, 1.0, 3000.0, 2, 0.5, &PARAMS);
        add(&mut scaled, 30.0, 3000.0, 1, 1000.0, &PARAMS);

        assert_eq!(floored.value, 6002.0);
        assert_eq!(scaled.value, 33.0);
    }

    #[test]
    fn full_means_a_penalty_or_the_bound_reached() {
        assert!(is_full(&at(100.0, 0.0, 0.0), &PARAMS));
        assert!(!is_full(&at(99.5, 0.0, 0.0), &PARAMS));
        assert!(is_full(&at(10.0, 0.5, 0.0), &PARAMS));
    }

    #[test]
    fn adding_satiation_sends_the_props_then_the_finish_times() {
        let (mut scene, avatar) = fed_scene();
        let player = scene.player;

        add_satiation(&mut scene.world, player, &[avatar], 30.0, 3000.0, 1);

        let props = scene.sent::<AvatarPropNotify>();
        let values = &props[0].1.prop_map;
        assert_eq!(props[0].1.avatar_guid, GUID.0);
        assert_eq!(values[&PROP_SATIATION_VAL], 3300);
        assert_eq!(values[&PROP_SATIATION_PENALTY_TIME], 0);
        let data = scene.sent::<AvatarSatiationDataNotify>();
        let entry = &data[0].1.satiation_data_list[0];
        assert_eq!(entry.avatar_guid, GUID.0);
        assert_eq!(entry.finish_time, 610.0);
        assert_eq!(entry.penalty_finish_time, 500.0);
        assert!(!satiation_full(&scene.world, avatar));
    }

    #[test]
    fn an_add_ending_penalised_or_over_the_bound_says_the_avatar_is_full() {
        let (mut scene, avatar) = fed_scene();
        let player = scene.player;
        scene.world.entity_mut(avatar).insert(at(90.0, 0.0, 500.0));

        add_satiation(&mut scene.world, player, &[avatar], 10.0, 0.0, 1);
        assert!(scene.events::<AvatarSatiationFull>().is_empty());
        add_satiation(&mut scene.world, player, &[avatar], 1.0, 0.0, 1);
        add_satiation(&mut scene.world, player, &[avatar], 0.0, 0.0, 1);

        assert_eq!(
            scene.events::<AvatarSatiationFull>(),
            [AvatarSatiationFull { player }; 2]
        );
    }

    #[test]
    fn the_login_entry_runs_the_stored_satiation_from_the_player_s_time() {
        let (mut scene, avatar) = fed_scene();
        let hungry = avatar_satiation_data(&scene.world, avatar).unwrap();
        assert_eq!(hungry.avatar_guid, GUID.0);
        assert_eq!(
            (hungry.finish_time, hungry.penalty_finish_time),
            (500.0, 500.0)
        );

        let loaded = Satiation {
            value: 33.0,
            penalty_s: 10.0,
            last_refresh_s: None,
        };
        scene.world.entity_mut(avatar).insert(loaded);
        let full = avatar_satiation_data(&scene.world, avatar).unwrap();
        assert_eq!((full.finish_time, full.penalty_finish_time), (620.0, 510.0));

        scene.world.entity_mut(avatar).insert(at(33.0, 10.0, 490.0));
        let stale = avatar_satiation_data(&scene.world, avatar).unwrap();
        assert_eq!(
            (stale.finish_time, stale.penalty_finish_time),
            (610.0, 500.0)
        );
        assert_eq!(
            scene.world.get::<Satiation>(avatar),
            Some(&at(33.0, 10.0, 490.0))
        );
    }

    #[test]
    fn a_zero_decay_rate_still_gives_the_avatar_a_blank_entry() {
        let (mut scene, avatar) = fed_scene();
        let stalled = SatiationParams {
            recover_per_s: 0.0,
            ..PARAMS
        };
        scene.world.insert_resource(stalled);
        scene.world.entity_mut(avatar).insert(at(33.0, 10.0, 500.0));

        let blank = avatar_satiation_data(&scene.world, avatar);

        assert_eq!(blank, Some(AvatarSatiationData::default()));
    }

    #[test]
    fn a_death_resets_satiation_and_says_so() {
        let (mut scene, avatar) = fed_scene();
        scene
            .world
            .entity_mut(avatar)
            .insert(at(120.0, 30.0, 500.0));
        assert!(satiation_full(&scene.world, avatar));

        reset_satiation(&mut scene.world, avatar);

        assert_eq!(
            scene.world.get::<Satiation>(avatar),
            Some(&at(0.0, 0.0, 500.0))
        );
        assert_eq!(scene.sent::<AvatarPropNotify>().len(), 1);
        assert_eq!(scene.sent::<AvatarSatiationDataNotify>().len(), 1);
        reset_satiation(&mut scene.world, avatar);
        assert!(scene.sent::<AvatarPropNotify>().is_empty());
    }
}
