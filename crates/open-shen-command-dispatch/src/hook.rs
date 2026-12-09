//! What the dispatcher needs from the process it runs in.

use std::future::Future;
use std::pin::Pin;

use open_shen_commands::{Args, Lookup, Players, Reply};
use open_shen_transport::admin::{AdminError, AdminOp};
use open_shen_transport::proto::{ReplacePermissionsReq, SetPermissionsReq};
use open_shen_types::Uid;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// A call's printed lines, or why it failed.
pub type Ran = Result<Vec<String>, AdminError>;

/// The process side of the dispatcher: what a handler makes, where it runs, who is online.
pub trait Hooks: Send + Sync + 'static {
    type Handler: Clone + Send + Sync + 'static;
    /// A handler of this process with its arguments, ready to run.
    type Local: Send + 'static;

    /// What a parsed line's handler makes of its arguments; an `Err` is the reply.
    fn prepare(&self, call: &Call<'_, Self::Handler>) -> Result<Prepared<Self::Local>, Reply>;

    fn run_local(&self, local: Self::Local) -> BoxFuture<Ran>;

    /// Runs `call` where shutdown waits for it, so a late call still writes its audit row.
    fn track(&self, call: BoxFuture<Ran>) -> BoxFuture<Ran>;

    /// The handler another game's command routes by.
    fn remote(&self) -> Self::Handler;

    /// Resolves names in `language`, a client language code such as `EN`.
    fn lookup(&self, language: Option<&str>) -> Box<dyn Lookup + '_>;

    /// Who a line's `player` argument resolves against, gathered afresh for each line.
    fn players(&self) -> BoxFuture<Box<dyn Players + Send + Sync>>;
}

/// A parsed line on its way to its handler.
pub struct Call<'a, H> {
    /// The canonical name, never an alias: node and other games match names only.
    pub command: &'a str,
    pub handler: &'a H,
    pub args: &'a Args,
    pub target: Option<Uid>,
    pub language: Option<&'a str>,
}

pub enum Prepared<L> {
    /// An op the router sends wherever its owner is.
    Route(AdminOp),
    Local(L),
    /// An account call through the router, with the caller's own set as `held`.
    Account(AccountCall),
}

#[derive(Clone, Debug, PartialEq)]
pub enum AccountCall {
    Set(SetPermissionsReq),
    Replace(ReplacePermissionsReq),
}
