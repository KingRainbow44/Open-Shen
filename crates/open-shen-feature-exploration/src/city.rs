//! Statues of the Seven, official `PlayerCityComp` and `City`: oculi raise a city's level.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::add_stamina_limit;
use open_shen_player_core::item::{self, ActionReason, Cost, CostToken};
use open_shen_player_core::scene_progress::{self, ForceState};
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game::{
    ActionReasonType, CityInfo, GetSceneAreaRsp, LevelupCityReq, LevelupCityRsp, PropChangeReason,
};
use open_shen_resources::{CityLevelupRow, ResourcePack, WorldAreaAction, WorldAreaType};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode, SceneId};
use tracing::warn;

use crate::events::{CityActionRequested, CityLevelChanged};
use crate::{CityId, reward};

/// `IMPROVE_STAMINA` and `IMPROVE_TPS_STAMINA` count whole points; the props hold hundredths.
pub(crate) const STAMINA_SCALE: u32 = 100;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cities(pub BTreeMap<CityId, CityRecord>);

/// A city starts at level 1, as official; `crystals` are oculi offered towards the next level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityRecord {
    pub level: u32,
    pub crystals: u32,
}

impl Default for CityRecord {
    fn default() -> Self {
        Self {
            level: 1,
            crystals: 0,
        }
    }
}

/// What a checked `LevelupCityReq` pays and where it lands.
struct Offer {
    city: CityId,
    scene: SceneId,
    item: ItemId,
    cost: CostToken,
}

/// Official `onLogin`: every `CityConfigData` row gets a record.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let ids = data.scene().cities.iter().map(|row| CityId(row.city_id));

    let mut entity = world.entity_mut(player);
    let mut cities = entity.entry::<Cities>().or_default().into_mut();
    for id in ids {
        cities.0.entry(id).or_default();
    }
}

pub fn level(world: &World, player: Entity, city: CityId) -> Option<u32> {
    record(world, player, city).map(|record| record.level)
}

fn record(world: &World, player: Entity, city: CityId) -> Option<CityRecord> {
    world.get::<Cities>(player)?.0.get(&city).copied()
}

fn store(world: &mut World, player: Entity, city: CityId, record: CityRecord) {
    let mut entity = world.entity_mut(player);
    let mut cities = entity.entry::<Cities>().or_default().into_mut();
    cities.0.insert(city, record);
}

/// Official `findAreaCityId`.
pub fn city_of_area(data: &ResourcePack, area_id: u32) -> Option<CityId> {
    data.scene()
        .cities
        .iter()
        .find(|row| row.area_id_vec.contains(&area_id))
        .map(|row| CityId(row.city_id))
}

/// Official `findSceneIdByLevel1AreaId`.
pub(crate) fn scene_of_area(data: &ResourcePack, area_id: u32) -> Option<SceneId> {
    data.scene()
        .world_areas
        .iter()
        .find(|row| row.area_type == WorldAreaType::Level1 && row.area_id1 == area_id)
        .map(|row| row.scene_id)
}

fn next_row(data: &ResourcePack, city: CityId, level: u32) -> Option<&CityLevelupRow> {
    data.exploration().city_levelups.get((city.0, level + 1))
}

/// Official `onLevelupCityReq` up to `subItem`, in its order.
fn check(world: &World, player: Entity, req: &LevelupCityReq) -> Result<Offer, Retcode> {
    if !WorldFacts::of(world, player).in_own_world {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    if req.item_num == 0 {
        return Err(Retcode::FAIL);
    }
    let scene = SceneId(req.scene_id);
    if !scene_progress::is_area_unlocked(world, player, scene, req.area_id) {
        return Err(Retcode::AREA_LOCKED);
    }

    let data = world.resource::<GameData>().0.clone();
    let city = city_of_area(&data, req.area_id).ok_or(Retcode::FAIL)?;
    let current = record(world, player, city).ok_or(Retcode::FAIL)?;
    let next = next_row(&data, city, current.level).ok_or(Retcode::CITY_MAX_LEVEL)?;
    if scene_of_area(&data, req.area_id) != Some(scene) {
        return Err(Retcode::AREA_NOT_IN_SCENE);
    }

    let item = next.consume_item.item_id;
    let line = ItemCount {
        item,
        count: req.item_num,
    };
    let reason = ActionReasonType::CITY_LEVELUP;
    // Official answers 609 whatever `checkSubItem` refused for.
    let cost = item::check_cost(world, player, &Cost(vec![line]), reason)
        .map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;

    Ok(Offer {
        city,
        scene,
        item,
        cost,
    })
}

pub(crate) fn on_levelup(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LevelupCityReq,
) -> LevelupCityRsp {
    let offer = match check(world, ctx.player, &req) {
        Ok(offer) => offer,
        Err(retcode) => {
            return LevelupCityRsp {
                retcode: retcode.0,
                ..LevelupCityRsp::default()
            };
        }
    };

    let Offer {
        city,
        scene,
        item,
        cost,
    } = offer;
    item::pay(world, cost);
    let leftover = add_crystals(world, ctx.player, city, scene, req.item_num);
    if leftover > 0 {
        let line = ItemCount {
            item,
            count: leftover,
        };
        let reason = ActionReason::limited(
            ActionReasonType::CITY_LEVELUP_RETURN,
            ItemLimitType::CITY_UPGRADE,
        );
        item::grant(world, ctx.player, &[line], reason);
    }

    let record = record(world, ctx.player, city).unwrap_or_default();
    LevelupCityRsp {
        scene_id: req.scene_id,
        area_id: req.area_id,
        city_info: Some(city_info(city, record)),
        ..LevelupCityRsp::default()
    }
}

/// Official `levelupWithCrystal` and `returnLeftCrystalWhenFullLevel`: the crystals to give back.
fn add_crystals(world: &mut World, player: Entity, city: CityId, scene: SceneId, num: u32) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let mut record = record(world, player, city).unwrap_or_default();
    record.crystals = record.crystals.saturating_add(num);
    store(world, player, city, record);

    while let Some(row) = next_row(&data, city, record.level) {
        if record.crystals < row.consume_item.item_num {
            break;
        }
        record.crystals -= row.consume_item.item_num;
        record.level += 1;
        store(world, player, city, record);
        on_level(world, player, city, scene, row);
    }

    if next_row(&data, city, record.level).is_some() {
        return 0;
    }
    let leftover = std::mem::take(&mut record.crystals);
    store(world, player, city, record);

    leftover
}

/// Official `onLevelup` then `executeCityLevelupAction`.
fn on_level(world: &mut World, player: Entity, city: CityId, scene: SceneId, row: &CityLevelupRow) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let changed = CityLevelChanged {
        uid,
        city_id: city,
        level: row.level,
    };
    emit(world, changed);

    if row.reward_id.0 != 0 {
        let reason = ActionReason::limited(
            ActionReasonType::CITY_LEVELUP_REWARD,
            ItemLimitType::CITY_UPGRADE,
        );
        reward::grant(world, player, row.reward_id, reason);
    }
    for action in &row.action_vec {
        match action.kind {
            WorldAreaAction::ImproveStamina => {
                let [points] = action.param1_vec[..] else {
                    warn!(
                        "city {} level {}: stamina wants one param",
                        city.0, row.level
                    );
                    continue;
                };
                let add = StaminaValue(points.saturating_mul(STAMINA_SCALE));
                add_stamina_limit(world, player, add, PropChangeReason::CITY_LEVELUP);
            }
            WorldAreaAction::UnlockForce => {
                let forces = &action.param1_vec;
                scene_progress::set_forces(
                    world,
                    player,
                    row.scene_id,
                    forces,
                    ForceState::Unlocked,
                );
            }
            WorldAreaAction::ActivateItem => {
                let Some(&old_gadget_id) = action.param1_vec.first() else {
                    warn!(
                        "city {} level {}: activate item has no gadget",
                        city.0, row.level
                    );
                    continue;
                };
                let swap = CityActionRequested {
                    uid,
                    city_id: city,
                    scene_id: scene,
                    old_gadget_id,
                };
                request(world, swap);
            }
            WorldAreaAction::UnlockDynamicHard | WorldAreaAction::None => {}
            kind => warn!("city {} level {}: {kind:?} is not built", city.0, row.level),
        }
    }
}

fn city_info(city: CityId, record: CityRecord) -> CityInfo {
    CityInfo {
        city_id: city.0,
        level: record.level,
        crystal_num: record.crystals,
        ..CityInfo::default()
    }
}

/// Official `getAllUnlockedArea`'s city list: all the owner's cities, in any scene they have.
pub fn fill_scene_area_rsp(world: &World, player: Entity, rsp: &mut GetSceneAreaRsp) {
    let scene = SceneId(rsp.scene_id);
    if scene_progress::scene_points(world, player, scene).is_none() {
        return;
    }
    let Some(cities) = world.get::<Cities>(player) else {
        return;
    };

    rsp.city_info_list = cities
        .0
        .iter()
        .map(|(&city, &record)| city_info(city, record))
        .collect();
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::prop;
    use open_shen_player_core::basic::props::PlayerProp;
    use open_shen_player_core::team::facts::WorldFacts;
    use open_shen_proto::game::{ActionReasonType, ItemAddHintNotify};

    use super::*;
    use crate::events::{CityActionRequested, CityLevelChanged};
    use crate::testing::*;

    fn city() -> CityId {
        CityId(CITY)
    }

    fn record(harness: &Harness) -> CityRecord {
        harness.world.get::<Cities>(harness.player).unwrap().0[&city()]
    }

    #[test]
    fn login_gives_every_city_a_level_1_record() {
        let harness = Harness::new();

        let cities = harness.world.get::<Cities>(harness.player).unwrap();
        assert_eq!(cities.0.keys().copied().collect::<Vec<_>>(), [city()]);
        assert_eq!(record(&harness), CityRecord::default());
    }

    #[test]
    fn oculi_fill_a_level_and_carry_the_rest() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 2);

        let rsp = harness.levelup_city(2);

        assert_eq!(rsp.retcode, 0);
        assert_eq!((rsp.scene_id, rsp.area_id), (CITY_SCENE, AREA_1));
        let info = rsp.city_info.unwrap();
        assert_eq!((info.city_id, info.level, info.crystal_num), (CITY, 2, 1));
        assert_eq!(
            record(&harness),
            CityRecord {
                level: 2,
                crystals: 1
            }
        );
        assert_eq!(harness.count(OCULUS), 0);
        assert_eq!(harness.count(GEM), CITY_LEVEL_2_GEMS);
    }

    #[test]
    fn oculi_can_climb_several_levels_at_once() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 3);

        let rsp = harness.levelup_city(3);

        assert_eq!(rsp.city_info.unwrap().level, 3);
        assert_eq!(
            record(&harness),
            CityRecord {
                level: 3,
                crystals: 0
            }
        );
    }

    #[test]
    fn oculi_past_the_last_level_come_back() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 10);

        let rsp = harness.levelup_city(10);

        assert_eq!(rsp.city_info.unwrap().level, 4);
        assert_eq!(
            record(&harness),
            CityRecord {
                level: 4,
                crystals: 0
            }
        );
        assert_eq!(harness.count(OCULUS), 3);
    }

    #[test]
    fn a_city_past_its_last_row_is_refused() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 10);
        harness.levelup_city(7);

        let rsp = harness.levelup_city(1);

        assert_eq!(rsp.retcode, Retcode::CITY_MAX_LEVEL.0);
        assert_eq!(harness.count(OCULUS), 3);
    }

    #[test]
    fn a_locked_area_is_refused() {
        let mut harness = Harness::new();
        harness.give(OCULUS, 1);

        let rsp = harness.levelup_city(1);

        assert_eq!(rsp.retcode, Retcode::AREA_LOCKED.0);
        assert_eq!(harness.count(OCULUS), 1);
    }

    #[test]
    fn too_few_oculi_are_refused_and_nothing_is_paid() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 1);

        let rsp = harness.levelup_city(2);

        assert_eq!(rsp.retcode, Retcode::ITEM_COUNT_NOT_ENOUGH.0);
        assert_eq!(harness.count(OCULUS), 1);
        assert_eq!(record(&harness), CityRecord::default());
    }

    #[test]
    fn no_oculi_at_all_is_a_plain_failure() {
        let mut harness = Harness::new();
        harness.unlock_city_area();

        let rsp = harness.levelup_city(0);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn a_guest_cannot_offer_in_another_world() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 1);
        let guest = WorldFacts {
            in_own_world: false,
            ..WorldFacts::default()
        };
        harness.world.entity_mut(harness.player).insert(guest);

        let rsp = harness.levelup_city(1);

        assert_eq!(rsp.retcode, Retcode::NOT_IN_SELF_SCENE.0);
    }

    #[test]
    fn a_level_up_runs_its_stamina_and_force_actions() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 1);
        let before = prop(&harness.world, harness.player, PlayerProp::MaxStamina);

        harness.levelup_city(1);

        let after = prop(&harness.world, harness.player, PlayerProp::MaxStamina);
        assert_eq!(after - before, i64::from(LEVEL_2_STAMINA) * 100);
        assert!(harness.force_unlocked(CITY_FORCE));
    }

    #[test]
    fn a_level_up_emits_city_level_changed_and_asks_the_world_to_swap_the_statue() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 3);

        harness.levelup_city(3);

        let levels: Vec<u32> = harness
            .events_of::<CityLevelChanged>()
            .iter()
            .map(|event| event.level)
            .collect();
        assert_eq!(levels, [2, 3]);
        let swap = CityActionRequested {
            uid: UID,
            city_id: city(),
            scene_id: SceneId(CITY_SCENE),
            old_gadget_id: STATUE_GADGET,
        };
        assert_eq!(harness.intents_of::<CityActionRequested>(), [swap]);
    }

    #[test]
    fn each_level_reward_is_shown_as_a_city_reward() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 1);
        harness.sent();

        harness.levelup_city(1);

        let hints = harness.sent_of::<ItemAddHintNotify>();
        assert!(
            hints
                .iter()
                .any(|hint| hint.reason == ActionReasonType::CITY_LEVELUP_REWARD.0 as u32)
        );
    }

    #[test]
    fn the_scene_area_reply_lists_every_city() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 2);
        harness.levelup_city(2);
        let mut rsp = GetSceneAreaRsp {
            scene_id: CITY_SCENE,
            ..GetSceneAreaRsp::default()
        };

        fill_scene_area_rsp(&harness.world, harness.player, &mut rsp);

        let info = &rsp.city_info_list;
        assert_eq!(info.len(), 1);
        assert_eq!(
            (info[0].city_id, info[0].level, info[0].crystal_num),
            (CITY, 2, 1)
        );
    }
}
