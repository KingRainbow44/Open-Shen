use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::{CityId, aranara, city, offering};
use open_shen_lua::ScriptEvent;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_proto::game::AranaraCollectionState;
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::GroupId;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::find_active_group;
use tracing::warn;

static INVALID_ARANARA_ARGS: AtomicU32 = AtomicU32::new(0);

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetHostCityLevel", get_host_city_level)?;
    bind(lua, lib, "GetOfferingLevel", get_offering_level)?;
    bind(
        lua,
        lib,
        "GetAranaraCollectableCountByTypeAndState",
        get_aranara_count,
    )?;
    bind(
        lua,
        lib,
        "RecieveAllAranaraCollectionByType",
        receive_all_aranara,
    )
}

/// Official `findCity(city_id)`; `scene_id` only reaches its log line.
fn get_host_city_level(
    cx: &mut ScriptCx,
    (scene_id, city_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    let level =
        city::level(cx.world, owner, CityId(city_id)).ok_or_else(|| ScriptError::BadArgument {
            name: "city_id",
            message: format!("the owner has no city {city_id} (scene {scene_id})"),
        })?;
    Ok(level.into())
}

fn get_offering_level(cx: &mut ScriptCx, offering_id: u32) -> Result<OrZero, ScriptError> {
    let owner = scene_owner(cx)?;
    Ok(OrZero(offering::level(cx.world, owner, offering_id).into()))
}

fn get_aranara_count(
    cx: &mut ScriptCx,
    (collection_type, state): (u32, u32),
) -> Result<i64, ScriptError> {
    warn_invalid_aranara(
        cx,
        "GetAranaraCollectableCountByTypeAndState",
        collection_type,
        Some(state),
    );
    let owner = scene_owner(cx)?;
    Ok(aranara::count(cx.world, owner, collection_type, state).into())
}

/// Official `getActiveGroup` takes the id as given, so 0 is no group.
fn receive_all_aranara(
    cx: &mut ScriptCx,
    (group_id, collection_type): (u32, u32),
) -> Result<i64, ScriptError> {
    warn_invalid_aranara(
        cx,
        "RecieveAllAranaraCollectionByType",
        collection_type,
        None,
    );
    let group = find_active_group(cx.world, cx.frame.scene, GroupId(group_id))
        .ok_or(ScriptError::NoGroup(GroupId(group_id)))?;
    let owner = scene_owner(cx)?;
    let collected = aranara::receive_all(cx.world, owner, collection_type);

    let evt = ScriptEvent {
        param1: collection_type.into(),
        param2: collected.into(),
        uid: cx.frame.uid,
        ..ScriptEvent::default()
    };
    let event = GroupEvent::new(
        EventType::AranaraCollectionCollected,
        GroupTarget::Group(group),
        evt,
    );
    raise(cx.world, event);
    Ok(0)
}

/// Official logs an unknown type (here: no rows) or a state past `FINISHED`, and carries on.
fn warn_invalid_aranara(cx: &ScriptCx, name: &str, collection_type: u32, state: Option<u32>) {
    let rows = &cx
        .world
        .resource::<GameData>()
        .0
        .exploration()
        .aranara_collections;
    let known_type = rows
        .iter()
        .any(|row| row.kind.code() == Some(collection_type));
    let last_state = AranaraCollectionState::FINISHED.0 as u32;
    let valid_state = state.is_none_or(|state| state <= last_state);
    if known_type && valid_state {
        return;
    }

    let count = INVALID_ARANARA_ARGS.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!(
            "ScriptLib.{name}: invalid collection_type {collection_type} or state {state:?} \
             ({count} so far)"
        );
    }
}

/// Official `Scene::getOwnPlayer`, `Group::getOwnerPlayer` too.
pub(crate) fn scene_owner(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.owner_uid;
    cx.world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_feature_exploration::CityId;
    use open_shen_feature_exploration::aranara::{self, AranaraCollections};
    use open_shen_feature_exploration::city::{Cities, CityRecord};
    use open_shen_feature_exploration::offering::{OfferingRecord, Offerings};

    use crate::testing::Harness;

    #[test]
    fn get_host_city_level_reads_the_owners_city_and_minus_one_without_it() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetHostCityLevel(context, 3, 1))
             Record(context, ScriptLib.GetHostCityLevel(context, 3, 2))",
        );
        let record = CityRecord {
            level: 4,
            crystals: 0,
        };
        let owner = harness.owner();
        let cities = Cities(BTreeMap::from([(CityId(1), record)]));
        harness.world.entity_mut(owner).insert(cities);

        assert_eq!(harness.call(), ["4", "-1"]);
    }

    #[test]
    fn get_offering_level_reads_the_owners_offering_and_0_without_a_record() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetOfferingLevel(context, 1))
             Record(context, ScriptLib.GetOfferingLevel(context, 2))",
        );
        let record = OfferingRecord {
            level: 3,
            ..OfferingRecord::default()
        };
        let owner = harness.owner();
        let offerings = Offerings(BTreeMap::from([(1, record)]));
        harness.world.entity_mut(owner).insert(offerings);

        assert_eq!(harness.call(), ["3", "0"]);
    }

    fn put_collections(harness: &mut Harness) {
        let states = BTreeMap::from([(1, 1), (2, 1), (3, 2)]);
        let owner = harness.owner();
        let collections = AranaraCollections(BTreeMap::from([(1, states)]));
        harness.world.entity_mut(owner).insert(collections);
    }

    #[test]
    fn aranara_count_reads_the_owners_states() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetAranaraCollectableCountByTypeAndState(context, 1, 1))
             Record(context, ScriptLib.GetAranaraCollectableCountByTypeAndState(context, 1, 2))
             Record(context, ScriptLib.GetAranaraCollectableCountByTypeAndState(context, 1, 0))
             Record(context, ScriptLib.GetAranaraCollectableCountByTypeAndState(context, 5, 1))",
        );
        put_collections(&mut harness);

        assert_eq!(harness.call(), ["2", "1", "1", "0"]);
    }

    #[test]
    fn recieve_all_aranara_collects_and_raises_the_collected_event_on_an_active_group() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.RecieveAllAranaraCollectionByType(context, 0, 1))
             Record(context, ScriptLib.RecieveAllAranaraCollectionByType(context, 99, 1))
             Record(context, ScriptLib.RecieveAllAranaraCollectionByType(context, 7, 1))",
        );
        put_collections(&mut harness);

        assert_eq!(harness.call(), ["-1", "-1", "0", "collected 1 2 1"]);
        let owner = harness.owner();
        assert_eq!(aranara::count(&harness.world, owner, 1, 2), 3);
    }
}
