use bevy::prelude::*;

use crate::audio::{GameSearchPaths, GoldSrcAudioBank};

use super::door_physics::{
    compute_door_push_on_player, orient_rotating_door_away, sync_door_mesh_and_collision,
    try_push_player_excluding_self,
};
use super::{
    BspEntityKv, BspSubmodelMesh, DoorEntity, DoorState, get_submodel_bounds, get_submodel_raw_gs,
    parse_bsp_movedir,
};

pub(super) const DOOR_AUDIO_SPATIAL_SCALE: f32 = 1.0 / 128.0;
pub(super) const DOOR_AUDIO_VOLUME: f32 = 1.35;

pub(super) fn spawn_door_sound(
    commands: &mut Commands,
    sound_name: Option<&String>,
    center: Vec3,
    volume: f32,
    audio_bank: &mut GoldSrcAudioBank,
    search_paths: &GameSearchPaths,
    audio_sources: &mut Assets<AudioSource>,
) {
    if let Some(snd) = sound_name
        && let Some(h) = audio_bank.get_or_load_sound(snd, &search_paths.dirs, audio_sources)
    {
        commands.spawn((
            AudioPlayer::new(h),
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(bevy::audio::SpatialScale::new(DOOR_AUDIO_SPATIAL_SCALE))
                .with_volume(bevy::audio::Volume::new(volume)),
            Transform::from_translation(center),
        ));
    }
}

/// Computes visual submodel translation and rotation for a door at `progress`.
pub(super) fn compute_door_pose(door: &DoorEntity, progress: f32) -> (Vec3, Quat) {
    if door.is_rotating {
        let rot = door.start_rot.slerp(door.target_rot, progress);
        let p = door.hinge_origin;
        (p - rot.mul_vec3(p), rot)
    } else {
        let delta = (door.target_pos - door.start_pos) * progress;
        (delta, Quat::IDENTITY)
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn spawn_door_entity(
    commands: &mut Commands,
    kv: &BspEntityKv<'_>,
    bevy_origin: Vec3,
    collision_res: Option<&Res<crate::player::LevelCollisionResource>>,
) {
    let is_rotating = kv.classname == "func_door_rotating";
    let speed = kv.speed_str.parse::<f32>().unwrap_or(100.0).max(10.0);
    let wait = kv.wait_str.parse::<f32>().unwrap_or(4.0);
    let dmg = kv.dmg_str.parse::<f32>().unwrap_or(2.0);
    let movesnd = kv.movesnd_str.parse::<u32>().unwrap_or(0);
    let stopsnd = kv.stopsnd_str.parse::<u32>().unwrap_or(0);
    let move_sound = if movesnd > 0 {
        Some(format!("doors/doormove{}.wav", movesnd.clamp(1, 10)))
    } else {
        None
    };
    let stop_sound = if stopsnd > 0 {
        Some(format!("doors/doorstop{}.wav", stopsnd.clamp(1, 8)))
    } else {
        None
    };
    let distance = kv.distance_str.parse::<f32>().unwrap_or(90.0);
    let lip = kv.lip_str.parse::<f32>().unwrap_or(0.0);

    let (bmin, bmax) = get_submodel_bounds(kv.model_str, bevy_origin, collision_res);
    let (base_gs_mins, base_gs_maxs, base_gs_origin) =
        get_submodel_raw_gs(kv.model_str, collision_res);
    let center = (bmin + bmax) * 0.5;
    let spawnflags = kv.spawnflags_str.parse::<u32>().unwrap_or(0);
    let start_open = (spawnflags & 1) != 0;
    let reverse = (spawnflags & 2) != 0;
    let passable = (spawnflags & 8) != 0;
    let is_oneway = (spawnflags & 16) != 0;
    let is_toggle = (spawnflags & 32) != 0 || wait < 0.0;
    let use_only = (spawnflags & 256) != 0;
    // GoldSrc CBaseToggle::AxisDir: Z-rot=default(Y Bevy), BIT(6)=GS Y(NEG_Z Bevy), BIT(7)=GS X(X Bevy)
    let rot_axis = if (spawnflags & 128) != 0 {
        Vec3::X
    } else if (spawnflags & 64) != 0 {
        Vec3::NEG_Z
    } else {
        Vec3::Y
    };
    let hinge_origin = if kv.origin_str.is_empty() {
        Vec3::new(bmin.x, center.y, bmin.z)
    } else {
        bevy_origin
    };

    let (start_pos, target_pos, start_rot, target_rot) = if is_rotating {
        let angle_deg = if reverse { -distance } else { distance };
        let angle_rad = angle_deg.to_radians();
        (
            center,
            center,
            Quat::IDENTITY,
            Quat::from_axis_angle(rot_axis, angle_rad),
        )
    } else {
        let move_dir = parse_bsp_movedir(kv.angles_str);
        // GoldSrc CBaseDoor::Spawn: dist = (|movedir * (size - 2)|) - lip
        let size_along_dir = (bmax - bmin).dot(move_dir.abs());
        let dist = ((size_along_dir - 2.0) - lip).max(0.0);
        (
            center,
            center + move_dir * dist,
            Quat::IDENTITY,
            Quat::IDENTITY,
        )
    };

    let (pos1, pos2, rot1, rot2) = if start_open {
        (target_pos, start_pos, target_rot, start_rot)
    } else {
        (start_pos, target_pos, start_rot, target_rot)
    };

    commands.spawn((
        DoorEntity {
            model: kv.model_str.to_string(),
            targetname: kv.targetname.to_string(),
            target: kv.target.to_string(),
            spawnflags,
            speed,
            wait,
            dmg,
            wait_timer: 0.0,
            blocked_cooldown: 0.0,
            touch_cooldown: 0.0,
            state: DoorState::Closed,
            is_rotating,
            is_toggle,
            is_oneway,
            use_only,
            start_open,
            passable,
            rot_axis,
            hinge_origin,
            start_pos: pos1,
            target_pos: pos2,
            start_rot: rot1,
            target_rot: rot2,
            distance,
            current_progress: 0.0,
            move_sound,
            stop_sound,
            bmin,
            bmax,
            base_gs_mins,
            base_gs_maxs,
            base_gs_origin,
        },
        Transform::from_translation(pos1),
        Visibility::default(),
    ));

    tracing::info!(
        model = kv.model_str,
        classname = kv.classname,
        speed = speed,
        "Spawned interactive door entity"
    );
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn try_advance_door_and_push(
    door: &mut DoorEntity,
    next_progress: f32,
    reversed_state: DoorState,
    half_h: f32,
    player: &mut crate::player::PlayerController,
    submodel_query: &mut Query<
        (&BspSubmodelMesh, &mut Transform),
        (
            Without<DoorEntity>,
            Without<crate::player::PlayerController>,
        ),
    >,
    collision_res: &mut Option<ResMut<crate::player::LevelCollisionResource>>,
    blocked_groups: &mut Vec<(String, DoorState, f32)>,
) -> bool {
    let prev_progress = door.current_progress;
    door.current_progress = next_progress;
    sync_door_mesh_and_collision(door, submodel_query, collision_res);

    let cur_ori = player.sim.current.origin;
    let cur_p = Vec3::new(cur_ori[0], cur_ori[2], -cur_ori[1]);
    if let Some(push) = compute_door_push_on_player(door, prev_progress, cur_p, half_h)
        && !try_push_player_excluding_self(&door.model, push, player, collision_res)
    {
        door.current_progress = prev_progress;
        sync_door_mesh_and_collision(door, submodel_query, collision_res);
        if door.blocked_cooldown <= 0.0 {
            door.blocked_cooldown = 0.25;
            if door.dmg > 0.0 {
                player.health = (player.health - door.dmg).max(0.0);
            }
            if door.wait >= 0.0 {
                door.state = reversed_state;
                if !door.targetname.is_empty() {
                    blocked_groups.push((door.targetname.clone(), reversed_state, prev_progress));
                }
            }
        }
        return false;
    }
    true
}

/// Advances active door state, interpolates movement, executes `SV_PushMove`/`DoorBlocked`, and manages audio.
#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn update_doors_system(
    mut commands: Commands,
    time: Res<Time>,
    search_paths: Res<GameSearchPaths>,
    mut audio_bank: ResMut<GoldSrcAudioBank>,
    mut audio_sources: ResMut<Assets<AudioSource>>,
    mut collision_res: Option<ResMut<crate::player::LevelCollisionResource>>,
    mut door_query: Query<(Entity, &mut DoorEntity)>,
    mut submodel_query: Query<
        (&BspSubmodelMesh, &mut Transform),
        (
            Without<DoorEntity>,
            Without<crate::player::PlayerController>,
        ),
    >,
    mut player_query: Query<&mut crate::player::PlayerController>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    let Ok(mut player) = player_query.get_single_mut() else {
        return;
    };
    let gs_ori = player.sim.current.origin;
    let player_hull_center = Vec3::new(gs_ori[0], gs_ori[2], -gs_ori[1]);
    let half_h = if player.sim.current.is_ducking {
        18.0
    } else {
        36.0
    };

    // 1. Direct DoorTouch (unnamed non-use_only doors; named doors wait for trigger_multiple/Use!)
    for (_door_ent, mut door) in &mut door_query {
        door.blocked_cooldown = (door.blocked_cooldown - dt).max(0.0);
        door.touch_cooldown = (door.touch_cooldown - dt).max(0.0);

        if !door.targetname.is_empty() || door.use_only || door.touch_cooldown > 0.0 {
            continue;
        }

        let (vis_pos, vis_rot) = compute_door_pose(&door, door.current_progress);
        let touches_door = if door.is_rotating {
            let pivot = door.hinge_origin;
            let local_p = vis_rot.inverse() * (player_hull_center - pivot) + pivot;
            local_p.x >= door.bmin.x - 20.0
                && local_p.x <= door.bmax.x + 20.0
                && local_p.y >= door.bmin.y - half_h
                && local_p.y <= door.bmax.y + half_h
                && local_p.z >= door.bmin.z - 20.0
                && local_p.z <= door.bmax.z + 20.0
        } else {
            let cmin = door.bmin + vis_pos;
            let cmax = door.bmax + vis_pos;
            player_hull_center.x >= cmin.x - 20.0
                && player_hull_center.x <= cmax.x + 20.0
                && player_hull_center.y >= cmin.y - half_h
                && player_hull_center.y <= cmax.y + half_h
                && player_hull_center.z >= cmin.z - 20.0
                && player_hull_center.z <= cmax.z + 20.0
        };

        if !touches_door {
            continue;
        }

        if door.state == DoorState::Closed {
            orient_rotating_door_away(&mut door, player_hull_center);
            door.state = DoorState::Opening;
            door.touch_cooldown = 0.6;
        } else if door.is_toggle && door.state == DoorState::Open {
            // `de_nuke` Squeaky (`SF_DOOR_NO_AUTO_RETURN`): touching from open side closes it!
            door.state = DoorState::Closing;
            door.touch_cooldown = 0.6;
        } else {
            continue;
        }

        spawn_door_sound(
            &mut commands,
            door.move_sound.as_ref(),
            (door.bmin + door.bmax) * 0.5,
            1.5,
            &mut audio_bank,
            &search_paths,
            &mut audio_sources,
        );
    }

    // 2. Integrate active doors with SV_PushMove / SV_PushRotate and collect blocked group targets
    let mut blocked_groups: Vec<(String, DoorState, f32)> = Vec::new();
    for (_door_ent, mut door) in &mut door_query {
        let travel_time = if door.is_rotating {
            door.distance.to_radians() / door.speed.to_radians().max(0.1)
        } else {
            door.start_pos.distance(door.target_pos) / door.speed.max(1.0)
        };
        let step = if travel_time > 0.0 {
            dt / travel_time
        } else {
            1.0
        };

        match door.state {
            DoorState::Closed => {
                // Keep START_OPEN / initial pose synced
                sync_door_mesh_and_collision(&door, &mut submodel_query, &mut collision_res);
            }
            DoorState::Opening => {
                let next_progress = (door.current_progress + step).min(1.0);
                if !try_advance_door_and_push(
                    &mut door,
                    next_progress,
                    DoorState::Closing,
                    half_h,
                    &mut player,
                    &mut submodel_query,
                    &mut collision_res,
                    &mut blocked_groups,
                ) {
                    continue;
                }
                if door.current_progress >= 1.0 {
                    door.state = DoorState::Open;
                    door.wait_timer = door.wait;
                    door.touch_cooldown = 0.45;
                    spawn_door_sound(
                        &mut commands,
                        door.stop_sound.as_ref(),
                        (door.bmin + door.bmax) * 0.5,
                        DOOR_AUDIO_VOLUME,
                        &mut audio_bank,
                        &search_paths,
                        &mut audio_sources,
                    );
                }
            }
            DoorState::Open => {
                if !door.is_toggle && door.wait >= 0.0 {
                    door.wait_timer -= dt;
                    if door.wait_timer <= 0.0 {
                        door.state = DoorState::Closing;
                        spawn_door_sound(
                            &mut commands,
                            door.move_sound.as_ref(),
                            (door.bmin + door.bmax) * 0.5,
                            DOOR_AUDIO_VOLUME,
                            &mut audio_bank,
                            &search_paths,
                            &mut audio_sources,
                        );
                    }
                }
            }
            DoorState::Closing => {
                let next_progress = (door.current_progress - step).max(0.0);
                if !try_advance_door_and_push(
                    &mut door,
                    next_progress,
                    DoorState::Opening,
                    half_h,
                    &mut player,
                    &mut submodel_query,
                    &mut collision_res,
                    &mut blocked_groups,
                ) {
                    continue;
                }
                if door.current_progress <= 0.0 {
                    door.state = DoorState::Closed;
                    door.touch_cooldown = 0.45;
                    spawn_door_sound(
                        &mut commands,
                        door.stop_sound.as_ref(),
                        (door.bmin + door.bmax) * 0.5,
                        DOOR_AUDIO_VOLUME,
                        &mut audio_bank,
                        &search_paths,
                        &mut audio_sources,
                    );
                }
            }
        }
    }

    // 3. Reverse and lockstep-synchronize companion leaves in team doors (`de_nuke` GlassDoor1..4)
    for (group_name, reversed_state, sync_prog) in blocked_groups {
        for (_ent, mut door) in &mut door_query {
            if door.targetname == group_name && door.wait >= 0.0 {
                door.state = reversed_state;
                door.current_progress = sync_prog;
                door.blocked_cooldown = 0.25;
                sync_door_mesh_and_collision(&door, &mut submodel_query, &mut collision_res);
            }
        }
    }

    // 4. Synchronize state and progress across all door leaves sharing targetname (GoldSrc m_pLink parity)
    let mut team_states: std::collections::HashMap<String, (DoorState, f32, f32)> =
        std::collections::HashMap::new();
    for (_ent, door) in &door_query {
        if !door.targetname.is_empty() && door.state != DoorState::Closed {
            team_states
                .entry(door.targetname.clone())
                .and_modify(|(st, prog, tm)| {
                    if *st == DoorState::Closed && door.state != DoorState::Closed {
                        *st = door.state;
                        *prog = door.current_progress;
                        *tm = door.wait_timer;
                    }
                })
                .or_insert((door.state, door.current_progress, door.wait_timer));
        }
    }
    for (group, (st, prog, tm)) in team_states {
        for (_ent, mut door) in &mut door_query {
            if door.targetname == group {
                if door.state != st {
                    door.state = st;
                    door.wait_timer = tm;
                }
                if (door.current_progress - prog).abs() > 1e-3 {
                    door.current_progress = prog;
                    sync_door_mesh_and_collision(&door, &mut submodel_query, &mut collision_res);
                }
            }
        }
    }
}
