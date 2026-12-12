//! Chaos-engineering and resilience tests for `goldsrc-server-cstrike`.

use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use goldsrc_game_cstrike::{
    BuyItem, CsTeam, PlayerAccount, RoundEndReason, RoundState, ScenarioTickCounts,
};
use goldsrc_server_cstrike::{
    BombMapParams, C4DefusedEvent, C4ExplodeEvent, InProcessTransport, PlantedC4, RoundFsm,
    RoundStepInput, ServerTransport, step_planted_c4_system, validate_server_purchase,
};
use machine_core::{Machine, Step};
use proptest::prelude::*;

#[test]
fn chaos_in_process_transport_backpressure_accounting() {
    let mut transport = InProcessTransport::new();
    assert_eq!(transport.dropped_s2c_packets(), 0);

    // Saturate the 64 KiB s2c wire-ring buffer with 1 KiB packets
    let packet = vec![0xABu8; 1024];
    for i in 0..200u32 {
        if i % 2 == 0 {
            transport.send_to(i, &packet);
        } else {
            transport.broadcast(&packet);
        }
    }

    let dropped = transport.dropped_s2c_packets();
    assert!(
        dropped > 0,
        "Expected s2c ring saturation to increment dropped_s2c_packets"
    );

    // Drain all queued packets and verify framing integrity
    let mut drained = 0usize;
    while let Some((_cid, payload)) = transport.pop_for_client() {
        assert_eq!(payload.len(), 1024);
        drained += 1;
    }
    assert!(drained > 0);

    // After draining, sending a new packet must succeed without dropping
    let dropped_before = transport.dropped_s2c_packets();
    transport.send_to(42, b"recovered");
    assert_eq!(transport.dropped_s2c_packets(), dropped_before);
    let (cid, msg) = transport
        .pop_for_client()
        .expect("recovered packet should be readable");
    assert_eq!(cid, 42);
    assert_eq!(msg, b"recovered");
}

#[test]
fn chaos_round_fsm_invalid_and_boundary_transitions() {
    let mut fsm = RoundFsm::default();
    assert_eq!(fsm.rules.state, RoundState::RoundLive);

    // Zero / negative dt must not crash or spuriously end the round
    let step_zero = fsm.step(RoundStepInput {
        dt: 0.0,
        counts: ScenarioTickCounts {
            alive_t: 1,
            alive_ct: 1,
            ..Default::default()
        },
    });
    assert!(matches!(step_zero, Step::Yielded(None)));

    // Force round termination and verify transition into RoundEnd
    let outcome = fsm.rules.terminate_with(RoundEndReason::TargetBombed);
    assert_eq!(outcome.winner, CsTeam::Terrorist);
    assert_eq!(fsm.rules.state, RoundState::RoundEnd);

    // Stepping with huge dt in RoundEnd transitions back to FreezeTime without panic
    let _ = fsm.step(RoundStepInput {
        dt: 1000.0,
        counts: ScenarioTickCounts::default(),
    });
    assert_eq!(fsm.rules.state, RoundState::FreezeTime);
}

#[test]
fn chaos_c4_defuse_and_detonation_edge_cases() {
    let mut world = World::new();
    world.init_resource::<Time>();
    world.init_resource::<Events<C4ExplodeEvent>>();
    world.init_resource::<Events<C4DefusedEvent>>();

    let params = BombMapParams::default();
    let mut c4 = PlantedC4::new(0.05);

    // Advance time by 0.1s so timer expires
    let mut time = Time::<()>::default();
    time.advance_by(std::time::Duration::from_millis(100));

    let mut sys_state: SystemState<(EventWriter<C4ExplodeEvent>, EventWriter<C4DefusedEvent>)> =
        SystemState::new(&mut world);
    let (mut explode_writer, mut defused_writer) = sys_state.get_mut(&mut world);

    step_planted_c4_system(
        &time,
        &params,
        &mut c4,
        false,
        false,
        None,
        &mut explode_writer,
        &mut defused_writer,
        Vec3::ZERO,
    );
    sys_state.apply(&mut world);

    assert!(c4.timer <= 0.0);
    assert_eq!(world.resource::<Events<C4ExplodeEvent>>().len(), 1);
}

proptest! {
    #[test]
    fn chaos_malformed_client_commands_on_transport(
        client_id in any::<u32>(),
        payload in prop::collection::vec(any::<u8>(), 0..2048),
    ) {
        let mut transport = InProcessTransport::new();
        let pushed = transport.push_from_client(client_id, &payload);
        prop_assert!(pushed);
        let (rx_id, rx_payload) = transport.poll_incoming().expect("pushed payload must arrive");
        prop_assert_eq!(rx_id, client_id);
        prop_assert_eq!(rx_payload, payload);
    }

    #[test]
    fn chaos_oversized_client_packet_rejected_cleanly(
        extra_bytes in 1usize..=4096usize,
    ) {
        let mut transport = InProcessTransport::new();
        let oversized = vec![0xFFu8; 64 * 1024 + extra_bytes];
        prop_assert!(!transport.push_from_client(1, &oversized));
        prop_assert!(transport.poll_incoming().is_none());
    }

    #[test]
    fn chaos_economy_rejects_unassigned_or_broke_players(
        money in -10_000i32..=0i32,
    ) {
        let acct = PlayerAccount::new(money);
        prop_assert!(validate_server_purchase(
            &acct,
            BuyItem::Kevlar,
            CsTeam::Unassigned,
            true,
            true,
            false,
        ).is_err());
        prop_assert!(validate_server_purchase(
            &acct,
            BuyItem::Kevlar,
            CsTeam::Terrorist,
            true,
            true,
            false,
        ).is_err());
    }
}
