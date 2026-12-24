//! Animal gifts with a cooldown and a daily limit: the wolverine's dig and the reindeer's warmth.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{RefreshCycleData, RefreshCycleDataNotify};
use open_shen_protobuf::Message;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::{TimeZone, Uid};
use open_shen_world_ability::{ExecCtx, ExecError};
use open_shen_world_group::load::RefreshZone;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::events::SceneInitFinished;
use open_shen_world_scene::team::current_avatar;
use tracing::debug;

use crate::loot::subfield::drop_subfield;
use crate::proto::{CycleUseBin, RefreshCyclesCompBin};

/// How far the animal may be from the player it serves. A wolverine digs a few metres off.
const ANIMAL_RANGE_M: f32 = 50.0;

pub const REFRESH_CYCLES: PersistEntry = PersistEntry {
    tag: "world-gadget/refresh-cycles",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<RefreshCycles>,
    save,
    load,
};

/// What the player used of each cycle since it last refreshed, by cycle id.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct RefreshCycles(BTreeMap<u32, CycleUse>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CycleUse {
    count: u32,
    last_secs: u32,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
enum CycleRefused {
    #[error("no refresh cycle {0}")]
    NoRow(u32),
    #[error("still cooling down")]
    Cooldown,
    #[error("used up until the next refresh")]
    UsedUp,
}

/// Counts one use for the sender, then drops the subfield from the target if one is named.
pub(crate) fn refresh_cycle_drop_action(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::CycleSubfield(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let sender = ctx
        .sender
        .and_then(|uid| Some((uid, world.resource::<PlayerIndex>().get(uid)?)));
    let Some((uid, player)) = sender else {
        return Ok(());
    };

    if !near(world, player, ctx.caster) {
        debug!("{uid}: refresh cycle {} from out of reach", params.cycle_id);
        return Ok(());
    }

    let used = use_cycle(world, player, params.cycle_id);
    // The client counts by our list alone, so a refused one gets it too.
    send_cycles(world, uid, player);
    if let Err(refused) = used {
        debug!("{uid}: refresh cycle {}: {refused}", params.cycle_id);
        return Ok(());
    }

    if params.subfield_name.is_empty() {
        return Ok(());
    }

    if let Err(error) = drop_subfield(world, ctx.target, &params.subfield_name) {
        debug!("RefreshCycleDropSubfield on {}: {error}", ctx.target);
    }

    Ok(())
}

pub(crate) fn on_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let player = world.resource::<PlayerIndex>().get(event.uid);
    if let Some(player) = player.filter(|player| world.get::<RefreshCycles>(*player).is_some()) {
        send_cycles(world, event.uid, player);
    }
}

fn near(world: &World, player: Entity, animal: Entity) -> bool {
    let pos = |entity| Some(world.get::<Transform>(entity)?.pos);
    let avatar = current_avatar(world, player).and_then(pos);

    avatar
        .zip(pos(animal))
        .is_some_and(|(avatar, animal)| avatar.distance(animal) <= ANIMAL_RANGE_M)
}

fn use_cycle(world: &mut World, player: Entity, cycle_id: u32) -> Result<(), CycleRefused> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .scene()
        .refresh_cycles
        .get(cycle_id)
        .ok_or(CycleRefused::NoRow(cycle_id))?;

    let now = now_secs(world);
    let held = running(world, player);
    let used = held.get(&cycle_id).copied().unwrap_or_default();
    if now.saturating_sub(used.last_secs) < row.cd {
        return Err(CycleRefused::Cooldown);
    }
    if used.count >= row.limit {
        return Err(CycleRefused::UsedUp);
    }

    let used = CycleUse { count: used.count + 1, last_secs: now };
    let mut player = world.entity_mut(player);
    let mut cycles = player.entry::<RefreshCycles>().or_default().into_mut();
    cycles.0 = held;
    cycles.0.insert(cycle_id, used);

    Ok(())
}

/// The uses that still count: a cycle past its refresh starts again at 0.
fn running(world: &World, player: Entity) -> BTreeMap<u32, CycleUse> {
    let data = world.resource::<GameData>().0.clone();
    let zone = world
        .get_resource::<RefreshZone>()
        .map_or_else(TimeZone::default, |zone| zone.timezone);
    let now = i64::from(now_secs(world));
    let refreshed = |cycle_id: u32, used: CycleUse| {
        let scene = data.scene();
        let next = scene
            .refresh_cycles
            .get(cycle_id)
            .and_then(|row| scene.refresh_policies.get(row.refresh_id))
            .and_then(|policy| policy.next_refresh(i64::from(used.last_secs), zone));

        next.is_some_and(|next| now >= next)
    };

    let held = world.get::<RefreshCycles>(player).cloned();
    held.unwrap_or_default()
        .0
        .into_iter()
        .map(|(id, used)| {
            let count = if refreshed(id, used) { 0 } else { used.count };
            (id, CycleUse { count, ..used })
        })
        .collect()
}

fn now_secs(world: &World) -> u32 {
    u32::try_from(world.resource::<WallClock>().now().as_secs()).unwrap_or(u32::MAX)
}

fn send_cycles(world: &mut World, uid: Uid, player: Entity) {
    let data = running(world, player)
        .into_iter()
        .map(|(cycle_id, used)| RefreshCycleData {
            cycle_id,
            used_count: used.count,
            last_use_time: used.last_secs,
            ..Default::default()
        })
        .collect();
    let notify = RefreshCycleDataNotify { data_list: data, ..Default::default() };
    send(world, Recipient::Player(uid), notify);
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let mut bin = RefreshCyclesCompBin::default();
    if let Some(RefreshCycles(held)) = cx.root().get::<RefreshCycles>() {
        for (id, used) in held {
            let used = CycleUseBin {
                count: used.count,
                last_use_time: used.last_secs,
                ..CycleUseBin::default()
            };
            bin.cycles.insert(*id, used);
        }
    }
    bin.encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = RefreshCyclesCompBin::decode(bytes)?;
    if bin.cycles.is_empty() {
        return Ok(());
    }

    let held = bin
        .cycles
        .into_iter()
        .map(|(id, used)| {
            let used = CycleUse { count: used.count, last_secs: used.last_use_time };
            (id, used)
        })
        .collect();
    let root = cx.root();
    cx.world().entity_mut(root).insert(RefreshCycles(held));

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{
        ActionKind, ActionTarget, ConfigTypeName, CycleSubfieldParams, DropSubfieldRow, DropTables,
        EntitySubfieldRow, SubfieldDrops,
    };
    use open_shen_types::Vec3;
    use open_shen_world_ability::InstancedAbilityId;

    use super::*;
    use crate::loot::subfield::SubfieldDropped;
    use crate::testing::{DIG_CYCLE, Harness, ORE_VEIN, OWNER, WARMTH_CYCLE, pack};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const COOLDOWN: Duration = Duration::from_secs(300);

    /// The ore vein stands in for the hole a wolverine digs.
    fn dig() -> (Harness, Entity, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {ORE_VEIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let drops: Vec<DropSubfieldRow> =
            serde_json::from_str(r#"[{"id": 101, "maxLevel": 1000, "dropId": 21000400}]"#).unwrap();
        let entities: Vec<EntitySubfieldRow> = serde_json::from_str(&format!(
            r#"[{{"entityType": "Gadget", "entityId": {ORE_VEIN}, "maxCount": 99,
                  "subfields": [{{"name": "Dig", "dropSubfieldId": 101}}]}}]"#
        ))
        .unwrap();
        let mut data = pack();
        let subfields = SubfieldDrops::from_rows("Server/EntityDropSubfield.json", drops, entities);
        data.set_drops(DropTables {
            subfields: subfields.unwrap(),
            ..DropTables::default()
        });

        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], data);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let hole = harness.gadget(group, 1).expect("spawned by the builder");
        harness.sent::<RefreshCycleDataNotify>();

        (harness, avatar, hole)
    }

    fn run(harness: &mut Harness, hole: Entity, cycle_id: u32, name: &str) {
        let action = ConfigAction {
            kind: ActionKind::RefreshCycleDropSubfield,
            type_name: ConfigTypeName("RefreshCycleDropSubfield".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::CycleSubfield(CycleSubfieldParams {
                cycle_id,
                subfield_name: name.into(),
            }),
        };
        let payload = AbilityData::default();
        let ctx = ExecCtx {
            entity: hole,
            caster: hole,
            target: hole,
            ability: InstancedAbilityId(1),
            modifier: None,
            payload: &payload,
            sender: Some(OWNER),
        };
        refresh_cycle_drop_action(&mut harness.world, &ctx, &action).unwrap();
        harness.settle();
    }

    fn drops(harness: &Harness) -> usize {
        harness.events::<SubfieldDropped>().len()
    }

    /// The last list the owner's client got, as (cycle, uses).
    fn told(harness: &mut Harness) -> Option<Vec<(u32, u32)>> {
        let sent = harness.sent::<RefreshCycleDataNotify>();
        let (to, notify) = sent.into_iter().next_back()?;
        assert_eq!(to, Recipient::Player(OWNER));
        let uses = notify.data_list.iter();

        Some(uses.map(|data| (data.cycle_id, data.used_count)).collect())
    }

    #[test]
    fn a_dig_drops_once_per_cooldown_and_the_client_hears_the_count() {
        let (mut harness, _, hole) = dig();

        run(&mut harness, hole, DIG_CYCLE, "Dig");
        assert_eq!(told(&mut harness), Some(vec![(DIG_CYCLE, 1)]));
        run(&mut harness, hole, DIG_CYCLE, "Dig");
        assert_eq!(told(&mut harness), Some(vec![(DIG_CYCLE, 1)]));
        assert_eq!(drops(&harness), 1);

        harness.advance(COOLDOWN);
        run(&mut harness, hole, DIG_CYCLE, "Dig");
        assert_eq!(told(&mut harness), Some(vec![(DIG_CYCLE, 2)]));
        assert_eq!(drops(&harness), 2);
    }

    #[test]
    fn a_used_up_cycle_starts_again_at_four_in_the_morning() {
        let (mut harness, _, hole) = dig();
        for _ in 0..3 {
            run(&mut harness, hole, DIG_CYCLE, "Dig");
            harness.advance(COOLDOWN);
        }
        assert_eq!(drops(&harness), 2);

        let tomorrow = harness.world.resource::<WallClock>().now();
        let tomorrow = tomorrow.saturating_add(Duration::from_secs(24 * 60 * 60));
        harness.world.resource_mut::<WallClock>().set(tomorrow);
        harness.sent::<RefreshCycleDataNotify>();
        run(&mut harness, hole, DIG_CYCLE, "Dig");

        assert_eq!(drops(&harness), 3);
        assert_eq!(told(&mut harness), Some(vec![(DIG_CYCLE, 1)]));
    }

    #[test]
    fn a_cycle_without_a_subfield_counts_and_drops_nothing() {
        let (mut harness, _, reindeer) = dig();

        run(&mut harness, reindeer, WARMTH_CYCLE, "");

        assert_eq!(told(&mut harness), Some(vec![(WARMTH_CYCLE, 1)]));
        assert_eq!(drops(&harness), 0);
    }

    #[test]
    fn an_animal_out_of_reach_or_an_unknown_cycle_counts_nothing() {
        let (mut harness, avatar, hole) = dig();

        run(&mut harness, hole, 9, "Dig");
        harness.world.get_mut::<Transform>(avatar).unwrap().pos = AT + Vec3::new(60.0, 0.0, 0.0);
        run(&mut harness, hole, DIG_CYCLE, "Dig");

        assert_eq!(drops(&harness), 0);
        let player = harness.player(OWNER);
        assert_eq!(harness.world.get::<RefreshCycles>(player), None);
    }

    #[test]
    fn the_uses_are_saved_and_sent_again_as_the_player_enters_a_scene() {
        let (mut harness, _, hole) = dig();
        run(&mut harness, hole, DIG_CYCLE, "Dig");

        let envelope = harness.log_out_saved(OWNER);
        let mut relogged = Harness::new(&[]);
        relogged.restore_owner(&envelope);
        let scene_id = crate::testing::BIG_WORLD;
        emit(
            &mut relogged.world,
            SceneInitFinished { uid: OWNER, scene_id },
        );
        relogged.settle();

        assert_eq!(told(&mut relogged), Some(vec![(DIG_CYCLE, 1)]));
    }
}
