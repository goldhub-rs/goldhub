use bevy::prelude::*;
use bevy::render::view::RenderLayers;

use crate::audio::GameSearchPaths;
use crate::studio::viewmodel::VIEWMODEL_RENDER_LAYER;

use super::parser::SpriteStore;
use super::particles::{
    AnimatedSprite, OwnedParticleMaterials, RisingSmokeSprite, SmokeBillboardParticle,
    StickyViewModelSprite,
};

/// Spawns animated CS 1.6 blood spray and impact sprites facing the camera.
pub fn spawn_blood_sprite(
    commands: &mut Commands,
    origin: Vec3,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    // 1. Initial high-priority blood spray burst (sprites/bloodspray.spr)
    if let Some(spray) =
        sprite_store.get_or_load_sprite("sprites/bloodspray.spr", search_paths, images, materials)
        && let Some(first_mat) = spray.materials.first().cloned()
    {
        let quad = sprite_store.get_or_create_unit_quad(meshes);
        commands.spawn((
            Mesh3d(quad),
            MeshMaterial3d(first_mat),
            Transform::from_translation(origin).with_scale(Vec3::splat(26.0)),
            bevy::render::view::NoFrustumCulling,
            AnimatedSprite {
                materials: spray.materials,
                current_frame: 0,
                timer: 0.0,
                frame_duration: 1.0 / 28.0, // 28 FPS
                is_looping: false,
            },
        ));
    }

    // 2. Lingering splattered blood drop (sprites/blood.spr)
    if let Some(blood) =
        sprite_store.get_or_load_sprite("sprites/blood.spr", search_paths, images, materials)
        && let Some(first_mat) = blood.materials.first().cloned()
    {
        let quad = sprite_store.get_or_create_unit_quad(meshes);
        commands.spawn((
            Mesh3d(quad),
            MeshMaterial3d(first_mat),
            Transform::from_translation(origin + Vec3::new(0.0, 1.5, 0.0))
                .with_scale(Vec3::splat(16.0)),
            bevy::render::view::NoFrustumCulling,
            AnimatedSprite {
                materials: blood.materials,
                current_frame: 0,
                timer: 0.0,
                frame_duration: 1.0 / 22.0, // 22 FPS
                is_looping: false,
            },
        ));
    }
}

/// Spawns a CS 1.6 muzzle flash billboard sprite at an explicit world-space barrel coordinate.
#[allow(clippy::too_many_arguments)]
pub fn spawn_muzzleflash_at(
    commands: &mut Commands,
    barrel_pos: Vec3,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    let Some(sprite) = sprite_store.get_or_load_sprite(
        "sprites/muzzleflash1.spr",
        search_paths,
        images,
        materials,
    ) else {
        return;
    };

    let total_frames = sprite.materials.len().max(1);
    let frame_idx = ((barrel_pos.x.abs() * 100.0) as usize) % total_frames;
    let Some(mat) = sprite
        .materials
        .get(frame_idx)
        .cloned()
        .or_else(|| sprite.materials.first().cloned())
    else {
        return;
    };
    let quad = sprite_store.get_or_create_unit_quad(meshes);

    commands.spawn((
        Mesh3d(quad),
        MeshMaterial3d(mat.clone()),
        Transform::from_translation(barrel_pos).with_scale(Vec3::splat(14.0)),
        bevy::render::view::NoFrustumCulling,
        AnimatedSprite {
            materials: vec![mat],
            current_frame: 0,
            timer: 0.0,
            frame_duration: 0.05, // 0.05s flash
            is_looping: false,
        },
    ));
}

/// Spawns a CS 1.6 muzzle flash billboard attached directly as a child of the ViewModel root
/// on `VIEWMODEL_RENDER_LAYER`, sticking cleanly to barrel motion across sprinting/jumping.
#[allow(clippy::too_many_arguments)]
pub fn spawn_muzzleflash_attached(
    commands: &mut Commands,
    vm_root: Entity,
    right_handed: bool,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    let Some(sprite) = sprite_store.get_or_load_sprite(
        "sprites/muzzleflash1.spr",
        search_paths,
        images,
        materials,
    ) else {
        return;
    };

    let Some(mat) = sprite.materials.first().cloned() else {
        return;
    };
    let quad = sprite_store.get_or_create_unit_quad(meshes);

    // Remember `vm_root` carries `scale = Vec3::new(-1.0, 1.0, 1.0)` when right_handed!
    // In `vm_root` local space, `x = -6.0` * scale.x(-1.0) places muzzle +6.0 right in camera space.
    let local_x = if right_handed { -6.0 } else { 6.0 };
    let flash_child = commands
        .spawn((
            Mesh3d(quad),
            MeshMaterial3d(mat),
            Transform::from_translation(Vec3::new(local_x, -4.5, -28.0))
                .with_scale(Vec3::splat(12.0)),
            RenderLayers::layer(VIEWMODEL_RENDER_LAYER),
            StickyViewModelSprite,
            bevy::render::view::NoFrustumCulling,
            AnimatedSprite {
                materials: sprite.materials,
                current_frame: 0,
                timer: 0.0,
                frame_duration: 0.025, // crisp 50ms 2-frame flash
                is_looping: false,
            },
        ))
        .id();
    commands.entity(vm_root).add_child(flash_child);
}

/// Spawns authentic CS 1.6 twin HE fireball sprites (`fexplo.spr` + `eexplo.spr`, `ggrenade.cpp:268-287`).
pub fn spawn_explosion_sprite(
    commands: &mut Commands,
    origin: Vec3,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    // Primary fireball (`fexplo.spr` 80x96 * 2.5 = 200x240, +30 Z, 30 fps, +8 u/s upward drift)
    if let Some(sprite) = sprite_store
        .get_or_load_sprite("sprites/fexplo.spr", search_paths, images, materials)
        .or_else(|| {
            sprite_store.get_or_load_sprite(
                "sprites/zerogxplode.spr",
                search_paths,
                images,
                materials,
            )
        })
        && let Some(first_mat) = sprite.materials.first().cloned()
    {
        let quad = sprite_store.get_or_create_unit_quad(meshes);
        let w = (sprite.width.max(1) as f32) * 2.5;
        let h = (sprite.height.max(1) as f32) * 2.5;
        commands.spawn((
            Mesh3d(quad),
            MeshMaterial3d(first_mat),
            Transform::from_translation(origin + Vec3::Y * 30.0).with_scale(Vec3::new(w, h, 1.0)),
            bevy::render::view::NoFrustumCulling,
            RisingSmokeSprite { speed: 8.0 },
            AnimatedSprite {
                materials: sprite.materials,
                current_frame: 0,
                timer: 0.0,
                frame_duration: 1.0 / 30.0,
                is_looping: false,
            },
        ));
    }

    // Secondary offset plume (`eexplo.spr` 80x80 * 3.0 = 240x240, random ±64 XZ / +40..45 Y, 30 fps, +8 u/s drift)
    if let Some(sprite2) =
        sprite_store.get_or_load_sprite("sprites/eexplo.spr", search_paths, images, materials)
        && let Some(first_mat2) = sprite2.materials.first().cloned()
    {
        let mut s = origin.x.to_bits() ^ origin.z.to_bits().rotate_left(13);
        let mut rand_unit = || -> f32 {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (((s & 0xFFFF) as f32) / 65536.0) * 2.0 - 1.0
        };
        let off_x = rand_unit() * 64.0;
        let off_z = rand_unit() * 64.0;
        let off_y = 42.5 + rand_unit() * 2.5;
        let quad = sprite_store.get_or_create_unit_quad(meshes);
        let w = (sprite2.width.max(1) as f32) * 3.0;
        let h = (sprite2.height.max(1) as f32) * 3.0;
        commands.spawn((
            Mesh3d(quad),
            MeshMaterial3d(first_mat2),
            Transform::from_translation(origin + Vec3::new(off_x, off_y, off_z))
                .with_scale(Vec3::new(w, h, 1.0)),
            bevy::render::view::NoFrustumCulling,
            RisingSmokeSprite { speed: 8.0 },
            AnimatedSprite {
                materials: sprite2.materials,
                current_frame: 0,
                timer: 0.0,
                frame_duration: 1.0 / 30.0,
                is_looping: false,
            },
        ));
    }
}

/// Spawns an authentic `zerogxplode.spr` explosion burst for `func_breakable` (`explodemagnitude > 0`).
pub fn spawn_breakable_explosion_sprite(
    commands: &mut Commands,
    origin: Vec3,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    if let Some(sprite) = sprite_store
        .get_or_load_sprite("sprites/zerogxplode.spr", search_paths, images, materials)
        .or_else(|| {
            sprite_store.get_or_load_sprite("sprites/fexplo.spr", search_paths, images, materials)
        })
        && let Some(first_mat) = sprite.materials.first().cloned()
    {
        let quad = sprite_store.get_or_create_unit_quad(meshes);
        commands.spawn((
            Mesh3d(quad),
            MeshMaterial3d(first_mat),
            Transform::from_translation(origin + Vec3::Y * 8.0).with_scale(Vec3::splat(96.0)),
            bevy::render::view::NoFrustumCulling,
            AnimatedSprite {
                materials: sprite.materials,
                current_frame: 0,
                timer: 0.0,
                frame_duration: 1.0 / 24.0,
                is_looping: false,
            },
        ));
    }
}

/// Spawns 20 billowing CS 1.6 smoke cloud billboards when a smoke grenade deploys (`sprites/gas_puff_01.spr`, 29.17s).
pub fn spawn_smoke_cloud(
    commands: &mut Commands,
    origin: Vec3,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    let spr_opt =
        sprite_store.get_or_load_sprite("sprites/gas_puff_01.spr", search_paths, images, materials);
    let world_size = spr_opt
        .as_ref()
        .map_or(320.0, |s| (s.width.max(1) as f32) * 5.0);
    let tex_handles: Vec<Handle<Image>> = spr_opt.as_ref().map_or_else(Vec::new, |s| {
        s.materials
            .iter()
            .filter_map(|h| materials.get(h).and_then(|m| m.base_color_texture.clone()))
            .collect()
    });

    let mesh = sprite_store.get_or_create_unit_quad(meshes);
    let mut seed = origin.x.to_bits()
        ^ origin.y.to_bits().rotate_left(13)
        ^ origin.z.to_bits().rotate_left(25);
    let mut rand_unit = || -> f32 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (((seed & 0xFFFF) as f32) / 65536.0) * 2.0 - 1.0
    };

    // CS 1.6 EV_CreateSmoke 1:1 parity:
    // 20 flat-level clouds spread across [-100, 100] at origin.y + 30.0,
    // horizontal constant drift ([-5, 5] u/s, 0 vertical), scale 5.0 (320x320),
    // renderamt 255 (1.0), RGB (210..230)/255, looping all frames of gas_puff_01.spr,
    // 15s hold at peak density, then 255/18 = 14.17s linear fade out.
    for i in 0..20 {
        let offset = if i == 0 {
            Vec3::new(0.0, 30.0, 0.0)
        } else {
            Vec3::new(rand_unit() * 100.0, 30.0, rand_unit() * 100.0)
        };
        let drift_vel = Vec3::new(rand_unit() * 5.0, 0.0, rand_unit() * 5.0);
        let gray = (210.0 + (i % 5) as f32 * 5.0) / 255.0;
        let base_alpha = 1.0;

        let mut cloud_mats = Vec::with_capacity(tex_handles.len().max(1));
        if tex_handles.is_empty() {
            cloud_mats.push(materials.add(StandardMaterial {
                base_color: Color::srgba(gray, gray, gray, base_alpha),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                cull_mode: None,
                ..default()
            }));
        } else {
            for tex in &tex_handles {
                cloud_mats.push(materials.add(StandardMaterial {
                    base_color: Color::srgba(gray, gray, gray, base_alpha),
                    base_color_texture: Some(tex.clone()),
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    cull_mode: None,
                    ..default()
                }));
            }
        }
        let first_mat = cloud_mats[0].clone();

        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(first_mat),
            OwnedParticleMaterials(cloud_mats.clone()),
            Transform::from_translation(origin + offset).with_scale(Vec3::splat(world_size)),
            bevy::render::view::NoFrustumCulling,
            SmokeBillboardParticle {
                velocity: drift_vel,
                lifetime: 0.0,
                max_lifetime: 29.17,
                hold_fade_at: 15.0,
                start_scale: world_size,
                end_scale: world_size,
                grow_duration: 0.0,
                base_rgb: [gray, gray, gray],
                base_alpha,
            },
            AnimatedSprite {
                materials: cloud_mats,
                current_frame: 0,
                timer: 0.0,
                frame_duration: 0.1,
                is_looping: true,
            },
        ));
    }
}

/// Spawns the 4 overlapping C4 fireball sprites matching `CGrenade::Explode2` (`fexplo`/`eexplo`/`fexplo`/`zerogxplode`).
pub fn spawn_c4_explosion_sprites(
    commands: &mut Commands,
    origin: Vec3,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    let entries: [(&str, Vec3, f32, f32); 4] = [
        ("sprites/fexplo.spr", Vec3::new(0.0, 40.0, 0.0), 300.0, 30.0),
        (
            "sprites/eexplo.spr",
            Vec3::new(40.0, 50.0, -35.0),
            340.0,
            26.0,
        ),
        (
            "sprites/fexplo.spr",
            Vec3::new(-45.0, 45.0, 40.0),
            280.0,
            28.0,
        ),
        (
            "sprites/zerogxplode.spr",
            Vec3::new(0.0, 65.0, 0.0),
            360.0,
            24.0,
        ),
    ];
    for (path, offset, sz, fps) in entries {
        if let Some(spr) = sprite_store.get_or_load_sprite(path, search_paths, images, materials)
            && let Some(first_mat) = spr.materials.first().cloned()
        {
            let quad = sprite_store.get_or_create_unit_quad(meshes);
            commands.spawn((
                Mesh3d(quad),
                MeshMaterial3d(first_mat),
                Transform::from_translation(origin + offset).with_scale(Vec3::splat(sz)),
                bevy::render::view::NoFrustumCulling,
                AnimatedSprite {
                    materials: spr.materials,
                    current_frame: 0,
                    timer: 0.0,
                    frame_duration: 1.0 / fps,
                    is_looping: false,
                },
            ));
        }
    }
}

/// Spawns the 2-second red C4 LED blink glow sprite (`sprites/ledglow.spr`, `TE_GLOWSPRITE` parity).
pub fn spawn_ledglow_sprite(
    commands: &mut Commands,
    origin: Vec3,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    if let Some(spr) =
        sprite_store.get_or_load_sprite("sprites/ledglow.spr", search_paths, images, materials)
        && let Some(first_mat) = spr.materials.first().cloned()
    {
        let quad = sprite_store.get_or_create_unit_quad(meshes);
        commands.spawn((
            Mesh3d(quad),
            MeshMaterial3d(first_mat),
            Transform::from_translation(origin + Vec3::Y * 5.0).with_scale(Vec3::splat(24.0)),
            bevy::render::view::NoFrustumCulling,
            AnimatedSprite {
                materials: spr.materials,
                current_frame: 0,
                timer: 0.0,
                frame_duration: 0.1,
                is_looping: false,
            },
        ));
    }
}

/// Spawns 30-frame additive smoke canister puffs matching CS 1.6 `EV_CS16Client_CreateSmoke` (`black_smoke1..4.spr`).
#[allow(clippy::too_many_arguments)]
pub fn spawn_black_smoke_puff(
    commands: &mut Commands,
    origin: Vec3,
    variant_idx: usize,
    angle_deg: f32,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    let idx = (variant_idx % 4) + 1;
    let spr_path = format!("sprites/black_smoke{idx}.spr");
    let Some(spr) = sprite_store
        .get_or_load_sprite(&spr_path, search_paths, images, materials)
        .or_else(|| {
            sprite_store.get_or_load_sprite(
                "sprites/gas_puff_01.spr",
                search_paths,
                images,
                materials,
            )
        })
    else {
        return;
    };
    let Some(first_mat) = spr.materials.first().cloned() else {
        return;
    };
    let rad = angle_deg.to_radians();
    let quad = sprite_store.get_or_create_unit_quad(meshes);
    let dir = Vec3::new(rad.cos(), 0.35, -rad.sin()).normalize_or_zero();
    let w = spr.width.max(1) as f32;
    let h = spr.height.max(1) as f32;
    commands.spawn((
        Mesh3d(quad),
        MeshMaterial3d(first_mat),
        Transform::from_translation(origin + dir * 6.0).with_scale(Vec3::new(w, h, 1.0)),
        bevy::render::view::NoFrustumCulling,
        RisingSmokeSprite { speed: 60.0 },
        AnimatedSprite {
            materials: spr.materials,
            current_frame: 0,
            timer: 0.0,
            frame_duration: 1.0 / 25.0,
            is_looping: false,
        },
    ));
}
