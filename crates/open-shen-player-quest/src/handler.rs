//! What every handler table entry shares, and the lookup over a table sorted by kind.

use open_shen_ecs::prelude::*;
use open_shen_resources::{QuestCondType, QuestContentType, QuestExecType};

use crate::cond::{CONDS, CondHandler};
use crate::content::{CONTENTS, ContentHandler};
use crate::exec::{EXECS, ExecHandler};
use crate::gate::HandlerKind;
use crate::talk::talk_exec_handler;

/// The plugin whose records the activity cond handlers read.
pub(crate) const ACTIVITY: &str = "feature-activity";

/// The plugin whose achievement moves the achievement contents hear.
pub(crate) const ACHIEVEMENT: &str = "feature-achievement";

/// The plugin whose recipes the recipe contents read.
pub(crate) const CRAFT: &str = "feature-craft";

/// The plugin whose records the city, request and Aranara handlers read.
pub(crate) const EXPLORATION: &str = "feature-exploration";
/// The plugin whose Invokation level and settles the card game handlers hear.
pub(crate) const GCG: &str = "feature-gcg";
/// The plugin whose buys `SHOP_SELL_OUT` hears.
pub(crate) const SHOP: &str = "feature-shop";
/// The plugin that raises `FinishTowerLevel`.
pub(crate) const TOWER: &str = "feature-tower";
/// The plugin whose seam settles an avatar's own catch.
pub(crate) const WIDGET: &str = "feature-widget";

// No plugin has these names: each is a producer not built yet, so its mains stay refused.
/// Nothing in play starts the limit regions the 5011 to 5013 steps wait on; only the GM does.
pub(crate) const UNBUILT_ABYSS_WAR_REGION_START: &str = "unbuilt-abyss-war-region-start";
pub(crate) const UNBUILT_MISC_RENAME: &str = "unbuilt-misc-rename";
pub(crate) const UNBUILT_QUEST_CHECK: &str = "unbuilt-quest-check";
pub(crate) const UNBUILT_SCENERY_END: &str = "unbuilt-scenery-end";
/// Train call trigger gadget 73154028 has no known source, so no player can press it.
pub(crate) const UNBUILT_TRAIN_CALL_GADGET: &str = "unbuilt-train-call-gadget";
/// No widget config holds 220133, so feature-widget never slots it.
pub(crate) const UNBUILT_WIDGET_ATTACH: &str = "unbuilt-widget-attach";

/// What a handler needs beyond this crate; the gate blocks the quest when it is missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Core,
    Plugin(&'static str),
}

/// Official: transcribed from the 3.4 code. Recovered: a post-3.4 type, read off the 7.2 client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provenance {
    Official,
    Recovered,
}

/// The tables the world reads; tests insert their own, the game never does.
#[derive(Resource, Clone, Copy)]
pub(crate) struct Handlers {
    pub conds: &'static [CondHandler],
    pub contents: &'static [ContentHandler],
    pub execs: &'static [ExecHandler],
}

impl Handlers {
    pub(crate) const BUILT: Self = Self {
        conds: CONDS,
        contents: CONTENTS,
        execs: EXECS,
    };

    pub(crate) fn of(world: &World) -> Self {
        world.get_resource::<Self>().copied().unwrap_or(Self::BUILT)
    }

    /// By address: the tables are statics, so the same address holds the same handlers.
    pub(crate) fn same(&self, other: &Self) -> bool {
        std::ptr::eq(self.conds, other.conds)
            && std::ptr::eq(self.contents, other.contents)
            && std::ptr::eq(self.execs, other.execs)
    }

    pub(crate) fn cond(&self, kind: QuestCondType) -> Option<&'static CondHandler> {
        find(self.conds, kind, |handler| handler.kind)
    }

    pub(crate) fn content(&self, kind: QuestContentType) -> Option<&'static ContentHandler> {
        find(self.contents, kind, |handler| handler.kind)
    }

    pub(crate) fn exec(&self, kind: QuestExecType) -> Option<&'static ExecHandler> {
        find(self.execs, kind, |handler| handler.kind)
    }

    /// What the handler of `kind` needs, `None` when it has none.
    pub(crate) fn needs(&self, kind: HandlerKind) -> Option<Needs> {
        match kind {
            HandlerKind::Cond(kind) => self.cond(kind).map(|handler| handler.needs),
            HandlerKind::Content(kind) => self.content(kind).map(|handler| handler.needs),
            HandlerKind::Exec(kind) => self.exec(kind).map(|handler| handler.needs),
            HandlerKind::TalkExec(kind) => talk_exec_handler(kind).map(|handler| handler.needs),
        }
    }

    pub(crate) fn provenance(&self, kind: HandlerKind) -> Option<Provenance> {
        match kind {
            HandlerKind::Cond(kind) => self.cond(kind).map(|handler| handler.provenance),
            HandlerKind::Content(kind) => self.content(kind).map(|handler| handler.provenance),
            HandlerKind::Exec(kind) => self.exec(kind).map(|handler| handler.provenance),
            HandlerKind::TalkExec(kind) => {
                talk_exec_handler(kind).map(|handler| handler.provenance)
            }
        }
    }
}

/// Binary search; each table keeps a test that it is sorted with no repeated kind.
fn find<H, K: Ord>(table: &'static [H], kind: K, key: fn(&H) -> K) -> Option<&'static H> {
    let index = table.binary_search_by(|entry| key(entry).cmp(&kind)).ok()?;
    Some(&table[index])
}

#[cfg(test)]
pub(crate) fn is_sorted_without_repeats<H, K: Ord>(table: &[H], key: fn(&H) -> K) -> bool {
    table.windows(2).all(|pair| key(&pair[0]) < key(&pair[1]))
}
