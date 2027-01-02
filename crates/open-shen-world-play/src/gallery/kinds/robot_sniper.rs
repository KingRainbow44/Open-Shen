//! The gun fight at the robots, played on a page that shows what the script tells it.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GalleryContext, GalleryContextEntry, GalleryContextInfo, GalleryContextNotify, SceneGalleryInfo,
};
use open_shen_types::Retcode;

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::recipients;

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::RobotSniper,
    init,
    can_start: None,
    on_start: None,
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_info),
    settle_detail: None,
    update_score: Some(update_score),
    on_avatar_died: None,
};

/// The client knows this title, and takes any other for the state.
const END_PHASE: &str = "SniperEndPhase";
const STATE: &str = "SniperState";

/// What the page shows, on the gallery entity.
#[derive(Component, Clone, Debug, Default, PartialEq)]
struct SniperState {
    /// Of 100.
    health: f64,
    /// How cracked the screen is.
    injury: i64,
    hud_state: bool,
    health_bar: bool,
    /// Whether the gun shoots.
    fire_state: bool,
}

impl SniperState {
    /// Takes the values the update names, the others stay.
    fn merge(&mut self, update: &ScoreUpdate) {
        if let Some(health) = update.floats.get("health") {
            self.health = *health;
        }
        if let Some(injury) = update.numbers.get("injury") {
            self.injury = *injury;
        }

        self.hud_state = update.flag("hud_state").unwrap_or(self.hud_state);
        self.health_bar = update.flag("health_bar").unwrap_or(self.health_bar);
        self.fire_state = update.flag("fire_state").unwrap_or(self.fire_state);
    }

    /// The page reads a value left out as 0 or off, so it always gets all of them.
    fn context(&self) -> GalleryContext {
        let values = [
            ("Health", self.health.to_string()),
            ("Injury", self.injury.to_string()),
            ("HUDSTATE", self.hud_state.to_string()),
            ("HEALTHBAR", self.health_bar.to_string()),
            ("FIRESTATE", self.fire_state.to_string()),
        ];

        context(STATE, values)
    }
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world.entity_mut(gallery).insert(SniperState::default());

    Ok(())
}

/// Table keys `health`, `injury`, `hud_state`, `health_bar` and `fire_state`, or `end_phase` alone.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let ended = update.get("end_phase");
    if ended != 0 {
        let end = context(END_PHASE, [("Phase", ended.to_string())]);
        send_context(world, gallery, end);
        return Ok(());
    }

    let mut state = world.get_mut::<SniperState>(gallery).ok_or(Retcode::FAIL)?;
    state.merge(update);
    let context = state.context();
    send_context(world, gallery, context);

    Ok(())
}

/// Fills the gallery a client makes anew after a reconnect, or its gun stays dead.
fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(state) = world.get::<SniperState>(gallery) else {
        return;
    };

    info.context_info = Some(GalleryContextInfo {
        data_list: vec![state.context()],
        ..GalleryContextInfo::default()
    });
}

fn context<const N: usize>(title: &str, values: [(&str, String); N]) -> GalleryContext {
    let value_map = values.map(|(key, value)| (key.to_owned(), value)).into();
    let entry = GalleryContextEntry { value_map, ..GalleryContextEntry::default() };

    GalleryContext {
        title: title.to_owned(),
        entry_list: vec![entry],
        ..GalleryContext::default()
    }
}

fn send_context(world: &mut World, gallery: Entity, context: GalleryContext) {
    let notify = GalleryContextNotify {
        data: Some(context),
        ..GalleryContextNotify::default()
    };

    let players = recipients(world, gallery);
    send(world, Recipient::Players(players), notify);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::gallery::{scene_info, start, update_player_score};
    use crate::testing::*;

    fn flags(entries: &[(&str, bool)]) -> ScoreUpdate {
        let flags = entries.iter().map(|(key, flag)| ((*key).to_owned(), *flag));
        ScoreUpdate { flags: flags.collect(), ..ScoreUpdate::default() }
    }

    /// The title and the only entry of each context `updates` send.
    fn contexts(updates: &[ScoreUpdate]) -> Vec<(String, BTreeMap<String, String>)> {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, SNIPER).unwrap();
        harness.settle();

        for update in updates {
            update_player_score(&mut harness.world, gallery, update).unwrap();
        }
        harness.settle();

        let sent = harness.sent::<GalleryContextNotify>();
        sent.into_iter()
            .map(|(_, notify)| {
                let mut context = notify.data.expect("a context");
                assert_eq!(context.entry_list.len(), 1);
                (context.title, context.entry_list.remove(0).value_map)
            })
            .collect()
    }

    fn map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn each_update_sends_the_whole_state_as_the_page_forgets_what_is_left_out() {
        let shooting = ScoreUpdate {
            floats: [("health".to_owned(), 100.0)].into(),
            ..flags(&[
                ("hud_state", true),
                ("health_bar", true),
                ("fire_state", true),
            ])
        };
        let hit = ScoreUpdate {
            floats: [("health".to_owned(), 62.5), ("injury".to_owned(), 1.0)].into(),
            numbers: [("injury".to_owned(), 1)].into(),
            ..ScoreUpdate::default()
        };

        let sent = contexts(&[shooting, hit, flags(&[("fire_state", false)])]);

        let state = |health, injury, fire| {
            let values = map(&[
                ("Health", health),
                ("Injury", injury),
                ("HUDSTATE", "true"),
                ("HEALTHBAR", "true"),
                ("FIRESTATE", fire),
            ]);

            (STATE.to_owned(), values)
        };
        let expected = [
            state("100", "0", "true"),
            state("62.5", "1", "true"),
            state("62.5", "1", "false"),
        ];
        assert_eq!(sent, expected);
    }

    #[test]
    fn the_gallery_s_info_brings_the_state_back_to_a_client_that_lost_it() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, SNIPER).unwrap();
        let shooting = flags(&[("fire_state", true)]);
        update_player_score(&mut harness.world, gallery, &shooting).unwrap();

        let info = scene_info(&harness.world, gallery).unwrap();

        let contexts = info.context_info.expect("contexts").data_list;
        let [state] = contexts.as_slice() else {
            panic!("one context expected, got {contexts:?}");
        };
        assert_eq!(state.title, STATE);
        assert_eq!(state.entry_list[0].value_map["FIRESTATE"], "true");
    }

    #[test]
    fn an_ended_phase_goes_out_under_its_own_title_without_the_state() {
        let ended = ScoreUpdate {
            numbers: [("end_phase".to_owned(), 2)].into(),
            ..ScoreUpdate::default()
        };

        let sent = contexts(&[ended]);

        assert_eq!(sent, [(END_PHASE.to_owned(), map(&[("Phase", "2")]))]);
    }
}
