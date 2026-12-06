use crate::damage::DamageElement;
use crate::dice::{Cost, DieFace};
use crate::ids::{CardGuid, CardId, Controller, DuelTime, SkillId, TokenKey};
use crate::phase::Phase;
use crate::state::{EndReason, Zone};

/// One `GCGMessagePack`: the messages one action produced, in resolution order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    pub action: ActionKind,
    pub controller: Option<Controller>,
    pub msgs: Vec<Msg>,
}

/// `GCGActionType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    SpecialPhase,
    NextPhase,
    Draw,
    Redraw,
    SelectOnStage,
    Roll,
    Reroll,
    Attack,
    PlayCard,
    Pass,
    Reboot,
    GameOver,
    Trigger,
    PhaseExit,
    NotifyCost,
    AfterOperation,
    UseSkill,
    SendMessage,
}

impl ActionKind {
    pub const fn wire(self) -> u32 {
        match self {
            Self::SpecialPhase => 1,
            Self::NextPhase => 2,
            Self::Draw => 3,
            Self::Redraw => 4,
            Self::SelectOnStage => 5,
            Self::Roll => 6,
            Self::Reroll => 7,
            Self::Attack => 8,
            Self::PlayCard => 9,
            Self::Pass => 10,
            Self::Reboot => 11,
            Self::GameOver => 12,
            Self::Trigger => 13,
            Self::PhaseExit => 14,
            Self::NotifyCost => 16,
            Self::AfterOperation => 17,
            Self::UseSkill => 18,
            Self::SendMessage => 22,
        }
    }
}

/// A skill that changed a hit, on the card holding it; a reaction skill is on no card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageDetail {
    pub card: Option<CardGuid>,
    pub skill: SkillId,
}

/// `GCGReason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Default,
    Effect,
    Cost,
    /// Official `GCG_REASON_GM`, a console change.
    Gm,
    Attack,
    Reboot,
    PlayCard,
    QuicklyOnStage,
    RemoveAfterDie,
    Init,
    EffectDamage,
    EffectHeal,
    EffectRevive,
    InitOnStage,
    DieOnStage,
    SelectOnStage,
    CharacterDie,
    /// Automatic Artistry's ATK written again (7.2 `GCG_REASON_ABC_RECALCULATE`).
    AbcRecalculate,
    /// HP the client applies mid-skill with no hit behind it (7.2 `GCG_REASON_REFRESH_LIFE_TOKEN`).
    RefreshLifeToken,
}

impl Reason {
    pub const fn wire(self) -> u32 {
        match self {
            Self::Default => 0,
            Self::Effect => 1,
            Self::Cost => 2,
            Self::Gm => 3,
            Self::Attack => 4,
            Self::Reboot => 5,
            Self::PlayCard => 6,
            Self::QuicklyOnStage => 7,
            Self::RemoveAfterDie => 8,
            Self::Init => 9,
            Self::EffectDamage => 10,
            Self::EffectHeal => 11,
            Self::EffectRevive => 12,
            Self::InitOnStage => 13,
            Self::DieOnStage => 14,
            Self::SelectOnStage => 15,
            Self::CharacterDie => 16,
            Self::AbcRecalculate => 23,
            Self::RefreshLifeToken => 28,
        }
    }
}

/// `GCGClientPerformType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerformKind {
    CardExchange,
    FirstHand,
    Reroll,
    CostRevise,
    Redraw,
    History,
}

impl PerformKind {
    pub const fn wire(self) -> u32 {
        match self {
            Self::CardExchange => 1,
            Self::FirstHand => 2,
            Self::Reroll => 3,
            Self::CostRevise => 4,
            Self::Redraw => 5,
            Self::History => 6,
        }
    }
}

/// A `GCGCard` as one viewer may see it; a hidden card has id 0 and `show` false.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardSnapshot {
    pub guid: CardGuid,
    pub id: CardId,
    pub controller: Controller,
    pub zone: Zone,
    pub face: u32,
    pub tokens: Vec<(TokenKey, i32)>,
    pub show: bool,
    /// Shown to both sides even from a hand, as official `SHOW_STATE_SHOW_BOTH` on a played card.
    pub revealed: bool,
}

/// The `GCGMessage` oneof, same names; 037's wire layer maps each to its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    PhaseChange {
        before: Phase,
        after: Phase,
        allowed: Vec<Controller>,
        /// The cards a `Discover` phase offers, empty otherwise.
        offered: Vec<CardGuid>,
        /// The offer's picker has a refresh left (7.2 `is_can_refresh`).
        can_refresh: bool,
    },
    /// A side's characters in their new zone order (base `GCGMsgChangeCharacterIndex`).
    CharacterOrder {
        controller: Controller,
        characters: Vec<CardGuid>,
    },
    /// The side's Select offer is over, `card` the offered one it picked (7.2 `discover_end`).
    DiscoverEnd {
        controller: Controller,
        card: CardGuid,
    },
    /// A side's Discover refreshes left (7.2 `discover_refresh_count`).
    DiscoverRefreshCount {
        controller: Controller,
        count: u32,
    },
    /// A redrawn Discover offer; the opponent keeps only the count (7.2 `discover_refresh`).
    DiscoverRefresh {
        controller: Controller,
        offered: Vec<CardGuid>,
        count: u32,
    },
    /// A side's Elemental Mastery in Automatic Artistry (7.2 `element_mastery_change`).
    ElementMasteryChange {
        controller: Controller,
        value: u32,
    },
    AddCards {
        controller: Controller,
        zone: Zone,
        cards: Vec<CardGuid>,
        reason: Reason,
        /// The first card's index in its zone; deck adds send 0, keeping the slot hidden.
        pos: u32,
    },
    RemoveCards {
        controller: Controller,
        zone: Zone,
        cards: Vec<CardGuid>,
        reason: Reason,
    },
    MoveCard {
        controller: Controller,
        from: Zone,
        to: Zone,
        cards: Vec<CardGuid>,
        /// Those of `cards` that did not fit `to` and left play.
        failed: Vec<CardGuid>,
        reason: Reason,
    },
    NewCard {
        card: CardSnapshot,
    },
    CardUpdate {
        card: CardSnapshot,
    },
    /// A card in play under a new id, same guid; 7.2 rereads its skills from `skills`.
    CardHenshin {
        card: CardSnapshot,
        skills: Vec<SkillId>,
    },
    SelectOnStage {
        controller: Controller,
        card: CardGuid,
        reason: Reason,
    },
    /// A switch an effect made, official `setOnStageBySkill`; `skill` is the one running it.
    SelectOnStageByEffect {
        controller: Controller,
        card: CardGuid,
        skill: SkillId,
    },
    /// `faces` is emptied for the opponent; `count` stays.
    DiceRoll {
        controller: Controller,
        faces: Vec<DieFace>,
        count: u32,
    },
    /// The rerolled slots, then every die's slot and face; both are emptied for the opponent.
    DiceReroll {
        controller: Controller,
        selected: Vec<u32>,
        faces: Vec<(u32, DieFace)>,
    },
    /// `selected` names the paid dice by their client slots.
    CostDice {
        controller: Controller,
        selected: Vec<u32>,
        reason: Reason,
    },
    /// Each die's client slot and face; the opponent gets a `DiceCount` in its place.
    AddDice {
        controller: Controller,
        before: Vec<(u32, DieFace)>,
        after: Vec<(u32, DieFace)>,
        reason: Reason,
    },
    /// The opponent's `AddDice`: how many dice were held before and after, no slot or face.
    DiceCount {
        controller: Controller,
        before: usize,
        after: usize,
        reason: Reason,
    },
    TokenChange {
        card: CardGuid,
        token: TokenKey,
        before: i32,
        after: i32,
        reason: Reason,
    },
    UseSkill {
        card: CardGuid,
        skill: SkillId,
    },
    UseSkillEnd {
        card: CardGuid,
        skill: SkillId,
    },
    SkillResult {
        seq: u32,
        /// The result that set this one off, 0 for none.
        from_seq: u32,
        source: CardGuid,
        target: CardGuid,
        skill: SkillId,
        element: DamageElement,
        damage: u32,
        hp_before: u32,
        hp_after: u32,
        /// The skills that changed the hit, in official `doDamage` order.
        details: Vec<DamageDetail>,
    },
    /// An attach that reacted; official keeps reaction skills on no card, so none is named.
    NoDamageSkillResult {
        seq: u32,
        /// The result that set this one off, 0 for none.
        from_seq: u32,
        source: CardGuid,
        target: CardGuid,
        skill: SkillId,
        element: DamageElement,
        reaction: SkillId,
    },
    ReactionBegin {
        card: CardGuid,
        skill: SkillId,
    },
    ReactionEnd {
        skill: SkillId,
    },
    ModifyAdd {
        controller: Controller,
        owner: CardGuid,
        cards: Vec<CardGuid>,
        reason: Reason,
        /// The first card's index among its holder's attached cards.
        pos: u32,
    },
    ModifyRemove {
        controller: Controller,
        owner: CardGuid,
        cards: Vec<CardGuid>,
        reason: Reason,
    },
    Pass {
        controller: Controller,
    },
    UpdateController {
        allowed: Vec<Controller>,
    },
    DuelDataChange {
        round: u32,
    },
    ClientPerform {
        kind: PerformKind,
        params: Vec<u32>,
    },
    CharDie {
        controller: Controller,
        card: CardGuid,
    },
    /// The side's first `cur_index` reserve cards have entered.
    WaitingListChange {
        controller: Controller,
        cur_index: u32,
    },
    /// A stop, official `tryStop`, has `begin` and `deadline` 0; official leaves its phase unset.
    OpTimer {
        controller: Controller,
        phase: Phase,
        begin: DuelTime,
        deadline: DuelTime,
    },
    GameOver {
        winner: Option<Controller>,
        reason: EndReason,
    },
    /// Every current intention of a PvE side, sent each round it has a plan.
    PveIntentionInfo {
        intentions: Vec<(CardGuid, Vec<SkillId>)>,
    },
    /// `GCG_INTENTION_CHANGE_TYPE_RM`: the skills taken off each card's intention.
    PveIntentionChange {
        removed: Vec<(CardGuid, Vec<SkillId>)>,
    },
    /// `revise` is `None` for the opponent, as official sends them only the controller.
    CostRevise {
        controller: Controller,
        revise: Option<CostRevise>,
    },
}

/// Official `GCGCostReviseInfo`: what one side's active character and switches cost right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CostRevise {
    pub can_attack: bool,
    pub skills: Vec<(SkillId, Cost)>,
    /// 7.2 refuses a skill missing here as "Prerequisite(s) not met"; official 3.4 had no list.
    pub usable_skills: Vec<SkillId>,
    /// Each living standby character and the switch to it.
    pub switches: Vec<(CardGuid, Cost)>,
    /// Each hand card and its revised play cost; 7.2 keys them by guid, official 3.4 by id.
    pub cards: Vec<(CardGuid, Cost)>,
    /// Each playable hand card's id once, as official `can_use_hand_card_id_vec`.
    pub usable_cards: Vec<CardId>,
    /// The face tuning each hand card gives; an untunable card is left out.
    pub tunes: Vec<(CardGuid, DieFace)>,
}
