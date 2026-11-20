//! Typed ability predicates for the kinds the server checks, and official `AbilityTargetting`.

use open_shen_types::AbilityHash;
use serde::Deserialize;
use serde_json::{Map, Value};
use tracing::debug;

use crate::binout::ability::AbilityState;
use crate::binout::ability::action::ConfigTypeName;
use crate::binout::ability::dynamic::DynamicFloat;

/// Official `AbilityTargetting`; `Unknown` holds the names 7.2 added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionTarget {
    SelfEntity,
    Caster,
    Target,
    SelfAttackTarget,
    Other,
    Applier,
    Owner,
    CurTeamAvatars,
    CurLocalAvatar,
    OriginOwner,
    Team,
    TargetOwner,
    TargetOriginOwner,
    AllPlayerAvatars,
    AllTeams,
    RemoteTeams,
    TargetTeam,
    CasterOwner,
    CasterOriginOwner,
    MpLevel,
    Vehicle,
    PropOwner,
    ApplierOriginOwner,
    Unknown,
}

impl ActionTarget {
    pub fn from_name(name: &str) -> Self {
        match name {
            "Self" => Self::SelfEntity,
            "Caster" => Self::Caster,
            "Target" => Self::Target,
            "SelfAttackTarget" => Self::SelfAttackTarget,
            "Other" => Self::Other,
            "Applier" => Self::Applier,
            "Owner" => Self::Owner,
            "CurTeamAvatars" => Self::CurTeamAvatars,
            "CurLocalAvatar" => Self::CurLocalAvatar,
            "OriginOwner" => Self::OriginOwner,
            "Team" => Self::Team,
            "TargetOwner" => Self::TargetOwner,
            "TargetOriginOwner" => Self::TargetOriginOwner,
            "AllPlayerAvatars" => Self::AllPlayerAvatars,
            "AllTeams" => Self::AllTeams,
            "RemoteTeams" => Self::RemoteTeams,
            "TargetTeam" => Self::TargetTeam,
            "CasterOwner" => Self::CasterOwner,
            "CasterOriginOwner" => Self::CasterOriginOwner,
            "MPLevel" => Self::MpLevel,
            "Vehicle" => Self::Vehicle,
            "PropOwner" => Self::PropOwner,
            // Official spells it this way.
            "ApplierOriginOnwer" => Self::ApplierOriginOwner,
            _ => Self::Unknown,
        }
    }

    /// The object's `target`, else `default` (`Self` for an action, `Target` for a predicate).
    pub(crate) fn of(object: &Map<String, Value>, default: Self) -> Self {
        object
            .get("target")
            .and_then(Value::as_str)
            .map_or(default, Self::from_name)
    }
}

/// One variant per predicate kind the server checks, as official `AbilityConfigImplMgr::init`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PredicateKind {
    And,
    Any,
    AttackTags,
    AttackType,
    CompareWithTarget,
    ElementReactionType,
    EntityTypes,
    HasAbilityState,
    HasElement,
    HasFeatureTag,
    HasShield,
    /// Starlight's `ByHealTag`, `EKFEGIIACOL` unrenamed: the heal's tag is in `healTags`.
    HealTag,
    HitElement,
    Not,
    TargetForwardAndSelfPosition,
    TargetGlobalValue,
    TargetHpRatio,
    TargetIsCaster,
    TargetIsSelf,
    TargetLayoutArea,
    UnlockTalentParam,
    Other,
}

impl PredicateKind {
    pub const COUNT: usize = Self::Other as usize + 1;

    pub const SERVER: [Self; 21] = [
        Self::And,
        Self::Any,
        Self::AttackTags,
        Self::AttackType,
        Self::CompareWithTarget,
        Self::ElementReactionType,
        Self::EntityTypes,
        Self::HasAbilityState,
        Self::HasElement,
        Self::HasFeatureTag,
        Self::HasShield,
        Self::HealTag,
        Self::HitElement,
        Self::Not,
        Self::TargetForwardAndSelfPosition,
        Self::TargetGlobalValue,
        Self::TargetHpRatio,
        Self::TargetIsCaster,
        Self::TargetIsSelf,
        Self::TargetLayoutArea,
        Self::UnlockTalentParam,
    ];

    pub fn from_type(name: &str) -> Self {
        // A pack built before 018 named it still carries the 7.2 `$type`.
        if name == "EKFEGIIACOL" {
            return Self::HealTag;
        }

        Self::SERVER
            .into_iter()
            .find(|kind| kind.type_name() == name)
            .unwrap_or(Self::Other)
    }

    pub const fn type_name(self) -> &'static str {
        match self {
            Self::And => "ByAnd",
            Self::Any => "ByAny",
            Self::AttackTags => "ByAttackTags",
            Self::AttackType => "ByAttackType",
            Self::CompareWithTarget => "ByCompareWithTarget",
            Self::ElementReactionType => "ByElementReactionType",
            Self::EntityTypes => "ByEntityTypes",
            Self::HasAbilityState => "ByHasAbilityState",
            Self::HasElement => "ByHasElement",
            Self::HasFeatureTag => "ByHasFeatureTag",
            Self::HasShield => "ByHasShield",
            Self::HealTag => "ByHealTag",
            Self::HitElement => "ByHitElement",
            Self::Not => "ByNot",
            Self::TargetForwardAndSelfPosition => "ByTargetForwardAndSelfPosition",
            Self::TargetGlobalValue => "ByTargetGlobalValue",
            Self::TargetHpRatio => "ByTargetHPRatio",
            Self::TargetIsCaster => "ByTargetIsCaster",
            Self::TargetIsSelf => "ByTargetIsSelf",
            Self::TargetLayoutArea => "ByTargetLayoutArea",
            Self::UnlockTalentParam => "ByUnlockTalentParam",
            Self::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigPredicate {
    pub kind: PredicateKind,
    pub type_name: ConfigTypeName,
    pub target: ActionTarget,
    pub params: PredicateParams,
}

/// `Invalid` keeps a server kind whose fields did not parse, so its check can refuse it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PredicateParams {
    #[default]
    None,
    Invalid,
    /// `ByAnd`, `ByAny` and `ByNot`.
    Nested(Vec<ConfigPredicate>),
    /// `isSelf` of `ByTargetIsSelf`, `isCaster` of `ByTargetIsCaster`.
    Is(bool),
    EntityTypes(EntityTypesParams),
    GlobalValue(Box<GlobalValueParams>),
    HpRatio(HpRatioParams),
    AbilityState(AbilityState),
    /// `ByHasElement`'s `element`, hashed so 7.2's extra element names compare too.
    Element(AbilityHash),
    FeatureTags(Vec<u32>),
    Shield(HasShieldType),
    TalentParam(String),
    CompareWithTarget(CompareWithTargetParams),
    LayoutArea(LayoutAreaParams),
    Forward(ForwardParams),
    /// `attackTags` of `ByAttackTags`, `healTags` of the heal tag check.
    Names(Vec<String>),
    /// `attackType`, `element` or `reactionType` of the other hit predicates.
    Name(String),
}

/// Official `RelationalOperator`, the `logic` field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RelationalOperator {
    #[default]
    Greater,
    GreaterOrEqual,
    Equal,
    Lesser,
    LesserOrEqual,
}

/// Official `RelationType`, the `compareType` field; `Unknown` never matches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RelationType {
    #[default]
    Equal,
    MoreThan,
    LessAndEqual,
    Between,
    MoreThanAndEqual,
    NoneOrEqual,
    #[serde(other)]
    Unknown,
}

/// Official `HasShieldType`; 7.2's `FrequencyShield` and `DamageShield` are `Unknown`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum HasShieldType {
    #[default]
    EliteShield,
    ElementShield,
    GlobalShield,
    All,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EntityTypesParams {
    pub entity_types: Vec<String>,
    pub reject: bool,
}

/// 7.2's `ratio` has no 3.4 meaning and is not read.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GlobalValueParams {
    pub key: String,
    pub value: DynamicFloat,
    pub max_value: DynamicFloat,
    pub force_by_caster: bool,
    pub compare_type: RelationType,
}

/// 3.4 spells the ratio `HPRatio`, 7.2 `hpRatio`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HpRatioParams {
    pub logic: RelationalOperator,
    #[serde(alias = "HPRatio")]
    pub hp_ratio: DynamicFloat,
}

/// `property` has one official value, `HPRatio`; any other never matches.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompareWithTargetParams {
    pub logic: RelationalOperator,
    pub use_owner: bool,
    pub property: String,
}

impl Default for CompareWithTargetParams {
    fn default() -> Self {
        Self {
            logic: RelationalOperator::Greater,
            use_owner: false,
            property: "HPRatio".to_owned(),
        }
    }
}

/// `areaType` is not read, as official.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LayoutAreaParams {
    pub climate_type: String,
    #[serde(rename = "areaID")]
    pub area_id: u32,
}

impl Default for LayoutAreaParams {
    fn default() -> Self {
        Self {
            climate_type: "Normal".to_owned(),
            area_id: 0,
        }
    }
}

/// `isXZ` (7.2's `PHIEPIGPOGA`) is not read, as official.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ForwardParams {
    pub logic: RelationalOperator,
    pub value: DynamicFloat,
}

/// Every object of `list` with a `$type`, nested predicate lists included.
pub(crate) fn parse_predicates(
    list: &[Value],
    intern: &mut dyn FnMut(&str) -> ConfigTypeName,
) -> Vec<ConfigPredicate> {
    let mut predicates = Vec::with_capacity(list.len());
    for value in list {
        let Some(object) = value.as_object() else {
            continue;
        };
        let name = object.get("$type").and_then(Value::as_str).unwrap_or("");
        let kind = PredicateKind::from_type(name);
        let params = match kind {
            PredicateKind::And | PredicateKind::Any | PredicateKind::Not => {
                let children = object
                    .get("predicates")
                    .and_then(Value::as_array)
                    .map_or(&[][..], Vec::as_slice);
                PredicateParams::Nested(parse_predicates(children, intern))
            }
            _ => PredicateParams::parse(kind, value),
        };
        predicates.push(ConfigPredicate {
            kind,
            type_name: intern(name),
            target: ActionTarget::of(object, ActionTarget::Target),
            params,
        });
    }
    predicates
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IsSelf {
    #[serde(default = "yes")]
    is_self: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IsCaster {
    #[serde(default = "yes")]
    is_caster: bool,
}

const fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HasAbilityState {
    #[serde(default)]
    ability_state: String,
}

#[derive(Deserialize)]
struct HasElement {
    #[serde(default)]
    element: String,
}

#[derive(Deserialize)]
struct HasFeatureTag {
    #[serde(default, rename = "featureTagIDs")]
    feature_tag_ids: Vec<u32>,
}

#[derive(Deserialize)]
struct HasShield {
    #[serde(default, rename = "type")]
    shield: HasShieldType,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttackTags {
    #[serde(default)]
    attack_tags: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HealTags {
    #[serde(default, alias = "IGECLMHPMKP")]
    heal_tags: Vec<String>,
}

/// Every 7.2 use names its field; an absent one reads official's `None` default.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HitName {
    #[serde(default = "none", alias = "element", alias = "reactionType")]
    attack_type: String,
}

fn none() -> String {
    "None".to_owned()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnlockTalentParam {
    #[serde(default)]
    talent_param: String,
}

impl PredicateParams {
    /// A server kind whose fields fail to parse is `Invalid`; `Other` is `None`.
    fn parse(kind: PredicateKind, object: &Value) -> Self {
        let parsed = match kind {
            PredicateKind::TargetIsSelf => typed(object).map(|it: IsSelf| Self::Is(it.is_self)),
            PredicateKind::TargetIsCaster => {
                typed(object).map(|it: IsCaster| Self::Is(it.is_caster))
            }
            PredicateKind::EntityTypes => typed(object).map(Self::EntityTypes),
            PredicateKind::TargetGlobalValue => {
                typed(object).map(|params| Self::GlobalValue(Box::new(params)))
            }
            PredicateKind::TargetHpRatio => typed(object).map(Self::HpRatio),
            PredicateKind::HasAbilityState => typed(object).map(|it: HasAbilityState| {
                Self::AbilityState(AbilityState::from_name(&it.ability_state))
            }),
            PredicateKind::HasElement => {
                typed(object).map(|it: HasElement| Self::Element(AbilityHash::of(&it.element)))
            }
            PredicateKind::HasFeatureTag => {
                typed(object).map(|it: HasFeatureTag| Self::FeatureTags(it.feature_tag_ids))
            }
            PredicateKind::HasShield => typed(object).map(|it: HasShield| Self::Shield(it.shield)),
            PredicateKind::UnlockTalentParam => {
                typed(object).map(|it: UnlockTalentParam| Self::TalentParam(it.talent_param))
            }
            PredicateKind::CompareWithTarget => typed(object).map(Self::CompareWithTarget),
            PredicateKind::TargetLayoutArea => typed(object).map(Self::LayoutArea),
            PredicateKind::TargetForwardAndSelfPosition => typed(object).map(Self::Forward),
            PredicateKind::AttackTags => {
                typed(object).map(|it: AttackTags| Self::Names(it.attack_tags))
            }
            PredicateKind::HealTag => typed(object).map(|it: HealTags| Self::Names(it.heal_tags)),
            PredicateKind::AttackType
            | PredicateKind::ElementReactionType
            | PredicateKind::HitElement => {
                typed(object).map(|it: HitName| Self::Name(it.attack_type))
            }
            PredicateKind::And | PredicateKind::Any | PredicateKind::Not | PredicateKind::Other => {
                return Self::None;
            }
        };
        parsed.unwrap_or(Self::Invalid)
    }
}

fn typed<T: serde::de::DeserializeOwned>(object: &Value) -> Option<T> {
    match T::deserialize(object) {
        Ok(params) => Some(params),
        Err(error) => {
            debug!("ability predicate {}: {error}", object["$type"]);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binout::ability::key_hash;

    fn parse(json: &str) -> Vec<ConfigPredicate> {
        let list: Vec<Value> = serde_json::from_str(json).unwrap();
        parse_predicates(&list, &mut |name| ConfigTypeName(name.into()))
    }

    fn one(json: &str) -> ConfigPredicate {
        parse(&format!("[{json}]")).remove(0)
    }

    #[test]
    fn the_hit_predicates_read_their_fields() {
        let tags = one(r#"{ "$type": "ByAttackTags", "attackTags": ["Normal", "Extra"] }"#);
        assert_eq!(tags.kind, PredicateKind::AttackTags);
        assert_eq!(
            tags.params,
            PredicateParams::Names(vec!["Normal".to_owned(), "Extra".to_owned()])
        );
        let read = |json: &str| one(json).params;
        assert_eq!(
            read(r#"{ "$type": "ByAttackType", "attackType": "Melee" }"#),
            PredicateParams::Name("Melee".to_owned())
        );
        assert_eq!(
            read(r#"{ "$type": "ByHitElement", "element": "Fire", "target": "Self" }"#),
            PredicateParams::Name("Fire".to_owned())
        );
        assert_eq!(
            read(r#"{ "$type": "ByElementReactionType", "reactionType": "Melt" }"#),
            PredicateParams::Name("Melt".to_owned())
        );
        assert_eq!(
            read(r#"{ "$type": "ByHitElement" }"#),
            PredicateParams::Name("None".to_owned())
        );
    }

    #[test]
    fn predicates_parse_their_fields_and_targets() {
        let any = one(r#"{ "$type": "ByAny", "target": "Self", "predicates": [
                { "$type": "ByTargetIsSelf", "isSelf": false },
                { "$type": "ByHasModifier", "modifierName": "X" } ] }"#);
        assert_eq!(any.kind, PredicateKind::Any);
        assert_eq!(any.target, ActionTarget::SelfEntity);
        let PredicateParams::Nested(children) = &any.params else {
            panic!("{any:?}");
        };
        assert_eq!(children[0].params, PredicateParams::Is(false));
        assert_eq!(children[0].target, ActionTarget::Target);
        assert_eq!(children[1].kind, PredicateKind::Other);
        assert_eq!(children[1].type_name.0.as_ref(), "ByHasModifier");

        let value = one(
            r#"{ "$type": "ByTargetGlobalValue", "compareType": "Between", "key": "_X",
                 "maxValue": 2.5, "target": "MPLevel", "value": -2.5, "ratio": 1 }"#,
        );
        assert_eq!(value.target, ActionTarget::MpLevel);
        let PredicateParams::GlobalValue(params) = &value.params else {
            panic!("{value:?}");
        };
        assert_eq!(params.compare_type, RelationType::Between);
        assert_eq!(params.max_value, DynamicFloat::Const(2.5));

        let hp = one(r#"{ "$type": "ByTargetHPRatio", "hpRatio": "Line", "logic": "Lesser" }"#);
        let old = one(r#"{ "$type": "ByTargetHPRatio", "HPRatio": 0.5 }"#);
        assert_eq!(
            hp.params,
            PredicateParams::HpRatio(HpRatioParams {
                logic: RelationalOperator::Lesser,
                hp_ratio: DynamicFloat::Key(key_hash("Line")),
            })
        );
        assert_eq!(
            old.params,
            PredicateParams::HpRatio(HpRatioParams {
                logic: RelationalOperator::Greater,
                hp_ratio: DynamicFloat::Const(0.5),
            })
        );

        let shield = one(r#"{ "$type": "ByHasShield", "type": "FrequencyShield" }"#);
        assert_eq!(
            shield.params,
            PredicateParams::Shield(HasShieldType::Unknown)
        );
        let caster = one(r#"{ "$type": "ByTargetIsCaster" }"#);
        assert_eq!(caster.params, PredicateParams::Is(true));
        let state = one(r#"{ "$type": "ByHasAbilityState", "abilityState": "ElementFrozen" }"#);
        assert_eq!(
            state.params,
            PredicateParams::AbilityState(AbilityState::ElementFrozen)
        );
        let element = one(r#"{ "$type": "ByHasElement", "element": "Overdose" }"#);
        assert_eq!(
            element.params,
            PredicateParams::Element(AbilityHash::of("Overdose"))
        );
        let tags = one(r#"{ "$type": "ByHasFeatureTag", "featureTagIDs": [1051, 1100] }"#);
        assert_eq!(tags.params, PredicateParams::FeatureTags(vec![1051, 1100]));
        let talent = one(r#"{ "$type": "ByUnlockTalentParam", "talentParam": "C4" }"#);
        assert_eq!(talent.params, PredicateParams::TalentParam("C4".to_owned()));
        let area = one(r#"{ "$type": "ByTargetLayoutArea", "areaID": 1, "climateType": "Cold" }"#);
        assert_eq!(
            area.params,
            PredicateParams::LayoutArea(LayoutAreaParams {
                climate_type: "Cold".to_owned(),
                area_id: 1,
            })
        );
        let types =
            one(r#"{ "$type": "ByEntityTypes", "entityTypes": ["Monster"], "reject": true }"#);
        assert_eq!(
            types.params,
            PredicateParams::EntityTypes(EntityTypesParams {
                entity_types: vec!["Monster".to_owned()],
                reject: true,
            })
        );
        let forward = one(
            r#"{ "$type": "ByTargetForwardAndSelfPosition", "PHIEPIGPOGA": false,
                 "logic": "LesserOrEqual", "value": 90.0 }"#,
        );
        assert_eq!(
            forward.params,
            PredicateParams::Forward(ForwardParams {
                logic: RelationalOperator::LesserOrEqual,
                value: DynamicFloat::Const(90.0),
            })
        );
        let compare = one(r#"{ "$type": "ByCompareWithTarget", "logic": "LesserOrEqual" }"#);
        let PredicateParams::CompareWithTarget(compare) = compare.params else {
            panic!("{compare:?}");
        };
        assert_eq!(compare.property, "HPRatio");
    }

    #[test]
    fn the_7_2_heal_tag_check_reads_its_tag_list() {
        let hidden =
            one(r#"{ "$type": "EKFEGIIACOL", "IGECLMHPMKP": ["Clorinde_ElementalArt_Heal"] }"#);
        assert_eq!(hidden.kind, PredicateKind::HealTag);
        assert_eq!(
            hidden.params,
            PredicateParams::Names(vec!["Clorinde_ElementalArt_Heal".to_owned()])
        );
        let named = one(r#"{ "$type": "EKFEGIIACOL", "healTags": ["Furina_GoddessStatue"] }"#);
        assert_eq!(
            named.params,
            PredicateParams::Names(vec!["Furina_GoddessStatue".to_owned()])
        );
        let bare = one(r#"{ "$type": "EKFEGIIACOL" }"#);
        assert_eq!(bare.params, PredicateParams::Names(Vec::new()));
    }

    #[test]
    fn the_heal_tag_check_goes_by_starlights_type_name() {
        let renamed = one(r#"{ "$type": "ByHealTag", "healTags": ["Furina_GoddessStatue"] }"#);
        assert_eq!(renamed.kind, PredicateKind::HealTag);
        assert_eq!(PredicateKind::HealTag.type_name(), "ByHealTag");
        assert_eq!(
            renamed.params,
            PredicateParams::Names(vec!["Furina_GoddessStatue".to_owned()])
        );
    }

    #[test]
    fn a_predicate_with_a_bad_field_is_invalid_and_a_non_object_is_skipped() {
        let list = parse(r#"[3, { "$type": "ByHasFeatureTag", "featureTagIDs": "x" }]"#);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].params, PredicateParams::Invalid);
    }

    #[test]
    fn predicate_kind_from_type_round_trips_every_server_kind() {
        for kind in PredicateKind::SERVER {
            assert_eq!(PredicateKind::from_type(kind.type_name()), kind);
        }
        assert_eq!(PredicateKind::SERVER.len() + 1, PredicateKind::COUNT);
        assert_eq!(
            ActionTarget::from_name("ApplierOriginOnwer"),
            ActionTarget::ApplierOriginOwner
        );
        assert_eq!(ActionTarget::from_name("TempTarget"), ActionTarget::Unknown);
    }
}
