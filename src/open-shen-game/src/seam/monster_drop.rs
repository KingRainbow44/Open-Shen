//! Official `Monster::dropDie`, `dropChangeHp`, `Gadget::dropDie`, `subfieldDropItem`, per owner.

use std::slice;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{
    ActionReason, flush_item_notifies, grant_with_stack_limit, roll_drop,
};
use open_shen_proto::game::{ActionReasonType, GadgetBornType};
use open_shen_resources::ResourcePack;
use open_shen_types::{ConfigId, DropId, GroupId, ItemCount, ItemLimitType, Uid};
use open_shen_world_gadget::trifle::{
    DropConfig, DropOrigin, bag_items, spawn_world_drops, split_drops,
};
use open_shen_world_gadget::{DieDrop, GadgetDied, MonsterDied, MonsterHpDropped, SubfieldDropped};
use tracing::warn;

pub(super) fn register(r: &mut Registrar) {
    r.on_event(on_monster_died);
    r.on_event(on_monster_hp_dropped);
    r.on_event(on_gadget_died);
    r.on_event(on_subfield_dropped);
}

/// Official `dropDie` names these three, which never roll their script drop.
const SCRIPT_DROP_BANNED: [(GroupId, ConfigId); 3] = [
    (GroupId(133_103_545), ConfigId(545_001)),
    (GroupId(133_103_545), ConfigId(545_009)),
    (GroupId(133_103_545), ConfigId(545_010)),
];

/// The script drop, then the excel kill drop, each for its own owners and under its own limit.
fn on_monster_died(world: &mut World, died: &MonsterDied) {
    // Step 1: Resolve the drops for the monster.
    let data = world.resource::<GameData>().0.clone();
    let banned = SCRIPT_DROP_BANNED.contains(&(died.group_id, died.config_id));
    let script =
        script_drop(&data, died.drop, died.drop_tag.as_deref(), died.level).filter(|_| !banned);
    let kill = died.kill_drop.map(|drop| (drop, 1));

    // Step 2: Roll drops for players.
    let rolls = [
        (script, &died.script_drop_owners, died.drop_limit),
        (
            kill,
            &died.kill_drop_owners,
            ItemLimitType::MONSTER_EXCEL_DROP,
        ),
    ];

    for (roll, owners, item_limit) in rolls {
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
                item_limit,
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
    let Some(DieDrop { drop, item_limit }) = died.drop else {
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
            item_limit,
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

/// Official `dropItemsForPlayers` for one owner, returning the roll; it checks no bag space.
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
    let rolled = roll_drop(world, player, drop, count, level, origin.item_limit);
    let items = match rolled {
        Ok(items) => items,
        Err(error) => {
            warn!("entity {} drops nothing: {error}", origin.source.raw());
            return Vec::new();
        }
    };

    let data = world.resource::<GameData>().0.clone();
    let max_split_count = world.resource::<DropConfig>().max_split_count;
    let drops = split_drops(&data, &items, max_split_count);
    let reason = ActionReason::limited(origin.reason, origin.item_limit);
    let bag = bag_items(&drops);
    if !bag.is_empty() {
        for line in bag {
            grant_with_stack_limit(world, player, slice::from_ref(&line), reason);
        }
        flush_item_notifies(world, player);
    }

    spawn_world_drops(world, origin, &drops);
    items
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use open_shen_player_core::basic::daily::DailyRules;
    use open_shen_player_core::item::{BagLimits, ItemLimitRecords, Limit, count, grant};
    use open_shen_resources::{
        ChestDropRow, ChestDrops, CountRange, DropEntry, DropRow, DropTables, ItemLimitKey,
        ItemLimitRefresh, ItemLimits, ItemTables, MaterialRow, OutputLimit, Table, WeaponTables,
    };
    use open_shen_types::{
        ConfigId, EntityCategory, EntityId, GadgetId, GroupId, ItemId, ItemType, MonsterId,
        UnixMillis, Vec3,
    };
    use open_shen_world_gadget::MonsterKind;

    use super::*;

    const OWNER: Uid = Uid(100_000_001);
    const GUEST: Uid = Uid(100_000_002);
    const SCRIPT_ITEM: ItemId = ItemId(104_011);
    const KILL_ITEM: ItemId = ItemId(104_012);
    const SCRIPT_DROP: DropId = DropId(9_000_000);
    const KILL_DROP: DropId = DropId(9_000_001);
    const STACK_LIMIT: u32 = 9999;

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

    /// Each drop rolls one of its own item, which goes straight to the bag.
    fn bag_drop_pack() -> ResourcePack {
        let material = |id| MaterialRow {
            id,
            item_type: ItemType::Material,
            stack_limit: STACK_LIMIT,
            auto_enter_bag: Some(true),
            ..MaterialRow::default()
        };
        let row = |id, item: ItemId| DropRow {
            id,
            entries: vec![DropEntry {
                id: item.0,
                count: CountRange::Fixed(1),
                weight: 10_000,
            }],
            ..DropRow::default()
        };
        let materials = vec![material(SCRIPT_ITEM), material(KILL_ITEM)];
        let drops = vec![row(SCRIPT_DROP, SCRIPT_ITEM), row(KILL_DROP, KILL_ITEM)];
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", materials).unwrap(),
            item_limits: ItemLimits(HashMap::from([
                (ItemLimitType::SMALL_MONSTER_DIE, capping(SCRIPT_ITEM)),
                (ItemLimitType::MONSTER_EXCEL_DROP, capping(KILL_ITEM)),
            ])),
            ..ItemTables::default()
        });
        pack.set_weapon(WeaponTables::default());
        pack.set_drops(DropTables {
            drops: Table::from_rows("drops", drops).unwrap(),
            ..DropTables::default()
        });
        pack
    }

    fn capping(item: ItemId) -> OutputLimit {
        OutputLimit {
            refresh: ItemLimitRefresh::Persistent,
            caps: HashMap::from([(material_key(item), 100)]),
            ..OutputLimit::default()
        }
    }

    fn material_key(item: ItemId) -> ItemLimitKey {
        ItemLimitKey {
            item_type: ItemType::Material,
            index: item.0,
        }
    }

    /// A world with both players, and a kill whose kill drop bans the guest.
    fn killed() -> (World, Entity, Entity, MonsterDied) {
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(bag_drop_pack())));
        world.insert_resource(WorldRng::from_seed(7));
        world.insert_resource(BagLimits::default());
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<DailyRules>();
        world.init_resource::<DropConfig>();
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        let owner = spawn_player(&mut world, OWNER).unwrap();
        let guest = spawn_player(&mut world, GUEST).unwrap();
        let scene = world.spawn_empty().id();
        let died = MonsterDied {
            scene,
            entity_id: EntityId::new(EntityCategory::Monster, 1).unwrap(),
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            room: 0,
            killer: Some(GUEST),
            monster_id: MonsterId(1),
            group_id: GroupId(0),
            config_id: ConfigId(0),
            owners: vec![OWNER, GUEST],
            script_drop_owners: vec![OWNER, GUEST],
            kill_drop_owners: vec![OWNER],
            activity_drop_owners: vec![OWNER],
            kind: MonsterKind::Ordinary,
            drop: Some(SCRIPT_DROP),
            drop_tag: None,
            drop_limit: ItemLimitType::SMALL_MONSTER_DIE,
            level: 1,
            kill_drop: Some(KILL_DROP),
            kill_score: 0,
            climate_area: 0,
        };

        (world, owner, guest, died)
    }

    #[test]
    fn a_guest_banned_kill_drop_lands_for_the_owner_while_both_roll_the_script_drop() {
        let (mut world, owner, guest, died) = killed();

        on_monster_died(&mut world, &died);

        let held = |player| {
            (
                count(&world, player, SCRIPT_ITEM),
                count(&world, player, KILL_ITEM),
            )
        };
        assert_eq!((held(owner), held(guest)), ((1, 1), (1, 0)));
    }

    #[test]
    fn a_full_material_bag_still_takes_a_kills_bag_lines() {
        let (mut world, owner, _, died) = killed();
        let full = Limit {
            soft: 0,
            hard: 2000,
        };
        world.resource_mut::<BagLimits>().material_kinds = full;

        on_monster_died(&mut world, &died);

        assert_eq!(count(&world, owner, SCRIPT_ITEM), 1);
        assert_eq!(count(&world, owner, KILL_ITEM), 1);
    }

    #[test]
    fn a_kill_drop_clips_a_bag_line_at_its_stack_limit() {
        let (mut world, owner, _, died) = killed();
        let full_stack = ItemCount {
            item: SCRIPT_ITEM,
            count: STACK_LIMIT,
        };
        grant(
            &mut world,
            owner,
            &[full_stack],
            ActionReason::new(ActionReasonType::GM),
        );

        on_monster_died(&mut world, &died);

        assert_eq!(count(&world, owner, SCRIPT_ITEM), STACK_LIMIT);
        assert_eq!(count(&world, owner, KILL_ITEM), 1);
    }

    #[test]
    fn the_three_monsters_official_bans_roll_only_their_kill_drop() {
        let (mut world, owner, _, died) = killed();
        let banned = MonsterDied {
            group_id: GroupId(133_103_545),
            config_id: ConfigId(545_009),
            ..died.clone()
        };
        let other = MonsterDied {
            config_id: ConfigId(545_002),
            ..banned.clone()
        };

        on_monster_died(&mut world, &banned);
        assert_eq!(count(&world, owner, SCRIPT_ITEM), 0);
        assert_eq!(count(&world, owner, KILL_ITEM), 1);
        on_monster_died(&mut world, &other);

        assert_eq!(count(&world, owner, SCRIPT_ITEM), 1);
    }

    #[test]
    fn the_script_drop_counts_under_the_monsters_limit_and_the_kill_drop_under_the_excels() {
        let (mut world, owner, _, died) = killed();

        on_monster_died(&mut world, &died);

        let records = world.get::<ItemLimitRecords>(owner).unwrap();
        let counted = |limit, item| records.0[&limit].counts.get(&material_key(item)).copied();
        assert_eq!(
            counted(ItemLimitType::SMALL_MONSTER_DIE, SCRIPT_ITEM),
            Some(1)
        );
        assert_eq!(
            counted(ItemLimitType::MONSTER_EXCEL_DROP, KILL_ITEM),
            Some(1)
        );
        assert_eq!(counted(ItemLimitType::SMALL_MONSTER_DIE, KILL_ITEM), None);
    }

    #[test]
    fn a_gadget_death_drop_counts_under_the_gadget_s_limit() {
        let (mut world, owner, _, monster) = killed();
        let died = GadgetDied {
            scene: monster.scene,
            entity_id: EntityId::new(EntityCategory::Gadget, 1).unwrap(),
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            room: 0,
            killer: Some(OWNER),
            gadget_id: GadgetId(70_210_101),
            group_id: GroupId(0),
            config_id: ConfigId(0),
            owners: vec![OWNER],
            drop: Some(DieDrop {
                drop: SCRIPT_DROP,
                item_limit: ItemLimitType::SMALL_MONSTER_DIE,
            }),
            ability: None,
        };

        on_gadget_died(&mut world, &died);

        let records = world.get::<ItemLimitRecords>(owner).unwrap();
        let counted = records.0[&ItemLimitType::SMALL_MONSTER_DIE]
            .counts
            .get(&material_key(SCRIPT_ITEM));
        assert_eq!(counted, Some(&1));
    }
}
