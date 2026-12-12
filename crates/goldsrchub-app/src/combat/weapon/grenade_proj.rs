use super::c4_grenade::apply_explosion_radius_damage;
use super::viewmodel_fx::{
    is_point_in_water, spawn_spatial_grenade_sound, trace_grenade_blast_surface,
};
use super::{
    CombatAudio, CombatEvents, CombatVfxAssets, GrenadeProjectile, SmokingCanister, WeaponId,
};
use crate::entity::{BreakEntityEvent, BreakableEntity, BreakableMaterial, FireTargetEvent};
use crate::player::{CachedWorldCollision, PlayerController};
use crate::sprite::{
    SpriteStore, spawn_delayed_smoke, spawn_explosion_sprite, spawn_flicker_particles,
    spawn_scorch_decal_clipped, spawn_smoke_cloud, spawn_spark_shower, spawn_underwater_bubbles,
};
use crate::studio::animation::StudioAnimatedModel;
use crate::studio::world_entity::HostageEntity;
use bevy::prelude::*;

/// Ticks grenade flight physics, horizontal `.mdl` tumble/roll, bouncing, Smoke `on_ground`, `RadiusFlash`, and `RadiusDamage`.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update_grenade_projectiles_system(
    mut commands: Commands,
    time: Res<Time>,
    collision_res: Res<CachedWorldCollision>,
    mut audio: CombatAudio,
    mut sprite_store: ResMut<SpriteStore>,
    mut vfx: CombatVfxAssets,
    mut breakable_query: Query<(Entity, &mut BreakableEntity)>,
    mut hostage_query: Query<(
        Entity,
        &mut HostageEntity,
        &mut StudioAnimatedModel,
        &GlobalTransform,
    )>,
    mut player_query: Query<&mut PlayerController>,
    mut events: CombatEvents,
    mut query: Query<
        (
            Entity,
            &mut GrenadeProjectile,
            &mut Transform,
            Option<&mut StudioAnimatedModel>,
        ),
        Without<HostageEntity>,
    >,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (entity, mut grenade, mut transform, mut anim_opt) in &mut query {
        grenade.fuse_timer -= dt;

        // Detonation condition
        if grenade.fuse_timer <= 0.0 {
            let det_pos = transform.translation;
            let col_ref = &*collision_res;
            let in_water = is_point_in_water(col_ref, det_pos);

            match grenade.weapon_id {
                WeaponId::SmokeGrenade => {
                    // CS 1.6 `SG_TumbleThink`: smoke grenade never detonates mid-air or on skybox; wait until grounded on solid world
                    let grounded = if grenade.on_ground {
                        true
                    } else if col_ref.is_loaded() {
                        use goldsrc_engine_physics::WorldTrace;
                        let start = [det_pos.x, -det_pos.z, det_pos.y + 1.0];
                        let tr = col_ref.trace_player_hull(
                            start,
                            [det_pos.x, -det_pos.z, det_pos.y - 4.0],
                            0,
                        );
                        tr.fraction < 1.0 && tr.normal[2] > 0.7 && !col_ref.is_sky_hit(start, &tr)
                    } else {
                        false
                    };
                    if grounded {
                        spawn_spatial_grenade_sound(
                            &mut commands,
                            &mut audio,
                            "weapons/sg_explode.wav",
                            det_pos,
                            0.9,
                        );
                        if in_water {
                            spawn_underwater_bubbles(
                                &mut commands,
                                det_pos,
                                100,
                                &mut sprite_store,
                                &audio.search_paths,
                                &mut vfx.images,
                                &mut vfx.materials,
                                &mut vfx.meshes,
                            );
                        } else {
                            spawn_smoke_cloud(
                                &mut commands,
                                det_pos,
                                &mut sprite_store,
                                &audio.search_paths,
                                &mut vfx.images,
                                &mut vfx.materials,
                                &mut vfx.meshes,
                            );
                        }

                        // `SG_Detonate` canister hop impulse (`vx/vz in -175..175, vy in 250..350`)
                        let mut s = det_pos.x.to_bits()
                            ^ det_pos.z.to_bits().rotate_left(9)
                            ^ time.elapsed_secs().to_bits().rotate_left(17);
                        let mut rand_range = |lo: f32, hi: f32| -> f32 {
                            s ^= s << 13;
                            s ^= s >> 17;
                            s ^= s << 5;
                            let t = ((s & 0xFFFF) as f32) / 65536.0;
                            lo + t * (hi - lo)
                        };
                        let hop_vel = Vec3::new(
                            rand_range(-175.0, 175.0),
                            rand_range(250.0, 350.0),
                            rand_range(-175.0, 175.0),
                        );
                        if let Some(ref mut anim) = anim_opt {
                            anim.set_sequence(0, 0.0, false);
                        }
                        let yaw_only = transform.rotation.to_euler(EulerRot::YXZ).0;
                        transform.rotation = Quat::from_rotation_y(yaw_only);

                        commands
                            .entity(entity)
                            .remove::<GrenadeProjectile>()
                            .insert(SmokingCanister {
                                velocity: hop_vel,
                                puffs_left: if in_water { 0 } else { 21 },
                                emit_timer: 0.1,
                                bounce_count: 0,
                            });
                        continue;
                    }
                    grenade.fuse_timer = 0.02;
                }
                WeaponId::Flashbang => {
                    let seed = det_pos.x.to_bits()
                        ^ det_pos.z.to_bits().rotate_left(7)
                        ^ time.elapsed_secs().to_bits();
                    let flash_snd = if seed.is_multiple_of(2) {
                        "weapons/flashbang-1.wav"
                    } else {
                        "weapons/flashbang-2.wav"
                    };
                    spawn_spatial_grenade_sound(
                        &mut commands,
                        &mut audio,
                        flash_snd,
                        det_pos,
                        0.55,
                    );

                    let (blast_origin, hit_normal, scorch_pos_opt) =
                        trace_grenade_blast_surface(col_ref, det_pos, 35.0);
                    if let Some(hit_pos) = scorch_pos_opt {
                        spawn_scorch_decal_clipped(
                            &mut commands,
                            hit_pos,
                            hit_normal,
                            vfx.decal_faces.as_deref(),
                            &mut sprite_store,
                            &audio.search_paths,
                            &mut vfx.images,
                            &mut vfx.materials,
                            &mut vfx.meshes,
                        );
                    }
                    if in_water {
                        spawn_underwater_bubbles(
                            &mut commands,
                            blast_origin,
                            100,
                            &mut sprite_store,
                            &audio.search_paths,
                            &mut vfx.images,
                            &mut vfx.materials,
                            &mut vfx.meshes,
                        );
                    } else {
                        spawn_spark_shower(&mut commands, blast_origin, hit_normal, seed);
                        spawn_delayed_smoke(
                            &mut commands,
                            blast_origin,
                            0.30,
                            2.5,
                            6.0,
                            "sprites/steam1.spr",
                        );
                    }

                    // CS 1.6 `RadiusFlash` (`radius = 1500.0`, double BSP LOS trace, view-dot falloff)
                    for mut player in &mut player_query {
                        let ori = player.sim.current.origin;
                        let eye_pos =
                            Vec3::new(ori[0], ori[2] + player.sim.current.view_height, -ori[1]);
                        let dist = eye_pos.distance(det_pos);
                        if dist <= 1500.0 {
                            let src = det_pos + Vec3::Y * 1.0;
                            let clear_los = !col_ref.is_loaded() || {
                                use goldsrc_engine_physics::WorldTrace;
                                let tr1 = col_ref.trace_player_hull(
                                    [src.x, -src.z, src.y],
                                    [eye_pos.x, -eye_pos.z, eye_pos.y],
                                    0,
                                );
                                if tr1.fraction < 0.99 {
                                    false
                                } else {
                                    let tr2 = col_ref.trace_player_hull(
                                        [eye_pos.x, -eye_pos.z, eye_pos.y],
                                        [src.x, -src.z, src.y],
                                        0,
                                    );
                                    tr2.fraction >= 0.99
                                }
                            };
                            if clear_los {
                                let fl_adjusted = (4.0 * (1.0 - dist / 1500.0)).max(0.0);
                                if fl_adjusted > 0.0 {
                                    let view_fwd = Quat::from_rotation_y(player.yaw)
                                        * Quat::from_rotation_x(player.pitch)
                                        * Vec3::NEG_Z;
                                    let to_flash = (det_pos - eye_pos).normalize_or_zero();
                                    let dot = view_fwd.dot(to_flash);
                                    let (alpha, fade_time, hold_time) = if dot < 0.0 {
                                        (200.0, fl_adjusted * 1.75, fl_adjusted / 3.5)
                                    } else {
                                        (255.0, fl_adjusted * 3.0, fl_adjusted / 1.5)
                                    };
                                    player.apply_flash(alpha, fade_time, hold_time);
                                }
                            }
                        }
                    }

                    commands.entity(entity).despawn_recursive();
                    continue;
                }
                _ => {
                    // Frag / HE Grenade: GoldSrc `Explode3` + `Smoke3_C` parity
                    let seed = det_pos.x.to_bits()
                        ^ det_pos.z.to_bits().rotate_left(11)
                        ^ time.elapsed_secs().to_bits();
                    let explode_snd = match seed % 3 {
                        0 => "weapons/explode3.wav",
                        1 => "weapons/explode4.wav",
                        _ => "weapons/explode5.wav",
                    };
                    let debris_snd = match (seed >> 4) % 3 {
                        0 => "weapons/debris1.wav",
                        1 => "weapons/debris2.wav",
                        _ => "weapons/debris3.wav",
                    };
                    let (blast_origin, hit_normal, scorch_pos_opt) =
                        trace_grenade_blast_surface(col_ref, det_pos, 100.0);

                    spawn_spatial_grenade_sound(
                        &mut commands,
                        &mut audio,
                        explode_snd,
                        det_pos,
                        1.0,
                    );
                    spawn_spatial_grenade_sound(
                        &mut commands,
                        &mut audio,
                        debris_snd,
                        det_pos,
                        0.55,
                    );

                    spawn_explosion_sprite(
                        &mut commands,
                        blast_origin,
                        &mut sprite_store,
                        &audio.search_paths,
                        &mut vfx.images,
                        &mut vfx.materials,
                        &mut vfx.meshes,
                    );
                    if let Some(hit_pos) = scorch_pos_opt {
                        spawn_scorch_decal_clipped(
                            &mut commands,
                            hit_pos,
                            hit_normal,
                            vfx.decal_faces.as_deref(),
                            &mut sprite_store,
                            &audio.search_paths,
                            &mut vfx.images,
                            &mut vfx.materials,
                            &mut vfx.meshes,
                        );
                    }

                    if in_water {
                        spawn_underwater_bubbles(
                            &mut commands,
                            blast_origin,
                            100,
                            &mut sprite_store,
                            &audio.search_paths,
                            &mut vfx.images,
                            &mut vfx.materials,
                            &mut vfx.meshes,
                        );
                    } else {
                        spawn_spark_shower(&mut commands, blast_origin, hit_normal, seed);
                        spawn_flicker_particles(
                            &mut commands,
                            blast_origin,
                            &mut vfx.meshes,
                            &mut vfx.materials,
                            &mut sprite_store,
                        );
                        let steam_scale = 3.5 + ((seed & 1) as f32);
                        spawn_delayed_smoke(
                            &mut commands,
                            blast_origin,
                            0.55,
                            steam_scale,
                            5.0,
                            "sprites/steam1.spr",
                        );
                    }

                    // GoldSrc R_Explosion spawns a bright short flash + 1.0s warm glow dlight
                    commands.spawn((
                        PointLight {
                            color: Color::srgb(0.98, 0.98, 0.59),
                            intensity: 50_000.0,
                            range: 500.0,
                            shadows_enabled: false,
                            ..default()
                        },
                        Transform::from_translation(blast_origin),
                        crate::entity::ExplosionFlash {
                            lifetime: 0.0,
                            max_lifetime: 0.06,
                            initial_intensity: 50_000.0,
                        },
                    ));
                    commands.spawn((
                        PointLight {
                            color: Color::srgb(1.0, 0.75, 0.16),
                            intensity: 28_000.0,
                            range: 380.0,
                            shadows_enabled: false,
                            ..default()
                        },
                        Transform::from_translation(blast_origin),
                        crate::entity::ExplosionFlash {
                            lifetime: 0.0,
                            max_lifetime: 0.9,
                            initial_intensity: 28_000.0,
                        },
                    ));

                    apply_explosion_radius_damage(
                        blast_origin,
                        100.0,
                        350.0,
                        0.0,
                        0.0,
                        col_ref,
                        &mut breakable_query,
                        &mut hostage_query,
                        &mut player_query,
                        &mut events.fire,
                        &mut events.break_ent,
                    );

                    commands.entity(entity).despawn_recursive();
                    continue;
                }
            }
        }

        // Authentic CS 1.6 gravity: 0.55 * 800 = 440 u/s^2 for HE, 0.5 * 800 = 400 u/s^2 for Flash/Smoke
        if grenade.velocity.length_squared() <= 0.5 {
            grenade.on_ground = true;
            if let Some(ref mut anim) = anim_opt {
                anim.is_looping = false;
                anim.fps = 0.0;
                anim.set_sequence(0, 0.0, false);
            }
            transform.rotation = Quat::from_rotation_y(grenade.yaw + std::f32::consts::FRAC_PI_2);
            continue;
        }
        let gravity = if grenade.weapon_id == WeaponId::HeGrenade {
            440.0
        } else {
            400.0
        };
        grenade.velocity.y -= gravity * dt;
        if is_point_in_water(&collision_res, transform.translation) {
            grenade.velocity *= 0.5_f32.powf(dt * 10.0);
        } else if grenade.on_ground && grenade.weapon_id == WeaponId::SmokeGrenade {
            grenade.velocity.x *= 0.95_f32.powf(dt * 10.0);
            grenade.velocity.z *= 0.95_f32.powf(dt * 10.0);
        }

        let old_pos = transform.translation;
        let new_pos = old_pos + grenade.velocity * dt;

        // Trace hull collision vs world BSP
        let mut hit = false;
        if collision_res.is_loaded() {
            use goldsrc_engine_physics::WorldTrace;
            let gs_start = [old_pos.x, -old_pos.z, old_pos.y];
            let gs_end = [new_pos.x, -new_pos.z, new_pos.y];
            let tr = collision_res.trace_player_hull(gs_start, gs_end, 0);
            if tr.fraction < 1.0 {
                if collision_res.is_sky_hit(gs_start, &tr) {
                    let mut hit_n = Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]);
                    if hit_n.length_squared() > 1e-4 {
                        hit_n = hit_n.normalize();
                    } else {
                        hit_n = Vec3::NEG_Y;
                    }
                    let endpos = Vec3::new(tr.endpos[0], tr.endpos[2], -tr.endpos[1]);
                    transform.translation = endpos + hit_n * 0.5;
                    grenade.velocity.x *= 0.15;
                    grenade.velocity.z *= 0.15;
                    if grenade.velocity.y > 0.0 {
                        grenade.velocity.y = -20.0;
                    }
                    grenade.on_ground = false;
                    continue;
                }
                hit = true;
                let hit_n =
                    Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
                let endpos = Vec3::new(tr.endpos[0], tr.endpos[2], -tr.endpos[1]);

                if let Some(ref col) = collision_res.model {
                    for (_b_entity, mut b) in &mut breakable_query {
                        if b.is_broken {
                            continue;
                        }
                        let is_hit = if tr.hit_entity > 0 {
                            col.brush_entities.iter().any(|be| {
                                be.entity_id == tr.hit_entity
                                    && b.model == format!("*{}", be.model_index)
                            })
                        } else {
                            endpos.x >= b.bmin.x - 4.0
                                && endpos.x <= b.bmax.x + 4.0
                                && endpos.y >= b.bmin.y - 4.0
                                && endpos.y <= b.bmax.y + 4.0
                                && endpos.z >= b.bmin.z - 4.0
                                && endpos.z <= b.bmax.z + 4.0
                        };

                        if is_hit {
                            let impact_dmg = if b.material == BreakableMaterial::Glass {
                                b.health
                            } else {
                                (grenade.velocity.length() * 0.05).max(15.0)
                            };
                            b.health -= impact_dmg;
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

                // Authentic GoldSrc `SV_Physics_Bounce` (`SV_ClipVelocity` with `backoff = 2.0 - friction`)
                let friction = if grenade.weapon_id == WeaponId::HeGrenade {
                    0.7
                } else {
                    0.8
                };
                let backoff = 2.0 - friction;
                let normal_vel = grenade.velocity.dot(hit_n);
                if normal_vel < 0.0 {
                    grenade.velocity -= hit_n * (backoff * normal_vel);
                }

                grenade.bounce_count += 1;
                if hit_n.y > 0.7 {
                    grenade.velocity.x *= 0.8;
                    grenade.velocity.z *= 0.8;
                    if grenade.velocity.length_squared() < 900.0 || grenade.bounce_count >= 10 {
                        grenade.velocity = Vec3::ZERO;
                        grenade.on_ground = true;
                        transform.translation = endpos;
                        transform.rotation =
                            Quat::from_rotation_y(grenade.yaw + std::f32::consts::FRAC_PI_2);
                    } else {
                        grenade.on_ground = grenade.velocity.y.abs() < 45.0;
                        transform.translation = endpos + hit_n * 0.5;
                    }
                } else {
                    grenade.on_ground = false;
                    transform.translation = endpos + hit_n * 0.5;
                }

                if grenade.bounce_count == 1 {
                    transform.rotation =
                        Quat::from_rotation_y(grenade.yaw + std::f32::consts::FRAC_PI_2);
                    if let Some(ref mut anim) = anim_opt {
                        anim.set_sequence(1, 0.0, false);
                    }
                }

                if grenade.bounce_count <= 5 {
                    let b_snd = if grenade.weapon_id == WeaponId::HeGrenade {
                        "weapons/he_bounce-1.wav"
                    } else {
                        match grenade.bounce_count % 3 {
                            0 => "weapons/grenade_hit1.wav",
                            1 => "weapons/grenade_hit2.wav",
                            _ => "weapons/grenade_hit3.wav",
                        }
                    };
                    spawn_spatial_grenade_sound(
                        &mut commands,
                        &mut audio,
                        b_snd,
                        transform.translation,
                        0.25,
                    );
                }
            }
        }

        if !hit {
            grenade.on_ground = false;
            transform.translation = new_pos;
        }
    }
}
