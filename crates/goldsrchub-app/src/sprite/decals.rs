use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::render::render_asset::RenderAssetUsages;
use odd_int::U14;
use stitch_data_layout::CacheAligned;

use crate::audio::GameSearchPaths;

use super::clip::{
    LevelDecalSurfaceIndex, clip_decal_polygon_to_face, spawn_clipped_decal_on_index,
    spawn_unclipped_decal_entity, try_spawn_clipped_surface_decal,
};
use super::parser::SpriteStore;

/// Fixed ring capacity for the zero-spawn `DecalSoABatch`.
pub const DECAL_BATCH_CAPACITY: usize = 512;
/// Total pre-allocated vertices (`512 * 4` quad corners).
pub const DECAL_BATCH_MAX_VERTS: usize = DECAL_BATCH_CAPACITY * 4;
/// Total pre-allocated `u16` indices (`512 * 6` triangle indices).
pub const DECAL_BATCH_MAX_INDICES: usize = DECAL_BATCH_CAPACITY * 6;

const _: () = assert!(DECAL_BATCH_CAPACITY == 512);
const _: () = assert!(DECAL_BATCH_MAX_VERTS == 2048);
const _: () = assert!(DECAL_BATCH_MAX_INDICES == 3072);

/// Surface decal category matching GoldSrc `DECAL_*` tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactDecalKind {
    BulletShot,
    BreakableGlass,
    UnbreakableGlass,
}

impl ImpactDecalKind {
    #[inline]
    const fn to_bits(self) -> u16 {
        match self {
            Self::BulletShot => 0,
            Self::BreakableGlass => 1,
            Self::UnbreakableGlass => 2,
        }
    }

    #[inline]
    const fn from_bits(bits: u16) -> Self {
        match bits & 0b11 {
            1 => Self::BreakableGlass,
            2 => Self::UnbreakableGlass,
            _ => Self::BulletShot,
        }
    }
}

#[inline]
fn pack_decal_meta(active: bool, kind: ImpactDecalKind, model_index: usize) -> U14 {
    let active_bit = u16::from(active);
    let kind_bits = kind.to_bits() << 1;
    let model_bits = ((model_index.min(2047)) as u16) << 3;
    let raw = active_bit | kind_bits | model_bits;
    U14::from_u64(u64::from(raw)).unwrap_or(U14::ZERO)
}

#[inline]
fn unpack_decal_meta(meta: U14) -> (bool, ImpactDecalKind, usize) {
    let raw = meta.to_u64() as u16;
    let active = (raw & 1) != 0;
    let kind = ImpactDecalKind::from_bits(raw >> 1);
    let model_index = usize::from((raw >> 3) & 0x7FF);
    (active, kind, model_index)
}

/// Pre-allocated 512-slot Structure-of-Arrays (SoA) ring batch for world decals.
///
/// Updates ONE persistent pre-allocated `Mesh` (`2048` vertices, `3072` `u16` indices) in-place
/// only when dirty, achieving **0 ECS entity spawns/despawns** and **0 heap allocations** per decal.
#[derive(Resource)]
#[repr(C, align(64))]
pub struct DecalSoABatch {
    pub positions: CacheAligned<[Vec3; DECAL_BATCH_CAPACITY]>,
    pub normals: CacheAligned<[Vec3; DECAL_BATCH_CAPACITY]>,
    pub half_sizes: CacheAligned<[f32; DECAL_BATCH_CAPACITY]>,
    pub lifetimes: CacheAligned<[f32; DECAL_BATCH_CAPACITY]>,
    pub max_lifetimes: CacheAligned<[f32; DECAL_BATCH_CAPACITY]>,
    pub packed_meta: CacheAligned<[U14; DECAL_BATCH_CAPACITY]>,
    pub quad_verts: CacheAligned<[[[f32; 3]; 4]; DECAL_BATCH_CAPACITY]>,
    pub quad_uvs: CacheAligned<[[[f32; 2]; 4]; DECAL_BATCH_CAPACITY]>,
    pub head: usize,
    pub active_count: usize,
    pub dirty: bool,
    pub mesh_handle: Option<Handle<Mesh>>,
    pub material_handle: Option<Handle<StandardMaterial>>,
    pub batch_entity: Option<Entity>,
    mesh_positions: Vec<[f32; 3]>,
    mesh_normals: Vec<[f32; 3]>,
    mesh_uvs: Vec<[f32; 2]>,
    mesh_indices: Vec<u16>,
}

const _: () = assert!(std::mem::align_of::<DecalSoABatch>() >= 64);

impl Default for DecalSoABatch {
    fn default() -> Self {
        Self::new()
    }
}

impl DecalSoABatch {
    /// Creates a pre-allocated 512-slot SoA decal ring batch.
    #[allow(clippy::large_stack_arrays)]
    #[must_use]
    pub fn new() -> Self {
        let mut mesh_indices = Vec::with_capacity(DECAL_BATCH_MAX_INDICES);
        for slot in 0..DECAL_BATCH_CAPACITY {
            let base = (slot * 4) as u16;
            mesh_indices.push(base);
            mesh_indices.push(base + 1);
            mesh_indices.push(base + 2);
            mesh_indices.push(base);
            mesh_indices.push(base + 2);
            mesh_indices.push(base + 3);
        }
        Self {
            positions: CacheAligned::new([Vec3::ZERO; DECAL_BATCH_CAPACITY]),
            normals: CacheAligned::new([Vec3::Z; DECAL_BATCH_CAPACITY]),
            half_sizes: CacheAligned::new([0.0; DECAL_BATCH_CAPACITY]),
            lifetimes: CacheAligned::new([0.0; DECAL_BATCH_CAPACITY]),
            max_lifetimes: CacheAligned::new([60.0; DECAL_BATCH_CAPACITY]),
            packed_meta: CacheAligned::new([U14::ZERO; DECAL_BATCH_CAPACITY]),
            quad_verts: CacheAligned::new([[[0.0; 3]; 4]; DECAL_BATCH_CAPACITY]),
            quad_uvs: CacheAligned::new([[[0.0; 2]; 4]; DECAL_BATCH_CAPACITY]),
            head: 0,
            active_count: 0,
            dirty: false,
            mesh_handle: None,
            material_handle: None,
            batch_entity: None,
            mesh_positions: vec![[0.0; 3]; DECAL_BATCH_MAX_VERTS],
            mesh_normals: vec![[0.0, 0.0, 1.0]; DECAL_BATCH_MAX_VERTS],
            mesh_uvs: vec![[0.0; 2]; DECAL_BATCH_MAX_VERTS],
            mesh_indices,
        }
    }

    /// Removes any active decal within `radius_sq` and matching normal to avoid point-blank z-fighting.
    pub fn deduplicate_near(&mut self, pos: Vec3, normal: Vec3, radius_sq: f32) -> usize {
        let mut removed = 0;
        for i in 0..DECAL_BATCH_CAPACITY {
            let (active, kind, model_idx) = unpack_decal_meta(self.packed_meta[i]);
            if !active {
                continue;
            }
            if self.positions[i].distance_squared(pos) < radius_sq
                && self.normals[i].dot(normal) > 0.85
            {
                self.packed_meta[i] = pack_decal_meta(false, kind, model_idx);
                self.active_count = self.active_count.saturating_sub(1);
                self.dirty = true;
                removed += 1;
            }
        }
        removed
    }

    /// Inserts a pre-built 4-vertex quad/triangle slot into the ring buffer, overwriting the oldest slot if full.
    #[allow(clippy::too_many_arguments)]
    pub fn push_raw_slot(
        &mut self,
        center: Vec3,
        normal: Vec3,
        half_size: f32,
        verts: [[f32; 3]; 4],
        uvs: [[f32; 2]; 4],
        kind: ImpactDecalKind,
        model_index: usize,
        max_lifetime: f32,
    ) -> usize {
        let slot = self.head;
        let (was_active, _, _) = unpack_decal_meta(self.packed_meta[slot]);
        if !was_active {
            self.active_count += 1;
        }
        self.positions[slot] = center;
        self.normals[slot] = normal;
        self.half_sizes[slot] = half_size;
        self.lifetimes[slot] = 0.0;
        self.max_lifetimes[slot] = max_lifetime;
        self.packed_meta[slot] = pack_decal_meta(true, kind, model_index);
        self.quad_verts[slot] = verts;
        self.quad_uvs[slot] = uvs;
        self.head = (slot + 1) % DECAL_BATCH_CAPACITY;
        self.dirty = true;
        slot
    }

    /// Computes world-space quad vertices for an unclipped decal and pushes it into the ring batch.
    pub fn push_quad(
        &mut self,
        hit_pos: Vec3,
        normal: Vec3,
        size: f32,
        kind: ImpactDecalKind,
        model_index: usize,
        max_lifetime: f32,
    ) -> usize {
        let n = normal.normalize_or_zero();
        let up_ref = if n.y.abs() < 0.9 { Vec3::Y } else { Vec3::Z };
        let u_axis = n.cross(up_ref).normalize_or_zero();
        let v_axis = n.cross(u_axis).normalize_or_zero();
        let half = size * 0.5;
        let center = hit_pos + n * 0.08;
        let verts = [
            (center - u_axis * half - v_axis * half).to_array(),
            (center + u_axis * half - v_axis * half).to_array(),
            (center + u_axis * half + v_axis * half).to_array(),
            (center - u_axis * half + v_axis * half).to_array(),
        ];
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        self.push_raw_slot(center, n, half, verts, uvs, kind, model_index, max_lifetime)
    }

    /// Pushes a Sutherland-Hodgman clipped polygon into one or more 4-vertex ring slots.
    #[allow(clippy::too_many_arguments)]
    pub fn push_clipped_polygon(
        &mut self,
        positions: &[Vec3],
        uvs: &[[f32; 2]],
        normal: Vec3,
        size: f32,
        kind: ImpactDecalKind,
        model_index: usize,
        max_lifetime: f32,
    ) {
        if positions.len() < 3 || positions.len() != uvs.len() {
            return;
        }
        let n = normal.normalize_or_zero();
        let offset = n * 0.08;
        let v0 = (positions[0] + offset).to_array();
        let uv0 = uvs[0];
        let mut idx = 1;
        while idx + 1 < positions.len() {
            let v1 = (positions[idx] + offset).to_array();
            let v2 = (positions[idx + 1] + offset).to_array();
            let uv1 = uvs[idx];
            let uv2 = uvs[idx + 1];
            let (v3, uv3) = if idx + 2 < positions.len() {
                ((positions[idx + 2] + offset).to_array(), uvs[idx + 2])
            } else {
                (v2, uv2)
            };
            let center = positions[0] + offset;
            self.push_raw_slot(
                center,
                n,
                size * 0.5,
                [v0, v1, v2, v3],
                [uv0, uv1, uv2, uv3],
                kind,
                model_index,
                max_lifetime,
            );
            idx += 2;
        }
    }

    /// Clears all active decal slots (e.g. on `RoundResetEvent`).
    pub fn clear(&mut self) {
        if self.active_count == 0 && self.head == 0 {
            return;
        }
        self.packed_meta.fill(U14::ZERO);
        self.head = 0;
        self.active_count = 0;
        self.dirty = true;
    }

    /// Advances lifetimes and expires old decals in-place with zero allocations.
    pub fn tick_lifetimes(&mut self, dt: f32) {
        if self.active_count == 0 {
            return;
        }
        for i in 0..DECAL_BATCH_CAPACITY {
            let (active, kind, model_idx) = unpack_decal_meta(self.packed_meta[i]);
            if !active {
                continue;
            }
            self.lifetimes[i] += dt;
            if self.lifetimes[i] >= self.max_lifetimes[i] {
                self.packed_meta[i] = pack_decal_meta(false, kind, model_idx);
                self.active_count = self.active_count.saturating_sub(1);
                self.dirty = true;
            }
        }
    }

    /// Builds the initial pre-allocated `Mesh` (`2048` verts, `3072` `u16` indices).
    #[must_use]
    pub fn create_preallocated_mesh(&self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.mesh_positions.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.mesh_normals.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.mesh_uvs.clone());
        mesh.insert_indices(Indices::U16(self.mesh_indices.clone()));
        mesh
    }

    /// Synchronizes dirty SoA slots into the persistent `Mesh` in-place with zero heap allocations.
    pub fn sync_mesh_in_place(&mut self, mesh: &mut Mesh) -> bool {
        if !self.dirty {
            return false;
        }
        for slot in 0..DECAL_BATCH_CAPACITY {
            let base = slot * 4;
            let (active, _, _) = unpack_decal_meta(self.packed_meta[slot]);
            if active {
                let verts = self.quad_verts[slot];
                let uvs = self.quad_uvs[slot];
                let norm = self.normals[slot].to_array();
                for k in 0..4 {
                    self.mesh_positions[base + k] = verts[k];
                    self.mesh_normals[base + k] = norm;
                    self.mesh_uvs[base + k] = uvs[k];
                }
            } else {
                for k in 0..4 {
                    self.mesh_positions[base + k] = [0.0; 3];
                    self.mesh_normals[base + k] = [0.0, 1.0, 0.0];
                    self.mesh_uvs[base + k] = [0.0; 2];
                }
            }
        }

        if let Some(VertexAttributeValues::Float32x3(dst)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
            && dst.len() == DECAL_BATCH_MAX_VERTS
        {
            dst.copy_from_slice(&self.mesh_positions);
        } else {
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.mesh_positions.clone());
        }

        if let Some(VertexAttributeValues::Float32x3(dst)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
            && dst.len() == DECAL_BATCH_MAX_VERTS
        {
            dst.copy_from_slice(&self.mesh_normals);
        } else {
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.mesh_normals.clone());
        }

        if let Some(VertexAttributeValues::Float32x2(dst)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0)
            && dst.len() == DECAL_BATCH_MAX_VERTS
        {
            dst.copy_from_slice(&self.mesh_uvs);
        } else {
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.mesh_uvs.clone());
        }

        self.dirty = false;
        true
    }
}

/// Component tagging world decals with position, surface normal, fade-out timer, and optional clipped mesh handle.
#[derive(Component, Debug, Clone)]
pub struct BulletHoleDecal {
    pub position: Vec3,
    pub normal: Vec3,
    pub lifetime: f32,
    pub max_lifetime: f32,
    pub custom_mesh: Option<Handle<Mesh>>,
}

/// Despawns a decal entity and releases any custom edge-clipped `Mesh` handle from GPU assets.
pub fn despawn_decal_entity(
    commands: &mut Commands,
    meshes: Option<&mut Assets<Mesh>>,
    entity: Entity,
    decal: &BulletHoleDecal,
) {
    if let (Some(mesh_assets), Some(mesh_handle)) = (meshes, decal.custom_mesh.as_ref()) {
        mesh_assets.remove(mesh_handle);
    }
    commands.entity(entity).despawn_recursive();
}

/// Spawns an authentic black scorch crater decal from `decals.wad` (`{scorch1..2`, 96x96).
#[allow(clippy::too_many_arguments)]
pub fn spawn_scorch_decal(
    commands: &mut Commands,
    hit_pos: Vec3,
    surface_normal: Vec3,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    spawn_scorch_decal_clipped(
        commands,
        hit_pos,
        surface_normal,
        None,
        sprite_store,
        search_paths,
        images,
        materials,
        meshes,
    );
}

/// Spawns an authentic 96x96 `{scorch1..2` crater decal, clipped cleanly to BSP geometry when `decal_faces` is provided.
#[allow(clippy::too_many_arguments)]
pub fn spawn_scorch_decal_clipped(
    commands: &mut Commands,
    hit_pos: Vec3,
    surface_normal: Vec3,
    decal_faces: Option<&LevelDecalSurfaceIndex>,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    const SCORCH_SIZE: f32 = 96.0;
    let scorch_num = ((hit_pos.x.abs() * 7.0 + hit_pos.z.abs() * 13.0) as usize % 2) + 1;
    let decal_name = format!("{{scorch{scorch_num}");

    let Some(mat) = sprite_store.get_or_load_decal(&decal_name, search_paths, images, materials)
    else {
        return;
    };

    if let Some(index) = decal_faces {
        let half = SCORCH_SIZE * 0.5;
        let search_min = hit_pos - Vec3::splat(half + 2.0);
        let search_max = hit_pos + Vec3::splat(half + 2.0);
        let norm = surface_normal.normalize_or_zero();
        let mut clipped_polys: Vec<(Vec<Vec3>, Vec<[f32; 2]>, Vec3)> = Vec::new();
        for face in &index.faces {
            if face.model_index != 0
                || face.aabb_max.x < search_min.x
                || face.aabb_min.x > search_max.x
                || face.aabb_max.y < search_min.y
                || face.aabb_min.y > search_max.y
                || face.aabb_max.z < search_min.z
                || face.aabb_min.z > search_max.z
                || face.normal.dot(norm) <= 0.15
            {
                continue;
            }
            let signed_dist = hit_pos.dot(face.normal) - face.plane_dist;
            if signed_dist.abs() > half + 4.0 {
                continue;
            }
            let proj_center = hit_pos - face.normal * signed_dist;
            if let Some((positions, uvs, _)) =
                clip_decal_polygon_to_face(face, proj_center, SCORCH_SIZE)
            {
                clipped_polys.push((positions, uvs, face.normal));
            }
        }
        if !clipped_polys.is_empty() {
            commands.queue(move |world: &mut World| {
                let mut batch = world.get_resource_or_init::<DecalSoABatch>();
                if batch.material_handle.is_none() {
                    batch.material_handle = Some(mat.clone());
                }
                for (positions, uvs, f_norm) in &clipped_polys {
                    batch.push_clipped_polygon(
                        positions,
                        uvs,
                        *f_norm,
                        SCORCH_SIZE,
                        ImpactDecalKind::BulletShot,
                        0,
                        90.0,
                    );
                }
            });
            return;
        }
        if spawn_clipped_decal_on_index(
            commands,
            hit_pos,
            surface_normal,
            SCORCH_SIZE,
            &mat,
            None,
            0,
            index,
            sprite_store,
            meshes,
        ) {
            return;
        }
    }

    let _ = meshes;
    commands.queue(move |world: &mut World| {
        let mut batch = world.get_resource_or_init::<DecalSoABatch>();
        if batch.material_handle.is_none() {
            batch.material_handle = Some(mat);
        }
        batch.push_quad(
            hit_pos,
            surface_normal,
            SCORCH_SIZE,
            ImpactDecalKind::BulletShot,
            0,
            90.0,
        );
    });
}

/// Spawns a clipped bullet or glass impact decal (`{shot1..5`, `{break1..3`, `{bproof1`).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn spawn_surface_decal(
    commands: &mut Commands,
    hit_pos: Vec3,
    wall_normal: Vec3,
    kind: ImpactDecalKind,
    attach_to: Option<(Entity, Vec3, Quat)>,
    model_index: usize,
    decal_faces: Option<&LevelDecalSurfaceIndex>,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    // Moving brush submodels (doors/breakables) still attach as child entities so they move with the brush.
    if attach_to.is_some() {
        if let Some(index) = decal_faces
            && try_spawn_clipped_surface_decal(
                commands,
                hit_pos,
                wall_normal,
                kind,
                attach_to,
                model_index,
                index,
                sprite_store,
                search_paths,
                images,
                materials,
                meshes,
            )
        {
            return;
        }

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

        let Some(mat) =
            sprite_store.get_or_load_decal(&decal_name, search_paths, images, materials)
        else {
            return;
        };

        let size = match kind {
            ImpactDecalKind::BulletShot | ImpactDecalKind::UnbreakableGlass => 16.0,
            ImpactDecalKind::BreakableGlass => 32.0,
        };

        let quad = sprite_store.get_or_create_unit_quad(meshes);
        let decal_pos = hit_pos + wall_normal * 0.08;
        spawn_unclipped_decal_entity(commands, quad, mat, decal_pos, wall_normal, size, attach_to);
        return;
    }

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
        return;
    };

    let size = match kind {
        ImpactDecalKind::BulletShot | ImpactDecalKind::UnbreakableGlass => 16.0,
        ImpactDecalKind::BreakableGlass => 32.0,
    };

    if let Some(index) = decal_faces {
        let half = size * 0.5;
        let search_min = hit_pos - Vec3::splat(half + 2.0);
        let search_max = hit_pos + Vec3::splat(half + 2.0);
        let norm = wall_normal.normalize_or_zero();
        let mut clipped_polys: Vec<(Vec<Vec3>, Vec<[f32; 2]>, Vec3)> = Vec::new();

        for face in &index.faces {
            if face.model_index != model_index
                || face.aabb_max.x < search_min.x
                || face.aabb_min.x > search_max.x
                || face.aabb_max.y < search_min.y
                || face.aabb_min.y > search_max.y
                || face.aabb_max.z < search_min.z
                || face.aabb_min.z > search_max.z
                || face.normal.dot(norm) <= 0.15
            {
                continue;
            }
            let signed_dist = hit_pos.dot(face.normal) - face.plane_dist;
            if signed_dist.abs() > half + 4.0 {
                continue;
            }
            let proj_center = hit_pos - face.normal * signed_dist;
            if let Some((positions, uvs, _)) = clip_decal_polygon_to_face(face, proj_center, size) {
                clipped_polys.push((positions, uvs, face.normal));
            }
        }

        if !clipped_polys.is_empty() {
            commands.queue(move |world: &mut World| {
                let mut batch = world.get_resource_or_init::<DecalSoABatch>();
                if batch.material_handle.is_none() {
                    batch.material_handle = Some(mat.clone());
                }
                batch.deduplicate_near(hit_pos, norm, 2.25);
                for (positions, uvs, f_norm) in &clipped_polys {
                    batch.push_clipped_polygon(
                        positions,
                        uvs,
                        *f_norm,
                        size,
                        kind,
                        model_index,
                        60.0,
                    );
                }
            });
            return;
        }
    }

    commands.queue(move |world: &mut World| {
        let mut batch = world.get_resource_or_init::<DecalSoABatch>();
        if batch.material_handle.is_none() {
            batch.material_handle = Some(mat);
        }
        batch.deduplicate_near(hit_pos, wall_normal, 2.25);
        batch.push_quad(hit_pos, wall_normal, size, kind, model_index, 60.0);
    });
}

/// Spawns an authentic bullet hole decal on a struck world wall (`{shot1..5`).
#[allow(clippy::too_many_arguments)]
pub fn spawn_bullet_hole_decal(
    commands: &mut Commands,
    hit_pos: Vec3,
    wall_normal: Vec3,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
) {
    spawn_surface_decal(
        commands,
        hit_pos,
        wall_normal,
        ImpactDecalKind::BulletShot,
        None,
        0,
        None,
        sprite_store,
        search_paths,
        images,
        materials,
        meshes,
    );
}

/// Updates the zero-spawn `DecalSoABatch` ring mesh in-place and prunes legacy `BulletHoleDecal` entities.
#[allow(clippy::too_many_arguments)]
pub fn update_bullet_decals_system(
    mut commands: Commands,
    time: Res<Time>,
    mut meshes: Option<ResMut<Assets<Mesh>>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut query: Query<(Entity, &mut BulletHoleDecal)>,
    batch_opt: Option<ResMut<DecalSoABatch>>,
    round_events: Option<Res<Events<crate::entity::RoundResetEvent>>>,
    mut round_cursor: Local<bevy::ecs::event::EventCursor<crate::entity::RoundResetEvent>>,
) {
    let dt = time.delta_secs();
    let round_reset_fired = round_events
        .as_ref()
        .is_some_and(|ev| round_cursor.read(ev).last().is_some());

    if let Some(mut batch) = batch_opt {
        if round_reset_fired {
            batch.clear();
        }
        if dt > 0.0 {
            batch.tick_lifetimes(dt);
        }
        if batch.dirty
            && let Some(mesh_assets) = meshes.as_deref_mut()
        {
            if batch.mesh_handle.is_none() {
                let mesh = batch.create_preallocated_mesh();
                let handle = mesh_assets.add(mesh);
                batch.mesh_handle = Some(handle);
            }
            if batch.batch_entity.is_none()
                && let Some(mesh_h) = batch.mesh_handle.clone()
            {
                let mat_h = batch.material_handle.clone().unwrap_or_else(|| {
                    materials
                        .as_deref_mut()
                        .map_or_else(Handle::default, |mats| {
                            mats.add(StandardMaterial {
                                base_color: Color::srgba(0.1, 0.1, 0.1, 0.9),
                                alpha_mode: AlphaMode::Blend,
                                unlit: true,
                                ..default()
                            })
                        })
                });
                let ent = commands
                    .spawn((
                        Mesh3d(mesh_h),
                        MeshMaterial3d(mat_h),
                        Transform::IDENTITY,
                        bevy::render::view::NoFrustumCulling,
                    ))
                    .id();
                batch.batch_entity = Some(ent);
            }
            if let Some(mesh_h) = batch.mesh_handle.clone()
                && let Some(mesh) = mesh_assets.get_mut(&mesh_h)
            {
                batch.sync_mesh_in_place(mesh);
            }
        }
    }

    if dt <= 0.0 {
        return;
    }
    let mut surviving: Vec<(Entity, BulletHoleDecal)> = Vec::new();

    for (entity, mut decal) in &mut query {
        decal.lifetime += dt;
        if decal.lifetime >= decal.max_lifetime {
            despawn_decal_entity(&mut commands, meshes.as_deref_mut(), entity, &decal);
        } else {
            surviving.push((entity, decal.clone()));
        }
    }

    if surviving.len() > 128 {
        surviving.sort_by(|a, b| b.1.lifetime.total_cmp(&a.1.lifetime));
        let excess = surviving.len() - 128;
        for (ent, decal) in surviving.into_iter().take(excess) {
            despawn_decal_entity(&mut commands, meshes.as_deref_mut(), ent, &decal);
        }
    }
}
