//! What a player may build from True Ice, and what of theirs stands.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_player_core::basic::cond::{self, CondKey, CondKind};
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props::is_open;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::UsedUnlocks;
use open_shen_player_core::team::team_product_avatars;
use open_shen_player_quest::event::QuestStateChanged;
use open_shen_player_quest::state::QuestState;
use open_shen_proto::game::{
    GetIceCreatureAllInfoReq, IceCreatureAllInfoNotify, IceCreatureAutoReplaceType,
    IceCreatureSelectInfo, IceCreatureSelectReq, IceCreatureUnlockNotify,
};
use open_shen_resources::{IceCreatureRow, IceCreatureTables, ItemUseOp, MaterialRow};
use open_shen_types::{DungeonId, GadgetId, Guid, Retcode, SceneId, UnixMillis, Vec3};
use tracing::debug;

use super::{IceMaterial, IceMaterialChanged, material};
use crate::send_to;

/// `OPEN_STATE_ICE_CREATURE`, set as main 7011 hands out the Eye of Graeae's sight.
const OPEN_STATE: OpenStateId = OpenStateId(7008);

/// On the player: what stands, and the look they build of each creature.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct IceCreatures {
    pub built: Vec<BuiltCreature>,
    /// By creature id.
    pub picks: BTreeMap<u32, Pick>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuiltCreature {
    pub guid: Guid,
    pub gadget: GadgetId,
    pub scene: SceneId,
    /// Level 1, 0 in a dungeon.
    pub area: u32,
    pub map_layer: u32,
    pub pos: Vec3,
    pub rot: Vec3,
    pub built_at: UnixMillis,
    /// Is it still there after its builder left the scene?
    pub is_persistent: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    pub gadget: GadgetId,
    pub auto_replace: IceCreatureAutoReplaceType,
}

/// On the player, runtime only: the look they copied off a creature nearby.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Blueprint {
    pub gadget: GadgetId,
    /// Where the copied creature stands.
    pub scene: SceneId,
    pub pos: Vec3,
}

/// Where a creature goes up, which decides how many fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildSite {
    pub scene: SceneId,
    /// Level 1, 0 in a dungeon.
    pub area: u32,
    pub dungeon: Option<DungeonId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuildOrder {
    pub gadget: GadgetId,
    pub site: BuildSite,
    /// The player's own creatures that make room.
    pub replaced: Vec<Guid>,
    pub energy_held: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildCost {
    pub material: u32,
    pub energy: u32,
}

/// The cost of a build the game allows.
pub fn check_build(
    world: &World,
    player: Entity,
    order: &BuildOrder,
) -> Result<BuildCost, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.gadget().ice_creatures;
    if !is_open(world, player, OPEN_STATE) {
        return Err(Retcode::ICE_CREATURE_NOT_OPEN);
    }
    if !tables.allows_scene(order.site.scene) {
        return Err(Retcode::ICE_CREATURE_SCENE_NOT_LEGAL);
    }

    let copied = world.get::<Blueprint>(player).map(|copied| copied.gadget);
    let is_known = copied == Some(order.gadget) || is_unlocked(world, player, order.gadget);
    let row = tables
        .creature_of(order.gadget)
        .filter(|_| is_known)
        .ok_or(Retcode::ICE_CREATURE_GADGET_NOT_UNLOCKED)?;

    let built = built_by(world, player);
    let is_own = |guid: &Guid| built.iter().any(|creature| creature.guid == *guid);
    if !order.replaced.iter().all(is_own) {
        return Err(Retcode::ICE_CREATURE_REPLACE_MISMATCH);
    }

    let limit =
        limit_at(tables, order.site, row.id).ok_or(Retcode::ICE_CREATURE_SCENE_NOT_LEGAL)?;
    let standing = built
        .iter()
        .filter(|creature| !order.replaced.contains(&creature.guid))
        .filter(|creature| creature.scene == order.site.scene && creature.area == order.site.area)
        .filter(|creature| row.gadget_id_list.contains(&creature.gadget))
        .count();
    if standing >= limit as usize {
        return Err(Retcode::ICE_CREATURE_AREA_BUILD_LIMIT_EXCEEDED);
    }

    let cost = BuildCost {
        material: row.material,
        energy: energy_cost(world, player, tables, row),
    };
    if material(world, player) < cost.material {
        return Err(Retcode::ICE_CREATURE_MATERIAL_NOT_ENOUGH);
    }
    if order.energy_held < cost.energy as f32 {
        return Err(Retcode::SNEZHNAYA_ENERGY_NOT_ENOUGH);
    }

    Ok(cost)
}

fn limit_at(tables: &IceCreatureTables, site: BuildSite, creature: u32) -> Option<u32> {
    match site.dungeon {
        Some(dungeon) => tables.dungeon_limit(dungeon, creature),
        None => tables.area_limit(site.area, creature),
    }
}

/// Mitya on the team builds the heat source for no energy.
fn energy_cost(
    world: &World,
    player: Entity,
    tables: &IceCreatureTables,
    row: &IceCreatureRow,
) -> u32 {
    let team = team_product_avatars(world, player);
    let on_team = |avatar_id| {
        team.iter()
            .filter_map(|avatar| world.get::<Avatar>(*avatar))
            .any(|avatar| avatar.avatar_id == avatar_id)
    };
    let mut free = tables.free_energy.iter();
    if free.any(|free| free.creature_id == row.id && on_team(free.avatar_id)) {
        return 0;
    }

    row.energy
}

/// Takes the material, which `check_build` made sure is there.
pub fn take_material(world: &mut World, player: Entity, amount: u32) {
    if amount == 0 {
        return;
    }

    let held = material(world, player).saturating_sub(amount);
    world.entity_mut(player).insert(IceMaterial(held));
    emit(world, IceMaterialChanged { player, held });
}

pub fn built_by(world: &World, player: Entity) -> &[BuiltCreature] {
    world
        .get::<IceCreatures>(player)
        .map_or(&[], |creatures| &creatures.built)
}

pub fn add_built(world: &mut World, player: Entity, creature: BuiltCreature) {
    let mut entity = world.entity_mut(player);
    let mut creatures = entity.entry::<IceCreatures>().or_default().into_mut();
    creatures.built.push(creature);
}

/// `None` when it was gone already.
pub fn remove_built(world: &mut World, player: Entity, guid: Guid) -> Option<BuiltCreature> {
    let mut creatures = world.get_mut::<IceCreatures>(player)?;
    let index = creatures
        .built
        .iter()
        .position(|creature| creature.guid == guid)?;

    Some(creatures.built.remove(index))
}

/// Default looks, looks an item unlocked and looks a finished quest step unlocked.
pub fn is_unlocked(world: &World, player: Entity, gadget: GadgetId) -> bool {
    let data = &world.resource::<GameData>().0;
    let tables = &data.gadget().ice_creatures;
    let by_default = tables
        .gadgets
        .get(gadget)
        .is_some_and(|row| row.is_default_unlocked);
    if by_default {
        return true;
    }

    let by_quest = tables.unlocks.get(gadget).is_some_and(|unlock| {
        let key = CondKey {
            kind: CondKind::QuestFinished,
            params: [unlock.quest_id.0, 0],
        };
        cond::eval(world, player, key)
    });
    if by_quest {
        return true;
    }

    let Some(used) = world.get::<UsedUnlocks>(player) else {
        return false;
    };
    let mut items = data.item().materials.iter();
    items.any(|item| unlocked_by(item).any(|unlocked| unlocked == gadget) && used.contains(item.id))
}

/// The gadgets an item unlocks as it is gained.
fn unlocked_by(item: &MaterialRow) -> impl Iterator<Item = GadgetId> + '_ {
    item.item_use
        .iter()
        .filter(|item_use| item_use.use_op == ItemUseOp::UnlockIceCreatureGadget)
        .filter_map(|item_use| item_use.use_param.first()?.parse().ok())
        .map(GadgetId)
}

pub fn notify_all(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let gadgets = data.gadget().ice_creatures.gadgets.iter();
    let unlocked = gadgets
        .map(|row| row.gadget_id)
        .filter(|gadget| is_unlocked(world, player, *gadget))
        .map(|gadget| gadget.0)
        .collect();
    let picks = world
        .get::<IceCreatures>(player)
        .map(|creatures| creatures.picks.clone())
        .unwrap_or_default();
    let notify = IceCreatureAllInfoNotify {
        unlock_gadget_id_list: unlocked,
        select_info_list: picks
            .into_iter()
            .map(|(creature_id, pick)| IceCreatureSelectInfo {
                creature_id,
                auto_replace_type: pick.auto_replace,
                select_gadget_id: pick.gadget.0,
                ..IceCreatureSelectInfo::default()
            })
            .collect(),
        ..IceCreatureAllInfoNotify::default()
    };

    send_to(world, player, notify);
}

pub(crate) fn on_get_all(world: &mut World, ctx: &HandlerCtx, _: GetIceCreatureAllInfoReq) {
    notify_all(world, ctx.player);
}

/// The look and the auto replace choice of one creature.
pub(crate) fn on_select(world: &mut World, ctx: &HandlerCtx, req: IceCreatureSelectReq) {
    let data = world.resource::<GameData>().0.clone();
    let gadget = GadgetId(req.select_gadget_id);
    let row = data.gadget().ice_creatures.creatures.get(req.creature_id);
    let is_look = row.is_some_and(|row| row.gadget_id_list.contains(&gadget));
    if !is_look || !is_unlocked(world, ctx.player, gadget) {
        return debug!("{}: {gadget:?} is no look of theirs, not picked", ctx.uid);
    }

    let pick = Pick { gadget, auto_replace: req.auto_replace_type };
    let mut entity = world.entity_mut(ctx.player);
    let mut creatures = entity.entry::<IceCreatures>().or_default().into_mut();
    creatures.picks.insert(req.creature_id, pick);
}

pub(crate) fn on_quest_state_changed(world: &mut World, event: &QuestStateChanged) {
    if event.state != QuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let unlocks = data.gadget().ice_creatures.unlocks.iter();
    let unlocked: Vec<GadgetId> = unlocks
        .filter(|unlock| unlock.quest_id == event.quest_id)
        .map(|unlock| unlock.id)
        .collect();
    notify_unlocked(world, player, &unlocked);
}

pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemUsed { item, .. } = event.kind else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };

    let unlocked: Vec<GadgetId> = unlocked_by(row).collect();
    notify_unlocked(world, event.player, &unlocked);
}

fn notify_unlocked(world: &mut World, player: Entity, gadgets: &[GadgetId]) {
    if gadgets.is_empty() {
        return;
    }

    let notify = IceCreatureUnlockNotify {
        unlock_gadget_id_list: gadgets.iter().map(|gadget| gadget.0).collect(),
        ..IceCreatureUnlockNotify::default()
    };
    send_to(world, player, notify);
    // Fab-Vision's wheel misses the new gadget until it gets the whole list.
    notify_all(world, player);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{self, ActionReason};
    use open_shen_proto::Packet;
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::{ItemCount, Uid};

    use super::*;
    use crate::ice_creature::add_material;
    use crate::testing::{
        HEAT_QUEST, Harness, ICE_AREA, ICE_CUBE, ICE_CUBE_LOOK, ICE_HEAT, ICE_LOOK_ITEM,
    };

    const SITE: BuildSite = BuildSite { scene: SceneId(3), area: ICE_AREA, dungeon: None };

    fn order(gadget: GadgetId) -> BuildOrder {
        BuildOrder {
            gadget,
            site: SITE,
            replaced: Vec::new(),
            energy_held: 250.0,
        }
    }

    fn cube(seq: u32) -> BuiltCreature {
        BuiltCreature {
            guid: Guid(seq.into()),
            gadget: ICE_CUBE,
            scene: SITE.scene,
            area: SITE.area,
            map_layer: 0,
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Vec3::default(),
            built_at: UnixMillis(5_000),
            is_persistent: true,
        }
    }

    fn check(harness: &Harness, order: &BuildOrder) -> Result<BuildCost, Retcode> {
        check_build(&harness.world, harness.player, order)
    }

    /// A player with the material limit in hand.
    fn supplied() -> Harness {
        let mut harness = Harness::new();
        let player = harness.player;
        add_material(&mut harness.world, player, 400);

        harness
    }

    #[test]
    fn a_build_costs_its_material_and_its_energy() {
        let harness = supplied();

        let cost = check(&harness, &order(ICE_CUBE));

        assert_eq!(cost, Ok(BuildCost { material: 20, energy: 25 }));
    }

    #[test]
    fn a_build_short_of_material_or_energy_is_refused() {
        let drained = BuildOrder { energy_held: 24.0, ..order(ICE_CUBE) };

        let no_material = check(&Harness::new(), &order(ICE_CUBE));
        let no_energy = check(&supplied(), &drained);

        assert_eq!(no_material, Err(Retcode::ICE_CREATURE_MATERIAL_NOT_ENOUGH));
        assert_eq!(no_energy, Err(Retcode::SNEZHNAYA_ENERGY_NOT_ENOUGH));
    }

    #[test]
    fn a_full_area_takes_another_only_where_one_gives_way() {
        let mut harness = supplied();
        let player = harness.player;
        add_built(&mut harness.world, player, cube(1));
        add_built(&mut harness.world, player, cube(2));
        let replacing = |guid| BuildOrder { replaced: vec![Guid(guid)], ..order(ICE_CUBE) };

        let full = check(&harness, &order(ICE_CUBE));
        let replaced = check(&harness, &replacing(1));
        let foreign = check(&harness, &replacing(9));

        assert_eq!(full, Err(Retcode::ICE_CREATURE_AREA_BUILD_LIMIT_EXCEEDED));
        assert!(replaced.is_ok());
        assert_eq!(foreign, Err(Retcode::ICE_CREATURE_REPLACE_MISMATCH));
    }

    #[test]
    fn a_look_builds_once_its_quest_step_its_item_or_a_blueprint_gives_it() {
        let mut harness = supplied();
        let locked = Err(Retcode::ICE_CREATURE_GADGET_NOT_UNLOCKED);
        assert_eq!(check(&harness, &order(ICE_HEAT)), locked);
        assert_eq!(check(&harness, &order(ICE_CUBE_LOOK)), locked);

        let blueprint = Blueprint {
            gadget: ICE_HEAT,
            scene: SITE.scene,
            pos: Vec3::default(),
        };
        let player = harness.player;
        harness.world.entity_mut(player).insert(blueprint);
        assert!(check(&harness, &order(ICE_HEAT)).is_ok());
        harness.world.entity_mut(player).remove::<Blueprint>();
        assert_eq!(check(&harness, &order(ICE_HEAT)), locked);

        harness.finish_parent_quest(HEAT_QUEST.0);
        let look = ItemCount { item: ICE_LOOK_ITEM, count: 1 };
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, player, &[look], reason);
        harness.settle();

        assert!(check(&harness, &order(ICE_HEAT)).is_ok());
        assert!(check(&harness, &order(ICE_CUBE_LOOK)).is_ok());
        let sent = harness.sent();
        let told: Vec<_> = sent
            .iter()
            .filter_map(|packet| match packet {
                Packet::IceCreatureUnlockNotify(notify) => Some(&notify.unlock_gadget_id_list),
                _ => None,
            })
            .collect();
        assert_eq!(told, [&[ICE_CUBE_LOOK.0]]);

        let wheel = sent.iter().rev().find_map(|packet| match packet {
            Packet::IceCreatureAllInfoNotify(notify) => Some(&notify.unlock_gadget_id_list),
            _ => None,
        });
        assert!(wheel.is_some_and(|gadgets| gadgets.contains(&ICE_CUBE_LOOK.0)));
    }

    #[test]
    fn the_save_keeps_persistent_creatures_and_picks() {
        let mut harness = Harness::new();
        let guest = harness.add_guest(Uid(2));
        let passing = BuiltCreature { is_persistent: false, ..cube(2) };
        let pick = Pick {
            gadget: ICE_CUBE_LOOK,
            auto_replace: IceCreatureAutoReplaceType::AUTO_REPLACE,
        };
        let creatures = IceCreatures {
            built: vec![cube(1), passing],
            picks: [(2, pick)].into(),
        };
        harness.world.entity_mut(guest).insert(creatures);
        let save = harness
            .registry
            .extract_player(&mut harness.world, Uid(2))
            .unwrap();

        let loaded = harness
            .registry
            .restore_player(&mut harness.world, Uid(2), &save, WorldRole::Guest)
            .unwrap();

        let kept = IceCreatures { built: vec![cube(1)], picks: [(2, pick)].into() };
        assert_eq!(harness.world.get::<IceCreatures>(loaded), Some(&kept));
    }
}
