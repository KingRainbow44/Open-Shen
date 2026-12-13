//! What the dispatcher needs from the process it runs in.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use open_shen_commands::{Args, Lookup, Origin, Reply};
use open_shen_i18n::Locale;
use open_shen_transport::OperatorKey;
use open_shen_transport::admin::{AdminError, AdminOp, Caller, ProtoOp};
use open_shen_transport::proto::{ReplacePermissionsReq, SetPermissionsReq};
use open_shen_types::Uid;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// A call's reply, or why it failed.
pub type Ran = Result<Reply, AdminError>;

/// The process side of the dispatcher: what a handler makes, where it runs, who is online.
pub trait Hooks: Send + Sync + 'static {
    type Handler: Clone + Send + Sync + 'static;
    /// A handler of this process with its arguments, ready to run.
    type Local: Send + 'static;

    /// What a parsed line's handler makes of its arguments; an `Err` is the reply.
    fn prepare(&self, call: &Call<'_, Self::Handler>) -> Result<Prepared<Self::Local>, Reply>;

    fn run_local(&self, local: Self::Local) -> BoxFuture<Ran>;

    /// Runs `call` where shutdown waits for it, so a late call still writes its audit row.
    ///
    /// A fan-out tracks each call alone, so a deadline here holds per call.
    /// A call past it answers `AdminError::Timeout("command")`, which the fold reads as late.
    fn track(&self, call: BoxFuture<Ran>) -> BoxFuture<Ran>;

    /// The handler another game's command routes by, with the tree hash that game sent.
    ///
    /// `None` when the game sent no tree, so its lines carry raw words.
    fn remote(&self, tree_hash: Option<u64>) -> Self::Handler;

    /// Resolves names in `language`, a client language code such as `EN`.
    fn lookup(&self, language: Option<&str>) -> Box<dyn Lookup + '_>;

    /// The locale a line in `language` is answered in, the process's own for `None`.
    fn locale(&self, language: Option<&str>) -> Locale;

    /// Where the player `uid` stands, for `~`; `None` when they stand in no scene here.
    fn origin(&self, uid: Uid) -> BoxFuture<Option<Origin>>;

    /// Whether both players are in one world on this game, so `~` may move one beside the other.
    fn same_world(&self, uid: Uid, other: Uid) -> bool;

    /// Wraps a parsed, permitted line's call, which may refuse it before it runs.
    fn admit(&self, attempt: Attempt, call: BoxFuture<Ran>) -> BoxFuture<Ran>;

    /// The key the caller's login signs its account calls with, so a leaf region's sdk serves them.
    fn operator(&self, caller: &Caller) -> Option<Arc<OperatorKey>>;
}

/// A line that passed parsing and the permission check, about to run once per target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub caller: Caller,
    pub target: Option<Uid>,
    /// As typed.
    pub line: String,
    pub language: Option<String>,
}

/// A parsed line on its way to its handler.
pub struct Call<'a, H> {
    /// The canonical name, never an alias: node and other games match names only.
    pub command: &'a str,
    pub handler: &'a H,
    pub args: &'a Args,
    /// The parsed line written back, without its target.
    ///
    /// Empty for a legacy line.
    pub canonical: &'a [String],
    /// The words as typed after the command's name, without its target.
    pub raw: &'a [String],
    pub target: Option<Uid>,
    pub language: Option<&'a str>,
}

pub enum Prepared<L> {
    /// An op the router sends wherever its owner is.
    Route(AdminOp),
    Local(L),
    /// An account call through the router, with the caller's own set as `held`.
    Account(AccountCall),
    /// A protocol change the router sends to every gate of the region.
    Proto(ProtoOp),
}

#[derive(Clone, Debug, PartialEq)]
pub enum AccountCall {
    Set(SetPermissionsReq),
    Replace(ReplacePermissionsReq),
}
