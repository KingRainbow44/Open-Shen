use crate::ids::{CardGuid, CardId, Controller, RuleId, SkillId};
use crate::phase::Phase;

/// Why `Duel::new` refused a setup.
///
/// Nothing is created.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SetupError {
    #[error("seat {0:?}: deck has {1} cards, needs {2}")]
    DeckSize(Controller, usize, usize),
    #[error("seat {0:?}: deck has {1} characters, needs {2}")]
    CharacterCount(Controller, usize, usize),
    #[error("seat {0:?}: {1:?} appears {2} times, limit {3}")]
    TooManyCopies(Controller, CardId, usize, usize),
    #[error("seat {0:?}: unknown card {1:?}")]
    UnknownCard(Controller, CardId),
    #[error("seat {0:?}: no character in opening slot {1}")]
    OpeningSlot(Controller, usize),
    #[error("seat {0:?}: no character in starting card slot {1}")]
    StartingCardSlot(Controller, usize),
    #[error("seat {0:?}: cards not playable yet: {1:?}")]
    Unplayable(Controller, Vec<CardId>),
    #[error("mode cards not playable yet: {0:?}")]
    UnplayableMode(Vec<CardId>),
    #[error("unknown rule {0:?}")]
    UnknownRule(RuleId),
    #[error("rule {0:?}: reaction skills not playable yet: {1:?}")]
    UnrunnableReactions(RuleId, Vec<SkillId>),
}

/// An operation `apply` refused.
///
/// The duel is unchanged and no pack was produced.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OpError {
    #[error("duel is over")]
    Finished,
    #[error("not this controller's operation")]
    NotYourTurn,
    #[error("operation not allowed in {0:?}")]
    WrongPhase(Phase),
    #[error("card {0:?} is not where the operation needs it")]
    BadCard(CardGuid),
    #[error("dice selection does not pay the cost")]
    CannotPay,
    #[error("die index {0} out of range")]
    BadDie(u32),
    #[error("skill {0:?} cannot be used now")]
    SkillUnavailable(SkillId),
    #[error("target is not valid for this card")]
    BadTarget,
    #[error("character is defeated")]
    Defeated,
    #[error("no Discover refresh left")]
    NoRefresh,
    #[error("a character order must hold the side's characters, each once")]
    BadOrder,
    #[error("card {0:?} cannot join the hand")]
    CannotAdd(CardId),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CatalogError {
    #[error("card {0:?} references missing skill {1:?}")]
    MissingSkill(CardId, SkillId),
    #[error("reaction {0} references missing skill {1:?}")]
    MissingReactionSkill(u32, SkillId),
    #[error("skill script {0} does not parse: {1}")]
    BadScript(String, String),
    #[error("skill script {0} creates unknown card {1:?}")]
    UnknownCreatedCard(String, CardId),
    #[error("skill script {0} turns a card into or from unknown card {1:?}")]
    UnknownHenshinCard(String, CardId),
    #[error("skill script {0} reads declared value {1}, which its declared value set lacks")]
    UnknownDeclaredValue(String, i32),
    #[error("skill script {0} holds a DamageRevise outside a reaction skill's on_use")]
    MisplacedDamageRevise(String),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StoreError {
    #[error("missing field {0}")]
    Missing(&'static str),
    #[error("{field} has invalid value {value}")]
    Invalid { field: &'static str, value: u64 },
}

/// Why `AiTrees::load` refused the pack's AI trees.
#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("AI tree {tree} does not parse: {source}")]
    BadTree {
        tree: String,
        source: serde_json::Error,
    },
    #[error("AI tree {0} is not in the pack")]
    MissingTree(String),
    #[error("AI tree {0} nests past the official node depth")]
    TooDeep(String),
    #[error("AI tree {0} inlines past the node limit")]
    TooLarge(String),
    #[error("AI tree {tree} is not a readable tree file: {message}")]
    BadXml { tree: String, message: String },
    #[error("AI tree {tree} holds {node}, which no official tree file uses")]
    UnknownNode { tree: String, node: String },
    #[error("AI tree {tree}: {node} has the invalid parameter {value:?}")]
    BadParam {
        tree: String,
        node: String,
        value: String,
    },
}
