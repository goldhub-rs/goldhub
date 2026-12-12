use bevy::prelude::*;

use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::studio::store::{StudioModelStore, create_sequence_frame0_mesh};

use super::{
    BreakEntityEvent, BreakableEntity, BreakableMaterial, BspSubmodelMesh, EnvShooterEntity,
    ExplosionFlash, FireTargetEvent, GibParticle,
};

/// Minimalist zero-cost LCG PRNG for ballistic gib particle scatter.
struct SimpleRng(u64);

impl SimpleRng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x5851_f42d_4c95_7f2d
        } else {
            seed
        })
    }

    fn next_u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 32) as u32
    }

    fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / 16_777_216.0
    }

    fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        min + self.next_f32() * (max - min)
    }
}

/// Fires `BreakEntityEvent` when a `FireTargetEvent` targets a `func_breakable` by `targetname`.
pub fn handle_fire_target_breakables_system(
    mut events: EventReader<FireTargetEvent>,
    mut breakables: Query<&mut BreakableEntity>,
    mut break_events: EventWriter<BreakEntityEvent>,
) {
    for ev in events.read() {
        if ev.target.is_empty() {
            continue;
        }
        for mut b in &mut breakables {
            if !b.is_broken && b.targetname == ev.target {
                b.is_broken = true;
                b.health = 0.0;
                let center = (b.bmin + b.bmax) * 0.5;
                break_events.send(BreakEntityEvent {
                    origin: center,
                    material: b.material,
                    model: b.model.clone(),
                    explodemagnitude: b.explodemagnitude,
                });
            }
        }
    }
}

fn load_explosion_sound(
    audio_bank: &mut GoldSrcAudioBank,
    search_paths: &GameSearchPaths,
    audio_sources: &mut Assets<AudioSource>,
) -> Option<Handle<AudioSource>> {
    audio_bank
        .get_or_load_sound("weapons/explode3.wav", &search_paths.dirs, audio_sources)
        .or_else(|| {
            audio_bank.get_or_load_sound("weapons/explode4.wav", &search_paths.dirs, audio_sources)
        })
        .or_else(|| {
            audio_bank.get_or_load_sound(
                "weapons/c4_explode1.wav",
                &search_paths.dirs,
                audio_sources,
            )
        })
}

fn breakable_shatter_sound(material: BreakableMaterial, origin: Vec3) -> String {
    let seed = ((origin.x + origin.y) * 10.0).abs() as usize;
    match material {
        BreakableMaterial::Glass | BreakableMaterial::UnbreakableGlass => {
            format!("debris/bustglass{}.wav", (seed % 3) + 1)
        }
        BreakableMaterial::Wood => format!("debris/bustcrate{}.wav", (seed % 3) + 1),
        BreakableMaterial::Metal => format!("debris/bustmetal{}.wav", (seed % 2) + 1),
        BreakableMaterial::Flesh => format!("debris/bustflesh{}.wav", (seed % 2) + 1),
        BreakableMaterial::CinderBlock | BreakableMaterial::Rocks => {
            format!("debris/bustconcrete{}.wav", (seed % 2) + 1)
        }
        BreakableMaterial::CeilingTile => "debris/bustceiling.wav".to_string(),
        BreakableMaterial::Computer => "weapons/explode3.wav".to_string(),
    }
}

/// Handles material-based gib bursts, explosions, and brush despawning when a breakable entity is shattered.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)]
pub fn handle_break_entity_events(
    mut commands: Commands,
    mut events: EventReader<BreakEntityEvent>,
    mut submodel_query: Query<(&BspSubmodelMesh, &mut Visibility)>,
    breakable_query: Query<&BreakableEntity>,
    mut collision_res: Option<ResMut<crate::player::LevelCollisionResource>>,
    mut model_store: ResMut<StudioModelStore>,
    mut sprite_store: ResMut<crate::sprite::SpriteStore>,
    search_paths: Res<GameSearchPaths>,
    mut audio_bank: ResMut<GoldSrcAudioBank>,
    mut audio_sources: ResMut<Assets<AudioSource>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for ev in events.read() {
        if !ev.model.is_empty() {
            for (submodel, mut vis) in &mut submodel_query {
                if submodel.model == ev.model {
                    *vis = Visibility::Hidden;
                    tracing::info!(model = ev.model, "Hidden BSP submodel on break");
                }
            }

            // Authentic GoldSrc pev->solid = SOLID_NOT: disable physical collision for broken brush entity
            if let Some(ref mut col_res) = collision_res
                && let Some(ref mut col_model) = col_res.model
                && let Some(sub_num_str) = ev.model.strip_prefix('*')
                && let Ok(sub_num) = sub_num_str.parse::<usize>()
            {
                for ent in &mut col_model.brush_entities {
                    if ent.model_index == sub_num {
                        ent.solid = goldsrc_formats::ir::SOLID_NOT;
                        tracing::info!(
                            model = ev.model,
                            "Disabled physical collision for broken BSP entity"
                        );
                    }
                }
            }
        }

        let gib_model = match ev.material {
            BreakableMaterial::Computer => "models/computergibs.mdl",
            BreakableMaterial::Glass | BreakableMaterial::UnbreakableGlass => {
                "models/glassgibs.mdl"
            }
            BreakableMaterial::Wood => "models/woodgibs.mdl",
            BreakableMaterial::Metal => "models/metalplategibs.mdl",
            BreakableMaterial::Flesh => "models/fleshgibs.mdl",
            BreakableMaterial::CinderBlock => "models/cindergibs.mdl",
            BreakableMaterial::CeilingTile => "models/ceilinggibs.mdl",
            BreakableMaterial::Rocks => "models/rockgibs.mdl",
        };

        // Compute GoldSrc R_BreakModel shard count from brush bounds: (w*h + h*d + w*d) / 432, max 100
        let brush_size = breakable_query
            .iter()
            .find(|b| {
                if ev.model.is_empty() {
                    ((b.bmin + b.bmax) * 0.5).distance_squared(ev.origin) < 16.0
                } else {
                    b.model == ev.model
                }
            })
            .map_or(Vec3::splat(32.0), |b| (b.bmax - b.bmin).max(Vec3::ONE));
        let surface_area =
            brush_size.x * brush_size.y + brush_size.y * brush_size.z + brush_size.z * brush_size.x;
        let r_break_count = ((surface_area / 432.0).floor() as u32).clamp(1, 100);

        let (variance, velocity) = if ev.explodemagnitude > 0 {
            if let Some(snd) =
                load_explosion_sound(&mut audio_bank, &search_paths, &mut audio_sources)
            {
                commands.spawn((
                    AudioPlayer::new(snd),
                    PlaybackSettings::DESPAWN
                        .with_spatial(true)
                        .with_spatial_scale(bevy::audio::SpatialScale::new(1.0 / 64.0))
                        .with_volume(bevy::audio::Volume::new(1.0)),
                    Transform::from_translation(ev.origin),
                ));
            }

            commands.spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.65, 0.2),
                    intensity: 15_000.0,
                    range: 350.0,
                    shadows_enabled: false,
                    ..default()
                },
                Transform::from_translation(ev.origin),
                ExplosionFlash {
                    lifetime: 0.0,
                    max_lifetime: 0.25,
                    initial_intensity: 15_000.0,
                },
            ));

            // GoldSrc zerogxplode.spr explosion flash (without player/hostage damage or camera kick)
            crate::sprite::spawn_breakable_explosion_sprite(
                &mut commands,
                ev.origin,
                &mut sprite_store,
                &search_paths,
                &mut images,
                &mut materials,
                &mut meshes,
            );
            (14.0, 320.0)
        } else {
            let break_sound = breakable_shatter_sound(ev.material, ev.origin);
            if let Some(snd) =
                audio_bank.get_or_load_sound(&break_sound, &search_paths.dirs, &mut audio_sources)
            {
                commands.spawn((
                    AudioPlayer::new(snd),
                    PlaybackSettings::DESPAWN
                        .with_spatial(true)
                        .with_spatial_scale(bevy::audio::SpatialScale::new(1.0 / 64.0))
                        .with_volume(bevy::audio::Volume::new(1.0)),
                    Transform::from_translation(ev.origin),
                ));
            }
            (6.0, 120.0)
        };

        if ev.material == BreakableMaterial::Flesh {
            crate::sprite::spawn_blood_sprite(
                &mut commands,
                ev.origin + Vec3::Y * 8.0,
                &mut sprite_store,
                &search_paths,
                &mut images,
                &mut materials,
                &mut meshes,
            );
        }

        let shooter = EnvShooterEntity {
            targetname: String::new(),
            shootmodel: gib_model.to_string(),
            gibs: r_break_count,
            variance,
            velocity,
            origin: ev.origin,
        };

        spawn_gibs_with_bounds(
            &mut commands,
            &shooter,
            brush_size,
            &mut model_store,
            &search_paths,
            &mut images,
            &mut materials,
            &mut meshes,
        );
    }
}

/// Spawns 3D gibs (feathers or shards) according to `EnvShooterEntity` properties.
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_gibs(
    commands: &mut Commands,
    shooter: &EnvShooterEntity,
    model_store: &mut StudioModelStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    spawn_gibs_with_bounds(
        commands,
        shooter,
        Vec3::splat(16.0),
        model_store,
        search_paths,
        images,
        materials,
        meshes,
    );
}

/// Spawns 3D gib shards scattered across `bounds_size` using GoldSrc `R_BreakModel` bodypart grouping.
#[allow(clippy::too_many_arguments)]
fn spawn_gibs_with_bounds(
    commands: &mut Commands,
    shooter: &EnvShooterEntity,
    bounds_size: Vec3,
    model_store: &mut StudioModelStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    let Some(model_data) =
        model_store.get_or_load(&shooter.shootmodel, search_paths, images, materials)
    else {
        tracing::warn!(model = shooter.shootmodel, "Could not load gib shootmodel");
        return;
    };

    let mut rng = SimpleRng::new(u64::from(shooter.origin.x.to_bits()) ^ u64::from(shooter.gibs));

    let key = shooter.shootmodel.replace('\\', "/").to_lowercase();
    let mesh_handles: Vec<Handle<Mesh>> = model_store
        .static_meshes
        .entry(key)
        .or_insert_with(|| {
            model_data
                .submeshes
                .iter()
                .map(|t| meshes.add(create_sequence_frame0_mesh(&model_data, 0, t, false)))
                .collect()
        })
        .clone();

    // Group submesh indices by distinct (body_part_index, submodel_index) so multi-material shards
    // (such as metalplategibs or computergibs comp6/comp7/comp12) spawn complete geometry.
    let mut submodel_keys: Vec<(usize, usize)> = Vec::new();
    for tpl in &model_data.submeshes {
        let k = (tpl.body_part_index, tpl.submodel_index);
        if !submodel_keys.contains(&k) {
            submodel_keys.push(k);
        }
    }

    let half_ext = bounds_size * 0.5;
    let is_metal = shooter.shootmodel.to_ascii_lowercase().contains("metal");
    for i in 0..shooter.gibs {
        // Compute randomized initial velocity with variance
        let vx = rng.range_f32(-shooter.variance, shooter.variance) * 15.0;
        let vy = shooter.velocity + rng.range_f32(-shooter.variance, shooter.variance) * 20.0;
        let vz = rng.range_f32(-shooter.variance, shooter.variance) * 15.0;

        let spawn_pos = shooter.origin
            + Vec3::new(
                rng.range_f32(-half_ext.x, half_ext.x),
                rng.range_f32(-half_ext.y, half_ext.y),
                rng.range_f32(-half_ext.z, half_ext.z),
            );

        let gib_parent = commands
            .spawn((
                GibParticle {
                    velocity: Vec3::new(vx, vy, vz),
                    angular_velocity: Vec3::new(
                        rng.range_f32(-5.0, 5.0),
                        rng.range_f32(-5.0, 5.0),
                        rng.range_f32(-5.0, 5.0),
                    ),
                    lifetime: 0.0,
                    max_lifetime: rng.range_f32(2.5, 3.5),
                    bounce_count: 0,
                    play_bounce_sound: i % 4 == 0,
                    is_metal,
                    on_ground: false,
                },
                Transform::from_translation(spawn_pos).with_scale(Vec3::splat(0.5)),
                Visibility::default(),
            ))
            .id();

        if !submodel_keys.is_empty() && !mesh_handles.is_empty() {
            let chosen_key = submodel_keys[(rng.next_u32() as usize) % submodel_keys.len()];
            for (sub_idx, template) in model_data.submeshes.iter().enumerate() {
                if (template.body_part_index, template.submodel_index) == chosen_key {
                    let mesh_handle = mesh_handles[sub_idx].clone();
                    let child = commands
                        .spawn((
                            Mesh3d(mesh_handle),
                            MeshMaterial3d(template.material.clone()),
                            Transform::IDENTITY,
                        ))
                        .id();
                    commands.entity(gib_parent).add_child(child);
                }
            }
        }
    }

    tracing::info!(
        gibs = shooter.gibs,
        model = shooter.shootmodel,
        "Spawned gib particles burst"
    );
}

/// Advances position, ballistic gravity, BSP floor bounces, and debris clatter audio for active gib particles.
#[allow(clippy::too_many_arguments)]
pub fn update_gib_particles_system(
    mut commands: Commands,
    time: Res<Time>,
    collision_res: Option<Res<crate::player::LevelCollisionResource>>,
    search_paths: Option<Res<GameSearchPaths>>,
    mut audio_bank: Option<ResMut<GoldSrcAudioBank>>,
    mut audio_sources: Option<ResMut<Assets<AudioSource>>>,
    mut query: Query<(Entity, &mut GibParticle, &mut Transform)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (entity, mut gib, mut transform) in &mut query {
        gib.lifetime += dt;
        if gib.lifetime >= gib.max_lifetime {
            commands.entity(entity).despawn_recursive();
            continue;
        }

        if gib.on_ground {
            // Once settled on ground, gib rests still (FL_ONGROUND parity)
            continue;
        }

        // Apply GoldSrc downward gravity (400 u/s^2) and air drag
        gib.velocity.y -= 400.0 * dt;
        gib.velocity.x *= (1.0 - 0.5 * dt).max(0.0);
        gib.velocity.z *= (1.0 - 0.5 * dt).max(0.0);

        let old_pos = transform.translation;
        let new_pos = old_pos + gib.velocity * dt;

        let mut hit = false;
        if let Some(col_res) = collision_res.as_ref()
            && col_res.is_loaded()
            && gib.velocity.length_squared() > 16.0
        {
            use goldsrc_engine_physics::WorldTrace;
            let tr = col_res.trace_player_hull(
                [old_pos.x, -old_pos.z, old_pos.y],
                [new_pos.x, -new_pos.z, new_pos.y],
                0,
            );
            if tr.fraction < 1.0 {
                hit = true;
                let hit_n =
                    Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();

                let normal_vel = gib.velocity.dot(hit_n);
                transform.translation = old_pos + (new_pos - old_pos) * tr.fraction + hit_n * 0.05;
                // GoldSrc entity.cpp:760-766: traceNormal[2] > 0.9 (hit floor)
                // When floor is hit, damp velocity: damp = bounceFactor * 0.5;
                // If baseline.origin[2] <= 0 && baseline.origin[2] >= gravity * 3 => damp = 0 (Stop)
                if hit_n.y > 0.7 {
                    // Settle immediately if falling slowly or after first bounce to eliminate jitter
                    if normal_vel.abs() < 120.0
                        || gib.velocity.length_squared() < 4900.0
                        || gib.bounce_count >= 1
                    {
                        gib.on_ground = true;
                        gib.velocity = Vec3::ZERO;
                        gib.angular_velocity = Vec3::ZERO;
                    } else if normal_vel < 0.0 {
                        // GoldSrc damp = 0.5 * 0.4 = 0.2
                        gib.velocity = (gib.velocity - hit_n * (1.2 * normal_vel)) * 0.25;
                        gib.angular_velocity *= 0.3;
                    }
                } else {
                    if normal_vel < 0.0 {
                        gib.velocity = (gib.velocity - hit_n * (1.2 * normal_vel)) * 0.25;
                    }
                    gib.angular_velocity *= 0.3;
                }
                gib.bounce_count = gib.bounce_count.saturating_add(1);

                if gib.play_bounce_sound
                    && gib.is_metal
                    && gib.bounce_count <= 2
                    && let (Some(paths), Some(ref mut bank), Some(ref mut sources)) = (
                        search_paths.as_ref(),
                        audio_bank.as_mut(),
                        audio_sources.as_mut(),
                    )
                {
                    let idx = ((old_pos.x.abs() * 10.0) as usize % 3) + 1;
                    let snd_path = format!("debris/metal{idx}.wav");
                    if let Some(h) = bank.get_or_load_sound(&snd_path, &paths.dirs, sources) {
                        commands.spawn((
                            AudioPlayer::new(h),
                            PlaybackSettings::DESPAWN
                                .with_spatial(true)
                                .with_spatial_scale(bevy::audio::SpatialScale::new(1.0 / 64.0))
                                .with_volume(bevy::audio::Volume::new(0.45)),
                            Transform::from_translation(transform.translation),
                        ));
                    }
                }
            }
        }

        if !hit {
            transform.translation = new_pos;
        }
        transform.rotate_local_x(gib.angular_velocity.x * dt);
        transform.rotate_local_y(gib.angular_velocity.y * dt);
        transform.rotate_local_z(gib.angular_velocity.z * dt);
    }
}
