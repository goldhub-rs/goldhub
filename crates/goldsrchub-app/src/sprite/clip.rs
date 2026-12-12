use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::render::render_asset::RenderAssetUsages;

use crate::audio::GameSearchPaths;

use super::decals::{BulletHoleDecal, ImpactDecalKind};
use super::parser::SpriteStore;

/// Convex BSP face polygon used for GoldSrc `R_DecalPoly` (Sutherland-Hodgman) decal clipping.
#[derive(Debug, Clone)]
pub struct BspDecalFace {
    pub model_index: usize,
    pub aabb_min: Vec3,
    pub aabb_max: Vec3,
    pub normal: Vec3,
    pub plane_dist: f32,
    pub vertices: Vec<Vec3>,
}

/// Level-wide spatial index of BSP surfaces for edge-clipped and corner-wrapping decals.
#[derive(Resource, Default, Debug, Clone)]
pub struct LevelDecalSurfaceIndex {
    pub faces: Vec<BspDecalFace>,
}

fn decal_plane_basis(normal: Vec3) -> (Vec3, Vec3) {
    let up_ref = if normal.y.abs() < 0.9 {
        Vec3::Y
    } else {
        Vec3::Z
    };
    let u_axis = normal.cross(up_ref).normalize_or_zero();
    let v_axis = normal.cross(u_axis).normalize_or_zero();
    (u_axis, v_axis)
}

fn sh_clip_uv_edge(verts: &[(Vec3, [f32; 2])], edge: usize) -> Vec<(Vec3, [f32; 2])> {
    if verts.len() < 3 {
        return Vec::new();
    }
    let inside = |uv: [f32; 2]| -> bool {
        match edge {
            0 => uv[0] >= 0.0,
            1 => uv[0] <= 1.0,
            2 => uv[1] >= 0.0,
            _ => uv[1] <= 1.0,
        }
    };
    let intersect = |a: &(Vec3, [f32; 2]), b: &(Vec3, [f32; 2])| -> (Vec3, [f32; 2]) {
        let (val_a, val_b, target) = match edge {
            0 => (a.1[0], b.1[0], 0.0),
            1 => (a.1[0], b.1[0], 1.0),
            2 => (a.1[1], b.1[1], 0.0),
            _ => (a.1[1], b.1[1], 1.0),
        };
        let denom = val_a - val_b;
        let t = if denom.abs() > 1e-6 {
            ((val_a - target) / denom).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let pos = a.0.lerp(b.0, t);
        let mut uv = [
            a.1[0] + (b.1[0] - a.1[0]) * t,
            a.1[1] + (b.1[1] - a.1[1]) * t,
        ];
        match edge {
            0 | 1 => uv[0] = target,
            _ => uv[1] = target,
        }
        (pos, uv)
    };

    let mut out = Vec::with_capacity(verts.len() + 2);
    let mut s = &verts[verts.len() - 1];
    for p in verts {
        if inside(p.1) {
            if !inside(s.1) {
                out.push(intersect(s, p));
            }
            out.push(*p);
        } else if inside(s.1) {
            out.push(intersect(p, s));
        }
        s = p;
    }
    out
}

/// Clips a square decal `[0..1]^2` centered at `proj_center` against a convex BSP face polygon.
/// Returns `(world_or_local_positions, uvs, uv_coverage_area)` when the decal intersects the face.
#[must_use]
pub fn clip_decal_polygon_to_face(
    face: &BspDecalFace,
    proj_center: Vec3,
    size: f32,
) -> Option<(Vec<Vec3>, Vec<[f32; 2]>, f32)> {
    if face.vertices.len() < 3 || size <= 1e-4 {
        return None;
    }
    let (u_axis, v_axis) = decal_plane_basis(face.normal);
    if u_axis.length_squared() < 0.5 || v_axis.length_squared() < 0.5 {
        return None;
    }

    let mut poly: Vec<(Vec3, [f32; 2])> = face
        .vertices
        .iter()
        .map(|&v| {
            let rel = v - proj_center;
            let u = rel.dot(u_axis) / size + 0.5;
            let w = rel.dot(v_axis) / size + 0.5;
            (v, [u, w])
        })
        .collect();

    for edge in 0..4 {
        poly = sh_clip_uv_edge(&poly, edge);
        if poly.len() < 3 {
            return None;
        }
    }

    let mut uv_area = 0.0f32;
    for i in 0..poly.len() {
        let j = (i + 1) % poly.len();
        uv_area += poly[i].1[0] * poly[j].1[1] - poly[j].1[0] * poly[i].1[1];
    }
    uv_area = (uv_area * 0.5).abs();
    if uv_area < 0.015 {
        return None;
    }

    let positions = poly.iter().map(|(p, _)| *p).collect();
    let uvs = poly.iter().map(|(_, uv)| *uv).collect();
    Some((positions, uvs, uv_area))
}

fn build_clipped_decal_mesh(positions: &[Vec3], uvs: &[[f32; 2]], normal: Vec3) -> Mesh {
    let offset_positions: Vec<[f32; 3]> = positions
        .iter()
        .map(|&p| (p + normal * 0.08).to_array())
        .collect();
    let normals: Vec<[f32; 3]> = vec![normal.to_array(); positions.len()];
    let mut indices = Vec::with_capacity((positions.len().saturating_sub(2)) * 3);
    for i in 1..(positions.len() - 1) {
        indices.push(0);
        indices.push(i as u32);
        indices.push((i + 1) as u32);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, offset_positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs.to_vec());
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

pub(super) fn spawn_unclipped_decal_entity(
    commands: &mut Commands,
    quad: Handle<Mesh>,
    mat: Handle<StandardMaterial>,
    decal_pos: Vec3,
    wall_normal: Vec3,
    size: f32,
    attach_to: Option<(Entity, Vec3, Quat)>,
) {
    let rot = if wall_normal.dot(Vec3::Z).abs() > 0.999 {
        if wall_normal.z > 0.0 {
            Quat::IDENTITY
        } else {
            Quat::from_rotation_y(std::f32::consts::PI)
        }
    } else {
        Quat::from_rotation_arc(Vec3::Z, wall_normal)
    };

    if let Some((parent_ent, parent_pos, parent_rot)) = attach_to {
        let inv = parent_rot.inverse();
        let local_pos = inv * (decal_pos - parent_pos);
        let local_rot = inv * rot;
        let child = commands
            .spawn((
                Mesh3d(quad),
                MeshMaterial3d(mat),
                Transform::from_translation(local_pos)
                    .with_rotation(local_rot)
                    .with_scale(Vec3::splat(size)),
                BulletHoleDecal {
                    position: decal_pos,
                    normal: wall_normal,
                    lifetime: 0.0,
                    max_lifetime: 60.0,
                    custom_mesh: None,
                },
            ))
            .id();
        commands.entity(parent_ent).add_child(child);
    } else {
        commands.spawn((
            Mesh3d(quad),
            MeshMaterial3d(mat),
            Transform::from_translation(decal_pos)
                .with_rotation(rot)
                .with_scale(Vec3::splat(size)),
            BulletHoleDecal {
                position: decal_pos,
                normal: wall_normal,
                lifetime: 0.0,
                max_lifetime: 60.0,
                custom_mesh: None,
            },
        ));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_clipped_decal_on_index(
    commands: &mut Commands,
    hit_pos: Vec3,
    wall_normal: Vec3,
    size: f32,
    mat: &Handle<StandardMaterial>,
    attach_to: Option<(Entity, Vec3, Quat)>,
    model_index: usize,
    index: &LevelDecalSurfaceIndex,
    sprite_store: &mut SpriteStore,
    meshes: &mut Assets<Mesh>,
) -> bool {
    let half = size * 0.5;
    let (local_hit, local_norm) = if let Some((_, parent_pos, parent_rot)) = attach_to {
        let inv = parent_rot.inverse();
        (
            inv * (hit_pos - parent_pos),
            (inv * wall_normal).normalize_or_zero(),
        )
    } else {
        (hit_pos, wall_normal.normalize_or_zero())
    };

    let search_min = local_hit - Vec3::splat(half + 2.0);
    let search_max = local_hit + Vec3::splat(half + 2.0);
    let mut spawned_any = false;

    for face in &index.faces {
        if face.model_index != model_index
            || face.aabb_max.x < search_min.x
            || face.aabb_min.x > search_max.x
            || face.aabb_max.y < search_min.y
            || face.aabb_min.y > search_max.y
            || face.aabb_max.z < search_min.z
            || face.aabb_min.z > search_max.z
        {
            continue;
        }

        let ndot = face.normal.dot(local_norm);
        if ndot < -0.05 {
            continue;
        }
        let signed_dist = local_hit.dot(face.normal) - face.plane_dist;
        let plane_delta = signed_dist.abs();
        let is_coplanar = ndot > 0.7;
        if is_coplanar {
            if plane_delta > 4.5 {
                continue;
            }
        } else if !sprite_store.corner_wrap_enabled
            || plane_delta > sprite_store.corner_wrap_dist.min(half)
        {
            continue;
        }

        let proj_center = local_hit - face.normal * signed_dist;
        let Some((positions, uvs, uv_area)) = clip_decal_polygon_to_face(face, proj_center, size)
        else {
            continue;
        };

        spawned_any = true;
        let (world_pos, world_norm) = if let Some((_, parent_pos, parent_rot)) = attach_to {
            (
                parent_pos + parent_rot * (proj_center + face.normal * 0.08),
                parent_rot * face.normal,
            )
        } else {
            (proj_center + face.normal * 0.08, face.normal)
        };

        if uv_area >= 0.99 {
            let quad = sprite_store.get_or_create_unit_quad(meshes);
            spawn_unclipped_decal_entity(
                commands,
                quad,
                mat.clone(),
                world_pos,
                world_norm,
                size,
                attach_to,
            );
            continue;
        }

        let mesh_handle = meshes.add(build_clipped_decal_mesh(&positions, &uvs, face.normal));
        let bundle = (
            Mesh3d(mesh_handle.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::IDENTITY,
            BulletHoleDecal {
                position: world_pos,
                normal: world_norm,
                lifetime: 0.0,
                max_lifetime: 60.0,
                custom_mesh: Some(mesh_handle),
            },
        );
        if let Some((parent_ent, _, _)) = attach_to {
            let child = commands.spawn(bundle).id();
            commands.entity(parent_ent).add_child(child);
        } else {
            commands.spawn(bundle);
        }
    }
    spawned_any
}

/// Attempts to spawn an edge-clipped decal strictly on `model_index` using `LevelDecalSurfaceIndex`.
/// Returns `true` if at least one face in `model_index` overlapped and received a clipped decal.
#[allow(clippy::too_many_arguments)]
pub fn try_spawn_clipped_surface_decal(
    commands: &mut Commands,
    hit_pos: Vec3,
    wall_normal: Vec3,
    kind: ImpactDecalKind,
    attach_to: Option<(Entity, Vec3, Quat)>,
    model_index: usize,
    index: &LevelDecalSurfaceIndex,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) -> bool {
    let decal_name = match kind {
        ImpactDecalKind::BulletShot => {
            let shot_num = ((hit_pos.x.abs() * 10.0 + hit_pos.y.abs()) as usize % 5) + 1;
            format!("{{shot{shot_num}")
        }
        ImpactDecalKind::BreakableGlass => {
            let break_num = ((hit_pos.x.abs() * 11.0 + hit_pos.z.abs() * 7.0) as usize % 3) + 1;
            format!("{{break{break_num}")
        }
        ImpactDecalKind::UnbreakableGlass => "{bproof1".to_string(),
    };

    let Some(mat) = sprite_store.get_or_load_decal(&decal_name, search_paths, images, materials)
    else {
        return false;
    };

    let size = match kind {
        ImpactDecalKind::BulletShot | ImpactDecalKind::UnbreakableGlass => 16.0,
        ImpactDecalKind::BreakableGlass => 32.0,
    };

    spawn_clipped_decal_on_index(
        commands,
        hit_pos,
        wall_normal,
        size,
        &mat,
        attach_to,
        model_index,
        index,
        sprite_store,
        meshes,
    )
}
