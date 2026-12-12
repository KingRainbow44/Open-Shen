use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    OpenStateChangeNotify, OpenStateUpdateNotify, Retcode, SetOpenStateReq, SetOpenStateRsp,
};
use open_shen_resources::{OpenStateCondType, OpenStateRow};

use super::cond::{self, CondKey, CondKind};
use super::level;
use crate::event::{PlayerEventKind, emit_player};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpenStateId(pub u32);

/// Open state id to value, where a state is open while its value is non-zero.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct OpenStates(pub(crate) BTreeMap<OpenStateId, u32>);

impl OpenStates {
    pub fn is_open(&self, id: OpenStateId) -> bool {
        self.get(id) != 0
    }

    pub fn get(&self, id: OpenStateId) -> u32 {
        self.0.get(&id).copied().unwrap_or(0)
    }

    /// Stored at any value, 0 included: a state something closed is set.
    pub fn is_set(&self, id: OpenStateId) -> bool {
        self.0.contains_key(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (OpenStateId, u32)> + '_ {
        self.0.iter().map(|(id, value)| (*id, *value))
    }
}

/// Off by default: the client-set check covers only `allowClientOpen`.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenStateRules {
    /// `SetOpenStateReq` also needs the row's conds and a value of 0 or 1.
    pub strict_client_open: bool,
}

/// For item use `ITEM_USE_SET_OPEN_STATE` and admin commands.
///
/// The only way to close a state.
pub fn set(world: &mut World, player: Entity, id: OpenStateId, value: u32) {
    let changed = store(world, player, [(id, value)]);
    if changed.is_empty() {
        return;
    }

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let open_state_map = changed.iter().map(|(id, value)| (id.0, *value)).collect();
        let notify = OpenStateChangeNotify { open_state_map, ..Default::default() };
        send(world, Recipient::Player(uid), notify);
    }

    emit_changed(world, player, changed);
}

/// For a `Login` hook: stored only, no notify or event; the login burst sends it.
pub fn set_on_login(
    world: &mut World,
    player: Entity,
    states: impl IntoIterator<Item = (OpenStateId, u32)>,
) {
    store(world, player, states);
}

/// GM `OPENSTATE all`: stored silently, then always one `OpenStateUpdateNotify` of all.
pub fn set_many(
    world: &mut World,
    player: Entity,
    states: impl IntoIterator<Item = (OpenStateId, u32)>,
) {
    let changed = store(world, player, states);

    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if let (Some(uid), Some(states)) = (uid, world.get::<OpenStates>(player)) {
        let open_state_map = states.iter().map(|(id, value)| (id.0, value)).collect();
        let notify = OpenStateUpdateNotify { open_state_map, ..Default::default() };
        send(world, Recipient::Player(uid), notify);
    }

    emit_changed(world, player, changed);
}

/// GM `OPENSTATE reset`: a fresh login's states; client-opened ones stay, the client won't reopen them.
///
/// What it closes is stored at 0, so a login repair of unset states leaves it closed.
pub fn reset(world: &mut World, player: Entity) -> usize {
    let Some(mut states) = world.get_mut::<OpenStates>(player) else {
        return 0;
    };

    let before = std::mem::take(&mut states.0);
    let mut after: BTreeMap<_, _> = openable(world, player, None)
        .into_iter()
        .map(|id| (id, 1))
        .collect();

    let data = world.resource::<GameData>().0.clone();
    let client_opened = before.iter().filter(|&(id, value)| {
        let row = data.avatar().open_states.get(id.0);
        *value != 0 && row.is_some_and(|row| row.allow_client_open)
    });
    after.extend(client_opened);

    let closed = before
        .iter()
        .filter(|&(id, value)| *value != 0 && !after.contains_key(id))
        .map(|(id, _)| (*id, 0));
    let opened = after
        .iter()
        .filter(|&(id, value)| before.get(id) != Some(value))
        .map(|(id, value)| (*id, *value));
    let changed: BTreeMap<_, _> = closed.chain(opened).collect();

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let synced = after.iter().chain(&changed);
        let open_state_map = synced.map(|(id, value)| (id.0, *value)).collect();
        let notify = OpenStateUpdateNotify { open_state_map, ..Default::default() };
        send(world, Recipient::Player(uid), notify);
    }

    let open = after.len();
    if let Some(mut states) = world.get_mut::<OpenStates>(player) {
        let closed = changed.iter().filter(|&(_, value)| *value == 0);
        states.0 = after
            .into_iter()
            .chain(closed.map(|(id, _)| (*id, 0)))
            .collect();
    }

    emit_changed(world, player, changed);
    open
}

/// Stores each state's last given value, and returns those that differ from what the client shows.
fn store(
    world: &mut World,
    player: Entity,
    states: impl IntoIterator<Item = (OpenStateId, u32)>,
) -> BTreeMap<OpenStateId, u32> {
    let data = world.resource::<GameData>().0.clone();
    let Some(mut open_states) = world.get_mut::<OpenStates>(player) else {
        return BTreeMap::new();
    };

    // The client shows an unset `defaultState` row as open, so a 0 for it is a change.
    let shown = |id: OpenStateId| match open_states.0.get(&id) {
        Some(value) => *value,
        None => data
            .avatar()
            .open_states
            .get(id.0)
            .map_or(0, |row| u32::from(row.default_state)),
    };

    let written: BTreeMap<_, _> = states.into_iter().collect();
    let mut changed = written.clone();
    changed.retain(|id, value| shown(*id) != *value);
    open_states.0.extend(written);

    changed
}

fn emit_changed(world: &mut World, player: Entity, changed: BTreeMap<OpenStateId, u32>) {
    for (id, value) in changed {
        emit_player(
            world,
            player,
            PlayerEventKind::OpenStateChanged { id, value },
        );
    }
}

/// Opens each closed state whose conds mention `kind` and all hold, one change notify each.
pub fn recheck(world: &mut World, player: Entity, kind: CondKind) -> Vec<OpenStateId> {
    if kind == CondKind::MainQuestFinished {
        level::recheck_limits(world, player);
    }

    let opened = openable(world, player, Some(kind));
    for id in &opened {
        set(world, player, *id, 1);
    }

    opened
}

/// For the `Login` hook: what it opens reaches the client in the burst's `OpenStateUpdateNotify`.
pub fn recheck_all(world: &mut World, player: Entity) -> Vec<OpenStateId> {
    let opened = openable(world, player, None);
    let Some(mut states) = world.get_mut::<OpenStates>(player) else {
        return Vec::new();
    };

    for id in &opened {
        states.0.insert(*id, 1);
    }

    for id in &opened {
        let changed = PlayerEventKind::OpenStateChanged { id: *id, value: 1 };
        emit_player(world, player, changed);
    }

    opened
}

/// `allowClientOpen` rows are left to the client.
fn openable(world: &World, player: Entity, kind: Option<CondKind>) -> Vec<OpenStateId> {
    let Some(states) = world.get::<OpenStates>(player) else {
        return Vec::new();
    };

    let data = &world.resource::<GameData>().0;
    let mut opened = Vec::new();
    for row in data.avatar().open_states.iter() {
        let id = OpenStateId(row.id);
        if states.get(id) != 0 || row.allow_client_open {
            continue;
        }

        let mentions = |kind| {
            row.cond
                .iter()
                .any(|cond| cond_kind(cond.cond_type) == Some(kind))
        };

        if kind.is_some_and(|kind| !mentions(kind)) {
            continue;
        }

        let by_conds = !row.cond.is_empty() && conds_hold(world, player, row);
        if row.default_state || by_conds {
            opened.push(id);
        }
    }

    opened
}

fn cond_kind(cond_type: OpenStateCondType) -> Option<CondKind> {
    match cond_type {
        OpenStateCondType::PlayerLevel => Some(CondKind::PlayerLevel),
        OpenStateCondType::Quest => Some(CondKind::QuestFinished),
        OpenStateCondType::ParentQuest => Some(CondKind::MainQuestFinished),
        OpenStateCondType::OfferingLevel => Some(CondKind::OfferingLevel),
        OpenStateCondType::CityReputationLevel => Some(CondKind::CityReputationLevel),
        OpenStateCondType::GcgLevel => Some(CondKind::GcgLevel),
        OpenStateCondType::TribalReputationFinishNum => Some(CondKind::TribalReputationFinishNum),
        OpenStateCondType::PlayerBeyondLevel => Some(CondKind::BeyondLevel),
        OpenStateCondType::None | OpenStateCondType::Unknown => None,
    }
}

/// Offering and city reputation conds carry their level in `param2`, so both params pass on.
fn conds_hold(world: &World, player: Entity, row: &OpenStateRow) -> bool {
    row.cond.iter().all(|cond| {
        cond_kind(cond.cond_type).is_some_and(|kind| {
            let params = [cond.param, cond.param2];
            cond::eval(world, player, CondKey { kind, params })
        })
    })
}

fn set_by_client(world: &mut World, player: Entity, id: OpenStateId, value: u32) -> Retcode {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.avatar().open_states.get(id.0) else {
        return Retcode::FAIL;
    };

    if !row.allow_client_open {
        return Retcode::FAIL;
    }

    let strict = world.resource::<OpenStateRules>().strict_client_open;
    if strict && (value > 1 || !conds_hold(world, player, row)) {
        return Retcode::OPEN_STATE_NOT_OPEN;
    }

    set(world, player, id, value);

    Retcode::SUCC
}

pub(crate) fn on_set_open_state(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetOpenStateReq,
) -> SetOpenStateRsp {
    let retcode = set_by_client(world, ctx.player, OpenStateId(req.key), req.value);
    SetOpenStateRsp {
        key: req.key,
        value: req.value,
        retcode: retcode.0,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::basic::notify_all;
    use crate::basic::props::{PlayerProp, set_prop};
    use crate::basic::testing::Harness;

    fn ids(ids: &[u32]) -> Vec<OpenStateId> {
        ids.iter().copied().map(OpenStateId).collect()
    }

    fn is_open(harness: &Harness, id: u32) -> bool {
        crate::basic::is_open(&harness.world, harness.player, OpenStateId(id))
    }

    fn change_notifies(harness: &mut Harness) -> Vec<BTreeMap<u32, u32>> {
        harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::OpenStateChangeNotify)
            .map(|packet| {
                OpenStateChangeNotify::try_from(packet)
                    .unwrap()
                    .open_state_map
            })
            .collect()
    }

    fn client_set(harness: &mut Harness, key: u32, value: u32) -> SetOpenStateRsp {
        let ctx = harness.ctx();
        let req = SetOpenStateReq { key, value, ..Default::default() };

        on_set_open_state(&mut harness.world, &ctx, req)
    }

    #[test]
    fn default_states_open_on_first_login() {
        let mut harness = Harness::spawned();
        harness.login();
        assert!(is_open(&harness, 3));
        assert!(!is_open(&harness, 1));
        assert!(change_notifies(&mut harness).is_empty());
        assert!(
            harness
                .events()
                .contains(&PlayerEventKind::OpenStateChanged { id: OpenStateId(3), value: 1 })
        );
        let states = harness.world.get::<OpenStates>(harness.player).unwrap();
        assert_eq!(states.0.get(&OpenStateId(7)), None, "the client opens it");
        assert!(is_open(&harness, 7), "read open by its defaultState");

        let player = harness.player;
        notify_all(&mut harness.world, player);
        let update = harness
            .sent()
            .into_iter()
            .find(|packet| packet.kind() == MessageKind::OpenStateUpdateNotify)
            .unwrap();
        let update = OpenStateUpdateNotify::try_from(update).unwrap();
        assert_eq!(update.open_state_map.get(&3), Some(&1));
    }

    #[test]
    fn a_state_with_level_and_quest_conds_opens_only_when_both_hold() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert!(recheck(&mut harness.world, player, CondKind::PlayerLevel).is_empty());
        harness.finish_quest(31101);
        let opened = recheck(&mut harness.world, player, CondKind::QuestFinished);
        assert_eq!(opened, ids(&[1002]));
        harness.settle();
        assert_eq!(change_notifies(&mut harness), [BTreeMap::from([(1002, 1)])]);
        assert!(
            harness
                .events()
                .contains(&PlayerEventKind::OpenStateChanged { id: OpenStateId(1002), value: 1 })
        );
    }

    #[test]
    fn recheck_by_kind_skips_states_without_that_kind() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.finish_quest(2010001);
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 2);
        assert_eq!(
            recheck(&mut harness.world, player, CondKind::PlayerLevel),
            ids(&[30])
        );
        assert!(!is_open(&harness, 31));
        assert_eq!(
            recheck_all(&mut harness.world, player),
            ids(&[3, 5, 6, 10, 11, 31, 54])
        );
    }

    #[test]
    fn a_reputation_cond_passes_its_level_in_param2_to_the_evaluator() {
        fn city_one_at_level_two(_: &World, _: Entity, params: [u32; 2]) -> bool {
            params == [1, 2]
        }

        let mut harness = Harness::spawned();
        let player = harness.player;
        let kind = CondKind::CityReputationLevel;
        cond::register_cond(&mut harness.world, kind, city_one_at_level_two);
        assert_eq!(recheck(&mut harness.world, player, kind), ids(&[1404]));
    }

    fn update_notifies(harness: &mut Harness) -> Vec<BTreeMap<u32, u32>> {
        harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::OpenStateUpdateNotify)
            .map(|packet| {
                OpenStateUpdateNotify::try_from(packet)
                    .unwrap()
                    .open_state_map
            })
            .collect()
    }

    #[test]
    fn set_sends_a_one_entry_change_notify() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.sent();
        set(&mut harness.world, player, OpenStateId(30), 1);
        harness.settle();
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::OpenStateChangeNotify]);
        let notify = OpenStateChangeNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(notify.open_state_map, BTreeMap::from([(30, 1)]));

        set(&mut harness.world, player, OpenStateId(30), 1);
        harness.settle();
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn closing_an_unset_default_state_sends_the_close_and_stores_it() {
        let mut harness = Harness::spawned();
        harness.login();
        harness.sent();
        let player = harness.player;
        let quest_remind = OpenStateId(7);

        set(&mut harness.world, player, quest_remind, 0);
        harness.settle();
        let closed = change_notifies(&mut harness);
        set(&mut harness.world, player, quest_remind, 0);
        harness.settle();

        let states = harness.world.get::<OpenStates>(player).unwrap();
        assert_eq!(closed, [BTreeMap::from([(7, 0)])]);
        assert!(states.is_set(quest_remind) && !states.is_set(OpenStateId(1)));
        assert_eq!(states.0.get(&quest_remind), Some(&0));
        assert!(change_notifies(&mut harness).is_empty());
    }

    #[test]
    fn set_many_sends_one_update_notify_of_every_stored_state() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set(&mut harness.world, player, OpenStateId(1), 1);
        harness.settle();
        harness.sent();
        let logged = harness.events().len();

        let states = [(1, 1), (30, 1), (31, 2)].map(|(id, value)| (OpenStateId(id), value));
        set_many(&mut harness.world, player, states);
        harness.settle();

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::OpenStateUpdateNotify]);
        let update = OpenStateUpdateNotify::try_from(sent[0].clone()).unwrap();
        let stored: BTreeMap<_, _> = harness
            .world
            .get::<OpenStates>(player)
            .unwrap()
            .iter()
            .map(|(id, value)| (id.0, value))
            .collect();
        assert_eq!(update.open_state_map, stored);
        assert_eq!(update.open_state_map.get(&1), Some(&1));
        assert_eq!(update.open_state_map.get(&30), Some(&1));
        assert_eq!(update.open_state_map.get(&31), Some(&2));
        assert!(is_open(&harness, 30) && is_open(&harness, 31));

        let opened = |id, value| PlayerEventKind::OpenStateChanged { id: OpenStateId(id), value };
        assert_eq!(
            harness.events()[logged..],
            [opened(30, 1), opened(31, 2)],
            "only the changed states fire"
        );

        set_many(&mut harness.world, player, states);
        harness.settle();
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert_eq!(
            kinds,
            [MessageKind::OpenStateUpdateNotify],
            "a repeat still resyncs"
        );
        assert_eq!(
            harness.events().len(),
            logged + 2,
            "a repeat changes nothing"
        );
    }

    #[test]
    fn reset_reopens_a_fresh_login_s_states_keeps_client_opened_ones_and_stores_closes_at_0() {
        let mut harness = Harness::spawned();
        harness.login();
        let player = harness.player;
        let fresh = harness.world.get::<OpenStates>(player).unwrap().clone();
        let data = harness.world.resource::<GameData>().0.clone();
        let rows = data.avatar().open_states.iter();
        let all = rows.clone().map(|row| (OpenStateId(row.id), 1));
        set_many(&mut harness.world, player, all);
        harness.settle();
        harness.sent();
        let logged = harness.events().len();

        let open = reset(&mut harness.world, player);
        harness.settle();

        let mut expected = fresh.0.clone();
        let client_opened = rows.clone().filter(|row| row.allow_client_open);
        expected.extend(client_opened.map(|row| (OpenStateId(row.id), 1)));
        let open_count = expected.len();
        for row in rows {
            expected.entry(OpenStateId(row.id)).or_insert(0);
        }

        assert_eq!(harness.world.get::<OpenStates>(player).unwrap().0, expected);
        assert_eq!(open, open_count);
        assert!(is_open(&harness, 1));
        assert!(!is_open(&harness, 31));
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::OpenStateUpdateNotify]);
        let update = OpenStateUpdateNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(update.open_state_map.get(&31), Some(&0));
        assert_eq!(update.open_state_map.get(&1), Some(&1));
        assert_eq!(update.open_state_map.get(&3), Some(&1));
        let closed = PlayerEventKind::OpenStateChanged { id: OpenStateId(31), value: 0 };
        assert!(harness.events()[logged..].contains(&closed));
    }

    #[test]
    fn set_many_compares_against_the_value_before_the_call() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.sent();
        let logged = harness.events().len();

        let states = [(30, 1), (30, 0), (31, 1), (31, 2)].map(|(id, v)| (OpenStateId(id), v));
        set_many(&mut harness.world, player, states);
        harness.settle();

        let updates = update_notifies(&mut harness);
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].get(&31), Some(&2));
        assert!(!is_open(&harness, 30));
        let changes: Vec<_> = harness.events()[logged..]
            .iter()
            .filter(|event| matches!(event, PlayerEventKind::OpenStateChanged { .. }))
            .cloned()
            .collect();
        let changed = PlayerEventKind::OpenStateChanged { id: OpenStateId(31), value: 2 };
        assert_eq!(changes, [changed]);
    }

    #[test]
    fn a_missing_row_reads_open() {
        let harness = Harness::spawned();
        assert!(is_open(&harness, 404));
    }

    #[test]
    fn set_open_state_req_refuses_a_row_without_allow_client_open() {
        let mut harness = Harness::spawned();
        let refused = client_set(&mut harness, 30, 1);
        assert_eq!(refused.retcode, Retcode::FAIL.0);
        assert!(!is_open(&harness, 30));
        assert_eq!(client_set(&mut harness, 404, 1).retcode, Retcode::FAIL.0);

        let accepted = client_set(&mut harness, 1, 2);
        assert_eq!((accepted.retcode, accepted.key, accepted.value), (0, 1, 2));
        assert_eq!(
            harness
                .world
                .get::<OpenStates>(harness.player)
                .unwrap()
                .get(OpenStateId(1)),
            2
        );
        assert_eq!(client_set(&mut harness, 9001, 1).retcode, 0);
    }

    #[test]
    fn strict_client_open_needs_the_conds_and_a_value_of_zero_or_one() {
        let mut harness = Harness::spawned();
        harness
            .world
            .insert_resource(OpenStateRules { strict_client_open: true });
        let not_open = Retcode::OPEN_STATE_NOT_OPEN.0;
        assert_eq!(client_set(&mut harness, 9001, 1).retcode, not_open);
        assert_eq!(client_set(&mut harness, 1, 2).retcode, not_open);
        assert_eq!(client_set(&mut harness, 1, 1).retcode, 0);
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 2);
        assert_eq!(client_set(&mut harness, 9001, 1).retcode, 0);
    }
}
