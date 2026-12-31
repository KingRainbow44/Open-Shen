//! The check and act halves of the `GadgetInteractReq` transaction.

mod check;
pub mod deshret_obelisk;
pub mod echo_shell;
pub mod projector;
pub(crate) mod true_ice;
pub mod ui;
pub mod view;
pub mod worktop;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{InterOpType, InteractType, Retcode};
use open_shen_resources::InteractCond;
use open_shen_types::{
    ConfigId, DropId, EntityId, GadgetId, GroupId, ItemCount, ItemLimitType, Uid, Vec3,
};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::debug;

pub use check::{
    DistanceLog, INTERACT_REJECT_FALLBACK_M, InteractDistance, InteractLogLimit, InteractLogRecord,
    flush_logs, record_distance,
};
pub(crate) use check::{
    is_within, stands_at, stands_within, visible as visible_gadget, within_reach,
};

use crate::chest::{self, Chest};
use crate::env_animal::gadget::EnvAnimal;
use crate::gadget::state::set_state;
use crate::gadget::{Gadget, Interactable, QuestGadget, leave_dead, record_left};
use crate::gather::{self, Gather};
use crate::interact::deshret_obelisk::DeshretObelisk;
use crate::interact::echo_shell::{EchoShell, ShellAct};
use crate::interact::view::View;
use crate::loot::trifle::{self, Trifle};
use crate::monster::{Monster, env_animal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractOp {
    Start,
    Finish,
}

impl InteractOp {
    pub fn from_proto(op: InterOpType) -> Self {
        if op == InterOpType::START {
            Self::Start
        } else {
            Self::Finish
        }
    }
}

/// `GadgetInteractRsp.interact_type`.
///
/// `Consume` for a gadget only its interact row drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractKind {
    Consume,
    DeshretObelisk,
    EchoShell,
    Gather,
    OpenChest,
    /// Answers `NONE`: monsters keep their own interact type.
    EnvAnimal,
    GadgetEnvAnimal,
    PickItem,
    QuestGadget,
    View,
}

impl InteractKind {
    pub const fn code(self) -> InteractType {
        match self {
            Self::EnvAnimal => InteractType::NONE,
            Self::Consume => InteractType::CONSUME,
            Self::DeshretObelisk => InteractType::DESHRET_OBELISK,
            Self::EchoShell => InteractType::ECHO_SHELL,
            Self::Gather => InteractType::GATHER,
            Self::OpenChest => InteractType::OPEN_CHEST,
            Self::GadgetEnvAnimal => InteractType::ENV_ANIMAL,
            Self::PickItem => InteractType::PICK_ITEM,
            Self::QuestGadget => InteractType::QUEST_GADGET,
            Self::View => InteractType::VIEW,
        }
    }
}

/// Paid by the seam through player-core's `check_cost` and `pay`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InteractCost {
    pub items: Vec<ItemCount>,
}

/// Which of player-core's output limits the grant counts against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemLimit {
    None,
    /// The code the chest resolved at spawn, `Chest::item_limit`.
    Chest(ItemLimitType),
    /// The code `chest::blossom::plan` resolved from the chest's refresh row.
    Blossom(ItemLimitType),
    /// The code of the drop that left the trifle.
    Trifle(ItemLimitType),
    /// The code the general reward's creator gave it, `GeneralReward::item_limit`.
    GeneralReward(ItemLimitType),
    /// The drop limit type of the play's type.
    MpPlay(ItemLimitType),
    Gather,
    EnvAnimal,
}

/// Rolled, bag-checked and granted by the seam before `apply`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InteractReward {
    None,
    Drop {
        drop: DropId,
        count: u32,
        owner_items: ItemLimit,
    },
    Items {
        items: Vec<ItemCount>,
        limit: ItemLimit,
    },
}

impl InteractReward {
    /// The output limit code the grant counts against.
    pub const fn item_limit(&self) -> ItemLimitType {
        let limit = match self {
            Self::None => return ItemLimitType::NONE,
            Self::Drop { owner_items, .. } => *owner_items,
            Self::Items { limit, .. } => *limit,
        };

        match limit {
            ItemLimit::None => ItemLimitType::NONE,
            ItemLimit::Chest(limit)
            | ItemLimit::Blossom(limit)
            | ItemLimit::Trifle(limit)
            | ItemLimit::GeneralReward(limit)
            | ItemLimit::MpPlay(limit) => limit,
            ItemLimit::Gather => ItemLimitType::GATHER,
            ItemLimit::EnvAnimal => ItemLimitType::ENV_ANIMAL,
        }
    }

    /// The fixed lines.
    ///
    /// A drop's roll is the seam's.
    pub fn items(&self) -> &[ItemCount] {
        match self {
            Self::Items { items, .. } => items,
            Self::None | Self::Drop { .. } => &[],
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum InteractEffect {
    /// A `Start` op, or a pure acknowledgement.
    None,
    SetState(u32),
    OpenChest,
    Gather,
    Capture,
    PickUp,
    QuestGadget,
    View,
    /// Set by the seam once the echo shell activity answers a Finish.
    EchoShell(ShellAct),
}

#[derive(Debug)]
pub struct InteractPlan {
    pub uid: Uid,
    /// The monster, for an env animal.
    pub gadget: Entity,
    pub gadget_id: GadgetId,
    pub kind: InteractKind,
    pub op: InteractOp,
    pub cost: Option<InteractCost>,
    pub reward: InteractReward,
    pub effect: InteractEffect,
    /// The gadget's chain on a `SET_GADGET_CHAIN_BUFF` row's Finish.
    ///
    /// The seam grants its buff.
    pub chain_buff: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InteractApplied {
    pub drop_pos: Vec3,
    pub scene: Entity,
}

/// Quest content `INTERACT_GADGET`.
///
/// Ids are 0 outside any group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GadgetInteracted {
    pub uid: Uid,
    pub gadget_id: GadgetId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub kind: InteractKind,
    /// The script entry's interact row.
    ///
    /// `None` without one.
    pub interact_id: Option<u32>,
}

impl Event for GadgetInteracted {}

/// An env animal event, to the catcher once the catch's items are granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvAnimalCaught {
    pub uid: Uid,
    /// The gadget id, or the monster id for a monster env animal.
    pub animal_id: u32,
    /// 0 outside any group, as is `config_id`.
    pub group_id: GroupId,
    pub config_id: ConfigId,
}

impl Event for EnvAnimalCaught {}

const STATE_ACTION: &str = "INTERACT_ACTION_STATE";
const PLAYER_LEVEL_COND: &str = "INTERACT_COND_PLAYER_LEVEL_GREATER_EQUAL_THAN";
const CHAIN_BUFF_ACTION: &str = "INTERACT_ACTION_SET_GADGET_CHAIN_BUFF";

/// Checks before any comp: unseen is `ENTITY_NOT_EXIST`, far `DISTANCE_LONG`.
pub fn reachable(
    world: &World,
    player: Entity,
    gadget_entity_id: EntityId,
) -> Result<Entity, Retcode> {
    let gadget =
        visible_gadget(world, player, gadget_entity_id).ok_or(Retcode::ENTITY_NOT_EXIST)?;
    within_reach(world, player, gadget)?;

    Ok(gadget)
}

/// Read-only.
///
/// The first failed check answers.
pub fn plan(
    world: &World,
    player: Entity,
    gadget_entity_id: EntityId,
    op: InteractOp,
) -> Result<InteractPlan, Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let gadget =
        visible_gadget(world, player, gadget_entity_id).ok_or(Retcode::ENTITY_NOT_EXIST)?;
    if world.get::<Monster>(gadget).is_some() {
        return env_animal::plan(world, player, uid, gadget, op);
    }

    let held = world
        .get::<Gadget>(gadget)
        .ok_or(Retcode::ENTITY_NOT_EXIST)?;
    if !world
        .get::<Interactable>(gadget)
        .is_some_and(|interact| interact.is_enabled())
    {
        return Err(Retcode::GADGET_NOT_INTERACTIVE);
    }

    if let Some(trifle) = world.get::<Trifle>(gadget) {
        return Ok(pick_up_plan(uid, gadget, held.gadget_id, op, trifle));
    }

    within_reach(world, player, gadget)?;
    let mut plan = InteractPlan {
        uid,
        gadget,
        gadget_id: held.gadget_id,
        kind: kind_of(world, gadget),
        op,
        cost: None,
        reward: InteractReward::None,
        effect: InteractEffect::None,
        chain_buff: None,
    };

    if let Some(chest) = world.get::<Chest>(gadget) {
        chest::check(world, uid, gadget, chest)?;
        // Start runs only the check; the drop is looked up on Finish.
        if op == InteractOp::Finish {
            let data = world.resource::<GameData>().0.clone();
            let level = chest::fallback_level(world, gadget, chest);
            plan.reward = chest::reward(chest, level, data.drops())?;
        }

        plan.effect = InteractEffect::OpenChest;
    } else if let Some(gather) = world.get::<Gather>(gadget) {
        gather::check(world, uid, gadget)?;
        plan.reward = InteractReward::Items { items: gather.items(), limit: ItemLimit::Gather };
        plan.effect = InteractEffect::Gather;
    } else if world.get::<EnvAnimal>(gadget).is_some() {
        if op == InteractOp::Finish {
            let data = world.resource::<GameData>().0.clone();
            plan.reward = crate::env_animal::gadget::reward(&data, held.gadget_id)?;
        }
        plan.effect = InteractEffect::Capture;
    } else if world.get::<QuestGadget>(gadget).is_some() {
        plan.effect = InteractEffect::QuestGadget;
    } else if world.get::<View>(gadget).is_some() {
        plan.effect = InteractEffect::View;
    } else if world.get::<EchoShell>(gadget).is_some() {
        echo_shell::check(world, uid)?;
    } else if world.get::<DeshretObelisk>(gadget).is_some() {
        deshret_obelisk::check(world, uid, gadget)?;
    } else if held.interact_id.is_none() {
        return Err(Retcode::GADGET_INTERACT_COND_NOT_MEET);
    }

    if let Some(interact_id) = held.interact_id {
        interact_row(world, player, interact_id, &mut plan)?;
    }

    // Start checks the row's cost too; the seam pays it only on Finish.
    if op == InteractOp::Start {
        plan.reward = InteractReward::None;
        plan.effect = InteractEffect::None;
        plan.chain_buff = None;
    }

    Ok(plan)
}

/// Plans a pick-up, where `INTERACT_TYPE_PICK_ITEM` skips the distance check.
///
/// A fake trifle grants nothing.
fn pick_up_plan(
    uid: Uid,
    gadget: Entity,
    gadget_id: GadgetId,
    op: InteractOp,
    trifle: &Trifle,
) -> InteractPlan {
    let finish = op == InteractOp::Finish;
    let reward = if finish && !trifle.fake {
        InteractReward::Items {
            items: vec![trifle.item],
            limit: ItemLimit::Trifle(trifle.item_limit),
        }
    } else {
        InteractReward::None
    };

    InteractPlan {
        uid,
        gadget,
        gadget_id,
        kind: InteractKind::PickItem,
        op,
        cost: None,
        reward,
        effect: if finish {
            InteractEffect::PickUp
        } else {
            InteractEffect::None
        },
        chain_buff: None,
    }
}

/// Refuses every kind but the player's level, which beats granting what one may deny.
fn cond_met(cond: &InteractCond, level: u32) -> bool {
    let needed = cond
        .param
        .first()
        .and_then(|level| level.parse::<u32>().ok());

    cond.cond_type == PLAYER_LEVEL_COND && needed.is_some_and(|needed| level >= needed)
}

/// Checks an interact row past the cost, which the seam checks.
fn interact_row(
    world: &World,
    player: Entity,
    interact_id: u32,
    plan: &mut InteractPlan,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .gadget()
        .interacts
        .get(interact_id)
        .ok_or(Retcode::FAIL)?;
    let in_coop = world.resource::<WorldState>().mode == WorldMode::Multi;
    if !row.is_mp_mode_interact && in_coop {
        return Err(Retcode::MP_IN_MP_MODE);
    }

    if !row.is_guest_interact && is_guest(world, plan.uid) {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    if !row.cond_list.iter().all(|cond| cond_met(cond, level)) {
        return Err(Retcode::GADGET_INTERACT_COND_NOT_MEET);
    }

    if !row.cost_items.is_empty() {
        let items = row.cost_items.clone();
        plan.cost = Some(InteractCost { items });
    }

    let state = row
        .action_list
        .iter()
        .find(|action| action.action_type == STATE_ACTION)
        .and_then(|action| u32::try_from(*action.param.first()?).ok());
    if let (Some(state), InteractEffect::None) = (state, &plan.effect) {
        plan.effect = InteractEffect::SetState(state);
    }

    let chain_buff = row
        .action_list
        .iter()
        .any(|action| action.action_type == CHAIN_BUFF_ACTION);
    let chain_id = data
        .gadget()
        .gadgets
        .get(plan.gadget_id)
        .map_or(0, |gadget| gadget.chain_id);
    if chain_buff && chain_id != 0 {
        plan.chain_buff = Some(chain_id);
    }

    Ok(())
}

/// Writes the effect and never fails.
///
/// The seam has already rolled and granted the reward.
pub fn apply(world: &mut World, plan: InteractPlan) -> InteractApplied {
    let gadget = plan.gadget;
    let applied = InteractApplied {
        drop_pos: world
            .get::<Transform>(gadget)
            .map_or(Vec3::ZERO, |transform| transform.pos),
        scene: world
            .get::<InScene>(gadget)
            .map_or(Entity::PLACEHOLDER, |in_scene| in_scene.scene),
    };

    let from = world.get::<FromGroup>(gadget).copied();
    let interact_id = world
        .get::<Gadget>(gadget)
        .and_then(|held| held.interact_id);
    let caught = caught(world, &plan, from);
    // Env animal comps hint the items before the death.
    if caught.is_some() {
        gather::hint_drop(world, gadget, plan.uid, plan.reward.items());
    }

    match plan.effect {
        InteractEffect::None => {}
        InteractEffect::SetState(state) => {
            if let Err(error) = set_state(world, gadget, state) {
                debug!("interact state on {gadget}: {error}");
            }
        }
        InteractEffect::OpenChest => chest::open(world, gadget, plan.uid),
        InteractEffect::Gather => gather::gather(world, gadget, plan.uid, plan.reward.items()),
        InteractEffect::Capture if plan.kind == InteractKind::GadgetEnvAnimal => {
            crate::env_animal::gadget::capture(world, gadget)
        }
        InteractEffect::Capture => env_animal::capture(world, gadget),
        InteractEffect::PickUp => {
            trifle::picked(world, gadget, plan.uid);
            trifle::pick_up(world, gadget);
        }
        InteractEffect::QuestGadget => {
            record_left(world, gadget);
            leave_dead(world, gadget);
        }
        InteractEffect::View => crate::interact::view::view(world, gadget, plan.uid),
        InteractEffect::EchoShell(shell_act) => echo_shell::act(world, gadget, plan.uid, shell_act),
    }

    if let Some(caught) = caught {
        emit(world, caught);
    }

    let env_animal = matches!(
        plan.kind,
        InteractKind::EnvAnimal | InteractKind::GadgetEnvAnimal
    );
    if plan.op == InteractOp::Finish && !env_animal {
        let interacted = GadgetInteracted {
            uid: plan.uid,
            gadget_id: plan.gadget_id,
            group_id: from.map_or(GroupId(0), |from| from.group_id),
            config_id: from.map_or(ConfigId(0), |from| from.config_id),
            kind: plan.kind,
            interact_id,
        };
        emit(world, interacted);
    }

    applied
}

/// Read before the capture, which despawns a monster env animal.
fn caught(world: &World, plan: &InteractPlan, from: Option<FromGroup>) -> Option<EnvAnimalCaught> {
    if plan.effect != InteractEffect::Capture {
        return None;
    }
    let animal_id = match plan.kind {
        InteractKind::GadgetEnvAnimal => plan.gadget_id.0,
        InteractKind::EnvAnimal => world.get::<Monster>(plan.gadget)?.monster_id.0,
        _ => return None,
    };

    Some(EnvAnimalCaught {
        uid: plan.uid,
        animal_id,
        group_id: from.map_or(GroupId(0), |from| from.group_id),
        config_id: from.map_or(ConfigId(0), |from| from.config_id),
    })
}

pub(crate) fn kind_of(world: &World, gadget: Entity) -> InteractKind {
    if world.get::<Chest>(gadget).is_some() {
        InteractKind::OpenChest
    } else if world.get::<Gather>(gadget).is_some() {
        InteractKind::Gather
    } else if world.get::<EnvAnimal>(gadget).is_some() {
        InteractKind::GadgetEnvAnimal
    } else if world.get::<QuestGadget>(gadget).is_some() {
        InteractKind::QuestGadget
    } else if world.get::<View>(gadget).is_some() {
        InteractKind::View
    } else if world.get::<EchoShell>(gadget).is_some() {
        InteractKind::EchoShell
    } else if world.get::<DeshretObelisk>(gadget).is_some() {
        InteractKind::DeshretObelisk
    } else {
        InteractKind::Consume
    }
}

pub(crate) fn is_guest(world: &World, uid: Uid) -> bool {
    uid != world.resource::<WorldOwner>().uid
}

#[cfg(test)]
mod tests {
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::gadget::consts::GadgetState;
    use crate::gadget::state::gadget_state;
    use crate::testing::{
        CHEST, GEAR, Harness, OWNER, PLAIN, QUEST_HARP, SAKURA_CHAIN, SHRINE_KEY, THUNDER_SEED,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn source() -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {PLAIN}, pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 2, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, interact_id = 1 }},\n\
               {{ config_id = 3, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, interact_id = 2 }},\n\
               {{ config_id = 4, gadget_id = {CHEST}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, chest_drop_id = 1000100 }},\n\
               {{ config_id = 5, gadget_id = {CHEST}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, is_enable_interact = false }},\n\
               {{ config_id = 6, gadget_id = {QUEST_HARP}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1 }},\n\
               {{ config_id = 7, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, interact_id = 3 }},\n\
               {{ config_id = 8, gadget_id = {THUNDER_SEED}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, interact_id = 4 }},\n\
               {{ config_id = 9, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, interact_id = 4 }},\n\
               {{ config_id = 10, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, interact_id = 5 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 }}, rand_weight = 100 }} }}\n"
        )
    }

    struct Fixture {
        harness: Harness,
        group: Entity,
        avatar: Entity,
    }

    fn fixture() -> Fixture {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");

        Fixture { harness, group, avatar }
    }

    impl Fixture {
        fn plan(&self, config: u32, op: InteractOp) -> Result<InteractPlan, Retcode> {
            let gadget = self.harness.gadget(self.group, config).unwrap();
            let player = self.harness.player(OWNER);

            plan(
                &self.harness.world,
                player,
                self.harness.entity_id(gadget),
                op,
            )
        }

        fn stand(&mut self, z: f32) {
            self.harness.walk(self.avatar, Vec3::new(150.0, 0.0, z));
        }
    }

    #[test]
    fn plan_refuses_a_disabled_gadget() {
        let fixture = fixture();
        let refused = fixture.plan(5, InteractOp::Finish).unwrap_err();
        assert_eq!(refused, Retcode::GADGET_NOT_INTERACTIVE);
    }

    #[test]
    fn plan_refuses_a_gadget_beyond_the_reject_distance() {
        let mut fixture = fixture();
        fixture.stand(200.5);
        assert_eq!(
            fixture.plan(4, InteractOp::Finish).unwrap_err(),
            Retcode::DISTANCE_LONG
        );
    }

    #[test]
    fn plan_accepts_a_gadget_at_the_reject_distance() {
        let mut fixture = fixture();
        fixture.stand(200.0);
        assert!(fixture.plan(4, InteractOp::Finish).is_ok());
    }

    #[test]
    fn plan_accepts_a_gadget_between_the_log_and_reject_distances() {
        let mut fixture = fixture();
        fixture.stand(170.0);
        assert!(fixture.plan(4, InteractOp::Finish).is_ok());
    }

    #[test]
    fn an_unseen_gadget_does_not_exist_for_the_player() {
        let mut fixture = fixture();
        fixture.stand(1900.0);
        assert_eq!(
            fixture.plan(4, InteractOp::Finish).unwrap_err(),
            Retcode::ENTITY_NOT_EXIST
        );
    }

    #[test]
    fn reachable_hands_back_a_near_gadget_and_refuses_a_far_or_unseen_one() {
        let mut fixture = fixture();
        let gadget = fixture.harness.gadget(fixture.group, 4).unwrap();
        let id = fixture.harness.entity_id(gadget);
        let player = fixture.harness.player(OWNER);
        let reach = |fixture: &Fixture| reachable(&fixture.harness.world, player, id);

        assert_eq!(reach(&fixture), Ok(gadget));
        fixture.stand(200.5);
        assert_eq!(reach(&fixture), Err(Retcode::DISTANCE_LONG));
        fixture.stand(1900.0);
        assert_eq!(reach(&fixture), Err(Retcode::ENTITY_NOT_EXIST));
    }

    #[test]
    fn a_start_op_plans_no_reward() {
        let fixture = fixture();
        let planned = fixture.plan(4, InteractOp::Start).unwrap();
        assert_eq!(planned.effect, InteractEffect::None);
        assert_eq!(planned.reward, InteractReward::None);
        assert_eq!(planned.kind, InteractKind::OpenChest);
    }

    #[test]
    fn an_unbuilt_interact_condition_refuses_the_interaction() {
        let fixture = fixture();
        let refused = fixture.plan(3, InteractOp::Finish).unwrap_err();
        assert_eq!(refused, Retcode::GADGET_INTERACT_COND_NOT_MEET);
    }

    #[test]
    fn a_player_level_condition_opens_at_its_level() {
        let mut fixture = fixture();
        let player = fixture.harness.player(OWNER);
        let mut effect_at = |level| {
            fixture
                .harness
                .world
                .entity_mut(player)
                .insert(PlayerLevel(level));

            fixture.plan(10, InteractOp::Finish).map(|plan| plan.effect)
        };

        assert_eq!(effect_at(44), Err(Retcode::GADGET_INTERACT_COND_NOT_MEET));
        let opened = Ok(InteractEffect::SetState(GadgetState::GEAR_START));
        assert_eq!(effect_at(45), opened);
    }

    #[test]
    fn a_gadget_without_an_interaction_refuses_it() {
        let fixture = fixture();
        let refused = fixture.plan(1, InteractOp::Finish).unwrap_err();
        assert_eq!(refused, Retcode::GADGET_INTERACT_COND_NOT_MEET);
    }

    #[test]
    fn an_interact_row_state_action_sets_the_state() {
        let mut fixture = fixture();
        let planned = fixture.plan(2, InteractOp::Finish).unwrap();
        assert_eq!(
            planned.effect,
            InteractEffect::SetState(GadgetState::GEAR_START)
        );
        assert_eq!(planned.kind, InteractKind::Consume);
        let gear = planned.gadget;
        let applied = apply(&mut fixture.harness.world, planned);
        fixture.harness.settle();
        assert_eq!(
            gadget_state(&fixture.harness.world, gear),
            Some(GadgetState::GEAR_START)
        );
        assert_eq!(applied.drop_pos, AT);
        let interacted = fixture.harness.events::<GadgetInteracted>();
        assert_eq!(interacted.len(), 1);
        assert_eq!(interacted[0].config_id, ConfigId(2));
        assert_eq!(interacted[0].interact_id, Some(1));
    }

    #[test]
    fn a_chain_buff_row_sets_its_state_and_names_the_gadgets_chain_on_finish() {
        let fixture = fixture();
        let started = fixture.plan(8, InteractOp::Start).unwrap();
        let used = fixture.plan(8, InteractOp::Finish).unwrap();
        let chainless = fixture.plan(9, InteractOp::Finish).unwrap();

        assert_eq!(started.chain_buff, None);
        assert_eq!(used.gadget_id, THUNDER_SEED);
        assert_eq!(used.chain_buff, Some(SAKURA_CHAIN));
        assert_eq!(
            used.effect,
            InteractEffect::SetState(GadgetState::GEAR_START)
        );
        assert_eq!(chainless.chain_buff, None);
        assert_eq!(
            chainless.effect,
            InteractEffect::SetState(GadgetState::GEAR_START)
        );
    }

    #[test]
    fn an_interact_row_gadget_answers_start_as_consume() {
        let fixture = fixture();
        let started = fixture.plan(2, InteractOp::Start).unwrap();
        assert_eq!(started.kind.code(), InteractType::CONSUME);
        assert_eq!(started.effect, InteractEffect::None);
    }

    #[test]
    fn a_start_op_keeps_the_interact_rows_cost_for_its_check() {
        let fixture = fixture();
        let started = fixture.plan(7, InteractOp::Start).unwrap();
        let opened = fixture.plan(7, InteractOp::Finish).unwrap();
        let key = Some(InteractCost { items: vec![SHRINE_KEY] });
        assert_eq!(started.cost, key);
        assert_eq!(started.effect, InteractEffect::None);
        assert_eq!(opened.cost, key);
        assert_eq!(
            opened.effect,
            InteractEffect::SetState(GadgetState::GEAR_START)
        );
    }

    #[test]
    fn a_quest_gadget_dies_when_used_and_reports_its_interaction() {
        let mut fixture = fixture();
        let started = fixture.plan(6, InteractOp::Start).unwrap();
        let used = fixture.plan(6, InteractOp::Finish).unwrap();
        assert_eq!(started.effect, InteractEffect::None);
        assert_eq!(used.kind, InteractKind::QuestGadget);
        assert_eq!(used.kind.code(), InteractType::QUEST_GADGET);

        apply(&mut fixture.harness.world, used);
        fixture.harness.settle();

        assert!(fixture.harness.gadget(fixture.group, 6).is_none());
        let interacted = fixture.harness.events::<GadgetInteracted>();
        assert_eq!(interacted.len(), 1);
        assert_eq!(interacted[0].gadget_id, QUEST_HARP);
        assert_eq!(interacted[0].kind, InteractKind::QuestGadget);
        assert_eq!(interacted[0].interact_id, None);
    }

    #[test]
    fn a_reject_is_folded_into_the_players_log_record() {
        let mut fixture = fixture();
        fixture.stand(260.0);
        let chest = fixture.harness.gadget(fixture.group, 4).unwrap();
        let id = fixture.harness.world.get::<InScene>(chest).unwrap().id;
        let player = fixture.harness.player(OWNER);
        record_distance(&mut fixture.harness.world, player, id);
        record_distance(&mut fixture.harness.world, player, id);
        let mut record = fixture
            .harness
            .world
            .get_mut::<InteractLogRecord>(player)
            .unwrap();
        let [reject, beyond] = record.take_all();
        assert_eq!(
            reject.map(|log| log.count),
            Some(1),
            "the first flushed, the second held"
        );
        assert!(beyond.is_none());
    }
}
