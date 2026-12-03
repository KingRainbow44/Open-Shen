//! Official `GadgetEnvAnimalComp`: butterflies and fireflies, caught or gone on their own.

use std::f32::consts::TAU;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{Retcode, VisionType};
use open_shen_resources::{AnimalEntity, ConstValues, ResourcePack};
use open_shen_types::{GadgetId, Vec3};
use open_shen_world_scene::entity::{Transform, VisionContext, despawn_entities};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::CurrentAvatar;
use tracing::warn;

use crate::error::NoEnvAnimalRefresh;
use crate::gadget::{Gadget, PICKUP, leave_dead, leave_dead_as, record_left};
use crate::interact::{InteractReward, ItemLimit};
use crate::scene_env_animal::{fireworm_blink, release_zone, ring_point};
use crate::trifle::unit;

/// Official hard-codes the fireworm's blink to this id, not to its sibling 70590040.
pub(crate) const FIREWORM: GadgetId = GadgetId(70590008);

const REFRESH: &str = "CONST_VALUE_ENV_ANIMAL_REFRESH";
const FIREWORM_ESCAPE: &str = "CONST_VALUE_FIREWORM_ESCAPE_PARMA";

const PASS_EVERY: Duration = Duration::from_secs(1);

pub(crate) const ESCAPE: VisionContext = VisionContext {
    kind: VisionType::GATHER_ESCAPE,
    param: 0,
};

/// Unix seconds, 0 for unset, as official compares them.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnvAnimal {
    far_away_since_s: u64,
    escape_since_s: u64,
    disappear_at_s: u64,
    /// Official `escape_num_`: how many blinks made this fireworm.
    pub(crate) blinks: u32,
}

/// Both read once from `ConstValueExcelConfigData`; absent only in a test world.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvAnimalRules {
    pub far_away: FarAway,
    pub fireworm: FirewormEscape,
}

/// `CONST_VALUE_ENV_ANIMAL_REFRESH` slots 1 and 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FarAway {
    pub radius_m: u32,
    pub after_s: u32,
}

/// `CONST_VALUE_FIREWORM_ESCAPE_PARMA` slots 0, 1 and 2, by official `checkEnvAnimalConfig`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirewormEscape {
    pub radius_m: u32,
    pub appear_radius_m: u32,
    pub max_blinks: u32,
}

impl FirewormEscape {
    /// Official `onUpdateTimer`'s blink branch for a fireworm made by `blinks` blinks.
    fn blinks_after(self, blinks: u32) -> bool {
        self.max_blinks > blinks && self.radius_m != 0 && self.appear_radius_m != 0
    }
}

impl EnvAnimalRules {
    /// The game calls it at pack load, so a pack without the refresh row never serves.
    pub fn from_const_values(values: &ConstValues) -> Result<Self, NoEnvAnimalRefresh> {
        let refresh = |slot| values.u32_at(REFRESH, slot);
        let (Some(radius_m), Some(after_s)) = (refresh(1), refresh(2)) else {
            return Err(NoEnvAnimalRefresh);
        };
        let fireworm = |slot| values.u32_at(FIREWORM_ESCAPE, slot).unwrap_or(0);
        let fireworm = FirewormEscape {
            radius_m: fireworm(0),
            appear_radius_m: fireworm(1),
            max_blinks: fireworm(2),
        };

        Ok(Self {
            far_away: FarAway { radius_m, after_s },
            fireworm,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leave {
    /// `LIFE_DEAD`, then `VISION_DIE`.
    Die,
    /// `VISION_GATHER_ESCAPE` alone.
    Escape,
    /// `Escape` once the alive time is over, handing back a scene spawn's zone slot.
    Timeout,
    /// A new fireworm farther off, then `Escape`.
    Blink,
}

/// What one official `onUpdateTimer` pass sees.
#[derive(Clone, Copy, Debug)]
struct Pass {
    now_s: u64,
    /// `None` without `EnvAnimalRules`, which only a test world lacks.
    far_from_all: Option<bool>,
    far_after_s: u32,
    /// `None` without a gather row, or for a fireworm that blinks instead.
    near_escape: Option<bool>,
    escape_after_s: u32,
    /// `Some` for a fireworm that blinks: an avatar is within its blink radius.
    blink_near: Option<bool>,
}

impl EnvAnimal {
    fn step(&mut self, pass: &Pass) -> Option<Leave> {
        let now_s = pass.now_s;
        if let Some(far) = pass.far_from_all {
            if self.far_away_since_s == 0 && far {
                self.far_away_since_s = now_s;
            }
            if self.far_away_since_s != 0 {
                // Official resets, then still compares with the 0: a returning avatar kills it.
                if !far {
                    self.far_away_since_s = 0;
                }
                if past(now_s, self.far_away_since_s, pass.far_after_s) {
                    return Some(Leave::Die);
                }
            }
        }

        if self.disappear_at_s != 0 && now_s > self.disappear_at_s {
            return Some(Leave::Timeout);
        }

        if let Some(near) = pass.blink_near {
            return near.then_some(Leave::Blink);
        }

        let near = pass.near_escape?;
        if self.escape_since_s == 0 && near {
            self.escape_since_s = now_s;
        }
        let escaped =
            self.escape_since_s != 0 && past(now_s, self.escape_since_s, pass.escape_after_s);
        escaped.then_some(Leave::Escape)
    }
}

/// Official `MonsterEnvAnimalComp::checkAndDisappearOnTime`: the far-away step alone.
pub(crate) fn far_away_due(since_s: &mut u64, now_s: u64, far: bool, after_s: u32) -> bool {
    let mut animal = EnvAnimal {
        far_away_since_s: *since_s,
        ..EnvAnimal::default()
    };
    let pass = Pass {
        now_s,
        far_from_all: Some(far),
        far_after_s: after_s,
        near_escape: None,
        escape_after_s: 0,
        blink_near: None,
    };
    let due = animal.step(&pass) == Some(Leave::Die);
    *since_s = animal.far_away_since_s;
    due
}

fn past(now_s: u64, since_s: u64, after_s: u32) -> bool {
    now_s >= since_s && now_s - since_s > u64::from(after_s)
}

/// Official `start`: the alive time from now, and the one-second pass.
pub(crate) fn attach(world: &mut World, gadget: Entity, gadget_id: GadgetId) {
    let now_s = world.resource::<WallClock>().now().as_secs();
    let data = world.resource::<GameData>().0.clone();
    let alive_s = data
        .monster()
        .env_animal_gathers
        .get((AnimalEntity::Gadget, gadget_id.0))
        .map_or(0, |row| row.alive_time_s);
    let animal = EnvAnimal {
        disappear_at_s: if alive_s == 0 {
            0
        } else {
            now_s + u64::from(alive_s)
        },
        ..EnvAnimal::default()
    };
    world.entity_mut(gadget).insert(animal);

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: PASS_EVERY,
        repeat: Repeat::Every(PASS_EVERY),
        owner: gadget,
        callback: run_pass,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("env animal {gadget_id} never leaves on its own: {error}");
    }
}

/// The row's `gatherItemList` without zero counts; no `Gadget` row answers `FAIL`, official's -1.
pub(crate) fn reward(pack: &ResourcePack, gadget_id: GadgetId) -> Result<InteractReward, Retcode> {
    let row = pack
        .monster()
        .env_animal_gathers
        .get((AnimalEntity::Gadget, gadget_id.0))
        .ok_or(Retcode::FAIL)?;
    let items = row
        .gather_items
        .iter()
        .filter(|item| item.count > 0)
        .copied()
        .collect();
    Ok(InteractReward::Items {
        items,
        limit: ItemLimit::EnvAnimal,
    })
}

/// Official `interact` after the grant: dead, then `VISION_PICKUP`.
pub(crate) fn capture(world: &mut World, gadget: Entity) {
    record_left(world, gadget);
    leave_dead_as(world, gadget, PICKUP);
}

fn run_pass(world: &mut World, fired: Fired) {
    let gadget = fired.owner;
    let (Some(mut animal), Some(gadget_id), Some(transform), Some(in_scene)) = (
        world.get::<EnvAnimal>(gadget).copied(),
        world.get::<Gadget>(gadget).map(|held| held.gadget_id),
        world.get::<Transform>(gadget).copied(),
        world.get::<InScene>(gadget).copied(),
    ) else {
        return;
    };
    let rules = world.get_resource::<EnvAnimalRules>().copied();
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .monster()
        .env_animal_gathers
        .get((AnimalEntity::Gadget, gadget_id.0));
    let avatars = avatars_in(world, in_scene.scene);
    let at = transform.pos;

    let far_away = rules.map(|rules| rules.far_away);
    let far_from_all = far_away.map(|far_away| {
        let radius_m = far_away.radius_m as f32;
        !avatars.iter().any(|avatar| avatar.distance(at) < radius_m)
    });
    let fireworm = rules
        .map(|rules| rules.fireworm)
        .filter(|fireworm| gadget_id == FIREWORM && fireworm.blinks_after(animal.blinks));
    let near_on_plane = |radius_m: u32| {
        avatars
            .iter()
            .any(|avatar| avatar.xz().distance(at.xz()) < radius_m as f32)
    };
    let near_escape = row
        .filter(|_| fireworm.is_none())
        .map(|row| near_on_plane(row.escape_radius_m));
    let pass = Pass {
        now_s: world.resource::<WallClock>().now().as_secs(),
        far_from_all,
        far_after_s: far_away.map_or(0, |far_away| far_away.after_s),
        near_escape,
        escape_after_s: row.map_or(0, |row| row.escape_time_s),
        blink_near: fireworm.map(|fireworm| near_on_plane(fireworm.radius_m)),
    };

    let leave = animal.step(&pass);
    if let Some(mut stored) = world.get_mut::<EnvAnimal>(gadget) {
        *stored = animal;
    }
    match leave {
        Some(Leave::Die) => {
            record_left(world, gadget);
            leave_dead(world, gadget);
        }
        Some(Leave::Escape) => {
            record_left(world, gadget);
            despawn_entities(world, &[gadget], ESCAPE);
        }
        Some(Leave::Timeout) => {
            release_zone(world, gadget, in_scene.scene);
            record_left(world, gadget);
            despawn_entities(world, &[gadget], ESCAPE);
        }
        Some(Leave::Blink) => {
            let appear_radius_m = fireworm.map_or(0, |fireworm| fireworm.appear_radius_m);
            blink(
                world,
                gadget,
                in_scene.scene,
                at,
                animal.blinks,
                appear_radius_m,
            );
        }
        None => {}
    }
}

/// Official `firewormSpecialEscape`: only a big world's fireworm blinks, then leaves.
fn blink(
    world: &mut World,
    gadget: Entity,
    scene: Entity,
    at: Vec3,
    blinks: u32,
    appear_radius_m: u32,
) {
    let big_world = world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| root.kind == SceneKind::BigWorld);
    if !big_world {
        return;
    }

    let angle = unit(&mut world.resource_mut::<WorldRng>()) * TAU;
    let pos = ring_point(at, appear_radius_m, angle);
    fireworm_blink(world, scene, pos, blinks + 1);

    record_left(world, gadget);
    despawn_entities(world, &[gadget], ESCAPE);
}

/// Current avatars only, as official `foreachPlayer` reads `getCurAvatar`.
fn avatars_in(world: &mut World, scene: Entity) -> Vec<Vec3> {
    let mut avatars = world.query_filtered::<(&Transform, &InScene), With<CurrentAvatar>>();
    avatars
        .iter(world)
        .filter(|(_, in_scene)| in_scene.scene == scene)
        .map(|(transform, _)| transform.pos)
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        DropHintNotify, GadgetBornType, LifeStateChangeNotify, SceneEntityAppearNotify,
        SceneEntityDisappearNotify,
    };
    use open_shen_resources::ConstValueRow;
    use open_shen_types::{ConfigId, ItemCount};
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::records::GroupRecords;

    use super::*;
    use crate::gadget::{GadgetSpawn, Interactable, spawn_gadget};
    use crate::interact::{
        self, EnvAnimalCaught, GadgetInteracted, InteractEffect, InteractKind, InteractOp,
        InteractPlan,
    };
    use crate::testing::{BUTTERFLY, BUTTERFLY_WING, FIREFLY, Harness, OWNER, ROWLESS_BUTTERFLY};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const T: u64 = 1_700_000_000;

    fn seen(now_s: u64, far_from_all: bool, near_escape: bool) -> Pass {
        Pass {
            now_s,
            far_from_all: Some(far_from_all),
            far_after_s: 5,
            near_escape: Some(near_escape),
            escape_after_s: 1,
            blink_near: None,
        }
    }

    const FIREWORM_RULES: FirewormEscape = FirewormEscape {
        radius_m: 3,
        appear_radius_m: 5,
        max_blinks: 2,
    };

    #[test]
    fn an_animal_far_from_every_avatar_dies_strictly_after_the_far_away_time() {
        let mut animal = EnvAnimal::default();
        for now_s in T..=T + 5 {
            assert_eq!(animal.step(&seen(now_s, true, false)), None, "{now_s}");
        }
        assert_eq!(animal.step(&seen(T + 6, true, false)), Some(Leave::Die));
    }

    #[test]
    fn an_avatar_coming_back_after_the_animal_was_left_alone_kills_it_at_once() {
        let mut animal = EnvAnimal::default();
        assert_eq!(animal.step(&seen(T, true, false)), None);
        assert_eq!(animal.step(&seen(T + 1, false, false)), Some(Leave::Die));
    }

    #[test]
    fn an_animal_never_left_alone_stays() {
        let mut animal = EnvAnimal::default();
        for now_s in T..T + 100 {
            assert_eq!(animal.step(&seen(now_s, false, false)), None);
        }
    }

    #[test]
    fn an_animal_escapes_strictly_after_its_alive_time() {
        let mut animal = EnvAnimal {
            disappear_at_s: T + 60,
            ..EnvAnimal::default()
        };
        assert_eq!(animal.step(&seen(T + 60, false, false)), None);
        assert_eq!(
            animal.step(&seen(T + 61, false, false)),
            Some(Leave::Timeout)
        );
    }

    #[test]
    fn an_avatar_in_the_escape_radius_starts_a_clock_that_never_resets() {
        let mut animal = EnvAnimal::default();
        assert_eq!(animal.step(&seen(T, false, true)), None);
        assert_eq!(animal.step(&seen(T + 1, false, false)), None);
        assert_eq!(animal.step(&seen(T + 2, false, false)), Some(Leave::Escape));
    }

    #[test]
    fn the_far_away_death_comes_before_the_alive_time_and_the_escape() {
        let mut animal = EnvAnimal {
            far_away_since_s: T,
            escape_since_s: T,
            disappear_at_s: T,
            blinks: 0,
        };
        assert_eq!(animal.step(&seen(T + 6, true, true)), Some(Leave::Die));
    }

    #[test]
    fn without_the_rows_nothing_leaves_but_the_alive_time() {
        let mut animal = EnvAnimal {
            disappear_at_s: T + 10,
            ..EnvAnimal::default()
        };
        let bare = |now_s| Pass {
            far_from_all: None,
            near_escape: None,
            ..seen(now_s, true, true)
        };
        for now_s in T..=T + 10 {
            assert_eq!(animal.step(&bare(now_s)), None, "{now_s}");
        }
        assert_eq!(animal.step(&bare(T + 11)), Some(Leave::Timeout));
    }

    fn const_row(name: &str, slots: &[&str]) -> ConstValueRow {
        ConstValueRow {
            name: name.to_owned(),
            value: slots.iter().map(|slot| (*slot).to_owned()).collect(),
        }
    }

    fn const_values(rows: Vec<ConstValueRow>) -> ConstValues {
        ConstValues::from_rows("ConstValueExcelConfigData.json", rows).unwrap()
    }

    #[test]
    fn the_rules_read_the_refresh_radius_and_time_and_the_fireworm_slots() {
        let read = EnvAnimalRules::from_const_values(&const_values(vec![
            const_row(REFRESH, &["6", "40", "5", "5", "200", ""]),
            const_row(FIREWORM_ESCAPE, &["3", "5", "2", "", "", ""]),
        ]));
        let far_away = FarAway {
            radius_m: 40,
            after_s: 5,
        };
        let expected = EnvAnimalRules {
            far_away,
            fireworm: FIREWORM_RULES,
        };
        assert_eq!(read, Ok(expected));
        let still = EnvAnimalRules::from_const_values(&const_values(vec![
            const_row(REFRESH, &["6", "40", "5"]),
            const_row(FIREWORM_ESCAPE, &["3", "0"]),
        ]));
        let still = still.unwrap().fireworm;
        assert_eq!((still.appear_radius_m, still.max_blinks), (0, 0));
        assert!(!still.blinks_after(0));
    }

    #[test]
    fn a_fireworm_blinks_under_its_count_only_with_both_radii_set() {
        assert!(FIREWORM_RULES.blinks_after(0));
        assert!(FIREWORM_RULES.blinks_after(1));
        assert!(!FIREWORM_RULES.blinks_after(2));
        let no_radius = FirewormEscape {
            radius_m: 0,
            ..FIREWORM_RULES
        };
        assert!(!no_radius.blinks_after(0));
        let no_appear = FirewormEscape {
            appear_radius_m: 0,
            ..FIREWORM_RULES
        };
        assert!(!no_appear.blinks_after(0));
    }

    #[test]
    fn a_blinking_pass_blinks_with_an_avatar_near_and_never_starts_the_escape_clock() {
        let blinking = |now_s, near| Pass {
            near_escape: None,
            blink_near: Some(near),
            ..seen(now_s, false, false)
        };
        let mut animal = EnvAnimal::default();

        assert_eq!(animal.step(&blinking(T, false)), None);
        assert_eq!(animal.escape_since_s, 0);
        assert_eq!(animal.step(&blinking(T + 1, true)), Some(Leave::Blink));
    }

    #[test]
    fn the_far_away_death_and_the_alive_time_come_before_the_blink() {
        let blinking = |now_s, far| Pass {
            near_escape: None,
            blink_near: Some(true),
            ..seen(now_s, far, false)
        };
        let mut dying = EnvAnimal {
            far_away_since_s: T,
            ..EnvAnimal::default()
        };
        assert_eq!(dying.step(&blinking(T + 6, true)), Some(Leave::Die));
        let mut old = EnvAnimal {
            disappear_at_s: T,
            ..EnvAnimal::default()
        };
        assert_eq!(old.step(&blinking(T + 1, false)), Some(Leave::Timeout));
    }

    #[test]
    fn rules_without_a_readable_refresh_radius_and_time_refuse_naming_the_const() {
        let missing = const_values(vec![const_row(FIREWORM_ESCAPE, &["3", "5", "2"])]);
        let refused = EnvAnimalRules::from_const_values(&missing).unwrap_err();
        assert!(refused.to_string().contains(REFRESH), "{refused}");
        let unreadable = const_values(vec![const_row(REFRESH, &["6", "40", "soon"])]);
        let refused = EnvAnimalRules::from_const_values(&unreadable);
        assert_eq!(refused, Err(NoEnvAnimalRefresh));
    }

    fn group(gadget_id: GadgetId) -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {gadget_id}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"died\", \
               event = EventType.EVENT_ANY_GADGET_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"died\" }}, rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n"
        )
    }

    struct Fixture {
        harness: Harness,
        group: Entity,
        avatar: Entity,
        animal: Entity,
    }

    fn fixture(gadget_id: GadgetId, stand_at: Vec3) -> Fixture {
        let source = group(gadget_id);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, stand_at);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let animal = harness.gadget(group, 1).expect("spawned by the builder");
        harness.sent::<SceneEntityDisappearNotify>();
        harness.sent::<LifeStateChangeNotify>();
        Fixture {
            harness,
            group,
            avatar,
            animal,
        }
    }

    impl Fixture {
        fn try_catch(&self, op: InteractOp) -> Result<InteractPlan, Retcode> {
            let player = self.harness.player(OWNER);
            let id = self.harness.entity_id(self.animal);
            interact::plan(&self.harness.world, player, id, op)
        }

        /// The disappear type it left with, after checking it left its group for good.
        fn left(&mut self) -> VisionType {
            assert!(self.harness.world.get_entity(self.animal).is_err());
            assert!(self.harness.gadget(self.group, 1).is_none());
            let records = self.harness.world.get::<GroupRecords>(self.group).unwrap();
            assert!(records.dead.contains(&(MemberKind::Gadget, ConfigId(1))));
            assert!(records.oneoff_dead.is_empty());
            assert!(self.harness.log().is_empty(), "no ANY_GADGET_DIE");
            let gone = self.harness.sent::<SceneEntityDisappearNotify>();
            assert_eq!(gone.len(), 1);
            gone[0].1.disappear_type
        }

        fn died(&mut self) -> usize {
            self.harness.sent::<LifeStateChangeNotify>().len()
        }
    }

    #[test]
    fn catching_a_butterfly_plans_its_gather_items_as_an_env_animal_interaction() {
        let fixture = fixture(BUTTERFLY, AT);
        let planned = fixture.try_catch(InteractOp::Finish).unwrap();
        assert_eq!(planned.kind, InteractKind::GadgetEnvAnimal);
        assert_eq!(
            planned.kind.code(),
            open_shen_proto::game::InteractType::ENV_ANIMAL
        );
        assert_eq!(planned.effect, InteractEffect::Capture);
        assert_eq!(planned.gadget_id, BUTTERFLY);
        let wing = ItemCount {
            item: BUTTERFLY_WING,
            count: 1,
        };
        let expected = InteractReward::Items {
            items: vec![wing],
            limit: ItemLimit::EnvAnimal,
        };
        assert_eq!(planned.reward, expected);
        let started = fixture.try_catch(InteractOp::Start).unwrap();
        assert_eq!(started.effect, InteractEffect::None);
        assert_eq!(started.reward, InteractReward::None);
    }

    #[test]
    fn a_gadget_env_animal_without_a_gadget_row_starts_but_refuses_to_finish() {
        let fixture = fixture(ROWLESS_BUTTERFLY, AT);
        assert!(fixture.try_catch(InteractOp::Start).is_ok());
        let refused = fixture.try_catch(InteractOp::Finish).unwrap_err();
        assert_eq!(refused, Retcode::FAIL);
    }

    #[test]
    fn a_caught_butterfly_dies_then_leaves_with_a_pickup_and_stays_recorded() {
        let mut fixture = fixture(BUTTERFLY, AT);
        let id = fixture.harness.entity_id(fixture.animal);
        let planned = fixture.try_catch(InteractOp::Finish).unwrap();
        interact::apply(&mut fixture.harness.world, planned);
        fixture.harness.settle();
        let died = fixture.harness.sent::<LifeStateChangeNotify>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].1.entity_id, id.raw());
        assert_eq!(fixture.left(), VisionType::PICKUP);
    }

    #[test]
    fn a_caught_butterfly_hints_its_items_to_the_catcher_at_its_position() {
        let mut fixture = fixture(BUTTERFLY, AT);
        let world = &fixture.harness.world;
        let at = world.get::<Transform>(fixture.animal).unwrap().pos;
        let planned = fixture.try_catch(InteractOp::Finish).unwrap();
        interact::apply(&mut fixture.harness.world, planned);

        let hints = fixture.harness.sent::<DropHintNotify>();
        let [(to, hint)] = &hints[..] else {
            panic!("one drop hint: {hints:?}");
        };
        assert_eq!(*to, Recipient::Player(OWNER));
        assert_eq!(hint.item_id_list, [BUTTERFLY_WING.0]);
        assert_eq!(hint.position, Some(to_vector(at)));
    }

    #[test]
    fn a_caught_butterfly_raises_no_gadget_interacted() {
        let mut fixture = fixture(BUTTERFLY, AT);
        let planned = fixture.try_catch(InteractOp::Finish).unwrap();
        interact::apply(&mut fixture.harness.world, planned);
        fixture.harness.settle();
        assert!(fixture.harness.events::<GadgetInteracted>().is_empty());
    }

    #[test]
    fn a_caught_butterfly_tells_its_catcher_its_gadget_id_on_finish_only() {
        let mut fixture = fixture(BUTTERFLY, AT);
        let started = fixture.try_catch(InteractOp::Start).unwrap();
        interact::apply(&mut fixture.harness.world, started);
        let planned = fixture.try_catch(InteractOp::Finish).unwrap();
        interact::apply(&mut fixture.harness.world, planned);
        fixture.harness.settle();

        let caught = EnvAnimalCaught {
            uid: OWNER,
            animal_id: BUTTERFLY.0,
        };
        assert_eq!(fixture.harness.events::<EnvAnimalCaught>(), [caught]);
    }

    #[test]
    fn a_butterfly_left_alone_dies_after_the_far_away_time() {
        let mut fixture = fixture(BUTTERFLY, AT);
        let away = Vec3::new(150.0, 0.0, 200.0);
        fixture.harness.walk(fixture.avatar, away);
        fixture.harness.advance(Duration::from_secs(6));
        assert!(fixture.harness.world.get_entity(fixture.animal).is_ok());
        fixture.harness.advance(Duration::from_secs(1));
        assert_eq!(fixture.died(), 1);
        assert_eq!(fixture.left(), VisionType::DIE);
    }

    #[test]
    fn a_butterfly_escapes_once_its_alive_time_is_over() {
        let mut fixture = fixture(BUTTERFLY, Vec3::new(150.0, 0.0, 160.0));
        fixture.harness.advance(Duration::from_secs(60));
        assert!(fixture.harness.world.get_entity(fixture.animal).is_ok());
        fixture.harness.advance(Duration::from_secs(1));
        assert_eq!(fixture.died(), 0);
        assert_eq!(fixture.left(), VisionType::GATHER_ESCAPE);
    }

    #[test]
    fn a_butterfly_escapes_from_an_avatar_inside_its_escape_radius() {
        let mut fixture = fixture(BUTTERFLY, Vec3::new(150.0, 30.0, 153.0));
        fixture.harness.advance(Duration::from_secs(2));
        assert!(fixture.harness.world.get_entity(fixture.animal).is_ok());
        fixture.harness.advance(Duration::from_secs(1));
        assert_eq!(fixture.died(), 0);
        assert_eq!(fixture.left(), VisionType::GATHER_ESCAPE);
    }

    fn fireworms(harness: &mut Harness) -> Vec<(Entity, Vec3, u32)> {
        let mut gadgets = harness
            .world
            .query::<(Entity, &Gadget, &Transform, &EnvAnimal)>();
        gadgets
            .iter(&harness.world)
            .filter(|(_, gadget, _, _)| gadget.gadget_id == FIREFLY)
            .map(|(entity, _, transform, animal)| (entity, transform.pos, animal.blinks))
            .collect()
    }

    fn with_rules(harness: &mut Harness) {
        let far_away = FarAway {
            radius_m: 40,
            after_s: 5,
        };
        let rules = EnvAnimalRules {
            far_away,
            fireworm: FIREWORM_RULES,
        };
        harness.world.insert_resource(rules);
    }

    #[test]
    fn a_fireworm_near_an_avatar_blinks_five_metres_away_then_leaves() {
        let mut fixture = fixture(FIREFLY, AT);
        with_rules(&mut fixture.harness);
        fixture.harness.sent::<SceneEntityAppearNotify>();

        fixture.harness.advance(Duration::from_secs(1));

        assert_eq!(fixture.left(), VisionType::GATHER_ESCAPE);
        let [(blinked, pos, blinks)] = fireworms(&mut fixture.harness)[..] else {
            panic!("one new fireworm");
        };
        assert_eq!(blinks, 1);
        assert_eq!(pos.y, AT.y);
        assert!((pos.xz().distance(AT.xz()) - 5.0).abs() < 1e-3, "{pos:?}");
        let id = fixture.harness.entity_id(blinked).raw();
        let appeared = fixture.harness.sent::<SceneEntityAppearNotify>();
        let meet = appeared.iter().any(|(_, notify)| {
            notify.appear_type == VisionType::MEET
                && notify.entity_list.iter().any(|info| info.entity_id == id)
        });
        assert!(meet, "{appeared:?}");
    }

    #[test]
    fn a_fireworm_past_its_blinks_escapes_like_any_env_animal() {
        let mut fixture = fixture(FIREFLY, AT);
        with_rules(&mut fixture.harness);
        let animal = fixture.animal;
        fixture
            .harness
            .world
            .get_mut::<EnvAnimal>(animal)
            .unwrap()
            .blinks = 2;

        fixture.harness.advance(Duration::from_secs(4));
        assert!(fixture.harness.world.get_entity(animal).is_ok());
        fixture.harness.advance(Duration::from_secs(1));

        assert_eq!(fixture.left(), VisionType::GATHER_ESCAPE);
        assert!(fireworms(&mut fixture.harness).is_empty());
    }

    #[test]
    fn a_fireworm_outside_a_big_world_neither_blinks_nor_escapes() {
        let mut harness = Harness::new(&[]);
        with_rules(&mut harness);
        let room = harness.room();
        harness.enter(OWNER, room, AT);
        let spawn = GadgetSpawn {
            entity: None,
            scene: room,
            gadget_id: FIREFLY,
            pos: AT,
            rot: Vec3::ZERO,
            born: GadgetBornType::NONE,
            state: 0,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };
        let fireworm = spawn_gadget(&mut harness.world, spawn).unwrap();
        harness.sent::<SceneEntityDisappearNotify>();

        harness.advance(Duration::from_secs(10));

        assert!(harness.world.get_entity(fireworm).is_ok());
        assert_eq!(fireworms(&mut harness).len(), 1);
        assert!(harness.sent::<SceneEntityDisappearNotify>().is_empty());
    }
}
