//! Official `PlayerSceneComp`'s area play type: the climate or regional panel the client shows.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AreaPlayInfoNotify, AreaPlayType};

use crate::config::WorldSceneConfig;

/// Official `getLastPlayType` for `detail_play_type`, filled by the seam; 0 without it.
#[derive(Resource, Clone, Copy)]
pub struct LastRegionalPlayType(pub fn(&World, Entity) -> u32);

/// Official `RegionalPlayStatusChangeEvent` as `onRegionalPlayStatusChange` reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionalPlayStatus {
    pub enabled: bool,
    pub in_region: bool,
    /// The play is the player's last one.
    pub is_last: bool,
}

/// Official `last_area_play_type_`, saved with the presence part.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AreaPlay {
    #[default]
    None,
    Climate,
    RegionalPlay,
}

impl AreaPlay {
    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Climate => 1,
            Self::RegionalPlay => 2,
        }
    }

    /// An unknown saved code reads as `None`.
    pub const fn from_code(code: u32) -> Self {
        match code {
            1 => Self::Climate,
            2 => Self::RegionalPlay,
            _ => Self::None,
        }
    }

    const fn wire(self) -> AreaPlayType {
        match self {
            Self::None => AreaPlayType::NONE,
            Self::Climate => AreaPlayType::CLIMATE,
            Self::RegionalPlay => AreaPlayType::REGIONAL_PLAY,
        }
    }

    /// An enabled play takes the panel in its region or over none; only the last one clears it.
    const fn after_regional_play(self, status: RegionalPlayStatus) -> Option<Self> {
        match (status.enabled, self) {
            (true, Self::None) => Some(Self::RegionalPlay),
            (true, _) if status.in_region => Some(Self::RegionalPlay),
            (false, Self::RegionalPlay) if status.is_last => Some(Self::None),
            _ => None,
        }
    }

    /// Official `onChangeClimateArea`: any climate area sets `Climate`, and its notify goes again.
    const fn after_climate_area(self, area_type: u32) -> Option<Self> {
        if area_type == 0 {
            return None;
        }

        Some(Self::Climate)
    }

    /// Official `onChangeClimateType`: only a held `Climate` falls back on the `Normal` type.
    const fn after_climate_type(self, climate_type: u32) -> Option<Self> {
        match (self, climate_type) {
            (_, 1..) => Some(Self::Climate),
            (Self::Climate, 0) => Some(Self::None),
            _ => None,
        }
    }
}

/// Official `onRegionalPlayStatusChange`.
pub fn on_regional_play_status(world: &mut World, player: Entity, status: RegionalPlayStatus) {
    let held = held(world, player);
    if let Some(play) = held.after_regional_play(status) {
        store_and_notify(world, player, play);
    }
}

pub fn on_climate_area_changed(world: &mut World, player: Entity, area_type: u32) {
    let held = held(world, player);
    if let Some(play) = held.after_climate_area(area_type) {
        store_and_notify(world, player, play);
    }
}

pub fn on_climate_type_changed(world: &mut World, player: Entity, climate_type: u32) {
    let held = held(world, player);
    if let Some(play) = held.after_climate_type(climate_type) {
        store_and_notify(world, player, play);
    }
}

/// Official `notifyAreaPlayData`, also sent in the login burst.
pub fn notify_area_play(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let play = held(world, player);
    let detail = match play {
        AreaPlay::RegionalPlay => world
            .get_resource::<LastRegionalPlayType>()
            .map_or(0, |read| (read.0)(world, player)),
        AreaPlay::None | AreaPlay::Climate => 0,
    };
    let notify = AreaPlayInfoNotify {
        area_play_type: play.wire(),
        detail_play_type: detail,
        ..AreaPlayInfoNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// With `climate_meter` off no climate event clears a saved `Climate`, so a spawn drops it.
pub(crate) fn drop_saved_climate(world: &mut World, player: Entity) {
    let meter_on = world.resource::<WorldSceneConfig>().climate_meter;
    if !meter_on && held(world, player) == AreaPlay::Climate {
        world.entity_mut(player).insert(AreaPlay::None);
    }
}

fn held(world: &World, player: Entity) -> AreaPlay {
    world.get::<AreaPlay>(player).copied().unwrap_or_default()
}

fn store_and_notify(world: &mut World, player: Entity, play: AreaPlay) {
    world.entity_mut(player).insert(play);
    notify_area_play(world, player);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    const COLD: u32 = 1;

    #[test]
    fn a_climate_area_sets_the_climate_play_even_when_held() {
        for held in [AreaPlay::None, AreaPlay::Climate, AreaPlay::RegionalPlay] {
            assert_eq!(held.after_climate_area(COLD), Some(AreaPlay::Climate));
            assert_eq!(held.after_climate_area(0), None);
        }
    }

    #[test]
    fn a_climate_type_sets_the_climate_play_and_normal_clears_only_a_held_one() {
        assert_eq!(
            AreaPlay::None.after_climate_type(COLD),
            Some(AreaPlay::Climate)
        );
        assert_eq!(
            AreaPlay::RegionalPlay.after_climate_type(COLD),
            Some(AreaPlay::Climate)
        );
        assert_eq!(
            AreaPlay::Climate.after_climate_type(0),
            Some(AreaPlay::None)
        );
        assert_eq!(AreaPlay::None.after_climate_type(0), None);
        assert_eq!(AreaPlay::RegionalPlay.after_climate_type(0), None);
    }

    fn status(enabled: bool, in_region: bool, is_last: bool) -> RegionalPlayStatus {
        RegionalPlayStatus {
            enabled,
            in_region,
            is_last,
        }
    }

    #[test]
    fn an_enabled_regional_play_takes_the_panel_in_region_or_over_none() {
        let plays = [AreaPlay::None, AreaPlay::Climate, AreaPlay::RegionalPlay];
        for held in plays {
            let inside = held.after_regional_play(status(true, true, true));
            assert_eq!(inside, Some(AreaPlay::RegionalPlay), "{held:?}");
        }

        let outside = status(true, false, false);
        assert_eq!(
            AreaPlay::None.after_regional_play(outside),
            Some(AreaPlay::RegionalPlay)
        );
        assert_eq!(AreaPlay::Climate.after_regional_play(outside), None);
        assert_eq!(AreaPlay::RegionalPlay.after_regional_play(outside), None);
    }

    #[test]
    fn only_the_last_regional_play_ending_clears_its_panel() {
        let last = status(false, true, true);
        let other = status(false, true, false);

        assert_eq!(
            AreaPlay::RegionalPlay.after_regional_play(last),
            Some(AreaPlay::None)
        );
        assert_eq!(AreaPlay::RegionalPlay.after_regional_play(other), None);
        assert_eq!(AreaPlay::Climate.after_regional_play(last), None);
        assert_eq!(AreaPlay::None.after_regional_play(last), None);
    }

    #[test]
    fn the_regional_play_panel_carries_the_last_play_type() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .insert_resource(LastRegionalPlayType(|_, _| 2600));

        on_regional_play_status(&mut harness.world, owner, status(true, true, true));
        on_climate_type_changed(&mut harness.world, owner, COLD);

        let sent = harness.sent::<AreaPlayInfoNotify>();
        let panels: Vec<_> = sent
            .iter()
            .map(|(_, notify)| (notify.area_play_type, notify.detail_play_type))
            .collect();
        assert_eq!(
            panels,
            [
                (AreaPlayType::REGIONAL_PLAY, 2600),
                (AreaPlayType::CLIMATE, 0)
            ]
        );
    }

    #[test]
    fn the_codes_follow_the_official_area_play_types() {
        let plays = [AreaPlay::None, AreaPlay::Climate, AreaPlay::RegionalPlay];
        let wire = [
            AreaPlayType::NONE,
            AreaPlayType::CLIMATE,
            AreaPlayType::REGIONAL_PLAY,
        ];
        for (play, wire) in plays.into_iter().zip(wire) {
            assert_eq!(play.code(), wire.0 as u32);
            assert_eq!(AreaPlay::from_code(play.code()), play);
        }
        assert_eq!(AreaPlay::from_code(7), AreaPlay::None);
    }

    #[test]
    fn a_climate_type_change_stores_the_play_and_notifies_the_player() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        on_climate_type_changed(&mut harness.world, owner, COLD);
        on_climate_type_changed(&mut harness.world, owner, 0);
        on_climate_type_changed(&mut harness.world, owner, 0);

        assert_eq!(harness.world.get::<AreaPlay>(owner), Some(&AreaPlay::None));
        let sent = harness.sent::<AreaPlayInfoNotify>();
        let plays: Vec<_> = sent
            .iter()
            .map(|(_, notify)| notify.area_play_type)
            .collect();
        assert_eq!(plays, [AreaPlayType::CLIMATE, AreaPlayType::NONE]);
        assert!(
            sent.iter()
                .all(|(to, _)| *to == Recipient::Player(harness.owner))
        );
    }

    #[test]
    fn with_the_meter_off_a_spawn_drops_only_a_saved_climate_play() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);

        harness.world.entity_mut(owner).insert(AreaPlay::Climate);
        drop_saved_climate(&mut harness.world, owner);
        assert_eq!(held(&harness.world, owner), AreaPlay::None);

        harness
            .world
            .entity_mut(owner)
            .insert(AreaPlay::RegionalPlay);
        drop_saved_climate(&mut harness.world, owner);
        assert_eq!(held(&harness.world, owner), AreaPlay::RegionalPlay);
    }

    #[test]
    fn with_the_meter_on_a_spawn_keeps_a_saved_climate_play() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness
            .world
            .resource_mut::<WorldSceneConfig>()
            .climate_meter = true;
        harness.world.entity_mut(owner).insert(AreaPlay::Climate);

        drop_saved_climate(&mut harness.world, owner);

        assert_eq!(held(&harness.world, owner), AreaPlay::Climate);
    }

    #[test]
    fn a_climate_area_of_no_type_leaves_the_play_unsent() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        on_climate_area_changed(&mut harness.world, owner, 0);

        assert_eq!(held(&harness.world, owner), AreaPlay::None);
        assert!(harness.sent::<AreaPlayInfoNotify>().is_empty());
    }
}
