//! Intents the game executes against multi, the duel table exit and the tavern scene.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GCGOperationReq, GCGTCTavernInfoNotify, GCGTavernNpcInfoNotify};
use open_shen_types::Uid;

use crate::activity::pick::PickCall;
use crate::duel::{DuelPlan, DuelProfile};
use crate::model::GameId;
use crate::pvp::matching::MatchSeat;

/// Calls `gcg.duel.create`.
///
/// The reply comes back through `duel::on_created`.
#[derive(Clone, Debug)]
pub struct CreateDuel {
    pub uid: Uid,
    pub plan: DuelPlan,
    pub player: DuelProfile,
    /// The give up of a single game, whose reply the create waits for.
    pub give_up: Option<GiveUpDuel>,
}

/// Calls `gcg.duel.create` as `PVP`, host seated first.
///
/// Each seat hears `duel::on_invite_formed`.
#[derive(Clone, Debug)]
pub struct CreateInviteDuel {
    pub host: Uid,
    pub guest: Uid,
    pub game_id: GameId,
    pub host_seat: MatchSeat,
    pub guest_seat: MatchSeat,
    /// The give ups of a multi game, host first, whose replies the create waits for.
    pub give_ups: Vec<GiveUpDuel>,
}

/// Publishes `gcg.duel.init`.
#[derive(Clone, Copy, Debug)]
pub struct ForwardDuelInit {
    pub uid: Uid,
    pub duel_id: u32,
    pub verify_code: u32,
}

/// Calls `gcg.duel.ask`.
///
/// The reply's packet goes to the oldest queued ask.
#[derive(Clone, Copy, Debug)]
pub struct AskDuel {
    pub uid: Uid,
    pub duel_id: u32,
    pub verify_code: u32,
}

/// Publishes `gcg.duel.operate` with the request as its payload.
#[derive(Clone, Debug)]
pub struct ForwardDuelOperation {
    pub uid: Uid,
    pub duel_id: u32,
    pub verify_code: u32,
    pub request: GCGOperationReq,
}

#[derive(Clone, Copy, Debug)]
pub struct GiveUpDuel {
    pub uid: Uid,
    pub duel_id: u32,
    pub verify_code: u32,
}

/// Calls `gcg.duel.back`.
///
/// The game answers `ctx`'s request with multi's reply.
#[derive(Clone, Copy, Debug)]
pub struct BackToDuel {
    pub ctx: HandlerCtx,
    pub duel_id: u32,
    pub verify_code: u32,
}

/// Calls `gcg.pick.call`.
///
/// The reply comes back through `pick::on_call_reply`.
#[derive(Clone, Debug)]
pub struct ForwardPickCall {
    pub ctx: HandlerCtx,
    pub draft_id: u32,
    pub call: PickCall,
}

/// Leaves the duel table dungeon the way a client quit does.
#[derive(Clone, Copy, Debug)]
pub struct LeaveDungeon {
    pub uid: Uid,
}

/// The owner's loaded tavern group hears the cat suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshTavernCats {
    pub uid: Uid,
    pub suite: u32,
}

/// Sends the NPC info notify to everyone in the owner's tavern scene.
#[derive(Clone, Debug, PartialEq)]
pub struct BroadcastTavernNpcs {
    pub uid: Uid,
    pub notify: GCGTavernNpcInfoNotify,
}

/// Sends the tavern info notify to everyone in the owner's tavern scene.
#[derive(Clone, Debug, PartialEq)]
pub struct BroadcastTavernInfo {
    pub uid: Uid,
    pub notify: GCGTCTavernInfoNotify,
}

impl Intent for CreateDuel {}
impl Intent for CreateInviteDuel {}
impl Intent for ForwardDuelInit {}
impl Intent for AskDuel {}
impl Intent for ForwardDuelOperation {}
impl Intent for GiveUpDuel {}
impl Intent for BackToDuel {}
impl Intent for ForwardPickCall {}
impl Intent for LeaveDungeon {}
impl Intent for RefreshTavernCats {}
impl Intent for BroadcastTavernNpcs {}
impl Intent for BroadcastTavernInfo {}
