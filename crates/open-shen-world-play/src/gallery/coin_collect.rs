//! Official `CoinCollectGallery`: skill choices, the coin count and time, and its settle.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{SceneGalleryCoinCollectInfo, SceneGalleryInfo, scene_gallery_info};
use open_shen_types::{Retcode, Uid};

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::{Gallery, SettleDetail, StopReason, mark_info};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::CoinCollect,
    init,
    can_start: None,
    on_start: Some(on_start),
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_info),
    settle_detail: Some(settle_detail),
    update_score: Some(update_score),
    on_avatar_died: None,
};

const COIN_KEY: &str = "coin_collect_num";
const LAST_COLLECT_KEY: &str = "last_collect_coin_left_time";

/// Official `uid_2_choose_skill_no_map_`; empty, as no 7.2 id routes `CoinCollectChooseSkillReq`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CoinCollectSkills(pub BTreeMap<Uid, u32>);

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

/// Official `CoinCollectGalleryFinishEvent`, without its skill map, which stays empty here.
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

/// Official `onStart`: the level naming the gallery, and its coin count.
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

    use super::*;
    use crate::GallerySettled;
    use crate::gallery::{GalleryId, scene_info, start, stop, update_player_score};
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
