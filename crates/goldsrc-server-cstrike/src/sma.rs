//! 110% Monomorphic Sewing Machine Architecture (SMA) U-cycle simulation pipeline.
//!
//! Composes `stitch-core` `Pipeline`, `Layer`, and `Terminal` over a 64-byte cache-aligned
//! [`HubSimBlackboard`] wrapped in [`stitch_data_layout::CacheAligned`], achieving zero heap
//! allocations per simulation tick and zero `&dyn WorldTrace` dynamic dispatch.

use bevy::prelude::*;
use goldsrc_engine_api::{GameRules, WorldTrace};
use goldsrc_engine_physics::{FixedSubtickSimulator, PlayerCmd};
use goldsrc_game_cstrike::{RoundOutcome, ScenarioTickCounts};
use stitch_core::{Blackboard, Event, FlowControl, Layer, Outbox, Pipeline, Terminal};
use stitch_data_layout::CacheAligned;

use crate::rules::{CsServerRules, RoundStepInput};

/// Compact, copyable simulation output events emitted into [`HubSimOutbox`] without heap allocation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HubSimEvent {
    /// Round ended with an authoritative outcome.
    RoundEnded(RoundOutcome),
    /// Player landed on ground with impact vertical speed (GoldSrc units/sec).
    PlayerLanded { impact_speed: f32 },
    /// HUD state snapshot dirty flag for presentation sync.
    HudSync { speed_xy: f32, on_ground: bool },
}

impl Event for HubSimEvent {}

/// Fixed-capacity zero-allocation outbox for compact simulation events.
pub type HubSimOutbox = Outbox<HubSimEvent, 16>;

/// Reason why the SMA descent halted before reaching [`ServerRulesTerminal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum HubSimHaltReason {
    /// UI overlay (menu, console, team select) or disconnected state blocks movement.
    UiBlockedOrDisconnected = 1,
}

/// Successful outcome produced by [`ServerRulesTerminal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HubSimOutcome {
    pub round_ended: bool,
    pub movement_stepped: bool,
}

/// Per-tick intent passed down the monomorphic SMA U-cycle.
///
/// Carries the concrete `W: WorldTrace` reference so [`MovementSimLayer`] dispatches
/// statically with zero vtable indirection.
pub struct HubSimIntent<'a, W: WorldTrace> {
    pub world: &'a W,
    pub cmd: PlayerCmd,
    pub dt: f32,
}

/// Cache-line-aligned simulation blackboard passed through the `stitch-core` U-cycle.
#[repr(C, align(64))]
pub struct HubSimBlackboard {
    pub sim: FixedSubtickSimulator,
    pub outbox: HubSimOutbox,
    pub scenario_counts: ScenarioTickCounts,
    pub round_outcome: Option<RoundOutcome>,
    pub ticks_executed: u64,
    pub movement_halted_ticks: u64,
    pub last_speed_xy: f32,
    pub ui_blocks_movement: bool,
    pub connected: bool,
    pub player_active: bool,
    pub on_ground: bool,
    pub was_on_ground: bool,
}

impl Default for HubSimBlackboard {
    fn default() -> Self {
        Self {
            sim: FixedSubtickSimulator::default(),
            outbox: HubSimOutbox::new(),
            scenario_counts: ScenarioTickCounts::default(),
            round_outcome: None,
            ticks_executed: 0,
            movement_halted_ticks: 0,
            last_speed_xy: 0.0,
            ui_blocks_movement: false,
            connected: true,
            player_active: false,
            on_ground: false,
            was_on_ground: false,
        }
    }
}

impl Blackboard for HubSimBlackboard {}

const _: () = {
    assert!(core::mem::align_of::<HubSimBlackboard>() >= 64);
    assert!(core::mem::align_of::<CacheAligned<HubSimBlackboard>>() >= 64);
    assert!(core::mem::size_of::<HubSimBlackboard>().is_multiple_of(64));
};

/// Bevy resource holding the cache-aligned [`HubSimBlackboard`].
#[derive(Resource)]
pub struct HubSimBlackboardRes {
    pub inner: CacheAligned<HubSimBlackboard>,
}

impl Default for HubSimBlackboardRes {
    fn default() -> Self {
        Self {
            inner: CacheAligned(HubSimBlackboard::default()),
        }
    }
}

/// Outer SMA layer: halts simulation descent when UI blocks movement or client is disconnected.
#[derive(Debug, Clone, Copy, Default)]
pub struct UiInputGuardLayer;

impl<'a, W: WorldTrace>
    Layer<HubSimBlackboard, HubSimIntent<'a, W>, HubSimOutcome, HubSimHaltReason>
    for UiInputGuardLayer
{
    #[inline]
    fn on_enter(
        &self,
        ctx: &mut HubSimBlackboard,
        intent: HubSimIntent<'a, W>,
    ) -> FlowControl<HubSimIntent<'a, W>, HubSimOutcome, HubSimHaltReason> {
        if ctx.ui_blocks_movement || !ctx.connected {
            ctx.movement_halted_ticks = ctx.movement_halted_ticks.saturating_add(1);
            return FlowControl::Halt(HubSimHaltReason::UiBlockedOrDisconnected);
        }
        FlowControl::Proceed(intent)
    }

    #[inline]
    fn on_exit(
        &self,
        ctx: &mut HubSimBlackboard,
        outcome: &mut Result<HubSimOutcome, HubSimHaltReason>,
    ) {
        if outcome.is_ok() {
            ctx.ticks_executed = ctx.ticks_executed.saturating_add(1);
        }
    }
}

/// Middle SMA layer: runs monomorphic 128 Hz [`FixedSubtickSimulator`] over `&W`.
#[derive(Debug, Clone, Copy, Default)]
pub struct MovementSimLayer;

impl<'a, W: WorldTrace>
    Layer<HubSimBlackboard, HubSimIntent<'a, W>, HubSimOutcome, HubSimHaltReason>
    for MovementSimLayer
{
    #[inline]
    fn on_enter(
        &self,
        ctx: &mut HubSimBlackboard,
        intent: HubSimIntent<'a, W>,
    ) -> FlowControl<HubSimIntent<'a, W>, HubSimOutcome, HubSimHaltReason> {
        ctx.was_on_ground = ctx.sim.current.on_ground;
        if ctx.player_active && intent.dt > 0.0 {
            ctx.sim.advance(intent.dt, &intent.cmd, intent.world);
        }
        FlowControl::Proceed(intent)
    }

    #[inline]
    fn on_exit(
        &self,
        ctx: &mut HubSimBlackboard,
        outcome: &mut Result<HubSimOutcome, HubSimHaltReason>,
    ) {
        if outcome.is_ok() {
            let vel = ctx.sim.current.velocity;
            ctx.last_speed_xy = vel[0].hypot(vel[1]);
            ctx.on_ground = ctx.sim.current.on_ground;
            if ctx.on_ground && !ctx.was_on_ground {
                let impact = ctx
                    .sim
                    .previous
                    .fall_velocity
                    .max(-ctx.sim.previous.velocity[2]);
                if impact > 100.0 {
                    let _ = ctx.outbox.push(HubSimEvent::PlayerLanded {
                        impact_speed: impact,
                    });
                }
            }
            let _ = ctx.outbox.push(HubSimEvent::HudSync {
                speed_xy: ctx.last_speed_xy,
                on_ground: ctx.on_ground,
            });
        }
    }
}

/// Terminal SMA handler: ticks [`CsServerRules`] via [`GameRules`] & [`RoundFsm`].
pub struct ServerRulesTerminal<'r> {
    pub rules: &'r mut CsServerRules,
}

impl<'r> ServerRulesTerminal<'r> {
    /// Creates a new terminal bound to the authoritative [`CsServerRules`].
    #[inline]
    pub const fn new(rules: &'r mut CsServerRules) -> Self {
        Self { rules }
    }
}

impl<'a, W: WorldTrace>
    Terminal<HubSimBlackboard, HubSimIntent<'a, W>, HubSimOutcome, HubSimHaltReason>
    for ServerRulesTerminal<'_>
{
    #[inline]
    fn execute(
        &mut self,
        ctx: &mut HubSimBlackboard,
        intent: HubSimIntent<'a, W>,
    ) -> Result<HubSimOutcome, HubSimHaltReason> {
        let outcome = if ctx.scenario_counts.alive_t > 0
            || ctx.scenario_counts.alive_ct > 0
            || ctx.scenario_counts.bomb_planted
        {
            self.rules.step_round(RoundStepInput {
                dt: intent.dt,
                counts: ctx.scenario_counts,
            })
        } else {
            self.rules.update_round(intent.dt);
            None
        };

        ctx.round_outcome = outcome;
        if let Some(out) = outcome {
            let _ = ctx.outbox.push(HubSimEvent::RoundEnded(out));
        }

        Ok(HubSimOutcome {
            round_ended: outcome.is_some(),
            movement_stepped: ctx.player_active && intent.dt > 0.0,
        })
    }
}

/// Executes one complete monomorphic SMA U-cycle simulation tick.
#[inline]
pub fn run_hub_sim_tick<W: WorldTrace>(
    blackboard: &mut HubSimBlackboard,
    rules: &mut CsServerRules,
    world: &W,
    cmd: PlayerCmd,
    dt: f32,
) -> Result<HubSimOutcome, HubSimHaltReason> {
    let mut pipeline = Pipeline::on_terminal(ServerRulesTerminal::new(rules))
        .wrap(MovementSimLayer)
        .wrap(UiInputGuardLayer);
    pipeline.dispatch(blackboard, HubSimIntent { world, cmd, dt })
}
