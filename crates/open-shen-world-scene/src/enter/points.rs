use open_shen_ecs::prelude::*;
use open_shen_resources::{ScenePoint, TransPointType};
use open_shen_types::{PlayerDieType, PointId, Retcode, SceneId, Vec3};
use tracing::debug;

use crate::config::WorldSceneConfig;
use crate::enter::{ScenePresence, TransferDest};
use crate::entity::Transform;
use crate::events::TransPointUnlocked;
use crate::location::PlayerLocation;
use crate::scene::SceneLayouts;
use crate::team::current_avatar;

/// Unlock reach in metres; official reads it from server config.
pub const POINT_REACH: f32 = 20.0;

/// Metres; a last valid position closer than this to where the player stands is not used.
const LAST_VALID_MIN_DISTANCE: f32 = 0.1;

/// Any point with the current avatar within `POINT_REACH`; its scene only if strict.
pub fn check_point_reach(
    world: &World,
    player: Entity,
    scene_id: SceneId,
    point_id: PointId,
) -> Result<(), Retcode> {
    let here = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);
    if world.resource::<WorldSceneConfig>().strict_point_scene && here != Some(scene_id) {
        debug!("{player} in {here:?} reaches for point {point_id} of scene {scene_id}");
        return Err(Retcode::NOT_FOUND_CONFIG);
    }
    let data = &world.resource::<GameData>().0;
    let point = data
        .scene()
        .points
        .get(&scene_id)
        .and_then(|points| points.get(point_id))
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let at = current_avatar(world, player)
        .and_then(|avatar| world.get::<Transform>(avatar))
        .map(|transform| transform.pos)
        .ok_or(Retcode::FAIL)?;
    let distance = at.distance(point.pos);
    if distance > POINT_REACH {
        debug!("point {point_id} of scene {scene_id} is {distance} m from {player}");
        return Err(Retcode::POINT_TOO_FAR);
    }
    Ok(())
}

/// The game's `UnlockTransPointReq` transaction calls this once its own checks pass.
pub fn announce_point_unlock(
    world: &mut World,
    player: Entity,
    scene_id: SceneId,
    point_id: PointId,
) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    emit(
        world,
        TransPointUnlocked {
            uid,
            scene_id,
            point_id,
        },
    );
}

/// On a scene entity, set by a higher crate (dungeon, play).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ReviveOverride {
    pub pos: Vec3,
    pub rot: Vec3,
    pub slot: ReviveSlot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviveSlot {
    /// Official transfer guard and multistage play positions: before the last valid position.
    BeforeLastValid,
    /// Official mp play and gallery reborn points: after it.
    AfterLastValid,
}

/// On a scene entity, set by a higher crate: scene play reborn points, before `AfterLastValid`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct NearestReborn(pub Vec<(Vec3, Vec3)>);

/// How the team fell: the die type of the last avatar and whether the team may revive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamDeath {
    pub die_type: PlayerDieType,
    pub revivable_after_all_dead: bool,
}

/// Official `isNoHurtDie`: drowned or fell into the abyss, HP untouched.
pub const fn is_no_hurt_die(die_type: PlayerDieType) -> bool {
    matches!(die_type, PlayerDieType::Drawn | PlayerDieType::Abyss)
}

/// Nearest point by horizontal distance; ties go to the lower id.
pub fn nearest_point(points: &[(PointId, Vec3)], from: Vec3) -> Option<PointId> {
    points
        .iter()
        .map(|(id, pos)| (pos.xz().distance(from.xz()), *id))
        .min_by(|(a, a_id), (b, b_id)| a.total_cmp(b).then(a_id.cmp(b_id)))
        .map(|(_, id)| id)
}

/// Official `findRebornPositionRotation`; the quest rewind position is not read.
pub fn revive_destination(
    world: &World,
    player: Entity,
    death: TeamDeath,
    unlocked: &dyn Fn(PointId) -> bool,
) -> Result<TransferDest, Retcode> {
    let presence = *world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::CUR_SCENE_IS_NULL)?;
    let scene_id = presence.scene_id;
    let overridden = |slot| {
        world
            .get::<ReviveOverride>(presence.scene)
            .filter(|over| over.slot == slot)
            .map(|over| TransferDest::Pos {
                scene_id,
                pos: over.pos,
                rot: Some(over.rot),
            })
    };
    if let Some(dest) = overridden(ReviveSlot::BeforeLastValid) {
        return Ok(dest);
    }

    let location = world
        .get::<PlayerLocation>(player)
        .copied()
        .unwrap_or_default();
    let in_layout = world
        .resource::<SceneLayouts>()
        .0
        .get(&scene_id)
        .is_none_or(|layout| layout.contains(location.last_valid_pos));
    let moved = location.last_valid_pos.distance(location.pos) >= LAST_VALID_MIN_DISTANCE;
    if is_no_hurt_die(death.die_type) && death.revivable_after_all_dead && in_layout && moved {
        return Ok(TransferDest::Pos {
            scene_id,
            pos: location.last_valid_pos,
            rot: Some(location.last_valid_rot),
        });
    }
    if let Some((pos, rot)) = nearest_reborn(world, presence.scene, location.pos) {
        return Ok(TransferDest::Pos {
            scene_id,
            pos,
            rot: Some(rot),
        });
    }
    if let Some(dest) = overridden(ReviveSlot::AfterLastValid) {
        return Ok(dest);
    }

    match nearest_unlocked(world, scene_id, location.pos, unlocked) {
        Some(point_id) => Ok(TransferDest::Point { scene_id, point_id }),
        None => Ok(TransferDest::Born { scene_id }),
    }
}

/// Official `PlayerScenePlayComp::findNearestRebornPosRot`; a tie keeps the first listed.
fn nearest_reborn(world: &World, scene: Entity, from: Vec3) -> Option<(Vec3, Vec3)> {
    let points = &world.get::<NearestReborn>(scene)?.0;
    points
        .iter()
        .copied()
        .min_by(|(a, _), (b, _)| a.distance(from).total_cmp(&b.distance(from)))
}

/// Official `getNearestUnlockedSceneTransPoint`.
fn nearest_unlocked(
    world: &World,
    scene_id: SceneId,
    from: Vec3,
    unlocked: &dyn Fn(PointId) -> bool,
) -> Option<PointId> {
    let data = &world.resource::<GameData>().0;
    let points = data.scene().points.get(&scene_id)?;
    let candidates: Vec<(PointId, Vec3)> = points
        .points
        .iter()
        .filter(|(id, point)| is_revive_point(point) && (point.unlocked || unlocked(**id)))
        .map(|(id, point)| (*id, point.pos))
        .collect();
    nearest_point(&candidates, from)
}

fn is_revive_point(point: &ScenePoint) -> bool {
    point.kind.is_trans_point()
        && matches!(
            point.trans_type,
            TransPointType::Normal | TransPointType::Tower
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn check_point_reach_refuses_far_points() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let scene = SceneId(3);
        assert_eq!(
            check_point_reach(&harness.world, owner, scene, testing::WAYPOINT),
            Err(Retcode::POINT_TOO_FAR)
        );
        let avatar = current_avatar(&harness.world, owner).unwrap();
        harness.world.get_mut::<Transform>(avatar).unwrap().pos = Vec3::new(95.0, 210.0, 315.0);
        assert_eq!(
            check_point_reach(&harness.world, owner, scene, testing::WAYPOINT),
            Ok(())
        );
        assert_eq!(
            check_point_reach(&harness.world, owner, scene, testing::JUMP_POINT),
            Err(Retcode::POINT_TOO_FAR)
        );
        assert_eq!(
            check_point_reach(&harness.world, owner, scene, PointId(404)),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
    }

    #[test]
    fn a_point_of_another_scene_is_refused_only_with_strict_point_scene() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let dungeon = crate::enter::TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::new(95.0, 200.0, 300.0),
            rot: None,
        };
        harness.transfer(owner, dungeon, crate::enter::TransferReason::DungeonEnter);
        assert_eq!(
            check_point_reach(&harness.world, owner, SceneId(3), testing::WAYPOINT),
            Ok(())
        );

        harness.world.insert_resource(WorldSceneConfig {
            strict_point_scene: true,
            ..WorldSceneConfig::default()
        });

        assert_eq!(
            check_point_reach(&harness.world, owner, SceneId(3), testing::WAYPOINT),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
    }

    #[test]
    fn announcing_an_unlock_emits_trans_point_unlocked() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        announce_point_unlock(&mut harness.world, owner, SceneId(3), testing::WAYPOINT);
        harness.settle();
        assert_eq!(
            harness.events::<TransPointUnlocked>(),
            [TransPointUnlocked {
                uid: harness.owner,
                scene_id: SceneId(3),
                point_id: testing::WAYPOINT,
            }]
        );
    }

    fn hurt() -> TeamDeath {
        TeamDeath {
            die_type: PlayerDieType::Fall,
            revivable_after_all_dead: false,
        }
    }

    fn drowned() -> TeamDeath {
        TeamDeath {
            die_type: PlayerDieType::Drawn,
            revivable_after_all_dead: true,
        }
    }

    fn overriding(harness: &mut testing::Harness, owner: Entity, slot: ReviveSlot, x: f32) {
        let scene = harness.world.get::<ScenePresence>(owner).unwrap().scene;
        let over = ReviveOverride {
            pos: Vec3::new(x, 0.0, 0.0),
            rot: Vec3::ZERO,
            slot,
        };
        harness.world.entity_mut(scene).insert(over);
    }

    fn reborn_around(harness: &mut testing::Harness, owner: Entity, offsets: &[f32]) -> Vec3 {
        let here = harness.world.get::<PlayerLocation>(owner).unwrap().pos;
        let points = offsets
            .iter()
            .map(|&dx| (here + Vec3::new(dx, 0.0, 0.0), Vec3::new(0.0, dx, 0.0)))
            .collect();

        let scene = harness.world.get::<ScenePresence>(owner).unwrap().scene;
        harness
            .world
            .entity_mut(scene)
            .insert(NearestReborn(points));
        here
    }

    fn at(x: f32) -> TransferDest {
        TransferDest::Pos {
            scene_id: SceneId(3),
            pos: Vec3::new(x, 0.0, 0.0),
            rot: Some(Vec3::ZERO),
        }
    }

    #[test]
    fn only_drowning_and_the_abyss_are_no_hurt_deaths() {
        assert!(is_no_hurt_die(PlayerDieType::Drawn));
        assert!(is_no_hurt_die(PlayerDieType::Abyss));
        assert!(!is_no_hurt_die(PlayerDieType::Fall));
        assert!(!is_no_hurt_die(PlayerDieType::KillByMonster));
    }

    #[test]
    fn the_nearest_point_is_measured_flat_and_ties_go_to_the_lower_id() {
        let points = [
            (PointId(7), Vec3::new(3.0, 0.0, 0.0)),
            (PointId(5), Vec3::new(0.0, 0.0, 3.0)),
            (PointId(9), Vec3::new(1.0, 500.0, 1.0)),
        ];
        assert_eq!(nearest_point(&points, Vec3::ZERO), Some(PointId(9)));
        assert_eq!(nearest_point(&points[..2], Vec3::ZERO), Some(PointId(5)));
        assert_eq!(nearest_point(&[], Vec3::ZERO), None);
    }

    #[test]
    fn a_hurt_death_revives_at_the_nearest_unlocked_trans_point() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        let unlocked = |point| point == testing::WAYPOINT;
        let dest = revive_destination(&harness.world, owner, hurt(), &unlocked);

        let waypoint = TransferDest::Point {
            scene_id: SceneId(3),
            point_id: testing::WAYPOINT,
        };
        assert_eq!(dest, Ok(waypoint));
    }

    #[test]
    fn a_dungeon_entry_is_a_revive_point_and_a_portal_is_not() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        let dest = revive_destination(&harness.world, owner, hurt(), &|_| true);

        let entry = TransferDest::Point {
            scene_id: SceneId(3),
            point_id: testing::DUNGEON_ENTRY,
        };
        assert_eq!(dest, Ok(entry));
    }

    #[test]
    fn with_no_point_unlocked_the_team_revives_at_the_born_point() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        let dest = revive_destination(&harness.world, owner, hurt(), &|_| false);

        assert_eq!(
            dest,
            Ok(TransferDest::Born {
                scene_id: SceneId(3)
            })
        );
    }

    #[test]
    fn a_dungeon_revives_at_a_point_its_config_unlocks() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let dungeon = TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::new(95.0, 200.0, 300.0),
            rot: None,
        };
        harness.transfer(owner, dungeon, crate::enter::TransferReason::DungeonEnter);

        let dest = revive_destination(&harness.world, owner, hurt(), &|_| false);

        let waypoint = TransferDest::Point {
            scene_id: testing::DUNGEON,
            point_id: testing::DUNGEON_WAYPOINT,
        };
        assert_eq!(dest, Ok(waypoint));
    }

    #[test]
    fn a_revivable_no_hurt_death_revives_at_the_last_valid_position() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let (valid, then) = (Vec3::new(30.0, 0.0, 0.0), Vec3::new(40.0, 0.0, 0.0));
        harness.walk_past_last_valid(harness.owner, avatar, valid, then);
        let location = *harness.world.get::<PlayerLocation>(owner).unwrap();

        let dest = revive_destination(&harness.world, owner, drowned(), &|_| true);

        let last_valid = TransferDest::Pos {
            scene_id: SceneId(3),
            pos: valid,
            rot: Some(location.last_valid_rot),
        };
        assert_eq!(dest, Ok(last_valid));
        let unrevivable = TeamDeath {
            revivable_after_all_dead: false,
            ..drowned()
        };
        let dest = revive_destination(&harness.world, owner, unrevivable, &|_| false);
        assert!(matches!(dest, Ok(TransferDest::Born { .. })));
    }

    #[test]
    fn a_last_valid_position_where_the_player_stands_is_not_a_revive_spot() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let mut location = *harness.world.get::<PlayerLocation>(owner).unwrap();
        location.last_valid_pos = location.pos + Vec3::new(0.05, 0.0, 0.0);
        harness.world.entity_mut(owner).insert(location);

        let dest = revive_destination(&harness.world, owner, drowned(), &|_| false);

        assert!(matches!(dest, Ok(TransferDest::Born { .. })));
    }

    #[test]
    fn a_before_override_beats_the_last_valid_position_and_an_after_one_does_not() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let (valid, then) = (Vec3::new(30.0, 0.0, 0.0), Vec3::new(40.0, 0.0, 0.0));
        harness.walk_past_last_valid(harness.owner, avatar, valid, then);

        overriding(&mut harness, owner, ReviveSlot::AfterLastValid, 7.0);
        let drowned_dest = revive_destination(&harness.world, owner, drowned(), &|_| true);
        assert!(matches!(drowned_dest, Ok(TransferDest::Pos { pos, .. }) if pos == valid));
        assert_eq!(
            revive_destination(&harness.world, owner, hurt(), &|_| true),
            Ok(at(7.0))
        );

        overriding(&mut harness, owner, ReviveSlot::BeforeLastValid, 8.0);
        assert_eq!(
            revive_destination(&harness.world, owner, drowned(), &|_| true),
            Ok(at(8.0))
        );
    }

    #[test]
    fn a_scene_play_reborn_point_comes_after_the_last_valid_position_and_before_an_after_one() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let (valid, then) = (Vec3::new(30.0, 0.0, 0.0), Vec3::new(40.0, 0.0, 0.0));
        harness.walk_past_last_valid(harness.owner, avatar, valid, then);
        overriding(&mut harness, owner, ReviveSlot::AfterLastValid, 7.0);

        let here = reborn_around(&mut harness, owner, &[60.0, -5.0, 40.0]);

        let drowned_dest = revive_destination(&harness.world, owner, drowned(), &|_| true);
        assert!(matches!(drowned_dest, Ok(TransferDest::Pos { pos, .. }) if pos == valid));
        let nearest = TransferDest::Pos {
            scene_id: SceneId(3),
            pos: here + Vec3::new(-5.0, 0.0, 0.0),
            rot: Some(Vec3::new(0.0, -5.0, 0.0)),
        };
        assert_eq!(
            revive_destination(&harness.world, owner, hurt(), &|_| true),
            Ok(nearest)
        );
    }

    #[test]
    fn of_two_equally_near_scene_play_reborn_points_the_first_listed_wins() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        let here = reborn_around(&mut harness, owner, &[9.0, -9.0]);

        let first = here + Vec3::new(9.0, 0.0, 0.0);
        let dest = revive_destination(&harness.world, owner, hurt(), &|_| true);
        assert!(matches!(dest, Ok(TransferDest::Pos { pos, .. }) if pos == first));
    }
}
