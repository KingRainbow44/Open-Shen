//! The miracle ring, official `PlayerMiracleRingComp`: checks, delivery, reward roll and notifies.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game::{MiracleRingDataNotify, WidgetCoolDownData, WidgetCoolDownNotify};
use open_shen_resources::{ConstValues, MiracleRingRow, MiracleTag, ResourcePack};
use open_shen_types::{DropId, EntityId, GadgetId, ItemCount, ItemId, ItemType, Retcode, Vec3};

use crate::kind;
use crate::send_to;

/// Official `OPEN_STATE_MIRACLE_RING`.
pub const OPEN_STATE: OpenStateId = OpenStateId(1407);
/// Official `checkPlaceMiracleRing`: the ring goes no farther than this from the avatar.
pub const PLACE_REACH_M: f32 = 20.0;
/// Official `onTimer`: an avatar this far from the ring takes it away.
pub const LEASH_M: f32 = 100.0;
/// Official `startS(60)`, how often the leash is checked.
pub const LEASH_CHECK: Duration = Duration::from_secs(60);

const REWARD_CD: &str = "CONST_VALUE_MIRACLE_RING_CD";
const DELIVER_VALUE: &str = "CONST_VALUE_MIRACLE_RING_DELIVER_VALUE";
const DROP_COUNT: &str = "CONST_VALUE_MIRACLE_RING_DROP_COUNT";
const RANDOM_DROP_PROB: &str = "CONST_VALUE_MIRACLE_RING_RANDOM_DROP_PROB";
const ADD_PACK: &str = "CONST_VALUE_MIRACLE_RING_ITEM_ADD_PACK";

/// The random drop chance's resolution, a chance in ten thousand.
const PROB_SCALE: u32 = 10_000;

/// Saved as official: the reward time and the delivered tags; the placed ring and use are not.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct MiracleRing {
    pub last_take_reward_s: u32,
    /// Official `drop_tag_to_count_map_`: filled by a delivery, emptied by the reward.
    pub delivered: BTreeMap<MiracleTag, u32>,
    pub placed: Option<PlacedRing>,
    pub last_use_s: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedRing {
    pub entity_id: EntityId,
    pub pos: Vec3,
}

/// The ring's widget row and its const values, official `ConfigWidgetToyMiracleRing`.
#[derive(Clone, Debug, PartialEq)]
pub struct RingRules {
    pub material: ItemId,
    pub gadget: GadgetId,
    /// Its cooldown group's success time, between two uses.
    pub use_cd: Duration,
    /// A fight this close to the avatar refuses the place, and takes a placed ring away.
    pub combat_reach_m: f32,
    pub reward_cd_s: u32,
    pub deliver_value: u32,
    pub drop_count: u32,
    /// Official `getMiracleRingRandomDropProb`: a roll this likely ignores the delivered tags.
    pub random_drop_prob: f32,
    /// Rewards that always enter the bag, never the ground.
    pub add_pack: Vec<ItemId>,
}

impl RingRules {
    /// `None` without the ring's widget row, as official answers `FAIL`.
    pub fn of(pack: &ResourcePack) -> Option<Self> {
        let row = kind::miracle_ring(pack.widget())?;
        let consts = &pack.item().const_values;
        let use_cd_s = pack
            .widget()
            .cd_group(row.cd_group)
            .map_or(0.0, |group| group.success_s);
        let add_pack = consts.get(ADD_PACK).and_then(|slots| slots.first());

        Some(Self {
            material: row.material,
            gadget: row.create_gadget_id,
            use_cd: Duration::from_secs(use_cd_s.max(0.0) as u64),
            combat_reach_m: row.combat_destroy_distance,
            reward_cd_s: consts.u32(REWARD_CD).unwrap_or(0),
            deliver_value: consts.u32(DELIVER_VALUE).unwrap_or(0),
            drop_count: consts.u32(DROP_COUNT).unwrap_or(0),
            random_drop_prob: first_f32(consts, RANDOM_DROP_PROB),
            add_pack: add_pack.map_or_else(Vec::new, |list| item_list(list)),
        })
    }
}

/// Where the avatar stands when a use is checked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseSite {
    pub avatar: Option<Vec3>,
    pub in_scene: bool,
    pub in_dungeon: bool,
}

/// A checked delivery: the merged items and the tags they add.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Delivery {
    pub items: Vec<ItemCount>,
    pub tags: BTreeMap<MiracleTag, u32>,
}

/// The rolled reward split as official `chooseDropItemsFromReward`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reward {
    pub bag: Vec<ItemCount>,
    pub ground: Vec<ItemCount>,
}

/// Official `isInMiracleRingCd`: a reward time past now counts as cooling.
pub fn in_reward_cd(ring: &MiracleRing, rules: &RingRules, now_s: u32) -> bool {
    let last = ring.last_take_reward_s;
    last > now_s || now_s - last < rules.reward_cd_s
}

/// Official `checkBeforeUse`.
pub fn check_use(
    ring: &MiracleRing,
    open: bool,
    rules: Option<&RingRules>,
    site: UseSite,
    now_s: u32,
) -> Result<(), Retcode> {
    if !open {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    let rules = rules.ok_or(Retcode::FAIL)?;
    if site.avatar.is_none() || !site.in_scene || site.in_dungeon {
        return Err(Retcode::FAIL);
    }

    let use_cd_s = rules.use_cd.as_secs() as u32;
    let used = ring.last_use_s != 0 && ring.last_use_s.saturating_add(use_cd_s) > now_s;
    if used {
        return Err(Retcode::ITEM_IN_COOLDOWN);
    }
    if in_reward_cd(ring, rules, now_s) {
        return Err(Retcode::MIRACLE_RING_CD);
    }
    Ok(())
}

/// Official `checkPlaceMiracleRing`; `fighters` are the fighting avatars around the scene.
pub fn check_place(
    ring: &MiracleRing,
    rules: &RingRules,
    avatar: Option<Vec3>,
    pos: Vec3,
    fighters: &[Vec3],
) -> Result<(), Retcode> {
    if ring.placed.is_some() {
        return Err(Retcode::MIRACLE_RING_HAS_CREATED);
    }
    let avatar = avatar.ok_or(Retcode::FAIL)?;
    // Not `>`: a NaN spot is too far, as official's `<=` reads it.
    let near = pos.distance(avatar) <= PLACE_REACH_M;
    if !near {
        return Err(Retcode::FAIL);
    }

    let reach = rules.combat_reach_m;
    if fighters
        .iter()
        .any(|fighter| fighter.distance(avatar) <= reach)
    {
        return Err(Retcode::WIDGET_IN_COMBAT);
    }
    Ok(())
}

/// Official `retractMiracleRing` before the gadget lookup.
pub fn check_retract(ring: &MiracleRing) -> Result<(), Retcode> {
    match ring.placed {
        Some(_) => Ok(()),
        None => Err(Retcode::MIRACLE_RING_HAS_NOT_CREATED),
    }
}

/// Official `checkBeforeDeliverItems`; a placed ring whose gadget is gone is the seam's 504.
pub fn check_deliver<'a>(
    ring: &MiracleRing,
    open: bool,
    rules: Option<&'a RingRules>,
    entity_id: EntityId,
    now_s: u32,
) -> Result<&'a RingRules, Retcode> {
    let placed = ring.placed.ok_or(Retcode::ENTITY_NOT_EXIST)?;
    if placed.entity_id != entity_id {
        return Err(Retcode::MIRACLE_RING_NOT_YOURS);
    }
    if !open {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let rules = rules.ok_or(Retcode::FAIL)?;
    if in_reward_cd(ring, rules, now_s) {
        return Err(Retcode::MIRACLE_RING_CD);
    }
    if !ring.delivered.is_empty() {
        return Err(Retcode::MIRACLE_RING_REWARD_NOT_TAKEN);
    }
    Ok(rules)
}

/// Official `internalDeliverItems`' check of an owned guid; a reliquary waits for its value lookup.
pub fn check_food_equip(
    pack: &ResourcePack,
    item: ItemId,
    kind: ItemType,
    locked: bool,
) -> Result<ItemId, Retcode> {
    if locked {
        return Err(Retcode::EQUIP_IS_LOCKED);
    }
    let can_food = |item| {
        let row = pack.weapon().weapons.get(item);
        row.is_some_and(|row| row.enhance_rule == 0)
    };
    if kind == ItemType::Weapon && !can_food(item) {
        return Err(Retcode::FAIL);
    }
    Ok(item)
}

/// Official `internalDeliverItems` up to the stock check; each weapon is its guid's lookup.
pub fn value_delivery(
    pack: &ResourcePack,
    rules: &RingRules,
    weapons: &[Result<ItemId, Retcode>],
    items: &[ItemCount],
) -> Result<Delivery, Retcode> {
    if weapons.is_empty() && items.is_empty() {
        return Err(Retcode::FAIL);
    }

    let mut total = 0u32;
    let mut largest = 0u32;
    let mut counted: Vec<(&MiracleRingRow, u32)> = Vec::new();
    for weapon in weapons {
        let row = deliverable(pack, (*weapon)?)?;
        largest = largest.max(row.value);
        total = total.saturating_add(row.value);
        counted.push((row, 1));
    }
    let items = merge(items);
    for line in &items {
        let row = deliverable(pack, line.item)?;
        if line.count == 0 {
            return Err(Retcode::FAIL);
        }
        largest = largest.max(row.value);
        total = total.saturating_add(row.value.saturating_mul(line.count));
        counted.push((row, line.count));
    }

    if total < rules.deliver_value {
        return Err(Retcode::MIRACLE_RING_VALUE_NOT_ENOUGH);
    }
    if total >= rules.deliver_value.saturating_add(largest) {
        return Err(Retcode::MIRACLE_RING_DELIVER_EXCEED);
    }

    let tags = tag_counts(pack, &counted);
    Ok(Delivery { items, tags })
}

/// Official `randDropIdByTagCount`; `None` for a tag without a drop.
pub fn roll_drop(
    pack: &ResourcePack,
    rules: &RingRules,
    delivered: &BTreeMap<MiracleTag, u32>,
    rng: &mut WorldRng,
) -> Option<DropId> {
    let drops = &pack.item().miracle_ring_drops;
    let chance = (rules.random_drop_prob.clamp(0.0, 1.0) * PROB_SCALE as f32).round() as u32;
    let tag = if rng.chance(chance, PROB_SCALE) {
        let tags: Vec<MiracleTag> = drops
            .iter()
            .filter(|row| row.drop_id().is_some())
            .map(|row| row.tag)
            .collect();
        let picked = rng.below(tags.len() as u32) as usize;
        *tags.get(picked)?
    } else {
        let weighted: Vec<(MiracleTag, u32)> = delivered
            .iter()
            .map(|(&tag, &count)| (tag, count))
            .collect();
        *rng.pick_weighted(&weighted)?
    };

    drops.get(tag)?.drop_id().filter(|drop| drop.0 != 0)
}

/// Official `chooseDropItemsFromReward`: what fits the bag goes in, the rest on the ground.
pub fn split_reward(
    pack: &ResourcePack,
    items: &[ItemCount],
    add_pack: &[ItemId],
    room: impl Fn(ItemId) -> u32,
) -> Result<Reward, Retcode> {
    let mut merged: BTreeMap<ItemId, u32> = BTreeMap::new();
    for line in items {
        let count = merged.entry(line.item).or_default();
        *count = count.saturating_add(line.count);
    }

    let mut reward = Reward::default();
    for (item, count) in merged {
        let kind = reward_type(pack, item).ok_or(Retcode::FAIL)?;
        let fits = if kind == ItemType::Material && add_pack.contains(&item) {
            count
        } else {
            count.min(room(item))
        };
        if fits > 0 {
            reward.bag.push(ItemCount { item, count: fits });
        }
        if count > fits {
            let spilled = count - fits;
            reward.ground.push(ItemCount {
                item,
                count: spilled,
            });
        }
    }

    Ok(reward)
}

pub fn data_notify(ring: &MiracleRing, rules: Option<&RingRules>) -> MiracleRingDataNotify {
    MiracleRingDataNotify {
        gadget_entity_id: ring.placed.map_or(0, |placed| placed.entity_id.raw()),
        is_gadget_created: ring.placed.is_some(),
        last_take_reward_time: ring.last_take_reward_s,
        miracle_ring_cd: rules.map_or(0, |rules| rules.reward_cd_s),
        ..MiracleRingDataNotify::default()
    }
}

/// Official `notifyMiracleRingData`.
pub fn notify_data(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let rules = RingRules::of(&data);
    let ring = world
        .get::<MiracleRing>(player)
        .cloned()
        .unwrap_or_default();
    send_to(world, player, data_notify(&ring, rules.as_ref()));
}

/// Official `notifyMiracleRingCoolDown`: the material's own cooldown, not its group's.
pub fn notify_cooldown(world: &mut World, player: Entity, rules: &RingRules) {
    let last_use_s = world
        .get::<MiracleRing>(player)
        .map_or(0, |ring| ring.last_use_s);
    let ready_ms = u64::from(last_use_s) * 1000 + rules.use_cd.as_millis() as u64;
    let entry = WidgetCoolDownData {
        id: rules.material.0,
        cool_down_time: ready_ms,
        ..WidgetCoolDownData::default()
    };
    let notify = WidgetCoolDownNotify {
        normal_cool_down_data_list: vec![entry],
        ..WidgetCoolDownNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `notifyAllData`, sent only once the ring's open state is open.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    if is_open(world, player, OPEN_STATE) {
        notify_data(world, player);
    }
}

/// Official `onOpenStateChange` of the ring's own state.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::OpenStateChanged { id, .. } = event.kind else {
        return;
    };
    if id == OPEN_STATE {
        notify_data(world, event.player);
    }
}

/// A row with a real tag: official keeps only those in `item_to_tag_map`.
fn deliverable(pack: &ResourcePack, item: ItemId) -> Result<&MiracleRingRow, Retcode> {
    let row = pack.item().miracle_rings.get(item);
    row.filter(|row| !row.tags.is_empty()).ok_or(Retcode::FAIL)
}

/// Official `getMergedItemParamVec`: equal ids summed in first-appearance order.
fn merge(items: &[ItemCount]) -> Vec<ItemCount> {
    let mut merged: Vec<ItemCount> = Vec::new();
    for line in items {
        match merged.iter_mut().find(|kept| kept.item == line.item) {
            Some(kept) => kept.count = kept.count.saturating_add(line.count),
            None => merged.push(*line),
        }
    }
    merged
}

/// Official `calcDeliverTagCount`: a tag without a drop row counts for nothing.
fn tag_counts(
    pack: &ResourcePack,
    counted: &[(&MiracleRingRow, u32)],
) -> BTreeMap<MiracleTag, u32> {
    let drops = &pack.item().miracle_ring_drops;
    let mut tags: BTreeMap<MiracleTag, u32> = BTreeMap::new();
    for (row, count) in counted {
        for &tag in row.tags.iter().filter(|tag| drops.contains(**tag)) {
            let total = tags.entry(tag).or_default();
            *total = total.saturating_add(*count);
        }
    }
    tags
}

/// The item types official's reward split knows; any other fails it.
fn reward_type(pack: &ResourcePack, item: ItemId) -> Option<ItemType> {
    if pack.weapon().weapons.contains(item) {
        return Some(ItemType::Weapon);
    }
    if pack.item().reliquaries.contains(item) {
        return Some(ItemType::Reliquary);
    }
    let kind = pack.item().materials.get(item)?.item_type;
    matches!(kind, ItemType::Virtual | ItemType::Material).then_some(kind)
}

fn first_f32(consts: &ConstValues, name: &str) -> f32 {
    let slot = consts.get(name).and_then(|slots| slots.first());
    slot.and_then(|value| value.parse().ok()).unwrap_or(0.0)
}

/// `"104001,104002"`, as `CONST_VALUE_MIRACLE_RING_ITEM_ADD_PACK` lists its items.
fn item_list(list: &str) -> Vec<ItemId> {
    let ids = list.split(',').filter_map(|id| id.trim().parse().ok());
    ids.map(ItemId).collect()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        CdGroupRow, ConstValueRow, ItemTables, MaterialRow, MiracleRingDropRow, Table, WeaponRow,
        WeaponTables, WidgetRow, WidgetTables,
    };

    use super::*;

    const RING: ItemId = ItemId(220021);
    const RING_GADGET: GadgetId = GadgetId(70500020);
    const NOW: u32 = 1_795_003_200;
    const ORE: ItemId = ItemId(104011);
    const BOOK: ItemId = ItemId(104301);
    const MORA_DROP: DropId = DropId(21200100);
    const BOOK_DROP: DropId = DropId(21200600);
    const MORA: ItemId = ItemId(202);
    const SWORD: ItemId = ItemId(11101);
    const FEEDLESS_SWORD: ItemId = ItemId(11413);

    fn const_row(name: &str, value: &str) -> ConstValueRow {
        ConstValueRow {
            name: name.to_owned(),
            value: vec![value.to_owned()],
        }
    }

    fn pack() -> ResourcePack {
        let consts = vec![
            const_row(REWARD_CD, "597600"),
            const_row(DELIVER_VALUE, "150"),
            const_row(DROP_COUNT, "5"),
            const_row(RANDOM_DROP_PROB, "0.5"),
            const_row(ADD_PACK, "104001,104002"),
        ];
        let rings = vec![
            MiracleRingRow {
                item_id: ORE,
                tags: vec![MiracleTag::Scoin, MiracleTag::WeaponExp],
                value: 10,
            },
            MiracleRingRow {
                item_id: BOOK,
                tags: vec![MiracleTag::SkillBook, MiracleTag::Fire],
                value: 4,
            },
            MiracleRingRow {
                item_id: ItemId(100001),
                tags: Vec::new(),
                value: 1,
            },
        ];
        let drop = |tag, drop| MiracleRingDropRow {
            tag,
            drop_ids: vec![drop],
        };
        let drops = vec![
            drop(MiracleTag::Scoin, MORA_DROP),
            drop(MiracleTag::WeaponExp, DropId(21200300)),
            drop(MiracleTag::SkillBook, BOOK_DROP),
        ];
        let item = ItemTables {
            const_values: ConstValues::from_rows("consts", consts).unwrap(),
            miracle_rings: Table::from_rows("rings", rings).unwrap(),
            miracle_ring_drops: Table::from_rows("drops", drops).unwrap(),
            materials: Table::from_rows("materials", materials()).unwrap(),
            ..ItemTables::default()
        };
        let ring = WidgetRow {
            material: RING,
            type_name: "ConfigWidgetToyMiracleRing".to_owned(),
            cd_group: 13,
            combat_destroy_distance: 40.0,
            create_gadget_id: RING_GADGET,
            ..WidgetRow::default()
        };
        let mut widget: WidgetTables = [ring].into_iter().collect();
        let group = CdGroupRow {
            success_s: 5.0,
            fail_s: 5.0,
            ..CdGroupRow::default()
        };
        widget.cd_groups.insert(13, group);

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_item(item);
        pack.set_widget(widget);
        pack.set_weapon(WeaponTables {
            weapons: Table::from_rows("weapons", weapons()).unwrap(),
            ..WeaponTables::default()
        });
        pack
    }

    fn materials() -> Vec<MaterialRow> {
        let material = |id, item_type| MaterialRow {
            id,
            item_type,
            ..MaterialRow::default()
        };

        vec![
            material(ORE, ItemType::Material),
            material(BOOK, ItemType::Material),
            material(ItemId(104001), ItemType::Material),
            material(MORA, ItemType::Virtual),
        ]
    }

    fn weapons() -> Vec<WeaponRow> {
        let weapon = |id, enhance_rule| WeaponRow {
            id,
            enhance_rule,
            ..WeaponRow::default()
        };

        vec![weapon(SWORD, 0), weapon(FEEDLESS_SWORD, 1)]
    }

    fn rules() -> RingRules {
        RingRules::of(&pack()).unwrap()
    }

    fn placed(entity_id: u32) -> MiracleRing {
        MiracleRing {
            placed: Some(PlacedRing {
                entity_id: EntityId::from_raw(entity_id),
                pos: Vec3::new(0.0, 0.0, 0.0),
            }),
            ..MiracleRing::default()
        }
    }

    fn site() -> UseSite {
        UseSite {
            avatar: Some(Vec3::new(0.0, 0.0, 0.0)),
            in_scene: true,
            in_dungeon: false,
        }
    }

    fn line(item: ItemId, count: u32) -> ItemCount {
        ItemCount { item, count }
    }

    #[test]
    fn the_rules_read_the_ring_row_its_group_and_the_const_values() {
        let rules = rules();

        assert_eq!(rules.material, RING);
        assert_eq!(rules.gadget, RING_GADGET);
        assert_eq!(rules.use_cd, Duration::from_secs(5));
        assert_eq!(rules.combat_reach_m, 40.0);
        assert_eq!(
            (rules.reward_cd_s, rules.deliver_value, rules.drop_count),
            (597_600, 150, 5)
        );
        assert_eq!(rules.random_drop_prob, 0.5);
        assert_eq!(rules.add_pack, [ItemId(104001), ItemId(104002)]);
    }

    #[test]
    fn a_reward_time_past_now_or_within_the_cd_is_cooling() {
        let rules = rules();
        let taken = |last_take_reward_s| MiracleRing {
            last_take_reward_s,
            ..MiracleRing::default()
        };

        assert!(!in_reward_cd(&taken(0), &rules, NOW));
        assert!(in_reward_cd(&taken(NOW - 597_599), &rules, NOW));
        assert!(!in_reward_cd(&taken(NOW - 597_600), &rules, NOW));
        assert!(in_reward_cd(&taken(NOW + 1), &rules, NOW));
    }

    #[test]
    fn a_use_is_checked_in_official_order() {
        let rules = rules();
        let idle = MiracleRing::default();
        let no_avatar = UseSite {
            avatar: None,
            ..site()
        };
        let dungeon = UseSite {
            in_dungeon: true,
            ..site()
        };
        let just_used = MiracleRing {
            last_use_s: NOW - 4,
            ..MiracleRing::default()
        };
        let cooling = MiracleRing {
            last_take_reward_s: NOW - 60,
            ..MiracleRing::default()
        };

        let checked = |ring, open, rules, site| check_use(ring, open, rules, site, NOW);
        assert_eq!(
            checked(&idle, false, Some(&rules), site()),
            Err(Retcode::OPEN_STATE_NOT_OPEN)
        );
        assert_eq!(checked(&idle, true, None, site()), Err(Retcode::FAIL));
        assert_eq!(
            checked(&idle, true, Some(&rules), no_avatar),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            checked(&idle, true, Some(&rules), dungeon),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            checked(&just_used, true, Some(&rules), site()),
            Err(Retcode::ITEM_IN_COOLDOWN)
        );
        assert_eq!(
            checked(&cooling, true, Some(&rules), site()),
            Err(Retcode::MIRACLE_RING_CD)
        );
        assert_eq!(checked(&idle, true, Some(&rules), site()), Ok(()));
    }

    #[test]
    fn a_place_needs_no_ring_a_near_spot_and_no_fight_around() {
        let rules = rules();
        let avatar = Some(Vec3::new(0.0, 0.0, 0.0));
        let near = Vec3::new(12.0, 0.0, 16.0);
        let far = Vec3::new(12.0, 0.0, 16.1);
        let fighter = [Vec3::new(30.0, 0.0, 0.0)];
        let distant_fighter = [Vec3::new(41.0, 0.0, 0.0)];
        let idle = MiracleRing::default();

        assert_eq!(
            check_place(&placed(5), &rules, avatar, near, &[]),
            Err(Retcode::MIRACLE_RING_HAS_CREATED)
        );
        assert_eq!(
            check_place(&idle, &rules, None, near, &[]),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            check_place(&idle, &rules, avatar, far, &[]),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            check_place(&idle, &rules, avatar, near, &fighter),
            Err(Retcode::WIDGET_IN_COMBAT)
        );
        assert_eq!(
            check_place(&idle, &rules, avatar, near, &distant_fighter),
            Ok(())
        );
    }

    #[test]
    fn only_a_placed_ring_is_retracted() {
        assert_eq!(
            check_retract(&MiracleRing::default()),
            Err(Retcode::MIRACLE_RING_HAS_NOT_CREATED)
        );
        assert_eq!(check_retract(&placed(5)), Ok(()));
    }

    #[test]
    fn a_delivery_is_checked_in_official_order() {
        let rules = rules();
        let mine = EntityId::from_raw(5);
        let cooling = MiracleRing {
            last_take_reward_s: NOW - 60,
            ..placed(5)
        };
        let unclaimed = MiracleRing {
            delivered: BTreeMap::from([(MiracleTag::Scoin, 3)]),
            ..placed(5)
        };

        fn checked(
            ring: &MiracleRing,
            open: bool,
            rules: Option<&RingRules>,
            id: EntityId,
        ) -> Option<Retcode> {
            check_deliver(ring, open, rules, id, NOW).err()
        }

        assert_eq!(
            checked(&MiracleRing::default(), true, Some(&rules), mine),
            Some(Retcode::ENTITY_NOT_EXIST)
        );
        assert_eq!(
            checked(&placed(6), true, Some(&rules), mine),
            Some(Retcode::MIRACLE_RING_NOT_YOURS)
        );
        assert_eq!(
            checked(&placed(5), false, Some(&rules), mine),
            Some(Retcode::OPEN_STATE_NOT_OPEN)
        );
        assert_eq!(checked(&placed(5), true, None, mine), Some(Retcode::FAIL));
        assert_eq!(
            checked(&cooling, true, Some(&rules), mine),
            Some(Retcode::MIRACLE_RING_CD)
        );
        assert_eq!(
            checked(&unclaimed, true, Some(&rules), mine),
            Some(Retcode::MIRACLE_RING_REWARD_NOT_TAKEN)
        );
        assert_eq!(checked(&placed(5), true, Some(&rules), mine), None);
    }

    #[test]
    fn a_delivery_reaching_the_value_counts_each_tag_with_a_drop() {
        let delivered = value_delivery(
            &pack(),
            &rules(),
            &[],
            &[line(ORE, 10), line(BOOK, 3), line(ORE, 4)],
        );

        let tags = BTreeMap::from([
            (MiracleTag::Scoin, 14),
            (MiracleTag::WeaponExp, 14),
            (MiracleTag::SkillBook, 3),
        ]);
        assert_eq!(
            delivered,
            Ok(Delivery {
                items: vec![line(ORE, 14), line(BOOK, 3)],
                tags,
            })
        );
    }

    #[test]
    fn a_delivery_short_of_the_value_or_a_whole_item_past_it_is_refused() {
        let value = |items: &[ItemCount]| value_delivery(&pack(), &rules(), &[], items).err();

        assert_eq!(
            value(&[line(ORE, 14), line(BOOK, 2)]),
            Some(Retcode::MIRACLE_RING_VALUE_NOT_ENOUGH)
        );
        assert_eq!(value(&[line(ORE, 15), line(BOOK, 2)]), None);
        assert_eq!(
            value(&[line(ORE, 16)]),
            Some(Retcode::MIRACLE_RING_DELIVER_EXCEED)
        );
    }

    #[test]
    fn an_empty_untagged_or_zero_delivery_fails() {
        let value = |weapons: &[Result<ItemId, Retcode>], items: &[ItemCount]| {
            value_delivery(&pack(), &rules(), weapons, items).err()
        };

        assert_eq!(value(&[], &[]), Some(Retcode::FAIL));
        assert_eq!(
            value(&[], &[line(ItemId(100001), 150)]),
            Some(Retcode::FAIL)
        );
        assert_eq!(value(&[], &[line(ItemId(999), 150)]), Some(Retcode::FAIL));
        assert_eq!(value(&[], &[line(ORE, 0), line(ORE, 15)]), None);
        assert_eq!(
            value(&[Ok(ItemId(11101))], &[line(ORE, 15)]),
            Some(Retcode::FAIL)
        );
        assert_eq!(
            value(&[Err(Retcode::EQUIP_IS_LOCKED)], &[line(ORE, 15)]),
            Some(Retcode::EQUIP_IS_LOCKED)
        );
    }

    #[test]
    fn a_random_roll_picks_any_tag_with_a_drop_and_the_other_follows_the_delivery() {
        let pack = pack();
        let always = RingRules {
            random_drop_prob: 1.0,
            ..rules()
        };
        let never = RingRules {
            random_drop_prob: 0.0,
            ..rules()
        };
        let books = BTreeMap::from([(MiracleTag::SkillBook, 3)]);
        let mut rng = WorldRng::from_seed(7);

        let mut random = Vec::new();
        for _ in 0..64 {
            random.push(roll_drop(&pack, &always, &BTreeMap::new(), &mut rng));
            let followed = roll_drop(&pack, &never, &books, &mut rng);
            assert_eq!(followed, Some(BOOK_DROP));
        }
        assert!(random.contains(&Some(MORA_DROP)));
        assert!(random.contains(&Some(BOOK_DROP)));
        assert!(random.iter().all(Option::is_some));
    }

    #[test]
    fn a_reward_fills_the_bag_and_spills_the_rest_except_the_bag_only_items() {
        let room = |item: ItemId| if item == ORE { 5 } else { 0 };

        let reward = split_reward(
            &pack(),
            &[
                line(ORE, 3),
                line(ItemId(104001), 9),
                line(ORE, 4),
                line(BOOK, 2),
            ],
            &[ItemId(104001)],
            room,
        );

        assert_eq!(
            reward,
            Ok(Reward {
                bag: vec![line(ItemId(104001), 9), line(ORE, 5)],
                ground: vec![line(ORE, 2), line(BOOK, 2)],
            })
        );
    }

    #[test]
    fn a_reward_of_another_item_type_fails_and_only_materials_skip_the_bag_room() {
        let pack = pack();
        let full = |_: ItemId| 0;

        assert_eq!(
            split_reward(&pack, &[line(ORE, 1), line(ItemId(999), 1)], &[], full),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            split_reward(&pack, &[line(MORA, 7)], &[MORA], full),
            Ok(Reward {
                bag: Vec::new(),
                ground: vec![line(MORA, 7)],
            })
        );
    }

    #[test]
    fn a_food_equip_is_refused_when_locked_then_when_a_weapon_cannot_feed() {
        let pack = pack();
        let check = |item, kind, locked| check_food_equip(&pack, item, kind, locked);

        assert_eq!(
            check(FEEDLESS_SWORD, ItemType::Weapon, true),
            Err(Retcode::EQUIP_IS_LOCKED)
        );
        assert_eq!(
            check(FEEDLESS_SWORD, ItemType::Weapon, false),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            check(ItemId(999), ItemType::Weapon, false),
            Err(Retcode::FAIL)
        );
        assert_eq!(check(SWORD, ItemType::Weapon, false), Ok(SWORD));
        assert_eq!(
            check(ItemId(76544), ItemType::Reliquary, false),
            Ok(ItemId(76544))
        );
    }

    #[test]
    fn the_data_notify_carries_the_ring_and_the_reward_cd() {
        let ring = MiracleRing {
            last_take_reward_s: NOW,
            ..placed(5)
        };

        let notify = data_notify(&ring, Some(&rules()));

        assert_eq!(notify.gadget_entity_id, 5);
        assert!(notify.is_gadget_created);
        assert_eq!(notify.last_take_reward_time, NOW);
        assert_eq!(notify.miracle_ring_cd, 597_600);
    }
}
