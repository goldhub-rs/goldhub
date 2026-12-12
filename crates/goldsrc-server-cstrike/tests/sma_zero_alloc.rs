//! `dhat` zero-allocation verification for the `HubSimPipeline` SMA U-cycle.

use goldsrc_engine_api::{LadderContact, TraceResult, WorldTrace};
use goldsrc_engine_physics::PlayerCmd;
use goldsrc_server_cstrike::{CsServerRules, HubSimBlackboard, HubSimHaltReason, run_hub_sim_tick};

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

struct FlatDummyWorld;

impl WorldTrace for FlatDummyWorld {
    fn trace_player_hull(&self, _start: [f32; 3], end: [f32; 3], _hull_idx: u32) -> TraceResult {
        TraceResult {
            fraction: 1.0,
            endpos: end,
            normal: [0.0, 0.0, 1.0],
            ..Default::default()
        }
    }

    fn test_player_position(&self, _pos: [f32; 3], _hull_idx: u32) -> Option<u32> {
        None
    }

    fn find_ladder(&self, _origin: [f32; 3], _hull_idx: u32) -> Option<LadderContact> {
        None
    }
}

#[test]
fn test_hub_sim_pipeline_zero_alloc() {
    let mut bb = HubSimBlackboard {
        connected: true,
        player_active: true,
        ui_blocks_movement: false,
        ..Default::default()
    };
    let mut rules = CsServerRules::default();
    let world = FlatDummyWorld;
    let cmd = PlayerCmd::default();

    // Warm up once outside profiler scope if needed, then measure 100 ticks strictly at 0 bytes.
    let _profiler = dhat::Profiler::builder().testing().build();

    for _ in 0..100 {
        bb.outbox.drain(|_| {});
        let res = run_hub_sim_tick(&mut bb, &mut rules, &world, cmd, 1.0 / 128.0);
        assert!(res.is_ok());
    }

    // Also test UiInputGuardLayer halt path allocates 0 bytes.
    bb.ui_blocks_movement = true;
    let halt_res = run_hub_sim_tick(&mut bb, &mut rules, &world, cmd, 1.0 / 128.0);
    assert_eq!(halt_res, Err(HubSimHaltReason::UiBlockedOrDisconnected));

    let stats = dhat::HeapStats::get();
    dhat::assert_eq!(stats.total_blocks, 0);
    dhat::assert_eq!(stats.total_bytes, 0);
}
