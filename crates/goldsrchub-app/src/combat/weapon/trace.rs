use super::decals::{collect_border_decal_targets, emit_surface_impact_fx};
use super::spread::{BULLET_REACH, hash_mix_unit};
use super::{
    BrassCasingProjectile, CombatAudio, CombatEvents, CombatQueries, CombatVfxAssets, WeaponDef,
    WeaponId, shell_model_for_weapon,
};
use crate::combat::recoil::PlayerRecoil;
use crate::entity::{BreakEntityEvent, BreakableMaterial, FireTargetEvent, ray_intersects_aabb};
use crate::player::{CachedWorldCollision, CameraPerspective, PlayerController};
use crate::sprite::{
    SpriteStore, spawn_blood_sprite, spawn_muzzleflash_at, spawn_muzzleflash_attached,
};
use crate::studio::store::StudioModelStore;
use bevy::prelude::*;

/// Fires one hitscan bullet trace with CS 1.6 muzzle flash (unsilenced), brass ejection, wallbang, moving decals, and sparks.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::fn_params_excessive_bools
)]
pub(super) fn fire_single_bullet_trace(
    commands: &mut Commands,
    time: &Time,
    perspective: CameraPerspective,
    right_handed: bool,
    def: &WeaponDef,
    weapon_id: WeaponId,
    silenced: bool,
    burst_mode: bool,
    burst_shot_index: u8,
    emit_muzzle_and_brass: bool,
    spread: f32,
    hash_base: u64,
    cam_t: &GlobalTransform,
    eye_pos: Vec3,
    player_pitch: f32,
    player_yaw: f32,
    recoil: &PlayerRecoil,
    mut player_ctrl: Option<&mut PlayerController>,
    collision: &CachedWorldCollision,
    model_store: &mut StudioModelStore,
    sprite_store: &mut SpriteStore,
    audio: &mut CombatAudio,
    vfx: &mut CombatVfxAssets,
    queries: &mut CombatQueries,
    events: &mut CombatEvents,
) {
    let cam_pos = cam_t.translation();
    let cam_forward = cam_t.forward().as_vec3();
    let cam_right = cam_t.right().as_vec3();
    let cam_up = cam_t.up().as_vec3();

    if emit_muzzle_and_brass {
        if !silenced {
            let flash_light_pos = if perspective == CameraPerspective::FirstPerson {
                if let Some((vm_ent, _, _)) = queries.vm.iter().next() {
                    spawn_muzzleflash_attached(
                        commands,
                        vm_ent,
                        right_handed,
                        sprite_store,
                        &audio.search_paths,
                        &mut vfx.images,
                        &mut vfx.materials,
                        &mut vfx.meshes,
                    );
                }
                cam_pos + cam_forward * 24.0
            } else {
                let barrel_world = eye_pos - Vec3::Y * 10.0 + cam_forward * 34.0 + cam_right * 6.0;
                spawn_muzzleflash_at(
                    commands,
                    barrel_world,
                    sprite_store,
                    &audio.search_paths,
                    &mut vfx.images,
                    &mut vfx.materials,
                    &mut vfx.meshes,
                );
                barrel_world
            };

            commands.spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.85, 0.6),
                    intensity: 6_000.0,
                    range: 240.0,
                    shadows_enabled: false,
                    ..default()
                },
                Transform::from_translation(flash_light_pos),
                crate::entity::ExplosionFlash {
                    lifetime: 0.0,
                    max_lifetime: 0.05,
                    initial_intensity: 6_000.0,
                },
            ));
        }

        // Physical brass shell ejection (`EV_EjectBrass`)
        let side_sign = if right_handed { -1.0 } else { 1.0 };
        let shell_origin = if perspective == CameraPerspective::FirstPerson {
            cam_pos + cam_forward * 20.0 + cam_right * (if right_handed { 10.0 } else { -10.0 })
                - cam_up * 8.0
        } else {
            eye_pos - Vec3::Y * 10.0 + cam_forward * 20.0 + cam_right * 4.0
        };
        let forward_impulse = 45.0 + (hash_mix_unit(hash_base ^ 0x1111) * 75.0);
        let lateral_impulse = (50.0 + hash_mix_unit(hash_base ^ 0x2222) * 35.0) * side_sign;
        let up_impulse = 85.0 + (hash_mix_unit(hash_base ^ 0x3333) * 60.0);
        let shell_vel =
            cam_forward * forward_impulse + cam_right * lateral_impulse + cam_up * up_impulse;

        let shell_mdl_path = shell_model_for_weapon(weapon_id);
        if let Some(shell_data) = model_store.get_or_load(
            shell_mdl_path,
            &audio.search_paths,
            &mut vfx.images,
            &mut vfx.materials,
        ) {
            let shell_parent = commands
                .spawn((
                    BrassCasingProjectile {
                        velocity: shell_vel,
                        lifetime: 0.0,
                        max_lifetime: 1.8,
                        bounce_count: 0,
                    },
                    Transform::from_translation(shell_origin).with_rotation(Quat::from_rotation_y(
                        cam_t.rotation().to_euler(EulerRot::YXZ).0,
                    )),
                    Visibility::Inherited,
                ))
                .id();
            model_store.spawn_static_model_submesh_children(
                commands,
                shell_parent,
                &shell_data,
                shell_mdl_path,
                false,
                None,
                &mut vfx.meshes,
            );
        } else {
            let (shell_mesh, shell_mat) =
                sprite_store.get_or_create_brass_mesh_and_mat(&mut vfx.meshes, &mut vfx.materials);
            commands.spawn((
                BrassCasingProjectile {
                    velocity: shell_vel,
                    lifetime: 0.0,
                    max_lifetime: 1.8,
                    bounce_count: 0,
                },
                Mesh3d(shell_mesh),
                MeshMaterial3d(shell_mat),
                Transform::from_translation(shell_origin).with_rotation(Quat::from_rotation_z(1.2)),
            ));
        }
    }

    let u1 = hash_mix_unit(hash_base ^ 0xAAAA_5555);
    let u2 = hash_mix_unit(hash_base ^ 0x5555_AAAA);
    let u3 = hash_mix_unit(hash_base ^ 0xF0F0_0F0F);
    let u4 = hash_mix_unit(hash_base ^ 0x0F0F_F0F0);
    let rx = (u1 - 0.5) + (u2 - 0.5);
    let ry = (u3 - 0.5) + (u4 - 0.5);
    let (punch_pitch, punch_yaw) = (
        recoil.punch_pitch.to_radians() * 2.0,
        recoil.punch_yaw.to_radians() * 2.0,
    );
    let shot_pitch = player_pitch + punch_pitch;
    let shot_yaw = player_yaw + punch_yaw;
    let shot_rot = Quat::from_rotation_y(shot_yaw) * Quat::from_rotation_x(shot_pitch);
    let shot_forward = shot_rot * (-Vec3::Z);
    let shot_right = shot_rot * Vec3::X;
    let shot_up = shot_rot * Vec3::Y;
    let bullet_dir =
        (shot_forward + shot_right * (rx * spread) + shot_up * (ry * spread)).normalize();

    // FireBullets3 wallbang & hitscan penetration loop with range_modifier + moving brush decal attachment
    let mut cur_src = eye_pos;
    let mut remaining_reach = BULLET_REACH;
    let mut cur_damage = weapon_id.effective_damage(silenced, burst_mode, burst_shot_index);
    let range_mod = weapon_id.range_modifier(silenced, burst_mode && burst_shot_index > 0);
    let mut penetrations_left = def.penetration;

    while penetrations_left > 0 || cur_src == eye_pos {
        let mut hit_wall_dist = remaining_reach;
        let mut hit_wall_normal = -bullet_dir;
        let mut hit_brush_entity = None;
        let mut hit_is_sky = false;
        if collision.is_loaded() {
            use goldsrc_engine_physics::WorldTrace;
            let gs_start = [cur_src.x, -cur_src.z, cur_src.y];
            let ray_end = cur_src + bullet_dir * remaining_reach;
            let gs_end = [ray_end.x, -ray_end.z, ray_end.y];
            let tr = collision.trace_player_hull(gs_start, gs_end, 0);
            if tr.fraction < 1.0 {
                hit_is_sky = collision.is_sky_hit(gs_start, &tr);
                hit_wall_dist = tr.fraction * remaining_reach;
                hit_wall_normal =
                    Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
                hit_brush_entity = (tr.hit_entity > 0).then_some(tr.hit_entity);
            }
        }

        // Resolve BSP brush entity_id -> "*N" submodel name + parent Transform for decals on moving doors/glass
        let hit_brush = collision.model.as_ref().and_then(|col_model| {
            let eid = hit_brush_entity?;
            col_model.brush_entities.iter().find(|b| b.entity_id == eid)
        });
        let hit_submodel_str = hit_brush.map(|b| format!("*{}", b.model_index));
        let attach_to = hit_submodel_str.as_ref().and_then(|model_str| {
            queries
                .submodels
                .iter()
                .find(|(_, sm, _)| sm.model == *model_str)
                .map(|(e, _, gt)| (e, gt.translation(), gt.rotation()))
        });

        let mut hit_breakable: Option<(Entity, f32, BreakableMaterial, u32, u32)> = None;
        if let Some(ref model_str) = hit_submodel_str {
            for (b_ent, b) in &queries.breakable {
                if !b.is_broken && b.model == *model_str {
                    hit_breakable = Some((
                        b_ent,
                        hit_wall_dist,
                        b.material,
                        b.explodemagnitude,
                        b.rendermode,
                    ));
                    break;
                }
            }
        }

        if hit_breakable.is_none() {
            for (b_ent, b) in &queries.breakable {
                if b.is_broken {
                    continue;
                }
                if let Some(t) =
                    ray_intersects_aabb(cur_src, bullet_dir, hit_wall_dist + 4.0, b.bmin, b.bmax)
                    && hit_breakable.as_ref().is_none_or(|(_, d, _, _, _)| t < *d)
                {
                    hit_breakable = Some((b_ent, t, b.material, b.explodemagnitude, b.rendermode));
                }
            }
        }

        for (_ent, ent_t, bounds, studio_ent) in &queries.props {
            let ep = ent_t.translation();
            let bmin = ep + bounds.mins;
            let bmax = ep + bounds.maxs;
            if let Some(t) = ray_intersects_aabb(cur_src, bullet_dir, remaining_reach, bmin, bmax)
                && !studio_ent.targetname.is_empty()
            {
                for (b_ent, b) in &queries.breakable {
                    if !b.is_broken
                        && ((b.bmin + b.bmax) * 0.5).distance(ep) < 64.0
                        && hit_breakable.as_ref().is_none_or(|(_, d, _, _, _)| t < *d)
                    {
                        hit_breakable =
                            Some((b_ent, t, b.material, b.explodemagnitude, b.rendermode));
                        break;
                    }
                }
            }
        }

        let mut hit_hostage: Option<(Entity, f32)> = None;
        for (h_ent, _, _, bounds, _, ht) in &queries.hostage {
            let ep = ht.translation();
            let bmin = ep + bounds.mins;
            let bmax = ep + bounds.maxs;
            if let Some(t) = ray_intersects_aabb(cur_src, bullet_dir, remaining_reach, bmin, bmax)
                && hit_hostage.as_ref().is_none_or(|(_, d)| t < *d)
            {
                hit_hostage = Some((h_ent, t));
            }
        }

        if let Some((b_ent, b_t, mat, exp_mag, b_rendermode)) = hit_breakable
            && hit_hostage.as_ref().is_none_or(|(_, h_t)| b_t < *h_t)
        {
            let hit_pos = cur_src + bullet_dir * b_t;
            let impact_norm = if hit_wall_normal.length_squared() > 0.1 {
                hit_wall_normal
            } else {
                -bullet_dir
            };
            let dist_damage = cur_damage * range_mod.powf((b_t / 500.0).max(0.0));
            if let Ok((_, mut breakable)) = queries.breakable.get_mut(b_ent) {
                breakable.health -= dist_damage;
                let was_broken = breakable.health <= 0.0 && !breakable.is_broken;
                if was_broken {
                    breakable.is_broken = true;
                    let center = (breakable.bmin + breakable.bmax) * 0.5;
                    events.break_ent.send(BreakEntityEvent {
                        origin: center,
                        material: mat,
                        model: breakable.model.clone(),
                        explodemagnitude: exp_mag,
                    });
                    events.fire.send(FireTargetEvent {
                        target: breakable.target.clone(),
                    });
                } else {
                    let b_model_idx = breakable
                        .model
                        .strip_prefix('*')
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or_else(|| hit_brush.map_or(0, |b| b.model_index));
                    let border_targets = collect_border_decal_targets(
                        hit_pos,
                        8.0,
                        b_model_idx,
                        &queries.submodels,
                        collision,
                    );
                    emit_surface_impact_fx(
                        commands,
                        time,
                        hit_pos,
                        impact_norm,
                        Some(mat),
                        b_rendermode,
                        attach_to,
                        b_model_idx,
                        &border_targets,
                        sprite_store,
                        audio,
                        vfx,
                        collision,
                        &queries.decals,
                    );
                }
                if penetrations_left > 0 && remaining_reach > b_t + 16.0 {
                    penetrations_left -= 1;
                    cur_damage = dist_damage * if was_broken { 0.85 } else { 0.5 };
                    cur_src += bullet_dir * (b_t + 16.0);
                    remaining_reach -= b_t + 16.0;
                    continue;
                }
            }
            break;
        } else if let Some((h_ent, h_t)) = hit_hostage
            && h_t <= hit_wall_dist + 4.0
        {
            let dist_damage = cur_damage * range_mod.powf((h_t / 500.0).max(0.0));
            if let Ok((_, mut hostage, mut h_anim, mut bounds, mut studio_ent, ht)) =
                queries.hostage.get_mut(h_ent)
            {
                let was_dead = hostage.is_dead;
                hostage.health -= dist_damage;
                let hit_pos = cur_src + bullet_dir * h_t;
                let flesh_snd = if ((time.elapsed_secs() * 100.0) as usize).is_multiple_of(2) {
                    "weapons/bullet_hit1.wav"
                } else {
                    "weapons/bullet_hit2.wav"
                };
                if let Some(h) = audio.audio_bank.get_or_load_sound(
                    flesh_snd,
                    &audio.search_paths.dirs,
                    &mut audio.audio_sources,
                ) {
                    commands.spawn((
                        AudioPlayer::new(h),
                        PlaybackSettings::DESPAWN.with_spatial(true),
                        Transform::from_translation(hit_pos),
                    ));
                }
                spawn_blood_sprite(
                    commands,
                    hit_pos,
                    sprite_store,
                    &audio.search_paths,
                    &mut vfx.images,
                    &mut vfx.materials,
                    &mut vfx.meshes,
                );

                if hostage.health > 0.0 {
                    if !was_dead && let Some(ref mut pc) = player_ctrl {
                        pc.apply_hostage_penalty(dist_damage, false);
                    }
                    h_anim.set_sequence(7, 30.0, false);
                    let pain_idx = ((time.elapsed_secs() * 100.0) as usize % 6) + 1;
                    let snd = format!("hostage/hpain/hpain{pain_idx}.wav");
                    if let Some(h) = audio.audio_bank.get_or_load_sound(
                        &snd,
                        &audio.search_paths.dirs,
                        &mut audio.audio_sources,
                    ) {
                        commands.spawn((
                            AudioPlayer::new(h),
                            PlaybackSettings::DESPAWN.with_spatial(true),
                            Transform::from_translation(ht.translation()),
                        ));
                    }
                } else if !was_dead {
                    hostage.is_dead = true;
                    if let Some(ref mut pc) = player_ctrl {
                        pc.apply_hostage_penalty(dist_damage, true);
                    }
                    h_anim.set_sequence(31, 24.0, false);
                    studio_ent.is_solid = false;
                    bounds.mins = Vec3::ZERO;
                    bounds.maxs = Vec3::ZERO;
                    if let Some(h) = audio.audio_bank.get_or_load_sound(
                        "radio/hosdown.wav",
                        &audio.search_paths.dirs,
                        &mut audio.audio_sources,
                    ) {
                        commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
                    }
                }

                if penetrations_left > 0 && remaining_reach > h_t + 24.0 {
                    penetrations_left -= 1;
                    cur_damage = dist_damage * 0.65;
                    cur_src += bullet_dir * (h_t + 24.0);
                    remaining_reach -= h_t + 24.0;
                    continue;
                }
            }
            break;
        } else if hit_wall_dist < remaining_reach {
            if hit_is_sky {
                // GoldSrc / CS 1.6 parity: Bullets hitting the skybox vanish silently without decals or ricochets
                break;
            }
            let hit_pos = cur_src + bullet_dir * hit_wall_dist;
            let hit_rendermode = hit_brush.map_or(0, |b| b.rendermode);
            let hit_mat = if hit_rendermode != 0 {
                Some(BreakableMaterial::UnbreakableGlass)
            } else {
                None
            };
            let hit_model_idx = hit_brush.map_or(0, |b| b.model_index);
            let border_targets = collect_border_decal_targets(
                hit_pos,
                8.0,
                hit_model_idx,
                &queries.submodels,
                collision,
            );
            emit_surface_impact_fx(
                commands,
                time,
                hit_pos,
                hit_wall_normal,
                hit_mat,
                hit_rendermode,
                attach_to,
                hit_model_idx,
                &border_targets,
                sprite_store,
                audio,
                vfx,
                collision,
                &queries.decals,
            );

            if penetrations_left > 0
                && def.penetration_power > 0.0
                && remaining_reach > hit_wall_dist + def.penetration_power
            {
                penetrations_left -= 1;
                cur_damage = cur_damage * range_mod.powf((hit_wall_dist / 500.0).max(0.0)) * 0.5;
                let pen_step = def.penetration_power;
                cur_src = hit_pos + bullet_dir * pen_step;
                remaining_reach -= hit_wall_dist + pen_step;
                continue;
            }
        }
        break;
    }
}
