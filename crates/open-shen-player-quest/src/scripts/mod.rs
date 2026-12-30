//! The share configs (`Q<main>ShareConfig.lua`).

pub(crate) mod rewind;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_resources::QuestExec;
use open_shen_types::{
    DungeonId, GadgetId, ItemId, MainQuestId, MonsterId, NpcId, PointId, QuestId, SceneId, Vec3,
};

use crate::content::world::scene::placed_point;
use crate::state::{ParentQuestState, QuestBook, QuestState, SubQuest};

/// Filled once by the game, shared by every world.
#[derive(Resource, Clone, Debug, Default)]
pub struct QuestScripts(Arc<HashMap<MainQuestId, ParentQuestScript>>);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParentQuestScript {
    /// `rewind_data`, by sub quest.
    pub rewind: BTreeMap<QuestId, QuestScript>,
    /// `quest_data`, by sub quest.
    pub quest: BTreeMap<QuestId, QuestScript>,
    /// `finish_action.SERVER`, ordered as `cancel`.
    pub finish: Vec<QuestExec>,
    /// `fail_action.SERVER`, ordered as `cancel`.
    pub fail: Vec<QuestExec>,
    /// `cancel_action.SERVER`, by exec name in sorted order, then as listed.
    pub cancel: Vec<QuestExec>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestScript {
    pub avatar: Option<AvatarScript>,
    pub npcs: Vec<NpcScript>,
    pub monsters: Vec<MonsterId>,
    pub items: Vec<ItemId>,
    pub gadgets: Vec<GadgetScript>,
    pub quest_var: Vec<i32>,
    pub transmit_points: Vec<TransmitPointScript>,
    pub enter_dungeon_points: Vec<EnterDungeonPointScript>,
}

/// A dummy point name of its scene.
///
/// `placed` stays `None` until resolved, or when it never is.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptPoint {
    pub scene_id: SceneId,
    pub name: Arc<str>,
    pub placed: Option<Placement>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    pub pos: Vec3,
    pub rot: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AvatarScript {
    pub point: ScriptPoint,
    /// Zero for none. A point outside a player scene is reached only inside this dungeon.
    pub offline_dungeon_id: DungeonId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NpcScript {
    pub id: NpcId,
    pub room_id: u32,
    pub point: ScriptPoint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GadgetScript {
    pub id: GadgetId,
    pub chest_drop_id: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransmitPointScript {
    pub point_id: PointId,
    pub point: ScriptPoint,
    /// Do the fallen of its dungeon get up here once it is taken?
    pub set_revive_point: bool,
}

/// `pos` is placed in the dungeon's scene.
#[derive(Clone, Debug, PartialEq)]
pub struct EnterDungeonPointScript {
    pub point_id: PointId,
    pub dungeon_id: DungeonId,
    pub pos: Arc<str>,
    pub set_revive_point: bool,
}

impl EnterDungeonPointScript {
    /// Places the entry at startup.
    ///
    /// The loader has no dungeon rows, so the entry does.
    pub fn place(
        &self,
        dungeon_scene: SceneId,
        dummy_point: impl Fn(SceneId, &str) -> Option<Placement>,
    ) -> Option<Placement> {
        let point = ScriptPoint {
            scene_id: dungeon_scene,
            name: self.pos.clone(),
            placed: None,
        };
        place(&point, dummy_point)
    }
}

impl QuestScripts {
    /// Returns the scripts and how many points stayed unplaced.
    pub fn resolve(
        mut parents: HashMap<MainQuestId, ParentQuestScript>,
        dummy_point: impl Fn(SceneId, &str) -> Option<Placement>,
    ) -> (Self, usize) {
        let mut unplaced = 0;
        for parent in parents.values_mut() {
            let scripts = parent.rewind.values_mut().chain(parent.quest.values_mut());
            for point in scripts.flat_map(QuestScript::points_mut) {
                point.placed = place(point, &dummy_point);
                unplaced += usize::from(point.placed.is_none());
            }
        }

        (Self(Arc::new(parents)), unplaced)
    }

    pub fn parents(&self) -> &HashMap<MainQuestId, ParentQuestScript> {
        &self.0
    }

    /// `rewind_data` only, empty when the quest has no entry.
    pub fn rewind_vars(&self, main: MainQuestId, quest: QuestId) -> &[i32] {
        self.rewind(main, quest)
            .map_or(&[], |script| script.quest_var.as_slice())
    }

    /// `rewind_data` only, and only once its point is placed.
    pub fn rewind_avatar(&self, main: MainQuestId, quest: QuestId) -> Option<&AvatarScript> {
        let avatar = self.rewind(main, quest)?.avatar.as_ref()?;
        avatar.point.placed.is_some().then_some(avatar)
    }

    /// `fail` and `cancel` run these.
    ///
    /// None for a live parent.
    pub fn end_execs(&self, main: MainQuestId, end: ParentQuestState) -> &[QuestExec] {
        let Some(parent) = self.0.get(&main) else {
            return &[];
        };

        match end {
            ParentQuestState::None => &[],
            ParentQuestState::Finished => &parent.finish,
            ParentQuestState::Failed => &parent.fail,
            ParentQuestState::Canceled => &parent.cancel,
        }
    }

    /// `quest_data` only, the first of a point id.
    pub fn enter_dungeon_point(
        &self,
        main: MainQuestId,
        quest: QuestId,
        point_id: PointId,
    ) -> Option<&EnterDungeonPointScript> {
        let script = self.0.get(&main)?.quest.get(&quest)?;
        script
            .enter_dungeon_points
            .iter()
            .find(|point| point.point_id == point_id)
    }

    /// The running step that picks the story up again inside a dungeon, and where.
    ///
    /// The step that started last wins, then the higher id.
    /// `progress` is how far a main got, which picks one of a step's several spots.
    pub fn story_point(
        &self,
        book: &QuestBook,
        dungeon_id: DungeonId,
        progress: impl Fn(MainQuestId) -> Option<i32>,
    ) -> Option<(QuestId, &EnterDungeonPointScript)> {
        let running = book
            .quests()
            .filter(|step| step.state == QuestState::Unfinished);
        let mut newest = None;
        for step in running {
            let point = self.point_into(step.main, step.id, dungeon_id, progress(step.main));
            let Some(point) = point else {
                continue;
            };
            let started = (step.start_time_secs, step.id);
            if newest.is_none_or(|(latest, _)| started > latest) {
                newest = Some((started, point));
            }
        }

        newest.map(|((_, step), point)| (step, point))
    }

    /// Where the fallen of a dungeon get up while a step that marks a revive point runs.
    ///
    /// That is its rewind avatar, which may stand away from the marked point.
    pub fn revive_spot(&self, book: &QuestBook, dungeon_id: DungeonId) -> Option<Placement> {
        let spot = |step: &SubQuest| {
            let script = self.0.get(&step.main)?.quest.get(&step.id)?;
            let mut points = script.transmit_points.iter();
            let avatar = self.rewind_avatar(step.main, step.id)?;
            let is_here = avatar.offline_dungeon_id == dungeon_id;
            let has_spot = is_here && points.any(|point| point.set_revive_point);

            avatar.point.placed.filter(|_| has_spot)
        };

        book.quests()
            .filter(|step| step.state == QuestState::Unfinished)
            .filter_map(|step| Some(((step.start_time_secs, step.id), spot(step)?)))
            .max_by_key(|(started, _)| *started)
            .map(|(_, placed)| placed)
    }

    /// `quest_data` only: the furthest point into the dungeon the main reached, else the first.
    pub fn point_into(
        &self,
        main: MainQuestId,
        quest: QuestId,
        dungeon_id: DungeonId,
        progress: Option<i32>,
    ) -> Option<&EnterDungeonPointScript> {
        let script = self.0.get(&main)?.quest.get(&quest)?;
        let points = script.enter_dungeon_points.iter();
        let into = points.filter(|point| point.dungeon_id == dungeon_id);
        let first = into.clone().next();
        let Some(progress) = progress.and_then(|progress| u32::try_from(progress).ok()) else {
            return first;
        };

        // Point 1 is the story's way in, and each step of progress goes on at the next one.
        let reached = progress.saturating_add(1);
        let furthest = into
            .filter(|point| point.point_id.0 <= reached)
            .max_by_key(|point| point.point_id);

        furthest.or(first)
    }

    fn rewind(&self, main: MainQuestId, quest: QuestId) -> Option<&QuestScript> {
        self.0.get(&main)?.rewind.get(&quest)
    }
}

impl QuestScript {
    fn points_mut(&mut self) -> Vec<&mut ScriptPoint> {
        let avatar = self.avatar.iter_mut().map(|avatar| &mut avatar.point);
        let npcs = self.npcs.iter_mut().map(|npc| &mut npc.point);
        let transmit = self
            .transmit_points
            .iter_mut()
            .map(|point| &mut point.point);

        avatar.chain(npcs).chain(transmit).collect()
    }
}

/// A placed name carries its own pose.
///
/// It is only checked against the numbered point.
fn place(
    point: &ScriptPoint,
    dummy_point: impl Fn(SceneId, &str) -> Option<Placement>,
) -> Option<Placement> {
    let Some(placed) = point.name.trim().strip_prefix('[') else {
        return dummy_point(point.scene_id, &point.name);
    };
    let (pos, rot) = placed_point(placed)?;

    Some(Placement { pos, rot: rot.unwrap_or(Vec3::ZERO) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: MainQuestId = MainQuestId(381);
    const STEP: QuestId = QuestId(38101);

    fn point(scene_id: u32, name: &str) -> ScriptPoint {
        ScriptPoint {
            scene_id: SceneId(scene_id),
            name: name.into(),
            placed: None,
        }
    }

    fn avatar(name: &str) -> AvatarScript {
        AvatarScript {
            point: point(3, name),
            offline_dungeon_id: DungeonId(0),
        }
    }

    fn known(scene_id: SceneId, name: &str) -> Option<Placement> {
        let placement = Placement {
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };
        (scene_id == SceneId(3) && name == "Q381Player").then_some(placement)
    }

    fn one_parent(
        rewind: QuestScript,
        quest: QuestScript,
    ) -> HashMap<MainQuestId, ParentQuestScript> {
        let parent = ParentQuestScript {
            rewind: BTreeMap::from([(STEP, rewind)]),
            quest: BTreeMap::from([(STEP, quest)]),
            ..ParentQuestScript::default()
        };
        HashMap::from([(MAIN, parent)])
    }

    #[test]
    fn a_point_resolves_by_name_in_its_scene_or_from_its_placed_form() {
        let rewind = QuestScript {
            avatar: Some(avatar("Q381Player")),
            transmit_points: vec![TransmitPointScript {
                point_id: PointId(1),
                point: point(3, "[3_7940:-379.5,241.5,2698.5,0.000,181.0,0.000]"),
                set_revive_point: false,
            }],
            npcs: vec![NpcScript {
                id: NpcId(1009),
                room_id: 0,
                point: point(3, "[3_13649:2191.5,211.5,-875.5]"),
            }],
            ..QuestScript::default()
        };

        let (scripts, unplaced) =
            QuestScripts::resolve(one_parent(rewind, QuestScript::default()), known);

        assert_eq!(unplaced, 0);
        let script = &scripts.parents()[&MAIN].rewind[&STEP];
        let avatar = script.avatar.as_ref().unwrap();
        assert_eq!(avatar.point.placed, known(SceneId(3), "Q381Player"));
        let placed = Placement {
            pos: Vec3::new(-379.5, 241.5, 2698.5),
            rot: Vec3::new(0.0, 181.0, 0.0),
        };

        assert_eq!(script.transmit_points[0].point.placed, Some(placed));
        let bare = Placement {
            pos: Vec3::new(2191.5, 211.5, -875.5),
            rot: Vec3::ZERO,
        };

        assert_eq!(script.npcs[0].point.placed, Some(bare));
    }

    #[test]
    fn an_unresolved_point_stays_unplaced() {
        let rewind = QuestScript {
            avatar: Some(avatar("Q381Elsewhere")),
            ..QuestScript::default()
        };

        let quest = QuestScript {
            npcs: vec![NpcScript {
                id: NpcId(1009),
                room_id: 0,
                point: point(1006, "Q381Player"),
            }],
            ..QuestScript::default()
        };

        let (scripts, unplaced) = QuestScripts::resolve(one_parent(rewind, quest), known);

        assert_eq!(unplaced, 2);
        let parent = &scripts.parents()[&MAIN];
        assert_eq!(
            parent.rewind[&STEP].avatar.as_ref().unwrap().point.placed,
            None
        );
        assert_eq!(parent.quest[&STEP].npcs[0].point.placed, None);
        assert_eq!(scripts.rewind_avatar(MAIN, STEP), None);
    }

    #[test]
    fn rewind_lookups_read_rewind_data_only() {
        let rewind = QuestScript { quest_var: vec![2, -1], ..QuestScript::default() };
        let quest = QuestScript {
            avatar: Some(avatar("Q381Player")),
            quest_var: vec![7],
            ..QuestScript::default()
        };

        let (scripts, _) = QuestScripts::resolve(one_parent(rewind, quest), known);

        assert_eq!(scripts.rewind_vars(MAIN, STEP), [2, -1]);
        assert_eq!(scripts.rewind_avatar(MAIN, STEP), None);
        assert!(scripts.rewind_vars(MAIN, QuestId(38102)).is_empty());
        assert!(scripts.rewind_vars(MainQuestId(382), STEP).is_empty());

        let rewind = QuestScript {
            avatar: Some(avatar("Q381Player")),
            ..QuestScript::default()
        };

        let (scripts, _) = QuestScripts::resolve(one_parent(rewind, QuestScript::default()), known);
        let found = scripts.rewind_avatar(MAIN, STEP).unwrap();
        assert_eq!(found.point.placed, known(SceneId(3), "Q381Player"));
    }

    #[test]
    fn an_enter_dungeon_point_is_found_in_quest_data_only() {
        let point = |point_id, dungeon_id, pos: &str| EnterDungeonPointScript {
            point_id: PointId(point_id),
            dungeon_id: DungeonId(dungeon_id),
            pos: pos.into(),
            set_revive_point: false,
        };

        let quest = QuestScript {
            enter_dungeon_points: vec![point(1, 1188, "first"), point(1, 1189, "second")],
            ..QuestScript::default()
        };

        let rewind = QuestScript {
            enter_dungeon_points: vec![point(2, 1188, "rewind")],
            ..QuestScript::default()
        };

        let (scripts, _) = QuestScripts::resolve(one_parent(rewind, quest), known);

        let found = scripts.enter_dungeon_point(MAIN, STEP, PointId(1));

        assert_eq!(found, Some(&point(1, 1188, "first")));
        assert_eq!(scripts.enter_dungeon_point(MAIN, STEP, PointId(2)), None);
        assert_eq!(
            scripts.enter_dungeon_point(MAIN, QuestId(38102), PointId(1)),
            None
        );
    }

    const NEXT_STEP: QuestId = QuestId(38102);
    const LATE_STEP: QuestId = QuestId(38103);
    const TRAIN: DungeonId = DungeonId(2222);
    const CAVE: DungeonId = DungeonId(1188);

    fn entry(point_id: u32, dungeon_id: DungeonId, pos: &str) -> EnterDungeonPointScript {
        EnterDungeonPointScript {
            point_id: PointId(point_id),
            dungeon_id,
            pos: pos.into(),
            set_revive_point: false,
        }
    }

    /// `STEP` has a spot in both dungeons, the other two in the train only.
    fn train_scripts() -> QuestScripts {
        let script =
            |enter_dungeon_points| QuestScript { enter_dungeon_points, ..QuestScript::default() };
        let quest = BTreeMap::from([
            (
                STEP,
                script(vec![entry(2, CAVE, "cave"), entry(1, TRAIN, "front")]),
            ),
            (NEXT_STEP, script(vec![entry(1, TRAIN, "rear")])),
            (
                LATE_STEP,
                script(vec![
                    entry(1, TRAIN, "first car"),
                    entry(2, TRAIN, "second car"),
                    entry(3, CAVE, "cave"),
                    entry(4, TRAIN, "last car"),
                ]),
            ),
        ]);
        let parent = ParentQuestScript { quest, ..ParentQuestScript::default() };

        QuestScripts::resolve(HashMap::from([(MAIN, parent)]), known).0
    }

    fn step(id: QuestId, state: QuestState, start_time_secs: u32) -> SubQuest {
        SubQuest {
            id,
            main: MAIN,
            state,
            start_time_secs,
            ..SubQuest::default()
        }
    }

    const FLIGHT_SPOT: &str = "[20374_5:1.0,2.0,3.0,0.0,90.0,0.0]";
    const LATER_SPOT: &str = "[20374_87:7.0,8.0,9.0]";

    /// A rewind script with an avatar in the cave.
    fn rewound_to(name: &str) -> QuestScript {
        let offline_dungeon_id = CAVE;
        let avatar = AvatarScript { point: point(20374, name), offline_dungeon_id };

        QuestScript { avatar: Some(avatar), ..QuestScript::default() }
    }

    /// Both steps rewind into the cave, `NEXT_STEP` marking a revive point only if asked.
    fn flight_spot(
        steps: Vec<SubQuest>,
        dungeon_id: DungeonId,
        next_marks: bool,
    ) -> Option<Placement> {
        let marked = |set_revive_point| QuestScript {
            transmit_points: vec![TransmitPointScript {
                point_id: PointId(1),
                point: point(20374, "[20374_445:4.0,5.0,6.0]"),
                set_revive_point,
            }],
            ..QuestScript::default()
        };
        let parent = ParentQuestScript {
            rewind: BTreeMap::from([
                (STEP, rewound_to(FLIGHT_SPOT)),
                (NEXT_STEP, rewound_to(LATER_SPOT)),
            ]),
            quest: BTreeMap::from([(STEP, marked(true)), (NEXT_STEP, marked(next_marks))]),
            ..ParentQuestScript::default()
        };
        let (scripts, _) = QuestScripts::resolve(HashMap::from([(MAIN, parent)]), known);

        scripts.revive_spot(&QuestBook::default().with_live(steps, []), dungeon_id)
    }

    #[test]
    fn the_fallen_get_up_at_the_rewind_avatar_of_a_running_step_that_marks_a_revive_point() {
        let spot = Placement {
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };
        let running = || vec![step(STEP, QuestState::Unfinished, 10)];

        assert_eq!(flight_spot(running(), CAVE, true), Some(spot));
        assert_eq!(flight_spot(running(), TRAIN, true), None);
        let ended = vec![step(STEP, QuestState::Finished, 10)];
        assert_eq!(flight_spot(ended, CAVE, true), None);
    }

    #[test]
    fn a_later_step_moves_the_revive_only_when_it_marks_a_point_itself() {
        let both = || {
            vec![
                step(STEP, QuestState::Unfinished, 10),
                step(NEXT_STEP, QuestState::Unfinished, 20),
            ]
        };
        let east_m = |spot: Option<Placement>| spot.map(|placed| placed.pos.x);

        assert_eq!(east_m(flight_spot(both(), CAVE, true)), Some(7.0));
        assert_eq!(east_m(flight_spot(both(), CAVE, false)), Some(1.0));
    }

    fn story_spot(steps: Vec<SubQuest>, dungeon_id: DungeonId) -> Option<String> {
        story_spot_at(steps, dungeon_id, None)
    }

    fn story_spot_at(
        steps: Vec<SubQuest>,
        dungeon_id: DungeonId,
        progress: Option<i32>,
    ) -> Option<String> {
        let book = QuestBook::default().with_live(steps, []);
        let scripts = train_scripts();

        scripts
            .story_point(&book, dungeon_id, |_| progress)
            .map(|(_, point)| point.pos.to_string())
    }

    #[test]
    fn the_story_goes_on_at_the_running_steps_spot_in_that_dungeon() {
        let steps = || {
            vec![
                step(STEP, QuestState::Finished, 10),
                step(NEXT_STEP, QuestState::Unfinished, 20),
            ]
        };

        assert_eq!(story_spot(steps(), TRAIN).as_deref(), Some("rear"));
        assert_eq!(story_spot(steps(), CAVE), None);
        assert_eq!(story_spot(Vec::new(), TRAIN), None);
        let unstarted = vec![step(STEP, QuestState::Unstarted, 0)];
        assert_eq!(story_spot(unstarted, CAVE), None);
    }

    #[test]
    fn a_step_with_several_spots_goes_on_at_the_furthest_one_its_main_reached() {
        let spot = |progress| {
            let steps = vec![step(LATE_STEP, QuestState::Unfinished, 10)];
            story_spot_at(steps, TRAIN, progress)
        };

        assert_eq!(spot(None).as_deref(), Some("first car"));
        assert_eq!(spot(Some(0)).as_deref(), Some("first car"));
        assert_eq!(spot(Some(1)).as_deref(), Some("second car"));
        assert_eq!(spot(Some(2)).as_deref(), Some("second car"));
        assert_eq!(spot(Some(3)).as_deref(), Some("last car"));
        assert_eq!(spot(Some(9)).as_deref(), Some("last car"));
    }

    #[test]
    fn of_several_running_steps_the_last_to_start_says_where_the_story_goes_on() {
        let started = |first, second| {
            vec![
                step(STEP, QuestState::Unfinished, first),
                step(NEXT_STEP, QuestState::Unfinished, second),
            ]
        };

        assert_eq!(story_spot(started(20, 10), TRAIN).as_deref(), Some("front"));
        assert_eq!(story_spot(started(10, 20), TRAIN).as_deref(), Some("rear"));
        assert_eq!(story_spot(started(10, 10), TRAIN).as_deref(), Some("rear"));
        assert_eq!(story_spot(started(10, 20), CAVE).as_deref(), Some("cave"));
    }
}
