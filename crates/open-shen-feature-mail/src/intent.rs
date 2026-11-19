//! What this crate asks the game to do with multi's mailbox; replies come back through `reply`.

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;

/// `generation` goes back with the reply, so an older fetch answering last is dropped.
#[derive(Clone, Debug)]
pub struct FetchMailbox {
    pub uid: Uid,
    pub generation: u32,
}

/// `ctx` is the `DelMailReq` waiting on the reply; read and star marks answer nobody.
#[derive(Clone, Debug)]
pub struct UpdateMails {
    pub uid: Uid,
    pub op: MailOp,
    pub ids: Vec<u32>,
    pub ctx: Option<HandlerCtx>,
}

#[derive(Clone, Debug)]
pub struct ClaimMails {
    pub uid: Uid,
    pub ids: Vec<u32>,
    pub ctx: HandlerCtx,
}

/// Multi's `MailUpdate`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailOp {
    MarkRead,
    Star,
    Unstar,
    Delete,
}

impl Intent for FetchMailbox {}
impl Intent for UpdateMails {}
impl Intent for ClaimMails {}
