//! The vintage market store tables: stores, rounds, attr costs and rolls, events and strategies.

use open_shen_types::{RewardId, TalkId};
use serde::{Deserialize, Deserializer};

use crate::error::PackError;
use crate::excel::quest::{Typed, drop_padding};
use crate::excel::quest_type::{TypeName, TypeNamed};
use crate::pack::PackDir;
use crate::table::{Row, Table};

const STORE_EXCEL: &str = "ExcelBinOutput/VintageMarketStoreExcelConfigData.json";
const ROUND_EXCEL: &str = "ExcelBinOutput/VintageMarketRoundExcelConfigData.json";
const ATTR_UPGRADE_EXCEL: &str = "ExcelBinOutput/VintageMarketAttrUpgradeExcelConfigData.json";
const ATTR_TEMPLATE_EXCEL: &str =
    "ExcelBinOutput/VintageMarketAttrRandomTemplateExcelConfigData.json";
const ATTR_FACTOR_EXCEL: &str = "ExcelBinOutput/VintageMarketAttrFactorExcelConfigData.json";
const EVENT_EXCEL: &str = "ExcelBinOutput/VintageMarketEventExcelConfigData.json";
const ENV_EVENT_EXCEL: &str = "ExcelBinOutput/VintageMarketEnvEventExcelConfigData.json";
const NPC_EVENT_EXCEL: &str = "ExcelBinOutput/VintageMarketNpcEventExcelConfigData.json";
const SKILL_EXCEL: &str = "ExcelBinOutput/VintageMarketSkillExcelConfigData.json";
const HELP_SKILL_EXCEL: &str = "ExcelBinOutput/VintageMarketHelpSkillExcelConfigData.json";
const CONST_EXCEL: &str = "ExcelBinOutput/VintageMarketConstValueExcelConfigData.json";

/// Official `VintageMarketEffectType`, the names the 7.2 rows use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VintageMarketEffectType {
    AttrAddFixed,
    AttrSubFixed,
    AimAttrAddFixed,
    AimAttrSubFixed,
    AttrAddPercent,
    AddFixedAttrWithEnv,
    AddPercentAttrWithEnv,
    FixedIncomeWithEnv,
    PercentIncomeWithEnv,
    RewardFactor,
    FixedIncomeByTotalIncome,
    PercentIncomeByTotalIncome,
    PercentIncomeWhenAttrGeAim,
    ProbReturnCostWhenAttrGeAim,
}

impl TypeNamed for VintageMarketEffectType {
    fn from_excel_name(name: &str) -> Option<Self> {
        let effect = match name.strip_prefix("VINTAGE_MARKET_EFFECT_")? {
            "ATTR_ADD_FIXED" => Self::AttrAddFixed,
            "ATTR_SUB_FIXED" => Self::AttrSubFixed,
            "AIM_ATTR_ADD_FIXED" => Self::AimAttrAddFixed,
            "AIM_ATTR_SUB_FIXED" => Self::AimAttrSubFixed,
            "ATTR_ADD_PERCENT" => Self::AttrAddPercent,
            "ADD_FIXED_ATTR_WITH_ENV" => Self::AddFixedAttrWithEnv,
            "ADD_PERCENT_ATTR_WITH_ENV" => Self::AddPercentAttrWithEnv,
            "FIXED_INCOME_WITH_ENV" => Self::FixedIncomeWithEnv,
            "PERCENT_INCOME_WITH_ENV" => Self::PercentIncomeWithEnv,
            "REWARD_FACTOR" => Self::RewardFactor,
            "FIXED_INCOME_BY_TOTAL_INCOME" => Self::FixedIncomeByTotalIncome,
            "PERCENT_INCOME_BY_TOTAL_INCOME" => Self::PercentIncomeByTotalIncome,
            "PERCENT_INCOME_WHEN_ATTR_GE_AIM" => Self::PercentIncomeWhenAttrGeAim,
            "PROB_RETURN_COST_WHEN_ATTR_GE_AIM" => Self::ProbReturnCostWhenAttrGeAim,
            _ => return None,
        };

        Some(effect)
    }
}

/// Official `VintageMarketEventType`: what a round event opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VintageEventKind {
    Env,
    Npc,
}

impl TypeNamed for VintageEventKind {
    fn from_excel_name(name: &str) -> Option<Self> {
        match name {
            "VINTAGE_MARKET_EVENT_ENV" => Some(Self::Env),
            "VINTAGE_MARKET_EVENT_NPC" => Some(Self::Npc),
            _ => None,
        }
    }
}

/// Official `VintageMarketEventTriggerType`; 7.2 has rounds only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VintageEventTrigger {
    Round,
}

impl TypeNamed for VintageEventTrigger {
    fn from_excel_name(name: &str) -> Option<Self> {
        (name == "VINTAGE_MARKET_EVENT_TRIGGER_ROUND").then_some(Self::Round)
    }
}

/// One effect; `params` is official's `;` split of `param`, read at load.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawEffect")]
pub struct VintageMarketEffect {
    pub effect_type: TypeName<VintageMarketEffectType>,
    pub params: Vec<u32>,
}

#[derive(Deserialize)]
#[serde(default)]
struct RawEffect {
    #[serde(rename = "type")]
    effect_type: TypeName<VintageMarketEffectType>,
    param: String,
}

impl Default for RawEffect {
    fn default() -> Self {
        Self {
            effect_type: TypeName::default(),
            param: String::new(),
        }
    }
}

impl TryFrom<RawEffect> for VintageMarketEffect {
    type Error = String;

    fn try_from(raw: RawEffect) -> Result<Self, String> {
        let pieces = raw
            .param
            .split(';')
            .filter(|piece| !piece.trim().is_empty());
        let read = |piece: &str| piece.trim().parse::<u32>();
        let params = pieces.map(read).collect::<Result<Vec<u32>, _>>();
        let params = params.map_err(|error| format!("effect param {:?}: {error}", raw.param))?;

        Ok(Self {
            effect_type: raw.effect_type,
            params,
        })
    }
}

/// The 7.2 rows pad each effect list with `{"param": ""}`.
impl Typed for VintageMarketEffect {
    fn is_padding(&self) -> bool {
        self.effect_type.is_blank()
    }
}

/// `VintageMarketStoreExcelConfigData`; attrs in order, official's three.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageStoreRow {
    pub store_id: u32,
    pub attr_list: Vec<VintageStoreAttr>,
    /// Coin B the store brings when it opens.
    pub default_coin: u32,
    /// Coin C for each further strategy slot.
    pub slot_cost: Vec<u32>,
}

impl Row for VintageStoreRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.store_id
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageStoreAttr {
    pub default_value: u32,
    pub max_value: u32,
}

/// `VintageMarketRoundExcelConfigData`; `store_list[n]` is store `n + 1`'s round.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageRoundRow {
    pub id: u32,
    pub store_list: Vec<VintageRoundStore>,
}

impl Row for VintageRoundRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageRoundStore {
    #[serde(rename = "attrLowLimitFacotrList")]
    pub attr_low_limit_factors: Vec<f32>,
    pub fixed_income: u32,
    /// Official `income_b_factor`: coin B per coin A earned.
    pub income_factor: f32,
    pub random_template_id: u32,
    pub reward_factor: f32,
}

/// `VintageMarketAttrUpgradeExcelConfigData`; `id` is the attr level, the level 0 row has none.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageAttrUpgradeRow {
    pub id: u32,
    /// By store, then `cost[n]` the step past this level of attr `n + 1`.
    pub store_config: Vec<VintageAttrUpgradeCost>,
}

impl Row for VintageAttrUpgradeRow {
    type Key = u32;
    const ZERO_KEY_VALID: bool = true;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct VintageAttrUpgradeCost {
    pub cost: Vec<u32>,
}

/// `VintageMarketAttrRandomTemplateExcelConfigData`, one roll of a template's pool.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct VintageAttrTemplateRow {
    pub id: u32,
    /// Scrambled 3.4 names, placed by value against official 3.4's random value table.
    #[serde(rename = "ILHLPLCGKPH")]
    pub template_id: u32,
    #[serde(rename = "EPDODKCPCPH")]
    pub add_attr_list: Vec<u32>,
}

impl Row for VintageAttrTemplateRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `VintageMarketAttrFactorExcelConfigData`: from `attr_value` up, each attr point earns `factor`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct VintageAttrFactorRow {
    pub id: u32,
    #[serde(rename = "PNMPILIKCEH")]
    pub attr_value: u32,
    pub factor: f32,
}

impl Row for VintageAttrFactorRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `VintageMarketEventExcelConfigData`: the round that opens an env or npc event.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageEventRow {
    pub id: u32,
    pub trigger_type: TypeName<VintageEventTrigger>,
    #[serde(rename = "AGNAJFOOLMF", deserialize_with = "number_text")]
    pub trigger_param: u32,
    #[serde(rename = "KFOGGEMLJFE")]
    pub effect_type: TypeName<VintageEventKind>,
    /// The env or npc event's id.
    #[serde(rename = "HCKBELDPEND")]
    pub effect_param: u32,
}

impl Row for VintageEventRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `VintageMarketEnvEventExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageEnvEventRow {
    pub id: u32,
    pub duration: u32,
    #[serde(deserialize_with = "drop_padding")]
    pub effect_list: Vec<VintageMarketEffect>,
}

impl Row for VintageEnvEventRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `VintageMarketNpcEventExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageNpcEventRow {
    pub id: u32,
    pub duration: u32,
    #[serde(deserialize_with = "drop_padding")]
    pub branch_list: Vec<VintageNpcEventBranch>,
    /// The strategies finishing the event unlocks.
    pub reward_skill_list: Vec<u32>,
}

impl Row for VintageNpcEventRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageNpcEventBranch {
    pub talk_id: TalkId,
    pub reward_id: RewardId,
}

/// Official stops at a branch without a talk; the 7.2 rows pad to two with `{}`.
impl Typed for VintageNpcEventBranch {
    fn is_padding(&self) -> bool {
        self.talk_id.0 == 0
    }
}

/// `VintageMarketSkillExcelConfigData`, a store strategy.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageSkillRow {
    pub id: u32,
    #[serde(deserialize_with = "drop_padding")]
    pub effect_list: Vec<VintageMarketEffect>,
}

impl Row for VintageSkillRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `VintageMarketHelpSkillExcelConfigData`, a helper's skill.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct VintageHelpSkillRow {
    pub id: u32,
    pub effect: VintageMarketEffect,
}

impl Row for VintageHelpSkillRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `VintageMarketConstValueExcelConfigData`, keyed by activity id.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageMarketConstRow {
    pub id: u32,
    pub help_cd_round: u32,
    /// Coin A a dividend pays.
    pub help_reward: u32,
    pub help_reward_count_limit: u32,
    pub help_display_count_limit: u32,
}

impl Row for VintageMarketConstRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct VintageMarketTables {
    pub stores: Table<VintageStoreRow>,
    pub rounds: Table<VintageRoundRow>,
    pub attr_upgrades: Table<VintageAttrUpgradeRow>,
    pub attr_templates: Table<VintageAttrTemplateRow>,
    pub attr_factors: Table<VintageAttrFactorRow>,
    pub events: Table<VintageEventRow>,
    pub env_events: Table<VintageEnvEventRow>,
    pub npc_events: Table<VintageNpcEventRow>,
    pub skills: Table<VintageSkillRow>,
    pub help_skills: Table<VintageHelpSkillRow>,
    pub consts: Table<VintageMarketConstRow>,
}

impl VintageMarketTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            stores: super::activity::table(pack, STORE_EXCEL, errors),
            rounds: super::activity::table(pack, ROUND_EXCEL, errors),
            attr_upgrades: super::activity::table(pack, ATTR_UPGRADE_EXCEL, errors),
            attr_templates: super::activity::table(pack, ATTR_TEMPLATE_EXCEL, errors),
            attr_factors: super::activity::table(pack, ATTR_FACTOR_EXCEL, errors),
            events: super::activity::table(pack, EVENT_EXCEL, errors),
            env_events: super::activity::table(pack, ENV_EVENT_EXCEL, errors),
            npc_events: super::activity::table(pack, NPC_EVENT_EXCEL, errors),
            skills: super::activity::table(pack, SKILL_EXCEL, errors),
            help_skills: super::activity::table(pack, HELP_SKILL_EXCEL, errors),
            consts: super::activity::table(pack, CONST_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 11] {
        [
            self.stores.len(),
            self.rounds.len(),
            self.attr_upgrades.len(),
            self.attr_templates.len(),
            self.attr_factors.len(),
            self.events.len(),
            self.env_events.len(),
            self.npc_events.len(),
            self.skills.len(),
            self.help_skills.len(),
            self.consts.len(),
        ]
    }

    /// Official `max_round`: the rounds run 1, 2, .. up to the first gap.
    pub fn max_round(&self) -> u32 {
        let mut round = 0;
        while self.rounds.contains(round + 1) {
            round += 1;
        }

        round
    }

    /// Store `store`'s config in round `round`.
    pub fn round_store(&self, round: u32, store: u32) -> Option<&VintageRoundStore> {
        let index = usize::try_from(store.checked_sub(1)?).ok()?;
        self.rounds.get(round)?.store_list.get(index)
    }

    /// Official `attr_level_cost_map_vec`: the single costs below `level`, no entry for level 0.
    pub fn attr_cost(&self, store: u32, attr: usize, level: u32) -> Option<u32> {
        if level == 0 || !self.attr_upgrades.contains(level) {
            return None;
        }
        let store = usize::try_from(store.checked_sub(1)?).ok()?;
        let mut sum: u32 = 0;
        for row in self.attr_upgrades.iter().take_while(|row| row.id < level) {
            let single = row.store_config.get(store)?.cost.get(attr)?;
            sum = sum.checked_add(*single)?;
        }

        Some(sum)
    }

    /// The template's random rows by id, official `random_template_pool_map` before a shuffle.
    pub fn template_pool(&self, template_id: u32) -> Vec<u32> {
        let rows = self.attr_templates.iter();
        let pool = rows.filter(|row| row.template_id == template_id);
        pool.map(|row| row.id).collect()
    }

    /// Official `getAttrFactor`: the factor of the last row at or below `attr`, else 1.
    pub fn attr_factor(&self, attr: u32) -> f32 {
        let rows = self
            .attr_factors
            .iter()
            .filter(|row| row.attr_value <= attr);
        let best = rows.max_by_key(|row| row.attr_value);
        best.map_or(1.0, |row| row.factor)
    }

    /// Official `round_env_event_map` and `round_npc_event_map`, ascending.
    pub fn round_events(&self, round: u32, kind: VintageEventKind) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .events
            .iter()
            .filter(|row| row.trigger_type.known() == Some(VintageEventTrigger::Round))
            .filter(|row| row.trigger_param == round && row.effect_type.known() == Some(kind))
            .map(|row| row.effect_param)
            .collect();
        ids.sort_unstable();
        ids.dedup();

        ids
    }

    /// Official `talk_id_to_event_map`: the npc event a branch talk finishes, and its reward.
    pub fn talk_event(&self, talk_id: TalkId) -> Option<(u32, RewardId)> {
        self.npc_events.iter().find_map(|row| {
            let branch = row
                .branch_list
                .iter()
                .find(|branch| branch.talk_id == talk_id)?;
            Some((row.id, branch.reward_id))
        })
    }
}

/// The 7.2 event rows write their round as text: `"12"`.
fn number_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.trim().parse().map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    fn upgrades() -> Table<VintageAttrUpgradeRow> {
        rows(
            r#"[{"storeConfig": [{"cost": [400, 400, 400]}, {"cost": [10, 20, 30]}]},
                {"id": 5, "storeConfig": [{"cost": [500, 400, 400]}, {"cost": [11, 21, 31]}]},
                {"id": 10, "storeConfig": [{"cost": [600, 400, 400]}, {"cost": [12, 22, 32]}]}]"#,
        )
    }

    #[test]
    fn the_market_store_rows_read_their_scrambled_keys() {
        let templates: Table<VintageAttrTemplateRow> =
            rows(r#"[{"EPDODKCPCPH": [10, 10, 5], "ILHLPLCGKPH": 101, "id": 1}]"#);
        let factors: Table<VintageAttrFactorRow> =
            rows(r#"[{"PNMPILIKCEH": 50, "factor": 10.5, "id": 2}]"#);
        let events: Table<VintageEventRow> = rows(
            r#"[{"AGNAJFOOLMF": "12", "HCKBELDPEND": 304, "KFOGGEMLJFE": "VINTAGE_MARKET_EVENT_NPC",
                 "id": 1006, "triggerType": "VINTAGE_MARKET_EVENT_TRIGGER_ROUND"}]"#,
        );
        let rounds: Table<VintageRoundRow> = rows(
            r#"[{"id": 1, "storeList": [{"attrLowLimitFacotrList": [0.5, 0.5, 0.5],
                 "fixedIncome": 1500, "incomeFactor": 0.5, "randomTemplateId": 101,
                 "rewardFactor": 1.5}]}]"#,
        );
        let env: Table<VintageEnvEventRow> = rows(
            r#"[{"duration": 1, "effectList": [{"param": "2;2;40",
                 "type": "VINTAGE_MARKET_EFFECT_AIM_ATTR_ADD_FIXED"}, {"param": ""}], "id": 203}]"#,
        );
        let npc: Table<VintageNpcEventRow> = rows(
            r#"[{"branchList": [{"rewardId": 3057409, "talkId": 4008830}, {}], "duration": 2,
                 "id": 301, "npcId": 30234, "rewardSkillList": [101, 102]}]"#,
        );

        let template = templates.get(1).unwrap();
        assert_eq!(
            (template.template_id, &template.add_attr_list[..]),
            (101, &[10, 10, 5][..])
        );
        assert_eq!(factors.get(2).unwrap().attr_value, 50);
        let event = events.get(1006).unwrap();
        assert_eq!((event.trigger_param, event.effect_param), (12, 304));
        assert_eq!(event.effect_type.known(), Some(VintageEventKind::Npc));
        let round = &rounds.get(1).unwrap().store_list[0];
        assert_eq!(round.attr_low_limit_factors, [0.5, 0.5, 0.5]);
        assert_eq!((round.fixed_income, round.random_template_id), (1500, 101));
        let effect = &env.get(203).unwrap().effect_list;
        assert_eq!(effect.len(), 1);
        let aim = VintageMarketEffectType::AimAttrAddFixed;
        assert_eq!(
            (effect[0].effect_type.known(), &effect[0].params[..]),
            (Some(aim), &[2, 2, 40][..])
        );
        let npc = npc.get(301).unwrap();
        let branch = VintageNpcEventBranch {
            talk_id: TalkId(4_008_830),
            reward_id: RewardId(3_057_409),
        };
        assert_eq!(npc.branch_list, [branch]);
    }

    #[test]
    fn the_attr_cost_of_a_level_sums_the_single_costs_below_it() {
        let tables = VintageMarketTables {
            attr_upgrades: upgrades(),
            ..VintageMarketTables::default()
        };

        assert_eq!(tables.attr_cost(1, 0, 5), Some(400));
        assert_eq!(tables.attr_cost(1, 0, 10), Some(900));
        assert_eq!(tables.attr_cost(2, 2, 10), Some(61));
        assert_eq!(tables.attr_cost(1, 0, 0), None);
        assert_eq!(tables.attr_cost(1, 0, 7), None);
        assert_eq!(tables.attr_cost(3, 0, 5), None);
    }

    #[test]
    fn the_attr_factor_is_the_last_row_at_or_below_the_attr() {
        let tables = VintageMarketTables {
            attr_factors: rows(
                r#"[{"factor": 10.0, "id": 1}, {"PNMPILIKCEH": 50, "factor": 10.5, "id": 2},
                    {"PNMPILIKCEH": 100, "factor": 11.5, "id": 3}]"#,
            ),
            ..VintageMarketTables::default()
        };

        assert_eq!(tables.attr_factor(0), 10.0);
        assert_eq!(tables.attr_factor(49), 10.0);
        assert_eq!(tables.attr_factor(50), 10.5);
        assert_eq!(tables.attr_factor(400), 11.5);
        assert_eq!(VintageMarketTables::default().attr_factor(30), 1.0);
    }

    #[test]
    fn the_max_round_stops_at_the_first_gap() {
        let tables = VintageMarketTables {
            rounds: rows(r#"[{"id": 1}, {"id": 2}, {"id": 4}]"#),
            ..VintageMarketTables::default()
        };

        assert_eq!(tables.max_round(), 2);
    }
}
