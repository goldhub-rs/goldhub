use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Falling rain streak particle (`env_rain` / `cl_weather` Aztec weather parity).
#[derive(Component, Debug, Clone)]
pub struct RainStreakParticle {
    pub velocity: Vec3,
    pub ground_y: f32,
}

/// Expanding floor/water ripple splash particle from rain collision.
#[derive(Component, Debug, Clone)]
pub struct RainSplashParticle {
    pub timer: f32,
    pub max_lifetime: f32,
    pub start_scale: f32,
    pub end_scale: f32,
}

/// Weather configuration and pre-allocated asset handles for zero-allocation rain simulation.
#[derive(Resource, Default)]
pub struct WeatherRainStore {
    pub streak_mesh: Option<Handle<Mesh>>,
    pub streak_mat: Option<Handle<StandardMaterial>>,
    pub splash_mesh: Option<Handle<Mesh>>,
    pub splash_mat: Option<Handle<StandardMaterial>>,
    pub rng_seed: u32,
}

fn find_ground_y(
    x: f32,
    start_y: f32,
    z: f32,
    collision_res: Option<&Res<crate::player::CachedWorldCollision>>,
) -> f32 {
    if let Some(col_res) = collision_res
        && col_res.is_loaded()
    {
        use goldsrc_engine_physics::WorldTrace;
        let start = [x, start_y, z];
        let end = [x, start_y - 2048.0, z];
        let tr = col_res.trace_player_hull(start, end, 0);
        if tr.fraction < 0.99 {
            return tr.endpos[1];
        }
    }
    start_y - 600.0
}

fn recycle_streak_to_top(
    tf: &mut Transform,
    streak: &mut RainStreakParticle,
    player_pos: Vec3,
    collision_res: Option<&Res<crate::player::LevelCollisionResource>>,
    seed: &mut u32,
) {
    let mut next_f32 = || -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        ((*seed & 0xFFFF) as f32) / 65536.0
    };

    let angle = next_f32() * std::f32::consts::TAU;
    let dist = next_f32().sqrt() * 680.0;
    let spawn_x = player_pos.x + angle.cos() * dist;
    let spawn_z = player_pos.z + angle.sin() * dist;
    let spawn_y = player_pos.y + 220.0 + next_f32() * 260.0;

    streak.ground_y = find_ground_y(spawn_x, spawn_y, spawn_z, collision_res);
    tf.translation = Vec3::new(spawn_x, spawn_y, spawn_z);
}

fn ensure_rain_assets(
    rain_store: &mut WeatherRainStore,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> (
    Handle<Mesh>,
    Handle<StandardMaterial>,
    Handle<Mesh>,
    Handle<StandardMaterial>,
) {
    const DIM: usize = 32;
    let streak_mesh = rain_store
        .streak_mesh
        .get_or_insert_with(|| meshes.add(Rectangle::new(0.65, 24.0).mesh()))
        .clone();

    let streak_mat = rain_store
        .streak_mat
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::srgba(0.85, 0.92, 1.0, 0.38),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                cull_mode: None,
                ..default()
            })
        })
        .clone();

    let splash_mesh = rain_store
        .splash_mesh
        .get_or_insert_with(|| meshes.add(Rectangle::new(1.0, 1.0).mesh()))
        .clone();

    let splash_mat = rain_store
        .splash_mat
        .get_or_insert_with(|| {
            let mut data = Vec::with_capacity(DIM * DIM * 4);
            let center = (DIM as f32 - 1.0) * 0.5;
            let radius = center;
            for y in 0..DIM {
                for x in 0..DIM {
                    let dx = (x as f32 - center) / radius;
                    let dy = (y as f32 - center) / radius;
                    let dist = dx.hypot(dy);
                    let ring = if dist <= 1.0 {
                        let diff = (dist - 0.72).abs();
                        (-diff * diff / (2.0 * 0.12 * 0.12)).exp()
                    } else {
                        0.0
                    };
                    let a = (ring * 190.0) as u8;
                    data.extend_from_slice(&[210, 230, 255, a]);
                }
            }
            let img = Image::new(
                Extent3d {
                    width: DIM as u32,
                    height: DIM as u32,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                data,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            );
            let img_handle = images.add(img);
            materials.add(StandardMaterial {
                base_color_texture: Some(img_handle),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                cull_mode: None,
                ..default()
            })
        })
        .clone();

    (streak_mesh, streak_mat, splash_mesh, splash_mat)
}

/// Simulates authentic CS 1.6 Aztec rain streaks and ground/water ripple splash particles.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_weather_rain_system(
    mut commands: Commands,
    time: Res<Time>,
    current_map_opt: Option<Res<crate::level::CurrentMapInfo>>,
    mut rain_store: ResMut<WeatherRainStore>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    collision_res: Option<Res<crate::player::LevelCollisionResource>>,
    player_query: Query<&Transform, With<crate::player::PlayerController>>,
    mut streak_query: Query<
        (Entity, &mut Transform, &mut RainStreakParticle),
        (
            Without<RainSplashParticle>,
            Without<crate::player::PlayerController>,
        ),
    >,
    mut splash_query: Query<
        (Entity, &mut Transform, &mut RainSplashParticle),
        (
            Without<RainStreakParticle>,
            Without<crate::player::PlayerController>,
        ),
    >,
) {
    const TARGET_STREAKS: usize = 160;
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    // 1. Update active ground/water ripple splash particles
    for (ent, mut tf, mut splash) in &mut splash_query {
        splash.timer += dt;
        if splash.timer >= splash.max_lifetime {
            commands.entity(ent).despawn();
        } else {
            let frac = splash.timer / splash.max_lifetime;
            let s = splash.start_scale + (splash.end_scale - splash.start_scale) * frac;
            tf.scale = Vec3::splat(s);
        }
    }

    let is_aztec = current_map_opt.is_some_and(|m| m.is_aztec);
    if !is_aztec {
        for (ent, _, _) in &streak_query {
            commands.entity(ent).despawn();
        }
        return;
    }

    let Ok(player_tf) = player_query.get_single() else {
        return;
    };
    let player_pos = player_tf.translation;

    // 2. Ensure cached rain streak & ripple assets exist
    let (streak_mesh, streak_mat, splash_mesh, splash_mat) =
        ensure_rain_assets(&mut rain_store, &mut meshes, &mut materials, &mut images);

    if rain_store.rng_seed == 0 {
        rain_store.rng_seed = 0xDEA2_7EC1;
    }
    let mut seed = rain_store.rng_seed;

    let rain_vel = Vec3::new(-35.0, -920.0, 15.0);
    let streak_rot = Quat::from_rotation_arc(Vec3::Y, rain_vel.normalize());

    // 3. Update existing rain streaks
    let mut active_streak_count = 0;
    for (_ent, mut tf, mut streak) in &mut streak_query {
        active_streak_count += 1;
        tf.translation += streak.velocity * dt;
        if tf.translation.y <= streak.ground_y {
            // Spawn expanding ripple ring on floor or riverbed
            commands.spawn((
                Mesh3d(splash_mesh.clone()),
                MeshMaterial3d(splash_mat.clone()),
                Transform::from_translation(Vec3::new(
                    tf.translation.x,
                    streak.ground_y + 0.4,
                    tf.translation.z,
                ))
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::splat(2.5)),
                RainSplashParticle {
                    timer: 0.0,
                    max_lifetime: 0.16,
                    start_scale: 2.5,
                    end_scale: 8.5,
                },
                bevy::render::view::NoFrustumCulling,
            ));

            // Recycle streak back up into cylinder around player
            recycle_streak_to_top(
                &mut tf,
                &mut streak,
                player_pos,
                collision_res.as_ref(),
                &mut seed,
            );
        }
    }

    // 4. Spawn missing streaks up to 160 drops around player
    if active_streak_count < TARGET_STREAKS {
        let batch = (TARGET_STREAKS - active_streak_count).min(24);
        for _ in 0..batch {
            let mut tf = Transform::from_rotation(streak_rot);
            let mut streak = RainStreakParticle {
                velocity: rain_vel,
                ground_y: player_pos.y - 300.0,
            };
            recycle_streak_to_top(
                &mut tf,
                &mut streak,
                player_pos,
                collision_res.as_ref(),
                &mut seed,
            );
            commands.spawn((
                Mesh3d(streak_mesh.clone()),
                MeshMaterial3d(streak_mat.clone()),
                tf,
                streak,
                bevy::render::view::NoFrustumCulling,
            ));
        }
    }

    rain_store.rng_seed = seed;
}
