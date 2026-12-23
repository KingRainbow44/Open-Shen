pub(super) mod equip;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::fetter::AvatarFetter;
use open_shen_player_core::avatar::{self, AvatarCore, AvatarDepots, DepotState};
use open_shen_resources::AvatarIdentityType;
use open_shen_types::{AvatarId, ElementType};

use super::{Cx, crossed, id_set};
use crate::api::Step;
use crate::input::WatcherEvent;
use crate::state::WatcherConfig;
use equip::raise_to;

/// P0 the adventure rank to reach.
pub(super) fn player_level(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::LevelUp { old, new } = *event else {
        return None;
    };
    crossed(old, new, config.param(0)?).then_some(Step::Add(1))
}

pub(super) fn player_level_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let level = cx.world.get::<PlayerLevel>(cx.player)?.0;
    (cx.cur == 0 && level >= config.param(0)?).then_some(Step::Add(1))
}

/// P0 an avatar level.
///
/// Its refresh counts avatars at it.
pub(super) fn avatar_upgrade(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::AvatarLevelUp { old, new } = *event else {
        return None;
    };
    crossed(old, new, config.param(0)?).then_some(Step::Add(1))
}

pub(super) fn avatar_upgrade_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let level = config.param(0)?;
    Some(Step::Max(count_avatars(cx, |_, core| core.level >= level)))
}

/// Recovered, assumed: no params, each level any avatar gains adds one.
pub(super) fn any_avatar_upgrade_level(
    _: &Cx,
    _: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::AvatarLevelUp { old, new } = *event else {
        return None;
    };
    let gained = new.saturating_sub(old);

    (gained > 0).then_some(Step::Add(gained))
}

/// P0 a promote level, the main character counted too.
pub(super) fn avatar_promote(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::AvatarPromoted { old, new, .. } = *event else {
        return None;
    };
    crossed(old, new, config.param(0)?).then_some(Step::Add(1))
}

pub(super) fn avatar_promote_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let promote_level = config.param(0)?;
    let count = count_avatars(cx, |_, core| core.promote_level >= promote_level);

    Some(Step::Max(count))
}

/// P0 a promote level, p1 an element code.
pub(super) fn avatar_promote_excluding_player(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::AvatarPromoted { old, new, element } = *event else {
        return None;
    };
    let counts = element == Some(config.param(1)?) && crossed(old, new, config.param(0)?);

    counts.then_some(Step::Add(1))
}

/// Corrects progress to the non-main formal avatars of p1 at p0 or above.
pub(super) fn avatar_promote_excluding_player_refresh(
    cx: &Cx,
    config: &WatcherConfig,
) -> Option<Step> {
    let (promote_level, element) = (config.param(0)?, config.param(1)?);
    let count = count_avatars(cx, |entity, core| {
        core.promote_level >= promote_level && non_main_element(cx.world, entity) == Some(element)
    });

    Some(Step::Set(count))
}

/// The energy skill's element, `None` for the main character.
pub(crate) fn non_main_element(world: &World, avatar: Entity) -> Option<u32> {
    let tables = world.resource::<GameData>().0.clone();
    let tables = tables.avatar();
    let row = tables.avatars.get(world.get::<Avatar>(avatar)?.avatar_id)?;
    if row.avatar_identity_type == AvatarIdentityType::Master {
        return None;
    }

    Some(cur_element(world, avatar))
}

/// The current depot's energy skill element, else 0.
pub(crate) fn cur_element(world: &World, avatar: Entity) -> u32 {
    let tables = world.resource::<GameData>().0.clone();
    let tables = tables.avatar();
    let depot = world
        .get::<AvatarDepots>(avatar)
        .and_then(|depots| tables.skill_depots.get(depots.current));
    let skill = depot.and_then(|depot| tables.skills.get(depot.energy_skill));
    let element = skill.map_or(ElementType::None, |skill| skill.cost_elem_type);

    element.code()
}

/// Filter type codes, read from an `OBTAIN_AVATAR` watcher's p0.
const AVATAR_FILTER_AVATAR_ID: u32 = 1;
const AVATAR_FILTER_WEAPON_TYPE: u32 = 2;
const AVATAR_FILTER_ELEMENT_TYPE: u32 = 3;
pub(crate) const AVATAR_FILTER_TYPES: [u32; 3] = [
    AVATAR_FILTER_AVATAR_ID,
    AVATAR_FILTER_WEAPON_TYPE,
    AVATAR_FILTER_ELEMENT_TYPE,
];

/// 0 for an avatar id the player has no formal avatar of.
pub(crate) fn avatar_filter_param(
    world: &World,
    player: Entity,
    avatar_id: AvatarId,
    filter_type: u32,
) -> u32 {
    let Some(formal) = avatar::by_id(world, player, avatar_id) else {
        return 0;
    };

    let data = world.resource::<GameData>().0.clone();
    let row = data.avatar().avatars.get(avatar_id);

    match filter_type {
        AVATAR_FILTER_AVATAR_ID => avatar_id.0,
        AVATAR_FILTER_WEAPON_TYPE => row.map_or(0, |row| row.weapon_type.code()),
        AVATAR_FILTER_ELEMENT_TYPE => cur_element(world, formal),
        _ => 0,
    }
}

/// P0 the filter type, p1 the value, assuming p0 comes first.
pub(super) fn obtain_avatar(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::AvatarObtained { avatar_id, weapon_type, element } = *event else {
        return None;
    };
    // A filter type it does not know reads 0.
    let filter_param = match config.param(0)? {
        AVATAR_FILTER_AVATAR_ID => avatar_id.0,
        AVATAR_FILTER_WEAPON_TYPE => weapon_type,
        AVATAR_FILTER_ELEMENT_TYPE => element,
        _ => 0,
    };

    (filter_param == config.param(1)?).then_some(Step::Add(1))
}

/// P0 the element to change to.
pub(super) fn element_type_change(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ElementTypeChanged { element } = *event else {
        return None;
    };
    (element == config.param(0)?).then_some(Step::Add(1))
}

/// P0 the cities, empty any.
pub(super) fn avatar_expedition(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ExpeditionFinished { city_id } = *event else {
        return None;
    };
    let cities = id_set(config, 0);

    (cities.is_empty() || cities.contains(&city_id)).then_some(Step::Add(1))
}

/// Every avatar sent out.
pub(super) fn start_avatar_expedition(
    _: &Cx,
    _: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    matches!(event, WatcherEvent::ExpeditionStarted).then_some(Step::Add(1))
}

/// Two sources or fewer raise nothing.
const SHIELD_SOURCE_FLOOR: u32 = 2;

/// P0 the fewest shield abilities one avatar holds at once.
pub(super) fn shield_source_num(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ShieldSourceNumUpdated { source_num } = *event else {
        return None;
    };
    let counts = source_num > SHIELD_SOURCE_FLOOR && source_num >= config.param(0)?;

    counts.then_some(Step::Add(1))
}

/// A level-up reruns the refresh.
pub(super) fn fetter_level_avatar_num(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::FetterLevelUpdated = event else {
        return None;
    };
    fetter_level_avatar_num_refresh(cx, config)
}

/// The formal avatars at friendship p0 or above.
pub(super) fn fetter_level_avatar_num_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let level = config.param(0)?;
    let count = count_avatars(cx, |entity, _| {
        let fetter = cx.world.get::<AvatarFetter>(entity);
        fetter.is_some_and(|fetter| fetter.level >= level)
    });

    Some(Step::Set(count))
}

pub(super) fn upgrade_talent(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    match event {
        WatcherEvent::SkillUpgraded => Some(Step::Add(1)),
        WatcherEvent::SkillLevelsSet => upgrade_talent_refresh(cx, config),
        _ => None,
    }
}

/// Every level past the first of the formal avatars' skills and core proud skills.
pub(super) fn upgrade_talent_refresh(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    let mut query = cx.world.try_query::<(Entity, &Avatar, &AvatarDepots)>()?;
    let mut total = 0u32;
    for (entity, avatar, depots) in query.iter(cx.world) {
        if avatar::by_id(cx.world, cx.player, avatar.avatar_id) != Some(entity) {
            continue;
        }
        let levels = depots.depots.values().map(levels_past_first);
        total = levels.fold(total, u32::saturating_add);
    }

    raise_to(cx, total)
}

/// The skill and depot totals.
///
/// The core proud skill's level is the talent count.
fn levels_past_first(depot: &DepotState) -> u32 {
    let talents = u32::try_from(depot.talents.len()).unwrap_or(u32::MAX);
    let skills = depot
        .skill_levels
        .values()
        .map(|level| level.saturating_sub(1));

    skills.fold(talents.saturating_sub(1), u32::saturating_add)
}

/// Formal avatars only: the roster hides trial and other players' avatars.
pub(super) fn count_avatars(cx: &Cx, holds: impl Fn(Entity, &AvatarCore) -> bool) -> u32 {
    let Some(mut query) = cx.world.try_query::<(Entity, &Avatar, &AvatarCore)>() else {
        return 0;
    };

    let mut count = 0;
    for (entity, avatar, core) in query.iter(cx.world) {
        let formal = avatar::by_id(cx.world, cx.player, avatar.avatar_id) == Some(entity);
        if formal && holds(entity, core) {
            count += 1;
        }
    }

    count
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_player_core::avatar::fetter::AvatarFetter;
    use open_shen_player_core::avatar::{self, AvatarCore, AvatarDepots, DepotState, TalentId};
    use open_shen_player_core::event::PlayerEventKind;
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::{AvatarId, Guid, SkillDepotId, SkillId, WeaponType};

    use crate::input::WatcherEvent;
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{BOWMAN, FIRE, Harness, SWORDSMAN, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Investigation, 1);

    #[test]
    fn any_avatar_upgrade_level_adds_every_level_any_avatar_gains() {
        let mut harness = Harness::new();
        let bowman = harness.field(BOWMAN);
        let swordsman = harness.field(SWORDSMAN);
        let watcher = config(
            WatcherTriggerType::AnyAvatarUpgradeLevel,
            ["", "", "", "", ""],
            20,
        );
        harness.add(ID, &watcher);

        for (guid, old_level, new_level) in [(bowman, 1, 5), (swordsman, 10, 12), (bowman, 5, 5)] {
            harness.emit(PlayerEventKind::AvatarLevelUp { guid, old_level, new_level });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 6);
    }

    #[test]
    fn player_level_steps_once_when_the_rank_is_crossed() {
        let mut harness = Harness::new();
        let watcher = config(WatcherTriggerType::PlayerLevel, ["8", "", "", "", ""], 1);
        harness.add(ID, &watcher);

        harness.level_up(1, 5);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.level_up(5, 9);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn player_level_refresh_finishes_a_watcher_added_above_the_rank() {
        let mut harness = Harness::new();
        harness.set_level(10);

        harness.add(
            ID,
            &config(WatcherTriggerType::PlayerLevel, ["8", "", "", "", ""], 1),
        );

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    fn avatar(harness: &Harness, avatar_id: AvatarId) -> (Entity, Guid) {
        let entity = avatar::by_id(&harness.world, harness.player, avatar_id).unwrap();
        (entity, harness.world.get::<ObjectGuid>(entity).unwrap().0)
    }

    fn promote(harness: &mut Harness, guid: Guid, promote_level: u32) {
        harness.emit(PlayerEventKind::AvatarPromoted { guid, promote_level });
    }

    fn excluding_player(promote_level: &str, element: &str) -> crate::WatcherConfig {
        config(
            WatcherTriggerType::AvatarPromoteExcludingPlayer,
            [promote_level, element, "", "", ""],
            1,
        )
    }

    #[test]
    fn a_promotion_of_the_element_counts_unless_it_is_the_main_character_s() {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);
        harness.obtain_avatar(SWORDSMAN);
        let (_, bowman) = avatar(&harness, BOWMAN);
        let (_, swordsman) = avatar(&harness, SWORDSMAN);
        let water = WatcherId::new(WatcherKind::Investigation, 2);
        harness.add(ID, &excluding_player("2", &FIRE.to_string()));
        harness.add(water, &excluding_player("2", "2"));

        promote(&mut harness, bowman, 1);
        promote(&mut harness, swordsman, 2);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        promote(&mut harness, bowman, 2);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(water).unwrap().cur, 0);
    }

    #[test]
    fn the_excluding_player_refresh_counts_the_non_main_avatars_promoted_far_enough() {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);
        harness.obtain_avatar(SWORDSMAN);
        for avatar_id in [BOWMAN, SWORDSMAN] {
            let (entity, _) = avatar(&harness, avatar_id);
            harness
                .world
                .get_mut::<AvatarCore>(entity)
                .unwrap()
                .promote_level = 3;
        }

        let higher = WatcherId::new(WatcherKind::Investigation, 2);

        harness.add(ID, &excluding_player("3", &FIRE.to_string()));
        harness.add(higher, &excluding_player("4", &FIRE.to_string()));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(higher).unwrap().cur, 0);
    }

    fn befriend(harness: &mut Harness, avatar_id: AvatarId, level: u32) -> Guid {
        let (entity, guid) = avatar(harness, avatar_id);
        harness.world.get_mut::<AvatarFetter>(entity).unwrap().level = level;

        guid
    }

    #[test]
    fn fetter_level_avatar_num_counts_avatars_at_its_level_on_add_and_on_a_level_up() {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);
        harness.obtain_avatar(SWORDSMAN);
        befriend(&mut harness, BOWMAN, 10);
        let watcher = config(
            WatcherTriggerType::FetterLevelAvatarNum,
            ["10", "", "", "", ""],
            4,
        );

        harness.add(ID, &watcher);
        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        let guid = befriend(&mut harness, SWORDSMAN, 9);
        harness.emit(PlayerEventKind::FetterLevelUp { guid, level: 9 });
        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        let guid = befriend(&mut harness, SWORDSMAN, 10);
        harness.emit(PlayerEventKind::FetterLevelUp { guid, level: 10 });

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    fn obtain(filter_type: &str, value: &str) -> crate::WatcherConfig {
        config(
            WatcherTriggerType::ObtainAvatar,
            [filter_type, value, "", "", ""],
            1,
        )
    }

    #[test]
    fn obtain_avatar_counts_an_avatar_whose_filter_param_matches() {
        let mut harness = Harness::new();
        let bow = WatcherId::new(WatcherKind::Investigation, 2);
        let fire = WatcherId::new(WatcherKind::Investigation, 3);
        let other = WatcherId::new(WatcherKind::Investigation, 4);
        harness.add(ID, &obtain("1", &BOWMAN.0.to_string()));
        harness.add(bow, &obtain("2", &WeaponType::Bow.code().to_string()));
        harness.add(fire, &obtain("3", &FIRE.to_string()));
        harness.add(other, &obtain("1", &SWORDSMAN.0.to_string()));

        harness.obtain_avatar(BOWMAN);

        for counted in [ID, bow, fire] {
            assert_eq!(harness.progress(counted).unwrap().cur, 1);
        }

        assert_eq!(harness.progress(other).unwrap().cur, 0);
    }

    #[test]
    fn obtain_avatar_reads_zero_for_an_unknown_filter_type() {
        let mut harness = Harness::new();
        let nonzero = WatcherId::new(WatcherKind::Investigation, 2);
        harness.add(ID, &obtain("4", "0"));
        harness.add(nonzero, &obtain("4", &BOWMAN.0.to_string()));

        harness.obtain_avatar(BOWMAN);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(nonzero).unwrap().cur, 0);
    }

    #[test]
    fn element_type_change_counts_a_change_to_its_element() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::ElementTypeChange,
            ["7", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        harness.feed(WatcherEvent::ElementTypeChanged { element: 8 });
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.feed(WatcherEvent::ElementTypeChanged { element: 7 });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn avatar_expedition_counts_its_cities_or_any_when_none_are_listed() {
        let mut harness = Harness::new();
        let any = WatcherId::new(WatcherKind::H5Activity, 2);
        let other = WatcherId::new(WatcherKind::H5Activity, 3);
        let expedition = |cities| {
            config(
                WatcherTriggerType::AvatarExpedition,
                [cities, "", "", "", ""],
                9,
            )
        };

        harness.add(ID, &expedition("3"));
        harness.add(any, &expedition(""));
        harness.add(other, &expedition("1;2"));

        harness.feed(WatcherEvent::ExpeditionFinished { city_id: 3 });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(any).unwrap().cur, 1);
        assert_eq!(harness.progress(other).unwrap().cur, 0);
    }

    #[test]
    fn start_avatar_expedition_counts_every_start() {
        let mut harness = Harness::new();
        harness.add(
            ID,
            &config(
                WatcherTriggerType::StartAvatarExpedition,
                ["", "", "", "", ""],
                3,
            ),
        );
        let started = PlayerEventKind::ExpeditionStarted { guid: Guid(1), expedition_id: 1001 };

        harness.emit(started.clone());
        harness.emit(started);
        harness.feed(WatcherEvent::ExpeditionFinished { city_id: 1 });

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn shield_source_num_counts_an_add_reaching_its_count_above_two() {
        let mut harness = Harness::new();
        let low = WatcherId::new(WatcherKind::Investigation, 2);
        let shields = |count| {
            config(
                WatcherTriggerType::ShieldSourceNum,
                [count, "", "", "", ""],
                9,
            )
        };

        harness.add(ID, &shields("4"));
        harness.add(low, &shields("1"));

        for source_num in [1, 2, 3, 4, 4] {
            harness.feed(WatcherEvent::ShieldSourceNumUpdated { source_num });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
        assert_eq!(harness.progress(low).unwrap().cur, 3);
    }

    #[test]
    fn upgrade_talent_counts_each_skill_level_up() {
        let mut harness = Harness::new();
        harness.add(
            ID,
            &config(WatcherTriggerType::UpgradeTalent, ["", "", "", "", ""], 3),
        );

        harness.feed(WatcherEvent::SkillUpgraded);
        harness.feed(WatcherEvent::SkillUpgraded);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    fn depot(skill_levels: &[u32], talents: u32) -> DepotState {
        DepotState {
            skill_levels: (1..)
                .map(SkillId)
                .zip(skill_levels.iter().copied())
                .collect(),
            talents: (1..=talents).map(TalentId).collect(),
            ..DepotState::default()
        }
    }

    fn set_depots(harness: &mut Harness, avatar_id: AvatarId, depots: Vec<DepotState>) {
        let (entity, _) = avatar(harness, avatar_id);
        let mut held = harness.world.get_mut::<AvatarDepots>(entity).unwrap();
        held.depots = (1..).map(SkillDepotId).zip(depots).collect();
    }

    #[test]
    fn setting_skill_levels_credits_only_the_highest_total_reached() {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);
        set_depots(&mut harness, BOWMAN, vec![depot(&[1, 1, 1], 0)]);
        harness.add(
            ID,
            &config(WatcherTriggerType::UpgradeTalent, ["", "", "", "", ""], 20),
        );

        let mut set = |levels: &[u32]| {
            set_depots(&mut harness, BOWMAN, vec![depot(levels, 0)]);
            harness.emit(PlayerEventKind::SkillLevelsSet);

            harness.progress(ID).unwrap().cur
        };

        assert_eq!(set(&[6, 1, 1]), 5);
        assert_eq!(set(&[1, 1, 1]), 5);
        assert_eq!(set(&[6, 1, 1]), 5);
        assert_eq!(set(&[6, 2, 3]), 8);
        harness.feed(WatcherEvent::SkillUpgraded);
        assert_eq!(harness.progress(ID).unwrap().cur, 9);
    }

    #[test]
    fn upgrade_talent_refresh_counts_every_level_past_the_first() {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);
        harness.obtain_avatar(SWORDSMAN);
        set_depots(
            &mut harness,
            BOWMAN,
            vec![depot(&[3, 1, 2], 2), depot(&[4, 0], 0)],
        );
        set_depots(&mut harness, SWORDSMAN, vec![depot(&[10], 6)]);

        harness.add(
            ID,
            &config(WatcherTriggerType::UpgradeTalent, ["", "", "", "", ""], 50),
        );

        assert_eq!(harness.progress(ID).unwrap().cur, 21);
    }
}
