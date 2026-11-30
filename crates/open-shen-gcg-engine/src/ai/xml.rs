//! Official `card_ai` XML trees, read as `BehaviorTreeConfig::parseNode` reads them.

use std::collections::BTreeMap;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::nodes::{
    AiAction, CandidateParams, CardPlanParams, ChangeParams, ChangeSort, HandCardParams,
    HandDiceParams, HandSort, OnstageRevise, RebootParams, SkillPlanParams,
};
use super::plans::PlanRevise;
use super::tree::{AiNode, MAX_NODE_LEVEL, PhaseKind};
use crate::catalog::SkillTag;
use crate::error::AiError;
use crate::script::CardTag;

/// The `<root entry_id>` tree of one `Server/Gcg/Ai/<tree>.xml` file.
pub(super) fn parse(tree: &str, bytes: &[u8]) -> Result<AiNode, AiError> {
    let root = read_document(tree, bytes)?;
    let entry = root.attribute("entry_id");
    let body = root
        .children
        .iter()
        .find(|child| child.name == "BehaviorTree" && child.attribute("ID") == entry)
        .ok_or_else(|| bad_xml(tree, format!("no BehaviorTree with ID {entry:?}")))?;
    let [node] = body.children.as_slice() else {
        return Err(bad_xml(
            tree,
            "the entry tree needs exactly one root node".to_owned(),
        ));
    };

    Reading { tree }.node(node)
}

/// One element with its attributes; the files hold no text worth keeping.
struct Element {
    name: String,
    attributes: BTreeMap<String, String>,
    children: Vec<Element>,
}

impl Element {
    /// A missing attribute reads as empty, as official `parseNode` fills `param1` to `param6`.
    fn attribute(&self, key: &str) -> &str {
        self.attributes.get(key).map_or("", String::as_str)
    }
}

fn bad_xml(tree: &str, message: String) -> AiError {
    AiError::BadXml {
        tree: tree.to_owned(),
        message,
    }
}

fn read_document(tree: &str, bytes: &[u8]) -> Result<Element, AiError> {
    let mut reader = Reader::from_reader(bytes);
    let mut open: Vec<Element> = Vec::new();
    loop {
        let event = reader
            .read_event()
            .map_err(|error| bad_xml(tree, error.to_string()))?;
        let closed = match event {
            Event::Start(_) if open.len() >= MAX_NODE_LEVEL => {
                return Err(AiError::TooDeep(tree.to_owned()));
            }
            Event::Start(start) => {
                open.push(element(tree, &reader, &start)?);
                None
            }
            Event::Empty(start) => Some(element(tree, &reader, &start)?),
            Event::End(_) => open.pop(),
            Event::Eof => return Err(bad_xml(tree, "no root element".to_owned())),
            _ => None,
        };
        let Some(closed) = closed else {
            continue;
        };
        match open.last_mut() {
            Some(parent) => parent.children.push(closed),
            None => return Ok(closed),
        }
    }
}

fn element(tree: &str, reader: &Reader<&[u8]>, start: &BytesStart) -> Result<Element, AiError> {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let mut attributes = BTreeMap::new();
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|error| bad_xml(tree, error.to_string()))?;
        let value = attribute
            .decode_and_unescape_value(reader.decoder())
            .map_err(|error| bad_xml(tree, error.to_string()))?;
        attributes.insert(text(attribute.key.as_ref()), value.into_owned());
    }

    Ok(Element {
        name: text(start.name().as_ref()),
        attributes,
        children: Vec::new(),
    })
}

/// Turns elements into nodes, naming `tree` in every error.
struct Reading<'a> {
    tree: &'a str,
}

impl Reading<'_> {
    fn node(&self, element: &Element) -> Result<AiNode, AiError> {
        let children = || {
            element
                .children
                .iter()
                .map(|child| self.node(child))
                .collect::<Result<Vec<_>, _>>()
        };

        match element.name.as_str() {
            "Selector" => Ok(AiNode::Selector(children()?)),
            "Sequence" => Ok(AiNode::Sequence(children()?)),
            "Condition" => self.condition(element.attribute("name")),
            "Action" => self.action(element),
            other => Err(self.unknown(other)),
        }
    }

    fn unknown(&self, node: &str) -> AiError {
        AiError::UnknownNode {
            tree: self.tree.to_owned(),
            node: node.to_owned(),
        }
    }

    fn condition(&self, name: &str) -> Result<AiNode, AiError> {
        let phase = match name {
            "ConditionCheckIsRerollPhase" => PhaseKind::Reroll,
            "ConditionCheckIsActionPhase" => PhaseKind::Action,
            "ConditionCheckIsSelectOnstageCharacterPhase" => PhaseKind::ChangeOnstage,
            "ConditionCheckIsDrawPhase" => PhaseKind::Draw,
            other => return Err(self.unknown(other)),
        };

        Ok(AiNode::PhaseCheck(vec![phase]))
    }

    /// Each official `BTAction*Config::parseFrom`, `param1` first.
    fn action(&self, element: &Element) -> Result<AiNode, AiError> {
        let name = element.attribute("name");
        let params = Params {
            reading: self,
            element,
            node: name,
        };

        let action = match name {
            "DoPassNode" => AiAction::DoPass,
            "ActionRedraw" => AiAction::Redraw,
            "ActionRerollDice" => AiAction::RerollDice,
            "ActionSelectOnstage" => AiAction::SelectOnstage,
            "ActionReserveDiceByRole" => AiAction::ReserveDiceByRole,
            "ActionSortAndExecPlan" => AiAction::SortAndExecPlan,
            "ActionGenCandidateOnstageCharacter" => {
                AiAction::GenCandidateOnstageCharacter(CandidateParams {
                    base: params.int(1)?,
                    revise: params.pairs(2, onstage_revise)?,
                })
            }
            "ActionGenCharacterPlan" => AiAction::GenCharacterAttackPlan(params.skill_plan()?),
            "ActionGenChangeToCanAttackCharacter" => {
                AiAction::GenChangeToCanAttackCharacter(params.skill_plan()?)
            }
            "ActionGenPlayCardPlan" => AiAction::GenPlayCardPlan(CardPlanParams {
                tags: params.card_tags(1)?,
                max_times_per_round: params.uint(2)?,
                base: params.int(3)?,
                revise: params.pairs(4, plan_revise)?,
                per_character_die: params.int(5)?,
                per_omni_die: params.int(6)?,
            }),
            "ActionGenChangeCharacterPlan" => AiAction::GenChangeCharacter(ChangeParams {
                sort: Some(params.parse(1, change_sort)?),
                must_change: params.uint(2)? != 0,
                base: params.int(3)?,
                revise: params.pairs(4, plan_revise)?,
            }),
            "ActionGenRebootPlan" => AiAction::GenRebootPlan(RebootParams {
                max_per_round: params.uint(1)?,
                exclude_tags: params.card_tags(2)?,
                min_dice: usize::try_from(params.uint(3)?).unwrap_or(usize::MAX),
                base: params.int(4)?,
                revise: params.pairs(5, plan_revise)?,
            }),
            "ActionReserveDiceByHand" => AiAction::ReserveDiceByHand(HandDiceParams {
                max_cards: params.uint(1)?,
                sort: params.parse(2, hand_sort)?,
                descending: params.uint(3)? != 0,
            }),
            "ActionReserveHandCardByTag" => AiAction::ReserveHandCardByTag(HandCardParams {
                tags: params.card_tags(1)?,
                max_cards: params.uint(2)?,
                revise: params.pairs(3, plan_revise)?,
                allow_repeat: params.uint(4)? != 0,
            }),
            other => return Err(self.unknown(other)),
        };

        Ok(AiNode::Action(action))
    }
}

/// One action's `paramN` attributes.
struct Params<'a> {
    reading: &'a Reading<'a>,
    element: &'a Element,
    node: &'a str,
}

impl Params<'_> {
    fn raw(&self, index: u8) -> &str {
        self.element.attribute(&format!("param{index}")).trim()
    }

    fn bad(&self, value: &str) -> AiError {
        AiError::BadParam {
            tree: self.reading.tree.to_owned(),
            node: self.node.to_owned(),
            value: value.to_owned(),
        }
    }

    /// Official `strToNum` with `allow_empty`: an empty param reads 0.
    fn number<T: std::str::FromStr + Default>(&self, index: u8) -> Result<T, AiError> {
        match self.raw(index) {
            "" => Ok(T::default()),
            raw => raw.parse().map_err(|_| self.bad(raw)),
        }
    }

    fn int(&self, index: u8) -> Result<i32, AiError> {
        self.number(index)
    }

    fn uint(&self, index: u8) -> Result<u32, AiError> {
        self.number(index)
    }

    fn parse<T>(&self, index: u8, name: fn(&str) -> Option<T>) -> Result<T, AiError> {
        let raw = self.raw(index);

        name(raw).ok_or_else(|| self.bad(raw))
    }

    /// The `;`-separated entries of the param, empty ones skipped.
    fn list<T>(&self, index: u8, item: impl Fn(&str) -> Option<T>) -> Result<Vec<T>, AiError> {
        self.raw(index)
            .split(';')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(|entry| item(entry).ok_or_else(|| self.bad(entry)))
            .collect()
    }

    fn card_tags(&self, index: u8) -> Result<Vec<CardTag>, AiError> {
        self.list(index, |name| {
            let tag = CardTag(name.to_owned());
            tag.wire().map(|_| tag)
        })
    }

    /// `NAME:value` pairs, as official `BTNodeParamActionPlanReviseList`.
    fn pairs<K: Ord>(
        &self,
        index: u8,
        key: fn(&str) -> Option<K>,
    ) -> Result<BTreeMap<K, i32>, AiError> {
        let pair = |entry: &str| {
            let (name, value) = entry.split_once(':')?;
            let value = match value.trim() {
                "" => 0,
                value => value.parse().ok()?,
            };
            Some((key(name.trim())?, value))
        };

        Ok(self.list(index, pair)?.into_iter().collect())
    }

    /// Official `BTActionGenCharacterPlanConfig`, shared with the switch-to-attack node.
    fn skill_plan(&self) -> Result<SkillPlanParams, AiError> {
        Ok(SkillPlanParams {
            skill_tags: self.list(1, skill_tag)?,
            base: self.int(2)?,
            revise: self.pairs(3, plan_revise)?,
            max_skills_per_round: self.uint(4)?,
        })
    }
}

fn skill_tag(name: &str) -> Option<SkillTag> {
    match name {
        "GCG_SKILL_TAG_A" => Some(SkillTag::Normal),
        "GCG_SKILL_TAG_E" => Some(SkillTag::Elemental),
        "GCG_SKILL_TAG_Q" => Some(SkillTag::Burst),
        "GCG_SKILL_TAG_PASSIVE" => Some(SkillTag::Passive),
        "GCG_SKILL_TAG_VEHICLE" => Some(SkillTag::Vehicle),
        _ => None,
    }
}

fn plan_revise(name: &str) -> Option<PlanRevise> {
    match name {
        "SPECIFY" => Some(PlanRevise::Specify),
        "RECHARGE" => Some(PlanRevise::Recharge),
        "SAME" => Some(PlanRevise::Same),
        "COST_VOID" => Some(PlanRevise::CostVoid),
        _ => None,
    }
}

fn onstage_revise(name: &str) -> Option<OnstageRevise> {
    match name {
        "AVAILABLE_COST" => Some(OnstageRevise::AvailableCost),
        "REST_HP" => Some(OnstageRevise::RestHp),
        "PROTECTED_PRIOR" => Some(OnstageRevise::ProtectedPrior),
        _ => None,
    }
}

fn change_sort(name: &str) -> Option<ChangeSort> {
    match name {
        "BEHAVIOR_CONFIG_CHANGE_CHARACTER_SORT_TYPE_MAX_HP" => Some(ChangeSort::MaxHp),
        "BEHAVIOR_CONFIG_CHANGE_CHARACTER_SORT_TYPE_PROTECTED_PRIOR" => {
            Some(ChangeSort::ProtectedPrior)
        }
        _ => None,
    }
}

fn hand_sort(name: &str) -> Option<HandSort> {
    match name {
        "BEHAVIOR_CONFIG_SORT_TYPE_FETCHED_ORDER" => Some(HandSort::FetchedOrder),
        "BEHAVIOR_CONFIG_SORT_TYPE_TOTAL_COST" => Some(HandSort::TotalCost),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::ai::nodes::{
        AiAction, CandidateParams, CardPlanParams, ChangeParams, ChangeSort, HandCardParams,
        OnstageRevise, RebootParams, SkillPlanParams,
    };
    use crate::ai::plans::PlanRevise;
    use crate::ai::tree::PhaseKind;
    use crate::catalog::SkillTag;
    use crate::script::CardTag;

    /// `ai_hard.xml`'s shape, one or two actions of each kind kept.
    const HARD: &str = r#"<root entry_id="main">
	<BehaviorTree ID="main">
		<Selector>
			<Sequence>
				<Condition name="ConditionCheckIsRerollPhase" desc="是否是重投阶段" />
				<Action name="ActionReserveDiceByRole" desc="按角色保留骰子" />
				<Action name="ActionRerollDice" desc="重投" />
			</Sequence>
			<Sequence>
				<Condition name="ConditionCheckIsActionPhase" desc="是否是行动阶段" />

				<Action name="ActionGenPlayCardPlan" param1="GCG_TAG_ARTIFACT" param2="1" param3="200" param4="SPECIFY:3;SAME:2;COST_VOID:1;RECHARGE:10" param5="-50" param6="-50"/>
				<Action name="ActionGenCharacterPlan" param1="GCG_SKILL_TAG_Q" param2="180"  param3="SPECIFY:3;SAME:3;COST_VOID:-30"/>
				<Action name="ActionGenChangeToCanAttackCharacter" param1="" param2="150"  param3="SPECIFY:3;SAME:3;COST_VOID:-30" param4="1"/>
				<Action name="ActionGenRebootPlan" param1="1" param2=""  param3="3"  param4="120" param5="SPECIFY:2;SAME:2;RECHARGE:-10;COST_VOID:2"/>
				<Action name="ActionGenChangeCharacterPlan" param1="BEHAVIOR_CONFIG_CHANGE_CHARACTER_SORT_TYPE_PROTECTED_PRIOR" param2="0" param3="-1000"/>
				<Action name="ActionSortAndExecPlan" />
			</Sequence>
			<Sequence>
				<Condition name="ConditionCheckIsSelectOnstageCharacterPhase" desc="是否是换人" />
				<Action name="ActionGenCandidateOnstageCharacter" param1="100" param2="AVAILABLE_COST:10;REST_HP:1;PROTECTED_PRIOR:100"/>
				<Action name="ActionSelectOnstage" />
			</Sequence>
			<Sequence>
				<Condition name="ConditionCheckIsDrawPhase" desc="是否是更换手牌" />
				<Action name="ActionReserveHandCardByTag" param1="GCG_TAG_RESONANCE" param2="2" param3="SPECIFY:3;SAME:3;COST_VOID:3" param4="0" />
				<Action name="DoPassNode" />
			</Sequence>
		</Selector>
	</BehaviorTree>
</root>"#;

    fn action(action: AiAction) -> AiNode {
        AiNode::Action(action)
    }

    fn branch(phase: PhaseKind, actions: Vec<AiAction>) -> AiNode {
        let mut nodes = vec![AiNode::PhaseCheck(vec![phase])];
        nodes.extend(actions.into_iter().map(action));

        AiNode::Sequence(nodes)
    }

    fn revise(pairs: &[(PlanRevise, i32)]) -> BTreeMap<PlanRevise, i32> {
        pairs.iter().copied().collect()
    }

    fn tag(name: &str) -> CardTag {
        CardTag(name.to_owned())
    }

    fn with_action(xml_action: &str) -> String {
        format!(
            r#"<root entry_id="main"><BehaviorTree ID="main"><Sequence>{xml_action}</Sequence>
            </BehaviorTree></root>"#
        )
    }

    #[test]
    fn the_official_tree_shape_reads_into_one_branch_per_phase() {
        use PlanRevise::{CostVoid, Recharge, Same, Specify};

        let root = parse("ai_hard", HARD.as_bytes()).unwrap();

        let reroll = branch(
            PhaseKind::Reroll,
            vec![AiAction::ReserveDiceByRole, AiAction::RerollDice],
        );
        let skill_revise = revise(&[(Specify, 3), (Same, 3), (CostVoid, -30)]);
        let main = branch(
            PhaseKind::Action,
            vec![
                AiAction::GenPlayCardPlan(CardPlanParams {
                    tags: vec![tag("GCG_TAG_ARTIFACT")],
                    max_times_per_round: 1,
                    base: 200,
                    revise: revise(&[(Specify, 3), (Same, 2), (CostVoid, 1), (Recharge, 10)]),
                    per_character_die: -50,
                    per_omni_die: -50,
                }),
                AiAction::GenCharacterAttackPlan(SkillPlanParams {
                    skill_tags: vec![SkillTag::Burst],
                    base: 180,
                    revise: skill_revise.clone(),
                    max_skills_per_round: 0,
                }),
                AiAction::GenChangeToCanAttackCharacter(SkillPlanParams {
                    skill_tags: Vec::new(),
                    base: 150,
                    revise: skill_revise,
                    max_skills_per_round: 1,
                }),
                AiAction::GenRebootPlan(RebootParams {
                    max_per_round: 1,
                    exclude_tags: Vec::new(),
                    min_dice: 3,
                    base: 120,
                    revise: revise(&[(Specify, 2), (Same, 2), (Recharge, -10), (CostVoid, 2)]),
                }),
                AiAction::GenChangeCharacter(ChangeParams {
                    sort: Some(ChangeSort::ProtectedPrior),
                    must_change: false,
                    base: -1000,
                    revise: BTreeMap::new(),
                }),
                AiAction::SortAndExecPlan,
            ],
        );
        let onstage = branch(
            PhaseKind::ChangeOnstage,
            vec![
                AiAction::GenCandidateOnstageCharacter(CandidateParams {
                    base: 100,
                    revise: BTreeMap::from([
                        (OnstageRevise::AvailableCost, 10),
                        (OnstageRevise::RestHp, 1),
                        (OnstageRevise::ProtectedPrior, 100),
                    ]),
                }),
                AiAction::SelectOnstage,
            ],
        );
        let draw = branch(
            PhaseKind::Draw,
            vec![
                AiAction::ReserveHandCardByTag(HandCardParams {
                    tags: vec![tag("GCG_TAG_RESONANCE")],
                    max_cards: 2,
                    revise: revise(&[(Specify, 3), (Same, 3), (CostVoid, 3)]),
                    allow_repeat: false,
                }),
                AiAction::DoPass,
            ],
        );
        assert_eq!(root, AiNode::Selector(vec![reroll, main, onstage, draw]));
    }

    #[test]
    fn an_element_no_official_file_uses_fails_the_load() {
        let xml = with_action(r#"<Switch param1="1"><Action name="DoPassNode"/></Switch>"#);

        let parsed = parse("odd", xml.as_bytes());

        assert!(matches!(parsed, Err(AiError::UnknownNode { node, .. }) if node == "Switch"));
    }

    #[test]
    fn an_action_name_the_official_set_lacks_fails_the_load() {
        let xml = with_action(r#"<Action name="ActionDoSomethingNew"/>"#);

        let parsed = parse("odd", xml.as_bytes());

        let unknown = "ActionDoSomethingNew";
        assert!(matches!(parsed, Err(AiError::UnknownNode { node, .. }) if node == unknown));
    }

    #[test]
    fn a_tag_name_the_client_enum_lacks_fails_the_load() {
        let xml = with_action(
            r#"<Action name="ActionReserveHandCardByTag" param1="GCG_TAG_NOPE" param2="1"/>"#,
        );

        let parsed = parse("odd", xml.as_bytes());

        assert!(matches!(parsed, Err(AiError::BadParam { value, .. }) if value == "GCG_TAG_NOPE"));
    }

    #[test]
    fn a_revise_entry_without_a_value_fails_the_load() {
        let xml = with_action(
            r#"<Action name="ActionGenCharacterPlan" param1="" param2="1" param3="SPECIFY"/>"#,
        );

        let parsed = parse("odd", xml.as_bytes());

        assert!(matches!(parsed, Err(AiError::BadParam { value, .. }) if value == "SPECIFY"));
    }

    #[test]
    fn a_file_without_its_entry_tree_fails_the_load() {
        let xml =
            r#"<root entry_id="main"><BehaviorTree ID="other"><Sequence/></BehaviorTree></root>"#;

        let parsed = parse("odd", xml.as_bytes());

        assert!(matches!(parsed, Err(AiError::BadXml { tree, .. }) if tree == "odd"));
    }

    #[test]
    fn unbalanced_tags_fail_the_load() {
        let xml =
            r#"<root entry_id="main"><BehaviorTree ID="main"><Sequence></BehaviorTree></root>"#;

        let parsed = parse("odd", xml.as_bytes());

        assert!(matches!(parsed, Err(AiError::BadXml { .. })));
    }

    #[test]
    fn a_document_nested_past_the_official_node_depth_fails_the_load() {
        let depth = 120;
        let xml = format!(
            r#"<root entry_id="main"><BehaviorTree ID="main">{}<Action name="DoPassNode"/>{}</BehaviorTree></root>"#,
            "<Sequence>".repeat(depth),
            "</Sequence>".repeat(depth),
        );

        let parsed = parse("deep", xml.as_bytes());

        assert!(matches!(parsed, Err(AiError::TooDeep(tree)) if tree == "deep"));
    }
}
