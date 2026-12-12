use super::viewmodel_fx::{play_ui_sound, spawn_grenade_entity};
use super::{
    ActiveWeaponState, CombatAudio, CombatEvents, CombatQueries, CombatVfxAssets, WeaponSlotData,
    get_weapon_def,
};
use crate::combat::recoil::PlayerRecoil;
use crate::entity::{BreakEntityEvent, BreakableMaterial, FireTargetEvent, ray_intersects_aabb};
use crate::player::{CachedWorldCollision, PlayerController};
use crate::sprite::SpriteStore;
use crate::studio::store::StudioModelStore;
use bevy::prelude::*;
use goldsrc_server_cstrike::PlantedC4;

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn handle_knife_attack(
    commands: &mut Commands,
    mouse_button: &ButtonInput<MouseButton>,
    input_blocked_by_menu: bool,
    state: &mut ActiveWeaponState,
    player_ctrl: &mut Option<Mut<PlayerController>>,
    collision_res: &CachedWorldCollision,
    audio: &mut CombatAudio,
    queries: &mut CombatQueries,
    events: &mut CombatEvents,
) {
    let lmb_pressed = !input_blocked_by_menu && mouse_button.just_pressed(MouseButton::Left);
    let rmb_pressed = !input_blocked_by_menu && mouse_button.just_pressed(MouseButton::Right);

    if (lmb_pressed && state.next_primary_attack <= 0.0)
        || (rmb_pressed && state.next_secondary_attack <= 0.0)
    {
        let is_stab = rmb_pressed;
        let (reach, base_dmg, anim_seq, anim_miss_seq, next_p, next_s) = if is_stab {
            (32.0_f32, 65.0_f32, 4usize, 5usize, 1.1_f32, 1.1_f32)
        } else {
            let seq = if state.shots_fired.is_multiple_of(2) {
                6usize
            } else {
                7usize
            };
            state.shots_fired = state.shots_fired.wrapping_add(1);
            (48.0_f32, 15.0_f32, seq, seq, 0.4_f32, 0.5_f32)
        };

        state.next_primary_attack = next_p;
        state.next_secondary_attack = next_s;

        if let Some(p) = player_ctrl {
            p.trigger_third_person_shoot(0.3);
        }

        // Knife Raycast & Hull Trace
        if let Ok(cam_t) = queries.camera.get_single() {
            let eye_pos = player_ctrl.as_deref().map_or_else(
                || cam_t.translation(),
                |p| {
                    Vec3::new(
                        p.sim.current.origin[0],
                        p.sim.current.origin[2] + p.sim.current.view_height,
                        -p.sim.current.origin[1],
                    )
                },
            );

            let fwd = player_ctrl.as_deref().map_or_else(
                || cam_t.forward().as_vec3(),
                |p| {
                    let yaw_quat = Quat::from_rotation_y(p.yaw);
                    let pitch_quat = Quat::from_rotation_x(p.pitch);
                    (yaw_quat * pitch_quat * Vec3::NEG_Z).normalize()
                },
            );

            let mut hit_something = false;

            // 1. Hostage / Entity hit
            for (_h_ent, mut hostage, mut anim, mut bounds, _ws, ht) in &mut queries.hostage {
                if hostage.is_dead {
                    continue;
                }
                let h_trans = ht.translation();
                let (bmin, bmax) = (h_trans + bounds.mins, h_trans + bounds.maxs);
                if let Some(_dist) = ray_intersects_aabb(eye_pos, fwd, reach + 6.0, bmin, bmax) {
                    hit_something = true;
                    hostage.health -= base_dmg;
                    let snd = format!(
                        "weapons/knife_hit{}.wav",
                        ((eye_pos.x.abs() as usize) % 4) + 1
                    );
                    play_ui_sound(
                        commands,
                        &snd,
                        &audio.search_paths,
                        &mut audio.audio_bank,
                        &mut audio.audio_sources,
                    );

                    if hostage.health <= 0.0 {
                        hostage.is_dead = true;
                        if let Some(pc) = player_ctrl {
                            pc.apply_hostage_penalty(base_dmg, true);
                        }
                        anim.set_sequence(31, 24.0, false);
                        bounds.mins = Vec3::ZERO;
                        bounds.maxs = Vec3::ZERO;
                        if let Some(h) = audio.audio_bank.get_or_load_sound(
                            "radio/hosdown.wav",
                            &audio.search_paths.dirs,
                            &mut audio.audio_sources,
                        ) {
                            commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
                        }
                    } else if let Some(pc) = player_ctrl {
                        pc.apply_hostage_penalty(base_dmg, false);
                    }
                    break;
                }
            }

            // 2. Breakable brush entity hit (Breakables take 2x damage from knife, instant on crowbar flag)
            if !hit_something {
                for (_b_ent, mut b) in &mut queries.breakable {
                    if b.is_broken {
                        continue;
                    }
                    if let Some(_dist) =
                        ray_intersects_aabb(eye_pos, fwd, reach + 6.0, b.bmin, b.bmax)
                    {
                        hit_something = true;
                        let knife_dmg = base_dmg * 2.0;
                        b.health -= knife_dmg;
                        let snd = if b.material == BreakableMaterial::Glass {
                            "debris/bustglass1.wav"
                        } else {
                            "weapons/knife_hitwall1.wav"
                        };
                        play_ui_sound(
                            commands,
                            snd,
                            &audio.search_paths,
                            &mut audio.audio_bank,
                            &mut audio.audio_sources,
                        );

                        if b.health <= 0.0 {
                            b.is_broken = true;
                            let center = (b.bmin + b.bmax) * 0.5;
                            events.break_ent.send(BreakEntityEvent {
                                origin: center,
                                material: b.material,
                                model: b.model.clone(),
                                explodemagnitude: b.explodemagnitude,
                            });
                            events.fire.send(FireTargetEvent {
                                target: b.target.clone(),
                            });
                        }
                        break;
                    }
                }
            }

            // 3. World BSP hit
            if !hit_something && collision_res.is_loaded() {
                use goldsrc_engine_physics::WorldTrace;
                let p1 = [eye_pos.x, -eye_pos.z, eye_pos.y];
                let end_pos = eye_pos + fwd * reach;
                let p2 = [end_pos.x, -end_pos.z, end_pos.y];
                let tr = collision_res.trace_player_hull(p1, p2, 0);
                if tr.fraction < 1.0 && !collision_res.is_sky_hit(p1, &tr) {
                    hit_something = true;
                    play_ui_sound(
                        commands,
                        "weapons/knife_hitwall1.wav",
                        &audio.search_paths,
                        &mut audio.audio_bank,
                        &mut audio.audio_sources,
                    );
                    // Knife hits on walls produce impact audio only (no bullet sparks or smoke puffs).
                }
            }

            // Animation & Miss sound
            let target_anim = if hit_something {
                anim_seq
            } else {
                anim_miss_seq
            };
            for (_, _, mut anim) in &mut queries.vm {
                anim.set_sequence(target_anim, 30.0, false);
            }

            if !hit_something {
                let miss_snd = if is_stab {
                    "weapons/knife_slash1.wav"
                } else {
                    "weapons/knife_slash2.wav"
                };
                play_ui_sound(
                    commands,
                    miss_snd,
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn handle_grenade_throw(
    commands: &mut Commands,
    time: &Time,
    dt: f32,
    mouse_button: &ButtonInput<MouseButton>,
    input_blocked_by_menu: bool,
    state: &mut ActiveWeaponState,
    recoil: &PlayerRecoil,
    player_ctrl: &mut Option<Mut<PlayerController>>,
    collision_res: &CachedWorldCollision,
    model_store: &mut StudioModelStore,
    sprite_store: &mut SpriteStore,
    audio: &mut CombatAudio,
    vfx: &mut CombatVfxAssets,
    queries: &mut CombatQueries,
) {
    let lmb_pressed = !input_blocked_by_menu && mouse_button.pressed(MouseButton::Left);

    if !state.pin_pulled
        && !input_blocked_by_menu
        && mouse_button.just_pressed(MouseButton::Left)
        && state.next_primary_attack <= 0.0
    {
        state.pin_pulled = true;
        state.pin_pull_timer = 0.0;
        play_ui_sound(
            commands,
            "weapons/pinpull.wav",
            &audio.search_paths,
            &mut audio.audio_bank,
            &mut audio.audio_sources,
        );
        for (_, _, mut anim) in &mut queries.vm {
            anim.set_sequence_hold(1, 41.0); // HEGRENADE_PULLPIN @ 41 fps
        }
    } else if state.pin_pulled {
        state.pin_pull_timer += dt;
        if !lmb_pressed && state.pin_pull_timer >= 0.5 {
            state.pin_pulled = false;
            state.pin_pull_timer = 0.0;
            state.next_primary_attack = 0.6;

            let throw_fps = model_store
                .models
                .get(get_weapon_def(state.id).v_model)
                .and_then(|m| m.model.rig.sequences.get(2))
                .map_or(30.0, |s| s.fps);
            for (_, _, mut anim) in &mut queries.vm {
                anim.set_sequence(2, throw_fps, false); // HEGRENADE_THROW
            }
            if let Some(p) = player_ctrl {
                p.trigger_third_person_shoot(0.35);
            }

            if let Ok(cam_t) = queries.camera.get_single() {
                let eye_pos = player_ctrl.as_deref().map_or_else(
                    || cam_t.translation(),
                    |p| {
                        Vec3::new(
                            p.sim.current.origin[0],
                            p.sim.current.origin[2] + p.sim.current.view_height,
                            -p.sim.current.origin[1],
                        )
                    },
                );
                let player_vel = player_ctrl.as_deref().map_or(Vec3::ZERO, |p| {
                    let v = p.sim.current.velocity;
                    Vec3::new(v[0], v[2], -v[1])
                });

                let yaw_rad =
                    player_ctrl.as_deref().map_or(0.0, |p| p.yaw) + recoil.punch_yaw.to_radians();
                let pitch_rad = player_ctrl.as_deref().map_or(0.0, |p| p.pitch);
                let pitch_deg = pitch_rad.to_degrees() + recoil.punch_pitch;
                let gs_pitch = -pitch_deg;
                let adj_gs_pitch = if gs_pitch < 0.0 {
                    -10.0 + gs_pitch * (80.0 / 90.0)
                } else {
                    -10.0 + gs_pitch * (100.0 / 90.0)
                };
                let fl_vel = ((90.0 - adj_gs_pitch) * 6.0).clamp(0.0, 750.0);
                let throw_pitch_rad = (-adj_gs_pitch).to_radians();
                let throw_dir = Quat::from_rotation_y(yaw_rad)
                    * Quat::from_rotation_x(throw_pitch_rad)
                    * Vec3::NEG_Z;
                let launch_vel = throw_dir * fl_vel + player_vel;

                let desired_launch = eye_pos + throw_dir * 16.0;
                let launch_pos = if collision_res.is_loaded() {
                    use goldsrc_engine_physics::WorldTrace;
                    let tr = collision_res.trace_player_hull(
                        [eye_pos.x, -eye_pos.z, eye_pos.y],
                        [desired_launch.x, -desired_launch.z, desired_launch.y],
                        0,
                    );
                    Vec3::new(tr.endpos[0], tr.endpos[2], -tr.endpos[1])
                } else {
                    desired_launch
                };

                let seed_bits = time.elapsed_secs().to_bits();
                spawn_grenade_entity(
                    commands,
                    state.id,
                    launch_pos,
                    launch_vel,
                    yaw_rad,
                    pitch_rad,
                    seed_bits,
                    model_store,
                    sprite_store,
                    &audio.search_paths,
                    vfx,
                );
            }

            // Consume 1 grenade charge; keep item when reserve > 0 (e.g., 2nd Flashbang), else promote/retire
            state.reserve = (state.reserve - 1).max(0);
            state.clip = state.reserve;
            state.clip = state.reserve;
            if let Ok(mut inv) = queries.inventory.get_single_mut() {
                if !inv.bucket_weapons[3].is_empty() {
                    let idx = inv.bucket_cursor[3].min(inv.bucket_weapons[3].len() - 1);
                    if state.reserve > 0 {
                        inv.bucket_weapons[3][idx].reserve = state.reserve;
                        inv.slot4.reserve = state.reserve;
                    } else {
                        inv.bucket_weapons[3].remove(idx);
                        if inv.bucket_weapons[3].is_empty() {
                            inv.bucket_cursor[3] = 0;
                            inv.slot4 = WeaponSlotData::empty();
                        } else {
                            inv.bucket_cursor[3] %= inv.bucket_weapons[3].len();
                            inv.slot4 = inv.bucket_weapons[3][inv.bucket_cursor[3]];
                        }
                        inv.active_slot = 3;
                    }
                } else if state.reserve == 0 {
                    inv.slot4 = WeaponSlotData::empty();
                    inv.active_slot = 3;
                }
            }
            state.pending_knife_swap_timer = Some(0.5);
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn handle_c4_arming(
    commands: &mut Commands,
    dt: f32,
    mouse_button: &ButtonInput<MouseButton>,
    input_blocked_by_menu: bool,
    state: &mut ActiveWeaponState,
    player_ctrl: &mut Option<Mut<PlayerController>>,
    model_store: &mut StudioModelStore,
    audio: &mut CombatAudio,
    vfx: &mut CombatVfxAssets,
    queries: &mut CombatQueries,
) {
    let in_bomb_zone = player_ctrl.as_deref().is_some_and(|p| p.in_bomb_zone);
    let on_ground = player_ctrl
        .as_deref()
        .is_some_and(|p| p.sim.current.on_ground);
    let lmb_pressed = !input_blocked_by_menu && mouse_button.pressed(MouseButton::Left);

    if !state.c4_arming {
        if !input_blocked_by_menu
            && mouse_button.just_pressed(MouseButton::Left)
            && state.next_primary_attack <= 0.0
        {
            if !in_bomb_zone {
                state.next_primary_attack = 1.0;
                if let Some(p) = player_ctrl {
                    p.set_center_message("#C4_Plant_At_Bomb_Spot", 2.0);
                }
            } else if !on_ground {
                state.next_primary_attack = 1.0;
                if let Some(p) = player_ctrl {
                    p.set_center_message("#C4_Plant_Must_Be_On_Ground", 2.0);
                }
            } else {
                state.c4_arming = true;
                state.c4_arm_timer = 0.0;
                play_ui_sound(
                    commands,
                    "weapons/c4_click.wav",
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                );
                let arm_fps = model_store
                    .models
                    .get("models/v_c4.mdl")
                    .and_then(|m| m.model.rig.sequences.get(3))
                    .map_or(30.0, |s| s.fps);
                for (_, _, mut anim) in &mut queries.vm {
                    anim.set_sequence(3, arm_fps, false); // C4_ARM
                }
                if let Some(p) = player_ctrl {
                    p.trigger_third_person_shoot(0.6);
                }
            }
        }
    } else if !lmb_pressed || !in_bomb_zone || !on_ground {
        state.c4_arming = false;
        state.c4_arm_timer = 0.0;
        // ReGameDLL CC4::WeaponIdle (1.0s on LMB release) / CC4::PrimaryAttack (1.5s on zone/ground abort)
        state.next_primary_attack = if lmb_pressed { 1.5 } else { 1.0 };
        if !in_bomb_zone {
            if let Some(p) = player_ctrl {
                p.set_center_message("#C4_Arming_Cancelled", 2.0);
            }
        } else if !on_ground && let Some(p) = player_ctrl {
            p.set_center_message("#C4_Plant_Must_Be_On_Ground", 2.0);
        }
        for (_, _, mut anim) in &mut queries.vm {
            anim.set_sequence(0, 15.0, true); // cancel back to C4_IDLE
        }
    } else {
        state.c4_arm_timer += dt;
        if let Some(p) = player_ctrl {
            p.trigger_third_person_shoot(0.35);
        }
        if state.c4_arm_timer >= 3.0 {
            state.c4_arming = false;
            state.c4_arm_timer = 0.0;
            state.c4_placed_anim = true;

            let player_yaw = player_ctrl.as_deref().map_or(0.0, |p| p.yaw);
            let player_ori = player_ctrl.as_deref().map_or(Vec3::ZERO, |p| {
                let o = p.sim.current.origin;
                Vec3::new(o[0], o[2], -o[1])
            });
            // Authentic GoldSrc `CGrenade::ShootSatchelCharge`:
            // Spawns at player waist `pev->origin` with `movetype = MOVETYPE_TOSS` and `velocity = 0`.
            // Does NOT teleport 128 units down instantly; `update_planted_c4_system` applies
            // `sv_gravity 800` smoothly until touching the ground.
            let plant_pos = player_ori + Vec3::NEG_Y * 6.0;

            let c4_parent = commands
                .spawn((
                    PlantedC4 {
                        beep_timer: 0.5,
                        next_freq: 35.0,
                        next_freq_interval: 35.0 / 4.0,
                        blink_timer: 0.5,
                        on_ground: false,
                        ..PlantedC4::new(35.0)
                    },
                    Transform::from_translation(plant_pos)
                        .with_rotation(Quat::from_rotation_y(player_yaw)),
                    Visibility::Inherited,
                ))
                .id();
            if let Some(c4_md) = model_store.get_or_load(
                "models/w_c4.mdl",
                &audio.search_paths,
                &mut vfx.images,
                &mut vfx.materials,
            ) {
                model_store.spawn_static_model_submesh_children(
                    commands,
                    c4_parent,
                    &c4_md,
                    "models/w_c4.mdl",
                    false,
                    Some(2),
                    &mut vfx.meshes,
                );
            }

            play_ui_sound(
                commands,
                "weapons/c4_plant.wav",
                &audio.search_paths,
                &mut audio.audio_bank,
                &mut audio.audio_sources,
            );
            play_ui_sound(
                commands,
                "radio/bombpl.wav",
                &audio.search_paths,
                &mut audio.audio_bank,
                &mut audio.audio_sources,
            );
            if let Some(p) = player_ctrl {
                p.set_center_message("#Bomb_Planted", 4.0);
            }

            let drop_fps = model_store
                .models
                .get("models/v_c4.mdl")
                .and_then(|m| m.model.rig.sequences.get(2))
                .map_or(30.0, |s| s.fps);
            for (_, _, mut anim) in &mut queries.vm {
                anim.set_sequence(2, drop_fps, false); // C4_DROP
            }

            if let Ok(mut inv) = queries.inventory.get_single_mut() {
                inv.slot5 = WeaponSlotData::empty();
                inv.bucket_weapons[4].clear();
                inv.bucket_cursor[4] = 0;
                inv.active_slot = 3;
            }
            state.next_primary_attack = 0.75;
            state.next_secondary_attack = 0.75;
            state.pending_knife_swap_timer = Some(0.5);
        }
    }
}
