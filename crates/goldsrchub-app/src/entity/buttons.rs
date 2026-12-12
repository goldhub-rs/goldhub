use bevy::prelude::*;

use super::{BspSubmodelMesh, ButtonEntity, DoorEntity, DoorState, PlatEntity};

#[allow(clippy::type_complexity)]
fn sync_translated_submodel(
    model: &str,
    offset: Vec3,
    base_gs_origin: [f32; 3],
    base_gs_mins: [f32; 3],
    base_gs_maxs: [f32; 3],
    submodel_query: &mut Query<
        (&BspSubmodelMesh, &mut Transform),
        (
            Without<DoorEntity>,
            Without<crate::player::PlayerController>,
        ),
    >,
    collision_res: &mut Option<ResMut<crate::player::LevelCollisionResource>>,
) {
    for (submesh, mut mesh_t) in submodel_query.iter_mut() {
        if submesh.model == model {
            mesh_t.translation = offset;
            mesh_t.rotation = Quat::IDENTITY;
        }
    }
    let Some(col_res) = collision_res.as_mut() else {
        return;
    };
    let Some(col_model) = col_res.model.as_mut() else {
        return;
    };
    let Some(sub_num) = model
        .strip_prefix('*')
        .and_then(|s| s.parse::<usize>().ok())
    else {
        return;
    };
    let gs_delta = [offset.x, -offset.z, offset.y];
    for ent in &mut col_model.brush_entities {
        if ent.model_index == sub_num {
            ent.origin = [
                base_gs_origin[0] + gs_delta[0],
                base_gs_origin[1] + gs_delta[1],
                base_gs_origin[2] + gs_delta[2],
            ];
            ent.mins = [
                base_gs_mins[0] + gs_delta[0],
                base_gs_mins[1] + gs_delta[1],
                base_gs_mins[2] + gs_delta[2],
            ];
            ent.maxs = [
                base_gs_maxs[0] + gs_delta[0],
                base_gs_maxs[1] + gs_delta[1],
                base_gs_maxs[2] + gs_delta[2],
            ];
        }
    }
}

/// Updates `func_button` press travel, wait cooldown, and return animation.
#[allow(clippy::type_complexity)]
pub fn update_buttons_system(
    time: Res<Time>,
    mut button_query: Query<&mut ButtonEntity>,
    mut submodel_query: Query<
        (&BspSubmodelMesh, &mut Transform),
        (
            Without<DoorEntity>,
            Without<crate::player::PlayerController>,
        ),
    >,
    mut collision_res: Option<ResMut<crate::player::LevelCollisionResource>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for mut btn in &mut button_query {
        let mut moved = false;
        let step = (btn.speed * dt) / btn.move_distance.max(1.0);
        if btn.is_pressed {
            if btn.progress < 1.0 {
                btn.progress = (btn.progress + step).min(1.0);
                moved = true;
            } else if btn.wait >= 0.0 {
                btn.wait_timer -= dt;
                if btn.wait_timer <= 0.0 {
                    btn.is_pressed = false;
                }
            }
        } else if btn.progress > 0.0 {
            btn.progress = (btn.progress - step).max(0.0);
            moved = true;
        }
        if moved {
            let offset = btn.move_dir * (btn.move_distance * btn.progress);
            sync_translated_submodel(
                &btn.model,
                offset,
                btn.base_gs_origin,
                btn.base_gs_mins,
                btn.base_gs_maxs,
                &mut submodel_query,
                &mut collision_res,
            );
        }
    }
}

/// Updates `func_plat` elevator vertical motion and carries standing player.
#[allow(clippy::type_complexity)]
pub fn update_plats_system(
    time: Res<Time>,
    mut plat_query: Query<&mut PlatEntity>,
    mut player_query: Query<&mut crate::player::PlayerController>,
    mut submodel_query: Query<
        (&BspSubmodelMesh, &mut Transform),
        (
            Without<DoorEntity>,
            Without<crate::player::PlayerController>,
        ),
    >,
    mut collision_res: Option<ResMut<crate::player::LevelCollisionResource>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let mut player_opt = player_query.get_single_mut().ok();
    for mut plat in &mut plat_query {
        let cur_y = plat.height * plat.progress;
        let on_plat = player_opt.as_ref().is_some_and(|p| {
            let o = p.sim.current.origin;
            let p_pos = Vec3::new(o[0], o[2], -o[1]);
            let feet_y = p_pos.y - if p.sim.current.is_ducking { 18.0 } else { 36.0 };
            p_pos.x + 16.0 >= plat.bmin.x
                && p_pos.x - 16.0 <= plat.bmax.x
                && p_pos.z + 16.0 >= plat.bmin.z
                && p_pos.z - 16.0 <= plat.bmax.z
                && (feet_y - (plat.bmax.y + cur_y)).abs() <= 10.0
        });
        if on_plat && plat.state == DoorState::Closed {
            plat.state = DoorState::Opening;
        }
        let step = (plat.speed * dt) / plat.height.max(1.0);
        let prev_progress = plat.progress;
        match plat.state {
            DoorState::Opening => {
                plat.progress = (plat.progress + step).min(1.0);
                if plat.progress >= 1.0 {
                    plat.state = DoorState::Open;
                    plat.wait_timer = 3.0;
                }
            }
            DoorState::Open => {
                plat.wait_timer -= dt;
                if plat.wait_timer <= 0.0 && !on_plat {
                    plat.state = DoorState::Closing;
                }
            }
            DoorState::Closing => {
                plat.progress = (plat.progress - step).max(0.0);
                if plat.progress <= 0.0 {
                    plat.state = DoorState::Closed;
                }
            }
            DoorState::Closed => {}
        }
        if (plat.progress - prev_progress).abs() > f32::EPSILON {
            let delta_y = plat.height * (plat.progress - prev_progress);
            if on_plat && let Some(ref mut p) = player_opt {
                p.sim.current.origin[2] += delta_y;
            }
            sync_translated_submodel(
                &plat.model,
                Vec3::new(0.0, plat.height * plat.progress, 0.0),
                plat.base_gs_origin,
                plat.base_gs_mins,
                plat.base_gs_maxs,
                &mut submodel_query,
                &mut collision_res,
            );
        }
    }
}
