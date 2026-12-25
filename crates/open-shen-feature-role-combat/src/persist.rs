//! The save parts: the run in progress, and the season's record.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::AvatarId;

use crate::event::{Card, CardKind, Event, PLAIN, PLAIN_OFFERS};
use crate::fight::level::Act;
use crate::proto::cast_bin::Source;
use crate::proto::{
    ActBin, CastBin, EffectsBin, EventBin, RoleCombatCompBin, RunBin, SeasonRecordBin, TarotBin,
};
use crate::record::SeasonRecord;
use crate::run::cast::{CastSource, Member};
use crate::run::{Effects, RoleCombat, Run, RunState, TarotAct};
use crate::{DifficultyId, ScheduleId, TrialAvatarId};

pub const RUN: PersistEntry = PersistEntry {
    tag: "feature-role-combat/run",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<RoleCombat>,
    save: save_run,
    load: load_run,
};

pub const RECORD: PersistEntry = PersistEntry {
    tag: "feature-role-combat/record",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<SeasonRecord>,
    save: save_record,
    load: load_record,
};

fn save_run(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let role_combat = cx.root().get::<RoleCombat>().cloned().unwrap_or_default();
    let bin = RoleCombatCompBin {
        run: role_combat.run.as_ref().map(run_to_bin),
        ..RoleCombatCompBin::default()
    };
    bin.encode(out);

    Ok(())
}

fn load_run(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = RoleCombatCompBin::decode(bytes)?;

    let loaded = RoleCombat { run: bin.run.and_then(run_from_bin) };
    cx.world().entity_mut(root).insert(loaded);

    Ok(())
}

fn run_to_bin(run: &Run) -> RunBin {
    let picked = run.picked.and_then(|index| u32::try_from(index + 1).ok());

    RunBin {
        schedule_id: run.schedule.id,
        schedule_repeat: run.schedule.repeat,
        difficulty_id: run.difficulty.0,
        state: run.state as u32,
        coin: run.coin,
        team: run.team.iter().map(|avatar| avatar.0).collect(),
        principal: run.principal.iter().map(member_to_bin).collect(),
        alternates: run.alternates.iter().copied().map(cast_to_bin).collect(),
        won_rounds: run.won_rounds,
        act: Some(act_to_bin(run.act)),
        next_levels: run.next_levels.clone(),
        tarots: run.tarots.iter().map(tarot_to_bin).collect(),
        star_rounds: run.star_rounds.clone(),
        offers: run.offers.iter().copied().map(cast_to_bin).collect(),
        avatar_refreshes: run.avatar_refreshes,
        events: run.events.iter().map(event_to_bin).collect(),
        picked: picked.unwrap_or(0),
        event_refreshes: run.event_refreshes,
        chances: run.chances.clone(),
        builds: run.builds.clone(),
        extra_alternates: run.extra_alternates,
        effects: Some(effects_to_bin(&run.effects)),
        ..RunBin::default()
    }
}

/// No fight is under way after a load.
///
/// `None` for a run whose next round never rolled its level.
fn run_from_bin(bin: RunBin) -> Option<Run> {
    let mut next_levels = bin.next_levels;
    if next_levels.is_empty() && bin.next_level != 0 {
        next_levels.push(bin.next_level);
    }

    if next_levels.is_empty() {
        return None;
    }

    let member = |bin: &CastBin| cast_from_bin(bin).map(|source| Member { source, used: bin.used });
    let events: Vec<Event> = bin.events.iter().filter_map(event_from_bin).collect();
    let picked = usize::try_from(bin.picked)
        .ok()
        .and_then(|place| place.checked_sub(1))
        .filter(|index| *index < events.len());

    let mut run = Run {
        schedule: ScheduleId { id: bin.schedule_id, repeat: bin.schedule_repeat },
        difficulty: DifficultyId(bin.difficulty_id),
        state: RunState::from_wire(bin.state),
        coin: bin.coin,
        team: bin.team.into_iter().map(AvatarId).collect(),
        principal: bin.principal.iter().filter_map(member).collect(),
        alternates: bin.alternates.iter().filter_map(cast_from_bin).collect(),
        won_rounds: bin.won_rounds,
        act: act_from_bin(&bin.act.unwrap_or_default()),
        next_levels,
        tarots: bin.tarots.iter().map(tarot_from_bin).collect(),
        star_rounds: bin.star_rounds,
        offers: bin.offers.iter().filter_map(cast_from_bin).collect(),
        avatar_refreshes: bin.avatar_refreshes,
        events,
        picked,
        event_refreshes: bin.event_refreshes,
        chances: bin.chances,
        builds: bin.builds,
        extra_alternates: bin.extra_alternates,
        effects: effects_from_bin(&bin.effects.unwrap_or_default()),
        ..Run::default()
    };
    run.refund_empty_event();

    Some(run)
}

fn cast_to_bin(source: CastSource) -> CastBin {
    match source {
        CastSource::Own(avatar) => CastBin {
            source: Some(Source::AvatarId(avatar.0)),
            ..CastBin::default()
        },
        CastSource::Trial(trial, avatar) => CastBin {
            source: Some(Source::TrialId(trial.0)),
            trial_avatar_id: avatar.0,
            ..CastBin::default()
        },
    }
}

fn member_to_bin(member: &Member) -> CastBin {
    CastBin { used: member.used, ..cast_to_bin(member.source) }
}

fn cast_from_bin(bin: &CastBin) -> Option<CastSource> {
    Some(match *bin.source.as_ref()? {
        Source::AvatarId(id) => CastSource::Own(AvatarId(id)),
        Source::TrialId(id) => CastSource::Trial(TrialAvatarId(id), AvatarId(bin.trial_avatar_id)),
    })
}

fn act_to_bin(act: Act) -> ActBin {
    ActBin {
        level: act.level,
        round: act.round,
        tarot: act.tarot,
        ..ActBin::default()
    }
}

fn act_from_bin(bin: &ActBin) -> Act {
    Act {
        level: bin.level,
        round: bin.round,
        tarot: bin.tarot,
    }
}

fn tarot_to_bin(act: &TarotAct) -> TarotBin {
    TarotBin {
        level: act.level,
        is_won: act.is_won,
        has_star: act.has_star,
        ..TarotBin::default()
    }
}

fn tarot_from_bin(bin: &TarotBin) -> TarotAct {
    TarotAct {
        level: bin.level,
        is_won: bin.is_won,
        has_star: bin.has_star,
    }
}

fn event_to_bin(event: &Event) -> EventBin {
    let mut bin = EventBin {
        kind: event.kind as u32,
        quality: event.quality,
        offers: event.offers,
        cost: event.cost,
        redraws: event.redraws,
        tag: event.tag,
        act: Some(act_to_bin(event.act)),
        ..EventBin::default()
    };
    for card in &event.cards {
        match *card {
            Card::Avatar(source) => bin.avatar_cards.push(cast_to_bin(source)),
            Card::Chance(id) => bin.chance_cards.push(id),
            Card::Blessing(id) => bin.blessing_cards.push(id),
        }
    }

    bin
}

/// An event of an unknown kind is dropped.
fn event_from_bin(bin: &EventBin) -> Option<Event> {
    let avatars = bin.avatar_cards.iter().filter_map(cast_from_bin);
    let chances = bin.chance_cards.iter().copied();
    let blessings = bin.blessing_cards.iter().copied();

    let kind = CardKind::from_wire(bin.kind)?;
    // A save from before events had their own count.
    let offers = if bin.offers == 0 && kind != CardKind::Fight {
        PLAIN_OFFERS
    } else {
        bin.offers
    };

    Some(Event {
        kind,
        quality: bin.quality.max(PLAIN),
        offers,
        cost: bin.cost,
        redraws: bin.redraws,
        tag: bin.tag,
        act: act_from_bin(&bin.act.clone().unwrap_or_default()),
        cards: avatars
            .map(Card::Avatar)
            .chain(chances.map(Card::Chance))
            .chain(blessings.map(Card::Blessing))
            .collect(),
    })
}

fn effects_to_bin(effects: &Effects) -> EffectsBin {
    EffectsBin {
        run_coin: effects.run_coin,
        act_coin: effects.act_coin,
        no_avatar: effects.no_avatar,
        events: effects.events,
        avatar_offers: effects.avatar_offers,
        avatar_refreshes: effects.avatar_refreshes,
        companion_cost: effects.companion_cost,
        invitation_cost: effects.invitation_cost,
        blessing_cost: effects.blessing_cost,
        companion_cards: effects.companion_cards,
        cache_cards: effects.cache_cards,
        cache_redraws: effects.cache_redraws,
        sure_companion: effects.sure_companion,
        coin_reserve: effects.coin_reserve,
        blessing_levels: effects.blessing_levels,
        marked: effects.marked.map_or(0, |avatar| avatar.0),
        marked_coin: effects.marked_coin,
        ..EffectsBin::default()
    }
}

fn effects_from_bin(bin: &EffectsBin) -> Effects {
    Effects {
        run_coin: bin.run_coin,
        act_coin: bin.act_coin,
        no_avatar: bin.no_avatar,
        events: bin.events,
        avatar_offers: bin.avatar_offers,
        avatar_refreshes: bin.avatar_refreshes,
        companion_cost: bin.companion_cost,
        invitation_cost: bin.invitation_cost,
        blessing_cost: bin.blessing_cost,
        companion_cards: bin.companion_cards,
        cache_cards: bin.cache_cards,
        cache_redraws: bin.cache_redraws,
        sure_companion: bin.sure_companion,
        coin_reserve: bin.coin_reserve,
        blessing_levels: bin.blessing_levels,
        marked: (bin.marked != 0).then_some(AvatarId(bin.marked)),
        marked_coin: bin.marked_coin,
    }
}

fn save_record(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let record = cx.root().get::<SeasonRecord>().cloned().unwrap_or_default();
    record_to_bin(&record).encode(out);

    Ok(())
}

fn load_record(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let record = record_from_bin(SeasonRecordBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(record);

    Ok(())
}

fn record_to_bin(record: &SeasonRecord) -> SeasonRecordBin {
    SeasonRecordBin {
        schedule_id: record.schedule.id,
        schedule_repeat: record.schedule.repeat,
        best_round: record.best_round,
        best_difficulty: record.best_difficulty,
        star_rounds: record.star_rounds.clone(),
        medal_count: record.medal_count,
        tarot_count: record.tarot_count,
        taken_rounds: record.taken_rounds.clone(),
        taken_tarots: record.taken_tarots.clone(),
        finished_runs: record.finished_runs,
        history_round: record.history_round,
        star_tarots: record.star_tarots.clone(),
        taken_medals: record.taken_medals.clone(),
        history_tarots: record.history_tarots,
        taken_one_offs: record.taken_one_offs.clone(),
        taken_one_off_tarots: record.taken_one_off_tarots.clone(),
        ..SeasonRecordBin::default()
    }
}

fn record_from_bin(bin: SeasonRecordBin) -> SeasonRecord {
    SeasonRecord {
        schedule: ScheduleId { id: bin.schedule_id, repeat: bin.schedule_repeat },
        best_round: bin.best_round,
        best_difficulty: bin.best_difficulty,
        star_rounds: bin.star_rounds,
        medal_count: bin.medal_count,
        tarot_count: bin.tarot_count,
        taken_rounds: bin.taken_rounds,
        taken_tarots: bin.taken_tarots,
        finished_runs: bin.finished_runs,
        history_round: bin.history_round,
        star_tarots: bin.star_tarots,
        taken_medals: bin.taken_medals,
        // A save from before it was kept has at least the season's.
        history_tarots: bin.history_tarots.max(bin.tarot_count),
        taken_one_offs: bin.taken_one_offs,
        taken_one_off_tarots: bin.taken_one_off_tarots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::Fight;
    use crate::testing::*;

    fn reload(run: &Run) -> Option<Run> {
        let mut bytes = Vec::new();
        run_to_bin(run).encode(&mut bytes);

        run_from_bin(RunBin::decode(&bytes).unwrap())
    }

    /// A run with something in every field a save keeps.
    fn full_run() -> Run {
        let act = Act { level: SECOND_LEVEL, round: 2, tarot: 1 };
        let companion = Event {
            cards: vec![
                Card::Avatar(CastSource::Own(ALTERNATE)),
                Card::Chance(COIN_CHANCE),
                Card::Blessing(STREAM_ORIGIN),
            ],
            tag: STREAM_BLESSING,
            redraws: 1,
            ..Event::companion()
        };
        let tarot = TarotAct { level: TAROT_LEVEL, is_won: true, has_star: true };
        let mut run = Run {
            team: vec![FURINA],
            won_rounds: 1,
            act,
            tarots: vec![tarot],
            star_rounds: vec![1],
            offers: vec![CastSource::Own(ALTERNATE)],
            avatar_refreshes: 1,
            events: vec![Event::fight(act), companion],
            picked: Some(1),
            chances: vec![COIN_CHANCE],
            builds: vec![STREAM_ORIGIN],
            extra_alternates: 1,
            effects: Effects {
                run_coin: 15,
                act_coin: -30,
                no_avatar: true,
                events: 1,
                avatar_offers: 2,
                avatar_refreshes: 3,
                companion_cost: -10,
                invitation_cost: -20,
                blessing_cost: 10,
                companion_cards: 4,
                cache_cards: 5,
                cache_redraws: 6,
                sure_companion: 7,
                coin_reserve: 80,
                blessing_levels: 8,
                marked: Some(FURINA),
                marked_coin: 20,
            },
            ..run_at_start()
        };
        run.principal[1].used = 2;

        run
    }

    #[test]
    fn a_run_survives_its_save_part_without_its_fight() {
        let run = full_run();
        let fighting = Run { fight: Fight::UnderWay, ..run.clone() };

        assert_eq!(reload(&fighting), Some(run));
    }

    #[test]
    fn a_run_saved_before_events_and_rounds_had_their_own_counts_goes_on() {
        let mut bin = run_to_bin(&full_run());
        bin.next_level = std::mem::take(&mut bin.next_levels)[0];
        for event in &mut bin.events {
            (event.quality, event.offers) = (0, 0);
        }

        let run = run_from_bin(bin).unwrap();

        assert_eq!(run.next_levels, full_run().next_levels);
        assert_eq!(
            (run.events[1].quality, run.events[1].offers),
            (PLAIN, PLAIN_OFFERS)
        );
    }

    #[test]
    fn a_save_stuck_on_an_event_without_cards_gets_its_coin_back() {
        let mut stuck = full_run();
        stuck.coin = 20;
        stuck.events[1].cards.clear();

        let run = reload(&stuck).unwrap();

        let cost = stuck.cost(&stuck.events[1]);
        assert_eq!((run.coin, run.picked), (20 + cost, None));
        assert_eq!(run.events, stuck.events[..1]);
    }

    #[test]
    fn a_run_that_never_rolled_its_next_level_is_dropped() {
        let old = RunBin {
            schedule_id: 31,
            difficulty_id: 127,
            ..RunBin::default()
        };

        assert_eq!(run_from_bin(old), None);
    }

    #[test]
    fn a_season_s_record_survives_its_save_part() {
        let record = SeasonRecord {
            schedule: ScheduleId { id: 31, repeat: 2 },
            best_round: 6,
            best_difficulty: 126,
            star_rounds: vec![1, 3],
            medal_count: 3,
            tarot_count: 1,
            taken_rounds: vec![1, 2],
            taken_tarots: vec![1],
            finished_runs: 4,
            history_round: 8,
            star_tarots: vec![2],
            taken_medals: vec![3],
            history_tarots: 2,
            taken_one_offs: vec![1, 2, 3],
            taken_one_off_tarots: vec![1],
        };

        let mut bytes = Vec::new();
        record_to_bin(&record).encode(&mut bytes);

        assert_eq!(
            record_from_bin(SeasonRecordBin::decode(&bytes).unwrap()),
            record
        );
    }
}
