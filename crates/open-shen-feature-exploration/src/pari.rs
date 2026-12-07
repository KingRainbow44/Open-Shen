//! Pari search (Paimon's hint): a hint near the nearest hint gadget not yet got, and the reward.

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::ActionReason;
use open_shen_proto::game::{
    ActionReasonType, ItemParam, OfferingPariSearchFinishNotify, OfferingPariSearchResultNotify,
};
use open_shen_resources::OfferingPariRow;
use open_shen_types::{ConfigId, GadgetId, GroupId, Retcode, Vec3};

use crate::{offering, reward, send_to};

/// One hint gadget of a pari row's groups, as the seam read it from their scripts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PariPoint {
    pub group: GroupId,
    pub config: ConfigId,
    pub pos: Vec3,
    /// Its group holds it dead.
    pub got: bool,
}

/// The hint each offering's last search placed, until its gadget is got, not saved.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct PariHints(pub BTreeMap<u32, PariHint>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PariHint {
    pub group: GroupId,
    pub config: ConfigId,
    pub centre: Vec3,
}

/// The seam's read of a pari row's points.
///
/// Until it installs one an offering has none.
#[derive(Resource, Clone, Copy)]
pub struct PariPointsRead(pub fn(&mut World, u32) -> Vec<PariPoint>);

pub fn row(world: &World, offering_id: u32) -> Option<OfferingPariRow> {
    let data = world.resource::<GameData>().0.clone();
    data.exploration().offering_paris.get(offering_id).cloned()
}

/// Sends the hint and holds it.
///
/// `Err` is the reply's retcode.
pub fn search(
    world: &mut World,
    player: Entity,
    offering_id: u32,
    points: &[PariPoint],
    from: Option<Vec3>,
) -> Result<(), Retcode> {
    offering::check_access(world, player, offering_id)?;
    let row = row(world, offering_id).ok_or(Retcode::OFFERING_PARI_SEARCH_NOT_OPEN)?;
    if got_count(world, player, offering_id, points) < row.open_hint_gadget_limit as usize {
        return Err(Retcode::OFFERING_PARI_SEARCH_NOT_OPEN);
    }

    let points = with_kept(world, player, offering_id, points);
    let live: Vec<&PariPoint> = points.iter().filter(|point| !point.got).collect();
    if live.is_empty() {
        return Err(Retcode::OFFERING_PARI_SEARCH_ALL_FINISH);
    }

    let hint = match held_live_hint(world, player, offering_id, &live) {
        Some(hint) => hint,
        None => {
            let from = from.ok_or(Retcode::AVATAR_NOT_ON_SCENE)?;
            let hint = new_hint(world, nearest(from, &live), row.hint_position_offset);
            let mut entity = world.entity_mut(player);
            let mut hints = entity.entry::<PariHints>().or_default().into_mut();
            hints.0.insert(offering_id, hint);
            hint
        }
    };

    let notify = hint_notify(offering_id, &hint, row.hint_radius);
    send_to(world, player, notify);

    Ok(())
}

fn held_live_hint(
    world: &World,
    player: Entity,
    offering_id: u32,
    live: &[&PariPoint],
) -> Option<PariHint> {
    let hint = *world.get::<PariHints>(player)?.0.get(&offering_id)?;
    let still_live = live
        .iter()
        .any(|point| (point.group, point.config) == (hint.group, hint.config));

    still_live.then_some(hint)
}

/// The nearest point on the plane, as the detector measures.
///
/// `live` is never empty.
fn nearest<'a>(from: Vec3, live: &[&'a PariPoint]) -> &'a PariPoint {
    let distance = |point: &PariPoint| from.xz().distance(point.pos.xz());
    let mut best = live[0];
    for &point in &live[1..] {
        if distance(point) < distance(best) {
            best = point;
        }
    }

    best
}

fn new_hint(world: &mut World, point: &PariPoint, reach: f32) -> PariHint {
    let mut rng = world.resource_mut::<WorldRng>();
    let (turn, share) = (unit(&mut rng), unit(&mut rng));

    PariHint {
        group: point.group,
        config: point.config,
        centre: scatter(point.pos, reach, turn, share),
    }
}

/// `sqrt(share) * reach` from `centre` at `turn` of a full circle, height kept.
fn scatter(centre: Vec3, reach: f32, turn: f32, share: f32) -> Vec3 {
    let angle = turn * TAU;
    let distance = share.sqrt() * reach;
    let x = centre.x + angle.cos() * distance;
    let z = centre.z + angle.sin() * distance;

    Vec3::new(x, centre.y, z)
}

fn unit(rng: &mut WorldRng) -> f32 {
    (rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32
}

/// Keeps a hint gadget got, then a hint held on it is found and dropped.
pub fn point_got(
    world: &mut World,
    player: Entity,
    group: GroupId,
    config: ConfigId,
    gadget: GadgetId,
) {
    keep_got(world, player, group, config, gadget);
    finish_held_hint(world, player, group, config);
}

fn keep_got(world: &mut World, player: Entity, group: GroupId, config: ConfigId, gadget: GadgetId) {
    let data = world.resource::<GameData>().0.clone();
    let offerings: Vec<u32> = data
        .exploration()
        .offering_paris
        .iter()
        .filter(|row| row.hint_group_id_list.contains(&group))
        .filter(|row| row.hint_gadget_id_list.contains(&gadget))
        .map(|row| row.offering_id)
        .collect();

    for offering_id in offerings {
        offering::update(world, player, offering_id, |record| {
            record.pari_got.insert((group, config));
        });
    }
}

/// The points got, dead or kept: what the search opens on and the offering page shows.
pub fn got_count(world: &World, player: Entity, offering_id: u32, points: &[PariPoint]) -> usize {
    let points = with_kept(world, player, offering_id, points);

    points.iter().filter(|point| point.got).count()
}

/// `got_count` over the installed read's points, as the offering data carries it.
pub(crate) fn hint_gadgets_got(world: &mut World, player: Entity, offering_id: u32) -> u32 {
    let Some(PariPointsRead(read)) = world.get_resource::<PariPointsRead>().copied() else {
        return 0;
    };
    let points = read(world, offering_id);
    let got = got_count(world, player, offering_id, &points);

    u32::try_from(got).unwrap_or(u32::MAX)
}

/// `points` with those kept got marked got.
fn with_kept(
    world: &World,
    player: Entity,
    offering_id: u32,
    points: &[PariPoint],
) -> Vec<PariPoint> {
    let kept = offering::record(world, player, offering_id)
        .map(|record| record.pari_got)
        .unwrap_or_default();

    points
        .iter()
        .map(|point| PariPoint {
            got: point.got || kept.contains(&(point.group, point.config)),
            ..*point
        })
        .collect()
}

fn finish_held_hint(world: &mut World, player: Entity, group: GroupId, config: ConfigId) {
    let is_hint = |hint: &PariHint| (hint.group, hint.config) == (group, config);
    let held = world.get::<PariHints>(player);
    if !held.is_some_and(|hints| hints.0.values().any(is_hint)) {
        return;
    }

    let mut hints = world
        .get_mut::<PariHints>(player)
        .expect("held hints checked above");
    let found: Vec<u32> = hints
        .0
        .extract_if(.., |_, hint| is_hint(hint))
        .map(|(offering_id, _)| offering_id)
        .collect();

    for offering_id in found {
        let notify = OfferingPariSearchFinishNotify {
            offering_id,
            group_id: group.0,
            config_id: config.0,
            ..OfferingPariSearchFinishNotify::default()
        };
        send_to(world, player, notify);
    }
}

/// Pays `finishReward` once every hint group has points, all got.
///
/// `Ok` is the reply's items.
pub fn take_finish_reward(
    world: &mut World,
    player: Entity,
    offering_id: u32,
    points: &[PariPoint],
) -> Result<Vec<ItemParam>, Retcode> {
    let open_row = offering::check_access(world, player, offering_id)?;
    let row = row(world, offering_id).ok_or(Retcode::FAIL)?;
    if row.finish_reward.0 == 0 {
        return Err(Retcode::OFFERING_PARI_NO_FINISH_REWARD);
    }
    if offering::record(world, player, offering_id).is_some_and(|record| record.pari_finish_taken) {
        return Err(Retcode::OFFERING_PARI_FINISH_REWARD_HAS_TAKEN);
    }

    let points = with_kept(world, player, offering_id, points);
    let found = |group: &GroupId| points.iter().any(|point| point.group == *group);
    let every_group_found = row.hint_group_id_list.iter().all(found);
    if points.is_empty() || !every_group_found || points.iter().any(|point| !point.got) {
        return Err(Retcode::OFFERING_PARI_NOT_FINISH);
    }

    let reason = ActionReason::limited(
        ActionReasonType::OFFERING_PARI_FINISH_REWARD,
        open_row.item_limit,
    );
    let plan = reward::check(world, player, row.finish_reward, reason)?;
    reward::pay(world, player, &plan);
    offering::update(world, player, offering_id, |record| {
        record.pari_finish_taken = true;
    });

    Ok(offering::item_list(&plan.shown))
}

fn hint_notify(offering_id: u32, hint: &PariHint, radius: f32) -> OfferingPariSearchResultNotify {
    OfferingPariSearchResultNotify {
        hint_center_pos: Some(to_vector(hint.centre)),
        offering_id,
        group_id: hint.group.0,
        config_id: hint.config.0,
        hint_radius: radius.round() as u32,
        ..OfferingPariSearchResultNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_player_core::team::facts::WorldFacts;

    use super::*;
    use crate::offering::Offerings;
    use crate::testing::*;

    fn point(config: u32, x: f32, got: bool) -> PariPoint {
        point_in(PARI_GROUP, config, x, got)
    }

    fn point_in(group: GroupId, config: u32, x: f32, got: bool) -> PariPoint {
        PariPoint {
            group,
            config: ConfigId(config),
            pos: Vec3::new(x, 10.0, 0.0),
            got,
        }
    }

    /// One got, so the search is open, and 2 lies nearer the origin than 3.
    fn open_points() -> [PariPoint; 3] {
        [
            point(1, 0.0, true),
            point(3, 400.0, false),
            point(2, -150.0, false),
        ]
    }

    fn search_from(
        harness: &mut Harness,
        offering_id: u32,
        points: &[PariPoint],
    ) -> Result<(), Retcode> {
        let player = harness.player;
        let from = Some(Vec3::default());
        let result = search(&mut harness.world, player, offering_id, points, from);
        harness.settle();

        result
    }

    fn get(harness: &mut Harness, config: u32, gadget: GadgetId) {
        let player = harness.player;
        point_got(
            &mut harness.world,
            player,
            PARI_GROUP,
            ConfigId(config),
            gadget,
        );
    }

    fn hints_sent(harness: &mut Harness) -> Vec<OfferingPariSearchResultNotify> {
        harness.sent_of::<OfferingPariSearchResultNotify>()
    }

    #[test]
    fn a_search_hints_near_the_nearest_live_point() {
        let mut harness = Harness::new();
        harness.open_offerings();

        let result = search_from(&mut harness, OFFERING_STEP, &open_points());

        assert_eq!(result, Ok(()));
        let [hint] = hints_sent(&mut harness).try_into().unwrap();
        assert_eq!(hint.offering_id, OFFERING_STEP);
        assert_eq!((hint.group_id, hint.config_id), (PARI_GROUP.0, 2));
        assert_eq!(hint.hint_radius, 80);
        let centre = hint.hint_center_pos.unwrap();
        let reach = Vec3::new(centre.x, 0.0, centre.z).distance(Vec3::new(-150.0, 0.0, 0.0));
        assert!(reach <= 50.0 + 1e-3);
        assert_eq!(centre.y, 10.0);
        let held = harness.world.get::<PariHints>(harness.player).unwrap();
        assert_eq!(held.0[&OFFERING_STEP].config, ConfigId(2));
    }

    #[test]
    fn a_second_search_sends_the_held_hint_again() {
        let mut harness = Harness::new();
        harness.open_offerings();
        search_from(&mut harness, OFFERING_STEP, &open_points()).unwrap();
        let first = hints_sent(&mut harness);
        let moved = [
            point(1, 0.0, true),
            point(3, 10.0, false),
            point(2, -150.0, false),
        ];

        search_from(&mut harness, OFFERING_STEP, &moved).unwrap();

        assert_eq!(hints_sent(&mut harness), first);
    }

    #[test]
    fn a_held_hint_whose_point_is_got_gives_way_to_the_next_nearest() {
        let mut harness = Harness::new();
        harness.open_offerings();
        search_from(&mut harness, OFFERING_STEP, &open_points()).unwrap();
        hints_sent(&mut harness);
        let two_got = [
            point(1, 0.0, true),
            point(3, 400.0, false),
            point(2, -150.0, true),
        ];

        search_from(&mut harness, OFFERING_STEP, &two_got).unwrap();

        let [hint] = hints_sent(&mut harness).try_into().unwrap();
        assert_eq!(hint.config_id, 3);
    }

    #[test]
    fn a_search_before_enough_points_are_got_is_not_open() {
        let mut harness = Harness::new();
        harness.open_offerings();
        let none_got = [point(1, 0.0, false), point(2, 10.0, false)];

        let result = search_from(&mut harness, OFFERING_STEP, &none_got);
        let rowless = search_from(&mut harness, OFFERING_CONTINUOUS, &open_points());

        assert_eq!(result, Err(Retcode::OFFERING_PARI_SEARCH_NOT_OPEN));
        assert_eq!(rowless, Err(Retcode::OFFERING_PARI_SEARCH_NOT_OPEN));
        assert!(hints_sent(&mut harness).is_empty());
    }

    #[test]
    fn a_search_with_every_point_got_is_all_finished() {
        let mut harness = Harness::new();
        harness.open_offerings();
        let all_got = [point(1, 0.0, true), point(2, 10.0, true)];

        let result = search_from(&mut harness, OFFERING_STEP, &all_got);

        assert_eq!(result, Err(Retcode::OFFERING_PARI_SEARCH_ALL_FINISH));
    }

    #[test]
    fn a_search_without_an_avatar_or_access_is_refused() {
        let mut harness = Harness::new();
        let closed = search_from(&mut harness, OFFERING_STEP, &open_points());
        harness.open_offerings();

        let player = harness.player;
        let points = open_points();
        let nowhere = search(&mut harness.world, player, OFFERING_STEP, &points, None);
        let guest = WorldFacts {
            players: 2,
            in_own_world: false,
            is_host: false,
            ..WorldFacts::default()
        };
        harness.world.entity_mut(player).insert(guest);
        let away = search_from(&mut harness, OFFERING_STEP, &points);

        assert_eq!(closed, Err(Retcode::OFFERING_NOT_OPEN));
        assert_eq!(nowhere, Err(Retcode::AVATAR_NOT_ON_SCENE));
        assert_eq!(away, Err(Retcode::MP_IN_MP_MODE));
    }

    #[test]
    fn getting_the_hinted_point_finishes_the_search_once() {
        let mut harness = Harness::new();
        harness.open_offerings();
        search_from(&mut harness, OFFERING_STEP, &open_points()).unwrap();
        let player = harness.player;

        get(&mut harness, 3, PARI_GADGET);
        get(&mut harness, 2, PARI_GADGET);
        get(&mut harness, 2, PARI_GADGET);
        harness.settle();

        let [finish] = harness
            .sent_of::<OfferingPariSearchFinishNotify>()
            .try_into()
            .unwrap();
        assert_eq!(finish.offering_id, OFFERING_STEP);
        assert_eq!((finish.group_id, finish.config_id), (PARI_GROUP.0, 2));
        let held = harness.world.get::<PariHints>(player).unwrap();
        assert!(held.0.is_empty());
    }

    #[test]
    fn a_kept_point_stays_got_after_its_group_respawns_it() {
        let mut harness = Harness::new();
        harness.open_offerings();
        let player = harness.player;
        let other_gadget = GadgetId(70500001);
        get(&mut harness, 1, PARI_GADGET);
        get(&mut harness, 2, other_gadget);
        let respawned = [point(1, 0.0, false), point(2, -150.0, false)];

        let result = search_from(&mut harness, OFFERING_STEP, &respawned);

        assert_eq!(result, Ok(()));
        let [hint] = hints_sent(&mut harness).try_into().unwrap();
        assert_eq!(hint.config_id, 2);
        let offerings = harness.world.get::<Offerings>(player).unwrap();
        let kept = BTreeSet::from([(PARI_GROUP, ConfigId(1))]);
        assert_eq!(offerings.0[&OFFERING_STEP].pari_got, kept);
    }

    #[test]
    fn the_finish_reward_waits_for_a_point_in_every_hint_group() {
        let mut harness = Harness::new();
        harness.open_offerings();
        let player = harness.player;
        let one_group = [point(1, 0.0, true), point(2, 10.0, true)];

        let result = take_finish_reward(&mut harness.world, player, OFFERING_STEP, &one_group);

        assert_eq!(result, Err(Retcode::OFFERING_PARI_NOT_FINISH));
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn the_finish_reward_pays_once_every_point_is_got() {
        let mut harness = Harness::new();
        harness.open_offerings();
        let player = harness.player;
        let all_got = [
            point(1, 0.0, true),
            point_in(PARI_SECOND_GROUP, 2, 10.0, true),
        ];

        let early = take_finish_reward(&mut harness.world, player, OFFERING_STEP, &open_points());
        let first = take_finish_reward(&mut harness.world, player, OFFERING_STEP, &all_got);
        let again = take_finish_reward(&mut harness.world, player, OFFERING_STEP, &all_got);

        assert_eq!(early, Err(Retcode::OFFERING_PARI_NOT_FINISH));
        assert_eq!(first.unwrap().len(), 1);
        assert_eq!(harness.count(GEM), OFFERING_GEMS);
        assert_eq!(again, Err(Retcode::OFFERING_PARI_FINISH_REWARD_HAS_TAKEN));
        let offerings = harness.world.get::<Offerings>(player).unwrap();
        assert!(offerings.0[&OFFERING_STEP].pari_finish_taken);
    }

    #[test]
    fn the_finish_reward_is_refused_without_points_or_a_reward() {
        let mut harness = Harness::new();
        harness.open_offerings();
        let player = harness.player;
        let all_got = [point(1, 0.0, true)];

        let pointless = take_finish_reward(&mut harness.world, player, OFFERING_STEP, &[]);
        let rewardless = take_finish_reward(&mut harness.world, player, OFFERING_AUTO, &all_got);
        let rowless = take_finish_reward(&mut harness.world, player, OFFERING_CONTINUOUS, &all_got);

        assert_eq!(pointless, Err(Retcode::OFFERING_PARI_NOT_FINISH));
        assert_eq!(rewardless, Err(Retcode::OFFERING_PARI_NO_FINISH_REWARD));
        assert_eq!(rowless, Err(Retcode::FAIL));
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn the_hint_notify_rounds_the_radius_and_carries_the_point() {
        let hint = PariHint {
            group: PARI_GROUP,
            config: ConfigId(7),
            centre: Vec3::new(1.0, 2.0, 3.0),
        };

        let notify = hint_notify(6, &hint, 80.6);

        assert_eq!(notify.offering_id, 6);
        assert_eq!((notify.group_id, notify.config_id), (PARI_GROUP.0, 7));
        assert_eq!(notify.hint_radius, 81);
        let centre = notify.hint_center_pos.unwrap();
        assert_eq!((centre.x, centre.y, centre.z), (1.0, 2.0, 3.0));
    }
}
