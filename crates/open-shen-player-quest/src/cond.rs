//! Accept cond handlers, keyed by `QuestCondType`.

use open_shen_ecs::prelude::*;
use open_shen_resources::{LogicType, QuestCond, QuestCondType};
use open_shen_types::MainQuestId;

use crate::handler::{Handlers, Needs, Provenance};

pub struct CondCx<'w> {
    pub world: &'w World,
    pub player: Entity,
    /// The parent whose quest vars `QUEST_COND_QUEST_VAR_*` read.
    pub main: MainQuestId,
}

pub struct CondHandler {
    pub kind: QuestCondType,
    pub needs: Needs,
    pub provenance: Provenance,
    pub eval: fn(&CondCx, &QuestCond) -> bool,
}

pub(crate) static CONDS: &[CondHandler] = &[];

pub fn cond_handler(kind: QuestCondType) -> Option<&'static CondHandler> {
    Handlers::BUILT.cond(kind)
}

/// `LogicType` over the conds; an unknown or unsupported kind is false.
pub fn eval_conds(cx: &CondCx, comb: LogicType, conds: &[QuestCond]) -> bool {
    let handlers = Handlers::of(cx.world);
    let holds: Vec<bool> = conds
        .iter()
        .map(|cond| {
            let handler = cond.kind.known().and_then(|kind| handlers.cond(kind));
            handler.is_some_and(|handler| (handler.eval)(cx, cond))
        })
        .collect();

    comb.eval(&holds)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::TypeName;

    use super::*;
    use crate::handler::is_sorted_without_repeats;

    fn level_at_least_two(_: &CondCx, cond: &QuestCond) -> bool {
        cond.params.first() == Some(&2)
    }

    static TEST_CONDS: &[CondHandler] = &[CondHandler {
        kind: QuestCondType::PlayerLevelEqualGreater,
        needs: Needs::Core,
        provenance: Provenance::Official,
        eval: level_at_least_two,
    }];

    fn cond(kind: TypeName<QuestCondType>, level: i64) -> QuestCond {
        QuestCond {
            kind,
            params: vec![level],
            ..QuestCond::default()
        }
    }

    #[test]
    fn the_cond_table_is_sorted_by_kind_without_repeats() {
        assert!(is_sorted_without_repeats(CONDS, |handler| handler.kind));
    }

    #[test]
    fn an_unknown_or_unsupported_cond_never_holds() {
        let mut world = World::new();
        world.insert_resource(Handlers {
            conds: TEST_CONDS,
            ..Handlers::BUILT
        });
        let cx = CondCx {
            world: &world,
            player: Entity::PLACEHOLDER,
            main: MainQuestId(1),
        };
        let level = TypeName::Known(QuestCondType::PlayerLevelEqualGreater);
        let unsupported = TypeName::Known(QuestCondType::StateEqual);
        let unknown = TypeName::Unknown("QUEST_COND_FROM_A_LATER_CLIENT".into());

        assert!(eval_conds(&cx, LogicType::And, &[cond(level.clone(), 2)]));
        assert!(!eval_conds(&cx, LogicType::And, &[cond(level.clone(), 1)]));
        let either = [cond(unsupported, 2), cond(level, 2)];
        assert!(eval_conds(&cx, LogicType::Or, &either));
        assert!(!eval_conds(&cx, LogicType::And, &either));
        assert!(!eval_conds(&cx, LogicType::Or, &[cond(unknown, 2)]));
        assert!(eval_conds(&cx, LogicType::And, &[]));
    }
}
