//! Cached facts from the home world, so currency and companions work with the owner outside it.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_proto::game::home_mark_point_furniture_data::Extra;
use open_shen_proto::game::{
    FurnitureCurModuleArrangeCountNotify, GetFurnitureCurModuleArrangeCountReq, HomeBasicInfo,
    HomeComfortInfoNotify, HomeMarkPointNotify, HomeModuleComfortInfo, Uint32Pair,
};
use open_shen_protobuf::Message;
use open_shen_types::{AvatarId, ItemId, SceneId};
use tracing::warn;

use crate::unlock::HomeModuleId;
use crate::{companion, resource, watchers};

/// Official `HomeSnapshotBin` and the arranged suites, written only by the calls below.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeSnapshot {
    pub cur_module: Option<HomeModuleId>,
    /// Every realm's comfort; the jar reads the best, as official `getMaxModuleComfortValue`.
    pub comfort: BTreeMap<HomeModuleId, u32>,
    /// 0 until 052's first `HomeLevelChanged`; read through `level`.
    pub trust_level: u32,
    /// Companions placed anywhere in the current realm.
    pub deployed: Vec<AvatarId>,
    /// The current realm's suites that may hold a companion, by scene: suite id and guid.
    pub suites: BTreeMap<SceneId, Vec<(u32, u32)>>,
    /// The current realm's placed furniture by item, as official `furniture_arrange_count_list`.
    pub furniture_counts: BTreeMap<ItemId, u32>,
    /// 0 until 052's first `HomeLevelChanged`.
    pub exp: u64,
    /// The current realm's room, as official `HomeModuleSnapshotBin.cur_room_scene_id`.
    pub room_scene: SceneId,
    /// The current realm's exterior blocks in block order.
    pub block_comfort: Vec<u32>,
    pub room_comfort: u32,
    /// Every suite id a save ever held, as official `arrangement_furniture_suite_id_set`.
    pub arranged_suites: BTreeSet<u32>,
    /// The encoded `HomeMarkPointNotify` of the owner's last leave, as official `toSnapshotBin`.
    pub mark_points: Vec<u8>,
}

impl HomeSnapshot {
    pub fn of(world: &World, player: Entity) -> Self {
        world.get::<Self>(player).cloned().unwrap_or_default()
    }

    /// A home starts at trust rank 1.
    pub fn level(&self) -> u32 {
        self.trust_level.max(1)
    }

    pub fn max_comfort(&self) -> u32 {
        self.comfort.values().copied().max().unwrap_or(0)
    }

    /// Official `isFurnitureSuitShowInModule` over the snapshot.
    pub fn shows_suite(&self, suite: u32) -> bool {
        self.suite_guid(suite).is_some()
    }

    /// Official `getSuiteGuidCanSummonAvatar`: the first placed copy of `suite`.
    pub fn suite_guid(&self, suite: u32) -> Option<u32> {
        let mut placed = self.suites.values().flatten();
        placed.find(|(id, _)| *id == suite).map(|&(_, guid)| guid)
    }
}

/// Plain values 032 copies out of 052's `HomeArrangementChanged`; 052's type is never named.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArrangementFacts {
    pub module: HomeModuleId,
    pub scene: SceneId,
    pub deployed: Vec<AvatarId>,
    /// Suite id and guid.
    pub suites: Vec<(u32, u32)>,
    /// Across every scene of the module.
    pub furniture_counts: BTreeMap<ItemId, u32>,
    pub room_scene: SceneId,
    pub block_comfort: Vec<u32>,
    pub room_comfort: u32,
}

fn snapshot_mut(world: &mut World, player: Entity) -> Mut<'_, HomeSnapshot> {
    crate::part_mut(world, player)
}

/// Official `HomeAvatar::updateAvatarsInHome` on the saved layout; another realm drops the suites.
pub fn on_arrangement(world: &mut World, owner: Entity, facts: ArrangementFacts) {
    resource::refresh(world, owner);
    let mut snapshot = snapshot_mut(world, owner);
    if snapshot.cur_module != Some(facts.module) {
        snapshot.suites.clear();
    }
    snapshot.cur_module = Some(facts.module);
    snapshot.deployed = facts.deployed;
    snapshot.suites.insert(facts.scene, facts.suites);
    snapshot.furniture_counts = facts.furniture_counts;
    snapshot.room_scene = facts.room_scene;
    snapshot.block_comfort = facts.block_comfort;
    snapshot.room_comfort = facts.room_comfort;
    notify_arrange_counts(world, owner);
    companion::refresh_rewards(world, owner);
}

/// One arrangement save or realm change, as 032 reports it after 052 applied it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutChange {
    /// Official `onHomeUpdateArrangementInfoReq`: every suite id of the saved scene.
    Arranged { suites: Vec<u32> },
    /// Official `onHomeChangeModuleReq`.
    ModuleChanged,
}

/// Runs behind the change's facts: the suites, the companions shown, then the layout watchers.
pub fn on_layout(world: &mut World, owner: Entity, change: LayoutChange) {
    let LayoutChange::Arranged { suites } = change else {
        return watchers::companions_shown(world, owner);
    };

    snapshot_mut(world, owner).arranged_suites.extend(suites);
    watchers::companions_shown(world, owner);
    watchers::arrangement_saved(world, owner);
}

/// Official `sendFurnitureCurModuleArrangeCountNotify` from the snapshot.
pub(crate) fn notify_arrange_counts(world: &mut World, owner: Entity) {
    let counts = HomeSnapshot::of(world, owner).furniture_counts;
    let pairs = counts.into_iter().map(|(item, count)| Uint32Pair {
        key: item.0,
        value: count,
        ..Uint32Pair::default()
    });
    let notify = FurnitureCurModuleArrangeCountNotify {
        furniture_arrange_count_list: pairs.collect(),
        ..FurnitureCurModuleArrangeCountNotify::default()
    };
    crate::send_to(world, owner, notify);
}

/// No response type exists; official answers with the notify alone.
pub(crate) fn on_get_arrange_count(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetFurnitureCurModuleArrangeCountReq,
) {
    notify_arrange_counts(world, ctx.player);
}

/// Each module of 052's `HomeComfortChanged`, copied by 032.
pub fn on_comfort(world: &mut World, owner: Entity, modules: Vec<(HomeModuleId, u32)>) {
    resource::refresh(world, owner);
    snapshot_mut(world, owner).comfort.extend(modules);
    resource::refresh(world, owner);
    resource::notify(world, owner);
}

/// Official `HomeResource::onHomeLevelChange`; an older or repeated event is dropped.
pub fn on_level(world: &mut World, owner: Entity, level: u32, exp: u64) {
    let held = world.get::<HomeSnapshot>(owner);
    if held.is_some_and(|held| (level, exp) <= (held.trust_level, held.exp)) {
        return;
    }

    set_level(world, owner, level, exp);
}

/// Official `setLevelByGm` lowers a rank, which `on_level` would take for a late event.
pub fn on_level_by_gm(world: &mut World, owner: Entity, level: u32, exp: u64) {
    set_level(world, owner, level, exp);
}

fn set_level(world: &mut World, owner: Entity, level: u32, exp: u64) {
    resource::refresh(world, owner);
    let mut snapshot = snapshot_mut(world, owner);
    snapshot.exp = exp;
    let old = std::mem::replace(&mut snapshot.trust_level, level);
    resource::refresh(world, owner);
    resource::notify(world, owner);
    if level > old {
        watchers::level_reached(world, owner, level);
    }
}

/// Official `sendHomeBasicInfoNotify` outside the home, less the shop part, which is 052's.
pub fn basic_info(world: &World, owner: Entity) -> HomeBasicInfo {
    let snapshot = HomeSnapshot::of(world, owner);
    let uid = world.get::<PlayerUid>(owner).map_or(0, |uid| uid.0.0);

    HomeBasicInfo {
        home_owner_uid: uid,
        owner_nick_name: basic::summary(world, owner).nickname,
        cur_module_id: snapshot.cur_module.map_or(0, |module| module.0),
        cur_room_scene_id: snapshot.room_scene.0,
        exp: snapshot.exp,
        level: snapshot.level(),
        ..HomeBasicInfo::default()
    }
}

/// Official `Home::onOwnerPlayerLeave`: the realm map kept, then sent as `sendHomeMarkPointNotify`.
pub fn on_owner_left(world: &mut World, owner: Entity, marks: HomeMarkPointNotify) {
    snapshot_mut(world, owner).mark_points = marks.encode_to_vec();
    crate::send_to(world, owner, marks);
}

/// Official `sendHomeMarkPointNotify` outside the home: the realm map of the owner's last leave.
pub fn mark_points(world: &World, owner: Entity) -> HomeMarkPointNotify {
    let bytes = HomeSnapshot::of(world, owner).mark_points;
    HomeMarkPointNotify::decode(&bytes[..]).unwrap_or_else(|error| {
        warn!("kept home mark points unreadable, sending none: {error}");
        HomeMarkPointNotify::default()
    })
}

/// Official `modifySnapShotAvatarCostume` in the kept realm map, then the map to the owner.
pub fn on_companion_costume(world: &mut World, owner: Entity, avatar: AvatarId, costume_id: u32) {
    let mut marks = mark_points(world, owner);
    let scenes = marks.mark_point_data_list.iter_mut();
    let mut listed = scenes.flat_map(|scene| &mut scene.furniture_list);
    let npc = listed.find_map(|mark| match &mut mark.extra {
        Some(Extra::NpcData(npc)) if npc.avatar_id == avatar.0 => Some(npc),
        _ => None,
    });
    if let Some(npc) = npc {
        npc.costume_id = costume_id;
        snapshot_mut(world, owner).mark_points = marks.encode_to_vec();
    }

    crate::send_to(world, owner, marks);
}

/// Official `sendHomeComfortInfoNotify` outside the home: the current realm, if there is one.
pub fn comfort_info(world: &World, owner: Entity) -> Option<HomeComfortInfoNotify> {
    let snapshot = HomeSnapshot::of(world, owner);
    let module = snapshot.cur_module?;
    let info = HomeModuleComfortInfo {
        module_id: module.0,
        world_scene_block_comfort_value_list: snapshot.block_comfort,
        room_scene_comfort_value: snapshot.room_comfort,
        ..HomeModuleComfortInfo::default()
    };

    Some(HomeComfortInfoNotify {
        module_info_list: vec![info],
        ..HomeComfortInfoNotify::default()
    })
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::profile::Profile;
    use open_shen_proto::game::{
        FurnitureCurModuleArrangeCountNotify, HomeMarkPointFurnitureData, HomeMarkPointNPCData,
        HomeMarkPointSceneData, HomeResourceNotify,
    };

    use super::*;
    use crate::testing::*;

    fn facts(deployed: Vec<AvatarId>) -> ArrangementFacts {
        ArrangementFacts {
            module: HomeModuleId(FREE_MODULE),
            scene: SceneId(2001),
            deployed,
            suites: vec![(SUITE, SUITE_GUID)],
            furniture_counts: BTreeMap::from([(CHAIR, 2)]),
            room_scene: ROOM,
            block_comfort: vec![300, 0],
            room_comfort: 450,
        }
    }

    const ROOM: SceneId = SceneId(2201);

    #[test]
    fn arrangement_facts_keep_the_realms_room_and_comfort_parts() {
        let mut harness = Harness::new();

        on_arrangement(&mut harness.world, harness.player, facts(vec![]));

        let snapshot = HomeSnapshot::of(&harness.world, harness.player);
        assert_eq!(snapshot.room_scene, ROOM);
        assert_eq!(snapshot.block_comfort, [300, 0]);
        assert_eq!(snapshot.room_comfort, 450);
    }

    #[test]
    fn the_basic_info_outside_the_home_comes_from_the_snapshot() {
        let mut harness = Harness::new();
        let profile = Profile {
            nickname: "Traveler".to_owned(),
            ..Profile::default()
        };
        harness.world.entity_mut(harness.player).insert(profile);
        on_arrangement(&mut harness.world, harness.player, facts(vec![]));
        on_level(&mut harness.world, harness.player, 3, 120);

        let info = basic_info(&harness.world, harness.player);

        assert_eq!(info.home_owner_uid, UID.0);
        assert_eq!(info.owner_nick_name, "Traveler");
        assert_eq!(info.cur_module_id, FREE_MODULE);
        assert_eq!(info.cur_room_scene_id, ROOM.0);
        assert_eq!((info.level, info.exp), (3, 120));
        assert!(!info.is_in_edit_mode);
    }

    #[test]
    fn a_level_change_older_than_the_snapshot_is_ignored() {
        let mut harness = Harness::new();
        on_level(&mut harness.world, harness.player, 2, 50);

        on_level(&mut harness.world, harness.player, 2, 10);
        on_level(&mut harness.world, harness.player, 1, 90);

        let snapshot = HomeSnapshot::of(&harness.world, harness.player);
        assert_eq!((snapshot.trust_level, snapshot.exp), (2, 50));
    }

    #[test]
    fn a_level_change_equal_to_the_snapshot_sends_nothing() {
        let mut harness = Harness::new();
        on_level(&mut harness.world, harness.player, 2, 50);
        harness.sent();

        on_level(&mut harness.world, harness.player, 2, 50);

        assert!(harness.sent_of::<HomeResourceNotify>().is_empty());
    }

    #[test]
    fn a_gm_level_below_the_snapshot_still_lowers_it() {
        let mut harness = Harness::new();
        on_level(&mut harness.world, harness.player, 2, 50);
        harness.sent();

        on_level_by_gm(&mut harness.world, harness.player, 1, 50);

        let snapshot = HomeSnapshot::of(&harness.world, harness.player);
        assert_eq!((snapshot.trust_level, snapshot.exp), (1, 50));
        assert_eq!(harness.sent_of::<HomeResourceNotify>().len(), 1);
    }

    fn marks(scene_id: u32) -> HomeMarkPointNotify {
        let scene = HomeMarkPointSceneData {
            module_id: FREE_MODULE,
            scene_id,
            ..HomeMarkPointSceneData::default()
        };
        HomeMarkPointNotify {
            mark_point_data_list: vec![scene],
            ..HomeMarkPointNotify::default()
        }
    }

    #[test]
    fn leaving_the_home_keeps_the_realm_map_and_sends_it() {
        let mut harness = Harness::new();
        assert_eq!(
            mark_points(&harness.world, harness.player),
            HomeMarkPointNotify::default()
        );

        on_owner_left(&mut harness.world, harness.player, marks(2001));
        on_owner_left(&mut harness.world, harness.player, marks(2002));

        assert_eq!(
            harness.sent_of::<HomeMarkPointNotify>(),
            [marks(2001), marks(2002)]
        );
        assert_eq!(mark_points(&harness.world, harness.player), marks(2002));
    }

    fn companion_marks(npcs: &[(AvatarId, u32)]) -> HomeMarkPointNotify {
        let mark = |&(avatar, costume_id): &(AvatarId, u32)| {
            let npc = HomeMarkPointNPCData {
                avatar_id: avatar.0,
                costume_id,
                ..HomeMarkPointNPCData::default()
            };
            HomeMarkPointFurnitureData {
                extra: Some(Extra::NpcData(npc)),
                ..HomeMarkPointFurnitureData::default()
            }
        };
        let mut notify = marks(2001);
        notify.mark_point_data_list[0].furniture_list = npcs.iter().map(mark).collect();
        notify
    }

    #[test]
    fn a_companion_costume_change_dresses_the_kept_map_and_sends_it() {
        let mut harness = Harness::new();
        let kept = companion_marks(&[(COMPANION, 0), (RETURNER, 3)]);
        on_owner_left(&mut harness.world, harness.player, kept.clone());
        harness.sent();

        on_companion_costume(&mut harness.world, harness.player, COMPANION, 7);
        on_companion_costume(&mut harness.world, harness.player, AvatarId(10000099), 9);

        let dressed = companion_marks(&[(COMPANION, 7), (RETURNER, 3)]);
        assert_eq!(mark_points(&harness.world, harness.player), dressed);
        assert_eq!(
            harness.sent_of::<HomeMarkPointNotify>(),
            [dressed.clone(), dressed]
        );
    }

    #[test]
    fn a_home_never_levelled_shows_trust_rank_one() {
        let harness = Harness::new();

        let info = basic_info(&harness.world, harness.player);

        assert_eq!((info.level, info.exp, info.cur_module_id), (1, 0, 0));
    }

    #[test]
    fn the_comfort_info_outside_the_home_names_only_the_current_realm() {
        let mut harness = Harness::new();
        assert_eq!(comfort_info(&harness.world, harness.player), None);

        on_arrangement(&mut harness.world, harness.player, facts(vec![]));
        let comfort = vec![(HomeModuleId(OTHER_FREE_MODULE), 70)];
        on_comfort(&mut harness.world, harness.player, comfort);

        let notify = comfort_info(&harness.world, harness.player).unwrap();
        let [module] = notify.module_info_list.try_into().unwrap();
        assert_eq!(module.module_id, FREE_MODULE);
        assert_eq!(module.world_scene_block_comfort_value_list, [300, 0]);
        assert_eq!(module.room_scene_comfort_value, 450);
    }

    #[test]
    fn arrangement_facts_replace_the_deployed_avatars() {
        let mut harness = Harness::new();

        on_arrangement(&mut harness.world, harness.player, facts(vec![COMPANION]));
        on_arrangement(&mut harness.world, harness.player, facts(vec![RETURNER]));

        let snapshot = HomeSnapshot::of(&harness.world, harness.player);
        assert_eq!(snapshot.deployed, [RETURNER]);
        assert!(snapshot.shows_suite(SUITE));
    }

    #[test]
    fn arrangement_facts_send_the_realms_furniture_counts() {
        let mut harness = Harness::new();

        on_arrangement(&mut harness.world, harness.player, facts(vec![]));

        let counts = HomeSnapshot::of(&harness.world, harness.player).furniture_counts;
        assert_eq!(counts, BTreeMap::from([(CHAIR, 2)]));
        let [notify] = harness
            .sent_of::<FurnitureCurModuleArrangeCountNotify>()
            .try_into()
            .unwrap();
        let pair = &notify.furniture_arrange_count_list[0];
        assert_eq!((pair.key, pair.value), (CHAIR.0, 2));
    }

    #[test]
    fn another_realm_drops_the_old_realms_suites() {
        let mut harness = Harness::new();
        on_arrangement(&mut harness.world, harness.player, facts(vec![]));

        let other = ArrangementFacts {
            module: HomeModuleId(OTHER_FREE_MODULE),
            suites: vec![],
            ..facts(vec![])
        };
        on_arrangement(&mut harness.world, harness.player, other);

        assert!(!HomeSnapshot::of(&harness.world, harness.player).shows_suite(SUITE));
    }

    #[test]
    fn a_comfort_change_accrues_at_the_old_rate_first() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);
        harness.advance_secs(2 * HOUR_SECS);

        let comfort = vec![(HomeModuleId(FREE_MODULE), 1000)];
        on_comfort(&mut harness.world, harness.player, comfort);
        harness.advance_secs(HOUR_SECS);
        resource::refresh(&mut harness.world, harness.player);

        let coin = resource::resources(&harness.world, harness.player).coin;
        assert_eq!(coin.stored, COIN_BASE + 2 * COIN_RATE[0] + COIN_RATE[1]);
    }

    #[test]
    fn the_rates_follow_the_most_comfortable_realm() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);
        on_arrangement(&mut harness.world, harness.player, facts(vec![]));
        let comfort = vec![
            (HomeModuleId(FREE_MODULE), 1000),
            (HomeModuleId(OTHER_FREE_MODULE), 0),
        ];
        on_comfort(&mut harness.world, harness.player, comfort);

        let other = ArrangementFacts {
            module: HomeModuleId(OTHER_FREE_MODULE),
            ..facts(vec![])
        };
        on_arrangement(&mut harness.world, harness.player, other);

        let (coin, _) = resource::terms(&harness.world, harness.player);
        assert_eq!(coin.rate, COIN_RATE[1]);
    }

    #[test]
    fn a_level_change_accrues_at_the_old_cap_first() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);
        harness.advance_secs(100 * HOUR_SECS);
        harness.sent();

        on_level(&mut harness.world, harness.player, 2, 0);
        harness.advance_secs(HOUR_SECS);
        resource::refresh(&mut harness.world, harness.player);

        let coin = resource::resources(&harness.world, harness.player).coin;
        assert_eq!(coin.stored, COIN_CAP[0] + COIN_RATE[0]);
        let notifies = harness.sent_of::<HomeResourceNotify>();
        assert_eq!(
            notifies[0].home_coin.as_ref().unwrap().store_limit,
            COIN_CAP[1]
        );
    }
}
