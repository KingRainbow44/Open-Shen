//! Lower Difficulty: what a player lowered stays lowered, and its fights read it from there.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    DungeonLowerDifficultyReq, DungeonLowerDifficultyRsp, GetDungeonDifficultyTypeReq,
    GetDungeonDifficultyTypeRsp, PlayerEnterSceneNotify,
};
use open_shen_protobuf::Message;
use open_shen_types::{DungeonId, EntityCategory, Retcode, Uid};
use open_shen_world_ability::{dynamic_value, key_hash, set_server_global_value};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::entities::team_entity;
use tracing::debug;

use crate::instance::{DungeonScene, dungeon_of};
use crate::proto::LoweredDungeonsBin;

/// Read by the bosses' own abilities, on themselves or on the team.
const DIFFICULTY_VALUE: &str = "SGV_DungeonDifficulty";
/// `DUNGEON_DIFFICULTY_TYPE_REDUCE_1`, 0 for a dungeon as it is.
const REDUCED: u32 = 1;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct LoweredDungeons(BTreeSet<DungeonId>);

pub(crate) const LOWERED_ENTRY: PersistEntry = PersistEntry {
    tag: "world-dungeon/lowered",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<LoweredDungeons>,
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let lowered = cx.root().get::<LoweredDungeons>();
    let ids = lowered.map(|lowered| lowered.0.iter().map(|id| id.0).collect());
    let bin = LoweredDungeonsBin {
        dungeon_ids: ids.unwrap_or_default(),
        ..Default::default()
    };
    bin.encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = LoweredDungeonsBin::decode(bytes)?;
    let lowered = LoweredDungeons(bin.dungeon_ids.into_iter().map(DungeonId).collect());
    let root = cx.root();
    cx.world().entity_mut(root).insert(lowered);

    Ok(())
}

fn type_for(world: &World, player: Entity, dungeon: DungeonId) -> u32 {
    let lowered = world.get::<LoweredDungeons>(player);
    let is_lowered = lowered.is_some_and(|lowered| lowered.0.contains(&dungeon));

    if is_lowered { REDUCED } else { 0 }
}

/// The run goes by its creator, whoever joined it.
fn type_of(world: &World, scene: Entity) -> u32 {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return 0;
    };
    let creator = world.resource::<PlayerIndex>().get(instance.creator);

    creator.map_or(0, |creator| type_for(world, creator, instance.def.id))
}

/// The fight's entry dialog asks before it shows its difficulty button.
pub(crate) fn on_get(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetDungeonDifficultyTypeReq,
) -> GetDungeonDifficultyTypeRsp {
    GetDungeonDifficultyTypeRsp {
        retcode: Retcode::SUCC.0,
        dungeon_id: req.dungeon_id,
        dungeon_difficulty_type: type_for(world, ctx.player, DungeonId(req.dungeon_id)),
        ..Default::default()
    }
}

/// The client leaves the dungeon by itself afterwards, so we only remember the choice.
pub(crate) fn on_lower(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonLowerDifficultyReq,
) -> DungeonLowerDifficultyRsp {
    let dungeon = DungeonId(req.dungeon_id);
    let lowered = lower(world, ctx.player, dungeon);
    if let Err(retcode) = lowered {
        debug!("{}: {dungeon} can't be lowered: {retcode}", ctx.uid);
    }

    DungeonLowerDifficultyRsp {
        retcode: lowered.err().unwrap_or(Retcode::SUCC).0,
        dungeon_id: req.dungeon_id,
        dungeon_difficulty_type: type_for(world, ctx.player, dungeon),
        ..Default::default()
    }
}

fn lower(world: &mut World, player: Entity, dungeon: DungeonId) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().dungeons.get(dungeon);
    let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if !row.can_be_lowered() {
        return Err(Retcode::FEATURE_CLOSED);
    }

    let mut entity = world.entity_mut(player);
    let mut lowered = entity.entry::<LoweredDungeons>().or_default().into_mut();
    lowered.0.insert(dungeon);

    // A fight whose entry dialog lowers it goes on, so its team and the foes in sight hear it now.
    on_joined(world, player);
    if let Some(scene) = dungeon_of(world, player) {
        for foe in foes_in_sight(world, scene) {
            mark(world, foe, scene);
        }
    }

    Ok(())
}

/// The foes some client was shown; the others get the value as they come into view.
fn foes_in_sight(world: &mut World, scene: Entity) -> Vec<Entity> {
    let mut placed = world.query::<(Entity, &InScene)>();
    let mut foes: Vec<Entity> = placed
        .iter(world)
        .filter(|(_, at)| at.scene == scene && at.id.category() == Some(EntityCategory::Monster))
        .map(|(foe, _)| foe)
        .collect();
    foes.retain(|foe| !viewers_of(world, *foe).is_empty());

    foes
}

pub(crate) fn on_enter_notify(world: &World, scene: Entity, notify: &mut PlayerEnterSceneNotify) {
    notify.dungeon_difficulty_type = type_of(world, scene);
}

/// The team's value, once its entity stands in the dungeon.
pub(crate) fn on_joined(world: &mut World, player: Entity) {
    let Some(scene) = dungeon_of(world, player) else {
        return;
    };
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);

    if let Some(team) = uid.and_then(|uid| team_entity(world, uid, scene)) {
        mark(world, team, scene);
    }
}

/// Each monster's value right after a client was shown it.
pub(crate) fn on_in_view(world: &mut World, _: Uid, entities: &[Entity]) {
    for &entity in entities {
        let Some(at) = world.get::<InScene>(entity).copied() else {
            continue;
        };
        if at.id.category() == Some(EntityCategory::Monster) {
            mark(world, entity, at.scene);
        }
    }
}

fn mark(world: &mut World, entity: Entity, scene: Entity) {
    let difficulty = type_of(world, scene) as f32;
    let held = dynamic_value(world, entity, key_hash(DIFFICULTY_VALUE)).unwrap_or(0.0);
    if held.to_bits() != difficulty.to_bits() {
        set_server_global_value(world, entity, DIFFICULTY_VALUE, difficulty);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::persist::WorldRole;

    use super::*;
    use crate::enter::{QuitReason, quit};
    use crate::testing::*;

    fn lower(harness: &mut Harness, dungeon: DungeonId) -> DungeonLowerDifficultyRsp {
        let req = DungeonLowerDifficultyReq { dungeon_id: dungeon.0, ..Default::default() };

        harness.request(OWNER, req)
    }

    fn asked(harness: &mut Harness, dungeon: DungeonId) -> u32 {
        let req = GetDungeonDifficultyTypeReq { dungeon_id: dungeon.0, ..Default::default() };
        let rsp: GetDungeonDifficultyTypeRsp = harness.request(OWNER, req);

        rsp.dungeon_difficulty_type
    }

    fn entry_type(harness: &mut Harness) -> Option<u32> {
        let notifies = harness.sent::<PlayerEnterSceneNotify>();

        notifies
            .last()
            .map(|(_, notify)| notify.dungeon_difficulty_type)
    }

    fn team_value(harness: &Harness, scene: Entity) -> Option<f32> {
        let team = team_entity(&harness.world, OWNER, scene).unwrap();

        dynamic_value(&harness.world, team, key_hash(DIFFICULTY_VALUE))
    }

    fn monster_value(harness: &mut Harness, scene: Entity) -> Option<f32> {
        harness.group(scene, MONSTER_GROUP_ID);

        seen_monster_value(harness, scene)
    }

    fn seen_monster_value(harness: &mut Harness, scene: Entity) -> Option<f32> {
        let mut monsters = harness.world.query::<(Entity, &InScene)>();
        let monster = monsters
            .iter(&harness.world)
            .find(|(_, at)| at.scene == scene && at.id.category() == Some(EntityCategory::Monster))
            .map(|(monster, _)| monster)
            .unwrap();

        dynamic_value(&harness.world, monster, key_hash(DIFFICULTY_VALUE))
    }

    #[test]
    fn a_lowered_dungeon_stays_lowered_and_tells_its_fight() {
        let mut harness = Harness::new();
        let before = asked(&mut harness, LOWERABLE);

        let rsp = lower(&mut harness, LOWERABLE);
        let scene = harness.enter(OWNER, LOWERABLE);

        assert_eq!(
            (rsp.retcode, rsp.dungeon_difficulty_type),
            (Retcode::SUCC.0, REDUCED)
        );
        assert_eq!((before, asked(&mut harness, LOWERABLE)), (0, REDUCED));
        assert_eq!(entry_type(&mut harness), Some(REDUCED));
        assert_eq!(team_value(&harness, scene), Some(1.0));
    }

    #[test]
    fn a_monster_of_a_lowered_dungeon_holds_the_value_once_seen() {
        let mut harness = Harness::new();
        lower(&mut harness, LOWERABLE);
        let scene = harness.enter(OWNER, LOWERABLE);

        assert_eq!(monster_value(&mut harness, scene), Some(1.0));
    }

    #[test]
    fn a_fight_lowered_as_it_goes_weakens_the_foes_in_sight() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, LOWERABLE);
        assert_eq!(monster_value(&mut harness, scene), None);

        lower(&mut harness, LOWERABLE);

        assert_eq!(team_value(&harness, scene), Some(1.0));
        assert_eq!(seen_monster_value(&mut harness, scene), Some(1.0));
    }

    #[test]
    fn a_dungeon_lowered_after_a_defeat_weakens_the_next_try() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, LOWERABLE);
        assert_eq!(monster_value(&mut harness, scene), None);

        lower(&mut harness, LOWERABLE);
        let player = harness.player(OWNER);
        quit(&mut harness.world, player, QuitReason::Client).unwrap();
        harness.arrive(OWNER);
        let retry = harness.enter(OWNER, LOWERABLE);

        assert_eq!(monster_value(&mut harness, retry), Some(1.0));
    }

    #[test]
    fn a_dungeon_without_the_offer_is_refused_and_enters_as_it_is() {
        let mut harness = Harness::new();

        let rsp = lower(&mut harness, FIGHT);
        let scene = harness.enter(OWNER, FIGHT);

        assert_eq!(
            (rsp.retcode, rsp.dungeon_difficulty_type),
            (Retcode::FEATURE_CLOSED.0, 0)
        );
        assert_eq!(entry_type(&mut harness), Some(0));
        assert_eq!(team_value(&harness, scene), None);
    }

    #[test]
    fn a_lowered_dungeon_survives_a_save() {
        let mut harness = Harness::new();
        lower(&mut harness, LOWERABLE);

        let mut envelope = harness.snapshot(OWNER);
        envelope
            .components
            .retain(|tag, _| tag == LOWERED_ENTRY.tag);
        harness.restore_saved(GUEST, &envelope, WorldRole::Owner);

        let guest = harness.player(GUEST);
        assert_eq!(type_for(&harness.world, guest, LOWERABLE), REDUCED);
    }
}
