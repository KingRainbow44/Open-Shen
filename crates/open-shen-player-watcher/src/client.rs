//! What the client sees of watchers and what it reports back.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, trial};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::ClientCode;
use open_shen_proto::game::{
    WatcherAllDataNotify, WatcherChangeNotify, WatcherEventNotify, WatcherEventTypeNotify,
};
use open_shen_resources::{ResourcePack, WatcherTriggerType};
use open_shen_types::{AbilityHash, AvatarId};
use tracing::debug;

use crate::api::{Step, apply, is_announced};
use crate::state::{WatcherConfig, WatcherId, Watchers};
use crate::table::{TriggerMode, handler};

pub(crate) const CLIENT_VERSION: &str = "v72";
pub(crate) const TRIGGER_FAMILY: &str = "watcher_trigger_type";

/// An ability group a live watcher grants, and the feature tag an avatar needs for it.
struct CombatGrant {
    group: Box<str>,
    feature_tag: Option<u32>,
}

/// Official `onWatcherEventNotify`: trusted, as 3.4 trusted it; server watchers ignore it.
pub(crate) fn on_event_notify(world: &mut World, ctx: &HandlerCtx, notify: WatcherEventNotify) {
    let ids = client_watchers(world, ctx.player, |id, _| id.id == notify.watcher_id);
    if ids.is_empty() {
        debug!(
            "watcher {} does not exist or is a server trigger",
            notify.watcher_id
        );
        return;
    }
    for id in ids {
        apply(world, ctx.player, id, Step::Add(notify.add_progress));
    }
}

/// Official `onWatcherEventTypeNotify`: each client watcher of the type whose params match.
pub(crate) fn on_event_type_notify(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: WatcherEventTypeNotify,
) {
    let codes = open_shen_proto::client_codes(CLIENT_VERSION);
    let Some(kind) = trigger_of(notify.watcher_trigger_type, codes) else {
        debug!(
            "watcher trigger type {} is neither a 3.4 nor a recovered code",
            notify.watcher_trigger_type
        );
        return;
    };

    let ids = client_watchers(world, ctx.player, |_, config| {
        config.trigger.known() == Some(kind)
            && filled_params(config).as_deref() == Some(notify.param_list.as_slice())
    });
    if ids.is_empty() {
        debug!(
            "no client watcher of type {kind:?} has params {:?}",
            notify.param_list
        );
        return;
    }
    for id in ids {
        apply(world, ctx.player, id, Step::Add(notify.add_progress));
    }
}

/// The 3.4 code's type, else the post-3.4 type a recovered 7.2 client code names.
fn trigger_of(code: u32, codes: &[ClientCode]) -> Option<WatcherTriggerType> {
    if let Some(kind) = WatcherTriggerType::from_code(code) {
        return Some(kind);
    }
    let mut recovered = codes.iter();
    let named = recovered.find(|known| known.family == TRIGGER_FAMILY && known.code == code)?;

    WatcherTriggerType::from_excel_name(named.name)
}

/// The non-empty params as numbers in slot order; `None` when one is not a number.
fn filled_params(config: &WatcherConfig) -> Option<Vec<u32>> {
    let filled = config
        .params
        .iter()
        .filter(|param| !param.trim().is_empty());
    filled.map(|param| param.trim().parse().ok()).collect()
}

fn client_watchers(
    world: &World,
    player: Entity,
    wanted: impl Fn(&WatcherId, &WatcherConfig) -> bool,
) -> Vec<WatcherId> {
    let Some(watchers) = world.get::<Watchers>(player) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for (id, state) in &watchers.active {
        let client = state
            .config
            .trigger
            .known()
            .and_then(handler)
            .is_some_and(|entry| matches!(entry.mode, TriggerMode::Client));
        if client && wanted(id, &state.config) {
            ids.push(*id);
        }
    }
    ids
}

/// While on the player, a grant refresh only marks the grants stale.
#[derive(Component, Default)]
pub(crate) struct GrantsHeld {
    stale: bool,
}

/// Runs `body` with the grant refreshes held, then refreshes once if any was asked for.
pub(crate) fn holding_grants(world: &mut World, player: Entity, body: impl FnOnce(&mut World)) {
    // An outer hold refreshes when it ends; a fresh `GrantsHeld` would drop its stale mark.
    if world.get::<GrantsHeld>(player).is_some() {
        body(world);
        return;
    }

    world.entity_mut(player).insert(GrantsHeld::default());
    body(world);
    let held = world.entity_mut(player).take::<GrantsHeld>();
    if held.is_some_and(|held| held.stale) {
        refresh_ability_groups(world, player);
    }
}

/// Official `processAbilityGroupOnAddWatcher` and `OnDelWatcher`, redone from the live watchers.
pub(crate) fn refresh_ability_groups(world: &mut World, player: Entity) {
    if let Some(mut held) = world.get_mut::<GrantsHeld>(player) {
        held.stale = true;
        return;
    }
    let grants = combat_grants(world, player);
    let data = world.resource::<GameData>().0.clone();
    let mut avatars: Vec<Entity> = avatar::ids(world, player)
        .into_iter()
        .filter_map(|avatar_id| avatar::by_id(world, player, avatar_id))
        .collect();
    avatars.extend(
        trial::trial_avatars(world, player)
            .into_iter()
            .map(|(_, avatar)| avatar),
    );

    for avatar in avatars {
        let avatar_id = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id);
        let abilities = granted_to(&data, avatar_id, &grants);
        let mut entity = world.entity_mut(avatar);
        let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
        GrantedAbilities::set(&mut granted, AbilitySource::Watcher, abilities);
    }
}

/// A new avatar joins the grants the live watchers hold.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let obtained = matches!(event.kind, PlayerEventKind::AvatarObtained { .. });
    if obtained && !combat_grants(world, event.player).is_empty() {
        refresh_ability_groups(world, event.player);
    }
}

/// 7.2 rows: `["LevelAbility_X:Watcher_Y", group, feature tag]`; no group grants nothing.
fn combat_grants(world: &World, player: Entity) -> Vec<CombatGrant> {
    let Some(watchers) = world.get::<Watchers>(player) else {
        return Vec::new();
    };

    let mut grants = Vec::new();
    for state in watchers.active.values() {
        let config = &state.config;
        let combat = config.trigger.known() == Some(WatcherTriggerType::CombatConfigCommon);
        if !combat || config.params[1].is_empty() {
            continue;
        }
        grants.push(CombatGrant {
            group: config.params[1].clone(),
            feature_tag: config.param(2).filter(|&tag| tag != 0),
        });
    }

    grants
}

/// Each group's target abilities once, in grant order; official skips a group the pack lacks.
fn granted_to(
    data: &ResourcePack,
    avatar_id: Option<AvatarId>,
    grants: &[CombatGrant],
) -> Vec<AbilityHash> {
    let mut abilities = Vec::new();
    for grant in grants {
        if let Some(tag) = grant.feature_tag
            && !has_feature_tag(data, avatar_id, tag)
        {
            continue;
        }
        let Some(group) = data.avatar().ability_groups.get(&grant.group) else {
            debug!("watcher ability group {} is not in the pack", grant.group);
            continue;
        };
        for ability in &group.target_abilities {
            let hash = AbilityHash::of(&ability.ability_name);
            if !abilities.contains(&hash) {
                abilities.push(hash);
            }
        }
    }

    abilities
}

fn has_feature_tag(data: &ResourcePack, avatar_id: Option<AvatarId>, tag: u32) -> bool {
    let Some(row) = avatar_id.and_then(|avatar_id| data.avatar().avatars.get(avatar_id)) else {
        return false;
    };
    data.ability()
        .feature_tags
        .tags(row.feature_tag_group_id)
        .contains(&tag)
}

pub(crate) fn announce_added(world: &mut World, player: Entity, id: WatcherId) {
    announce(world, player, &[id.id]);
}

pub(crate) fn announce_removed(world: &mut World, player: Entity, id: WatcherId) {
    announce(world, player, &[id.id]);
}

/// Official `notifyWatcherChange`: an id still live under any kind is new, else removed.
pub(crate) fn announce(world: &mut World, player: Entity, raw: &[u32]) {
    if raw.is_empty() || !is_announced(world, player) {
        return;
    }
    let live = live_ids(world, player);
    let mut notify = WatcherChangeNotify::default();
    for &id in raw {
        if live.contains(&id) {
            notify.new_watcher_list.push(id);
        } else {
            notify.removed_watcher_list.push(id);
        }
    }
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `notifyAllData` lists every live watcher, server ones too.
pub(crate) fn all_data(world: &World, player: Entity) -> WatcherAllDataNotify {
    WatcherAllDataNotify {
        watcher_list: live_ids(world, player).into_iter().collect(),
        ..Default::default()
    }
}

fn live_ids(world: &World, player: Entity) -> BTreeSet<u32> {
    world
        .get::<Watchers>(player)
        .map(|watchers| watchers.active.keys().map(|id| id.id).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::WatcherChangeNotify;

    use super::*;
    use crate::state::WatcherKind;
    use crate::testing::{
        ABILITY_GROUP, BOW_ABILITY_GROUP, BOW_LISTENER, BOW_TAG, BOWMAN, Harness, LISTENER,
        SWORDSMAN, config,
    };

    const COMBAT: WatcherId = WatcherId::new(WatcherKind::Achievement, 82003);

    fn combat(group: &str, feature_tag: &str) -> crate::WatcherConfig {
        config(
            WatcherTriggerType::CombatConfigCommon,
            ["LevelAbility_Test:Watcher_Test", group, feature_tag, "", ""],
            1,
        )
    }

    fn granted(harness: &Harness, avatar_id: AvatarId) -> BTreeSet<AbilityHash> {
        granted_in(&harness.world, harness.player, avatar_id)
    }

    fn granted_in(world: &World, player: Entity, avatar_id: AvatarId) -> BTreeSet<AbilityHash> {
        let avatar = avatar::by_id(world, player, avatar_id).unwrap();
        world
            .get::<GrantedAbilities>(avatar)
            .map(|granted| granted.all().collect())
            .unwrap_or_default()
    }

    fn just(ability: &str) -> BTreeSet<AbilityHash> {
        BTreeSet::from([AbilityHash::of(ability)])
    }

    #[test]
    fn a_combat_watcher_grants_its_ability_group_while_live() {
        let mut harness = Harness::new();
        harness.obtain_avatar(SWORDSMAN);

        harness.add(COMBAT, &combat(ABILITY_GROUP, ""));
        harness.obtain_avatar(BOWMAN);

        assert_eq!(granted(&harness, SWORDSMAN), just(LISTENER));
        assert_eq!(granted(&harness, BOWMAN), just(LISTENER));

        harness.run(|world, player| crate::api::remove(world, player, COMBAT));

        assert!(granted(&harness, SWORDSMAN).is_empty());
        assert!(granted(&harness, BOWMAN).is_empty());
    }

    #[test]
    fn deleting_a_combat_watcher_takes_its_grant_back() {
        let mut harness = Harness::new();
        harness.obtain_avatar(SWORDSMAN);
        harness.add(COMBAT, &combat(ABILITY_GROUP, ""));

        harness.run(|world, player| crate::api::delete(world, player, COMBAT));

        assert!(granted(&harness, SWORDSMAN).is_empty());
    }

    #[test]
    fn a_feature_tag_limits_the_grant_to_avatars_holding_it() {
        let mut harness = Harness::new();
        harness.obtain_avatar(SWORDSMAN);
        harness.obtain_avatar(BOWMAN);

        harness.add(COMBAT, &combat(BOW_ABILITY_GROUP, &BOW_TAG.to_string()));

        assert!(granted(&harness, SWORDSMAN).is_empty());
        assert_eq!(granted(&harness, BOWMAN), just(BOW_LISTENER));
    }

    #[test]
    fn a_held_refresh_grants_the_group_once_the_hold_ends() {
        let mut harness = Harness::new();
        harness.obtain_avatar(SWORDSMAN);

        harness.run(|world, player| {
            holding_grants(world, player, |world| {
                crate::api::add(world, player, COMBAT, &combat(ABILITY_GROUP, ""));
                assert!(granted_in(world, player, SWORDSMAN).is_empty());
            });
        });

        assert_eq!(granted(&harness, SWORDSMAN), just(LISTENER));
        assert!(harness.world.get::<GrantsHeld>(harness.player).is_none());
    }

    #[test]
    fn a_batch_add_grants_every_combat_group_it_adds() {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);
        let bow = WatcherId::new(WatcherKind::Achievement, 82004);
        let watchers = [
            (COMBAT, combat(ABILITY_GROUP, "")),
            (bow, combat(BOW_ABILITY_GROUP, &BOW_TAG.to_string())),
        ];

        harness.run(|world, player| crate::api::add_all(world, player, watchers));

        let both = BTreeSet::from([AbilityHash::of(LISTENER), AbilityHash::of(BOW_LISTENER)]);
        assert_eq!(granted(&harness, BOWMAN), both);
        assert!(harness.world.get::<GrantsHeld>(harness.player).is_none());
    }

    #[test]
    fn a_batch_add_inside_a_hold_leaves_the_refresh_to_the_hold() {
        let mut harness = Harness::new();
        harness.obtain_avatar(SWORDSMAN);

        harness.run(|world, player| {
            holding_grants(world, player, |world| {
                let watchers = [(COMBAT, combat(ABILITY_GROUP, ""))];
                crate::api::add_all(world, player, watchers);
                assert!(granted_in(world, player, SWORDSMAN).is_empty());
            });
        });

        assert_eq!(granted(&harness, SWORDSMAN), just(LISTENER));
    }

    #[test]
    fn a_hold_without_a_combat_change_leaves_the_avatars_untouched() {
        let mut harness = Harness::new();
        harness.obtain_avatar(SWORDSMAN);
        let avatar = harness.avatar(SWORDSMAN);
        let grants =
            |harness: &Harness| format!("{:?}", harness.world.get::<GrantedAbilities>(avatar));
        let before = grants(&harness);

        harness.run(|world, player| holding_grants(world, player, |_| {}));

        assert_eq!(grants(&harness), before);
    }

    #[test]
    fn an_empty_group_param_grants_nothing() {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);

        harness.add(COMBAT, &combat("", ""));
        harness.add(
            WatcherId::new(WatcherKind::Achievement, 82004),
            &combat("Watcher_Group_The_Pack_Lacks", ""),
        );

        assert!(granted(&harness, BOWMAN).is_empty());
    }

    const TUTORIAL: WatcherId = WatcherId::new(WatcherKind::Achievement, 1);
    const SERVER: WatcherId = WatcherId::new(WatcherKind::Activity, 1);

    fn tutorial() -> crate::WatcherConfig {
        config(
            WatcherTriggerType::NewMonster,
            ["21010101", "", "", "", ""],
            1,
        )
    }

    fn report(harness: &mut Harness, raw: u32, add_progress: u32) {
        let notify = WatcherEventNotify {
            watcher_id: raw,
            add_progress,
            ..Default::default()
        };
        let ctx = harness.ctx();
        harness.run(|world, _| on_event_notify(world, &ctx, notify));
    }

    #[test]
    fn a_server_watcher_ignores_client_progress() {
        let mut harness = Harness::new();
        let server = config(
            WatcherTriggerType::ObtainMaterialNum,
            ["900001", "", "", "", ""],
            5,
        );
        harness.add(SERVER, &server);

        report(&mut harness, SERVER.id, 3);

        assert_eq!(harness.progress(SERVER).unwrap().cur, 0);
    }

    #[test]
    fn a_client_report_steps_the_client_watcher_whatever_its_kind() {
        let mut harness = Harness::new();
        harness.add(TUTORIAL, &tutorial());

        report(&mut harness, TUTORIAL.id, 1);

        assert_eq!(harness.progress(TUTORIAL).unwrap().cur, 1);
    }

    #[test]
    fn changes_wait_for_the_login_burst_then_are_sent() {
        let mut harness = Harness::new();
        harness.add(TUTORIAL, &tutorial());
        assert!(harness.sent().is_empty());

        harness.login();
        harness.sent();
        let other = WatcherId::new(WatcherKind::Achievement, 2);
        harness.add(other, &tutorial());

        let change: WatcherChangeNotify = harness.only_sent();
        assert_eq!(change.new_watcher_list, [2]);
    }

    #[test]
    fn the_login_burst_lists_every_live_watcher_once() {
        let mut harness = Harness::new();
        harness.add(TUTORIAL, &tutorial());
        harness.add(
            SERVER,
            &config(
                WatcherTriggerType::ObtainMaterialNum,
                ["900001", "", "", "", ""],
                5,
            ),
        );

        harness.login();

        let all: Vec<WatcherAllDataNotify> = crate::testing::of(&harness.sent());
        let ones = all[0].watcher_list.iter().filter(|&&id| id == 1).count();
        assert_eq!(ones, 1);
    }

    const WIND_CRYSTAL: WatcherId = WatcherId::new(WatcherKind::Global, 8001);
    const INPUT_DEVICE: WatcherId = WatcherId::new(WatcherKind::Global, 3010);

    fn report_type(harness: &mut Harness, kind: WatcherTriggerType, param_list: Vec<u32>) {
        let code = kind.code().expect("a 3.4 trigger type");
        report_code(harness, code, param_list);
    }

    fn report_code(harness: &mut Harness, code: u32, param_list: Vec<u32>) {
        let notify = WatcherEventTypeNotify {
            watcher_trigger_type: code,
            param_list,
            add_progress: 1,
            ..Default::default()
        };
        let ctx = harness.ctx();
        harness.run(|world, _| on_event_type_notify(world, &ctx, notify));
    }

    #[test]
    fn a_recovered_code_names_its_post_3_4_type() {
        let shop = ClientCode {
            family: TRIGGER_FAMILY,
            name: "TRIGGER_ROLE_COMBAT_OPEN_SHOP",
            code: 4711,
        };

        let device = Some(WatcherTriggerType::ChangeInputDeviceType);
        assert_eq!(trigger_of(9, &[]), device);
        assert_eq!(trigger_of(4711, &[]), None);
        assert_eq!(
            trigger_of(4711, &[shop]),
            Some(WatcherTriggerType::RoleCombatOpenShop)
        );
    }

    #[test]
    fn a_type_report_by_its_7_2_code_steps_a_recovered_client_watcher() {
        let mut harness = Harness::new();
        let theater_shop = WatcherId::new(WatcherKind::Global, 10223);
        let shop = config(
            WatcherTriggerType::RoleCombatOpenShop,
            ["", "", "", "", ""],
            2,
        );
        harness.add(theater_shop, &shop);

        report_code(&mut harness, 4711, Vec::new());

        assert_eq!(harness.progress(theater_shop).unwrap().cur, 1);
    }

    #[test]
    fn a_type_report_with_no_params_finishes_a_watcher_with_empty_params() {
        let mut harness = Harness::new();
        let wind_crystal = config(WatcherTriggerType::WindCrystal, ["", "", "", "", ""], 1);
        harness.login();
        harness.add(WIND_CRYSTAL, &wind_crystal);
        harness.sent();

        report_type(&mut harness, WatcherTriggerType::WindCrystal, Vec::new());

        let changes: Vec<WatcherChangeNotify> = crate::testing::of(&harness.sent());
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].removed_watcher_list, [WIND_CRYSTAL.id]);
        assert!(harness.progress(WIND_CRYSTAL).is_none());
    }

    #[test]
    fn a_type_report_steps_only_watchers_whose_filled_params_match_its_list() {
        let mut harness = Harness::new();
        let device = config(
            WatcherTriggerType::ChangeInputDeviceType,
            ["2", "", "", "", ""],
            2,
        );
        harness.add(INPUT_DEVICE, &device);

        report_type(
            &mut harness,
            WatcherTriggerType::ChangeInputDeviceType,
            vec![1],
        );
        report_type(
            &mut harness,
            WatcherTriggerType::ChangeInputDeviceType,
            Vec::new(),
        );
        assert_eq!(harness.progress(INPUT_DEVICE).unwrap().cur, 0);

        report_type(
            &mut harness,
            WatcherTriggerType::ChangeInputDeviceType,
            vec![2],
        );
        assert_eq!(harness.progress(INPUT_DEVICE).unwrap().cur, 1);
    }

    #[test]
    fn a_type_report_leaves_other_types_and_server_watchers_alone() {
        let mut harness = Harness::new();
        let wind_crystal = config(WatcherTriggerType::WindCrystal, ["", "", "", "", ""], 2);
        let server = config(
            WatcherTriggerType::ObtainMaterialNum,
            ["900001", "", "", "", ""],
            5,
        );
        harness.add(WIND_CRYSTAL, &wind_crystal);
        harness.add(SERVER, &server);

        report_type(&mut harness, WatcherTriggerType::EnterAirflow, Vec::new());
        report_type(
            &mut harness,
            WatcherTriggerType::ObtainMaterialNum,
            vec![900_001],
        );

        assert_eq!(harness.progress(WIND_CRYSTAL).unwrap().cur, 0);
        assert_eq!(harness.progress(SERVER).unwrap().cur, 0);
    }
}
