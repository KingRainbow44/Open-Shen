//! The player state post-3.4 execs write that no system on main owns yet, and its save part.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::QuestExecType;
use open_shen_types::{DungeonId, MainQuestId, NpcId, QuestId, SceneId, UnixMillis};
use tracing::warn;

use crate::content::ContentEvent;
use crate::proto::{
    AnecdoteWishBin, EventsItemBin, ExecStateBin, HeldExecBin, SceneVarBin, SceneryBin,
};
use crate::state::QuestState;
use crate::trigger::update;

pub const EXEC_STATE: PersistEntry = PersistEntry {
    tag: "player-quest/exec-state",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<ExecState>(cx),
    save,
    load,
};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecState {
    /// Primary scenery id (101001) to the sub scenery it runs.
    pub sceneries: BTreeMap<u32, Scenery>,
    pub abyss_war: AbyssWar,
    /// A `QuestEventsConfigData` event, then the entry unlocked in it.
    pub events_items: BTreeSet<(u32, u32)>,
    /// An answered `QuestEventsGivingConfigData` row to the entry that answered it.
    pub events_givings: BTreeMap<u32, u32>,
    /// A `WorkerNotebookDataExcelConfigData` row to its value: 1 written, 2 read.
    pub notebook: BTreeMap<u32, u32>,
    pub scene_vars: BTreeMap<(SceneId, Box<str>), i32>,
    pub holy_soil: HolySoil,
    /// Weapon id to its mode, where mode 0 is the default and not kept.
    pub weapon_modes: BTreeMap<u32, u32>,
    pub finished_anecdotes: BTreeSet<u32>,
    /// Each took its stamps, so the finished ones past them are still to claim.
    pub anecdote_rewards_taken: u32,
    pub anecdote_wish: Option<AnecdoteWish>,
    /// A finished one is among them once a wish brought it back.
    pub open_anecdotes: BTreeSet<u32>,
    /// Were any drawn since the guide quest?
    pub anecdotes_drawn: bool,
    /// An anecdote to its finishes after the first, which paid no stamp.
    pub anecdote_repeats: BTreeMap<u32, u32>,
    /// The switch of the bored play.
    pub bored_open: bool,
    /// In hold order, each running once its dungeon is entered.
    pub held: Vec<HeldExec>,
    /// `MiscRenameExcelConfigData` id to the name `QuestRenameMiscReq` gave, trimmed.
    pub misc_names: BTreeMap<u32, String>,
    /// The figures quests put in the player's own train.
    pub train_figures: BTreeSet<u32>,
    /// When the Damselette's blessing ends, 0 for none.
    pub moon_blessing_until: UnixMillis,
    /// Scenes closed to co-op until a quest opened them.
    pub co_op_scenes: BTreeSet<SceneId>,
}

/// The last wish made, still running its cooldown once it came true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnecdoteWish {
    /// `None` once it came true.
    pub npc: Option<NpcId>,
    pub made_at: UnixMillis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scenery {
    pub sub_scenery: u32,
    pub state: SceneryState,
}

/// Wire values: the 7.2 client's `QuestSceneryState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SceneryState {
    None = 0,
    Pausing = 1,
    Running = 2,
    Finish = 3,
}

impl SceneryState {
    pub const fn code(self) -> u32 {
        self as u32
    }

    fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::None),
            1 => Some(Self::Pausing),
            2 => Some(Self::Running),
            3 => Some(Self::Finish),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbyssWar {
    /// `QuestAbyssWarLevelExcelConfigData` level to its state.
    pub levels: BTreeMap<u32, u32>,
    /// Limit region (20238002) to its state.
    pub regions: BTreeMap<u32, u32>,
    /// Account key (1001) to its value.
    pub account: BTreeMap<u32, i64>,
}

/// Which `AbyssWar` map an id keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbyssWarMap {
    Level,
    LimitRegion,
}

/// The 7.2 client's `QuestAbyssWarLevelStatusRunning` and `QuestAbyssWarLimitRegionStatusStart`.
pub const ABYSS_WAR_STARTED: u32 = 3;

/// Sets `state` on each id of `map` and re-checks the steps that read it.
pub fn set_abyss_war_state(
    world: &mut World,
    player: Entity,
    map: AbyssWarMap,
    ids: &[u32],
    state: u32,
) {
    let mut held = exec_state(world, player);
    let states = match map {
        AbyssWarMap::Level => &mut held.abyss_war.levels,
        AbyssWarMap::LimitRegion => &mut held.abyss_war.regions,
    };

    for &id in ids {
        states.insert(id, state);
    }

    crate::pages::abyss_war::notify_changed(world, player);
    update(world, player, ContentEvent::ExecState);
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HolySoil {
    pub running: bool,
    /// A `HolySoilMapRegionExcelConfigData` region to its state, only where it is not the row's.
    pub regions: BTreeMap<u32, bool>,
}

/// A dungeon exec waiting for its dungeon.
///
/// `params` are the exec's own, dungeon first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldExec {
    pub dungeon_id: DungeonId,
    pub kind: QuestExecType,
    pub quest: QuestId,
    pub main: MainQuestId,
    /// The quest's state when held, which a held `NOTIFY_GROUP_LUA` tells its groups.
    pub quest_state: QuestState,
    pub params: Vec<Box<str>>,
}

/// The player's `ExecState`, inserted empty on first use.
pub(crate) fn exec_state(world: &mut World, player: Entity) -> Mut<'_, ExecState> {
    if world.get::<ExecState>(player).is_none() {
        world.entity_mut(player).insert(ExecState::default());
    }
    world.get_mut::<ExecState>(player).expect("inserted above")
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let state = cx.root().get::<ExecState>().cloned().unwrap_or_default();
    to_bin(&state).encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let state = from_bin(ExecStateBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(state);

    Ok(())
}

pub(crate) fn to_bin(state: &ExecState) -> ExecStateBin {
    let sceneries = state
        .sceneries
        .iter()
        .map(|(&primary, scenery)| {
            let bin = SceneryBin {
                sub_scenery: scenery.sub_scenery,
                state: scenery.state.code(),
                ..Default::default()
            };
            (primary, bin)
        })
        .collect();
    let events_items = state
        .events_items
        .iter()
        .map(|&(event_id, item_id)| EventsItemBin { event_id, item_id, ..Default::default() })
        .collect();
    let scene_vars = state
        .scene_vars
        .iter()
        .map(|((scene_id, name), &value)| SceneVarBin {
            scene_id: scene_id.0,
            name: name.to_string(),
            value,
            ..Default::default()
        })
        .collect();
    let held = state
        .held
        .iter()
        .map(|exec| HeldExecBin {
            dungeon_id: exec.dungeon_id.0,
            kind: exec.kind.code(),
            quest_id: exec.quest.0,
            main_id: exec.main.0,
            params: exec.params.iter().map(ToString::to_string).collect(),
            quest_state: exec.quest_state.code(),
            ..Default::default()
        })
        .collect();

    ExecStateBin {
        sceneries,
        abyss_war_levels: state.abyss_war.levels.clone().into_iter().collect(),
        abyss_war_regions: state.abyss_war.regions.clone().into_iter().collect(),
        abyss_war_account: state.abyss_war.account.clone().into_iter().collect(),
        events_items,
        events_givings: state.events_givings.clone().into_iter().collect(),
        notebook: state.notebook.clone().into_iter().collect(),
        scene_vars,
        holy_soil_running: state.holy_soil.running,
        holy_soil_regions: state.holy_soil.regions.clone().into_iter().collect(),
        weapon_modes: state.weapon_modes.clone().into_iter().collect(),
        finished_anecdotes: state.finished_anecdotes.iter().copied().collect(),
        anecdote_rewards_taken: state.anecdote_rewards_taken,
        anecdote_wish: state.anecdote_wish.map(wish_to_bin),
        open_anecdotes: state.open_anecdotes.iter().copied().collect(),
        anecdotes_drawn: state.anecdotes_drawn,
        anecdote_repeats: state.anecdote_repeats.clone().into_iter().collect(),
        bored_open: state.bored_open,
        held,
        misc_names: state.misc_names.clone().into_iter().collect(),
        train_figures: state.train_figures.iter().copied().collect(),
        moon_blessing_until_ms: state.moon_blessing_until.0,
        co_op_scenes: state.co_op_scenes.iter().map(|scene| scene.0).collect(),
        ..Default::default()
    }
}

/// A scenery state, or a held exec kind or quest state, this build does not know is dropped.
pub(crate) fn from_bin(bin: ExecStateBin) -> ExecState {
    let sceneries = sceneries_from_bin(bin.sceneries);
    let held = held_from_bin(bin.held);

    let scene_vars = bin
        .scene_vars
        .into_iter()
        .map(|var| ((SceneId(var.scene_id), var.name.into()), var.value))
        .collect();
    let events_items = bin
        .events_items
        .into_iter()
        .map(|item| (item.event_id, item.item_id))
        .collect();

    ExecState {
        sceneries,
        abyss_war: AbyssWar {
            levels: bin.abyss_war_levels.into_iter().collect(),
            regions: bin.abyss_war_regions.into_iter().collect(),
            account: bin.abyss_war_account.into_iter().collect(),
        },
        events_items,
        events_givings: bin.events_givings.into_iter().collect(),
        notebook: bin.notebook.into_iter().collect(),
        scene_vars,
        holy_soil: HolySoil {
            running: bin.holy_soil_running,
            regions: bin.holy_soil_regions.into_iter().collect(),
        },
        weapon_modes: bin.weapon_modes.into_iter().collect(),
        finished_anecdotes: bin.finished_anecdotes.into_iter().collect(),
        anecdote_rewards_taken: bin.anecdote_rewards_taken,
        anecdote_wish: bin.anecdote_wish.map(wish_from_bin),
        open_anecdotes: bin.open_anecdotes.into_iter().collect(),
        anecdotes_drawn: bin.anecdotes_drawn,
        anecdote_repeats: bin.anecdote_repeats.into_iter().collect(),
        bored_open: bin.bored_open,
        held,
        misc_names: bin.misc_names.into_iter().collect(),
        train_figures: bin.train_figures.into_iter().collect(),
        moon_blessing_until: UnixMillis(bin.moon_blessing_until_ms),
        co_op_scenes: bin.co_op_scenes.into_iter().map(SceneId).collect(),
    }
}

fn wish_to_bin(wish: AnecdoteWish) -> AnecdoteWishBin {
    AnecdoteWishBin {
        npc_id: wish.npc.map_or(0, |npc| npc.0),
        made_at_ms: wish.made_at.0,
        ..Default::default()
    }
}

fn wish_from_bin(bin: AnecdoteWishBin) -> AnecdoteWish {
    AnecdoteWish {
        npc: (bin.npc_id != 0).then_some(NpcId(bin.npc_id)),
        made_at: UnixMillis(bin.made_at_ms),
    }
}

fn sceneries_from_bin(bins: impl IntoIterator<Item = (u32, SceneryBin)>) -> BTreeMap<u32, Scenery> {
    let mut sceneries = BTreeMap::new();
    for (primary, scenery) in bins {
        let Some(state) = SceneryState::from_code(scenery.state) else {
            warn!(
                "scenery {primary} has unknown state {}, dropped",
                scenery.state
            );
            continue;
        };

        let scenery = Scenery { sub_scenery: scenery.sub_scenery, state };
        sceneries.insert(primary, scenery);
    }

    sceneries
}

fn held_from_bin(bins: Vec<HeldExecBin>) -> Vec<HeldExec> {
    let mut held = Vec::new();
    for exec in bins {
        let kind = QuestExecType::from_code(exec.kind);
        let quest_state = QuestState::from_code(exec.quest_state);
        let (Some(kind), Some(quest_state)) = (kind, quest_state) else {
            warn!(
                "held exec of kind {} and quest state {} for quest {}, unknown, dropped",
                exec.kind, exec.quest_state, exec.quest_id
            );
            continue;
        };

        held.push(HeldExec {
            dungeon_id: DungeonId(exec.dungeon_id),
            kind,
            quest: QuestId(exec.quest_id),
            main: MainQuestId(exec.main_id),
            quest_state,
            params: exec.params.into_iter().map(Into::into).collect(),
        });
    }

    held
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exec_state_round_trips_through_its_save() {
        let running = Scenery {
            sub_scenery: 10100102,
            state: SceneryState::Running,
        };

        let held = HeldExec {
            dungeon_id: DungeonId(1345),
            kind: QuestExecType::DeferredDungeonRefreshGroupSuite,
            quest: QuestId(702915),
            main: MainQuestId(7029),
            quest_state: QuestState::Finished,
            params: vec!["1345".into(), "20374".into(), "220374009,1".into()],
        };

        let state = ExecState {
            sceneries: BTreeMap::from([(101001, running)]),
            abyss_war: AbyssWar {
                levels: BTreeMap::from([(106, 1)]),
                regions: BTreeMap::from([(20238002, 4)]),
                account: BTreeMap::from([(1002, -1200)]),
            },
            events_items: BTreeSet::from([(4001, 10107)]),
            events_givings: BTreeMap::from([(400_101, 10110)]),
            notebook: BTreeMap::from([(1_010_101, 2)]),
            scene_vars: BTreeMap::from([((SceneId(3), "Scenevar_GZJR".into()), -2)]),
            holy_soil: HolySoil {
                running: true,
                regions: BTreeMap::from([(1002, false), (1003, true)]),
            },
            weapon_modes: BTreeMap::from([(11428, 1)]),
            finished_anecdotes: BTreeSet::from([100001]),
            anecdote_rewards_taken: 2,
            anecdote_wish: Some(AnecdoteWish {
                npc: Some(NpcId(9801)),
                made_at: UnixMillis(1_795_003_200_000),
            }),
            open_anecdotes: BTreeSet::from([100001]),
            anecdotes_drawn: true,
            anecdote_repeats: BTreeMap::from([(100001, 1)]),
            bored_open: true,
            held: vec![held],
            misc_names: BTreeMap::from([(2, "Pebble".to_owned())]),
            train_figures: BTreeSet::from([2, 18]),
            moon_blessing_until: UnixMillis(1_795_608_000_000),
            co_op_scenes: BTreeSet::from([SceneId(103)]),
        };

        let mut bytes = Vec::new();
        to_bin(&state).encode(&mut bytes);

        let loaded = from_bin(ExecStateBin::decode(&bytes[..]).unwrap());

        assert_eq!(loaded, state);
    }

    #[test]
    fn an_unknown_scenery_state_or_held_kind_is_dropped_on_load() {
        let bin = ExecStateBin {
            sceneries: [(
                101001,
                SceneryBin {
                    sub_scenery: 10100102,
                    state: 9,
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
            held: vec![HeldExecBin { dungeon_id: 1345, kind: 9999, ..Default::default() }],
            bored_open: true,
            ..Default::default()
        };

        let loaded = from_bin(bin);

        let wanted = ExecState { bored_open: true, ..ExecState::default() };
        assert_eq!(loaded, wanted);
    }
}
