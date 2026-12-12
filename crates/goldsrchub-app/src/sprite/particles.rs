use bevy::pbr::ExtendedMaterial;
use bevy::prelude::*;

use crate::audio::GameSearchPaths;

use super::parser::{GlowMaterial, GlowNoDepthExtension, SpriteStore};

/// Runtime component driving `R_SpriteGlowBlend` LOS visibility and distance dissipation for `env_glow`.
#[derive(Component, Debug, Clone)]
pub struct EnvGlowSprite {
    pub origin: Vec3,
    pub base_size: f32,
    pub base_rgb: [f32; 3],
    pub base_alpha: f32,
    pub renderfx: u32,
}

/// Component attached to animated billboard sprites.
#[derive(Component, Debug, Clone)]
pub struct AnimatedSprite {
    pub materials: Vec<Handle<StandardMaterial>>,
    pub current_frame: usize,
    pub timer: f32,
    pub frame_duration: f32,
    pub is_looping: bool,
}

/// Tracks an unshared per-particle `StandardMaterial` so GPU memory is released on despawn.
#[derive(Component, Debug, Clone)]
pub struct OwnedParticleMaterial(pub Handle<StandardMaterial>);

/// Tracks multiple unshared per-particle `StandardMaterial` frames (e.g. multi-frame animated smoke clouds).
#[derive(Component, Debug, Clone)]
pub struct OwnedParticleMaterials(pub Vec<Handle<StandardMaterial>>);

/// Marker component for viewmodel-attached sprites whose local orientation already faces the overlay camera.
#[derive(Component, Debug)]
pub struct StickyViewModelSprite;

/// Fast flying golden-orange metallic impact spark particle (`R_BulletImpactParticles` / `R_SparkStreaks` parity).
#[derive(Component, Debug, Clone)]
pub struct SparkStreakParticle {
    pub velocity: Vec3,
    pub lifetime: f32,
    pub max_lifetime: f32,
}

/// Drifting, expanding, fading smoke cloud particle (`EV_CreateSmoke` & nozzle wisps parity).
#[derive(Component, Debug, Clone)]
pub struct SmokeBillboardParticle {
    pub velocity: Vec3,
    pub lifetime: f32,
    pub max_lifetime: f32,
    pub hold_fade_at: f32,
    pub start_scale: f32,
    pub end_scale: f32,
    pub grow_duration: f32,
    pub base_rgb: [f32; 3],
    pub base_alpha: f32,
}

/// Marker component for camera-facing billboard quad sprites (e.g. embers, static puffs, sparks).
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct BillboardSprite;

/// Upward floating motion for smoke puff sprites matching GoldSrc `R_Sprite_Smoke` (+30 u/s).
#[derive(Component)]
pub struct RisingSmokeSprite {
    pub speed: f32,
}

/// High-velocity yellow/gold sparks for HE explosions matching GoldSrc `R_FlickerParticles` (`pt_blob2`).
#[derive(Component)]
pub struct FlickerParticle {
    pub velocity: Vec3,
    pub lifetime: f32,
    pub max_lifetime: f32,
}

/// Gunshot wall smoke puff particle with GoldSrc `EV_WallPuff_Wind` gas physics.
#[derive(Component)]
pub struct WallPuffParticle {
    pub velocity: Vec3,
    pub x_wind_direction: bool,
    pub y_wind_direction: bool,
    pub x_wind_magnitude: f32,
    pub y_wind_magnitude: f32,
    pub frame_counter: f32,
}

/// GoldSrc `CShower` / `TE_SPARKS` bouncing spark emitter spawned by HE, Flashbang, and C4 blasts.
#[derive(Component, Debug)]
pub struct SparkShowerParticle {
    pub pos: Vec3,
    pub velocity: Vec3,
    pub lifetime: f32,
    pub max_lifetime: f32,
    pub emit_timer: f32,
}

/// Delayed post-explosion steam smoke puff (`steam1.spr` at +0.3s/+0.55s/+0.85s per `ggrenade.cpp`).
#[derive(Component, Debug)]
pub struct DelayedSmokeEffect {
    pub origin: Vec3,
    pub delay: f32,
    pub size: f32,
    pub fps: f32,
    pub sprite_path: &'static str,
}

/// Spawns a stationary additive glowing billboard halo for BSP `env_glow` entities (`kRenderGlow` parity).
#[allow(clippy::too_many_arguments)]
pub fn spawn_env_glow_sprite(
    commands: &mut Commands,
    origin: Vec3,
    model_path: &str,
    rgb: [u8; 3],
    renderamt: u8,
    scale: f32,
    renderfx: u32,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    glow_materials: &mut ResMut<Assets<GlowMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    let spr_path = if model_path.is_empty() {
        "sprites/flare1.spr"
    } else {
        model_path
    };
    let Some(sprite) = sprite_store.get_or_load_sprite(spr_path, search_paths, images, materials)
    else {
        return;
    };
    let Some(base_tex) = sprite
        .materials
        .first()
        .and_then(|h| materials.get(h).and_then(|m| m.base_color_texture.clone()))
    else {
        return;
    };

    let amt = (f32::from(renderamt) / 255.0).clamp(0.1, 1.0);
    let r = (f32::from(rgb[0]) / 255.0) * amt;
    let g = (f32::from(rgb[1]) / 255.0) * amt;
    let b = (f32::from(rgb[2]) / 255.0) * amt;

    let mat_handle = glow_materials.add(ExtendedMaterial {
        base: StandardMaterial {
            base_color: Color::srgba(r, g, b, amt),
            base_color_texture: Some(base_tex),
            emissive: LinearRgba::new(r, g, b, 1.0),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            cull_mode: None,
            ..default()
        },
        extension: GlowNoDepthExtension {},
    });

    // GoldSrc gl_sprite.c: R_DrawSpriteQuad uses full sprite dimensions * scale (64.0 * 1.0 = 64.0)
    let world_size = sprite.width.max(32) as f32 * scale.clamp(0.25, 4.0);
    let quad = sprite_store.get_or_create_unit_quad(meshes);
    commands.spawn((
        Mesh3d(quad),
        MeshMaterial3d(mat_handle),
        Transform::from_translation(origin).with_scale(Vec3::splat(world_size)),
        Visibility::default(),
        bevy::render::view::NoFrustumCulling,
        EnvGlowSprite {
            origin,
            base_size: world_size,
            base_rgb: [r, g, b],
            base_alpha: amt,
            renderfx,
        },
    ));
}

fn make_spark_material(
    materials: &mut Assets<StandardMaterial>,
    dot_tex: Option<Handle<Image>>,
    base_color: Color,
    emissive: LinearRgba,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color,
        base_color_texture: dot_tex,
        emissive,
        alpha_mode: AlphaMode::Add,
        unlit: true,
        cull_mode: None,
        ..default()
    })
}

/// Spawns translucent additive GoldSrc ricochet + flying spark streaks (`TE_SPARKS` + `richo1.spr` + `wall_puff`).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn spawn_wall_sparks(
    commands: &mut Commands,
    hit_pos: Vec3,
    wall_normal: Vec3,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    // 1. Ricochet flash (`sprites/richo1.spr`, additive translucent)
    if let Some(richo) =
        sprite_store.get_or_load_sprite("sprites/richo1.spr", search_paths, images, materials)
        && let Some(mat) = richo.materials.first().cloned()
    {
        let quad = sprite_store.get_or_create_unit_quad(meshes);
        commands.spawn((
            Mesh3d(quad),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(hit_pos + wall_normal * 1.2).with_scale(Vec3::splat(14.0)),
            bevy::render::view::NoFrustumCulling,
            AnimatedSprite {
                materials: vec![mat],
                current_frame: 0,
                timer: 0.0,
                frame_duration: 0.08,
                is_looping: false,
            },
        ));
    }

    // 2. Crisp additive `dot.spr` texture for transparent spark streaks (fallback translucent unlit)
    let dot_tex = sprite_store
        .get_or_load_sprite("sprites/dot.spr", search_paths, images, materials)
        .and_then(|s| s.materials.first().cloned())
        .and_then(|h| materials.get(&h).and_then(|m| m.base_color_texture.clone()));

    let streak_mesh = sprite_store.get_or_create_spark_streak_mesh(meshes);
    let mat_bright = if let Some(ref h) = sprite_store.spark_mat_bright {
        h.clone()
    } else {
        let h = make_spark_material(
            materials,
            dot_tex.clone(),
            Color::srgba(1.0, 0.90, 0.45, 0.40),
            LinearRgba::rgb(2.2, 1.7, 0.55),
        );
        sprite_store.spark_mat_bright = Some(h.clone());
        h
    };
    let mat_amber = if let Some(ref h) = sprite_store.spark_mat_amber {
        h.clone()
    } else {
        let h = make_spark_material(
            materials,
            dot_tex,
            Color::srgba(1.0, 0.60, 0.15, 0.35),
            LinearRgba::rgb(1.8, 0.9, 0.2),
        );
        sprite_store.spark_mat_amber = Some(h.clone());
        h
    };

    let up_ref = if wall_normal.y.abs() < 0.9 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let tangent = wall_normal.cross(up_ref).normalize_or_zero();
    let bitangent = wall_normal.cross(tangent).normalize_or_zero();

    let mut seed = hit_pos.x.to_bits()
        ^ hit_pos.y.to_bits().rotate_left(11)
        ^ hit_pos.z.to_bits().rotate_left(23);
    let mut next_f32 = || -> f32 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        ((seed & 0xFFFF) as f32) / 65536.0
    };

    // GoldSrc R_StreakSplash: spawn 16 airy spark streaks
    for i in 0..16 {
        let lat_a = (next_f32() - 0.5) * 2.0;
        let lat_b = (next_f32() - 0.5) * 2.0;
        let out = 0.5 + next_f32() * 1.1;
        let speed = 90.0 + next_f32() * 190.0;
        let dir = (wall_normal * out + tangent * lat_a + bitangent * lat_b).normalize_or_zero();
        let vel = dir * speed;
        let rot = if vel.length_squared() > 1e-3 {
            Quat::from_rotation_arc(Vec3::Y, vel.normalize())
        } else {
            Quat::IDENTITY
        };

        commands.spawn((
            Mesh3d(streak_mesh.clone()),
            MeshMaterial3d(if i % 2 == 0 {
                mat_bright.clone()
            } else {
                mat_amber.clone()
            }),
            Transform::from_translation(hit_pos + wall_normal * 1.0)
                .with_rotation(rot)
                .with_scale(Vec3::new(0.6, 1.0, 0.6)),
            SparkStreakParticle {
                velocity: vel,
                lifetime: 0.0,
                max_lifetime: 0.14 + next_f32() * 0.16,
            },
        ));
    }

    // 3. Subtle `wall_puff1..4.spr` gunshot smoke puff (`EV_CS16Client_CreateSmoke` with `EV_WallPuff_Wind`)
    let puff_idx = ((hit_pos.x.abs() * 3.0 + hit_pos.z.abs()) as usize % 4) + 1;
    let puff_path = format!("sprites/wall_puff{puff_idx}.spr");
    if let Some(puff) = sprite_store.get_or_load_sprite(&puff_path, search_paths, images, materials)
        && let Some(first_mat) = puff.materials.first().cloned()
    {
        let quad = sprite_store.get_or_create_unit_quad(meshes);
        commands.spawn((
            Mesh3d(quad),
            MeshMaterial3d(first_mat),
            Transform::from_translation(hit_pos + wall_normal * 1.5).with_scale(Vec3::splat(10.0)),
            bevy::render::view::NoFrustumCulling,
            BillboardSprite,
            AnimatedSprite {
                materials: puff.materials,
                current_frame: 0,
                timer: 0.0,
                frame_duration: 1.0 / 30.0,
                is_looping: false,
            },
            WallPuffParticle {
                velocity: wall_normal * 8.0 + Vec3::Y * 6.0,
                x_wind_direction: true,
                y_wind_direction: true,
                x_wind_magnitude: 0.0,
                y_wind_magnitude: 0.0,
                frame_counter: 0.0,
            },
        ));
    }
}

/// Spawns `0..=3` bouncing `CShower` spark emitters matching ReGameDLL `Explode` / `Explode2` / `Explode3`.
pub fn spawn_spark_shower(commands: &mut Commands, origin: Vec3, normal: Vec3, seed_bits: u32) {
    let count = (seed_bits & 3) as usize;
    if count == 0 {
        return;
    }
    let n = if normal.length_squared() > 0.1 {
        normal.normalize()
    } else {
        Vec3::Y
    };
    let mut s = seed_bits ^ 0x9E37_79B9;
    let mut rand_range = |lo: f32, hi: f32| -> f32 {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        let t = ((s & 0xFFFF) as f32) / 65536.0;
        lo + t * (hi - lo)
    };
    for _ in 0..count {
        let base_spd = rand_range(280.0, 420.0);
        let vel = n * base_spd
            + Vec3::new(
                rand_range(-140.0, 140.0),
                rand_range(160.0, 320.0),
                rand_range(-140.0, 140.0),
            );
        commands.spawn(SparkShowerParticle {
            pos: origin,
            velocity: vel,
            lifetime: 0.0,
            max_lifetime: rand_range(0.8, 1.6),
            emit_timer: 0.0,
        });
    }
}

/// Spawns GoldSrc `UTIL_Bubbles` (`sprites/bubble.spr`) inside a `±64u` underwater blast box.
#[allow(clippy::too_many_arguments)]
pub fn spawn_underwater_bubbles(
    commands: &mut Commands,
    origin: Vec3,
    count: usize,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    let Some(spr) =
        sprite_store.get_or_load_sprite("sprites/bubble.spr", search_paths, images, materials)
    else {
        return;
    };
    let Some(first_mat) = spr.materials.first().cloned() else {
        return;
    };
    let quad = sprite_store.get_or_create_unit_quad(meshes);
    let w = (spr.width.max(1) as f32) * 0.6;
    let h = (spr.height.max(1) as f32) * 0.6;
    let mut s =
        origin.x.to_bits() ^ origin.y.to_bits().rotate_left(9) ^ origin.z.to_bits().rotate_left(17);
    let mut rand_unit = || -> f32 {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        (((s & 0xFFFF) as f32) / 65536.0) * 2.0 - 1.0
    };
    for _ in 0..count {
        let off = Vec3::new(rand_unit() * 64.0, rand_unit() * 32.0, rand_unit() * 64.0);
        let speed = 60.0 + (rand_unit() + 1.0) * 35.0;
        commands.spawn((
            Mesh3d(quad.clone()),
            MeshMaterial3d(first_mat.clone()),
            Transform::from_translation(origin + off).with_scale(Vec3::new(w, h, 1.0)),
            bevy::render::view::NoFrustumCulling,
            RisingSmokeSprite { speed },
            AnimatedSprite {
                materials: spr.materials.clone(),
                current_frame: 0,
                timer: 0.0,
                frame_duration: 0.12,
                is_looping: false,
            },
        ));
    }
}

/// Schedules a delayed `sprites/steam1.spr` post-explosion smoke cloud (`size` = GoldSrc sprite scale).
pub fn spawn_delayed_smoke(
    commands: &mut Commands,
    origin: Vec3,
    delay: f32,
    size: f32,
    fps: f32,
    sprite_path: &'static str,
) {
    commands.spawn(DelayedSmokeEffect {
        origin,
        delay,
        size,
        fps,
        sprite_path,
    });
}

/// Spawns 30 yellow/amber flickering particles matching 2x GoldSrc `R_Explosion` -> `R_FlickerParticles` (`pt_blob2`).
pub fn spawn_flicker_particles(
    commands: &mut Commands,
    origin: Vec3,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    sprite_store: &mut SpriteStore,
) {
    let dot_mesh = sprite_store.get_or_create_unit_quad(meshes);
    let dot_mat = sprite_store.get_or_create_spark_dot_mat(
        materials,
        None,
        Color::srgba(1.0, 0.88, 0.25, 0.95),
        LinearRgba::rgb(4.0, 3.2, 0.6),
    );
    let mut seed = origin.x.to_bits() ^ origin.z.to_bits().rotate_left(11);
    for _ in 0..30 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let rx = (((seed & 0xFF) as f32) / 128.0) - 1.0;
        let rz = ((((seed >> 8) & 0xFF) as f32) / 128.0) - 1.0;
        let ry = (((seed >> 16) & 0xFF) as f32) / 255.0;
        let vx = rx * 32.0;
        let vz = rz * 32.0;
        let vy = 80.0 + ry * 63.0; // 80..143 u/s (canonical R_FlickerParticles)

        commands.spawn((
            Mesh3d(dot_mesh.clone()),
            MeshMaterial3d(dot_mat.clone()),
            Transform::from_translation(origin + Vec3::new(rx * 4.0, 4.0, rz * 4.0))
                .with_scale(Vec3::splat(3.5)),
            bevy::render::view::NoFrustumCulling,
            BillboardSprite,
            FlickerParticle {
                velocity: Vec3::new(vx, vy, vz),
                lifetime: 0.0,
                max_lifetime: 2.0,
            },
        ));
    }
}
