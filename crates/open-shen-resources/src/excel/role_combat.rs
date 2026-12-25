use serde::de::Error;
use serde::{Deserialize, Deserializer};

use crate::excel::tower::{LocalTime, local_time};
use crate::table::Row;

/// Reads `SGV_A:1,SGV_B:0`, the values a blessing sets on the team.
fn team_values<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<(String, f32)>, D::Error> {
    let text = String::deserialize(deserializer)?;
    let pair = |entry: &str| {
        let (key, value) = entry.split_once(':')?;

        Some((key.to_owned(), value.parse().ok()?))
    };

    text.split(',')
        .filter(|entry| !entry.is_empty())
        .map(|entry| pair(entry).ok_or_else(|| D::Error::custom(format!("bad value {entry:?}"))))
        .collect()
}

/// One Imaginarium Theater season.
///
/// The client's tables keep most of their columns obfuscated.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleCombatScheduleRow {
    pub schedule_id: u32,
    #[serde(rename = "beginTimeStr", deserialize_with = "local_time")]
    pub begin_time: LocalTime,
    #[serde(rename = "LDIDGKJFPFA", deserialize_with = "local_time")]
    pub end_time: LocalTime,
    #[serde(rename = "OAAHLKHCGIO")]
    pub difficulty_ids: Vec<u32>,
    pub avatar_config_id: u32,
    /// Names the season's round reward rows.
    #[serde(rename = "CMCEJEONCPF")]
    pub reward_group: u32,
    /// Names the season's medal reward rows, 0 for the seasons before there were any.
    #[serde(rename = "LOOBMELEPHG")]
    pub medal_group: u32,
}

impl Row for RoleCombatScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

/// A season's cast config.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleCombatAvatarConfigRow {
    pub avatar_config_id: u32,
    /// The guests' `TrialAvatarExcelConfigData` ids, one per opening avatar.
    #[serde(rename = "ENHOLEPEJOE")]
    pub trial_ids: Vec<u32>,
    /// The characters that open a run in its Principal Cast.
    #[serde(rename = "OMCLHELACMN")]
    pub opening_avatar_ids: Vec<u32>,
    /// The special guest stars, whom the season's elements don't bind.
    #[serde(rename = "DJJFLFAGABA")]
    pub special_guest_ids: Vec<u32>,
}

impl Row for RoleCombatAvatarConfigRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.avatar_config_id
    }
}

/// One difficulty of one season.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleCombatDifficultyRow {
    pub difficulty_id: u32,
    pub difficulty_level: u32,
    #[serde(rename = "MOOOLJHAFPJ")]
    pub round_count: u32,
    /// The fewest Alternate Cast members a cast pick brings.
    #[serde(rename = "NHPLFGCGNEI")]
    pub alternate_count: u32,
    /// How many more it may bring, each worth `extra_alternate_coin`.
    #[serde(rename = "BGINPDMDALC")]
    pub extra_alternates: u32,
    #[serde(rename = "IAMMFHOIIDN")]
    pub opening_coin: u32,
    #[serde(rename = "PJDADHIPIML")]
    pub extra_alternate_coin: u32,
    /// How many acts of its own a round may offer.
    #[serde(rename = "FFOGNOJKBIN")]
    pub fight_count: u32,
    /// How many other events a round offers beside them.
    #[serde(rename = "LHGLDEKBFNA")]
    pub event_count: u32,
    #[serde(rename = "PBGGIJOGJEI")]
    pub event_refreshes: u32,
    #[serde(rename = "IJIGHLAPFPM")]
    pub fight_pool_id: u32,
    /// 0 on a difficulty without arcana acts.
    #[serde(rename = "DANLNCPJFNJ")]
    pub tarot_pool_id: u32,
    /// The blessings its events offer, by `RoleCombatBuildTagRow::group`.
    #[serde(rename = "JLAKFOGFEEF")]
    pub build_groups: Vec<u32>,
    /// The blessing levels each extra alternate adds.
    #[serde(rename = "HIHIABHMJNG")]
    pub extra_alternate_levels: u32,
}

impl Row for RoleCombatDifficultyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.difficulty_id
    }
}

/// The levels one round of a fight pool rolls from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleCombatFightRuleRow {
    pub rule_id: u32,
    pub pool_id: u32,
    /// For an arcana act, the round that opens it.
    #[serde(rename = "OFPMKAKICMN")]
    pub round: u32,
    pub monster_level: u32,
    #[serde(rename = "ONJKAFOLMPI")]
    pub entries: Vec<RoleCombatFightEntry>,
}

/// An empty entry pads the list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleCombatFightEntry {
    pub tag_list: Vec<u32>,
    pub weight: u32,
}

impl Row for RoleCombatFightRuleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.rule_id
    }
}

/// A Theater act's level.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleCombatLevelRow {
    pub id: u32,
    pub tag: u32,
    /// Its `RoleCombatLevelDescExcelConfigData` id, which says what wins it.
    #[serde(rename = "AOLCNENLAAH")]
    pub level_type: u32,
    #[serde(rename = "IIMMOBMABBK")]
    pub coin: u32,
    #[serde(rename = "monsterPreviewId")]
    pub preview_id: u32,
    /// Its star's targets, all of them needed.
    #[serde(rename = "PBGOACNMCHD")]
    pub target_ids: Vec<u32>,
}

impl Row for RoleCombatLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One act target: `type` names it, `descParamList` holds its params as text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RoleCombatExtraLevelTargetRow {
    pub id: u32,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "descParamList")]
    pub params: Vec<String>,
    /// The coin shown beside the target. Absent on the rows that show a text instead.
    #[serde(rename = "IIMMOBMABBK")]
    pub coin: u32,
}

impl Row for RoleCombatExtraLevelTargetRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// What a round reached in a season pays.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RoleCombatRewardRow {
    #[serde(rename = "CMCEJEONCPF")]
    pub group: u32,
    #[serde(rename = "OFPMKAKICMN")]
    pub round: u32,
    /// The arcana acts it asks for on top, 0 for the round's own row.
    #[serde(rename = "DDNOCLFLDLA")]
    pub tarot_count: u32,
    #[serde(rename = "FAKFLBMKHEM")]
    pub reward_id: u32,
}

impl Row for RoleCombatRewardRow {
    type Key = (u32, u32, u32);

    fn key(&self) -> (u32, u32, u32) {
        (self.group, self.round, self.tarot_count)
    }
}

/// What a number of starred acts in a season pays.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RoleCombatMedalRewardRow {
    #[serde(rename = "CMCEJEONCPF")]
    pub group: u32,
    #[serde(rename = "CDOELAJJLHF")]
    pub medal_count: u32,
    #[serde(rename = "rewardId")]
    pub reward_id: u32,
}

impl Row for RoleCombatMedalRewardRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.group, self.medal_count)
    }
}

/// What the first time a round is reached pays, once over all seasons.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RoleCombatOneOffRewardRow {
    #[serde(rename = "OFPMKAKICMN")]
    pub round: u32,
    #[serde(rename = "FAKFLBMKHEM")]
    pub reward_id: u32,
}

impl Row for RoleCombatOneOffRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.round
    }
}

/// The one-off reward of a number of arcana acts won in one run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RoleCombatOneOffTarotRewardRow {
    #[serde(rename = "FHDFEPCIIHL")]
    pub tarot_count: u32,
    #[serde(rename = "rewardId")]
    pub reward_id: u32,
}

impl Row for RoleCombatOneOffTarotRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.tarot_count
    }
}

/// A Mystery Cache.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RoleCombatChanceRow {
    pub id: u32,
    /// The kind of draw that may offer it.
    pub tag: u32,
    #[serde(rename = "KOGFKMOIIML")]
    pub effect_ids: Vec<u32>,
    /// Does it take one of its effects at random, instead of all of them?
    #[serde(rename = "PLJKMEDOBOH")]
    pub takes_one: bool,
    /// What keeps it from being taken, empty on most.
    #[serde(rename = "BAMPMGJCNNE")]
    pub cond: String,
    #[serde(rename = "AJGPAFEGCOE")]
    pub cond_params: Vec<String>,
}

impl Row for RoleCombatChanceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleCombatChanceEffectRow {
    pub effect_id: u32,
    pub effect_type: String,
    #[serde(rename = "MDLJBNLCKKE")]
    pub params: Vec<String>,
    /// `ROLE_COMBAT_ROUND_TIMING_TYPE_LASTING` outlives the act it is taken in.
    #[serde(rename = "DCJDJCHHCEH")]
    pub timing: String,
    /// Empty when nothing has to hold for it.
    #[serde(rename = "condType")]
    pub cond: String,
}

impl Row for RoleCombatChanceEffectRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.effect_id
    }
}

/// One step of a blessing, which an event offers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RoleCombatBuildTagRow {
    pub id: u32,
    #[serde(rename = "KOJEAAOACBI")]
    pub group: u32,
    /// 1 to 4, taken in order.
    #[serde(rename = "BPKPIMCJMMD")]
    pub step: u32,
    #[serde(rename = "DKDHIHAFMKK")]
    pub cost: u32,
    /// The `RoleCombatBuildRow`s to choose from.
    #[serde(rename = "KBPDGPAJNEK")]
    pub build_ids: Vec<u32>,
    /// Owning any of these opens the step. Empty when it needs none.
    #[serde(rename = "AMPECLJDNIC")]
    pub needed_build_ids: Vec<u32>,
}

impl Row for RoleCombatBuildTagRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// A Brilliant Blessing.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleCombatBuildRow {
    pub id: u32,
    pub ability_group: String,
    #[serde(rename = "LHCBEKPABNF", deserialize_with = "team_values")]
    pub team_values: Vec<(String, f32)>,
    /// Does it strengthen every blessing's base effect?
    #[serde(rename = "KMLJLMNNFNC")]
    pub strengthens_all: bool,
}

impl Row for RoleCombatBuildRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}
