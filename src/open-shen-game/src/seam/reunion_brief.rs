//! The Paimon menu's `ReunionBriefInfoReq` answered in every build, feature-reunion or not.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ReunionBriefInfoReq, ReunionBriefInfoRsp};

pub(super) fn register(r: &mut Registrar) {
    r.on_request_fallback(on_brief_info);
}

/// Official with no reunion running: `SUCC`, not activated, no brief.
fn on_brief_info(_: &mut World, _: &HandlerCtx, _: ReunionBriefInfoReq) -> ReunionBriefInfoRsp {
    ReunionBriefInfoRsp::default()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::Retcode;
    use open_shen_types::{ClientSeq, Uid};

    use super::*;

    const RUNNING_REUNION: Plugin = Plugin {
        name: "running-reunion",
        api: 1,
        build: |r| r.on_request(running),
    };

    fn running(_: &mut World, _: &HandlerCtx, _: ReunionBriefInfoReq) -> ReunionBriefInfoRsp {
        ReunionBriefInfoRsp {
            is_activate: true,
            ..Default::default()
        }
    }

    fn answer(registry: &Registry) -> ReunionBriefInfoRsp {
        let mut world = World::new();
        let ctx = HandlerCtx {
            uid: Uid(1),
            player: world.spawn_empty().id(),
            client_seq: ClientSeq::default(),
            sent_ms: None,
        };
        let Some(Handler::Request(handler)) = registry.handler(MessageKind::ReunionBriefInfoReq)
        else {
            panic!("no handler for ReunionBriefInfoReq");
        };
        let request = ReunionBriefInfoReq::default();

        ReunionBriefInfoRsp::try_from(handler(&mut world, &ctx, request.into())).unwrap()
    }

    #[test]
    fn the_stock_build_answers_the_brief_as_not_activated() {
        let registry = crate::GameBuilder::stock().assemble().unwrap().registry;

        let rsp = answer(&registry);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(!rsp.is_activate);
        assert_eq!(rsp.reunion_brief_info, None);
    }

    #[test]
    fn a_plugin_answering_the_brief_wins_over_the_fallback() {
        let mut registrar = Registrar::new();
        registrar.add(super::super::PLUGIN);
        registrar.add(RUNNING_REUNION);
        let registry = registrar.finish().unwrap();

        assert!(answer(&registry).is_activate);
    }
}
