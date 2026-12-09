//! Enum arguments as `Choice`s, and the value back from the name a choice parsed to.

use open_shen_commands::ArgType;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_proto::game::{GCGDiceSideType, GCGLevelType};
use open_shen_types::{ItemLimitType, shared_prefix};
use open_shen_world_group::consts::EventType;
use open_shen_world_scene::weather::ClimateType;

/// The hand list's name for `PAIMON`, which players know the die by.
const OMNI: &str = "OMNI";
/// `PlayerProp` names leave out the client's `PROP_`.
const PROP_PREFIX: &str = "PROP_";

/// `player_level` or `PROP_PLAYER_LEVEL`.
pub fn player_prop() -> ArgType {
    let names: Vec<String> = PlayerProp::ALL
        .iter()
        .map(|prop| format!("{PROP_PREFIX}{}", prop.name()))
        .collect();

    choice(&names)
}

pub fn player_prop_of(choice: &str) -> Option<PlayerProp> {
    let bare = choice.strip_prefix(PROP_PREFIX).unwrap_or(choice);
    PlayerProp::from_name(bare)
}

/// `sunny` or `CLIMATE_SUNNY`; never `CLIMATE_NONE`.
pub fn climate() -> ArgType {
    let names: Vec<&str> = (1..).map_while(|code| ClimateType(code).name()).collect();
    choice(&names)
}

pub fn climate_of(choice: &str) -> Option<ClimateType> {
    ClimateType::from_name(choice).filter(|climate| *climate != ClimateType::NONE)
}

/// `quest_start` or `EVENT_QUEST_START`; never `EVENT_NONE`.
pub fn event() -> ArgType {
    let names: Vec<&str> = offered_events().map(EventType::lua_name).collect();
    choice(&names)
}

pub fn event_of(choice: &str) -> Option<EventType> {
    offered_events().find(|event| event.lua_name() == choice)
}

/// `boss`, never `NONE`.
pub fn gcg_level_type() -> ArgType {
    let names: Vec<&str> = GCGLevelType::all()
        .iter()
        .filter(|level_type| **level_type != GCGLevelType::NONE)
        .filter_map(|level_type| level_type.short_name())
        .collect();

    choice(&names)
}

pub fn gcg_level_type_of(choice: &str) -> Option<GCGLevelType> {
    GCGLevelType::from_name(choice).filter(|level_type| *level_type != GCGLevelType::NONE)
}

/// `pyro`, and `omni` beside `paimon`; never `INVALID`.
pub fn gcg_die() -> ArgType {
    let mut names: Vec<&str> = GCGDiceSideType::all()
        .iter()
        .filter(|side| **side != GCGDiceSideType::INVALID)
        .filter_map(|side| side.short_name())
        .collect();
    names.push(OMNI);

    choice(&names)
}

pub fn gcg_die_of(choice: &str) -> Option<GCGDiceSideType> {
    if choice.eq_ignore_ascii_case(OMNI) {
        return Some(GCGDiceSideType::PAIMON);
    }

    GCGDiceSideType::from_name(choice).filter(|side| *side != GCGDiceSideType::INVALID)
}

/// `gm` or `GM`; never `NONE`.
pub fn item_limit_type() -> ArgType {
    let names: Vec<&str> = offered_limits().map(|(name, _)| *name).collect();
    choice(&names)
}

pub fn item_limit_type_of(choice: &str) -> Option<ItemLimitType> {
    offered_limits()
        .find(|(name, _)| *name == choice)
        .map(|(_, limit)| *limit)
}

/// Names that share a prefix take it optional, as `from_name` does for generated enums.
fn choice<S: AsRef<str>>(names: &[S]) -> ArgType {
    let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
    match shared_prefix(&names) {
        "" => ArgType::choice(&names),
        prefix => ArgType::choice_prefixed(&names, prefix),
    }
}

fn offered_events() -> impl Iterator<Item = EventType> {
    EventType::ALL
        .iter()
        .copied()
        .filter(|event| *event != EventType::None)
}

fn offered_limits() -> impl Iterator<Item = &'static (&'static str, ItemLimitType)> {
    ItemLimitType::NAMED
        .iter()
        .filter(|(_, limit)| *limit != ItemLimitType::NONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A choice argument, whether a name reads back, and the prefix it takes optional.
    struct EnumChoice {
        label: &'static str,
        ty: ArgType,
        reads: fn(&str) -> bool,
        prefix: Option<&'static str>,
    }

    fn every_choice() -> [EnumChoice; 6] {
        [
            EnumChoice {
                label: "prop",
                ty: player_prop(),
                reads: |name| player_prop_of(name).is_some(),
                prefix: Some("PROP_"),
            },
            EnumChoice {
                label: "climate",
                ty: climate(),
                reads: |name| climate_of(name).is_some(),
                prefix: Some("CLIMATE_"),
            },
            EnumChoice {
                label: "event",
                ty: event(),
                reads: |name| event_of(name).is_some(),
                prefix: Some("EVENT_"),
            },
            EnumChoice {
                label: "level type",
                ty: gcg_level_type(),
                reads: |name| gcg_level_type_of(name).is_some(),
                prefix: None,
            },
            EnumChoice {
                label: "die",
                ty: gcg_die(),
                reads: |name| gcg_die_of(name).is_some(),
                prefix: None,
            },
            EnumChoice {
                label: "limit",
                ty: item_limit_type(),
                reads: |name| item_limit_type_of(name).is_some(),
                prefix: None,
            },
        ]
    }

    fn names(ty: &ArgType) -> (&[Box<str>], Option<&str>) {
        match ty {
            ArgType::Choice { names, prefix } => (names, prefix.as_deref()),
            other => panic!("not a choice: {other:?}"),
        }
    }

    #[test]
    fn every_offered_name_reads_back_and_the_shared_prefix_is_optional() {
        for choice in every_choice() {
            let (offered, prefix) = names(&choice.ty);

            assert!(!offered.is_empty(), "{}", choice.label);
            assert_eq!(prefix, choice.prefix, "{}", choice.label);
            for name in offered {
                assert!((choice.reads)(name), "{} {name}", choice.label);
            }
        }
    }

    #[test]
    fn no_choice_offers_a_none_or_invalid_variant() {
        for choice in every_choice() {
            let (offered, prefix) = names(&choice.ty);
            let bare = offered.iter().map(|name| {
                prefix
                    .and_then(|prefix| name.strip_prefix(prefix))
                    .unwrap_or(name)
            });

            for name in bare {
                assert!(!["NONE", "INVALID"].contains(&name), "{}", choice.label);
            }
        }
    }

    #[test]
    fn each_read_back_gives_the_value_and_refuses_the_empty_variant() {
        assert_eq!(
            player_prop_of("PROP_PLAYER_LEVEL"),
            Some(PlayerProp::PlayerLevel)
        );
        assert_eq!(climate_of("CLIMATE_SUNNY"), Some(ClimateType(1)));
        assert_eq!(climate_of("CLIMATE_NONE"), None);
        assert_eq!(event_of("EVENT_QUEST_START"), Some(EventType::QuestStart));
        assert_eq!(event_of("EVENT_NONE"), None);
        assert_eq!(gcg_level_type_of("BOSS"), Some(GCGLevelType::BOSS));
        assert_eq!(gcg_level_type_of("NONE"), None);
        assert_eq!(gcg_die_of("OMNI"), Some(GCGDiceSideType::PAIMON));
        assert_eq!(gcg_die_of("PYRO"), Some(GCGDiceSideType::PYRO));
        assert_eq!(gcg_die_of("INVALID"), None);
        assert_eq!(item_limit_type_of("GM"), Some(ItemLimitType::GM));
        assert_eq!(item_limit_type_of("NONE"), None);
    }
}
