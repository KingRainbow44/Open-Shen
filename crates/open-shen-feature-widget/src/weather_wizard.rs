//! The weather wizard: its gadget chain level on the team entity, its shield to the client.

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::scene_progress::chain_level;
use open_shen_proto::game::WidgetWeatherWizardDataNotify;

use crate::config::WidgetConfig;
use crate::kind::WidgetKind;
use crate::slot::WidgetSlots;
use crate::state::WidgetState;
use crate::use_plan::WidgetEffect;
use crate::{ApplyWidgetEffect, send_to};

/// Official `isSlotOccupied(FlyAttach)`, which is when the wizard listens at all.
fn slotted(world: &World, player: Entity) -> Option<WidgetConfig> {
    let data = world.resource::<GameData>().0.clone();
    let material = world.get::<WidgetSlots>(player)?.attach_avatar?;
    let config = WidgetConfig::find(&data, material)?;
    (config.kind == Some(WidgetKind::WeatherWizard)).then_some(config)
}

/// Official `updateRelatedTeamEntitySgv`: nothing while the chain has no record.
fn level_value(world: &World, player: Entity, config: &WidgetConfig) -> Option<WidgetEffect> {
    let level = chain_level(world, player, config.gadget_chain?)?;
    Some(WidgetEffect::SetTeamGlobalValue {
        key: config.level_sgv_key.clone()?,
        value: level as f32,
    })
}

/// Official `onAttachAvatar` and `onPostEnterSceneEvent`: the chain level, then the shield.
pub fn refresh(world: &mut World, player: Entity) -> Option<WidgetEffect> {
    let config = slotted(world, player)?;
    let effect = level_value(world, player, &config);
    let shield = world
        .get::<WidgetState>(player)
        .map_or(0, |state| state.shield);
    let notify = WidgetWeatherWizardDataNotify {
        shield_value: shield,
        ..WidgetWeatherWizardDataNotify::default()
    };
    send_to(world, player, notify);
    effect
}

/// Official `onGadgetChainSetLevelEvent`, for the wizard's own chain only.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::GadgetChainLevelChanged { chain_id, .. } = event.kind else {
        return;
    };
    let Some(config) = slotted(world, event.player) else {
        return;
    };
    if config.gadget_chain != Some(chain_id) {
        return;
    }

    if let Some(effect) = level_value(world, event.player, &config) {
        request(
            world,
            ApplyWidgetEffect {
                uid: event.uid,
                effect,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_core::scene_progress::GadgetChains;
    use open_shen_proto::game::{SetWidgetSlotReq, SetWidgetSlotRsp, WidgetSlotOp};

    use super::*;
    use crate::config::AbilityScope;
    use crate::testing::*;

    fn chain_at(harness: &mut Harness, chain_id: u32, level: u32) {
        let chains = GadgetChains(BTreeMap::from([(chain_id, level)]));
        harness.world.entity_mut(harness.player).insert(chains);
    }

    fn changed(harness: &mut Harness, chain_id: u32) {
        let kind = PlayerEventKind::GadgetChainLevelChanged {
            chain_id,
            old_level: 1,
            level: 2,
        };
        let event = PlayerEvent {
            uid: UID,
            player: harness.player,
            kind,
        };
        emit(&mut harness.world, event);
    }

    fn level(value: f32) -> WidgetEffect {
        WidgetEffect::SetTeamGlobalValue {
            key: WEATHER_SGV.to_owned(),
            value,
        }
    }

    fn attach_wizard(harness: &mut Harness) {
        let req = SetWidgetSlotReq {
            material_id: WEATHER_WIZARD.0,
            op: WidgetSlotOp::ATTACH,
            ..SetWidgetSlotReq::default()
        };
        let rsp: SetWidgetSlotRsp = harness.request(req);
        assert_eq!(rsp.retcode, 0);
    }

    #[test]
    fn slotting_the_wizard_sets_its_chain_level_and_sends_its_shield() {
        let mut harness = Harness::new();
        harness.give(WEATHER_WIZARD, 1);
        chain_at(&mut harness, WEATHER_CHAIN, 2);
        let mut entity = harness.world.entity_mut(harness.player);
        entity.entry::<WidgetState>().or_default().into_mut().shield = 3;

        attach_wizard(&mut harness);

        let ability = WidgetEffect::AttachAbility {
            group: WEATHER_WIZARD_ABILITY.to_owned(),
            scope: AbilityScope::Team,
        };
        assert_eq!(harness.effects(), [ability, level(2.0)]);
        let shield = harness.sent_of::<WidgetWeatherWizardDataNotify>();
        assert_eq!(shield[0].shield_value, 3);
    }

    #[test]
    fn only_the_wizards_own_chain_moves_its_value() {
        let mut harness = Harness::new();
        harness.give(WEATHER_WIZARD, 1);
        changed(&mut harness, WEATHER_CHAIN);
        let unslotted = harness.effects();
        attach_wizard(&mut harness);
        harness.effects();
        chain_at(&mut harness, WEATHER_CHAIN, 4);

        changed(&mut harness, WEATHER_CHAIN + 1);
        let other = harness.effects();
        changed(&mut harness, WEATHER_CHAIN);

        assert_eq!((unslotted, other), (vec![], vec![]));
        assert_eq!(harness.effects(), [level(4.0)]);
    }

    #[test]
    fn entering_a_scene_without_the_wizard_or_its_chain_record_sets_nothing() {
        let mut harness = Harness::new();
        harness.give(WEATHER_WIZARD, 1);

        let unslotted = refresh(&mut harness.world, harness.player);
        let quiet = harness.sent_of::<WidgetWeatherWizardDataNotify>();
        attach_wizard(&mut harness);
        harness.sent();
        let unrecorded = refresh(&mut harness.world, harness.player);

        assert_eq!((unslotted, quiet.len()), (None, 0));
        assert_eq!(unrecorded, None);
        let shield = harness.sent_of::<WidgetWeatherWizardDataNotify>();
        assert_eq!(shield[0].shield_value, 0);
    }
}
