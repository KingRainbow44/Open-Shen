//! Multi's region calendar in the game: each kind's entries handed to the feature that owns it.

use open_shen_common::proto::CalendarEntryBin;
use open_shen_ecs::prelude::{World, WorldInit};
use open_shen_feature_gacha::{BannerWindows, RawBannerEntry, apply_banner_windows};
use open_shen_transport::catalogue::multi;
use open_shen_transport::multi::PartitionMap;
use open_shen_transport::proto::{GetGlobalActivityReq, GetGlobalActivityRsp};
use open_shen_transport::{Broker, Context};
use open_shen_types::{Retcode, UnixMillis};
use tracing::warn;

use super::ServerCalls;

/// Multi's `CalendarKind::GachaBanner` code; a test pins it to multi's enum.
const GACHA_BANNER_KIND: u32 = 2;

/// The calendar at one revision, as read from multi.
#[derive(Clone, Debug)]
pub(crate) struct Calendar {
    pub(crate) revision: u64,
    pub(crate) banners: Vec<RawBannerEntry>,
}

/// Picks out the `GachaBanner` entries as feature-gacha reads them; other kinds are dropped.
pub(crate) fn split(rsp: GetGlobalActivityRsp) -> Calendar {
    let mut banners = Vec::new();
    for entry in rsp.entries {
        if entry.kind == GACHA_BANNER_KIND {
            banners.push(raw_banner(entry));
        }
    }

    Calendar {
        revision: rsp.revision,
        banners,
    }
}

fn raw_banner(entry: CalendarEntryBin) -> RawBannerEntry {
    let conditions = entry.conditions.into_iter();
    RawBannerEntry {
        id: entry.id,
        ref_id: entry.ref_id,
        begin: UnixMillis(entry.begin_ms),
        end: UnixMillis(entry.end_ms),
        conditions: conditions.map(|cond| (cond.kind, cond.params)).collect(),
        payload: entry.payload,
    }
}

/// The calendar from multi's region partition; a refusal comes back as its retcode's text.
pub(crate) async fn fetch(broker: &Broker, context: &Context) -> Result<Calendar, String> {
    let route = broker.route_part(&multi::ACTIVITY_GLOBAL_GET, PartitionMap::REGION.0);
    let request = GetGlobalActivityReq::default();
    let rsp = broker.request(&route, &request, context).await;
    let rsp = rsp.map_err(|error| error.to_string())?;
    if rsp.retcode != Retcode::SUCC.0 {
        return Err(format!("multi answered retcode {}", rsp.retcode));
    }

    Ok(split(rsp))
}

/// A world without feature-gacha's plugin holds no `BannerWindows` and skips the banners.
pub(crate) fn apply(world: &mut World, calendar: Calendar) {
    if world.contains_resource::<BannerWindows>() {
        apply_banner_windows(world, calendar.revision, calendar.banners);
    }
}

/// A failed fetch leaves the new world without banners until the calendar next changes.
pub(crate) fn on_world_created(world: &mut World, init: &WorldInit) {
    // Test worlds built without a world task have no `ServerCalls`.
    let Some(calls) = world.get_resource::<ServerCalls>().cloned() else {
        return;
    };

    let owner = init.owner;
    let broker = calls.broker.clone();
    let fetched = async move { fetch(&broker, &Context::for_player(owner)).await };
    calls.spawn_then(fetched, move |cx, fetched| match fetched {
        Ok(calendar) => apply(cx.world, calendar),
        Err(error) => warn!("calendar for the world of {owner} not fetched: {error}"),
    });
}

#[cfg(test)]
mod tests {
    use open_shen_common::proto::EntryConditionBin;

    use super::*;

    fn entry(kind: u32, id: u32) -> CalendarEntryBin {
        CalendarEntryBin {
            kind,
            id,
            ref_id: id + 1000,
            begin_ms: 100,
            end_ms: 200,
            ..CalendarEntryBin::default()
        }
    }

    #[test]
    fn the_game_glue_hands_each_calendar_kind_to_its_owner() {
        let mut banner = entry(GACHA_BANNER_KIND, 7);
        banner.conditions = vec![EntryConditionBin {
            kind: 3,
            params: vec![20],
            ..EntryConditionBin::default()
        }];
        banner.payload = vec![8, 1];
        let rsp = GetGlobalActivityRsp {
            revision: 4,
            entries: vec![entry(1, 5), banner, entry(3, 9)],
            ..GetGlobalActivityRsp::default()
        };

        let calendar = split(rsp);

        let expected = RawBannerEntry {
            id: 7,
            ref_id: 1007,
            begin: UnixMillis(100),
            end: UnixMillis(200),
            conditions: vec![(3, vec![20])],
            payload: vec![8, 1],
        };
        assert_eq!(calendar.revision, 4);
        assert_eq!(calendar.banners, [expected]);
    }

    #[test]
    fn the_banner_kind_matches_multi_s_calendar_kind() {
        let multi = include_str!("../../../open-shen-multi/src/activity/calendar.rs");

        assert!(multi.contains(&format!("GachaBanner = {GACHA_BANNER_KIND},")));
    }
}
