use super::{BrassCasingProjectile, BulletParticle, CombatAudio, CombatVfxAssets};
use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::entity::BreakableMaterial;
use crate::player::CachedWorldCollision;
use crate::sprite::{
    BulletHoleDecal, ImpactDecalKind, SpriteStore, spawn_surface_decal, spawn_wall_sparks,
};
use bevy::prelude::*;

pub fn update_bullet_particles_system(
    mut commands: Commands,
    time: Res<Time>,
    mut query: Query<(Entity, &mut BulletParticle, &mut Transform)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (entity, mut p, mut transform) in &mut query {
        p.lifetime += dt;
        if p.lifetime >= p.max_lifetime {
            commands.entity(entity).despawn();
            continue;
        }
        p.velocity.y -= p.gravity * dt;
        transform.translation += p.velocity * dt;
        let frac = (1.0 - (p.lifetime / p.max_lifetime)).max(0.01);
        transform.scale = Vec3::splat(frac);
    }
}

/// Updates brass casing ballistics, gravity, bounce sound, and smooth dissolve before despawn.
pub fn update_brass_casings_system(
    mut commands: Commands,
    time: Res<Time>,
    collision_res: Res<CachedWorldCollision>,
    search_paths: Res<GameSearchPaths>,
    mut audio_bank: ResMut<GoldSrcAudioBank>,
    mut audio_sources: ResMut<Assets<AudioSource>>,
    mut query: Query<(Entity, &mut BrassCasingProjectile, &mut Transform)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (entity, mut brass, mut transform) in &mut query {
        brass.lifetime += dt;
        if brass.lifetime >= brass.max_lifetime {
            commands.entity(entity).despawn_recursive();
            continue;
        }

        if brass.velocity.length_squared() < 1.0 {
            continue;
        }

        brass.velocity.y -= 600.0 * dt; // Brass gravity
        let old_pos = transform.translation;
        let new_pos = old_pos + brass.velocity * dt;

        // Trace against BSP floor
        if collision_res.is_loaded() {
            use goldsrc_engine_physics::WorldTrace;
            let gs_start = [old_pos.x, -old_pos.z, old_pos.y];
            let gs_end = [new_pos.x, -new_pos.z, new_pos.y];
            let tr = collision_res.trace_player_hull(gs_start, gs_end, 0);
            if tr.fraction < 1.0 {
                let hit_n =
                    Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
                transform.translation = old_pos + (new_pos - old_pos) * tr.fraction + hit_n * 0.5;
                brass.bounce_count += 1;
                if brass.bounce_count == 1
                    && let Some(h) = audio_bank.get_or_load_sound(
                        "player/pl_shell1.wav",
                        &search_paths.dirs,
                        &mut audio_sources,
                    )
                {
                    commands.spawn((
                        AudioPlayer::new(h),
                        PlaybackSettings::DESPAWN
                            .with_spatial(true)
                            .with_spatial_scale(bevy::audio::SpatialScale::new(1.0 / 96.0))
                            .with_volume(bevy::audio::Volume::new(0.25)),
                        Transform::from_translation(transform.translation),
                    ));
                }
                let normal_vel = brass.velocity.dot(hit_n);
                brass.velocity = (brass.velocity - hit_n * (1.4 * normal_vel)) * 0.55;
                if hit_n.y > 0.7 && brass.velocity.length() < 28.0 {
                    brass.velocity = Vec3::ZERO;
                }
                continue;
            }
        }

        transform.translation = new_pos;
        transform.rotate_local_x(15.0 * dt);
        transform.rotate_local_y(10.0 * dt);
    }
}

pub fn spawn_blood_splatter(
    commands: &mut Commands,
    origin: Vec3,
    sprite_store: &mut SpriteStore,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mesh_handle = sprite_store.get_or_create_unit_sphere(meshes);
    let mat_handle = sprite_store.get_or_create_blood_mat(materials);

    for i in 0..12 {
        let angle = (i as f32) * std::f32::consts::TAU / 12.0;
        let speed = 40.0 + ((i * 17) % 70) as f32;
        let vel = Vec3::new(
            angle.cos() * speed,
            20.0 + ((i * 13) % 40) as f32,
            angle.sin() * speed,
        );
        commands.spawn((
            Mesh3d(mesh_handle.clone()),
            MeshMaterial3d(mat_handle.clone()),
            Transform::from_translation(origin).with_scale(Vec3::splat(1.8)),
            BulletParticle {
                velocity: vel,
                lifetime: 0.0,
                max_lifetime: 0.35,
                gravity: 500.0,
            },
        ));
    }
}

pub fn spawn_bullet_dust_puff(
    commands: &mut Commands,
    origin: Vec3,
    normal: Vec3,
    sprite_store: &mut SpriteStore,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mesh_handle = sprite_store.get_or_create_unit_sphere(meshes);
    let mat_handle = sprite_store.get_or_create_dust_puff_mat(materials);

    for i in 0..8 {
        let angle = (i as f32) * std::f32::consts::TAU / 8.0;
        let speed = 30.0 + ((i * 19) % 50) as f32;
        let spread_dir =
            (normal + Vec3::new(angle.cos() * 0.5, angle.sin() * 0.5, 0.0)).normalize();
        let vel = spread_dir * speed;
        commands.spawn((
            Mesh3d(mesh_handle.clone()),
            MeshMaterial3d(mat_handle.clone()),
            Transform::from_translation(origin).with_scale(Vec3::splat(1.4)),
            BulletParticle {
                velocity: vel,
                lifetime: 0.0,
                max_lifetime: 0.25,
                gravity: 60.0,
            },
        ));
    }
}

/// Clamps decal position away from outer convex wall boundaries (270Â° convex corners)
/// so decals never overhang into empty air.
/// Detects whether a bullet struck within decal bounds (`half_size`) of an L-corner (either an inner 90Â°
/// or outer 270Â° corner) and calculates the position and surface normal for the adjacent face.
/// Authentic CS 1.6 GoldSrc parity: Decals wrap across corner edges so bullet impacts appear on BOTH sides.
pub(super) fn find_adjacent_corner_decal(
    hit_pos: Vec3,
    hit_normal: Vec3,
    half_size: f32,
    collision: &CachedWorldCollision,
) -> Option<(Vec3, Vec3)> {
    use goldsrc_engine_physics::WorldTrace;

    if !collision.is_loaded() {
        return None;
    }

    let up = if hit_normal.dot(Vec3::Y).abs() > 0.85 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let tangent_h = up.cross(hit_normal).normalize_or_zero();
    let tangent_v = hit_normal.cross(tangent_h).normalize_or_zero();

    for t in [tangent_h, -tangent_h, tangent_v, -tangent_v] {
        if t.length_squared() < 0.5 {
            continue;
        }

        // 1. Check for Concave (inner 90Â°) corner: trace along tangent into an intersecting perpendicular wall
        let ray_end = hit_pos + t * (half_size + 1.0);
        let gs_start = [hit_pos.x, -hit_pos.z, hit_pos.y];
        let gs_end = [ray_end.x, -ray_end.z, ray_end.y];
        let tr = collision.trace_player_hull(gs_start, gs_end, 0);
        if tr.fraction < 1.0 && !collision.is_sky_hit(gs_start, &tr) {
            let adj_normal =
                Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
            if adj_normal.dot(hit_normal).abs() < 0.25 {
                let dist_to_corner = (half_size + 1.0) * tr.fraction;
                if dist_to_corner < half_size {
                    let corner_edge = hit_pos + t * dist_to_corner;
                    let adj_pos = corner_edge + hit_normal * (half_size - dist_to_corner);
                    return Some((adj_pos, adj_normal));
                }
            }
        }

        // 2. Check for Convex (outer 270Â°) corner: wall ends and turns around the corner
        // Probe outwards along tangent t in 4 fine-grained increments
        for step in 1..=4 {
            let probe_dist = (half_size * step as f32) / 4.0;
            let probe_pt = hit_pos + t * probe_dist;
            let p_start = probe_pt + hit_normal * 0.5;
            let p_end = probe_pt - hit_normal * 2.0;
            let tr_edge = collision.trace_player_hull(
                [p_start.x, -p_start.z, p_start.y],
                [p_end.x, -p_end.z, p_end.y],
                0,
            );
            if tr_edge.fraction >= 0.99 || tr_edge.all_solid {
                // Outer wall corner edge detected! Probe inward into the perpendicular return face
                let corner_pt = hit_pos + t * (probe_dist - (half_size / 8.0));
                let adj_probe_start = corner_pt + t * 2.0 - hit_normal * 0.5;
                let adj_probe_end = corner_pt - t * 2.0 - hit_normal * 0.5;
                let gs_adj_start = [adj_probe_start.x, -adj_probe_start.z, adj_probe_start.y];
                let tr_adj = collision.trace_player_hull(
                    gs_adj_start,
                    [adj_probe_end.x, -adj_probe_end.z, adj_probe_end.y],
                    0,
                );
                if tr_adj.fraction < 1.0 && !collision.is_sky_hit(gs_adj_start, &tr_adj) {
                    let adj_normal =
                        Vec3::new(tr_adj.normal[0], tr_adj.normal[2], -tr_adj.normal[1])
                            .normalize_or_zero();
                    if adj_normal.dot(hit_normal).abs() < 0.25 {
                        let adj_surface_pt =
                            adj_probe_start + (adj_probe_end - adj_probe_start) * tr_adj.fraction;
                        // Return face decal anchors right at corner edge
                        let adj_pos = adj_surface_pt - hit_normal * (half_size * 0.5);
                        return Some((adj_pos, adj_normal));
                    }
                }
                break;
            }
        }
    }
    None
}

/// Plays spatial surface impact audio/decals/sparks when a bullet strikes brush/wall or survivable breakable.
type BorderDecalTarget = (usize, Option<(Entity, Vec3, Quat)>, ImpactDecalKind);

pub(super) fn collect_border_decal_targets(
    hit_pos: Vec3,
    half_size: f32,
    primary_model_idx: usize,
    submodels: &Query<(Entity, &crate::entity::BspSubmodelMesh, &GlobalTransform)>,
    collision: &CachedWorldCollision,
) -> Vec<BorderDecalTarget> {
    let mut targets = Vec::new();
    if primary_model_idx != 0 {
        targets.push((0, None, ImpactDecalKind::BulletShot));
    }
    let Some(col_model) = collision.model.as_ref() else {
        return targets;
    };
    let gs_hit = [hit_pos.x, -hit_pos.z, hit_pos.y];
    let pad = half_size + 2.0;
    for brush in &col_model.brush_entities {
        if brush.model_index == 0
            || brush.model_index == primary_model_idx
            || brush.solid == goldsrc_formats::ir::SOLID_NOT
        {
            continue;
        }
        if gs_hit[0] < brush.mins[0] - pad
            || gs_hit[0] > brush.maxs[0] + pad
            || gs_hit[1] < brush.mins[1] - pad
            || gs_hit[1] > brush.maxs[1] + pad
            || gs_hit[2] < brush.mins[2] - pad
            || gs_hit[2] > brush.maxs[2] + pad
        {
            continue;
        }
        let m_str = format!("*{}", brush.model_index);
        let attach = submodels
            .iter()
            .find(|(_, sm, _)| sm.model == m_str)
            .map(|(e, _, gt)| (e, gt.translation(), gt.rotation()));
        let kind = if brush.rendermode != 0 {
            ImpactDecalKind::UnbreakableGlass
        } else {
            ImpactDecalKind::BulletShot
        };
        targets.push((brush.model_index, attach, kind));
    }
    targets
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn emit_surface_impact_fx(
    commands: &mut Commands,
    time: &Time,
    hit_pos: Vec3,
    hit_normal: Vec3,
    material: Option<BreakableMaterial>,
    rendermode: u32,
    attach_to: Option<(Entity, Vec3, Quat)>,
    model_index: usize,
    border_targets: &[BorderDecalTarget],
    sprite_store: &mut SpriteStore,
    audio: &mut CombatAudio,
    vfx: &mut CombatVfxAssets,
    collision: &CachedWorldCollision,
    existing_decals: &Query<(Entity, &'static BulletHoleDecal)>,
) {
    let half_size = match material {
        Some(BreakableMaterial::Glass) => 16.0,
        _ => 8.0,
    };

    // Only deduplicate exact point-blank overlap (< 1.5 units) so tight groupings layer naturally
    for (ent, decal) in existing_decals {
        if decal.position.distance_squared(hit_pos) < 2.25 && decal.normal.dot(hit_normal) > 0.85 {
            crate::sprite::despawn_decal_entity(commands, Some(&mut vfx.meshes), ent, decal);
        }
    }

    let (mut decal_kind, hit_snd, emit_sparks) = match material {
        Some(BreakableMaterial::Glass) => {
            let idx = ((time.elapsed_secs() * 100.0) as usize % 3) + 1;
            (
                ImpactDecalKind::BreakableGlass,
                format!("debris/glass{idx}.wav"),
                false,
            )
        }
        Some(BreakableMaterial::UnbreakableGlass) => {
            let idx = ((time.elapsed_secs() * 100.0) as usize % 3) + 1;
            (
                ImpactDecalKind::UnbreakableGlass,
                format!("debris/glass{idx}.wav"),
                true,
            )
        }
        Some(BreakableMaterial::Wood) => {
            let idx = ((time.elapsed_secs() * 100.0) as usize % 3) + 1;
            (
                ImpactDecalKind::BulletShot,
                format!("debris/wood{idx}.wav"),
                false,
            )
        }
        Some(BreakableMaterial::Metal | BreakableMaterial::Computer) => {
            let idx = ((time.elapsed_secs() * 100.0) as usize % 3) + 1;
            (
                ImpactDecalKind::BulletShot,
                format!("debris/metal{idx}.wav"),
                true,
            )
        }
        Some(_) | None => {
            let ric_idx = ((time.elapsed_secs() * 100.0) as usize % 5) + 1;
            (
                ImpactDecalKind::BulletShot,
                format!("weapons/ric{ric_idx}.wav"),
                true,
            )
        }
    };
    // GoldSrc ev_cs16.cpp:225: non-normal rendermode brushes (e.g. de_nuke metal vent grate rendermode=4) use `{bproof1`,
    // whereas breakable glass uses standard bullet holes `{shot1..5` (like glass doors) in CS 1.6.
    if decal_kind == ImpactDecalKind::BreakableGlass {
        decal_kind = ImpactDecalKind::BulletShot;
    } else if rendermode != 0 {
        decal_kind = ImpactDecalKind::UnbreakableGlass;
    }

    if let Some(h) = audio.audio_bank.get_or_load_sound(
        &hit_snd,
        &audio.search_paths.dirs,
        &mut audio.audio_sources,
    ) {
        commands.spawn((
            AudioPlayer::new(h),
            PlaybackSettings::DESPAWN.with_spatial(true),
            Transform::from_translation(hit_pos),
        ));
    }

    // Spawn Sutherland-Hodgman BSP-clipped decal(s) (automatically wraps around L-corners cleanly).
    let decal_faces_ref = vfx.decal_faces.as_deref();
    spawn_surface_decal(
        commands,
        hit_pos,
        hit_normal,
        decal_kind,
        attach_to,
        model_index,
        decal_faces_ref,
        sprite_store,
        &audio.search_paths,
        &mut vfx.images,
        &mut vfx.materials,
        &mut vfx.meshes,
    );

    // Dual-material border projection (e.g. world metal vent trim + rendermode=4 grate submodel)
    if let Some(index) = decal_faces_ref {
        for &(adj_model_idx, adj_attach, adj_kind) in border_targets {
            crate::sprite::try_spawn_clipped_surface_decal(
                commands,
                hit_pos,
                hit_normal,
                adj_kind,
                adj_attach,
                adj_model_idx,
                index,
                sprite_store,
                &audio.search_paths,
                &mut vfx.images,
                &mut vfx.materials,
                &mut vfx.meshes,
            );
        }
    }

    // Fallback corner probe only when LevelDecalSurfaceIndex is absent (e.g. non-BSP arena)
    if decal_faces_ref.is_none()
        && let Some((adj_pos, adj_normal)) =
            find_adjacent_corner_decal(hit_pos, hit_normal, half_size, collision)
    {
        for (ent, decal) in existing_decals {
            if decal.position.distance_squared(adj_pos) < 2.25
                && decal.normal.dot(adj_normal) > 0.85
            {
                crate::sprite::despawn_decal_entity(commands, Some(&mut vfx.meshes), ent, decal);
            }
        }
        spawn_surface_decal(
            commands,
            adj_pos,
            adj_normal,
            decal_kind,
            attach_to,
            model_index,
            None,
            sprite_store,
            &audio.search_paths,
            &mut vfx.images,
            &mut vfx.materials,
            &mut vfx.meshes,
        );
    }

    if emit_sparks {
        spawn_wall_sparks(
            commands,
            hit_pos,
            hit_normal,
            sprite_store,
            &audio.search_paths,
            &mut vfx.images,
            &mut vfx.materials,
            &mut vfx.meshes,
        );
    }
}
