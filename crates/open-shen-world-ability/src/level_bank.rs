//! Level banks: the stuff a player picks up for a level's own skill, such as an arkhe seed.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::{LevelBankRow, LuaCallType};
use open_shen_types::{SceneId, UnixMillis};
use open_shen_world_scene::enter::{Entering, SameScene};
use open_shen_world_scene::entity::ConfigRef;
use tracing::{debug, warn};

use crate::exec::lua::AbilityLuaCall;
use crate::grant::Wanted;
use crate::grant::group::{GroupTarget, refresh, teams_of};
use crate::instance::Origin;
use crate::values::set_server_global_value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    count: u32,
    /// None keeps it until it is spent.
    until: Option<UnixMillis>,
    /// The group gadget it was, for the skill that sets it down again.
    gadget: Option<ConfigRef>,
}

/// On the player, runtime only: what each bank holds, by bank id then stuff.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct LevelBanks(BTreeMap<u32, BTreeMap<String, Held>>);

/// More of the same stuff also starts its time again.
pub(crate) fn add(
    world: &mut World,
    player: Entity,
    (bank, stuff): (u32, &str),
    count: u32,
    lasts: Option<Duration>,
) {
    let max = match rows_of(world, bank).find(|row| row.stuff == stuff) {
        Some(row) => row.max.unwrap_or(u32::MAX),
        None => {
            debug!("level bank {bank} keeps no {stuff}");
            return;
        }
    };

    let now = world.resource::<WallClock>().now();
    let until = lasts.map(|lasts| now.saturating_add(lasts));
    edit(world, player, bank, |held| {
        let before = held.get(stuff).map_or(0, |held| held.count);
        let count = before.saturating_add(count).min(max);
        held.insert(stuff.to_owned(), Held { count, until, gadget: None });
    });

    if let Some(delay) = lasts {
        expire_later(world, player, bank, delay);
    }
}

/// Puts a group's gadget into the bank as one of `stuff`, until a skill sets it down.
///
/// False when the bank keeps no such stuff or already has something in it.
pub fn carry(
    world: &mut World,
    player: Entity,
    (bank, stuff): (u32, &str),
    gadget: ConfigRef,
) -> bool {
    let is_known = rows_of(world, bank).any(|row| row.stuff == stuff);
    let is_full = world
        .get::<LevelBanks>(player)
        .and_then(|banks| banks.0.get(&bank))
        .is_some_and(|held| !held.is_empty());
    if !is_known || is_full {
        return false;
    }

    edit(world, player, bank, |held| {
        let gadget = Some(gadget);
        held.insert(stuff.to_owned(), Held { count: 1, until: None, gadget });
    });

    true
}

pub fn carried(world: &World, player: Entity, bank: u32, stuff: &str) -> Option<ConfigRef> {
    world
        .get::<LevelBanks>(player)?
        .0
        .get(&bank)?
        .get(stuff)?
        .gadget
}

/// Takes a group's gadget out of every bank, for one that is back in its place.
pub fn put_back(world: &mut World, gadget: ConfigRef) {
    let mut banks = world.query::<(Entity, &LevelBanks)>();
    let mut carriers = Vec::new();
    for (player, held) in banks.iter(world) {
        for (&bank, stuff) in &held.0 {
            if stuff.values().any(|held| held.gadget == Some(gadget)) {
                carriers.push((player, bank));
            }
        }
    }

    for (player, bank) in carriers {
        edit(world, player, bank, |held| {
            held.retain(|_, held| held.gadget != Some(gadget));
        });
    }
}

pub fn remove(world: &mut World, player: Entity, bank: u32, stuff: &str, count: u32) {
    edit(world, player, bank, |held| {
        if let Some(left) = held.get_mut(stuff) {
            left.count = left.count.saturating_sub(count);
        }
        held.retain(|_, left| left.count > 0);
    });
}

pub(crate) fn clear(world: &mut World, player: Entity, bank: u32) {
    edit(world, player, bank, BTreeMap::clear);
}

/// Some skills spend their bank only through the Lua call they end with.
pub(crate) fn on_lua_call(world: &mut World, call: &AbilityLuaCall) {
    if call.call_type != LuaCallType::LevelBankZoneContainsGroup {
        return;
    }

    let Some(player) = call
        .uid
        .and_then(|uid| world.resource::<PlayerIndex>().get(uid))
    else {
        return;
    };

    for &bank in &call.call_param_list {
        let empties = rows_of(world, bank).any(|row| row.emptied_by.contains(&call.function));
        if empties {
            clear(world, player, bank);
        }
    }
}

/// Joining hook: the new scene's team entity starts with none of the values.
pub(crate) fn drop_on_scene_change(world: &mut World, player: Entity, _: SceneId) {
    let changes_scene = world
        .get::<Entering>(player)
        .is_some_and(|entering| entering.origin.same_scene() == SameScene::No);
    if changes_scene && world.entity_mut(player).take::<LevelBanks>().is_some() {
        refresh(world, player, GroupTarget::Team);
    }
}

/// The abilities of the banks with stuff in them that the team entity's list does not hold yet.
pub(crate) fn bank_wanted(world: &World, player: Entity, already: &[Wanted]) -> Vec<Wanted> {
    let mut wanted: Vec<Wanted> = Vec::new();
    for name in abilities(world, player) {
        let want = Wanted::named(&name, "", Origin::Bank);
        if !already
            .iter()
            .chain(&wanted)
            .any(|other| other.name == want.name)
        {
            wanted.push(want);
        }
    }

    wanted
}

fn rows_of(world: &World, bank: u32) -> impl Iterator<Item = &LevelBankRow> {
    world
        .resource::<GameData>()
        .0
        .ability()
        .level_banks
        .iter()
        .filter(move |row| row.bank_id == bank)
}

fn abilities(world: &World, player: Entity) -> Vec<String> {
    let Some(banks) = world.get::<LevelBanks>(player) else {
        return Vec::new();
    };

    banks
        .0
        .iter()
        .flat_map(|(&bank, held)| rows_of(world, bank).filter(|row| held.contains_key(&row.stuff)))
        .filter_map(|row| row.ability.clone())
        .collect()
}

/// Its ability sees every value move: it goes on before them and comes off after.
fn edit(
    world: &mut World,
    player: Entity,
    bank: u32,
    change: impl FnOnce(&mut BTreeMap<String, Held>),
) {
    let had = abilities(world, player);
    let was = values(world, player, bank);
    let mut entity = world.entity_mut(player);
    let mut banks = entity.entry::<LevelBanks>().or_default().into_mut();
    let held = banks.0.entry(bank).or_default();
    let before = held.clone();
    change(held);
    if *held == before {
        return;
    }

    let has = abilities(world, player);
    let gained = has.iter().any(|name| !had.contains(name));
    if gained {
        refresh(world, player, GroupTarget::Team);
    }

    let teams = teams_of(world, player);
    for (key, value) in values(world, player, bank) {
        if was.get(&key) == Some(&value) {
            continue;
        }
        for &team in &teams {
            set_server_global_value(world, team, &key, value);
        }
    }

    if !gained && has != had {
        refresh(world, player, GroupTarget::Team);
    }
}

/// Every value of the bank, 0 for one nothing adds to.
fn values(world: &World, player: Entity, bank: u32) -> BTreeMap<String, f32> {
    let held = world
        .get::<LevelBanks>(player)
        .and_then(|banks| banks.0.get(&bank));
    let mut values = BTreeMap::new();
    for row in rows_of(world, bank) {
        let count = held
            .and_then(|held| held.get(&row.stuff))
            .map_or(0, |held| held.count);
        for key in &row.values {
            *values.entry(key.clone()).or_insert(0.0) += count as f32;
        }
    }

    values
}

fn expire_later(world: &mut World, player: Entity, bank: u32, delay: Duration) {
    let timer = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner: player,
        callback: on_expired,
        payload: bank.into(),
    };
    if let Err(error) = schedule(world, timer) {
        warn!("the stuff of level bank {bank} stays until it is spent: {error}");
    }
}

fn on_expired(world: &mut World, fired: Fired) {
    let Ok(bank) = u32::try_from(fired.payload) else {
        return;
    };

    let now = world.resource::<WallClock>().now();
    edit(world, fired.owner, bank, |held| {
        held.retain(|_, held| held.until.is_none_or(|until| until > now));
    });
}
