//! Official `ElectroherculesBattleGallery`: a Lua success settles the level's finish time.

use open_shen_ecs::prelude::*;
use open_shen_types::Retcode;

use crate::gallery::kinds::{GalleryKind, GalleryKindDef};
use crate::gallery::{Gallery, SettleDetail, StopReason};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::ElectroherculesBattle,
    init,
    can_start: None,
    on_start: Some(on_start),
    on_stop: None,
    on_player_enter: None,
    fill_info: None,
    settle_detail: Some(settle_detail),
    update_score: None,
    on_avatar_died: None,
};

/// On the gallery entity: official `initDetailInfo`'s level and the start's scene time.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ElectroherculesBattle {
    pub stage_id: u32,
    pub level_id: u32,
    pub difficulty: u32,
    start_ms: u64,
}

/// Official `GalleryElectroherculesBattleSettleEvent`'s payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElectroherculesSettle {
    pub stage_id: u32,
    pub level_id: u32,
    /// Whole seconds from the start, rounded up.
    pub finish_time: u32,
}

/// Official `initDetailInfo`, on the prepared gallery before its Lua start.
pub fn init_detail(
    world: &mut World,
    gallery: Entity,
    stage_id: u32,
    level_id: u32,
    difficulty: u32,
) -> Result<(), Retcode> {
    let mut battle = world
        .get_mut::<ElectroherculesBattle>(gallery)
        .ok_or(Retcode::FAIL)?;
    battle.stage_id = stage_id;
    battle.level_id = level_id;
    battle.difficulty = difficulty;

    Ok(())
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world
        .entity_mut(gallery)
        .insert(ElectroherculesBattle::default());
    Ok(())
}

fn on_start(world: &mut World, gallery: Entity) {
    let now = scene_ms(world, gallery);
    if let Some(mut battle) = world.get_mut::<ElectroherculesBattle>(gallery) {
        battle.start_ms = now;
    }
}

fn scene_ms(world: &World, gallery: Entity) -> u64 {
    let scene = world.get::<Gallery>(gallery).map(|held| held.scene);
    let clock = scene.and_then(|scene| world.get::<PausableClock>(scene));

    clock.map_or(0, PausableClock::now_ms)
}

/// Official settles only a Lua success; its finish time is rounded up to the second.
fn settle_detail(world: &World, gallery: Entity, reason: StopReason) -> SettleDetail {
    if reason != StopReason::LuaSuccess {
        return SettleDetail::None;
    }
    let Some(battle) = world.get::<ElectroherculesBattle>(gallery) else {
        return SettleDetail::None;
    };
    let elapsed_ms = scene_ms(world, gallery).saturating_sub(battle.start_ms);
    let finish_time = u32::try_from(elapsed_ms.div_ceil(1000)).unwrap_or(u32::MAX);

    SettleDetail::Electrohercules(ElectroherculesSettle {
        stage_id: battle.stage_id,
        level_id: battle.level_id,
        finish_time,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::GallerySettled;
    use crate::gallery::{prepare_for, start_for, stop};
    use crate::testing::*;

    fn run(harness: &mut Harness, played: Duration, reason: StopReason) -> SettleDetail {
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = prepare_for(&mut harness.world, scene, ELECTROHERCULES, vec![OWNER]);
        let gallery = gallery.unwrap();
        init_detail(&mut harness.world, gallery, 2, 16, 1).unwrap();
        start_for(&mut harness.world, scene, ELECTROHERCULES, vec![OWNER]).unwrap();
        harness.settle();
        harness.advance(played);

        stop(&mut harness.world, gallery, reason, false);
        harness.settle();
        let settled = harness.events::<GallerySettled>();
        settled[0].result.detail.clone()
    }

    #[test]
    fn a_lua_success_settles_its_level_and_rounded_up_finish_time() {
        let mut harness = Harness::new();

        let detail = run(
            &mut harness,
            Duration::from_millis(41_200),
            StopReason::LuaSuccess,
        );

        let settle = ElectroherculesSettle {
            stage_id: 2,
            level_id: 16,
            finish_time: 42,
        };
        assert_eq!(detail, SettleDetail::Electrohercules(settle));
    }

    #[test]
    fn any_other_stop_settles_nothing() {
        let mut harness = Harness::new();

        let detail = run(&mut harness, Duration::from_secs(10), StopReason::LuaFail);

        assert_eq!(detail, SettleDetail::None);
    }
}
