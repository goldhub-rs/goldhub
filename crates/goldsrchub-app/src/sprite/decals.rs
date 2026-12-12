use bevy::prelude::*;

use crate::audio::GameSearchPaths;

use super::clip::{
    LevelDecalSurfaceIndex, spawn_clipped_decal_on_index, spawn_unclipped_decal_entity,
    try_spawn_clipped_surface_decal,
};
use super::parser::SpriteStore;

/// Surface decal category matching GoldSrc `DECAL_*` tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactDecalKind {
    BulletShot,
    BreakableGlass,
    UnbreakableGlass,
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
    if let Some(index) = decal_faces
        && spawn_clipped_decal_on_index(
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
        )
    {
        return;
    }

    let quad = sprite_store.get_or_create_unit_quad(meshes);
    let decal_pos = hit_pos + surface_normal * 0.06;
    let rot = if surface_normal.dot(Vec3::Z).abs() > 0.999 {
        if surface_normal.z > 0.0 {
            Quat::IDENTITY
        } else {
            Quat::from_rotation_y(std::f32::consts::PI)
        }
    } else {
        Quat::from_rotation_arc(Vec3::Z, surface_normal)
    };

    commands.spawn((
        Mesh3d(quad),
        MeshMaterial3d(mat),
        Transform::from_translation(decal_pos)
            .with_rotation(rot)
            .with_scale(Vec3::splat(SCORCH_SIZE)),
        BulletHoleDecal {
            position: decal_pos,
            normal: surface_normal,
            lifetime: 0.0,
            max_lifetime: 90.0,
            custom_mesh: None,
        },
    ));
}

/// Spawns a clipped bullet or glass impact decal (`{shot1..5`, `{break1..3`, `{bproof1`).
#[allow(clippy::too_many_arguments)]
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

    let Some(mat) = sprite_store.get_or_load_decal(&decal_name, search_paths, images, materials)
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

/// Despawns bullet decals when their lifetime expires or when active count exceeds 128 (FIFO bound).
pub fn update_bullet_decals_system(
    mut commands: Commands,
    time: Res<Time>,
    mut meshes: Option<ResMut<Assets<Mesh>>>,
    mut query: Query<(Entity, &mut BulletHoleDecal)>,
) {
    let dt = time.delta_secs();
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
