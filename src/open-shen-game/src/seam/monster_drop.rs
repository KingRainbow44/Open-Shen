//! Official `Monster::dropDie`, `dropChangeHp`, `Gadget::dropDie`, `subfieldDropItem`, per owner.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{ActionReason, check_loose, flush_item_notifies, grant};
use open_shen_proto::game::{ActionReasonType, GadgetBornType};
use open_shen_resources::{ResourcePack, drop};
use open_shen_types::{DropId, ItemCount, Uid};
use open_shen_world_gadget::trifle::{
    DropConfig, DropOrigin, bag_items, spawn_world_drops, split_drops,
};
use open_shen_world_gadget::{GadgetDied, MonsterDied, MonsterHpDropped, SubfieldDropped};
use tracing::warn;

use super::interact::bag_checked;

pub(super) fn register(r: &mut Registrar) {
    r.on_event(on_monster_died);
    r.on_event(on_monster_hp_dropped);
    r.on_event(on_gadget_died);
    r.on_event(on_subfield_dropped);
}

/// The script drop, then the excel kill drop, each for its own owners.
fn on_monster_died(world: &mut World, died: &MonsterDied) {
    let data = world.resource::<GameData>().0.clone();
    let script = script_drop(&data, died.drop, died.drop_tag.as_deref(), died.level);
    let kill = died.kill_drop.map(|drop| (drop, 1));
    let rolls = [
        (script, &died.script_drop_owners),
        (kill, &died.kill_drop_owners),
    ];
    for (roll, owners) in rolls {
        let Some((drop, count)) = roll else {
            continue;
        };
        for owner in owners {
            let origin = DropOrigin {
                scene: died.scene,
                pos: died.pos,
                rot: died.rot,
                source: died.entity_id,
                born: GadgetBornType::MONSTER_DIE,
                owner: *owner,
                reason: ActionReasonType::MONSTER_DIE,
                room: died.room,
            };
            let level = player_level(world, *owner);
            drop_for(world, &origin, drop, count, level);
        }
    }
}

fn on_monster_hp_dropped(world: &mut World, dropped: &MonsterHpDropped) {
    for owner in &dropped.owners {
        let origin = DropOrigin {
            owner: *owner,
            ..dropped.origin
        };
        let level = player_level(world, *owner);
        drop_for(world, &origin, dropped.drop, 1, level);
    }
}

fn on_subfield_dropped(world: &mut World, dropped: &SubfieldDropped) {
    for owner in &dropped.owners {
        let origin = DropOrigin {
            owner: *owner,
            ..dropped.origin
        };
        let level = player_level(world, *owner);
        drop_for(world, &origin, dropped.drop, 1, level);
    }
}

/// Official `findDropIdCountByFallbackDropIdOrDropTag`: `drop_id` once, else the tag's level row.
fn script_drop(
    data: &ResourcePack,
    drop: Option<DropId>,
    drop_tag: Option<&str>,
    level: u32,
) -> Option<(DropId, u32)> {
    if let Some(drop) = drop {
        return Some((drop, 1));
    }
    let row = data.drops().monster_drop_tags.find(drop_tag?, level)?;
    Some((row.drop_id, row.drop_count))
}

/// Rolled once per owner at that owner's level, as official `Gadget::dropDie`.
fn on_gadget_died(world: &mut World, died: &GadgetDied) {
    let Some(drop) = died.drop else {
        return;
    };
    for owner in &died.owners {
        let origin = DropOrigin {
            scene: died.scene,
            pos: died.pos,
            rot: died.rot,
            source: died.entity_id,
            born: GadgetBornType::GADGET,
            owner: *owner,
            reason: ActionReasonType::GADGET_DIE,
            room: died.room,
        };
        let level = player_level(world, *owner);
        drop_for(world, &origin, drop, 1, level);
    }
}

pub(super) fn player_level(world: &World, uid: Uid) -> u32 {
    world
        .resource::<PlayerIndex>()
        .get(uid)
        .and_then(|player| world.get::<PlayerLevel>(player))
        .map_or(1, |level| level.0)
}

/// Official `dropItemsForPlayers` for one owner, returning the roll; a full bag refuses it.
pub(super) fn drop_for(
    world: &mut World,
    origin: &DropOrigin,
    drop: DropId,
    count: u32,
    level: u32,
) -> Vec<ItemCount> {
    let Some(player) = world.resource::<PlayerIndex>().get(origin.owner) else {
        return Vec::new();
    };
    let data = world.resource::<GameData>().0.clone();
    let mut rng = world.resource_mut::<WorldRng>();
    let rolled = drop::roll(&data, drop, count, level, &mut |bound| rng.below(bound));
    let items = match rolled {
        Ok(items) => items,
        Err(error) => {
            warn!("entity {} drops nothing: {error}", origin.source.raw());
            return Vec::new();
        }
    };

    let max_split_count = world.resource::<DropConfig>().max_split_count;
    let drops = split_drops(&data, &items, max_split_count);
    let reason = ActionReason::new(origin.reason);
    if check_loose(world, player, &bag_checked(&data, &drops), reason).is_err() {
        return Vec::new();
    }
    let bag = bag_items(&drops);
    if !bag.is_empty() {
        grant(world, player, &bag, reason);
        flush_item_notifies(world, player);
    }

    spawn_world_drops(world, origin, &drops);
    items
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{ChestDropRow, ChestDrops, DropTables};

    use super::*;

    fn pack() -> ResourcePack {
        let row = |min_level, drop_id, drop_count| ChestDropRow {
            drop_tag: "丘丘人".into(),
            min_level,
            drop_id: DropId(drop_id),
            drop_count,
            ..ChestDropRow::default()
        };
        let rows = vec![row(1, 304000000, 1), row(5, 304000100, 3)];
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_drops(DropTables {
            monster_drop_tags: ChestDrops::from_rows("MonsterDropTag.json", rows).unwrap(),
            ..DropTables::default()
        });
        pack
    }

    #[test]
    fn a_script_drop_id_wins_over_the_tag_and_rolls_once() {
        let drop = script_drop(&pack(), Some(DropId(9)), Some("丘丘人"), 90);

        assert_eq!(drop, Some((DropId(9), 1)));
    }

    #[test]
    fn a_tag_resolved_monster_drop_passes_the_row_drop_count() {
        let pack = pack();

        assert_eq!(
            script_drop(&pack, None, Some("丘丘人"), 4),
            Some((DropId(304000000), 1))
        );
        assert_eq!(
            script_drop(&pack, None, Some("丘丘人"), 90),
            Some((DropId(304000100), 3))
        );
    }

    #[test]
    fn an_unknown_or_missing_tag_drops_nothing_from_the_script() {
        let pack = pack();

        assert_eq!(script_drop(&pack, None, Some("史莱姆"), 10), None);
        assert_eq!(script_drop(&pack, None, None, 10), None);
    }
}
