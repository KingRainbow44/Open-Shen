pub(crate) mod cast;
pub(crate) mod guest;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::RoleCombatState;
use open_shen_resources::{RoleCombatDifficultyRow, RoleCombatTables};
use open_shen_types::{AvatarId, DungeonId, Retcode};

use crate::event::{Event, sample};
use crate::fight::level::{Act, roll_fights, roll_rule, tarot_rules};
use crate::fight::settle::ActOutcome;
use crate::fight::target::TargetProgress;
use crate::run::cast::{Cast, CastSource, Member, VIGOR};
use crate::{DifficultyId, ScheduleId};

const FIRST_ROUND: u32 = 1;
/// How many alternates a won act offers to join the Principal Cast.
const REWARD_AVATARS: u32 = 2;

/// The client's run state enum, with its wire values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RunState {
    #[default]
    None = 0,
    ReadySelectAvatar = 1,
    ReadySelectCard = 2,
    ReadyEnterFight = 3,
    AllFinish = 4,
    WaitAllFinish = 5,
}

impl RunState {
    pub(crate) const ALL: [Self; 6] = [
        Self::None,
        Self::ReadySelectAvatar,
        Self::ReadySelectCard,
        Self::ReadyEnterFight,
        Self::AllFinish,
        Self::WaitAllFinish,
    ];

    /// An unknown saved value reads as `None`, the state the client clears the run on.
    pub(crate) fn from_wire(value: u32) -> Self {
        Self::ALL
            .into_iter()
            .find(|state| *state as u32 == value)
            .unwrap_or_default()
    }

    /// An act may be entered from each: an avatar pick still open is made for the player.
    pub(crate) const fn is_ready(self) -> bool {
        matches!(
            self,
            Self::ReadySelectAvatar | Self::ReadySelectCard | Self::ReadyEnterFight
        )
    }

    pub(crate) const fn wire(self) -> RoleCombatState {
        match self {
            Self::None => RoleCombatState::NONE,
            Self::ReadySelectAvatar => RoleCombatState::READY_SELECT_AVATAR,
            Self::ReadySelectCard => RoleCombatState::READY_SELECT_CARD,
            Self::ReadyEnterFight => RoleCombatState::READY_ENTER_FIGHT,
            Self::AllFinish => RoleCombatState::ALL_FINISH,
            Self::WaitAllFinish => RoleCombatState::WAIT_ALL_FINISH,
        }
    }
}

/// The act's fight, unsaved: no instance outlives a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Fight {
    #[default]
    Idle,
    /// The start fight request entered this dungeon, and the act starts on arriving in it.
    Entering(DungeonId, Act),
    UnderWay,
}

/// An arcana act the run has opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TarotAct {
    pub(crate) level: u32,
    pub(crate) is_won: bool,
    pub(crate) has_star: bool,
}

/// What the caches a run took change, `act_coin` and `no_avatar` for its next win alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Effects {
    pub(crate) run_coin: i32,
    pub(crate) act_coin: i32,
    pub(crate) no_avatar: bool,
    pub(crate) events: u32,
    pub(crate) avatar_offers: u32,
    pub(crate) avatar_refreshes: u32,
    /// What every companion event costs more or less, an invitation's own change on top.
    pub(crate) companion_cost: i32,
    pub(crate) invitation_cost: i32,
    pub(crate) blessing_cost: i32,
    pub(crate) companion_cards: u32,
    pub(crate) cache_cards: u32,
    pub(crate) cache_redraws: u32,
    /// The cards of the companion every queue has, 0 without one.
    pub(crate) sure_companion: u32,
    /// Paid the first time the run has no coin.
    pub(crate) coin_reserve: u32,
    pub(crate) blessing_levels: u32,
    /// The member a cache marked, and what winning this round with it pays.
    pub(crate) marked: Option<AvatarId>,
    pub(crate) marked_coin: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) schedule: ScheduleId,
    pub(crate) difficulty: DifficultyId,
    pub(crate) state: RunState,
    pub(crate) principal: Vec<Member>,
    pub(crate) alternates: Vec<CastSource>,
    pub(crate) coin: u32,
    pub(crate) won_rounds: u32,
    /// The act picked or entered last, its level 0 before the first.
    pub(crate) act: Act,
    /// The levels the next round offers to fight.
    pub(crate) next_levels: Vec<u32>,
    pub(crate) tarots: Vec<TarotAct>,
    pub(crate) star_rounds: Vec<u32>,
    /// The last act team the page had accepted, fielded when the act is entered.
    pub(crate) team: Vec<AvatarId>,
    /// The alternates a won act offers, one of which joins.
    pub(crate) offers: Vec<CastSource>,
    pub(crate) avatar_refreshes: u32,
    pub(crate) events: Vec<Event>,
    pub(crate) picked: Option<usize>,
    pub(crate) event_refreshes: u32,
    pub(crate) chances: Vec<u32>,
    /// The `RoleCombatBuildRow`s taken, in order.
    pub(crate) builds: Vec<u32>,
    /// How many alternates past the difficulty's count the cast pick brought.
    pub(crate) extra_alternates: u32,
    pub(crate) effects: Effects,
    pub(crate) fight: Fight,
    /// Unsaved: the fight's targets, counted from 0 on each arrival.
    pub(crate) targets: Vec<TargetProgress>,
}

impl Run {
    /// Each alternate past the difficulty's count opens the run with more coin.
    pub(crate) fn start(
        schedule: ScheduleId,
        difficulty: &RoleCombatDifficultyRow,
        cast: Cast,
    ) -> Self {
        let alternates = u32::try_from(cast.alternates.len()).unwrap_or(u32::MAX);
        let extra_alternates = alternates
            .saturating_sub(difficulty.alternate_count)
            .min(difficulty.extra_alternates);

        Self {
            schedule,
            difficulty: DifficultyId(difficulty.difficulty_id),
            state: RunState::ReadySelectCard,
            principal: cast.principal.into_iter().map(Member::fresh).collect(),
            alternates: cast.alternates,
            coin: difficulty.opening_coin + extra_alternates * difficulty.extra_alternate_coin,
            extra_alternates,
            event_refreshes: difficulty.event_refreshes,
            ..Self::default()
        }
    }

    pub(crate) fn roll_next_levels(&mut self, tables: &RoleCombatTables, rng: &mut WorldRng) {
        self.next_levels = tables
            .difficulties
            .get(self.difficulty.0)
            .map_or_else(Vec::new, |row| {
                roll_fights(tables, row, self.next_round(), rng)
            });
    }

    pub(crate) fn next_round(&self) -> u32 {
        self.won_rounds + FIRST_ROUND
    }

    /// The acts to choose from: the round's own, then every open arcana act.
    pub(crate) fn fights(&self) -> Vec<Act> {
        let round = self.next_round();
        let own = self.next_levels.iter();
        let tarots = (1..)
            .zip(&self.tarots)
            .filter(|(_, act)| !act.is_won)
            .map(|(tarot, act)| Act { level: act.level, round, tarot });

        own.map(|level| Act { level: *level, round, tarot: 0 })
            .chain(tarots)
            .collect()
    }

    /// The act the start fight request enters: the one picked or lost, else the round's own.
    pub(crate) fn next_act(&self) -> Option<Act> {
        if self.state == RunState::ReadyEnterFight {
            return Some(self.act);
        }

        self.fights().first().copied()
    }

    /// The act the client's team page shows: the next one, once it may be entered.
    pub(crate) fn shown_act(&self) -> Act {
        if self.state != RunState::ReadySelectCard {
            return self.act;
        }

        self.next_act().unwrap_or_default()
    }

    /// Is the queue open? A picked act may still be changed for another event until it's entered.
    pub(crate) fn may_pick_event(&self) -> bool {
        let is_open = matches!(
            self.state,
            RunState::ReadySelectCard | RunState::ReadyEnterFight
        );

        is_open && self.fight == Fight::Idle
    }

    /// Ends the fight on a win or a quit and returns the act won.
    ///
    /// A loss keeps it for a retry.
    pub(crate) fn end_act(&mut self, outcome: ActOutcome) -> Option<Act> {
        if self.fight != Fight::UnderWay {
            return None;
        }

        match outcome {
            ActOutcome::Fail => None,
            ActOutcome::Cancel => {
                self.fight = Fight::Idle;
                None
            }
            ActOutcome::Success => {
                self.fight = Fight::Idle;
                Some(self.act)
            }
        }
    }

    /// Counts the won act and lays out what follows it.
    ///
    /// The last round's own act finishes the run.
    pub(crate) fn move_on(
        &mut self,
        tables: &RoleCombatTables,
        has_star: bool,
        rng: &mut WorldRng,
    ) {
        self.spend_vigor();
        if self.act.is_tarot() {
            self.win_tarot(has_star);
        } else {
            self.won_rounds += 1;
            if has_star {
                self.star_rounds.push(self.act.round);
            }
        }

        self.events.clear();
        self.picked = None;

        let forbidden = std::mem::take(&mut self.effects.no_avatar);
        self.effects.act_coin = 0;
        if !self.act.is_tarot() {
            self.forget_mark();
        }

        let rounds = tables
            .difficulties
            .get(self.difficulty.0)
            .map_or(0, |row| row.round_count);
        if self.won_rounds >= rounds {
            self.state = RunState::WaitAllFinish;
            return;
        }

        self.open_tarots(tables, rng);
        if !self.act.is_tarot() {
            self.roll_next_levels(tables, rng);
        }

        self.offer_avatars(forbidden, rng);
    }

    fn win_tarot(&mut self, has_star: bool) {
        let index = usize::try_from(self.act.tarot).unwrap_or(usize::MAX) - 1;
        if let Some(tarot) = self.tarots.get_mut(index) {
            tarot.is_won = true;
            tarot.has_star = has_star;
        }
    }

    /// An arcana act opens with the round its rule names and stays open.
    fn open_tarots(&mut self, tables: &RoleCombatTables, rng: &mut WorldRng) {
        let rules = tarot_rules(tables, self.difficulty.0);
        for rule in rules.into_iter().skip(self.tarots.len()) {
            if rule.round > self.next_round() {
                break;
            }

            let level = roll_rule(tables, rule, rng).unwrap_or(0);
            self.tarots.push(TarotAct { level, ..TarotAct::default() });
        }
    }

    /// Without an alternate to offer the run goes straight on to its events.
    fn offer_avatars(&mut self, forbidden: bool, rng: &mut WorldRng) {
        let count = REWARD_AVATARS + self.effects.avatar_offers;
        self.avatar_refreshes = self.effects.avatar_refreshes;
        self.offers = if forbidden {
            Vec::new()
        } else {
            sample(&self.alternates, count, rng)
        };
        self.state = if self.offers.is_empty() {
            RunState::ReadySelectCard
        } else {
            RunState::ReadySelectAvatar
        };
    }

    pub(crate) fn reroll_avatars(&mut self, rng: &mut WorldRng) -> Result<(), Retcode> {
        if self.state != RunState::ReadySelectAvatar {
            return Err(Retcode::FAIL);
        }

        let Some(left) = self.avatar_refreshes.checked_sub(1) else {
            return Err(Retcode::ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH);
        };

        self.offer_avatars(false, rng);
        self.avatar_refreshes = left;

        Ok(())
    }

    /// The offered alternate at `index` joins the Principal Cast.
    pub(crate) fn pick_avatar(&mut self, index: u32) -> Result<CastSource, Retcode> {
        if self.state != RunState::ReadySelectAvatar {
            return Err(Retcode::FAIL);
        }

        let index = usize::try_from(index).map_err(|_| Retcode::FAIL)?;
        let source = *self.offers.get(index).ok_or(Retcode::FAIL)?;

        self.join(source);
        self.offers.clear();
        self.state = RunState::ReadySelectCard;

        Ok(source)
    }

    /// The first offer joins when the player goes on without picking.
    pub(crate) fn settle_avatar_pick(&mut self) -> bool {
        self.pick_avatar(0).is_ok()
    }

    pub(crate) fn join(&mut self, source: CastSource) {
        self.alternates.retain(|other| *other != source);
        self.principal.push(Member::fresh(source));
    }

    /// Returns who joined.
    pub(crate) fn join_random(
        &mut self,
        from: &[CastSource],
        count: u32,
        rng: &mut WorldRng,
    ) -> Vec<CastSource> {
        let joined = sample(from, count, rng);
        for source in &joined {
            self.join(*source);
        }

        joined
    }

    /// Marks a random member that may still fight.
    pub(crate) fn mark_member(&mut self, rng: &mut WorldRng) {
        let able: Vec<(AvatarId, u32)> = self
            .principal
            .iter()
            .filter(|member| member.used < VIGOR)
            .map(|member| (member.source.avatar(), 1))
            .collect();
        self.effects.marked = rng.pick_weighted(&able).copied();
    }

    fn forget_mark(&mut self) {
        self.effects.marked = None;
        self.effects.marked_coin = 0;
    }

    /// What a win with the marked member pays, once.
    pub(crate) fn take_marked_coin(&mut self) -> u32 {
        let fights = |marked: AvatarId| self.team.contains(&marked);
        if !self.effects.marked.is_some_and(fights) {
            return 0;
        }

        let coin = self.effects.marked_coin;
        self.forget_mark();

        coin
    }

    /// Every member of the act's team spends one vigor.
    fn spend_vigor(&mut self) {
        for member in &mut self.principal {
            if self.team.contains(&member.source.avatar()) {
                member.used += 1;
            }
        }
    }

    /// Returns the members that have vigor again.
    pub(crate) fn restore_vigor(
        &mut self,
        members: u32,
        vigor: u32,
        rng: &mut WorldRng,
    ) -> Vec<CastSource> {
        let spent: Vec<CastSource> = self
            .principal
            .iter()
            .filter(|member| member.used > 0)
            .map(|member| member.source)
            .collect();
        let picked = sample(&spent, members, rng);

        for member in &mut self.principal {
            if picked.contains(&member.source) {
                member.used = member.used.saturating_sub(vigor);
            }
        }

        picked
    }

    /// Up to `count` members out of vigor go back to the Alternate Cast, returned.
    pub(crate) fn recall_spent(&mut self, count: u32) -> Vec<CastSource> {
        let mut recalled = Vec::new();
        for _ in 0..count {
            let spent = self
                .principal
                .iter()
                .position(|member| member.used >= VIGOR);
            let Some(index) = spent else {
                break;
            };

            let member = self.principal.remove(index);
            self.alternates.push(member.source);
            recalled.push(member.source);
        }

        recalled
    }

    /// The fight the start fight request entered starts on arriving in its dungeon.
    ///
    /// A die retry's rejoin keeps it.
    pub(crate) fn arrive(&mut self, dungeon: DungeonId) -> bool {
        let Fight::Entering(entered, act) = self.fight else {
            return false;
        };
        if entered != dungeon {
            return false;
        }

        self.fight = Fight::UnderWay;
        self.act = act;
        self.state = RunState::ReadyEnterFight;
        self.picked = None;

        true
    }

    /// The last win's `WaitAllFinish` is followed by `AllFinish`, sent on leaving.
    pub(crate) fn finish_waiting(&mut self) -> bool {
        if self.state != RunState::WaitAllFinish {
            return false;
        }
        self.state = RunState::AllFinish;

        true
    }

    /// Leaving the act's scene ends a fight that a loss kept for its retry.
    pub(crate) fn leave(&mut self) {
        if self.fight == Fight::UnderWay {
            self.fight = Fight::Idle;
        }
    }

    pub(crate) fn is_finished(&self) -> bool {
        matches!(self.state, RunState::WaitAllFinish | RunState::AllFinish)
    }

    /// The run's stars, arcana acts included, which its medals count.
    pub(crate) fn medal_count(&self) -> u32 {
        let stars = self.star_rounds.len() + self.star_tarots().len();

        u32::try_from(stars).unwrap_or(u32::MAX)
    }

    /// The arcana acts with a star, counted from 1.
    pub(crate) fn star_tarots(&self) -> Vec<u32> {
        (1..)
            .zip(&self.tarots)
            .filter(|(_, act)| act.has_star)
            .map(|(tarot, _)| tarot)
            .collect()
    }

    pub(crate) fn won_tarots(&self) -> u32 {
        let won = self.tarots.iter().filter(|act| act.is_won).count();

        u32::try_from(won).unwrap_or(u32::MAX)
    }

    /// The coin after `delta`, `None` when it stays.
    pub(crate) fn change_coin(&mut self, delta: i64) -> Result<Option<u32>, Retcode> {
        let next = self.coin_after(delta)?;
        if next == self.coin {
            return Ok(None);
        }

        self.coin = next;

        Ok(Some(next))
    }

    /// What a run without any coin gets once from its cache.
    pub(crate) fn take_reserve(&mut self) -> Option<u32> {
        if self.coin > 0 || self.effects.coin_reserve == 0 {
            return None;
        }

        Some(std::mem::take(&mut self.effects.coin_reserve))
    }

    /// No limit is known, so only `u32` bounds the coin.
    pub(crate) fn coin_after(&self, delta: i64) -> Result<u32, Retcode> {
        let Some(next) = i64::from(self.coin).checked_add(delta) else {
            return Err(if delta > 0 {
                Retcode::ROLE_COMBAT_COIN_EXCEED_LIMIT
            } else {
                Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH
            });
        };
        if next < 0 {
            return Err(Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH);
        }

        u32::try_from(next).map_err(|_| Retcode::ROLE_COMBAT_COIN_EXCEED_LIMIT)
    }
}

/// Player entity: the Theater run, `None` between runs.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RoleCombat {
    pub(crate) run: Option<Run>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn rng() -> WorldRng {
        WorldRng::from_seed(11)
    }

    /// Wins the act `run` stands in, with its star when `has_star`.
    fn win(run: &mut Run, tarot: u32, has_star: bool) {
        run.act = Act { level: FIRST_LEVEL, round: run.next_round(), tarot };
        run.move_on(&role_combat_tables(), has_star, &mut rng());
    }

    #[test]
    fn a_new_run_opens_with_its_difficulty_s_coin_and_picks_its_events() {
        let run = run_at_start();

        assert_eq!(run.state, RunState::ReadySelectCard);
        assert_eq!(
            (run.coin, run.won_rounds, run.act.level),
            (OPENING_COIN, 0, 0)
        );
        assert_eq!((run.principal.len(), run.alternates.len()), (2, 1));
    }

    #[test]
    fn each_alternate_past_the_count_opens_with_more_coin_up_to_the_limit() {
        let tables = role_combat_tables();
        let row = tables.difficulties.get(DIFFICULTY).unwrap();
        let opened = |alternates: u32| {
            let cast = Cast {
                principal: Vec::new(),
                alternates: (0..alternates)
                    .map(|index| CastSource::Own(AvatarId(index)))
                    .collect(),
            };

            Run::start(FIRST_RUN, row, cast).coin
        };

        let extra = EXTRA_ALTERNATE_COIN;
        assert_eq!(opened(0), OPENING_COIN);
        assert_eq!(opened(ALTERNATE_COUNT + 1), OPENING_COIN + extra);
        assert_eq!(opened(ALTERNATE_COUNT + 9), OPENING_COIN + 2 * extra);
    }

    #[test]
    fn a_won_round_counts_its_star_opens_its_arcana_act_and_offers_the_alternates() {
        let mut run = run_at_start();

        win(&mut run, 0, true);

        assert_eq!((run.won_rounds, &run.star_rounds[..]), (1, &[1][..]));
        assert_eq!(run.state, RunState::ReadySelectAvatar);
        assert_eq!(run.offers, [CastSource::Own(ALTERNATE)]);
        assert_eq!(
            run.tarots,
            [TarotAct { level: TAROT_LEVEL, ..TarotAct::default() }]
        );
        let acts = [
            Act { level: SECOND_LEVEL, round: 2, tarot: 0 },
            Act { level: TAROT_LEVEL, round: 2, tarot: 1 },
        ];
        assert_eq!(run.fights(), acts);
    }

    #[test]
    fn a_won_arcana_act_counts_apart_and_leaves_the_round_to_be_fought() {
        let mut run = run_at_start();
        win(&mut run, 0, false);
        run.settle_avatar_pick();

        win(&mut run, 1, true);

        assert_eq!(
            (run.won_rounds, run.won_tarots(), run.medal_count()),
            (1, 1, 1)
        );
        assert_eq!(
            run.fights(),
            [Act { level: SECOND_LEVEL, round: 2, tarot: 0 }]
        );
    }

    #[test]
    fn the_last_round_s_win_waits_on_all_finish() {
        let mut run = run_at_start();
        win(&mut run, 0, false);

        win(&mut run, 0, false);

        assert_eq!((run.won_rounds, run.state), (2, RunState::WaitAllFinish));
        assert!(run.is_finished());
    }

    #[test]
    fn without_an_alternate_left_a_win_goes_straight_to_the_events() {
        let mut run = run_at_start();
        run.alternates.clear();

        win(&mut run, 0, false);

        assert_eq!(run.state, RunState::ReadySelectCard);
    }

    #[test]
    fn a_picked_alternate_joins_and_the_run_goes_on_to_its_events() {
        let mut run = run_at_start();
        win(&mut run, 0, false);

        assert_eq!(run.pick_avatar(4), Err(Retcode::FAIL));
        assert_eq!(run.pick_avatar(0), Ok(CastSource::Own(ALTERNATE)));

        assert_eq!(
            (run.principal.len(), run.state),
            (3, RunState::ReadySelectCard)
        );
        assert!(run.alternates.is_empty() && run.offers.is_empty());
    }

    #[test]
    fn a_reroll_of_the_offers_needs_a_refresh() {
        let mut run = run_at_start();
        win(&mut run, 0, false);
        let refused = run.reroll_avatars(&mut rng());
        run.avatar_refreshes = 1;

        let taken = run.reroll_avatars(&mut rng());

        assert_eq!(refused, Err(Retcode::ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH));
        assert_eq!((taken, run.avatar_refreshes), (Ok(()), 0));
    }

    #[test]
    fn a_win_spends_the_team_s_vigor_and_caches_restore_or_recall_it() {
        let mut run = run_at_start();
        run.team = vec![FURINA];
        win(&mut run, 0, false);
        win(&mut run, 0, false);
        let used = |run: &Run| -> Vec<u32> { run.principal.iter().map(|m| m.used).collect() };
        let spent = used(&run);
        let mut recalled = run.clone();

        run.restore_vigor(2, 1, &mut rng());
        recalled.recall_spent(1);

        assert_eq!((spent, used(&run)), (vec![2, 0], vec![1, 0]));
        assert!(recalled.alternates.contains(&CastSource::Own(FURINA)));
    }

    #[test]
    fn a_picked_arcana_act_is_entered_and_a_lost_one_is_entered_again() {
        let mut run = run_at_start();
        win(&mut run, 0, false);
        run.settle_avatar_pick();
        let tables = role_combat_tables();
        run.draw_events(&tables, &mut rng());
        run.open_event(&tables, 1, &mut rng()).unwrap();

        let arcana = run.next_act().unwrap();
        run.fight = Fight::Entering(ACT_DUNGEON, arcana);
        let started = run.arrive(ACT_DUNGEON);
        run.end_act(ActOutcome::Fail);

        assert!(started && arcana.is_tarot());
        assert_eq!(run.next_act(), Some(arcana));
    }

    #[test]
    fn the_fight_starts_once_and_only_in_the_dungeon_entered() {
        let act = Act { level: FIRST_LEVEL, round: 1, tarot: 0 };
        let mut run = run_at_start();
        run.fight = Fight::Entering(ACT_DUNGEON, act);

        let elsewhere = run.arrive(DungeonId(999));
        let there = run.arrive(ACT_DUNGEON);
        let again = run.arrive(ACT_DUNGEON);

        assert_eq!((elsewhere, there, again), (false, true, false));
        assert_eq!((run.act, run.state), (act, RunState::ReadyEnterFight));
    }

    fn under_way() -> Run {
        let mut run = run_at_start();
        run.fight = Fight::UnderWay;

        run
    }

    #[test]
    fn a_won_act_ends_the_fight_and_is_reported_once() {
        let mut run = under_way();

        let won = run.end_act(ActOutcome::Success);
        let again = run.end_act(ActOutcome::Success);

        assert!(won.is_some() && again.is_none());
        assert_eq!(run.fight, Fight::Idle);
    }

    #[test]
    fn a_lost_act_keeps_the_fight_until_it_is_left_and_a_quit_one_does_not() {
        let mut lost = under_way();
        let mut quit = under_way();

        lost.end_act(ActOutcome::Fail);
        quit.end_act(ActOutcome::Cancel);

        assert_eq!((lost.fight, quit.fight), (Fight::UnderWay, Fight::Idle));
        lost.leave();
        assert_eq!(lost.fight, Fight::Idle);
    }

    #[test]
    fn only_a_run_waiting_on_all_finish_finishes_on_leaving_the_act() {
        let mut waiting = run_at_start();
        waiting.state = RunState::WaitAllFinish;

        assert!(waiting.finish_waiting() && !waiting.finish_waiting());
        assert!(!run_at_start().finish_waiting());
        assert_eq!(waiting.state, RunState::AllFinish);
    }

    #[test]
    fn a_coin_change_past_either_bound_is_refused_and_leaves_the_coin() {
        let mut short = run_at_start();
        short.coin = 10;
        let mut full = run_at_start();
        full.coin = u32::MAX;

        assert_eq!(
            short.change_coin(-11),
            Err(Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH)
        );
        assert_eq!(
            full.change_coin(1),
            Err(Retcode::ROLE_COMBAT_COIN_EXCEED_LIMIT)
        );
        assert_eq!(
            short.change_coin(i64::MIN),
            Err(Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH)
        );
        assert_eq!((short.coin, full.coin), (10, u32::MAX));
        assert_eq!(
            (short.change_coin(0), short.change_coin(5)),
            (Ok(None), Ok(Some(15)))
        );
    }

    #[test]
    fn run_states_round_trip_through_their_wire_values() {
        for state in RunState::ALL {
            assert_eq!(RunState::from_wire(state as u32), state);
            assert_eq!(state.wire().0, state as i32);
        }
        assert_eq!(RunState::from_wire(99), RunState::None);
    }
}
