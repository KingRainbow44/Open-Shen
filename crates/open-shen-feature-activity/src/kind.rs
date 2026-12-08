//! Activity kinds: hooks over the base behaviour, built in or registered by a server builder.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::mirror::SnapshotKind;
use open_shen_proto::ClientCode;
use open_shen_proto::game::activity_info::Detail;
use open_shen_resources::{ActivityCondItem, NewActivityActionType, NewActivityType, TypeName};
use open_shen_types::{GadgetId, GroupId};

use crate::ids::ActivityId;
use crate::play::PlaySettle;

/// The client the recovered type codes are read for.
pub(crate) const CLIENT_VERSION: &str = "v72";
const TYPE_FAMILY: &str = "activity_type";

/// A plain value of hooks, like `Plugin`.
///
/// Part of the plugin interface and versioned with it.
#[derive(Clone, Copy, Debug)]
pub struct ActivityKind {
    pub activity_type: NewActivityType,
    /// Before the new record's conds run their execs.
    pub on_pre_start: fn(&mut World, Entity, ActivityId),
    pub on_start: fn(&mut World, Entity, ActivityId),
    pub on_settle: fn(&mut World, Entity, ActivityId),
    /// Login of an opening record, after the login's refresh.
    pub on_login: fn(&mut World, Entity, ActivityId),
    /// Whether the kind's detail has its content closed.
    ///
    /// A login then adds no groups or watchers.
    pub content_closed: fn(&World, Entity, ActivityId) -> bool,
    /// Content closed: the common close closed the record, before its info goes out.
    pub on_content_closed: fn(&mut World, Entity, ActivityId),
    /// The daily refresh of an opening record, after the day's refresh.
    pub on_daily_refresh: fn(&mut World, Entity, ActivityId),
    /// Updates all conds after a quest, quest var, bundle or reward change, conds first.
    pub on_conds_rechecked: fn(&mut World, Entity, ActivityId),
    /// The group bundle finish event of an opening record, before the refresh.
    pub on_group_bundle_finished: fn(&mut World, Entity, ActivityId, u32),
    /// The take general reward event of an opening record: the reward gadget's group and id.
    pub on_general_reward_taken: fn(&mut World, Entity, ActivityId, GroupId, GadgetId),
    /// Asked for a cond type the base does not know.
    pub cond: fn(&World, Entity, ActivityId, &ActivityCondItem) -> Option<bool>,
    /// A cond exec only the kind runs, false when it has none.
    pub on_exec: fn(&mut World, Entity, ActivityId, NewActivityActionType) -> bool,
    pub on_play: fn(&mut World, Entity, ActivityId, &PlaySettle),
    /// After the finished set takes the watcher, before the conds.
    pub on_watcher_finished: fn(&mut World, Entity, ActivityId, u32),
    /// The reward paid and the watcher marked taken.
    pub on_watcher_reward_taken: fn(&mut World, Entity, ActivityId, u32),
    pub detail: fn(&World, Entity, ActivityId) -> Option<Detail>,
    /// Watchers the info lists before the row's.
    pub listed_watchers: fn(&World, Entity, ActivityId) -> Vec<u32>,
    /// The record's activity coins by virtual item id.
    pub coins: fn(&World, Entity, ActivityId) -> BTreeMap<u32, u32>,
    /// The snapshot kind of the avatars it lends.
    ///
    /// The base removes them at settle and drop.
    pub lends: Option<SnapshotKind>,
}

impl ActivityKind {
    /// No-op hooks: base behaviour only.
    pub const fn base(activity_type: NewActivityType) -> Self {
        Self {
            activity_type,
            on_pre_start: |_, _, _| {},
            on_start: |_, _, _| {},
            on_settle: |_, _, _| {},
            on_login: |_, _, _| {},
            content_closed: |_, _, _| false,
            on_content_closed: |_, _, _| {},
            on_daily_refresh: |_, _, _| {},
            on_conds_rechecked: |_, _, _| {},
            on_group_bundle_finished: |_, _, _, _| {},
            on_general_reward_taken: |_, _, _, _, _| {},
            cond: |_, _, _, _| None,
            on_exec: |_, _, _, _| false,
            on_play: |_, _, _, _| {},
            on_watcher_finished: |_, _, _, _| {},
            on_watcher_reward_taken: |_, _, _, _| {},
            detail: |_, _, _| None,
            listed_watchers: |_, _, _| Vec::new(),
            coins: |_, _, _| BTreeMap::new(),
            lends: None,
        }
    }
}

/// Designed kinds of this crate.
///
/// A kind with its own module adds its module and its entry here.
pub(crate) const KINDS: &[ActivityKind] = &[
    crate::activities::arena_challenge::KIND,
    crate::activities::aster::KIND,
    crate::activities::bartender::KIND,
    crate::activities::bounce_conjuring::KIND,
    crate::activities::buoyant_combat::KIND,
    crate::activities::channeller_slab::KIND,
    crate::activities::char_amusement::KIND,
    crate::activities::chess::KIND,
    crate::activities::coin_collect::KIND,
    crate::activities::crucible::KIND,
    crate::activities::crystal_link::KIND,
    crate::activities::delivery::KIND,
    crate::activities::echo_shell::KIND,
    crate::activities::effigy::KIND,
    crate::activities::effigy_v2::KIND,
    crate::activities::electrohercules::KIND,
    crate::activities::expedition::KIND,
    crate::activities::find_hilichurl::KIND,
    crate::activities::fleur_fair::KIND,
    crate::activities::fungus_fighter::KIND,
    crate::activities::gacha_activity::KIND,
    crate::activities::gear::KIND,
    crate::activities::graven_innocence::KIND,
    crate::activities::gcg_festival::AUTO_BATTLE_CARD_KIND,
    crate::activities::gcg_festival::KIND,
    crate::activities::gcg_pve::INFINITE_KIND,
    crate::activities::gcg_pve::KIND,
    crate::activities::gcg_pve::PUZZLE_KIND,
    crate::activities::hide_and_seek::KIND,
    crate::activities::instable_spray::KIND,
    crate::activities::irodori::KIND,
    crate::activities::lantern_rite::KIND,
    crate::activities::ley_line::KIND,
    crate::activities::luminance::KIND,
    crate::activities::mist_trial::KIND,
    crate::activities::music_game::KIND,
    crate::activities::photo::KIND,
    crate::activities::rogue_diary::KIND,
    crate::activities::roguelike::KIND,
    crate::activities::salesman_mp::KIND,
    crate::activities::spice::KIND,
    crate::activities::summer_time::KIND,
    crate::activities::sumo::KIND,
    crate::activities::treasure_hunt_v4::KIND,
    crate::activities::treasure_seelie::KIND,
    crate::activities::treasure_map::KIND,
    crate::activities::trial_avatar::KIND,
    crate::activities::vintage::KIND,
    crate::activities::water_spirit::KIND,
    crate::activities::winter_camp::KIND,
];

/// Kinds a server builder registered, shared by every world of the process.
#[derive(Resource, Clone, Debug, Default)]
pub struct ActivityKinds(Arc<BTreeMap<NewActivityType, ActivityKind>>);

impl ActivityKinds {
    /// `Err` names a type that is one of this crate's kinds or is registered twice.
    pub fn new(kinds: Vec<ActivityKind>) -> Result<Self, NewActivityType> {
        let mut by_type = BTreeMap::new();
        for kind in kinds {
            let built_in = KINDS
                .iter()
                .any(|own| own.activity_type == kind.activity_type);
            if built_in || by_type.insert(kind.activity_type, kind).is_some() {
                return Err(kind.activity_type);
            }
        }

        Ok(Self(Arc::new(by_type)))
    }

    pub fn get(&self, activity_type: NewActivityType) -> Option<&ActivityKind> {
        self.0.get(&activity_type)
    }
}

/// A registered kind first, then `KINDS`, else the base.
///
/// A type with no 3.4 code runs as the base.
pub(crate) fn kind_of(world: &World, activity_type: &TypeName<NewActivityType>) -> ActivityKind {
    let Some(activity_type) = activity_type.known() else {
        return ActivityKind::base(NewActivityType::General);
    };

    let registered = world.get_resource::<ActivityKinds>();
    if let Some(kind) = registered.and_then(|kinds| kinds.get(activity_type)) {
        return *kind;
    }

    let own = KINDS
        .iter()
        .find(|kind| kind.activity_type == activity_type);

    own.copied().unwrap_or(ActivityKind::base(activity_type))
}

/// The `ActivityInfo.activity_type` number: the 3.4 code, else the 7.2 client's by excel name.
pub(crate) fn client_code(
    activity_type: &TypeName<NewActivityType>,
    codes: &[ClientCode],
) -> Option<u32> {
    let name = match activity_type {
        TypeName::Known(known) => return Some(known.code()),
        TypeName::Unknown(name) => name,
    };
    let mut recovered = codes.iter();
    let code = recovered.find(|code| code.family == TYPE_FAMILY && code.name == &**name)?;

    Some(code.code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(activity_type: NewActivityType) -> ActivityKind {
        ActivityKind {
            lends: Some(SnapshotKind::ROGUE_ACTIVITY),
            ..ActivityKind::base(activity_type)
        }
    }

    #[test]
    fn a_registered_kind_is_found_before_the_base() {
        let mut world = World::new();
        let kinds = ActivityKinds::new(vec![marked(NewActivityType::SeaLamp)]).unwrap();
        world.insert_resource(kinds);

        let sea_lamp = kind_of(&world, &TypeName::Known(NewActivityType::SeaLamp));
        let other = kind_of(&world, &TypeName::Known(NewActivityType::Dig));

        assert_eq!(sea_lamp.lends, Some(SnapshotKind::ROGUE_ACTIVITY));
        assert_eq!(other.lends, None);
        assert_eq!(other.activity_type, NewActivityType::Dig);
    }

    #[test]
    fn registering_a_type_twice_is_refused() {
        let twice = vec![marked(NewActivityType::Dig), marked(NewActivityType::Dig)];
        assert_eq!(ActivityKinds::new(twice).unwrap_err(), NewActivityType::Dig);
    }

    #[test]
    fn a_post_3_4_type_carries_the_code_the_7_2_client_recovery_gives() {
        let codes = open_shen_proto::client_codes(CLIENT_VERSION);
        let later_types = [
            NewActivityType::LeyLineChallenge,
            NewActivityType::GcgPve,
            NewActivityType::GcgPveInfinite,
            NewActivityType::GcgPvePuzzle,
            NewActivityType::GcgFestival,
            NewActivityType::GcgAutoBattleCard,
            NewActivityType::TreasureHuntV4,
        ];
        for later in later_types {
            let name = TypeName::Unknown(later.excel_name().into());
            assert_eq!(client_code(&name, codes), Some(later.code()), "{later:?}");
        }
    }

    #[test]
    fn a_3_4_type_reports_its_own_code_and_a_later_one_its_recovered_code() {
        let natlan = TypeName::Unknown("NEW_ACTIVITY_NATLAN_TOUR".into());
        let recovered = ClientCode {
            family: TYPE_FAMILY,
            name: "NEW_ACTIVITY_NATLAN_TOUR",
            code: 5400,
        };

        let banner = TypeName::Known(NewActivityType::GeneralBanner);
        assert_eq!(client_code(&banner, &[]), Some(2100));
        assert_eq!(client_code(&natlan, &[]), None);
        assert_eq!(client_code(&natlan, &[recovered]), Some(5400));
    }
}
