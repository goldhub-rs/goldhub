use bevy::prelude::*;

use crate::audio::GameSearchPaths;

use super::parser::{GlowMaterial, SpriteStore};
use super::particles::{
    AnimatedSprite, BillboardSprite, DelayedSmokeEffect, EnvGlowSprite, FlickerParticle,
    OwnedParticleMaterial, OwnedParticleMaterials, RisingSmokeSprite, SmokeBillboardParticle,
    SparkShowerParticle, SparkStreakParticle, StickyViewModelSprite, WallPuffParticle,
};

/// Updates animated billboard sprites and orients world billboards toward the player's camera.
pub fn update_animated_sprites_system(
    mut commands: Commands,
    time: Res<Time>,
    camera_query: Query<&GlobalTransform, (With<Camera3d>, With<crate::player::PlayerController>)>,
    mut query: Query<(
        Entity,
        &mut AnimatedSprite,
        &mut Transform,
        &mut MeshMaterial3d<StandardMaterial>,
        Option<&StickyViewModelSprite>,
    )>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    let cam_forward = camera_query
        .get_single()
        .ok()
        .map(|cam_t| cam_t.forward().as_vec3());

    for (entity, mut sprite, mut transform, mut mat, sticky) in &mut query {
        // World billboards face camera; viewmodel-attached muzzle flashes stay aligned with the barrel
        if sticky.is_none()
            && let Some(fwd) = cam_forward
        {
            transform.rotation = Quat::from_rotation_arc(Vec3::Z, -fwd);
        }

        sprite.timer += dt;
        if sprite.timer >= sprite.frame_duration {
            sprite.timer -= sprite.frame_duration;
            sprite.current_frame += 1;

            if sprite.current_frame >= sprite.materials.len() {
                if sprite.is_looping {
                    sprite.current_frame = 0;
                } else {
                    commands.entity(entity).despawn_recursive();
                    continue;
                }
            }

            if let Some(next_mat) = sprite.materials.get(sprite.current_frame) {
                mat.0 = next_mat.clone();
            }
        }
    }
}

/// Integrates flying spark streaks with gravity and shrinks them cleanly before despawn.
pub fn update_spark_streaks_system(
    mut commands: Commands,
    time: Res<Time>,
    mut query: Query<(Entity, &mut SparkStreakParticle, &mut Transform)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (entity, mut spark, mut transform) in &mut query {
        spark.lifetime += dt;
        if spark.lifetime >= spark.max_lifetime {
            commands.entity(entity).despawn();
            continue;
        }
        spark.velocity.y -= 800.0 * dt;
        transform.translation += spark.velocity * dt;
        if spark.velocity.length_squared() > 1e-2 {
            transform.rotation = Quat::from_rotation_arc(Vec3::Y, spark.velocity.normalize());
        }
        let fade = (1.0 - spark.lifetime / spark.max_lifetime).clamp(0.0, 1.0);
        transform.scale = Vec3::splat(fade);
    }
}

/// Integrates drifting/expanding smoke clouds and nozzle wisps, facing camera with gentle world wall damping.
pub fn update_smoke_particles_system(
    mut commands: Commands,
    time: Res<Time>,
    collision_res: Option<Res<crate::player::LevelCollisionResource>>,
    camera_query: Query<&GlobalTransform, (With<Camera3d>, With<crate::player::PlayerController>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut query: Query<(
        Entity,
        &mut SmokeBillboardParticle,
        &mut Transform,
        &MeshMaterial3d<StandardMaterial>,
        Option<&OwnedParticleMaterial>,
        Option<&OwnedParticleMaterials>,
    )>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    let cam_forward = camera_query
        .get_single()
        .map_or(Vec3::NEG_Z, |c| c.forward().as_vec3());
    let facing = Quat::from_rotation_arc(Vec3::Z, -cam_forward);

    for (entity, mut p, mut tf, mat_h, owned_mat, owned_mats) in &mut query {
        p.lifetime += dt;
        if p.lifetime >= p.max_lifetime {
            if let Some(owned) = owned_mat {
                materials.remove(&owned.0);
            }
            if let Some(owned_list) = owned_mats {
                for h in &owned_list.0 {
                    materials.remove(h);
                }
            }
            commands.entity(entity).despawn_recursive();
            continue;
        }

        tf.rotation = facing;
        let next_pos = tf.translation + p.velocity * dt;
        if let Some(col_res) = collision_res.as_ref()
            && col_res.is_loaded()
            && p.velocity.length_squared() > 1.0
        {
            use goldsrc_engine_physics::WorldTrace;
            let tr = col_res.trace_player_hull(
                [tf.translation.x, -tf.translation.z, tf.translation.y],
                [next_pos.x, -next_pos.z, next_pos.y],
                0,
            );
            if tr.fraction < 1.0 {
                let n = Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
                tf.translation =
                    tf.translation + (next_pos - tf.translation) * tr.fraction + n * 2.0;
                let vn = p.velocity.dot(n);
                if vn < 0.0 {
                    p.velocity = (p.velocity - n * (1.2 * vn)) * 0.4;
                }
            } else {
                tf.translation = next_pos;
            }
        } else {
            tf.translation = next_pos;
        }

        if p.grow_duration > 0.0 {
            p.velocity *= (1.0 - 0.18 * dt).max(0.0);
            let grow_t = (p.lifetime / p.grow_duration.max(0.1)).clamp(0.0, 1.0);
            let smooth_grow = 1.0 - (1.0 - grow_t) * (1.0 - grow_t);
            let s = p.start_scale + (p.end_scale - p.start_scale) * smooth_grow;
            tf.scale = Vec3::splat(s);
        } else {
            tf.scale = Vec3::splat(p.start_scale);
        }

        let alpha = if p.lifetime <= p.hold_fade_at {
            p.base_alpha
        } else {
            let fade_span = (p.max_lifetime - p.hold_fade_at).max(0.1);
            let fade_frac = 1.0 - ((p.lifetime - p.hold_fade_at) / fade_span).clamp(0.0, 1.0);
            p.base_alpha * fade_frac
        };
        let target_color = Color::srgba(p.base_rgb[0], p.base_rgb[1], p.base_rgb[2], alpha);
        if let Some(owned_list) = owned_mats {
            for h in &owned_list.0 {
                if let Some(mat) = materials.get_mut(h) {
                    mat.base_color = target_color;
                }
            }
        } else if let Some(mat) = materials.get_mut(&mat_h.0) {
            mat.base_color = target_color;
        }
    }
}

/// Updates `SparkShowerParticle` emitters, bouncing along surfaces and emitting 8 golden sparks every 0.1s.
#[allow(clippy::too_many_arguments)]
pub fn update_spark_showers_system(
    mut commands: Commands,
    time: Res<Time>,
    collision_res: Option<Res<crate::player::LevelCollisionResource>>,
    mut sprite_store: ResMut<SpriteStore>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut query: Query<(Entity, &mut SparkShowerParticle)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (entity, mut shower) in &mut query {
        shower.lifetime += dt;
        if shower.lifetime >= shower.max_lifetime {
            commands.entity(entity).despawn();
            continue;
        }
        shower.velocity.y -= 400.0 * dt; // CS 1.6 `CShower`: pev->gravity = 0.5 (400 u/s^2)
        let next_pos = shower.pos + shower.velocity * dt;
        if let Some(col_res) = collision_res.as_ref()
            && col_res.is_loaded()
        {
            use goldsrc_engine_physics::WorldTrace;
            let tr = col_res.trace_player_hull(
                [shower.pos.x, -shower.pos.z, shower.pos.y],
                [next_pos.x, -next_pos.z, next_pos.y],
                0,
            );
            if tr.fraction < 1.0 {
                let n = Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
                shower.pos = shower.pos + (next_pos - shower.pos) * tr.fraction + n * 1.5;
                let vn = shower.velocity.dot(n);
                if vn < 0.0 {
                    shower.velocity -= n * (1.1 * vn);
                }
            } else {
                shower.pos = next_pos;
            }
        } else {
            shower.pos = next_pos;
        }

        shower.emit_timer -= dt;
        if shower.emit_timer <= 0.0 {
            shower.emit_timer = 0.1;
            let streak_mesh = sprite_store.get_or_create_spark_streak_mesh(&mut meshes);
            let mat = if let Some(ref h) = sprite_store.spark_mat_amber {
                h.clone()
            } else {
                let h = materials.add(StandardMaterial {
                    base_color: Color::srgba(1.0, 0.85, 0.35, 0.75),
                    emissive: LinearRgba::rgb(3.5, 2.2, 0.6),
                    alpha_mode: AlphaMode::Add,
                    unlit: true,
                    cull_mode: None,
                    ..default()
                });
                sprite_store.spark_mat_amber = Some(h.clone());
                h
            };
            let mut seed = shower.pos.x.to_bits() ^ shower.lifetime.to_bits().rotate_left(7);
            for _ in 0..8 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let rx = (((seed & 0xFF) as f32) / 128.0) - 1.0;
                let ry = ((((seed >> 8) & 0xFF) as f32) / 128.0) - 0.5;
                let rz = ((((seed >> 16) & 0xFF) as f32) / 128.0) - 1.0;
                let vel = Vec3::new(rx * 200.0, ry * 200.0 + 60.0, rz * 200.0);
                let rot = if vel.length_squared() > 1e-2 {
                    Quat::from_rotation_arc(Vec3::Y, vel.normalize())
                } else {
                    Quat::IDENTITY
                };
                commands.spawn((
                    Mesh3d(streak_mesh.clone()),
                    MeshMaterial3d(mat.clone()),
                    Transform::from_translation(shower.pos).with_rotation(rot),
                    SparkStreakParticle {
                        velocity: vel,
                        lifetime: 0.0,
                        max_lifetime: 0.35,
                    },
                ));
            }
        }
    }
}

/// Spawns scheduled `steam1.spr` post-explosion smoke clouds when their delay expires (`R_Sprite_Smoke` +30 u/s rise).
#[allow(clippy::too_many_arguments)]
pub fn update_delayed_smokes_system(
    mut commands: Commands,
    time: Res<Time>,
    mut sprite_store: ResMut<SpriteStore>,
    search_paths: Res<GameSearchPaths>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut query: Query<(Entity, &mut DelayedSmokeEffect)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (entity, mut eff) in &mut query {
        eff.delay -= dt;
        if eff.delay <= 0.0 {
            if let Some(spr) = sprite_store.get_or_load_sprite(
                eff.sprite_path,
                &search_paths,
                &mut images,
                &mut materials,
            ) && let Some(first_mat) = spr.materials.first().cloned()
            {
                let quad = sprite_store.get_or_create_unit_quad(&mut meshes);
                let w = (spr.width.max(1) as f32) * eff.size;
                let h = (spr.height.max(1) as f32) * eff.size;
                commands.spawn((
                    Mesh3d(quad),
                    MeshMaterial3d(first_mat),
                    Transform::from_translation(eff.origin + Vec3::Y * 20.0)
                        .with_scale(Vec3::new(w, h, 1.0)),
                    bevy::render::view::NoFrustumCulling,
                    RisingSmokeSprite { speed: 30.0 },
                    AnimatedSprite {
                        materials: spr.materials,
                        current_frame: 0,
                        timer: 0.0,
                        frame_duration: 1.0 / eff.fps.max(1.0),
                        is_looping: false,
                    },
                ));
            }
            commands.entity(entity).despawn();
        }
    }
}

/// Orients non-animated billboard quad sprites (like embers/flicker particles) toward the player's camera.
pub fn update_billboard_sprites_system(
    camera_query: Query<&GlobalTransform, (With<Camera3d>, With<crate::player::PlayerController>)>,
    mut query: Query<&mut Transform, (With<BillboardSprite>, Without<AnimatedSprite>)>,
) {
    let Ok(cam_t) = camera_query.get_single() else {
        return;
    };
    let cam_forward = cam_t.forward().as_vec3();
    let facing = Quat::from_rotation_arc(Vec3::Z, -cam_forward);
    for mut transform in &mut query {
        transform.rotation = facing;
    }
}

pub fn update_rising_smoke_sprites_system(
    time: Res<Time>,
    mut query: Query<(&mut Transform, &RisingSmokeSprite)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (mut tf, rising) in &mut query {
        tf.translation.y += rising.speed * dt;
    }
}

pub fn update_flicker_particles_system(
    mut commands: Commands,
    time: Res<Time>,
    collision_res: Option<Res<crate::player::LevelCollisionResource>>,
    mut query: Query<(Entity, &mut FlickerParticle, &mut Transform)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (entity, mut p, mut tf) in &mut query {
        p.lifetime += dt;
        if p.lifetime >= p.max_lifetime {
            commands.entity(entity).despawn();
            continue;
        }
        // GoldSrc cl_efx.c:2159: grav * 5.0f where grav = frametime * 800.0 * 0.05 = 40.0 u/s^2 -> 200.0 u/s^2 downward acceleration
        p.velocity.y -= 200.0 * dt;
        p.velocity.x *= (1.0 - 0.35 * dt).max(0.0);
        p.velocity.z *= (1.0 - 0.35 * dt).max(0.0);

        let old_pos = tf.translation;
        let new_pos = old_pos + p.velocity * dt;
        if let Some(col_res) = collision_res.as_ref()
            && col_res.is_loaded()
        {
            use goldsrc_engine_physics::WorldTrace;
            let tr = col_res.trace_player_hull(
                [old_pos.x, -old_pos.z, old_pos.y],
                [new_pos.x, -new_pos.z, new_pos.y],
                0,
            );
            if tr.fraction < 1.0 {
                // GoldSrc pt_blob2: gently bounce/settle on floor rather than instantly vanishing
                p.velocity.y = (-p.velocity.y * 0.25).max(0.0);
                p.velocity.x *= 0.6;
                p.velocity.z *= 0.6;
                tf.translation.y = old_pos.y + p.velocity.y * dt;
                continue;
            }
        }
        tf.translation = new_pos;
    }
}

pub fn update_wall_puff_particles_system(
    time: Res<Time>,
    mut query: Query<(&mut Transform, &mut WallPuffParticle)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (mut tf, mut p) in &mut query {
        p.frame_counter += dt * 30.0;
        let scale = 10.0 + (p.frame_counter * 1.6).min(18.0);
        tf.scale = Vec3::splat(scale);
        if p.frame_counter > 7.0 {
            p.velocity.x *= 0.97;
            p.velocity.z *= 0.97;
            p.velocity.y = (p.velocity.y * 0.97 + 0.7).min(70.0);
        }
        if p.frame_counter > 6.0 {
            p.x_wind_magnitude = (p.x_wind_magnitude + 0.075).min(5.0);
            p.y_wind_magnitude = (p.y_wind_magnitude + 0.075).min(5.0);
            let x_dir = if p.x_wind_direction { 1.0 } else { -1.0 };
            let z_dir = if p.y_wind_direction { 1.0 } else { -1.0 };
            p.velocity.x += p.x_wind_magnitude * x_dir * dt * 30.0;
            p.velocity.z += p.y_wind_magnitude * z_dir * dt * 30.0;
            if p.y_wind_magnitude > 3.0 && ((p.frame_counter * 10.0) as usize).is_multiple_of(11) {
                p.y_wind_direction = !p.y_wind_direction;
                p.y_wind_magnitude = 0.0;
            }
            if p.x_wind_magnitude > 3.0 && ((p.frame_counter * 10.0) as usize).is_multiple_of(7) {
                p.x_wind_direction = !p.x_wind_direction;
                p.x_wind_magnitude = 0.0;
            }
        }
        tf.translation += p.velocity * dt;
    }
}

/// Orients `kRenderGlow` halos (`env_glow`) toward camera, runs `EV_VisTraceLine` occlusion checks,
/// and applies `R_SpriteGlowBlend` distance scaling unless `kRenderFxNoDissipation` (14) is set.
#[allow(clippy::type_complexity)]
pub fn update_env_glows_system(
    camera_query: Query<&GlobalTransform, (With<Camera3d>, With<crate::player::PlayerController>)>,
    collision_res: Option<Res<crate::player::LevelCollisionResource>>,
    mut glow_materials: ResMut<Assets<GlowMaterial>>,
    mut query: Query<(
        &EnvGlowSprite,
        &mut Transform,
        &mut Visibility,
        &MeshMaterial3d<GlowMaterial>,
    )>,
) {
    let Ok(cam_t) = camera_query.get_single() else {
        return;
    };
    let cam_pos = cam_t.translation();
    let cam_forward = cam_t.forward().as_vec3();
    let facing = Quat::from_rotation_arc(Vec3::Z, -cam_forward);
    let col_loaded = collision_res.as_ref().is_some_and(|r| r.is_loaded());

    for (glow, mut tf, mut vis, mat_h) in &mut query {
        tf.rotation = facing;
        let dist = glow.origin.distance(cam_pos);

        if col_loaded && let Some(col_res) = collision_res.as_ref() {
            use goldsrc_engine_physics::WorldTrace;
            let tr = col_res.trace_player_hull(
                [cam_pos.x, -cam_pos.z, cam_pos.y],
                [glow.origin.x, -glow.origin.z, glow.origin.y],
                0,
            );
            if (1.0 - tr.fraction) * dist > 8.0 {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
                continue;
            }
        }

        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }

        let (brightness, world_size) = if glow.renderfx == 14 {
            (1.0, glow.base_size)
        } else {
            let b = (19_000.0 / (dist * dist).max(1.0)).clamp(0.05, 1.0);
            let s = glow.base_size * (dist * (1.0 / 200.0)).max(0.25);
            (b, s)
        };
        tf.scale = Vec3::splat(world_size);

        if let Some(mat) = glow_materials.get_mut(&mat_h.0) {
            let a = glow.base_alpha * brightness;
            let r = glow.base_rgb[0] * brightness;
            let g = glow.base_rgb[1] * brightness;
            let b = glow.base_rgb[2] * brightness;
            mat.base.base_color = Color::srgba(r, g, b, a);
            mat.base.emissive = LinearRgba::new(r, g, b, 1.0);
        }
    }
}
