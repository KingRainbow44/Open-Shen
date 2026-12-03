//! Official `CoinCollectGallery`: skill choices, the coin count and time, and its settle.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{SceneGalleryCoinCollectInfo, SceneGalleryInfo, scene_gallery_info};
use open_shen_types::{Retcode, Uid};
use open_shen_world_ability::{
    GroupTarget, attach_ability_groups, detach_ability_groups, with_group_source,
};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::scene::scene_entity;
use tracing::debug;

use crate::gallery::ability::GroupChange;
use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::{Gallery, SettleDetail, StopReason, mark_info, recipients, running_with};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::CoinCollect,
    init,
    can_start: None,
    on_start: Some(on_start),
    on_stop: Some(on_stop),
    on_player_enter: Some(on_player_enter),
    fill_info: Some(fill_info),
    settle_detail: Some(settle_detail),
    update_score: Some(update_score),
    on_avatar_died: None,
};

const COIN_KEY: &str = "coin_collect_num";
const LAST_COLLECT_KEY: &str = "last_collect_coin_left_time";

/// Official `uid_2_choose_skill_no_map_`: each player's choice at the start or a first entry.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CoinCollectSkills(pub BTreeMap<Uid, u32>);

/// Official `getChooseSkillNoByLevelId` of the player's opening activity; set by the game.
#[derive(Resource, Clone, Copy)]
pub struct CoinCollectChoice(pub fn(&World, Uid, u32) -> Option<u32>);

impl Default for CoinCollectChoice {
    fn default() -> Self {
        Self(|_, _, _| None)
    }
}

/// Official `coin_total_num_`, `coin_collect_num_` and `last_collect_coin_cost_time_`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct CoinCollect {
    /// 0 when no level names the gallery.
    pub level_id: u32,
    pub coin_total: u32,
    pub coin_collect: u32,
    /// Seconds, as the script sends it.
    pub last_collect_s: f32,
}

/// Official `CoinCollectGalleryFinishEvent` minus the skill map only the unbuilt best reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoinCollectResult {
    pub level_id: u32,
    pub coin_num: u32,
    pub time_ms: u32,
    pub coin_total: u32,
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world
        .entity_mut(gallery)
        .insert((CoinCollectSkills::default(), CoinCollect::default()));
    Ok(())
}

/// Official `onStart`: the level naming the gallery, its coin count, then each player's skill.
fn on_start(world: &mut World, gallery: Entity) {
    let Some(id) = world.get::<Gallery>(gallery).map(|held| held.id) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let levels = &data.activity().coin_collect_levels;
    let Some(level) = levels.iter().find(|level| level.gallery_id == id.0) else {
        return;
    };

    if let Some(mut coins) = world.get_mut::<CoinCollect>(gallery) {
        coins.level_id = level.id;
        coins.coin_total = level.total_balloons_num;
    }

    let players = recipients(world, gallery);
    for &uid in &players {
        choose_skill(world, gallery, uid);
    }
    for uid in players {
        change_skill_groups(world, gallery, uid, GroupChange::Attach);
    }
}

/// Official `onPlayerEnter`: only a first entry chooses, so a leaver's return gets nothing back.
fn on_player_enter(world: &mut World, gallery: Entity, uid: Uid) {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return;
    };
    let started = world
        .get::<CoinCollect>(gallery)
        .is_some_and(|coins| coins.level_id != 0);
    let chosen = world
        .get::<CoinCollectSkills>(gallery)
        .is_some_and(|skills| skills.0.contains_key(&uid));
    if !started || chosen || !held.players.contains(&uid) {
        return;
    }

    choose_skill(world, gallery, uid);
    change_skill_groups(world, gallery, uid, GroupChange::Attach);
}

/// Official `delCoinCollectAbilityGroupToAllPlayer`, plus a leaver whose `LeftScene` is queued.
fn on_stop(world: &mut World, gallery: Entity, _: StopReason) {
    let (Some(held), Some(skills)) = (
        world.get::<Gallery>(gallery),
        world.get::<CoinCollectSkills>(gallery),
    ) else {
        return;
    };
    let index = world.resource::<PlayerIndex>();
    let in_scene_or_between: Vec<Uid> = skills
        .0
        .keys()
        .copied()
        .filter(|uid| {
            let presence = index
                .get(*uid)
                .and_then(|player| world.get::<ScenePresence>(player));
            presence.is_none_or(|presence| presence.scene == held.scene)
        })
        .collect();

    for uid in in_scene_or_between {
        change_skill_groups(world, gallery, uid, GroupChange::Detach);
    }
}

/// Official `onPlayerLeaveScene`: the leaver's skill groups come off.
pub(crate) fn on_left_scene(world: &mut World, event: &LeftScene) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    for gallery in running_with(world, scene, event.uid) {
        if world.get::<CoinCollect>(gallery).is_some() {
            change_skill_groups(world, gallery, event.uid, GroupChange::Detach);
        }
    }
}

/// Official `onStart`'s per-player choice: none without an opening activity.
fn choose_skill(world: &mut World, gallery: Entity, uid: Uid) {
    let Some(level_id) = world
        .get::<CoinCollect>(gallery)
        .map(|coins| coins.level_id)
    else {
        return;
    };
    let choice = world.resource::<CoinCollectChoice>().0;
    let Some(skill_no) = choice(world, uid, level_id) else {
        return;
    };

    if let Some(mut skills) = world.get_mut::<CoinCollectSkills>(gallery) {
        skills.0.insert(uid, skill_no);
    }
}

/// Official `addCoinCollectAbilityGroupToPlayer` and its `del` twin, the skill row's groups.
fn change_skill_groups(world: &mut World, gallery: Entity, uid: Uid, change: GroupChange) {
    let skills = world.get::<CoinCollectSkills>(gallery);
    let Some(skill_no) = skills.and_then(|skills| skills.0.get(&uid).copied()) else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().coin_collect_skills.get(skill_no) else {
        debug!("coin collect skill {skill_no} of {uid:?} has no row, no groups changed");
        return;
    };

    let held = world.get::<Gallery>(gallery);
    let source = held.map(|held| held.control_group).unwrap_or_default();

    let names = row.ability_name.iter().map(String::as_str);
    match change {
        GroupChange::Attach => with_group_source(world, player, source, |world| {
            attach_ability_groups(world, player, GroupTarget::Avatars, names)
        }),
        GroupChange::Detach => detach_ability_groups(world, player, GroupTarget::Avatars, names),
    };
}

/// Official `updatePlayerScore`: both keys or neither, then the info notify either way.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let coins = update
        .numbers
        .get(COIN_KEY)
        .and_then(|coins| u32::try_from(*coins).ok());
    let last_collect_s = update.floats.get(LAST_COLLECT_KEY).copied();
    if let (Some(coins), Some(last_collect_s)) = (coins, last_collect_s)
        && let Some(mut held) = world.get_mut::<CoinCollect>(gallery)
    {
        held.coin_collect = coins;
        held.last_collect_s = last_collect_s as f32;
    }
    mark_info(world, gallery);

    Ok(())
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(coins) = world.get::<CoinCollect>(gallery) else {
        return;
    };
    let coin_collect_info = SceneGalleryCoinCollectInfo {
        coin_collect_num: coins.coin_collect,
        coin_total_num: coins.coin_total,
        ..SceneGalleryCoinCollectInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::CoinCollectInfo(coin_collect_info));
}

/// Official `onStop`: the row's duration, cut to the last coin's time on a Lua success.
fn settle_detail(world: &World, gallery: Entity, reason: StopReason) -> SettleDetail {
    let (Some(held), Some(coins)) = (
        world.get::<Gallery>(gallery),
        world.get::<CoinCollect>(gallery),
    ) else {
        return SettleDetail::None;
    };
    let data = &world.resource::<GameData>().0;
    let Some(row) = data.dungeon().galleries.get(held.id.0) else {
        return SettleDetail::None;
    };
    if coins.level_id == 0 {
        return SettleDetail::None;
    }

    let duration_ms = row.duration_secs.saturating_mul(1000);
    let time_ms = match reason {
        StopReason::LuaSuccess => duration_ms.min((1000.0 * coins.last_collect_s) as u32),
        _ => duration_ms,
    };
    SettleDetail::CoinCollect(CoinCollectResult {
        level_id: coins.level_id,
        coin_num: coins.coin_collect,
        time_ms,
        coin_total: coins.coin_total,
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneGalleryInfoNotify;
    use open_shen_types::AbilityHash;
    use open_shen_world_ability::{AbilityGroups, GroupTarget, ability_source_group};

    use super::*;
    use crate::GallerySettled;
    use crate::gallery::{GalleryId, scene_info, start, start_for, stop, update_player_score};
    use crate::testing::*;

    fn picked(coins: i64, last_s: f64) -> ScoreUpdate {
        ScoreUpdate {
            numbers: BTreeMap::from([(COIN_KEY.to_owned(), coins)]),
            floats: BTreeMap::from([
                (COIN_KEY.to_owned(), coins as f64),
                (LAST_COLLECT_KEY.to_owned(), last_s),
            ]),
            uid: Some(OWNER),
            ..ScoreUpdate::default()
        }
    }

    fn started(harness: &mut Harness, id: GalleryId) -> Entity {
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, id).unwrap();
        harness.settle();
        harness.drain();
        gallery
    }

    fn held(harness: &Harness, gallery: Entity) -> CoinCollect {
        *harness.world.get::<CoinCollect>(gallery).unwrap()
    }

    fn settled(harness: &mut Harness, gallery: Entity, reason: StopReason) -> SettleDetail {
        stop(&mut harness.world, gallery, reason, false);
        harness.settle();
        let settled = harness.events::<GallerySettled>();
        settled.last().unwrap().result.detail.clone()
    }

    #[test]
    fn a_started_gallery_takes_its_levels_coin_count() {
        let mut harness = Harness::new();

        let gallery = started(&mut harness, COIN_COLLECT);

        let expected = CoinCollect {
            level_id: 1,
            coin_total: 40,
            ..CoinCollect::default()
        };
        assert_eq!(held(&harness, gallery), expected);
        let info = scene_info(&harness.world, gallery).unwrap().info;
        let coins = SceneGalleryCoinCollectInfo {
            coin_collect_num: 0,
            coin_total_num: 40,
            ..SceneGalleryCoinCollectInfo::default()
        };
        assert_eq!(info, Some(scene_gallery_info::Info::CoinCollectInfo(coins)));
    }

    #[test]
    fn a_score_needs_both_keys_and_tells_the_players_either_way() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, COIN_COLLECT);
        let coins_only = ScoreUpdate {
            floats: BTreeMap::new(),
            ..picked(9, 0.0)
        };

        update_player_score(&mut harness.world, gallery, &picked(3, 12.5)).unwrap();
        update_player_score(&mut harness.world, gallery, &coins_only).unwrap();
        harness.settle();

        let held = held(&harness, gallery);
        assert_eq!((held.coin_collect, held.last_collect_s), (3, 12.5));
        assert_eq!(harness.sent::<SceneGalleryInfoNotify>().len(), 1);
    }

    #[test]
    fn a_lua_success_settles_the_last_coins_time_and_a_time_up_the_whole_duration() {
        let settle = |reason| {
            let mut harness = Harness::new();
            let gallery = started(&mut harness, COIN_COLLECT);
            update_player_score(&mut harness.world, gallery, &picked(25, 47.5)).unwrap();
            settled(&mut harness, gallery, reason)
        };

        let success = settle(StopReason::LuaSuccess);
        let time_up = settle(StopReason::TimeUp);

        let result = |time_ms| CoinCollectResult {
            level_id: 1,
            coin_num: 25,
            time_ms,
            coin_total: 40,
        };
        assert_eq!(success, SettleDetail::CoinCollect(result(47_500)));
        assert_eq!(time_up, SettleDetail::CoinCollect(result(120_000)));
    }

    /// The owner chose `COIN_SKILL` for level 1, the guest a skill no row has; others hold none.
    fn choices() -> CoinCollectChoice {
        CoinCollectChoice(|_, uid, level_id| match (uid, level_id) {
            (OWNER, 1) => Some(COIN_SKILL),
            (GUEST, 1) => Some(9),
            _ => None,
        })
    }

    fn skill_groups(harness: &Harness, uid: Uid) -> Vec<String> {
        let groups = harness.world.get::<AbilityGroups>(harness.player(uid));
        let held = groups.map(|groups| groups.held(GroupTarget::Avatars).clone());
        let held = held.unwrap_or_default();
        COIN_SKILL_GROUPS
            .iter()
            .filter(|name| held.contains(**name))
            .map(|name| (*name).to_owned())
            .collect()
    }

    #[test]
    fn each_player_choosing_a_skill_gets_its_groups_at_the_start() {
        let mut harness = Harness::new();
        harness.world.insert_resource(choices());
        harness.add_guest();

        let gallery = started(&mut harness, COIN_COLLECT);

        let skills = harness.world.get::<CoinCollectSkills>(gallery).unwrap();
        assert_eq!(skills.0, BTreeMap::from([(OWNER, COIN_SKILL), (GUEST, 9)]));
        assert_eq!(skill_groups(&harness, OWNER), COIN_SKILL_GROUPS);
        assert!(skill_groups(&harness, GUEST).is_empty());
    }

    #[test]
    fn a_player_without_an_opening_activity_chooses_nothing() {
        let mut harness = Harness::new();

        let gallery = started(&mut harness, COIN_COLLECT);

        let skills = harness.world.get::<CoinCollectSkills>(gallery).unwrap();
        assert!(skills.0.is_empty());
        assert!(skill_groups(&harness, OWNER).is_empty());
    }

    #[test]
    fn the_skill_groups_take_the_galleries_control_group_as_their_abilities_source() {
        let mut harness = Harness::new();
        harness.world.insert_resource(choices());

        started(&mut harness, COIN_COLLECT);

        let player = harness.player(OWNER);
        let avatar = harness.world.get::<ActiveTeam>(player).unwrap().current;
        let ability = AbilityHash::of(&format!("{}_Ability", COIN_SKILL_GROUPS[0]));
        let source = ability_source_group(&harness.world, avatar, ability);
        assert_eq!(source, Some(CONTROL_GROUP));
    }

    fn everyone_chooses_the_skill(harness: &mut Harness) {
        harness
            .world
            .insert_resource(CoinCollectChoice(|_, _, _| Some(COIN_SKILL)));
    }

    #[test]
    fn the_skill_groups_come_off_a_leaver_stay_off_on_its_return_and_end_with_the_stop() {
        let mut harness = Harness::new();
        everyone_chooses_the_skill(&mut harness);
        harness.add_guest();
        let gallery = started(&mut harness, COIN_COLLECT);

        harness.transfer(GUEST, OTHER_SCENE);
        assert!(skill_groups(&harness, GUEST).is_empty());
        assert_eq!(skill_groups(&harness, OWNER), COIN_SKILL_GROUPS);
        harness.transfer(GUEST, BIG_WORLD);
        assert!(skill_groups(&harness, GUEST).is_empty());

        stop(&mut harness.world, gallery, StopReason::TimeUp, false);
        harness.settle();
        assert!(skill_groups(&harness, OWNER).is_empty());
    }

    #[test]
    fn a_player_away_at_the_start_gets_the_skill_groups_on_its_first_entry() {
        let mut harness = Harness::new();
        everyone_chooses_the_skill(&mut harness);
        harness.add_guest();
        harness.transfer(GUEST, OTHER_SCENE);
        harness.load_control_group();
        let scene = harness.scene();
        start_for(&mut harness.world, scene, COIN_COLLECT, vec![OWNER, GUEST]).unwrap();
        harness.settle();
        assert!(skill_groups(&harness, GUEST).is_empty());

        harness.transfer(GUEST, BIG_WORLD);

        assert_eq!(skill_groups(&harness, GUEST), COIN_SKILL_GROUPS);
    }

    #[test]
    fn the_owners_skill_groups_come_off_when_its_leave_stops_the_gallery() {
        let mut harness = Harness::new();
        everyone_chooses_the_skill(&mut harness);
        let gallery = started(&mut harness, COIN_COLLECT);
        assert_eq!(skill_groups(&harness, OWNER), COIN_SKILL_GROUPS);

        harness.transfer(OWNER, OTHER_SCENE);

        assert!(harness.world.get_entity(gallery).is_err());
        assert!(skill_groups(&harness, OWNER).is_empty());
    }

    #[test]
    fn a_stop_before_a_leavers_queued_leave_event_still_takes_its_skill_groups() {
        let mut harness = Harness::new();
        everyone_chooses_the_skill(&mut harness);
        harness.add_guest();
        let gallery = started(&mut harness, COIN_COLLECT);
        let guest = harness.player(GUEST);

        harness.world.entity_mut(guest).remove::<ScenePresence>();
        let left = LeftScene {
            uid: GUEST,
            scene_id: BIG_WORLD,
        };
        emit(&mut harness.world, left);
        stop(&mut harness.world, gallery, StopReason::TimeUp, false);
        harness.settle();

        assert!(skill_groups(&harness, GUEST).is_empty());
    }

    #[test]
    fn a_gallery_no_level_names_settles_nothing() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, LEVELLESS_COIN_COLLECT);

        assert_eq!(held(&harness, gallery), CoinCollect::default());
        assert_eq!(
            settled(&mut harness, gallery, StopReason::LuaSuccess),
            SettleDetail::None
        );
    }
}
