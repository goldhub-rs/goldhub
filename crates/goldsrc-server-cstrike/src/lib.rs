//! Authoritative server plugin and systems for Counter-Strike 1.6.

use bevy::prelude::*;

pub mod c4;
pub mod entities;
pub mod rules;
pub mod sma;
pub mod transport;

pub use c4::*;
pub use entities::*;
pub use rules::*;
pub use sma::*;
pub use transport::*;

/// Authoritative server plugin configuring core entities, `machine-core` round FSM,
/// `wire-ring` in-process transport, and lifecycle events.
pub struct CsServerPlugin;

impl Plugin for CsServerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScenarioMapData>()
            .init_resource::<BombMapParams>()
            .init_resource::<CsServerRules>()
            .init_resource::<HubSimBlackboardRes>()
            .init_resource::<ServerTransportResource>()
            .add_event::<FireTargetEvent>()
            .add_event::<BreakEntityEvent>()
            .add_event::<RoundResetEvent>()
            .add_event::<C4ExplodeEvent>()
            .add_event::<C4DefusedEvent>();
    }
}
