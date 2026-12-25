//! The Shadow Realm page of the Snezhnaya Adventure Journal: the open places and what is left there.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::scene_progress::is_point_unlocked;
use open_shen_player_quest::event::QuestStateChanged;
use open_shen_player_quest::is_quest_finished;
use open_shen_player_quest::state::QuestState;
use open_shen_proto::game::{SnezhnayaBookGreyAreaInfo, SnezhnayaBookGreyAreaNotify};
use open_shen_resources::{ResourcePack, ShadowRealmRow};
use open_shen_types::{SceneId, Vec3};
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_group::scripts::oneoff_gather::dead_oneoff_gadgets;

use crate::login::burst::RANK_QUEST;

const MAIN_WORLD: SceneId = SceneId(3);

/// In metres, farther than any place's own wingdrops lie from its point.
const PLACE_REACH: f32 = 1000.0;

pub(super) fn register(r: &mut Registrar) {
    r.login_notify(RANK_QUEST, notify);
    r.on_event(quest_changed);
    r.on_event(point_unlocked);
    r.on_event(wingdrop_gathered);
}

/// A place and the Shadow Wingdrops around it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    id: u32,
    pos: Vec3,
    got: u32,
    total: u32,
}

/// Counts a wingdrop at the nearest place in reach.
fn count_wingdrop(places: &mut [Place], pos: Vec3, is_got: bool) {
    let nearest = places
        .iter_mut()
        .map(|place| (place.pos.distance(pos), place))
        .filter(|(distance, _)| *distance <= PLACE_REACH)
        .min_by(|(a, _), (b, _)| a.total_cmp(b));

    if let Some((_, place)) = nearest {
        place.total += 1;
        place.got += u32::from(is_got);
    }
}

/// The places the server speaks for, the shooting range being the client's.
fn rows(data: &ResourcePack) -> impl Iterator<Item = &ShadowRealmRow> {
    let rows = data.quest().snezhnaya_journal.shadow_realms.iter();
    rows.filter(|row| !row.is_shooting_range)
}

fn is_open(world: &World, player: Entity, row: &ShadowRealmRow) -> bool {
    if row.quest.0 != 0 {
        return is_quest_finished(world, player, row.quest);
    }

    is_point_unlocked(world, player, MAIN_WORLD, row.point())
}

fn counted_places(world: &World, data: &ResourcePack) -> Vec<Place> {
    let points = data.scene().points.get(&MAIN_WORLD);
    let place = |row: &ShadowRealmRow| {
        let point = points?.get(row.point())?;
        Some(Place { id: row.id, pos: point.pos, got: 0, total: 0 })
    };
    let mut places: Vec<Place> = rows(data).filter_map(place).collect();

    let scripts = world.get_resource::<SceneScripts>();
    let Some(groups) = scripts.and_then(|scripts| scripts.0.get(&MAIN_WORLD)) else {
        return places;
    };

    let wingdrops = &data.quest().snezhnaya_journal.wingdrops;
    let gathers = data.gadget().gathers.iter();
    let gathers = gathers.filter(|row| wingdrops.contains(&row.gadget_id));
    let mut dead = BTreeMap::new();
    for point in gathers.flat_map(|row| groups.oneoff_gathers.of_type(row.point_type)) {
        let dead = dead
            .entry(point.group)
            .or_insert_with(|| dead_oneoff_gadgets(world, MAIN_WORLD, point.group));
        count_wingdrop(&mut places, point.pos, dead.contains(&point.config));
    }

    places
}

/// Sends the whole page, in the player's own open world, whose wingdrops are theirs.
fn notify(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let owner = *world.resource::<WorldOwner>();
    let data = world.resource::<GameData>().0.clone();
    if uid != owner.uid || owner.kind != WorldKind::Big || rows(&data).next().is_none() {
        return;
    }

    let places = counted_places(world, &data);
    let info = |row: &ShadowRealmRow| {
        let place = places.iter().find(|place| place.id == row.id);
        SnezhnayaBookGreyAreaInfo {
            id: row.id,
            is_unlocked: is_open(world, player, row),
            cur_num: place.map_or(0, |place| place.got),
            max_num: place.map_or(0, |place| place.total),
            ..SnezhnayaBookGreyAreaInfo::default()
        }
    };
    let notify = SnezhnayaBookGreyAreaNotify {
        grey_area_list: rows(&data).map(info).collect(),
        ..SnezhnayaBookGreyAreaNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

fn quest_changed(world: &mut World, event: &QuestStateChanged) {
    let data = world.resource::<GameData>().0.clone();
    let opens = rows(&data).any(|row| row.quest == event.quest_id);
    if event.state != QuestState::Finished || !opens {
        return;
    }

    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        notify(world, player);
    }
}

fn point_unlocked(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::PointUnlocked { scene_id, point_id } = event.kind else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    if scene_id == MAIN_WORLD && rows(&data).any(|row| row.point() == point_id) {
        notify(world, event.player);
    }
}

fn wingdrop_gathered(world: &mut World, event: &Gathered) {
    let data = world.resource::<GameData>().0.clone();
    let wingdrops = &data.quest().snezhnaya_journal.wingdrops;
    if !wingdrops.contains(&event.gadget_id) {
        return;
    }

    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        notify(world, player);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::scene_progress::unlock_point;
    use open_shen_resources::{
        QuestTables, ScenePoint, ScenePointKind, ScenePoints, SceneTables, Table,
    };
    use open_shen_types::{PointId, QuestId, Uid, UnixMillis};

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack, scene_three_preset};

    const OWNER: Uid = Uid(1);
    /// 7.3's Maintenance Center, Kresnik Kristall Mines and Edge of Survival.
    const CENTER: u32 = 1002;
    const MINES: u32 = 2001;
    const SHOOTING_RANGE: u32 = 1006;
    const CENTER_WAYPOINT: PointId = PointId(2174);
    const MINES_WAYPOINT: PointId = PointId(2354);

    fn pack() -> ResourcePack {
        let place = |id, waypoint, quest| ShadowRealmRow {
            id,
            waypoint,
            quest: QuestId(quest),
            is_shooting_range: id == SHOOTING_RANGE,
            ..ShadowRealmRow::default()
        };
        let places = vec![
            place(CENTER, CENTER_WAYPOINT, 0),
            place(MINES, MINES_WAYPOINT, 7_711_317),
            place(SHOOTING_RANGE, PointId(0), 0),
        ];
        let waypoint = |id| {
            let kind = ScenePointKind::SceneTransPoint;
            (id, ScenePoint { kind, ..ScenePoint::default() })
        };
        let points = ScenePoints {
            points: [CENTER_WAYPOINT, MINES_WAYPOINT].map(waypoint).into(),
            ..ScenePoints::default()
        };

        let mut pack = fixture_pack();
        pack.set_scene(SceneTables {
            points: [(MAIN_WORLD, points)].into(),
            ..SceneTables::default()
        });
        let mut quests = QuestTables::default();
        quests.snezhnaya_journal.shadow_realms = Table::from_rows("places", places).unwrap();
        pack.set_quest(quests);

        pack
    }

    #[test]
    fn a_waypoint_opens_its_place_but_not_one_that_waits_for_a_quest() {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_world_gadget::PLUGIN);
        registrar.add(open_shen_feature_exploration::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack()),
            now: UnixMillis(1_000_000),
        };
        let preset = scene_three_preset("");
        let parts = registry.new_world(&init, &|world| preset.insert(world));
        let (mut world, mut react) = (parts.world, parts.react);
        let player = registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();

        for point in [CENTER_WAYPOINT, MINES_WAYPOINT] {
            assert!(unlock_point(&mut world, player, MAIN_WORLD, point));
        }
        settle(
            &mut world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );

        let sent = world.resource_mut::<Outbox>().take();
        let pages = sent
            .into_iter()
            .filter_map(|sent| SnezhnayaBookGreyAreaNotify::try_from(sent.packet).ok());
        let page = pages.last().unwrap().grey_area_list;
        let open: Vec<_> = page
            .iter()
            .map(|info| (info.id, info.is_unlocked))
            .collect();
        assert_eq!(open, [(CENTER, true), (MINES, false)]);
    }

    #[test]
    fn a_wingdrop_counts_at_the_nearest_place_in_reach() {
        let place = |id, x| Place { id, pos: Vec3::new(x, 0.0, 0.0), got: 0, total: 0 };
        let mut places = [place(CENTER, 0.0), place(MINES, 900.0)];

        for (x, is_got) in [(100.0, true), (400.0, false), (700.0, true), (2500.0, true)] {
            count_wingdrop(&mut places, Vec3::new(x, 0.0, 0.0), is_got);
        }

        let counts = places.map(|place| (place.got, place.total));
        assert_eq!(counts, [(1, 2), (1, 1)]);
    }
}
