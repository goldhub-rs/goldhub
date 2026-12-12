use bevy::prelude::*;

use super::doors::compute_door_pose;
use super::{BspSubmodelMesh, DoorEntity};

/// Computes `target_rot` for a rotating door so its non-oneway swing opens away from `actor_pos`
/// following canonical ReGameDLL `CRotDoor::DoorGoUp` (dlls/doors.cpp:544-624).
pub(super) fn orient_rotating_door_away(door: &mut DoorEntity, actor_pos: Vec3) {
    if !door.is_rotating || door.is_oneway {
        return;
    }
    // Convert actor position to canonical GoldSrc 2D coords (GS X = bevy.x, GS Y = -bevy.z)
    let to_activator_x = actor_pos.x;
    let to_activator_y = -actor_pos.z;

    let origin_x = door.base_gs_origin[0];
    let origin_y = door.base_gs_origin[1];
    // Note: `base_gs_mins` and `base_gs_maxs` in `BrushEntityCollision` are already in absolute world space.
    let lo_x = door.base_gs_mins[0];
    let lo_y = door.base_gs_mins[1];
    let hi_x = door.base_gs_maxs[0];
    let hi_y = door.base_gs_maxs[1];

    let moment_arm_x = to_activator_x - origin_x;
    let moment_arm_y = to_activator_y - origin_y;

    let sign: f32 = if lo_x > to_activator_x {
        if to_activator_y < lo_y {
            if moment_arm_y.abs() > moment_arm_x.abs() {
                if moment_arm_y < 0.0 { 1.0 } else { -1.0 }
            } else if moment_arm_x > 0.0 {
                1.0
            } else {
                -1.0
            }
        } else if to_activator_y > hi_y {
            if moment_arm_y.abs() > moment_arm_x.abs() {
                if moment_arm_y < 0.0 { 1.0 } else { -1.0 }
            } else if moment_arm_x < 0.0 {
                1.0
            } else {
                -1.0
            }
        } else if moment_arm_y < 0.0 {
            1.0
        } else {
            -1.0
        }
    } else if to_activator_x <= hi_x {
        if to_activator_y < lo_y {
            if moment_arm_x > 0.0 { 1.0 } else { -1.0 }
        } else if to_activator_y > hi_y {
            if moment_arm_x < 0.0 { 1.0 } else { -1.0 }
        } else {
            1.0
        }
    } else if to_activator_y < lo_y {
        if moment_arm_y.abs() > moment_arm_x.abs() {
            if moment_arm_y > 0.0 { 1.0 } else { -1.0 }
        } else if moment_arm_x > 0.0 {
            1.0
        } else {
            -1.0
        }
    } else if to_activator_y > hi_y {
        if moment_arm_y.abs() > moment_arm_x.abs() {
            if moment_arm_y > 0.0 { 1.0 } else { -1.0 }
        } else if moment_arm_x < 0.0 {
            1.0
        } else {
            -1.0
        }
    } else if moment_arm_y > 0.0 {
        1.0
    } else {
        -1.0
    };

    let reverse_sign = if (door.spawnflags & 2) != 0 {
        -1.0
    } else {
        1.0
    };

    // In GoldSrc: AngularMove(m_vecAngle2 * sign, pev->speed);
    // Opening away from player requires positive sign in Bevy coordinate system.
    let final_angle_deg = sign * reverse_sign * door.distance;
    door.target_rot = Quat::from_axis_angle(door.rot_axis, final_angle_deg.to_radians());
}

/// Synchronizes visual mesh transform and `SOLID_BSP` collision bounds for a door leaf.
#[allow(clippy::type_complexity)]
pub(super) fn sync_door_mesh_and_collision(
    door: &DoorEntity,
    submodel_query: &mut Query<
        (&BspSubmodelMesh, &mut Transform),
        (
            Without<DoorEntity>,
            Without<crate::player::PlayerController>,
        ),
    >,
    collision_res: &mut Option<ResMut<crate::player::LevelCollisionResource>>,
) {
    let (vis_pos, vis_rot) = compute_door_pose(door, door.current_progress);
    for (submesh, mut mesh_t) in submodel_query.iter_mut() {
        if submesh.model == door.model {
            mesh_t.translation = vis_pos;
            mesh_t.rotation = vis_rot;
        }
    }

    let Some(col_res) = collision_res.as_mut() else {
        return;
    };
    let Some(col_model) = col_res.model.as_mut() else {
        return;
    };
    let Some(sub_num_str) = door.model.strip_prefix('*') else {
        return;
    };
    let Ok(sub_num) = sub_num_str.parse::<usize>() else {
        return;
    };

    for ent in &mut col_model.brush_entities {
        if ent.model_index == sub_num {
            ent.solid = if door.passable {
                goldsrc_formats::ir::SOLID_NOT
            } else {
                goldsrc_formats::ir::SOLID_BSP
            };
            if door.is_rotating {
                let (yaw, pitch, roll) = vis_rot.to_euler(EulerRot::YXZ);
                ent.angles = [pitch.to_degrees(), yaw.to_degrees(), roll.to_degrees()];
                let radius = (door.bmax - door.bmin).length() * 0.5 + 8.0;
                let c = ent.origin;
                ent.mins = [c[0] - radius, c[1] - radius, door.base_gs_mins[2]];
                ent.maxs = [c[0] + radius, c[1] + radius, door.base_gs_maxs[2]];
            } else {
                let gs_delta = [vis_pos.x, -vis_pos.z, vis_pos.y];
                ent.origin = [
                    door.base_gs_origin[0] + gs_delta[0],
                    door.base_gs_origin[1] + gs_delta[1],
                    door.base_gs_origin[2] + gs_delta[2],
                ];
                // Keep broadphase AABB updated at live shifted position!
                ent.mins = [
                    door.base_gs_mins[0] + gs_delta[0],
                    door.base_gs_mins[1] + gs_delta[1],
                    door.base_gs_mins[2] + gs_delta[2],
                ];
                ent.maxs = [
                    door.base_gs_maxs[0] + gs_delta[0],
                    door.base_gs_maxs[1] + gs_delta[1],
                    door.base_gs_maxs[2] + gs_delta[2],
                ];
            }
        }
    }
}

/// Checks if player hull `[p_pos ± (16, half_h, 16)]` overlaps `door` at its current progress;
/// if overlapping, returns an outward push delta in Bevy world coordinates (`SV_PushMove`/`SV_PushRotate`).
pub(super) fn compute_door_push_on_player(
    door: &DoorEntity,
    prev_progress: f32,
    p_bevy: Vec3,
    half_h: f32,
) -> Option<Vec3> {
    if door.passable {
        return None;
    }

    if door.is_rotating {
        let cur_rot = door.start_rot.slerp(door.target_rot, door.current_progress);
        let prev_rot = door.start_rot.slerp(door.target_rot, prev_progress);
        let pivot = door.hinge_origin;
        let inv_rot = cur_rot.inverse();
        let local_p = inv_rot * (p_bevy - pivot) + pivot;

        let pmin = local_p - Vec3::new(16.0, half_h, 16.0);
        let pmax = local_p + Vec3::new(16.0, half_h, 16.0);
        if pmax.x <= door.bmin.x
            || pmin.x >= door.bmax.x
            || pmax.y <= door.bmin.y
            || pmin.y >= door.bmax.y
            || pmax.z <= door.bmin.z
            || pmin.z >= door.bmax.z
        {
            return None;
        }

        // Player overlaps the swinging door blade: compute tangential sweep + minimum exit normal
        let sweep_pt =
            (cur_rot * inv_rot) * (p_bevy - pivot) - (prev_rot * (inv_rot * (p_bevy - pivot)));
        let pen_x_lo = pmax.x - door.bmin.x;
        let pen_x_hi = door.bmax.x - pmin.x;
        let pen_z_lo = pmax.z - door.bmin.z;
        let pen_z_hi = door.bmax.z - pmin.z;
        let min_pen = pen_x_lo.min(pen_x_hi).min(pen_z_lo).min(pen_z_hi);
        let local_eject = if (min_pen - pen_x_lo).abs() < 1e-4 {
            Vec3::new(-(pen_x_lo + 0.5), 0.0, 0.0)
        } else if (min_pen - pen_x_hi).abs() < 1e-4 {
            Vec3::new(pen_x_hi + 0.5, 0.0, 0.0)
        } else if (min_pen - pen_z_lo).abs() < 1e-4 {
            Vec3::new(0.0, 0.0, -(pen_z_lo + 0.5))
        } else {
            Vec3::new(0.0, 0.0, pen_z_hi + 0.5)
        };
        let world_eject = cur_rot * local_eject;
        let push = if world_eject.length_squared() > sweep_pt.length_squared() {
            world_eject
        } else {
            sweep_pt + world_eject * 0.5
        };
        Some(Vec3::new(push.x, 0.0, push.z))
    } else {
        let cur_delta = (door.target_pos - door.start_pos) * door.current_progress;
        let prev_delta = (door.target_pos - door.start_pos) * prev_progress;
        let step_move = cur_delta - prev_delta;
        let cur_min = door.bmin + cur_delta;
        let cur_max = door.bmax + cur_delta;

        let pmin = p_bevy - Vec3::new(16.0, half_h, 16.0);
        let pmax = p_bevy + Vec3::new(16.0, half_h, 16.0);
        if pmax.x <= cur_min.x
            || pmin.x >= cur_max.x
            || pmax.y <= cur_min.y
            || pmin.y >= cur_max.y
            || pmax.z <= cur_min.z
            || pmin.z >= cur_max.z
        {
            return None;
        }

        let dir = step_move.normalize_or_zero();
        if dir.length_squared() < 1e-4 {
            return None;
        }

        // GoldSrc SV_PushMove parity: sliding doors only push players who intersect the leading face
        // along the movement direction. Brushing against the lateral side face does not drag or block.
        let is_frontal = if dir.x > 0.5 {
            pmax.x >= cur_max.x - 2.0
        } else if dir.x < -0.5 {
            pmin.x <= cur_min.x + 2.0
        } else if dir.z > 0.5 {
            pmax.z >= cur_max.z - 2.0
        } else if dir.z < -0.5 {
            pmin.z <= cur_min.z + 2.0
        } else if dir.y > 0.5 {
            pmax.y >= cur_max.y - 2.0
        } else if dir.y < -0.5 {
            pmin.y <= cur_min.y + 2.0
        } else {
            true
        };

        if !is_frontal {
            return None;
        }

        // Push player along sliding door travel by step movement
        Some(step_move)
    }
}

/// Attempts to push player by `push_world` excluding `self_model` from solids; returns `false` if blocked.
pub(super) fn try_push_player_excluding_self(
    self_model: &str,
    push_world: Vec3,
    player: &mut crate::player::PlayerController,
    col_res: &mut Option<ResMut<crate::player::LevelCollisionResource>>,
) -> bool {
    let gs_push = [push_world.x, -push_world.z, push_world.y];
    let Some(col_res_mut) = col_res.as_mut() else {
        player.sim.current.origin[0] += gs_push[0];
        player.sim.current.origin[1] += gs_push[1];
        player.sim.current.origin[2] += gs_push[2];
        return true;
    };
    let Some(col_model) = col_res_mut.model.as_mut() else {
        player.sim.current.origin[0] += gs_push[0];
        player.sim.current.origin[1] += gs_push[1];
        player.sim.current.origin[2] += gs_push[2];
        return true;
    };

    let self_idx = self_model
        .strip_prefix('*')
        .and_then(|s| s.parse::<usize>().ok());
    let mut saved_solid = None;
    if let Some(idx) = self_idx {
        for ent in &mut col_model.brush_entities {
            if ent.model_index == idx {
                saved_solid = Some((idx, ent.solid));
                ent.solid = goldsrc_formats::ir::SOLID_NOT;
                break;
            }
        }
    }

    let start = player.sim.current.origin;
    let end = [
        start[0] + gs_push[0],
        start[1] + gs_push[1],
        start[2] + gs_push[2],
    ];
    let hull = player.sim.current.active_hull();
    let tr = {
        use goldsrc_engine_physics::WorldTrace;
        col_res
            .as_ref()
            .expect("checked above")
            .trace_player_hull(start, end, hull)
    };

    if let Some((idx, s)) = saved_solid {
        for ent in &mut col_res
            .as_mut()
            .expect("checked above")
            .model
            .as_mut()
            .expect("checked above")
            .brush_entities
        {
            if ent.model_index == idx {
                ent.solid = s;
                break;
            }
        }
    }

    if tr.all_solid || tr.fraction < 0.85 {
        false
    } else {
        player.sim.current.origin = tr.endpos;
        true
    }
}
