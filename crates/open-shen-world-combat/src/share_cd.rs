//! Official `PlayerShareCDComp`: cooldowns several skills share, with 7.2's charges.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ConstValues, ShareCdRow};

const SERVER_BUFFER: &str = "CONST_VALUE_SHARECD_SERVER_BUFFER_TIME";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShareCdId(pub u32);

/// One use: the `coolDownList` index it took and its start, in player or wall ms by the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShareCharge {
    pub index: u32,
    pub start_ms: u64,
}

/// On the player; each id's charges in use order.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ShareCooldowns(pub(crate) BTreeMap<ShareCdId, Vec<ShareCharge>>);

impl ShareCooldowns {
    pub fn charges(&self, id: ShareCdId) -> &[ShareCharge] {
        self.0.get(&id).map_or(&[], Vec::as_slice)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ShareCdError {
    /// Official 11101.
    #[error("share cd {0} has no row")]
    Unknown(u32),
    /// Official 11102.
    #[error("share cd {id} has no cooldown at index {index}")]
    BadIndex { id: u32, index: u32 },
    /// Official -1: the clock reads less than the server buffer.
    #[error("share cd {0} checked before the server buffer elapsed")]
    TooEarly(u32),
    /// Official 11103.
    #[error("share cd {0} has every charge cooling")]
    Cooling(u32),
}

/// `CONST_VALUE_SHARECD_SERVER_BUFFER_TIME`, 1000 ms in 7.2, which a check adds to each cooldown.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShareCdBuffer(pub Duration);

impl Default for ShareCdBuffer {
    fn default() -> Self {
        Self(Duration::from_millis(1000))
    }
}

impl ShareCdBuffer {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let ms = consts.u32(SERVER_BUFFER)?;
        Some(Self(Duration::from_millis(ms.into())))
    }
}

/// Official `checkShareCD`, failing only once `max(1, maxChargeNum)` charges are cooling.
pub fn check_share_cd(world: &World, player: Entity, id: ShareCdId) -> Result<(), ShareCdError> {
    let data = &world.resource::<GameData>().0;
    let row = data
        .item()
        .share_cds
        .get(id.0)
        .ok_or(ShareCdError::Unknown(id.0))?;

    let cooldowns = world.get::<ShareCooldowns>(player);
    let charges = cooldowns.map_or(&[][..], |cooldowns| cooldowns.charges(id));
    if charges.is_empty() {
        return Ok(());
    }

    let buffer = world.resource::<ShareCdBuffer>().0.as_millis() as u64;
    let since = now_ms(world, player, row)
        .checked_sub(buffer)
        .ok_or(ShareCdError::TooEarly(id.0))?;
    let mut cooling = 0;
    for charge in charges {
        if charge.start_ms + cool_down_ms(row, charge.index)? > since {
            cooling += 1;
        }
    }
    if cooling >= max_charges(row) {
        return Err(ShareCdError::Cooling(id.0));
    }

    Ok(())
}

/// Official `updateShareCD`: a use at `index` starts now; only the newest charges are kept.
pub fn update_share_cd(
    world: &mut World,
    player: Entity,
    id: ShareCdId,
    index: u32,
) -> Result<(), ShareCdError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .item()
        .share_cds
        .get(id.0)
        .ok_or(ShareCdError::Unknown(id.0))?;
    cool_down_ms(row, index)?;

    let now = now_ms(world, player, row);
    let buffer = world.resource::<ShareCdBuffer>().0.as_millis() as u64;
    let since = now.saturating_sub(buffer);

    let mut entity = world.entity_mut(player);
    let mut cooldowns = entity.entry::<ShareCooldowns>().or_default().into_mut();
    let charges = cooldowns.0.entry(id).or_default();
    charges.retain(|charge| {
        cool_down_ms(row, charge.index).is_ok_and(|cd| charge.start_ms + cd > since)
    });
    charges.push(ShareCharge {
        index,
        start_ms: now,
    });
    let excess = charges.len().saturating_sub(max_charges(row));
    charges.drain(..excess);

    Ok(())
}

/// 7.2's `ClearShareCD`, which 3.4 lacks: every charge of `id` is free again at once.
pub fn clear_share_cd(world: &mut World, player: Entity, id: ShareCdId) {
    let Some(mut cooldowns) = world.get_mut::<ShareCooldowns>(player) else {
        return;
    };
    if cooldowns.0.contains_key(&id) {
        cooldowns.0.remove(&id);
    }
}

/// Official `(int)(1000 * coolDownTime)`, computed in f32.
fn cool_down_ms(row: &ShareCdRow, index: u32) -> Result<u64, ShareCdError> {
    let bad_index = ShareCdError::BadIndex { id: row.id, index };
    let cool_down = row.cool_down_list.get(index as usize).ok_or(bad_index)?;
    Ok((1000.0 * cool_down.cool_down_time_s) as u64)
}

fn max_charges(row: &ShareCdRow) -> usize {
    row.max_charge_num.max(1) as usize
}

/// Official `getPlayerTimeMs`, or the wall clock for an `isUseRealTime` row.
fn now_ms(world: &World, player: Entity, row: &ShareCdRow) -> u64 {
    if row.is_use_real_time {
        return world.resource::<WallClock>().now().0;
    }
    world
        .get::<PausableClock>(player)
        .map_or(0, PausableClock::now_ms)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::{CoolDown, ItemTables, ResourcePack, ShareCdRow, Table};
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::{START, Scene};

    const ONE: ShareCdId = ShareCdId(1);
    const TWO: ShareCdId = ShareCdId(20050);
    const REAL: ShareCdId = ShareCdId(20081);

    fn row(id: ShareCdId, times: &[f32], max_charge_num: u32, real: bool) -> ShareCdRow {
        ShareCdRow {
            id: id.0,
            cool_down_list: times
                .iter()
                .map(|&cool_down_time_s| CoolDown { cool_down_time_s })
                .collect(),
            max_charge_num,
            is_use_real_time: real,
        }
    }

    /// A player whose game clock reads 10 s, with 7.2's rows 1, 20050 and 20081.
    fn setup() -> Scene {
        let mut scene = Scene::new();
        let rows = vec![
            row(ONE, &[20.0, 2.0], 1, false),
            row(TWO, &[4.0, 2.8], 2, false),
            row(REAL, &[300.0], 1, true),
        ];
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_item(ItemTables {
            share_cds: Table::from_rows("ShareCDExcelConfigData.json", rows).unwrap(),
            ..ItemTables::default()
        });
        let world = &mut scene.world;
        world.insert_resource(GameData(Arc::new(pack)));
        world.init_resource::<ShareCdBuffer>();
        let player = scene.player;
        world
            .entity_mut(player)
            .insert(PausableClock::new(10_000, START));
        scene
    }

    fn pass(scene: &mut Scene, ms: u64) {
        let now = UnixMillis(scene.world.resource::<WallClock>().now().0 + ms);
        scene.world.resource_mut::<WallClock>().set(now);
        advance_clocks(&mut scene.world);
    }

    fn check(scene: &Scene, id: ShareCdId) -> Result<(), ShareCdError> {
        check_share_cd(&scene.world, scene.player, id)
    }

    fn update(scene: &mut Scene, id: ShareCdId, index: u32) -> Result<(), ShareCdError> {
        update_share_cd(&mut scene.world, scene.player, id, index)
    }

    fn charges(scene: &Scene, id: ShareCdId) -> Vec<ShareCharge> {
        let cooldowns = scene.world.get::<ShareCooldowns>(scene.player);
        cooldowns.map_or_else(Vec::new, |cds| cds.charges(id).to_vec())
    }

    #[test]
    fn a_share_cd_never_used_passes() {
        let scene = setup();

        assert_eq!(check(&scene, ONE), Ok(()));
        assert_eq!(check(&scene, TWO), Ok(()));
    }

    #[test]
    fn a_share_cd_rejects_when_every_charge_is_cooling() {
        let mut scene = setup();

        update(&mut scene, TWO, 0).unwrap();
        assert_eq!(check(&scene, TWO), Ok(()));
        pass(&mut scene, 500);
        update(&mut scene, TWO, 0).unwrap();

        assert_eq!(check(&scene, TWO), Err(ShareCdError::Cooling(TWO.0)));
        let starts: Vec<u64> = charges(&scene, TWO).iter().map(|c| c.start_ms).collect();
        assert_eq!(starts, [10_000, 10_500]);
    }

    #[test]
    fn an_elapsed_charge_is_reusable_after_the_server_buffer() {
        let mut scene = setup();
        update(&mut scene, ONE, 1).unwrap();

        pass(&mut scene, 2_999);
        assert_eq!(check(&scene, ONE), Err(ShareCdError::Cooling(ONE.0)));
        pass(&mut scene, 1);

        assert_eq!(check(&scene, ONE), Ok(()));
    }

    #[test]
    fn a_one_charge_update_overwrites_the_last() {
        let mut scene = setup();
        update(&mut scene, ONE, 1).unwrap();
        pass(&mut scene, 1_000);

        update(&mut scene, ONE, 0).unwrap();

        let last = ShareCharge {
            index: 0,
            start_ms: 11_000,
        };
        assert_eq!(charges(&scene, ONE), [last]);
        pass(&mut scene, 20_999);
        assert_eq!(check(&scene, ONE), Err(ShareCdError::Cooling(ONE.0)));
        pass(&mut scene, 1);
        assert_eq!(check(&scene, ONE), Ok(()));
    }

    #[test]
    fn a_real_time_row_reads_the_wall_clock() {
        let mut scene = setup();

        update(&mut scene, REAL, 0).unwrap();

        assert_eq!(charges(&scene, REAL)[0].start_ms, START.0);
        pass(&mut scene, 300_999);
        assert_eq!(check(&scene, REAL), Err(ShareCdError::Cooling(REAL.0)));
        pass(&mut scene, 1);
        assert_eq!(check(&scene, REAL), Ok(()));
    }

    #[test]
    fn an_unknown_row_or_index_is_refused() {
        let mut scene = setup();

        assert_eq!(check(&scene, ShareCdId(9)), Err(ShareCdError::Unknown(9)));
        assert_eq!(
            update(&mut scene, ShareCdId(9), 0),
            Err(ShareCdError::Unknown(9))
        );
        assert_eq!(
            update(&mut scene, ONE, 2),
            Err(ShareCdError::BadIndex {
                id: ONE.0,
                index: 2
            })
        );
        assert!(charges(&scene, ONE).is_empty());
    }

    #[test]
    fn a_cleared_share_cd_passes_at_once_and_keeps_the_others() {
        let mut scene = setup();
        update(&mut scene, ONE, 0).unwrap();
        update(&mut scene, TWO, 0).unwrap();
        update(&mut scene, TWO, 1).unwrap();
        let player = scene.player;

        clear_share_cd(&mut scene.world, player, TWO);
        clear_share_cd(&mut scene.world, player, REAL);

        assert_eq!(check(&scene, TWO), Ok(()));
        assert!(charges(&scene, TWO).is_empty());
        assert_eq!(check(&scene, ONE), Err(ShareCdError::Cooling(ONE.0)));
    }

    #[test]
    fn a_check_inside_the_server_buffer_is_too_early() {
        let mut scene = setup();
        update(&mut scene, ONE, 0).unwrap();
        let player = scene.player;
        scene
            .world
            .entity_mut(player)
            .insert(PausableClock::new(999, START));

        assert_eq!(check(&scene, ONE), Err(ShareCdError::TooEarly(ONE.0)));
    }
}
