//! Save parts: the owner's blossoms, area points, group links, region searches and death zones.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{IceCreatureAutoReplaceType, RegionSearchState};
use open_shen_protobuf::Message;
use open_shen_resources::{HuntingDifficulty, RegionalPlayVarType};
use open_shen_types::{
    AvatarId, ConfigId, GadgetId, GroupId, Guid, ItemId, MainQuestId, PointId, QuestId, SceneId,
    UnixMillis, Vec3,
};

use crate::CityId;
use crate::aranara::AranaraCollections;
use crate::city::explore::{AreaExplore, AreaPoints};
use crate::city::reputation::request::RequestSlot;
use crate::city::reputation::{CityReputation, Reputation};
use crate::city::{Cities, CityRecord};
use crate::ice_creature::IceMaterial;
use crate::ice_creature::build::{BuiltCreature, IceCreatures, Pick};
use crate::intelligence::Intelligence;
use crate::investigation::{ChapterRecord, Investigations};
use crate::natlan::bounty::{NatlanBounties, TakenBounty};
use crate::natlan::donation::{DonationSlot, NatlanDonations};
use crate::natlan::tribal::{TakenTotalRewards, TribeId, TribeReputation, Tribes};
use crate::offering::{OfferingRecord, Offerings};
use crate::open_world::blossom::{Blossoms, Camp, RefreshRecord};
use crate::open_world::fishing::FishingRecord;
use crate::open_world::group_link::{FinishedBundles, GroupLinks, LinkedBundle};
use crate::open_world::hunting::{Hunting, HuntingOffer, HuntingPair, OfferState};
use crate::open_world::region_search::{
    PendingChanges, Play, PlayChange, Region, RegionSearches, Search,
};
use crate::open_world::regional_play::RegionalPlays;
use crate::open_world::regional_play::death_zone::DeathZones;
use crate::open_world::routine::{RoutineProgress, RoutineTypeRecord, Routines};
use crate::proto::{
    AranaraCompBin, AranaraSuiteBin, AreaBin, AreaTempleBin, BlossomCampBin,
    BlossomInitialSectionBin, BlossomRefreshBin, BlossomsCompBin, BuiltIceCreatureBin,
    CitiesCompBin, CityBin, CityReputationBin, CityReputationRequestBin, DeathZoneBin,
    DeathZoneCompBin, ExploreCompBin, FishingCompBin, GroupLinkBundleBin, GroupLinkCompBin,
    GroupLinkFinishBin, HuntingCompBin, HuntingOfferBin, HuntingPairBin, IceCreatureCompBin,
    IceCreaturePickBin, IntelligenceCompBin, InvestigationBin, InvestigationCompBin,
    NatlanBountyCompBin, NatlanDonationCompBin, NatlanDonationSlotBin, OfferingBin,
    OfferingsCompBin, PariPointBin, RegionSearchBin, RegionSearchChangeBin, RegionSearchCompBin,
    RegionSearchPendingBin, RegionSearchPlayBin, RegionSearchRegionBin, RegionalPlayCompBin,
    RegionalPlayVarBin, ReputationCompBin, RoutineBin, RoutineCompBin, RoutineTypeBin,
    ScannedNpcBin, TribeBin, TribesCompBin, VectorBin,
};

/// The owner's camps, so a guest neither loads nor overwrites them.
pub const BLOSSOM: PersistEntry = PersistEntry {
    tag: "feature-exploration/blossom",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Blossoms>(cx),
    save: |cx, out| {
        let blossoms = cx.root().get::<Blossoms>().cloned().unwrap_or_default();
        blossoms_to_bin(&blossoms).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = blossoms_from_bin(BlossomsCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const CITY: PersistEntry = PersistEntry {
    tag: "feature-exploration/city",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Cities>(cx),
    save: |cx, out| {
        let cities = cx.root().get::<Cities>().cloned().unwrap_or_default();
        cities_to_bin(&cities).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = cities_from_bin(CitiesCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const OFFERING: PersistEntry = PersistEntry {
    tag: "feature-exploration/offering",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Offerings>(cx),
    save: |cx, out| {
        let offerings = cx.root().get::<Offerings>().cloned().unwrap_or_default();
        offerings_to_bin(&offerings).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = offerings_from_bin(OfferingsCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

/// The owner's big world areas, so a guest neither loads nor overwrites them.
pub const EXPLORE: PersistEntry = PersistEntry {
    tag: "feature-exploration/explore",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<AreaExplore>(cx),
    save: |cx, out| {
        let explore = cx.root().get::<AreaExplore>().cloned().unwrap_or_default();
        explore_to_bin(&explore).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = explore_from_bin(ExploreCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const REPUTATION: PersistEntry = PersistEntry {
    tag: "feature-exploration/reputation",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Reputation>(cx),
    save: |cx, out| {
        let reputation = cx.root().get::<Reputation>().cloned().unwrap_or_default();
        reputation_to_bin(&reputation).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = reputation_from_bin(ReputationCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const INVESTIGATION: PersistEntry = PersistEntry {
    tag: "feature-exploration/investigation",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Investigations>(cx),
    save: |cx, out| {
        let root = cx.root();
        let records = root.get::<Investigations>().cloned().unwrap_or_default();
        investigation_to_bin(&records).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = investigation_from_bin(InvestigationCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const TRIBAL: PersistEntry = PersistEntry {
    tag: "feature-exploration/tribal",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Tribes>(cx) || changed_on_root::<TakenTotalRewards>(cx),
    save: |cx, out| {
        let root = cx.root();
        let tribes = root.get::<Tribes>().cloned().unwrap_or_default();
        let taken = root.get::<TakenTotalRewards>().cloned().unwrap_or_default();
        tribes_to_bin(&tribes, &taken).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = tribes_from_bin(TribesCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const HUNTING: PersistEntry = PersistEntry {
    tag: "feature-exploration/hunting",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Hunting>(cx),
    save: |cx, out| {
        let hunting = cx.root().get::<Hunting>().cloned().unwrap_or_default();
        hunting_to_bin(&hunting).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = hunting_from_bin(HuntingCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const NATLAN_BOUNTY: PersistEntry = PersistEntry {
    tag: "feature-exploration/natlan-bounty",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<NatlanBounties>(cx),
    save: |cx, out| {
        let bounties = cx
            .root()
            .get::<NatlanBounties>()
            .cloned()
            .unwrap_or_default();
        natlan_bounties_to_bin(&bounties).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = natlan_bounties_from_bin(NatlanBountyCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const NATLAN_DONATION: PersistEntry = PersistEntry {
    tag: "feature-exploration/natlan-donation",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<NatlanDonations>(cx),
    save: |cx, out| {
        let donations = cx.root().get::<NatlanDonations>().cloned();
        natlan_donations_to_bin(&donations.unwrap_or_default()).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = natlan_donations_from_bin(NatlanDonationCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const ARANARA: PersistEntry = PersistEntry {
    tag: "feature-exploration/aranara",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<AranaraCollections>(cx),
    save: |cx, out| {
        let record = cx.root().get::<AranaraCollections>().cloned();
        aranara_to_bin(&record.unwrap_or_default()).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = aranara_from_bin(AranaraCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const ICE_CREATURE: PersistEntry = PersistEntry {
    tag: "feature-exploration/ice-creature",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<IceMaterial>(cx) || changed_on_root::<IceCreatures>(cx),
    save: |cx, out| {
        let held = cx.root().get::<IceMaterial>().copied().unwrap_or_default();
        let creatures = cx.root().get::<IceCreatures>().cloned().unwrap_or_default();
        ice_creatures_to_bin(held, &creatures).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let bin = IceCreatureCompBin::decode(bytes)?;
        let loaded = (IceMaterial(bin.material), ice_creatures_from_bin(bin));
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const INTELLIGENCE: PersistEntry = PersistEntry {
    tag: "feature-exploration/intelligence",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Intelligence>(cx),
    save: |cx, out| {
        let intelligence = cx.root().get::<Intelligence>().cloned().unwrap_or_default();
        intelligence_to_bin(&intelligence).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = intelligence_from_bin(IntelligenceCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

fn intelligence_to_bin(record: &Intelligence) -> IntelligenceCompBin {
    let scanned = record.scanned.iter().map(|(&id, avatar)| ScannedNpcBin {
        id,
        avatar_id: avatar.0,
        ..ScannedNpcBin::default()
    });
    IntelligenceCompBin {
        scanned: scanned.collect(),
        bought: record.bought.iter().copied().collect(),
        week_scans: record.week_scans,
        last_refresh_ms: record.last_refresh.0,
        ..IntelligenceCompBin::default()
    }
}

fn intelligence_from_bin(bin: IntelligenceCompBin) -> Intelligence {
    let scanned = bin.scanned.into_iter();
    Intelligence {
        scanned: scanned
            .map(|npc| (npc.id, AvatarId(npc.avatar_id)))
            .collect(),
        bought: bin.bought.into_iter().collect(),
        week_scans: bin.week_scans,
        last_refresh: UnixMillis(bin.last_refresh_ms),
    }
}

/// The ones that go with their builder stay out of the save.
fn ice_creatures_to_bin(held: IceMaterial, creatures: &IceCreatures) -> IceCreatureCompBin {
    let vector = |at: Vec3| VectorBin { x: at.x, y: at.y, z: at.z, ..VectorBin::default() };
    let built = creatures.built.iter().filter(|built| built.is_persistent);
    let built = built.map(|built| BuiltIceCreatureBin {
        guid: built.guid.0,
        gadget_id: built.gadget.0,
        scene_id: built.scene.0,
        area_id: built.area,
        map_layer_id: built.map_layer,
        pos: Some(vector(built.pos)),
        rot: Some(vector(built.rot)),
        built_at_ms: built.built_at.0,
        is_persistent: built.is_persistent,
        ..BuiltIceCreatureBin::default()
    });
    let picks = creatures
        .picks
        .iter()
        .map(|(creature, pick)| IceCreaturePickBin {
            creature_id: *creature,
            gadget_id: pick.gadget.0,
            auto_replace: u32::try_from(pick.auto_replace.0).unwrap_or(0),
            ..IceCreaturePickBin::default()
        });

    IceCreatureCompBin {
        material: held.0,
        built: built.collect(),
        picks: picks.collect(),
        ..IceCreatureCompBin::default()
    }
}

fn ice_creatures_from_bin(bin: IceCreatureCompBin) -> IceCreatures {
    let vector =
        |at: Option<VectorBin>| at.map_or(Vec3::default(), |at| Vec3::new(at.x, at.y, at.z));
    let built = bin.built.into_iter().map(|built| BuiltCreature {
        guid: Guid(built.guid),
        gadget: GadgetId(built.gadget_id),
        scene: SceneId(built.scene_id),
        area: built.area_id,
        map_layer: built.map_layer_id,
        pos: vector(built.pos),
        rot: vector(built.rot),
        built_at: UnixMillis(built.built_at_ms),
        is_persistent: built.is_persistent,
    });
    let picks = bin.picks.into_iter().map(|pick| {
        let auto_replace = i32::try_from(pick.auto_replace).unwrap_or(0);
        let picked = Pick {
            gadget: GadgetId(pick.gadget_id),
            auto_replace: IceCreatureAutoReplaceType(auto_replace),
        };
        (pick.creature_id, picked)
    });

    IceCreatures { built: built.collect(), picks: picks.collect() }
}

pub const FISHING: PersistEntry = PersistEntry {
    tag: "feature-exploration/fishing",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<FishingRecord>(cx),
    save: |cx, out| {
        let record = cx
            .root()
            .get::<FishingRecord>()
            .copied()
            .unwrap_or_default();
        fishing_to_bin(record).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = fishing_from_bin(FishingCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

pub const ROUTINE: PersistEntry = PersistEntry {
    tag: "feature-exploration/routine",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Routines>(cx),
    save: |cx, out| {
        let routines = cx.root().get::<Routines>().cloned().unwrap_or_default();
        routines_to_bin(&routines).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = routines_from_bin(RoutineCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

/// The owner's bundles, so a guest neither loads nor overwrites them.
pub const GROUP_LINK: PersistEntry = PersistEntry {
    tag: "feature-exploration/group-link",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<GroupLinks>(cx),
    save: |cx, out| {
        let links = cx.root().get::<GroupLinks>().cloned().unwrap_or_default();
        group_links_to_bin(&links).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = group_links_from_bin(GroupLinkCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

/// The owner's plays, so a guest neither loads nor overwrites them.
pub const REGION_SEARCH: PersistEntry = PersistEntry {
    tag: "feature-exploration/region-search",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<RegionSearches>(cx),
    save: |cx, out| {
        let held = cx
            .root()
            .get::<RegionSearches>()
            .cloned()
            .unwrap_or_default();
        region_searches_to_bin(&held).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = region_searches_from_bin(RegionSearchCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

fn region_searches_to_bin(held: &RegionSearches) -> RegionSearchCompBin {
    let ids = |groups: &BTreeSet<GroupId>| groups.iter().map(|group| group.0).collect();
    let region = |(&region_id, region): (&u32, &Region)| RegionSearchRegionBin {
        region_id,
        oneoff_groups: ids(&region.oneoff),
        recycle_groups: ids(&region.recycle),
        recycle_progress: region.recycle_progress,
        ..RegionSearchRegionBin::default()
    };
    let search = |(&search_id, search): (&u32, &Search)| RegionSearchBin {
        search_id,
        state: u32::try_from(search.state.0).unwrap_or(0),
        progress: search.progress,
        regions: search.regions.iter().map(region).collect(),
        is_entered: search.is_entered,
        ..RegionSearchBin::default()
    };
    let play = |(&id, play): (&u32, &Play)| RegionSearchPlayBin {
        id,
        activity_id: play.activity_id,
        schedule_id: play.schedule_id,
        searches: play.searches.iter().map(search).collect(),
        is_entered: play.is_entered,
        ..RegionSearchPlayBin::default()
    };

    RegionSearchCompBin {
        plays: held.plays.iter().map(play).collect(),
        ..RegionSearchCompBin::default()
    }
}

/// A state this build does not know loads as not started.
fn region_searches_from_bin(bin: RegionSearchCompBin) -> RegionSearches {
    let groups = |ids: Vec<u32>| ids.into_iter().map(GroupId).collect();
    let region = |bin: RegionSearchRegionBin| {
        let region = Region {
            oneoff: groups(bin.oneoff_groups),
            recycle: groups(bin.recycle_groups),
            recycle_progress: bin.recycle_progress,
        };
        (bin.region_id, region)
    };
    let search = |bin: RegionSearchBin| {
        let state = RegionSearchState(i32::try_from(bin.state).unwrap_or(0));
        let search = Search {
            state: state.name().map_or(RegionSearchState::UNSTARTED, |_| state),
            progress: bin.progress,
            is_entered: bin.is_entered,
            regions: bin.regions.into_iter().map(region).collect(),
        };
        (bin.search_id, search)
    };
    let play = |bin: RegionSearchPlayBin| {
        let searches: BTreeMap<u32, Search> = bin.searches.into_iter().map(search).collect();
        let play = Play {
            activity_id: bin.activity_id,
            schedule_id: bin.schedule_id,
            searches,
            is_entered: bin.is_entered,
        };
        (bin.id, play)
    };

    RegionSearches { plays: bin.plays.into_iter().map(play).collect() }
}

/// A guest's opens and closes, carried home to its own world.
pub const REGION_SEARCH_PENDING: PersistEntry = PersistEntry {
    tag: "feature-exploration/region-search-pending",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<PendingChanges>(cx),
    save: |cx, out| {
        let pending = cx
            .root()
            .get::<PendingChanges>()
            .cloned()
            .unwrap_or_default();
        pending_to_bin(&pending).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = pending_from_bin(RegionSearchPendingBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

fn pending_to_bin(pending: &PendingChanges) -> RegionSearchPendingBin {
    let change = |change: &PlayChange| match *change {
        PlayChange::Open { play_id, activity_id, schedule_id, replaces } => RegionSearchChangeBin {
            is_open: true,
            play_id,
            activity_id,
            schedule_id,
            replaces: replaces.unwrap_or(0),
            ..RegionSearchChangeBin::default()
        },
        PlayChange::Close { play_id } => {
            RegionSearchChangeBin { play_id, ..RegionSearchChangeBin::default() }
        }
    };

    RegionSearchPendingBin {
        changes: pending.0.iter().map(change).collect(),
        ..RegionSearchPendingBin::default()
    }
}

fn pending_from_bin(bin: RegionSearchPendingBin) -> PendingChanges {
    let change = |bin: RegionSearchChangeBin| {
        if !bin.is_open {
            return PlayChange::Close { play_id: bin.play_id };
        }
        PlayChange::Open {
            play_id: bin.play_id,
            activity_id: bin.activity_id,
            schedule_id: bin.schedule_id,
            replaces: (bin.replaces != 0).then_some(bin.replaces),
        }
    };

    PendingChanges(bin.changes.into_iter().map(change).collect())
}

/// The owner's zones, so a guest neither loads nor overwrites them.
pub const DEATH_ZONE: PersistEntry = PersistEntry {
    tag: "feature-exploration/death-zone",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<DeathZones>(cx),
    save: |cx, out| {
        let zones = cx.root().get::<DeathZones>().cloned().unwrap_or_default();
        death_zones_to_bin(&zones).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = death_zones_from_bin(DeathZoneCompBin::decode(bytes)?);
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

fn death_zones_to_bin(zones: &DeathZones) -> DeathZoneCompBin {
    let zone =
        |(&id, &is_open): (&u32, &bool)| DeathZoneBin { id, is_open, ..DeathZoneBin::default() };

    DeathZoneCompBin {
        zones: zones.0.iter().map(zone).collect(),
        ..DeathZoneCompBin::default()
    }
}

fn death_zones_from_bin(bin: DeathZoneCompBin) -> DeathZones {
    let zones = bin.zones.into_iter();
    DeathZones(zones.map(|zone| (zone.id, zone.is_open)).collect())
}

/// The var map and last play.
///
/// The held plays and a guest's map stay runtime only.
pub const REGIONAL_PLAY: PersistEntry = PersistEntry {
    tag: "feature-exploration/regional-play",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<RegionalPlays>(cx),
    save: |cx, out| {
        let plays = cx
            .root()
            .get::<RegionalPlays>()
            .cloned()
            .unwrap_or_default();
        regional_plays_to_bin(&plays).encode(out);
        Ok(())
    },
    load: |cx, bytes| {
        let root = cx.root();
        let loaded = regional_plays_from_bin(RegionalPlayCompBin::decode(bytes)?)?;
        cx.world().entity_mut(root).insert(loaded);
        Ok(())
    },
};

fn regional_plays_to_bin(plays: &RegionalPlays) -> RegionalPlayCompBin {
    let known = plays.vars.iter().map(|(var, &value)| (var.id(), value));
    let unknown = plays.unknown_vars.iter().map(|(&id, &value)| (id, value));
    let var =
        |(r#type, value)| RegionalPlayVarBin { r#type, value, ..RegionalPlayVarBin::default() };

    RegionalPlayCompBin {
        vars: known.chain(unknown).map(var).collect(),
        last_play_name: plays.last_play.clone().unwrap_or_default(),
        ..RegionalPlayCompBin::default()
    }
}

/// An unknown var id is kept, a duplicated one fails the part.
fn regional_plays_from_bin(bin: RegionalPlayCompBin) -> Result<RegionalPlays, PartError> {
    let mut plays = RegionalPlays::default();
    let mut seen = BTreeSet::new();
    for saved in bin.vars {
        let id = saved.r#type;
        if !seen.insert(id) {
            return Err(PartError::Invalid("a regional play var is saved twice"));
        }
        match RegionalPlayVarType::from_id(id) {
            Some(var) => plays.vars.insert(var, saved.value),
            None => plays.unknown_vars.insert(id, saved.value),
        };
    }

    plays.last_play = Some(bin.last_play_name).filter(|name| !name.is_empty());

    Ok(plays)
}

fn group_links_to_bin(links: &GroupLinks) -> GroupLinkCompBin {
    let bundles = links
        .bundles
        .iter()
        .map(|(&bundle_id, bundle)| GroupLinkBundleBin {
            bundle_id,
            activity_id: bundle.activity_id,
            schedule_id: bundle.schedule_id,
            is_activated: bundle.activated,
            is_show_mark: bundle.show_mark,
            ..GroupLinkBundleBin::default()
        });
    let finished = links
        .finished
        .iter()
        .map(|(&activity_id, finished)| GroupLinkFinishBin {
            activity_id,
            schedule_id: finished.schedule_id,
            bundle_ids: finished.bundles.iter().copied().collect(),
            ..GroupLinkFinishBin::default()
        });

    GroupLinkCompBin {
        bundles: bundles.collect(),
        finished: finished.collect(),
        ..GroupLinkCompBin::default()
    }
}

fn group_links_from_bin(bin: GroupLinkCompBin) -> GroupLinks {
    let bundles = bin.bundles.into_iter().map(|bundle| {
        let record = LinkedBundle {
            activity_id: bundle.activity_id,
            schedule_id: bundle.schedule_id,
            activated: bundle.is_activated,
            show_mark: bundle.is_show_mark,
        };
        (bundle.bundle_id, record)
    });
    let finished = bin.finished.into_iter().map(|finished| {
        let record = FinishedBundles {
            schedule_id: finished.schedule_id,
            bundles: finished.bundle_ids.into_iter().collect(),
        };
        (finished.activity_id, record)
    });

    GroupLinks {
        bundles: bundles.collect(),
        finished: finished.collect(),
    }
}

fn blossoms_to_bin(blossoms: &Blossoms) -> BlossomsCompBin {
    let refreshes = blossoms.refreshes.iter().map(|(&refresh_id, record)| {
        let camps = record
            .camps
            .iter()
            .map(|(&circle_camp_id, camp)| BlossomCampBin {
                circle_camp_id,
                round: camp.round,
                state: camp.state,
                progress: camp.progress,
                is_guide_opened: camp.guide_opened,
                update_rounds: camp.moved_rounds.iter().copied().collect(),
                valid_world_level: camp.world_level,
                ..BlossomCampBin::default()
            });
        BlossomRefreshBin {
            refresh_id,
            camps: camps.collect(),
            last_refresh_time: record.last_refresh_time,
            used_camps: record.used_camps.iter().copied().collect(),
            ..BlossomRefreshBin::default()
        }
    });
    let initial = blossoms
        .initial_sections
        .iter()
        .map(
            |(&city_id, &(section_id, timestamp))| BlossomInitialSectionBin {
                city_id,
                section_id,
                timestamp,
                ..BlossomInitialSectionBin::default()
            },
        );

    BlossomsCompBin {
        refreshes: refreshes.collect(),
        recent_used_sections: blossoms.recent_sections.clone(),
        initial_sections: initial.collect(),
        ..BlossomsCompBin::default()
    }
}

fn blossoms_from_bin(bin: BlossomsCompBin) -> Blossoms {
    let refreshes = bin.refreshes.into_iter().map(|refresh| {
        let refresh_id = refresh.refresh_id;
        let camps = refresh.camps.into_iter().map(|camp| {
            let record = Camp {
                refresh_id,
                round: camp.round,
                state: camp.state,
                progress: camp.progress,
                guide_opened: camp.is_guide_opened,
                moved_rounds: camp.update_rounds.into_iter().collect(),
                world_level: camp.valid_world_level,
                delay_unload: BTreeSet::new(),
            };
            (camp.circle_camp_id, record)
        });
        let record = RefreshRecord {
            camps: camps.collect(),
            last_refresh_time: refresh.last_refresh_time,
            used_camps: refresh.used_camps.into_iter().collect(),
        };
        (refresh_id, record)
    });
    let initial = bin
        .initial_sections
        .into_iter()
        .map(|section| (section.city_id, (section.section_id, section.timestamp)));

    Blossoms {
        refreshes: refreshes.collect(),
        recent_sections: bin.recent_used_sections,
        initial_sections: initial.collect(),
    }
}

fn cities_to_bin(cities: &Cities) -> CitiesCompBin {
    let cities = cities.0.iter().map(|(city, record)| CityBin {
        city_id: city.0,
        level: record.level,
        crystal_num: record.crystals,
        ..CityBin::default()
    });

    CitiesCompBin {
        cities: cities.collect(),
        ..CitiesCompBin::default()
    }
}

fn cities_from_bin(bin: CitiesCompBin) -> Cities {
    let cities = bin.cities.into_iter().map(|city| {
        let record = CityRecord {
            level: city.level.max(1),
            crystals: city.crystal_num,
        };
        (CityId(city.city_id), record)
    });

    Cities(cities.collect())
}

fn offerings_to_bin(offerings: &Offerings) -> OfferingsCompBin {
    let offerings = offerings
        .0
        .iter()
        .map(|(&offering_id, record)| OfferingBin {
            offering_id,
            level: record.level,
            taken_level_rewards: record.taken_level_rewards.iter().copied().collect(),
            is_need_notify_new_max: record.new_max_level,
            last_version_max_level: record.last_version_max_level,
            is_first_interact: record.first_interact,
            is_taken_pari_finish_reward: record.pari_finish_taken,
            pari_got_points: record
                .pari_got
                .iter()
                .map(|&(group, config)| PariPointBin {
                    group_id: group.0,
                    config_id: config.0,
                    ..PariPointBin::default()
                })
                .collect(),
            ..OfferingBin::default()
        });

    OfferingsCompBin {
        offerings: offerings.collect(),
        ..OfferingsCompBin::default()
    }
}

fn offerings_from_bin(bin: OfferingsCompBin) -> Offerings {
    let offerings = bin.offerings.into_iter().map(|offering| {
        let pari_got = offering
            .pari_got_points
            .iter()
            .map(|point| (GroupId(point.group_id), ConfigId(point.config_id)));
        let record = OfferingRecord {
            level: offering.level,
            taken_level_rewards: offering.taken_level_rewards.into_iter().collect(),
            new_max_level: offering.is_need_notify_new_max,
            last_version_max_level: offering.last_version_max_level,
            first_interact: offering.is_first_interact,
            pari_finish_taken: offering.is_taken_pari_finish_reward,
            pari_got: pari_got.collect(),
        };
        (offering.offering_id, record)
    });

    Offerings(offerings.collect())
}

fn explore_to_bin(explore: &AreaExplore) -> ExploreCompBin {
    let areas = explore.0.iter().map(|(&area_id, area)| AreaBin {
        area_id,
        points: area.points,
        events: area.events,
        unlocked_points: area.unlocked_points.iter().map(|point| point.0).collect(),
        temples: area
            .temples
            .iter()
            .map(|&(group, config)| AreaTempleBin {
                group_id: group.0,
                config_id: config.0,
                ..AreaTempleBin::default()
            })
            .collect(),
        ..AreaBin::default()
    });

    ExploreCompBin {
        areas: areas.collect(),
        ..ExploreCompBin::default()
    }
}

fn explore_from_bin(bin: ExploreCompBin) -> AreaExplore {
    let areas = bin.areas.into_iter().map(|area| {
        let temples = area
            .temples
            .iter()
            .map(|temple| (GroupId(temple.group_id), ConfigId(temple.config_id)));
        let points = AreaPoints {
            points: area.points,
            events: area.events,
            unlocked_points: area.unlocked_points.iter().copied().map(PointId).collect(),
            temples: temples.collect(),
        };
        (area.area_id, points)
    });

    AreaExplore(areas.collect())
}

fn reputation_to_bin(reputation: &Reputation) -> ReputationCompBin {
    let cities = reputation.0.iter().map(|(city, record)| CityReputationBin {
        city_id: city.0,
        level: record.level,
        exp: record.exp,
        taken_level_rewards: record.level_rewards.iter().copied().collect(),
        taken_parent_quests: record.parent_quest_rewards.iter().map(|id| id.0).collect(),
        taken_explore_rewards: record.explore_rewards.iter().copied().collect(),
        requests: record
            .requests
            .iter()
            .map(|(&request_id, slot)| CityReputationRequestBin {
                request_id,
                quest_id: slot.quest.0,
                is_taken_reward: slot.reward_taken,
                ..CityReputationRequestBin::default()
            })
            .collect(),
        history_requests: record.history.iter().copied().collect(),
        last_request_refresh_time: record.last_request_refresh,
        is_new_request: record.new_request,
        ..CityReputationBin::default()
    });

    ReputationCompBin {
        cities: cities.collect(),
        ..ReputationCompBin::default()
    }
}

fn reputation_from_bin(bin: ReputationCompBin) -> Reputation {
    let cities = bin.cities.into_iter().map(|city| {
        let parent_quests = city.taken_parent_quests.into_iter().map(MainQuestId);
        let requests = city.requests.into_iter().map(|request| {
            let slot = RequestSlot {
                quest: QuestId(request.quest_id),
                reward_taken: request.is_taken_reward,
            };
            (request.request_id, slot)
        });
        let record = CityReputation {
            level: city.level.max(1),
            exp: city.exp,
            level_rewards: city.taken_level_rewards.into_iter().collect(),
            parent_quest_rewards: parent_quests.collect(),
            explore_rewards: city.taken_explore_rewards.into_iter().collect(),
            requests: requests.collect(),
            history: city.history_requests.into_iter().collect(),
            last_request_refresh: city.last_request_refresh_time,
            new_request: city.is_new_request,
        };
        (CityId(city.city_id), record)
    });

    Reputation(cities.collect())
}

fn investigation_to_bin(records: &Investigations) -> InvestigationCompBin {
    let chapters = records
        .chapters
        .iter()
        .map(|(&id, chapter)| InvestigationBin {
            id,
            progress: chapter.progress,
            is_taken_reward: chapter.reward_taken,
            ..InvestigationBin::default()
        });

    InvestigationCompBin {
        chapters: chapters.collect(),
        finished_targets: records.targets_finished.iter().copied().collect(),
        rewarded_targets: records.targets_rewarded.iter().copied().collect(),
        is_today_quest_daily_notify_ack: records.daily_notify_read,
        ..InvestigationCompBin::default()
    }
}

fn investigation_from_bin(bin: InvestigationCompBin) -> Investigations {
    let chapters = bin.chapters.into_iter().map(|chapter| {
        let record = ChapterRecord {
            progress: chapter.progress,
            reward_taken: chapter.is_taken_reward,
        };
        (chapter.id, record)
    });

    Investigations {
        chapters: chapters.collect(),
        targets_finished: bin.finished_targets.into_iter().collect(),
        targets_rewarded: bin.rewarded_targets.into_iter().collect(),
        daily_notify_read: bin.is_today_quest_daily_notify_ack,
    }
}

fn tribes_to_bin(tribes: &Tribes, taken: &TakenTotalRewards) -> TribesCompBin {
    let tribes = tribes.0.iter().map(|(tribe, record)| TribeBin {
        tribe_id: tribe.0,
        level: record.level,
        exp: record.exp,
        taken_level_rewards: record.level_rewards.iter().copied().collect(),
        taken_explore_rewards: record.explore_rewards.iter().copied().collect(),
        taken_parent_quests: record.parent_quest_rewards.iter().map(|id| id.0).collect(),
        ..TribeBin::default()
    });

    TribesCompBin {
        tribes: tribes.collect(),
        taken_total_rewards: taken.0.iter().copied().collect(),
        ..TribesCompBin::default()
    }
}

fn tribes_from_bin(bin: TribesCompBin) -> (Tribes, TakenTotalRewards) {
    let tribes = bin.tribes.into_iter().map(|tribe| {
        let parent_quests = tribe.taken_parent_quests.into_iter().map(MainQuestId);
        let record = TribeReputation {
            level: tribe.level,
            exp: tribe.exp,
            level_rewards: tribe.taken_level_rewards.into_iter().collect(),
            explore_rewards: tribe.taken_explore_rewards.into_iter().collect(),
            parent_quest_rewards: parent_quests.collect(),
        };
        (TribeId(tribe.tribe_id), record)
    });

    let taken = TakenTotalRewards(bin.taken_total_rewards.into_iter().collect());

    (Tribes(tribes.collect()), taken)
}

fn pair_to_bin(pair: HuntingPair) -> HuntingPairBin {
    HuntingPairBin {
        refresh_id: pair.refresh_id,
        monster_config_id: pair.monster,
        ..HuntingPairBin::default()
    }
}

fn pair_from_bin(bin: Option<HuntingPairBin>) -> HuntingPair {
    let bin = bin.unwrap_or_default();
    HuntingPair {
        refresh_id: bin.refresh_id,
        monster: bin.monster_config_id,
    }
}

fn natlan_bounties_to_bin(bounties: &NatlanBounties) -> NatlanBountyCompBin {
    let taken = bounties.taken;
    NatlanBountyCompBin {
        taken_region_id: taken.map_or(0, |bounty| bounty.region),
        taken_tribe_id: taken.map_or(0, |bounty| bounty.tribe.0),
        last_refresh_time: bounties.last_refresh,
        week_finished: bounties.week_finished,
        ..NatlanBountyCompBin::default()
    }
}

fn natlan_bounties_from_bin(bin: NatlanBountyCompBin) -> NatlanBounties {
    let taken = (bin.taken_region_id != 0).then_some(TakenBounty {
        region: bin.taken_region_id,
        tribe: TribeId(bin.taken_tribe_id),
    });
    NatlanBounties {
        taken,
        last_refresh: bin.last_refresh_time,
        week_finished: bin.week_finished,
    }
}

fn natlan_donations_to_bin(donations: &NatlanDonations) -> NatlanDonationCompBin {
    let slots = donations.slots.iter().map(|slot| NatlanDonationSlotBin {
        donation_id: slot.donation_id,
        tribe_id: slot.tribe.map_or(0, |tribe| tribe.0),
        ..NatlanDonationSlotBin::default()
    });
    NatlanDonationCompBin {
        slots: slots.collect(),
        last_refresh_time: donations.last_refresh,
        ..NatlanDonationCompBin::default()
    }
}

fn natlan_donations_from_bin(bin: NatlanDonationCompBin) -> NatlanDonations {
    let slots = bin.slots.into_iter().map(|slot| DonationSlot {
        donation_id: slot.donation_id,
        tribe: (slot.tribe_id != 0).then_some(TribeId(slot.tribe_id)),
    });
    NatlanDonations {
        slots: slots.collect(),
        last_refresh: bin.last_refresh_time,
    }
}

fn hunting_to_bin(hunting: &Hunting) -> HuntingCompBin {
    let offers = hunting.offers.iter().map(|offer| HuntingOfferBin {
        pair: Some(pair_to_bin(offer.pair)),
        city_id: offer.city.0,
        difficulty: offer.difficulty.code().unwrap_or(0),
        state: match offer.state {
            OfferState::Started => 1,
            OfferState::Unstarted => 2,
            OfferState::Succeeded => 3,
        },
        ..HuntingOfferBin::default()
    });

    HuntingCompBin {
        offers: offers.collect(),
        week_finished: hunting
            .week_finished
            .iter()
            .copied()
            .map(pair_to_bin)
            .collect(),
        last_refresh_time: hunting.last_refresh,
        week_refresh_ids: hunting.week_refresh_ids.iter().copied().collect(),
        week_monster_ids: hunting.week_monsters.iter().copied().collect(),
        is_new_hunting: hunting.new_hunting,
        ..HuntingCompBin::default()
    }
}

fn hunting_from_bin(bin: HuntingCompBin) -> Hunting {
    let offers = bin.offers.into_iter().map(|offer| HuntingOffer {
        pair: pair_from_bin(offer.pair),
        city: CityId(offer.city_id),
        difficulty: HuntingDifficulty::ALL
            .into_iter()
            .find(|difficulty| difficulty.code() == Some(offer.difficulty))
            .unwrap_or_default(),
        state: match offer.state {
            1 => OfferState::Started,
            3 => OfferState::Succeeded,
            _ => OfferState::Unstarted,
        },
    });

    Hunting {
        offers: offers.collect(),
        week_finished: bin
            .week_finished
            .into_iter()
            .map(|pair| pair_from_bin(Some(pair)))
            .collect(),
        last_refresh: bin.last_refresh_time,
        week_refresh_ids: bin.week_refresh_ids.into_iter().collect(),
        week_monsters: bin.week_monster_ids.into_iter().collect(),
        new_hunting: bin.is_new_hunting,
    }
}

fn aranara_to_bin(record: &AranaraCollections) -> AranaraCompBin {
    let suites = record
        .0
        .iter()
        .map(|(&collection_type, states)| AranaraSuiteBin {
            collection_type,
            states: states.clone(),
            ..AranaraSuiteBin::default()
        });

    AranaraCompBin {
        suites: suites.collect(),
        ..AranaraCompBin::default()
    }
}

fn aranara_from_bin(bin: AranaraCompBin) -> AranaraCollections {
    let suites = bin.suites.into_iter().map(|suite| {
        let states = suite.states.into_iter().filter(|&(_, state)| state != 0);
        (suite.collection_type, states.collect())
    });

    AranaraCollections(suites.collect())
}

fn fishing_to_bin(record: FishingRecord) -> FishingCompBin {
    FishingCompBin {
        last_fish_rod: record.last_rod.0,
        ..FishingCompBin::default()
    }
}

fn fishing_from_bin(bin: FishingCompBin) -> FishingRecord {
    FishingRecord { last_rod: ItemId(bin.last_fish_rod) }
}

fn routines_to_bin(routines: &Routines) -> RoutineCompBin {
    let types = routines.0.iter().map(|(&routine_type, record)| {
        let routines = record
            .routines
            .iter()
            .map(|(&routine_id, routine)| RoutineBin {
                routine_id,
                progress: routine.progress,
                is_finished: routine.finished,
                ..RoutineBin::default()
            });
        RoutineTypeBin {
            routine_type,
            finished_num: record.finished_num,
            last_refresh_time: record.last_refresh,
            routines: routines.collect(),
            ..RoutineTypeBin::default()
        }
    });

    RoutineCompBin {
        types: types.collect(),
        ..RoutineCompBin::default()
    }
}

fn routines_from_bin(bin: RoutineCompBin) -> Routines {
    let types = bin.types.into_iter().map(|kind| {
        let routines = kind.routines.into_iter().map(|routine| {
            let progress = RoutineProgress {
                progress: routine.progress,
                finished: routine.is_finished,
            };
            (routine.routine_id, progress)
        });
        let record = RoutineTypeRecord {
            finished_num: kind.finished_num,
            last_refresh: kind.last_refresh_time,
            routines: routines.collect(),
        };
        (kind.routine_type, record)
    });

    Routines(types.collect())
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    fn decode<M: Message + Default>(bin: impl Message) -> M {
        let mut bytes = Vec::new();
        bin.encode(&mut bytes);

        M::decode(&bytes[..]).unwrap()
    }

    #[test]
    fn cities_round_trip() {
        let cities = Cities(BTreeMap::from([
            (CityId(1), CityRecord { level: 4, crystals: 3 }),
            (CityId(2), CityRecord::default()),
        ]));
        let loaded = cities_from_bin(decode(cities_to_bin(&cities)));

        assert_eq!(loaded, cities);
    }

    #[test]
    fn offerings_round_trip() {
        let tree = OfferingRecord {
            level: 12,
            taken_level_rewards: BTreeSet::from([1, 2, 5]),
            new_max_level: true,
            last_version_max_level: 30,
            first_interact: true,
            pari_finish_taken: true,
            pari_got: BTreeSet::from([(GroupId(133101047), ConfigId(47001))]),
        };
        let offerings = Offerings(BTreeMap::from([(2, tree), (5, OfferingRecord::default())]));
        let loaded = offerings_from_bin(decode(offerings_to_bin(&offerings)));

        assert_eq!(loaded, offerings);
    }

    #[test]
    fn blossoms_round_trip_without_the_delayed_unloads() {
        let camp = Camp {
            refresh_id: 1,
            round: 3,
            state: 2,
            progress: 4,
            guide_opened: true,
            moved_rounds: BTreeSet::from([1, 2]),
            world_level: 5,
            delay_unload: BTreeSet::new(),
        };
        let record = RefreshRecord {
            camps: BTreeMap::from([(101, camp.clone())]),
            last_refresh_time: 1_795_003_200,
            used_camps: BTreeSet::from([100, 101]),
        };
        let blossoms = Blossoms {
            refreshes: BTreeMap::from([(1, record)]),
            recent_sections: BTreeMap::from([(1001, 1_795_003_200)]),
            initial_sections: BTreeMap::from([(1, (1001, 1_795_003_200))]),
        };
        let mut delayed = blossoms.clone();
        let live = delayed.refreshes.get_mut(&1).unwrap();
        live.camps.get_mut(&101).unwrap().delay_unload.insert(100);

        let loaded = blossoms_from_bin(decode(blossoms_to_bin(&delayed)));

        assert_eq!(loaded, blossoms);
    }

    #[test]
    fn area_points_round_trip() {
        let explore = AreaExplore(BTreeMap::from([
            (
                1,
                AreaPoints {
                    points: 70,
                    events: 3,
                    unlocked_points: BTreeSet::from([PointId(7)]),
                    temples: BTreeSet::from([(GroupId(133003001), ConfigId(328001))]),
                },
            ),
            (
                6,
                AreaPoints { points: 1, events: 1, ..AreaPoints::default() },
            ),
        ]));
        let loaded = explore_from_bin(decode(explore_to_bin(&explore)));

        assert_eq!(loaded, explore);
    }

    #[test]
    fn city_reputation_round_trips() {
        let accepted = RequestSlot { quest: QuestId(7070101), reward_taken: true };
        let record = CityReputation {
            level: 4,
            exp: 120,
            level_rewards: BTreeSet::from([1, 2]),
            parent_quest_rewards: BTreeSet::from([MainQuestId(391)]),
            explore_rewards: BTreeSet::from([101]),
            requests: BTreeMap::from([(1001, accepted), (1002, RequestSlot::default())]),
            history: [1003, 1001].into(),
            last_request_refresh: 1_795_003_200,
            new_request: true,
        };
        let reputation = Reputation(BTreeMap::from([
            (CityId(1), record),
            (CityId(2), CityReputation::default()),
        ]));

        let loaded = reputation_from_bin(decode(reputation_to_bin(&reputation)));

        assert_eq!(loaded, reputation);
    }

    #[test]
    fn investigations_round_trip() {
        let chapter = ChapterRecord { progress: 3, reward_taken: true };
        let records = Investigations {
            chapters: BTreeMap::from([(1, chapter), (2, ChapterRecord::default())]),
            targets_finished: BTreeSet::from([2001]),
            targets_rewarded: BTreeSet::from([1001, 1002, 1003]),
            daily_notify_read: true,
        };
        let loaded = investigation_from_bin(decode(investigation_to_bin(&records)));

        assert_eq!(loaded, records);
    }

    #[test]
    fn tribes_round_trip() {
        let record = TribeReputation {
            level: 2,
            exp: 40,
            level_rewards: BTreeSet::from([1, 2]),
            explore_rewards: BTreeSet::from([3]),
            parent_quest_rewards: BTreeSet::from([MainQuestId(15000)]),
        };
        let tribes = Tribes(BTreeMap::from([
            (TribeId(1), record),
            (TribeId(2), TribeReputation::default()),
        ]));
        let taken = TakenTotalRewards(BTreeSet::from([1, 6]));

        let loaded = tribes_from_bin(decode(tribes_to_bin(&tribes, &taken)));

        assert_eq!(loaded, (tribes, taken));
    }

    #[test]
    fn bounties_round_trip() {
        let pair = HuntingPair { refresh_id: 78, monster: 35012 };
        let offer = HuntingOffer {
            pair,
            city: CityId(5),
            difficulty: HuntingDifficulty::Hard,
            state: OfferState::Succeeded,
        };
        let hunting = Hunting {
            offers: vec![offer],
            week_finished: vec![pair],
            last_refresh: 1_795_003_200,
            week_refresh_ids: BTreeSet::from([78]),
            week_monsters: BTreeSet::from([35012]),
            new_hunting: true,
        };

        let loaded = hunting_from_bin(decode(hunting_to_bin(&hunting)));

        assert_eq!(loaded, hunting);
    }

    #[test]
    fn natlan_bounties_round_trip() {
        let taken = TakenBounty { region: 101, tribe: TribeId(2) };
        let bounties = NatlanBounties {
            taken: Some(taken),
            last_refresh: 1_795_003_200,
            week_finished: 2,
        };
        let empty = NatlanBounties::default();

        let loaded = natlan_bounties_from_bin(decode(natlan_bounties_to_bin(&bounties)));
        let loaded_empty = natlan_bounties_from_bin(decode(natlan_bounties_to_bin(&empty)));

        assert_eq!(loaded, bounties);
        assert_eq!(loaded_empty, empty);
    }

    #[test]
    fn intelligence_round_trips() {
        let record = Intelligence {
            scanned: BTreeMap::from([(670001, AvatarId(10000122)), (670005, AvatarId(10000124))]),
            bought: BTreeSet::from([1, 4]),
            week_scans: 2,
            last_refresh: UnixMillis(1_795_003_200_000),
        };

        let loaded = intelligence_from_bin(decode(intelligence_to_bin(&record)));

        assert_eq!(loaded, record);
    }

    #[test]
    fn natlan_donations_round_trip() {
        let donated = DonationSlot { donation_id: 1001, tribe: Some(TribeId(2)) };
        let open = DonationSlot { donation_id: 1008, tribe: None };
        let donations = NatlanDonations {
            slots: vec![donated, open],
            last_refresh: 1_795_003_200,
        };

        let loaded = natlan_donations_from_bin(decode(natlan_donations_to_bin(&donations)));

        assert_eq!(loaded, donations);
    }

    #[test]
    fn aranara_states_round_trip() {
        let record = AranaraCollections(BTreeMap::from([(1, BTreeMap::from([(1, 1), (15, 3)]))]));
        let loaded = aranara_from_bin(decode(aranara_to_bin(&record)));

        assert_eq!(loaded, record);
    }

    #[test]
    fn the_last_fishing_rod_round_trips_and_starts_at_0() {
        let record = FishingRecord { last_rod: ItemId(150002) };

        let loaded = fishing_from_bin(decode(fishing_to_bin(record)));
        let fresh = fishing_from_bin(FishingCompBin::default());

        assert_eq!(loaded, record);
        assert_eq!(fresh.last_rod, ItemId(0));
    }

    #[test]
    fn routines_round_trip() {
        let finished = RoutineProgress { progress: 4, finished: true };
        let record = RoutineTypeRecord {
            finished_num: 1,
            last_refresh: 1_795_003_200,
            routines: BTreeMap::from([(10001, finished), (10003, RoutineProgress::default())]),
        };
        let routines = Routines(BTreeMap::from([(1, record)]));

        let loaded = routines_from_bin(decode(routines_to_bin(&routines)));

        assert_eq!(loaded, routines);
    }

    #[test]
    fn group_links_round_trip() {
        let bundle = LinkedBundle {
            activity_id: 2016,
            schedule_id: 2016001,
            activated: true,
            show_mark: false,
        };
        let finished = FinishedBundles {
            schedule_id: 2016001,
            bundles: BTreeSet::from([20160107, 20160108]),
        };
        let links = GroupLinks {
            bundles: BTreeMap::from([(20160112, bundle), (20160113, LinkedBundle::default())]),
            finished: BTreeMap::from([(2016, finished)]),
        };

        let loaded = group_links_from_bin(decode(group_links_to_bin(&links)));

        assert_eq!(loaded, links);
    }

    #[test]
    fn death_zones_round_trip() {
        let zones = DeathZones(BTreeMap::from([(330101, true), (330111, false)]));
        let loaded = death_zones_from_bin(decode(death_zones_to_bin(&zones)));

        assert_eq!(loaded, zones);
    }

    #[test]
    fn regional_plays_save_the_own_vars_and_the_last_play_only() {
        let pressure = RegionalPlayVarType::MichiaeMatsuriDarkPressure;
        let crystal = RegionalPlayVarType::MichiaeMatsuriCrystalEnergy;
        let plays = RegionalPlays {
            plays: BTreeMap::from([("MichiaeMatsuri".to_owned(), 1)]),
            vars: BTreeMap::from([(pressure, 40.0), (crystal, 200.0)]),
            guest_vars: BTreeMap::from([(crystal, 330.0)]),
            unknown_vars: BTreeMap::new(),
            last_play: Some("MichiaeMatsuri".to_owned()),
        };

        let loaded = regional_plays_from_bin(decode(regional_plays_to_bin(&plays))).unwrap();

        let saved = RegionalPlays {
            vars: plays.vars.clone(),
            last_play: plays.last_play.clone(),
            ..RegionalPlays::default()
        };
        assert_eq!(loaded, saved);
    }

    fn saved_vars(vars: &[(u32, f32)]) -> RegionalPlayCompBin {
        let var = |&(r#type, value): &(u32, f32)| RegionalPlayVarBin {
            r#type,
            value,
            ..RegionalPlayVarBin::default()
        };
        RegionalPlayCompBin {
            vars: vars.iter().map(var).collect(),
            ..RegionalPlayCompBin::default()
        }
    }

    #[test]
    fn a_saved_var_this_build_does_not_know_is_written_back() {
        let saved = saved_vars(&[(2500, 40.0), (9999, 7.0)]);
        let loaded = regional_plays_from_bin(saved.clone()).unwrap();

        assert_eq!(regional_plays_to_bin(&loaded), saved);
    }

    #[test]
    fn a_var_saved_twice_fails_the_load() {
        let loaded = regional_plays_from_bin(saved_vars(&[(9999, 1.0), (9999, 2.0)]));
        assert!(matches!(loaded, Err(PartError::Invalid(_))));
    }

    #[test]
    fn an_ice_creature_saved_before_its_flag_loads_as_one_that_goes() {
        let row = BuiltIceCreatureBin { guid: 7, ..BuiltIceCreatureBin::default() };
        let bin = IceCreatureCompBin { built: vec![row], ..IceCreatureCompBin::default() };

        assert!(!ice_creatures_from_bin(bin).built[0].is_persistent);
    }

    #[test]
    fn region_searches_round_trip() {
        let region = Region {
            oneoff: [GroupId(133_102_111)].into(),
            recycle: [GroupId(133_102_107), GroupId(133_102_096)].into(),
            recycle_progress: 3,
        };
        let search = Search {
            state: RegionSearchState::WAIT_REWARD,
            progress: 15,
            is_entered: true,
            regions: [(3_102_001, region)].into(),
        };
        let play = Play {
            activity_id: 5020,
            schedule_id: 5_020_001,
            searches: [(10_010_101, search)].into(),
            is_entered: true,
        };
        let held = RegionSearches { plays: [(1001, play)].into() };

        let loaded = region_searches_from_bin(decode(region_searches_to_bin(&held)));

        assert_eq!(loaded, held);
    }

    #[test]
    fn pending_region_search_changes_round_trip() {
        let open = PlayChange::Open {
            play_id: 1001,
            activity_id: 5020,
            schedule_id: 5_020_001,
            replaces: Some(1002),
        };
        let plain_open = PlayChange::Open {
            replaces: None,
            play_id: 1002,
            activity_id: 5020,
            schedule_id: 5_020_001,
        };
        let close = PlayChange::Close { play_id: 1001 };
        let pending = PendingChanges(vec![open, close, plain_open]);

        let loaded = pending_from_bin(decode(pending_to_bin(&pending)));

        assert_eq!(loaded, pending);
    }

    #[test]
    fn only_blossoms_area_points_group_links_and_death_zones_belong_to_the_world_owner() {
        assert_eq!(BLOSSOM.scope, PersistScope::WorldOwner);
        assert_eq!(EXPLORE.scope, PersistScope::WorldOwner);
        assert_eq!(GROUP_LINK.scope, PersistScope::WorldOwner);
        assert_eq!(REGION_SEARCH.scope, PersistScope::WorldOwner);
        assert_eq!(REGION_SEARCH_PENDING.scope, PersistScope::Player);
        assert_eq!(DEATH_ZONE.scope, PersistScope::WorldOwner);
        assert_eq!(CITY.scope, PersistScope::Player);
        assert_eq!(REGIONAL_PLAY.scope, PersistScope::Player);
        assert_eq!(OFFERING.scope, PersistScope::Player);
        assert_eq!(REPUTATION.scope, PersistScope::Player);
        assert_eq!(INVESTIGATION.scope, PersistScope::Player);
        assert_eq!(TRIBAL.scope, PersistScope::Player);
        assert_eq!(HUNTING.scope, PersistScope::Player);
        assert_eq!(NATLAN_BOUNTY.scope, PersistScope::Player);
        assert_eq!(ARANARA.scope, PersistScope::Player);
        assert_eq!(FISHING.scope, PersistScope::Player);
        assert_eq!(ROUTINE.scope, PersistScope::Player);
    }
}
