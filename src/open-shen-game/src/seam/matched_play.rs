//! Official `onHostUnitMatchSucc` and `onGeneralMatchSucc`, for feature-match's matched plays.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::join::StartMatchedPlay;
#[cfg(feature = "world-play")]
use open_shen_feature_match::match_state::MatchTarget;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
use open_shen_feature_match::request::{ActivityMatch, ActivityMatchCheck, ActivityMatchResult};
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
use open_shen_types::{Retcode, Uid};
use tracing::warn;

/// Official `MATCH_SUB_TYPE_BOUNCE_CONJURING`.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
const BOUNCE_CONJURING_MATCH_SUB_TYPE: &str = "MATCH_SUB_TYPE_BOUNCE_CONJURING";
/// Official `MATCH_SUB_TYPE_CHAR_AMUSEMENT`.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
const CHAR_AMUSEMENT_MATCH_SUB_TYPE: &str = "MATCH_SUB_TYPE_CHAR_AMUSEMENT";

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(start_matched_play);
}

/// With world-play and feature-activity, the activities answer their general match starts.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
pub(super) fn register_activity(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(ActivityMatchCheck {
            check: Some(check_general_match),
        });
    });
}

/// Official `checkGeneralMatch`'s switch on the row's `matchSubType`; any other sub type is closed.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
pub(super) fn check_general_match(
    world: &World,
    player: Entity,
    sub_type: &str,
    params: &[u32],
) -> ActivityMatchResult {
    let unlimited = || ActivityMatch {
        params: params.to_vec(),
        limited: false,
    };
    match sub_type {
        super::hide_and_seek::HIDE_MATCH_SUB_TYPE => {
            super::hide_and_seek::check_general_match(world, player, params)
        }
        BOUNCE_CONJURING_MATCH_SUB_TYPE => {
            open_shen_feature_activity::bounce_conjuring::check_match(world, player, params)?;
            Ok(unlimited())
        }
        CHAR_AMUSEMENT_MATCH_SUB_TYPE => {
            super::char_amusement::check_general_match(world, player, params)?;
            Ok(unlimited())
        }
        _ => Err(Retcode::ACTIVITY_CLOSE),
    }
}

/// An mp play runs its own battle, then the host's scene play of the id gets its match battle.
#[cfg(feature = "world-play")]
fn start_matched_play(world: &mut World, intent: StartMatchedPlay) {
    match intent.target {
        MatchTarget::MpPlay(play_id) => {
            super::mp_play_battle::on_match_succ(world, intent.host, play_id);
            super::scene_play::on_match_succ(world, intent.host, play_id);
        }
        MatchTarget::General { match_id, param } => start_general(world, &intent, match_id, param),
        _ => warn!("{intent:?}: no open play to start"),
    }
}

/// Official `onGeneralMatchSucc`: the host's mp mode check, then the drawn map or stage.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
fn start_general(world: &mut World, intent: &StartMatchedPlay, match_id: u32, param: u32) {
    let host = world.resource::<PlayerIndex>().get(intent.host);
    let available = host.map(|host| crate::coop::judge::mp_mode_available(world, host));
    if let Some(Err(refusal)) = available {
        warn!("{intent:?}: the host's mp mode is unavailable: {refusal:?}");
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().matches.get(match_id);
    match row.map(|row| row.match_sub_type.as_str()) {
        Some(super::hide_and_seek::HIDE_MATCH_SUB_TYPE) => {
            start_hide_and_seek(world, intent, match_id, param);
        }
        Some(CHAR_AMUSEMENT_MATCH_SUB_TYPE) => {
            let team = intent.players.iter().map(|player| player.uid).collect();
            let started =
                super::char_amusement::start_by_match(world, intent.host, match_id, param, team);
            if let Err(retcode) = started {
                warn!("{intent:?}: char amusement by match refused: {retcode:?}");
            }
        }
        // Official's default case: the team, now in the host's world, starts a run as ever.
        Some(BOUNCE_CONJURING_MATCH_SUB_TYPE) => {}
        _ => warn!("{intent:?}: no open play to start"),
    }
}

/// Official `onGeneralMatchSucc`'s hide and seek case.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
fn start_hide_and_seek(world: &mut World, intent: &StartMatchedPlay, match_id: u32, map_id: u32) {
    let Some(host) = world.resource::<PlayerIndex>().get(intent.host) else {
        warn!("{intent:?}: the host is not in this world");
        return;
    };
    let team: Vec<(Uid, u32)> = intent
        .players
        .iter()
        .map(|player| (player.uid, player.hide_and_seek_hider_count))
        .collect();

    let started =
        super::hide_and_seek::start_hide_and_seek_by_match(world, host, match_id, map_id, &team);
    if let Err(retcode) = started {
        warn!("{intent:?}: hide and seek by match refused: {retcode:?}");
    }
}

/// Without feature-activity no activity opens, so no general match has a play to start.
#[cfg(all(feature = "world-play", not(feature = "feature-activity")))]
fn start_general(_: &mut World, intent: &StartMatchedPlay, _: u32, _: u32) {
    warn!("{intent:?}: no open play to start");
}

/// Official only logs a play that is not open, and no play opens without world-play.
#[cfg(not(feature = "world-play"))]
fn start_matched_play(_: &mut World, intent: StartMatchedPlay) {
    warn!("{intent:?}: no open play to start");
}

#[cfg(all(test, feature = "world-play", feature = "feature-activity"))]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use open_shen_feature_activity::{RawActivityEntry, apply_calendar};
    use open_shen_feature_match::request::MatchPlayer;
    use open_shen_resources::{
        ActivityTables, CharAmusementLevelRow, CharAmusementOverallRow, CharAmusementStageRow,
        CharAmusementTables, DungeonRow, DungeonTables, GalleryRow, MatchRow, NewActivityRow,
        NewActivityType, ResourcePack, Table, TypeName,
    };
    use open_shen_types::{DungeonId, SceneId, UnixMillis};
    use open_shen_world_dungeon::{DungeonDef, DungeonScene};
    use open_shen_world_play::multistage::char_amusement::CharAmusementContext;
    use open_shen_world_scene::enter::{Entering, ScenePresence};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::{SceneLayouts, get_or_spawn_scene_of_kind, scene_entity};
    use open_shen_world_scene::world::{WorldMode, WorldState};

    use super::*;
    use crate::runtime::testing::{LEVEL, first_team, fixture_pack, scene_three_preset};

    const OWNER: Uid = Uid(1);
    const GUEST: Uid = Uid(2);
    const BOUNCE_ACTIVITY: u32 = 5100;
    const AMUSEMENT_ACTIVITY: u32 = 5099;
    const AMUSEMENT_SCHEDULE: u32 = 5_099_001;
    const STAGE: u32 = 1;
    const AMUSEMENT_LEVEL: u32 = 9;
    const GALLERY: u32 = 28_009;
    const PLOT_DUNGEON: DungeonId = DungeonId(1);
    const AMUSEMENT_DUNGEON: DungeonId = DungeonId(5311);
    /// The minimal pack's dungeon scene.
    const DUNGEON_SCENE: SceneId = SceneId(1001);
    const BOUNCE_MATCH: u32 = 1002;
    const AMUSEMENT_MATCH: u32 = 1004;
    /// The minimal pack's only trial row.
    const TRIAL: u32 = 1;
    /// 2026-11-18 03:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DAY_MS: u64 = 86_400_000;

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let activity = |activity_id, kind| NewActivityRow {
            activity_id,
            activity_type: TypeName::Known(kind),
            ..NewActivityRow::default()
        };
        let activities = vec![
            activity(BOUNCE_ACTIVITY, NewActivityType::BounceConjuring),
            activity(AMUSEMENT_ACTIVITY, NewActivityType::CharAmusement),
        ];
        let level = CharAmusementLevelRow {
            level_id: AMUSEMENT_LEVEL,
            gallery_id: GALLERY,
            trial_avatar_list: vec![TRIAL],
            ..CharAmusementLevelRow::default()
        };
        let stage = CharAmusementStageRow {
            stage_id: STAGE,
            level_list: vec![AMUSEMENT_LEVEL],
            ..CharAmusementStageRow::default()
        };
        let overall = CharAmusementOverallRow {
            schedule_id: AMUSEMENT_SCHEDULE,
        };
        pack.set_activity(ActivityTables {
            activities: Table::from_rows("activities", activities).unwrap(),
            char_amusement: CharAmusementTables {
                levels: Table::from_rows("levels", vec![level]).unwrap(),
                stages: Table::from_rows("stages", vec![stage]).unwrap(),
                overall: Table::from_rows("overall", vec![overall]).unwrap(),
            },
            ..ActivityTables::default()
        });

        let dungeon = |id, dungeon_type: &str| DungeonRow {
            id,
            scene_id: DUNGEON_SCENE,
            dungeon_type: dungeon_type.to_owned(),
            ..DungeonRow::default()
        };
        let dungeons = vec![
            dungeon(PLOT_DUNGEON, "DUNGEON_PLOT"),
            dungeon(AMUSEMENT_DUNGEON, "DUNGEON_CHAR_AMUSEMENT"),
        ];
        let gallery = GalleryRow {
            id: GALLERY,
            scene_id: DUNGEON_SCENE,
            ..GalleryRow::default()
        };
        let row = |id, sub_type: &str| MatchRow {
            id,
            min_player_num: 1,
            max_player_num: 4,
            confirm_secs: 20,
            match_sub_type: sub_type.to_owned(),
        };
        let matches = vec![
            row(BOUNCE_MATCH, BOUNCE_CONJURING_MATCH_SUB_TYPE),
            row(AMUSEMENT_MATCH, CHAR_AMUSEMENT_MATCH_SUB_TYPE),
        ];
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
            galleries: Table::from_rows("galleries", vec![gallery]).unwrap(),
            matches: Table::from_rows("matches", matches).unwrap(),
            ..DungeonTables::default()
        });
        pack
    }

    /// The owner alone in its big world's scene 3, the dungeon scene laid out, both activities open.
    fn fixture() -> (World, Entity) {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_dungeon::PLUGIN);
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(open_shen_feature_activity::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack()),
            now: NOW,
        };
        let preset = scene_three_preset("");
        let mut world = registry
            .new_world(&init, &|world| preset.insert(world))
            .world;
        let mut layouts = (*world.resource::<SceneLayouts>().0).clone();
        layouts.insert(DUNGEON_SCENE, layouts[&SceneId(3)]);
        world.insert_resource(SceneLayouts(Arc::new(layouts)));

        let envelope = SaveEnvelope::default();
        let owner = registry
            .restore_player(&mut world, OWNER, &envelope, WorldRole::Owner)
            .unwrap();
        first_team(&mut world, owner);

        let scene = get_or_spawn_scene_of_kind(&mut world, SceneId(3), SceneKind::BigWorld);
        let presence = ScenePresence {
            scene: scene.unwrap(),
            scene_id: SceneId(3),
            kind: SceneKind::BigWorld,
        };
        world.entity_mut(owner).insert(presence);

        let entry = |id, ref_id| RawActivityEntry {
            id,
            ref_id,
            begin: NOW,
            end: UnixMillis(NOW.0 + DAY_MS),
            conditions: Vec::new(),
            payload: Vec::new(),
        };
        let bounce = entry(BOUNCE_ACTIVITY * 1000 + 1, BOUNCE_ACTIVITY);
        let amusement = entry(AMUSEMENT_SCHEDULE, AMUSEMENT_ACTIVITY);
        apply_calendar(&mut world, 1, [bounce, amusement]);

        (world, owner)
    }

    /// A general match of `match_id` drawing `param`, the owner hosting the guest.
    fn matched(match_id: u32, param: u32) -> StartMatchedPlay {
        let player = |uid| MatchPlayer {
            uid,
            ..MatchPlayer::default()
        };
        StartMatchedPlay {
            host: OWNER,
            target: MatchTarget::General { match_id, param },
            members: vec![OWNER, GUEST],
            players: vec![player(OWNER), player(GUEST)],
        }
    }

    fn mode(world: &World) -> WorldMode {
        world.resource::<WorldState>().mode
    }

    #[test]
    fn the_general_match_check_sends_each_sub_type_to_its_activity() {
        let (world, owner) = fixture();
        let check = |sub_type, params: &[u32]| check_general_match(&world, owner, sub_type, params);
        let unlimited = |params: &[u32]| {
            Ok(ActivityMatch {
                params: params.to_vec(),
                limited: false,
            })
        };
        let (bounce, amusement) = (
            BOUNCE_CONJURING_MATCH_SUB_TYPE,
            CHAR_AMUSEMENT_MATCH_SUB_TYPE,
        );

        assert_eq!(check(bounce, &[]), Err(Retcode::FAIL));
        assert_eq!(check(bounce, &[1]), unlimited(&[1]));
        assert_eq!(check(amusement, &[]), Err(Retcode::FAIL));
        assert_eq!(check(amusement, &[STAGE]), unlimited(&[STAGE]));
        let island = "MATCH_SUB_TYPE_ISLAND_PARTY";
        assert_eq!(check(island, &[1]), Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_char_amusement_match_needs_its_host_in_a_world_scene_outside_a_dungeon() {
        let (mut world, owner) = fixture();
        let check = |world: &World| {
            check_general_match(world, owner, CHAR_AMUSEMENT_MATCH_SUB_TYPE, &[STAGE]).err()
        };

        let scene = world.entity_mut(owner).take::<ScenePresence>().unwrap();
        let away = check(&world);
        let in_dungeon = ScenePresence {
            kind: SceneKind::Dungeon,
            ..scene
        };
        world.entity_mut(owner).insert(in_dungeon);

        assert_eq!(away, Some(Retcode::NOT_IN_WORLD_SCENE));
        assert_eq!(check(&world), Some(Retcode::MATCH_INCORRECT_SCENE));
    }

    #[test]
    fn a_char_amusement_match_start_takes_the_host_into_the_stage_for_the_matched_team() {
        let (mut world, owner) = fixture();

        start_matched_play(&mut world, matched(AMUSEMENT_MATCH, STAGE));

        assert_eq!(mode(&world), WorldMode::Multi);
        let entering = world.get::<Entering>(owner).unwrap();
        assert_eq!(entering.dest.dungeon, Some(AMUSEMENT_DUNGEON));
        let scene = scene_entity(&world, DUNGEON_SCENE).unwrap();
        let team = BTreeSet::from([OWNER, GUEST]);
        assert_eq!(world.get::<DungeonScene>(scene).unwrap().team, team);
        let context = world.get::<CharAmusementContext>(scene).unwrap();
        assert_eq!(context.match_id, AMUSEMENT_MATCH);
        assert_eq!(context.slots.keys().copied().collect::<BTreeSet<_>>(), team);
    }

    #[test]
    fn a_matched_start_is_dropped_while_the_hosts_mp_mode_is_unavailable() {
        let (mut world, owner) = fixture();
        let def = DungeonDef::resolve(world.resource::<GameData>(), PLOT_DUNGEON).unwrap();
        let plot = world.spawn(DungeonScene::new(def, OWNER, None)).id();
        let presence = ScenePresence {
            scene: plot,
            scene_id: DUNGEON_SCENE,
            kind: SceneKind::Dungeon,
        };
        world.entity_mut(owner).insert(presence);

        start_matched_play(&mut world, matched(AMUSEMENT_MATCH, STAGE));

        assert_eq!(mode(&world), WorldMode::Single);
        assert!(world.get::<Entering>(owner).is_none());
    }

    #[test]
    fn a_bounce_conjuring_match_start_leaves_the_world_as_it_was() {
        let (mut world, owner) = fixture();

        start_matched_play(&mut world, matched(BOUNCE_MATCH, 1));

        assert_eq!(mode(&world), WorldMode::Single);
        assert!(world.get::<Entering>(owner).is_none());
    }
}
