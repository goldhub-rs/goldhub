use bevy::prelude::*;
use goldsrc_engine_physics::{
    BspWorldCollision, EntityCompositeTrace, FixedSubtickSimulator, PlayerCmd, WorldTrace,
};
use goldsrc_formats::ir::CollisionModel;

/// Persistent cached world collision resource rebuilt strictly on map load/clear.
///
/// Holds the `CollisionModel` and a preallocated `solid_entities` scratch buffer
/// reused across frames, implementing [`WorldTrace`] directly so systems never
/// construct transient `BspWorldCollision::new(...)` wrappers per frame.
#[derive(Resource)]
pub struct CachedWorldCollision {
    pub model: Option<CollisionModel>,
    pub solid_entities: Vec<([f32; 3], [f32; 3])>,
}

impl Default for CachedWorldCollision {
    fn default() -> Self {
        Self {
            model: None,
            solid_entities: Vec::with_capacity(64),
        }
    }
}

impl CachedWorldCollision {
    /// Rebuilds the cached collision model on map load, clearing stale scratch data.
    pub fn rebuild(&mut self, model: Option<CollisionModel>) {
        self.model = model;
        self.solid_entities.clear();
    }

    /// Clears the collision model and scratch buffer on disconnect.
    pub fn clear(&mut self) {
        self.model = None;
        self.solid_entities.clear();
    }

    /// Returns `true` when a BSP collision model is currently loaded.
    #[must_use]
    pub const fn is_loaded(&self) -> bool {
        self.model.is_some()
    }

    /// Returns `true` if a trace impact hit a sky brush (`CONTENTS_SKY`).
    #[must_use]
    pub fn is_sky_hit(&self, start: [f32; 3], tr: &goldsrc_engine_physics::TraceResult) -> bool {
        let Some(ref model) = self.model else {
            return false;
        };
        if tr.fraction >= 1.0 {
            return false;
        }
        let dx = tr.endpos[0] - start[0];
        let dy = tr.endpos[1] - start[1];
        let dz = tr.endpos[2] - start[2];
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        let probe = if len > 1e-4 {
            let inv = 2.0 / len;
            [
                tr.endpos[0] + dx * inv,
                tr.endpos[1] + dy * inv,
                tr.endpos[2] + dz * inv,
            ]
        } else {
            tr.endpos
        };
        let bsp = BspWorldCollision::new(model);
        bsp.point_contents(probe) == i32::from(goldsrc_engine_physics::trace::CONTENTS_SKY)
    }

    /// Advances the fixed 128 Hz player simulation using the cached world model
    /// and preallocated `solid_entities` scratch buffer.
    pub fn advance_player_sim(&self, sim: &mut FixedSubtickSimulator, dt: f32, cmd: &PlayerCmd) {
        if let Some(ref col_model) = self.model {
            let bsp_world = BspWorldCollision::new(col_model);
            let composite = EntityCompositeTrace::new(&bsp_world, &self.solid_entities);
            sim.advance(dt, cmd, &composite);
        } else {
            let flat_world = FallbackFlatWorld;
            let composite = EntityCompositeTrace::new(&flat_world, &self.solid_entities);
            sim.advance(dt, cmd, &composite);
        }
    }
}

impl WorldTrace for CachedWorldCollision {
    fn trace_player_hull(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        hull_idx: u32,
    ) -> goldsrc_engine_physics::TraceResult {
        self.model.as_ref().map_or_else(
            || goldsrc_engine_physics::TraceResult {
                fraction: 1.0,
                endpos: end,
                normal: [0.0, 0.0, 1.0],
                ..Default::default()
            },
            |model| BspWorldCollision::new(model).trace_player_hull(start, end, hull_idx),
        )
    }

    fn test_player_position(&self, pos: [f32; 3], hull_idx: u32) -> Option<u32> {
        self.model
            .as_ref()
            .and_then(|model| BspWorldCollision::new(model).test_player_position(pos, hull_idx))
    }

    fn find_ladder(
        &self,
        origin: [f32; 3],
        hull_idx: u32,
    ) -> Option<goldsrc_engine_physics::LadderContact> {
        self.model
            .as_ref()
            .and_then(|model| BspWorldCollision::new(model).find_ladder(origin, hull_idx))
    }

    fn point_contents(&self, point: [f32; 3]) -> i32 {
        self.model.as_ref().map_or_else(
            || goldsrc_engine_physics::CONTENTS_EMPTY,
            |model| BspWorldCollision::new(model).point_contents(point),
        )
    }
}

/// Compatibility alias for [`CachedWorldCollision`].
pub type LevelCollisionResource = CachedWorldCollision;

/// Fallback world collision when no BSP map is loaded (infinite floor at Z = 0).
pub(super) struct FallbackFlatWorld;

impl WorldTrace for FallbackFlatWorld {
    fn trace_player_hull(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        _hull_idx: u32,
    ) -> goldsrc_engine_physics::TraceResult {
        const DIST_EPSILON: f32 = 0.03125;
        if end[2] <= 0.0 {
            let frac = if start[2] > 0.0 {
                (start[2] / (start[2] - end[2])).clamp(0.0, 1.0)
            } else {
                0.0
            };
            goldsrc_engine_physics::TraceResult {
                start_solid: start[2] < 0.0,
                all_solid: false,
                fraction: frac,
                endpos: [
                    start[0] + (end[0] - start[0]) * frac,
                    start[1] + (end[1] - start[1]) * frac,
                    DIST_EPSILON,
                ],
                normal: [0.0, 0.0, 1.0],
                hit_entity: 0,
            }
        } else {
            goldsrc_engine_physics::TraceResult {
                start_solid: false,
                all_solid: false,
                fraction: 1.0,
                endpos: end,
                normal: [0.0, 0.0, 1.0],
                hit_entity: 0,
            }
        }
    }

    fn test_player_position(&self, pos: [f32; 3], _hull_idx: u32) -> Option<u32> {
        if pos[2] < 0.0 { Some(0) } else { None }
    }
}

pub(super) fn aabb_overlaps_player_hull(p_bevy: Vec3, bmin: Vec3, bmax: Vec3) -> bool {
    (p_bevy.x + 16.0) >= bmin.x
        && (p_bevy.x - 16.0) <= bmax.x
        && (p_bevy.z + 16.0) >= bmin.z
        && (p_bevy.z - 16.0) <= bmax.z
        && (p_bevy.y + 36.0) >= bmin.y
        && (p_bevy.y - 36.0) <= bmax.y
}
