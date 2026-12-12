//! Authoritative Counter-Strike 1.6 round FSM (`machine-core`), team balance, and buy/economy rules.

use bevy::prelude::*;
use goldsrc_game_cstrike::{
    BuyItem, BuyRejectionReason, CsGameRules, CsTeam, PlayerAccount, RoundOutcome, RoundState,
    ScenarioTickCounts, validate_purchase,
};
use machine_core::{Machine, Step};

/// Input snapshot fed into [`RoundFsm`] on each authoritative server tick.
#[derive(Debug, Clone, Copy, Default)]
pub struct RoundStepInput {
    pub dt: f32,
    pub counts: ScenarioTickCounts,
}

/// `machine-core` FSM driving CS 1.6 round transitions (`Warmup` / `FreezeTime` / `RoundLive` / `RoundEnd`).
#[derive(Debug, Clone)]
pub struct RoundFsm {
    pub rules: CsGameRules,
}

impl Default for RoundFsm {
    fn default() -> Self {
        let mut rules = CsGameRules::new(0.0, 105.0, false);
        rules.state = RoundState::RoundLive;
        rules.round_timer = rules.round_time_limit;
        Self { rules }
    }
}

impl Machine for RoundFsm {
    type Yield = Option<RoundOutcome>;
    type Resume = RoundStepInput;
    type Return = ();

    fn step(&mut self, input: Self::Resume) -> Step<Self::Yield, Self::Return> {
        let outcome = self.rules.evaluate_scenario(input.dt, input.counts);
        Step::Yielded(outcome)
    }
}

/// Authoritative server round rules resource.
#[derive(Resource, Debug, Clone, Default)]
pub struct CsServerRules {
    pub fsm: RoundFsm,
    pub synced_map: bool,
    pub round_restart_pending: bool,
}

impl CsServerRules {
    /// Returns an immutable reference to the underlying [`CsGameRules`].
    #[must_use]
    pub const fn rules(&self) -> &CsGameRules {
        &self.fsm.rules
    }

    /// Returns a mutable reference to the underlying [`CsGameRules`].
    pub fn rules_mut(&mut self) -> &mut CsGameRules {
        &mut self.fsm.rules
    }

    /// Advances the authoritative round FSM by one tick.
    pub fn step_round(&mut self, input: RoundStepInput) -> Option<RoundOutcome> {
        match self.fsm.step(input) {
            Step::Yielded(outcome) => outcome,
            Step::Done(()) => None,
        }
    }
}

impl goldsrc_engine_api::GameRules for CsServerRules {
    fn game_name(&self) -> &'static str {
        "Counter-Strike 1.6"
    }

    fn on_round_start(&mut self) {
        let freeze_time = self.fsm.rules.freeze_time;
        let round_time_limit = self.fsm.rules.round_time_limit;
        self.fsm.rules.state = if freeze_time > 0.0 {
            RoundState::FreezeTime
        } else {
            RoundState::RoundLive
        };
        self.fsm.rules.round_timer = if freeze_time > 0.0 {
            freeze_time
        } else {
            round_time_limit
        };
        self.fsm.rules.round_terminating = false;
        self.fsm.rules.last_outcome = None;
        self.round_restart_pending = false;
    }

    fn update_round(&mut self, dt: f32) {
        self.fsm.rules.step(dt);
    }

    fn is_friendly_fire_enabled(&self) -> bool {
        self.fsm.rules.friendly_fire
    }

    fn can_player_buy(&self, _player_id: u32) -> bool {
        match self.fsm.rules.state {
            RoundState::FreezeTime => true,
            RoundState::RoundLive => {
                let elapsed =
                    (self.fsm.rules.round_time_limit - self.fsm.rules.round_timer).max(0.0);
                elapsed <= self.fsm.rules.buy_time
            }
            _ => false,
        }
    }
}

/// ReGameDLL `CHalfLifeMultiplay::SelectDefaultTeam` auto-assign team balancer.
///
/// Balances by player count first, then by fewer wins (losing team gets the recruit),
/// and uses `tie_breaker` (even -> Terrorist, odd -> Counter-Terrorist) when tied.
#[must_use]
pub const fn select_auto_assign_team(
    t_count: u32,
    ct_count: u32,
    t_wins: u32,
    ct_wins: u32,
    tie_breaker: u32,
) -> CsTeam {
    if t_count < ct_count {
        CsTeam::Terrorist
    } else if t_count > ct_count {
        CsTeam::CounterTerrorist
    } else if t_wins < ct_wins {
        CsTeam::Terrorist
    } else if ct_wins < t_wins {
        CsTeam::CounterTerrorist
    } else if tie_breaker.is_multiple_of(2) {
        CsTeam::Terrorist
    } else {
        CsTeam::CounterTerrorist
    }
}

/// Server-side authoritative economy validation wrapper.
pub fn validate_server_purchase(
    account: &PlayerAccount,
    item: BuyItem,
    team: CsTeam,
    in_buy_zone: bool,
    can_buy_time: bool,
    is_vip: bool,
) -> Result<i32, BuyRejectionReason> {
    validate_purchase(account, item, team, in_buy_zone, can_buy_time, is_vip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auto_assign_team_balance_not_always_ct() {
        assert_eq!(
            select_auto_assign_team(0, 1, 0, 0, 1),
            CsTeam::Terrorist,
            "Should assign to Terrorist when T has fewer players"
        );
        assert_eq!(
            select_auto_assign_team(2, 1, 0, 0, 0),
            CsTeam::CounterTerrorist,
            "Should assign to CT when CT has fewer players"
        );
        assert_eq!(
            select_auto_assign_team(1, 1, 0, 2, 1),
            CsTeam::Terrorist,
            "Should assign to losing team (T) when counts are equal"
        );
        assert_eq!(
            select_auto_assign_team(1, 1, 2, 0, 0),
            CsTeam::CounterTerrorist,
            "Should assign to losing team (CT) when counts are equal"
        );
        assert_eq!(select_auto_assign_team(0, 0, 0, 0, 0), CsTeam::Terrorist);
        assert_eq!(
            select_auto_assign_team(0, 0, 0, 0, 1),
            CsTeam::CounterTerrorist
        );
    }

    #[test]
    fn test_round_fsm_transitions() {
        let mut rules = CsServerRules::default();
        rules.rules_mut().state = RoundState::FreezeTime;
        rules.rules_mut().round_timer = 0.5;
        let out = rules.step_round(RoundStepInput {
            dt: 0.6,
            counts: ScenarioTickCounts {
                alive_t: 1,
                alive_ct: 1,
                ..Default::default()
            },
        });
        assert!(out.is_none());
        assert_eq!(rules.rules().state, RoundState::RoundLive);
    }
}
